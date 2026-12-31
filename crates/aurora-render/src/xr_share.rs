//! Windows Graphics Capture interop. Queue 0 stays entirely with wgpu.
//! Only capture workers submit to queue 1, serialized across windows.
//! Never expose an imported, mutable D3D texture to the panel renderer.
use ash::{khr, vk};
use std::sync::{Arc, Mutex};
use wgpu::hal;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const KIND: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::D3D11_TEXTURE;
const FORMAT: vk::Format = vk::Format::B8G8R8A8_UNORM;
const EXT: [&std::ffi::CStr; 2] = [khr::external_memory_win32::NAME, khr::win32_keyed_mutex::NAME];

pub(crate) fn supported(instance: &ash::Instance, p: vk::PhysicalDevice, family: u32) -> bool {
    // SAFETY: queried on the live adapter before opening the XR device.
    unsafe {
        instance
            .get_physical_device_queue_family_properties(p)
            .get(family as usize)
            .is_some_and(|q| q.queue_count >= 2)
            && instance
                .enumerate_device_extension_properties(p)
                .is_ok_and(|list| EXT.iter().all(|name| list.iter().any(|x| x.extension_name_as_c_str() == Ok(*name))))
    }
}

struct Image {
    raw: ash::Device,
    image: vk::Image,
    memory: vk::DeviceMemory,
}
impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: source drops after the worker fence. Destination remains
        // referenced by HAL until the last sampling submission retires.
        unsafe {
            self.raw.destroy_image(self.image, None);
            self.raw.free_memory(self.memory, None);
        }
    }
}
impl Image {
    fn new(dev: &hal::vulkan::Device, extent: vk::Extent3D, handle: Option<isize>) -> Result<Self> {
        let raw = dev.raw_device();
        let instance = dev.shared_instance().raw_instance();
        let p = dev.raw_physical_device();
        let mut external = vk::ExternalMemoryImageCreateInfo::default().handle_types(KIND);
        let mut info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(FORMAT)
            .extent(extent)
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST);
        if handle.is_some() {
            info = info.usage(vk::ImageUsageFlags::TRANSFER_SRC).push_next(&mut external)
        }
        // SAFETY: same-device, dedicated allocation. The NT handle lives
        // through allocation and is still owned by the D3D caller afterwards.
        unsafe {
            let mut out = Self {
                raw: raw.clone(),
                image: raw.create_image(&info, None)?,
                memory: vk::DeviceMemory::null(),
            };
            let req = raw.get_image_memory_requirements(out.image);
            let mut bits = req.memory_type_bits;
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(out.image);
            let mut allocate = vk::MemoryAllocateInfo::default()
                .allocation_size(req.size)
                .push_next(&mut dedicated);
            let mut import = vk::ImportMemoryWin32HandleInfoKHR::default().handle_type(KIND);
            if let Some(h) = handle {
                let mut props = vk::MemoryWin32HandlePropertiesKHR::default();
                khr::external_memory_win32::Device::new(instance, raw).get_memory_win32_handle_properties(KIND, h, &mut props)?;
                bits &= props.memory_type_bits;
                import = import.handle(h);
                allocate = allocate.push_next(&mut import);
            }
            let props = instance.get_physical_device_memory_properties(p);
            let ty = (0..props.memory_type_count)
                .find(|i| {
                    bits & (1 << i) != 0
                        && props.memory_types[*i as usize]
                            .property_flags
                            .contains(vk::MemoryPropertyFlags::DEVICE_LOCAL)
                })
                .ok_or("no compatible local memory")?;
            out.memory = raw.allocate_memory(&allocate.memory_type_index(ty), None)?;
            raw.bind_image_memory(out.image, out.memory, 0)?;
            Ok(out)
        }
    }
}

pub type CaptureDevice = wgpu::Device;
pub struct Bridge {
    source: Image,
    images: Vec<Arc<Image>>,
    pool: vk::CommandPool,
    fence: vk::Fence,
    queue: vk::Queue,
    family: u32,
    extent: vk::Extent3D,
    device: wgpu::Device,
}
impl Drop for Bridge {
    fn drop(&mut self) {
        // SAFETY: copy waits on the worker before returning.
        unsafe {
            self.source.raw.destroy_command_pool(self.pool, None);
            self.source.raw.destroy_fence(self.fence, None);
        }
    }
}
struct Ready {
    image: Arc<Image>,
    signal: vk::Semaphore,
}
impl Drop for Ready {
    fn drop(&mut self) {
        // SAFETY: retired by HAL, or skipped after the producer fence.
        unsafe { self.image.raw.destroy_semaphore(self.signal, None) }
    }
}
mod cpu;
pub use cpu::Uploads;

#[derive(Debug)]
pub enum Sample {
    Gpu(Imported),
    Cpu(cpu::Upload),
}

pub struct Imported {
    ready: Ready,
    extent: vk::Extent3D,
    device: wgpu::Device,
}
impl std::fmt::Debug for Imported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XR sample").field("extent", &self.extent).finish()
    }
}
impl Bridge {
    /// # Safety
    /// Requires the XR bootstrap's reserved second queue and a live NT
    /// handle for the specified adapter's BGRA8 keyed texture.
    pub unsafe fn open(device: &wgpu::Device, handle: isize, luid: [u8; 8], size: [u32; 2]) -> Result<Self> {
        // SAFETY: caller guarantees valid handle and bootstrap contract.
        unsafe {
            let d = device.as_hal::<hal::api::Vulkan>().ok_or("not Vulkan")?;
            if !EXT.iter().all(|x| d.enabled_device_extensions().contains(x)) {
                return Err("sharing extensions disabled".into());
            }
            let raw = d.raw_device();
            let instance = d.shared_instance().raw_instance();
            let p = d.raw_physical_device();
            let mut id = vk::PhysicalDeviceIDProperties::default();
            instance.get_physical_device_properties2(p, &mut vk::PhysicalDeviceProperties2::default().push_next(&mut id));
            if id.device_luid_valid == 0 || id.device_luid != luid {
                return Err("adapter LUID mismatch".into());
            }
            let mut ext = vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(KIND);
            let query = vk::PhysicalDeviceImageFormatInfo2::default()
                .ty(vk::ImageType::TYPE_2D)
                .format(FORMAT)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(vk::ImageUsageFlags::TRANSFER_SRC)
                .push_next(&mut ext);
            let mut external = vk::ExternalImageFormatProperties::default();
            let mut props = vk::ImageFormatProperties2::default().push_next(&mut external);
            instance.get_physical_device_image_format_properties2(p, &query, &mut props)?;
            let max = props.image_format_properties.max_extent;
            if !external
                .external_memory_properties
                .external_memory_features
                .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
                || size[0] > max.width
                || size[1] > max.height
                || size[0].max(size[1]) > device.limits().max_texture_dimension_2d
            {
                return Err("BGRA8 import unsupported".into());
            }
            let extent = vk::Extent3D {
                width: size[0],
                height: size[1],
                depth: 1,
            };
            let family = d.queue_family_index();
            let mut bridge = Self {
                source: Image::new(&d, extent, Some(handle))?,
                images: Vec::new(),
                pool: vk::CommandPool::null(),
                fence: vk::Fence::null(),
                queue: raw.get_device_queue(family, 1),
                family,
                extent,
                device: device.clone(),
            };
            bridge.pool = raw.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(family), None)?;
            bridge.fence = raw.create_fence(&Default::default(), None)?;
            Ok(bridge)
        }
    }
    pub fn available(&self) -> bool {
        self.images.len() < 4 || self.images.iter().any(|i| Arc::strong_count(i) == 1)
    }
    pub fn copy(&mut self) -> Result<Option<Sample>> {
        static SUBMIT: Mutex<()> = Mutex::new(());
        let raw = &self.source.raw;
        // SAFETY: one worker owns pool, fence and imported image; only
        // reuse destinations after HAL releases its last reference.
        unsafe {
            let image = if let Some(i) = self.images.iter().find(|i| Arc::strong_count(i) == 1) {
                i.clone()
            } else {
                if self.images.len() >= 4 {
                    return Ok(None);
                }
                let d = self.device.as_hal::<hal::api::Vulkan>().ok_or("lost Vulkan")?;
                let i = Arc::new(Image::new(&d, self.extent, None)?);
                self.images.push(i.clone());
                i
            };
            raw.reset_fences(&[self.fence])?;
            raw.reset_command_pool(self.pool, vk::CommandPoolResetFlags::empty())?;
            let cmd = raw.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(self.pool)
                    .command_buffer_count(1),
            )?[0];
            raw.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            let range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1);
            let src = vk::ImageMemoryBarrier::default().image(self.source.image).subresource_range(range);
            let dst = vk::ImageMemoryBarrier::default()
                .image(image.image)
                .subresource_range(range)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED);
            use vk::{AccessFlags as A, ImageLayout as L, PipelineStageFlags as S};
            raw.cmd_pipeline_barrier(
                cmd,
                S::TOP_OF_PIPE,
                S::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[
                    src.old_layout(L::GENERAL)
                        .new_layout(L::TRANSFER_SRC_OPTIMAL)
                        .src_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
                        .dst_queue_family_index(self.family)
                        .dst_access_mask(A::TRANSFER_READ),
                    dst.old_layout(L::UNDEFINED)
                        .new_layout(L::TRANSFER_DST_OPTIMAL)
                        .dst_access_mask(A::TRANSFER_WRITE),
                ],
            );
            let layer = vk::ImageSubresourceLayers::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .layer_count(1);
            raw.cmd_copy_image(
                cmd,
                self.source.image,
                L::TRANSFER_SRC_OPTIMAL,
                image.image,
                L::TRANSFER_DST_OPTIMAL,
                &[vk::ImageCopy::default()
                    .src_subresource(layer)
                    .dst_subresource(layer)
                    .extent(self.extent)],
            );
            raw.cmd_pipeline_barrier(
                cmd,
                S::TRANSFER,
                S::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[
                    src.old_layout(L::TRANSFER_SRC_OPTIMAL)
                        .new_layout(L::GENERAL)
                        .src_queue_family_index(self.family)
                        .dst_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
                        .src_access_mask(A::TRANSFER_READ),
                    dst.old_layout(L::TRANSFER_DST_OPTIMAL)
                        .new_layout(L::SHADER_READ_ONLY_OPTIMAL)
                        .src_access_mask(A::TRANSFER_WRITE),
                ],
            );
            raw.end_command_buffer(cmd)?;
            let memory = [self.source.memory];
            let mut mutex = vk::Win32KeyedMutexAcquireReleaseInfoKHR::default()
                .acquire_syncs(&memory)
                .acquire_keys(&[1])
                .acquire_timeouts(&[300])
                .release_syncs(&memory)
                .release_keys(&[0]);
            let ready = Ready {
                image,
                signal: raw.create_semaphore(&Default::default(), None)?,
            };
            {
                let _lock = SUBMIT.lock().unwrap();
                raw.queue_submit(
                    self.queue,
                    &[vk::SubmitInfo::default()
                        .command_buffers(&[cmd])
                        .signal_semaphores(&[ready.signal])
                        .push_next(&mut mutex)],
                    self.fence,
                )?;
            }
            raw.wait_for_fences(&[self.fence], true, u64::MAX)?;
            raw.free_command_buffers(self.pool, &[cmd]);
            Ok(Some(Sample::Gpu(Imported {
                ready,
                extent: self.extent,
                device: self.device.clone(),
            })))
        }
    }
}
impl Imported {
    pub(crate) fn bind(self, owner: &wgpu::Device, queue: &wgpu::Queue) -> Option<wgpu::Texture> {
        let Self { device, extent, ready } = self;
        if &device != owner {
            return None;
        }
        let desc = wgpu::TextureDescriptor {
            label: Some("XR captured application"),
            size: wgpu::Extent3d {
                width: extent.width,
                height: extent.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };
        let hal_desc = hal::TextureDescriptor {
            label: desc.label,
            size: desc.size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: desc.dimension,
            format: desc.format,
            usage: wgpu::TextureUses::RESOURCE,
            memory_flags: hal::MemoryFlags::empty(),
            view_formats: vec![],
        };
        // SAFETY: same device, same family. The signal is complete, but a
        // semaphore wait is still required for visibility on the wgpu queue.
        unsafe {
            let d = device.as_hal::<hal::api::Vulkan>()?;
            let q = queue.as_hal::<hal::api::Vulkan>()?;
            let signal = ready.signal;
            let texture = d.texture_from_raw(
                ready.image.image,
                &hal_desc,
                Some(Box::new(move || drop(ready))),
                hal::vulkan::TextureMemory::External,
            );
            let tex = device.create_texture_from_hal::<hal::api::Vulkan>(texture, &desc, wgpu::TextureUses::RESOURCE);
            q.add_wait_semaphore(signal, None, vk::PipelineStageFlags::TOP_OF_PIPE);
            Some(tex)
        }
    }
}
