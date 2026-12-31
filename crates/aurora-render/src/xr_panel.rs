//! Vulkan compositor quad with its own egui context and swapchain.
use std::sync::{Arc, mpsc};

use ash::vk::{self, Handle};
use openxr as xr;
use wgpu::hal;

#[cfg(test)]
use crate::VrChatSnapshot;
use crate::{VrPanelFrame, VrPanelGeometry, VrPanelMailbox};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) enum Layer<'a> {
    Flat(xr::CompositionLayerQuad<'a, xr::Vulkan>),
    Curved(xr::CompositionLayerCylinderKHR<'a, xr::Vulkan>, f32),
}

impl<'a> Layer<'a> {
    pub(super) fn base(&self) -> &xr::CompositionLayerBase<'a, xr::Vulkan> {
        match self {
            Self::Flat(q) => q,
            Self::Curved(c, _) => c,
        }
    }
    pub(super) fn angle(&self) -> f32 {
        match self {
            Self::Flat(_) => 0.,
            Self::Curved(_, arc) => *arc,
        }
    }
}

pub(super) struct Panel {
    geometry: VrPanelGeometry,
    canvas: Canvas,
    // Imported views and images are destroyed before their swapchain.
    targets: Vec<wgpu::TextureView>,
    _images: Vec<wgpu::Texture>,
    swapchain: xr::Swapchain<xr::Vulkan>,
    mailbox: Option<Arc<VrPanelMailbox>>,
}

impl Panel {
    pub(super) fn mask_swap(&self) -> &xr::Swapchain<xr::Vulkan> {
        &self.swapchain
    }
    pub(super) fn mask_image(&mut self) -> Result<wgpu::Texture> {
        let i = self.swapchain.acquire_image()? as usize;
        self.swapchain.wait_image(xr::Duration::INFINITE)?;
        if let Some(texture) = self._images.get(i) {
            Ok(texture.clone())
        } else {
            self.swapchain.release_image()?;
            Err("Invalid mask image".into())
        }
    }
    pub(super) fn release_mask(&mut self) -> Result<()> {
        Ok(self.swapchain.release_image()?)
    }
    pub(super) fn reset_anchor(&self) {
        if let Some(mailbox) = &self.mailbox {
            mailbox.set_pin_origin(None);
        }
    }

    pub(super) fn painted(&self, mailbox: &Arc<VrPanelMailbox>) -> bool {
        self.mailbox.as_ref().is_some_and(|m| Arc::ptr_eq(m, mailbox))
    }
    pub(super) fn matches_geometry(&self, geometry: &VrPanelGeometry) -> bool {
        self.geometry.pixels == geometry.pixels
            && self.geometry.metres == geometry.metres
            && self.geometry.distance == geometry.distance
            && self.geometry.drop == geometry.drop
    }

    pub(super) fn new(
        session: &xr::Session<xr::Vulkan>,
        device: &wgpu::Device,
        limits: xr::SystemGraphicsProperties,
        geometry: VrPanelGeometry,
    ) -> Result<Self> {
        let [width, height] = geometry.pixels;
        if limits.max_layer_count < 2
            || width > limits.max_swapchain_image_width
            || height > limits.max_swapchain_image_height
            || width.max(height) > device.limits().max_texture_dimension_2d
        {
            return Err("OpenXR layer or swapchain size limit".into());
        }
        let offered = session.enumerate_swapchain_formats()?;
        let (vk_format, format) = [
            (vk::Format::R8G8B8A8_SRGB, wgpu::TextureFormat::Rgba8UnormSrgb),
            (vk::Format::B8G8R8A8_SRGB, wgpu::TextureFormat::Bgra8UnormSrgb),
        ]
        .into_iter()
        .find(|(format, _)| offered.contains(&(format.as_raw() as u32)))
        .ok_or("No supported sRGB format for the chat panel")?;
        let swapchain = session.create_swapchain(&xr::SwapchainCreateInfo {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT,
            format: vk_format.as_raw() as u32,
            sample_count: 1,
            width,
            height,
            face_count: 1,
            array_size: 1,
            mip_count: 1,
        })?;
        let raw_images = swapchain.enumerate_images()?;
        if raw_images.is_empty() {
            return Err("OpenXR returned no panel swapchain images".into());
        }
        // SAFETY: The runtime session was bound to this live Vulkan device.
        let hal_device = unsafe { device.as_hal::<hal::api::Vulkan>() }.ok_or("Not Vulkan")?;
        let desc = wgpu::TextureDescriptor {
            label: Some("XR Nearby Chat"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        };
        let hal_desc = hal::TextureDescriptor {
            label: desc.label,
            size: desc.size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: desc.dimension,
            format,
            usage: wgpu::TextureUses::COLOR_TARGET,
            memory_flags: hal::MemoryFlags::empty(),
            view_formats: vec![],
        };
        let oom = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let images: Vec<_> = raw_images
            .into_iter()
            .map(|image| {
                // SAFETY: Descriptor matches the runtime image. The no-op callback and
                // external memory preserve runtime ownership until session cleanup.
                let raw = unsafe {
                    hal_device.texture_from_raw(
                        vk::Image::from_raw(image),
                        &hal_desc,
                        Some(Box::new(|| {})),
                        hal::vulkan::TextureMemory::External,
                    )
                };
                // SAFETY: Descriptor and raw image agree; each update clears its target.
                unsafe { device.create_texture_from_hal::<hal::api::Vulkan>(raw, &desc, wgpu::TextureUses::UNINITIALIZED) }
            })
            .collect();
        drop(hal_device);
        let targets = images.iter().map(|image| image.create_view(&Default::default())).collect();
        let painter = egui_wgpu::Renderer::new(device, format, egui_wgpu::RendererOptions::default());
        let timer = (crate::vr_chat::profile_enabled() && device.features().contains(wgpu::Features::TIMESTAMP_QUERY))
            .then(|| GpuTimer::new(device));
        let errors = [
            pollster::block_on(validation.pop()),
            pollster::block_on(internal.pop()),
            pollster::block_on(oom.pop()),
        ];
        if let Some(error) = errors.into_iter().flatten().next() {
            return Err(error.into());
        }
        log::info!(
            "XR Nearby Chat initialized: {width}x{height} {format:?}, GPU timer={}",
            timer.is_some()
        );
        Ok(Self {
            geometry,
            canvas: Canvas {
                images: Default::default(),
                previews: crate::preview::Cache::new(crate::AntiAliasing::None),
                #[cfg(windows)]
                capture: None,
                #[cfg(windows)]
                staged: Default::default(),
                #[cfg(test)]
                egui: egui::Context::default(),
                painter,
                timer,
            },
            targets,
            _images: images,
            swapchain,
            mailbox: None,
        })
    }

    pub(super) fn update(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, mailbox: &Arc<VrPanelMailbox>) -> Result<()> {
        self.canvas.collect_timing(queue);
        #[cfg(windows)]
        if let Some(ms) = self
            .canvas
            .staged
            .timer
            .as_mut()
            .and_then(|timer| timer.collect(queue.get_timestamp_period()))
        {
            // Feed ns for microsecond bins. Most small copies take <1 ms.
            mailbox.capture_stats.upload_gpu.record((ms * 1_000_000.0) as u64);
        }
        #[cfg(windows)]
        mailbox.capture_device.get_or_init(|| device.clone());
        let Some(frame) = mailbox.take() else {
            return Ok(());
        };
        let started = std::time::Instant::now();
        let index = self.swapchain.acquire_image()? as usize;
        self.swapchain.wait_image(xr::Duration::INFINITE)?;
        let Some(target) = self.targets.get(index) else {
            self.swapchain.release_image()?;
            return Err("OpenXR returned an invalid panel image index".into());
        };
        let changed = frame.changed;
        let stamp = frame.produced_us;
        let submitted = std::time::Instant::now();
        self.canvas
            .paint_frame(device, queue, target, frame, self.geometry.pixels, mailbox.alpha());
        self.swapchain.release_image()?;
        mailbox.capture_stats.painted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if changed {
            mailbox.capture_stats.stamp.store(stamp, std::sync::atomic::Ordering::Relaxed);
            mailbox
                .capture_stats
                .submit_us
                .store(submitted.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
            mailbox.capture_stats.fresh.store(true, std::sync::atomic::Ordering::Release);
        }
        self.mailbox = Some(mailbox.clone());
        if crate::vr_chat::profile_enabled() {
            log::info!("XR Nearby Chat update: cpu_ms={:.3}", started.elapsed().as_secs_f64() * 1000.0);
        }
        Ok(())
    }

    pub(super) fn pose(&self, mailbox: &VrPanelMailbox, head: xr::Posef) -> (xr::Posef, bool) {
        if let Some(pointer) = mailbox.pointer() {
            let p = pointer.position;
            let q = pointer.rotation;
            return (
                xr::Posef {
                    position: xr::Vector3f { x: p.x, y: p.y, z: p.z },
                    orientation: xr::Quaternionf {
                        x: q.x,
                        y: q.y,
                        z: q.z,
                        w: q.w,
                    },
                },
                false,
            );
        }
        let [x, y] = mailbox.position();
        let placement = mailbox.placement();
        let head_pos = glam::Vec3::new(head.position.x, head.position.y, head.position.z);
        let head_rot = glam::Quat::from_xyzw(head.orientation.x, head.orientation.y, head.orientation.z, head.orientation.w);
        let offset = glam::Vec3::new(x, y - self.geometry.drop, -(self.geometry.distance + placement.depth));
        let turn = glam::Quat::from_euler(glam::EulerRot::YXZ, placement.yaw, placement.pitch, placement.roll);
        let (position, rotation) = if placement.pinned {
            let (origin, basis) = mailbox.pin_origin().unwrap_or_else(|| {
                mailbox.set_pin_origin(Some((head_pos, head_rot)));
                (head_pos, head_rot)
            });
            (origin + basis * offset, basis * turn)
        } else {
            (offset, turn)
        };
        let (view_pos, view_rot) = if placement.pinned {
            (head_rot.inverse() * (position - head_pos), head_rot.inverse() * rotation)
        } else {
            (position, rotation)
        };
        mailbox.set_view_pose(view_pos, view_rot);
        (
            xr::Posef {
                position: xr::Vector3f {
                    x: position.x,
                    y: position.y,
                    z: position.z,
                },
                orientation: xr::Quaternionf {
                    x: rotation.x,
                    y: rotation.y,
                    z: rotation.z,
                    w: rotation.w,
                },
            },
            placement.pinned,
        )
    }

    pub(super) fn layer<'a>(&'a self, space: &'a xr::Space, pose: xr::Posef, size: Option<[f32; 2]>, alpha: bool, angle: f32) -> Layer<'a> {
        let [width, height] = self.geometry.pixels;
        let [w, h] = size.unwrap_or(self.geometry.metres);
        let sub = xr::SwapchainSubImage::new().swapchain(&self.swapchain).image_rect(xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: 0 },
            extent: xr::Extent2Di {
                width: width as i32,
                height: height as i32,
            },
        });
        let flags = if alpha {
            xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA
        } else {
            xr::CompositionLayerFlags::EMPTY
        };
        if angle >= 0.01 {
            // Placement is the midpoint on the surface. OpenXR wants the
            // centre of the circle, one radius towards the local viewer.
            let radius = w / angle;
            let q = pose.orientation;
            let shift = glam::Quat::from_xyzw(q.x, q.y, q.z, q.w) * glam::Vec3::Z * radius;
            let mut axis = pose;
            axis.position.x += shift.x;
            axis.position.y += shift.y;
            axis.position.z += shift.z;
            Layer::Curved(
                xr::CompositionLayerCylinderKHR::new()
                    .space(space)
                    .layer_flags(flags)
                    .eye_visibility(xr::EyeVisibility::BOTH)
                    .pose(axis)
                    .radius(radius)
                    .central_angle(angle)
                    .aspect_ratio(w / h)
                    .sub_image(sub),
                angle,
            )
        } else {
            Layer::Flat(
                xr::CompositionLayerQuad::new()
                    .space(space)
                    .layer_flags(flags)
                    .eye_visibility(xr::EyeVisibility::BOTH)
                    .pose(pose)
                    .size(xr::Extent2Df { width: w, height: h })
                    .sub_image(sub),
            )
        }
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(mailbox) = &self.mailbox {
            mailbox.set_ready(false);
        }
    }
}

#[cfg(windows)]
#[derive(Default)]
struct Staged {
    texture: Option<(wgpu::Texture, bool)>,
    timer: Option<GpuTimer>,
}

struct Canvas {
    #[cfg(windows)]
    staged: Staged,
    #[cfg(windows)]
    capture: Option<egui::TextureId>,
    #[cfg(test)]
    egui: egui::Context,
    // Complete panels are independent of skipped mailboxes. A weak image
    // reference detects egui_shadow's Arc::make_mut patches without holding
    // a copy of an old atlas or missing a reused allocation.
    images: std::collections::HashMap<egui::TextureId, (std::sync::Weak<egui::ColorImage>, egui::TextureOptions)>,
    previews: crate::preview::Cache,
    painter: egui_wgpu::Renderer,
    timer: Option<GpuTimer>,
}

impl Canvas {
    fn collect_timing(&mut self, queue: &wgpu::Queue) -> Option<f32> {
        let milliseconds = self.timer.as_mut()?.collect(queue.get_timestamp_period())?;
        if crate::vr_chat::profile_enabled() {
            log::info!("XR Nearby Chat update: gpu_pass_ms={milliseconds:.3}");
        }
        Some(milliseconds)
    }

    #[cfg(test)]
    fn paint(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        snapshot: &VrChatSnapshot,
        geometry: &VrPanelGeometry,
    ) {
        let pixels = geometry.pixels;
        let density = pixels[0] as f32 / 640.0;
        let points = egui::vec2(pixels[0] as f32 / density, pixels[1] as f32 / density);
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, points)),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .expect("root viewport")
            .native_pixels_per_point = Some(density);
        let output = self.egui.run_ui(input, |ui| draw(ui, snapshot, geometry.text_scale));
        let frame = VrPanelFrame::new(&self.egui, output);
        self.paint_frame(device, queue, target, frame, pixels, false);
    }

    fn paint_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        frame: VrPanelFrame,
        pixels: [u32; 2],
        alpha: bool,
    ) {
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: pixels,
            pixels_per_point: frame.pixels_per_point,
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        #[cfg(windows)]
        let mut measured = false;
        #[cfg(windows)]
        if let Some((sample, linear)) = frame.sample
            && let Some(texture) = (match sample {
                crate::xr_share::Sample::Gpu(imported) => {
                    self.staged.texture = None;
                    imported.bind(device, queue)
                }
                crate::xr_share::Sample::Cpu(upload) => {
                    let timer = (crate::xr_metrics::ENABLED.load(std::sync::atomic::Ordering::Relaxed)
                        && device.features().contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS))
                    .then(|| self.staged.timer.get_or_insert_with(|| GpuTimer::new(device)))
                    .filter(|timer| timer.pending.is_none());
                    if let Some(t) = &timer {
                        encoder.write_timestamp(&t.queries, 0);
                    }
                    let texture = upload.encode(device, &mut encoder, &mut self.staged.texture, linear);
                    if let Some(t) = timer {
                        encoder.write_timestamp(&t.queries, 1);
                        encoder.resolve_query_set(&t.queries, 0..2, &t.resolve, 0);
                        encoder.copy_buffer_to_buffer(&t.resolve, 0, &t.read, 0, 16);
                        measured = true;
                    }
                    texture
                }
            })
        {
            let view = texture.create_view(&Default::default());
            let filter = if linear {
                wgpu::FilterMode::Linear
            } else {
                wgpu::FilterMode::Nearest
            };
            if let Some(id) = self.capture {
                self.painter.update_egui_texture_from_wgpu_texture(device, &view, filter, id);
            } else {
                // A dedicated application canvas has one user texture. All
                // other images (font atlas, icons) are managed by egui.
                let id = self.painter.register_native_texture(device, &view, filter);
                debug_assert_eq!(id, egui::TextureId::User(0));
                self.capture = Some(id);
            }
        }
        let mut primitives = frame.primitives;
        if frame.hosted {
            // Free even when the frame carrying a free list was superseded.
            self.images.retain(|id, _| {
                let used = frame.textures.set.contains_key(id);
                if !used {
                    self.painter.free_texture(id);
                }
                used
            });
        }
        for (id, deltas) in &frame.textures.set {
            for delta in deltas {
                if frame.hosted {
                    let egui::ImageData::Color(image) = &delta.image;
                    let weak = std::sync::Arc::downgrade(image);
                    if self
                        .images
                        .get(id)
                        .is_some_and(|(prev, opts)| prev.ptr_eq(&weak) && *opts == delta.options)
                    {
                        continue;
                    }
                    self.images.insert(*id, (weak, delta.options));
                }
                self.painter.update_texture(device, queue, *id, delta);
            }
        }
        if frame.hosted {
            // Use the native preview conversion. Desktop-only glass, label
            // markers and camera callbacks cannot sample the eye mirror.
            self.previews.render(
                crate::preview::Shower::Outside(0),
                device,
                queue,
                &mut encoder,
                &mut self.painter,
                &mut primitives,
                frame.pixels_per_point,
            );
        }
        primitives.retain(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(mesh) => self.painter.texture(&mesh.texture_id).is_some(),
            egui::epaint::Primitive::Callback(cb) => cb.callback.is::<egui_wgpu::Callback>(),
        });
        let mut commands = self.painter.update_buffers(device, queue, &mut encoder, &primitives, &screen);
        let timer = self.timer.as_mut().filter(|timer| timer.pending.is_none());
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("XR Nearby Chat panel"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(if alpha { wgpu::Color::TRANSPARENT } else { wgpu::Color::BLACK }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    timestamp_writes: timer.as_ref().map(|timer| wgpu::RenderPassTimestampWrites {
                        query_set: &timer.queries,
                        beginning_of_pass_write_index: Some(0),
                        end_of_pass_write_index: Some(1),
                    }),
                    ..Default::default()
                })
                .forget_lifetime();
            self.painter.render(&mut pass, &primitives, &screen);
        }
        if let Some(timer) = timer.as_ref() {
            encoder.resolve_query_set(&timer.queries, 0..2, &timer.resolve, 0);
            encoder.copy_buffer_to_buffer(&timer.resolve, 0, &timer.read, 0, 16);
        }
        commands.push(encoder.finish());
        queue.submit(commands);
        #[cfg(windows)]
        if measured && let Some(t) = &mut self.staged.timer {
            t.map();
        }
        if let Some(timer) = timer {
            timer.map();
        }
        for id in &frame.textures.free {
            self.painter.free_texture(id);
        }
    }
}

#[cfg(test)]
fn draw(ui: &mut egui::Ui, snapshot: &VrChatSnapshot, scale: f32) {
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(snapshot.background).inner_margin(14))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(&snapshot.title)
                    .size(23.0 * scale)
                    .strong()
                    .color(snapshot.foreground),
            );
            ui.separator();
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                for row in &snapshot.rows {
                    if ui.available_height() < 22.0 * scale {
                        break;
                    }
                    let mut job = egui::text::LayoutJob::default();
                    let font_id = egui::FontId::proportional(20.0 * scale);
                    job.append(
                        &row.prefix,
                        0.0,
                        egui::TextFormat {
                            font_id: font_id.clone(),
                            color: row.name_color,
                            ..Default::default()
                        },
                    );
                    job.append(
                        &row.text,
                        0.0,
                        egui::TextFormat {
                            font_id,
                            color: row.text_color,
                            italics: row.italic,
                            ..Default::default()
                        },
                    );
                    ui.add(egui::Label::new(job).wrap().selectable(false));
                }
            });
        });
}

struct GpuTimer {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    pending: Option<mpsc::Receiver<bool>>,
}

impl GpuTimer {
    fn new(device: &wgpu::Device) -> Self {
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("XR Nearby Chat timestamps"),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("XR Nearby Chat timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            read: buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
            pending: None,
        }
    }

    fn map(&mut self) {
        let (sender, receiver) = mpsc::sync_channel(1);
        self.read.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.try_send(result.is_ok());
        });
        self.pending = Some(receiver);
    }

    fn collect(&mut self, period: f32) -> Option<f32> {
        let ready = self.pending.as_ref()?.try_recv().ok()?;
        self.pending = None;
        if ready {
            let stamps = self
                .read
                .slice(..)
                .get_mapped_range()
                .ok()
                .map(|bytes| crate::readback::u64_array::<2>(&bytes));
            self.read.unmap();
            stamps.map(|stamps| crate::readback::elapsed_gpu_ms(&stamps, 0, 1, period))
        } else {
            None
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vr_chat_panel_headless_updates() {
        let _gpu = crate::test_gpu::lock();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            eprintln!("XR panel headless measurement skipped: no graphics adapter");
            return;
        };
        let timing = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: if timing {
                wgpu::Features::TIMESTAMP_QUERY
            } else {
                wgpu::Features::empty()
            },
            ..Default::default()
        }))
        .expect("headless panel device");
        let geometry = VrPanelGeometry {
            pixels: [1280, 640],
            metres: [0.96, 0.48],
            distance: 1.5,
            drop: 0.32,
            text_scale: 1.0,
        };
        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let target = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("Test Nearby Chat render target"),
                size: wgpu::Extent3d {
                    width: geometry.pixels[0],
                    height: geometry.pixels[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let mut canvas = Canvas {
            images: Default::default(),
            previews: crate::preview::Cache::new(crate::AntiAliasing::None),
            #[cfg(windows)]
            capture: None,
            #[cfg(windows)]
            staged: Default::default(),
            egui: egui::Context::default(),
            painter: egui_wgpu::Renderer::new(&device, format, Default::default()),
            timer: timing.then(|| GpuTimer::new(&device)),
        };
        if std::env::var_os("AURORA_XR_PANEL_BENCH").is_some() {
            let targets: Vec<_> = (0..2)
                .map(|_| {
                    device
                        .create_texture(&wgpu::TextureDescriptor {
                            label: Some("Application timing"),
                            size: wgpu::Extent3d {
                                width: 2560,
                                height: 1920,
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format,
                            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                            view_formats: &[],
                        })
                        .create_view(&Default::default())
                })
                .collect();
            let mut texture = canvas.egui.load_texture(
                "test",
                egui::ColorImage::filled([1920, 1080], egui::Color32::WHITE),
                egui::TextureOptions::LINEAR,
            );
            for count in [1, 2] {
                let mut cpu = 0.;
                let mut gpu = 0.;
                for i in 0..26 {
                    for target in targets.iter().take(count) {
                        let image = egui::ColorImage::filled([1920, 1080], egui::Color32::from_gray(i));
                        let begin = std::time::Instant::now();
                        texture.set(image, egui::TextureOptions::LINEAR);
                        let mut input = egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640., 480.))),
                            ..Default::default()
                        };
                        input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(4.);
                        let out = canvas.egui.run_ui(input, |ui| {
                            ui.painter().image(
                                texture.id(),
                                egui::Rect::from_min_size(egui::pos2(10., 80.), egui::vec2(620., 349.)),
                                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                                egui::Color32::WHITE,
                            );
                        });
                        canvas.paint_frame(&device, &queue, target, VrPanelFrame::new(&canvas.egui, out), [2560, 1920], false);
                        let elapsed = begin.elapsed().as_secs_f64();
                        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                        let pass = canvas.collect_timing(&queue).unwrap_or_default();
                        if i >= 2 {
                            cpu += elapsed * 1000.;
                            gpu += f64::from(pass);
                        }
                    }
                }
                eprintln!(
                    "Apps Vulkan {} count={count} timing={timing} mean_cpu_through_submit_ms={:.3} mean_pass_gpu_ms={:.3}",
                    adapter.get_info().name,
                    cpu / 24.,
                    gpu / 24.
                );
            }
        }
        let mut snapshot = VrChatSnapshot {
            title: "Nearby Chat".into(),
            background: egui::Color32::from_gray(25),
            foreground: egui::Color32::WHITE,
            rows: (0..8)
                .map(|i| crate::VrChatRow {
                    prefix: format!("[12:34] Demo resident {i}: "),
                    text: "I can see the plaza from here.".into(),
                    name_color: egui::Color32::LIGHT_BLUE,
                    text_color: egui::Color32::WHITE,
                    italic: false,
                })
                .collect(),
        };
        // Warm the atlas and driver before measuring independent message updates.
        let mut cpu_ms = 0.0;
        let mut gpu_ms = 0.0;
        let mut gpu_samples = 0;
        for i in 0..=32 {
            snapshot.rows[0].text = format!("Incoming demo message {i}.");
            let start = std::time::Instant::now();
            canvas.paint(&device, &queue, &target, &snapshot, &geometry);
            let update_ms = start.elapsed().as_secs_f64() * 1000.0;
            // Tests may wait for a timestamp. The production renderer never waits here.
            device.poll(wgpu::PollType::wait_indefinitely()).expect("panel pass completed");
            let gpu = canvas.collect_timing(&queue);
            if i != 0 {
                cpu_ms += update_ms;
                if let Some(gpu) = gpu {
                    gpu_ms += f64::from(gpu);
                    gpu_samples += 1;
                }
            }
        }
        if timing {
            assert_eq!(gpu_samples, 32);
        }
        let adapter = adapter.get_info();
        eprintln!(
            "XR headless panel: adapter={} backend={:?} disabled_passes=0 static_passes_after_initial=0 updates=32 mean_cpu_ms={:.3} mean_gpu_pass_ms={:?}",
            adapter.name,
            adapter.backend,
            cpu_ms / 32.0,
            (gpu_samples != 0).then(|| gpu_ms / f64::from(gpu_samples))
        );
        let mut draft = String::new();
        let editor = egui::Id::unique("xr-panel-test-editor");
        for activity in ["scroll", "keyboard"] {
            let mut gpu_ms = 0.0;
            let mut gpu_samples = 0;
            for frame in 0..=32 {
                let mut input = egui::RawInput {
                    screen_rect: Some(geometry.rect()),
                    ..Default::default()
                };
                input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(2.0);
                if activity == "scroll" {
                    input.events.extend([
                        egui::Event::PointerMoved(egui::pos2(120.0, 120.0)),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Line,
                            delta: egui::vec2(0.0, if frame % 2 == 0 { 2.0 } else { -1.0 }),
                            modifiers: egui::Modifiers::NONE,
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Wheel,
                        },
                    ]);
                } else {
                    canvas.egui.memory_mut(|memory| memory.request_focus(editor));
                    input.events.push(egui::Event::Text("a".into()));
                }
                let out = canvas.egui.run_ui(input, |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                            for n in 0..40 {
                                ui.label(format!("[12:34] Demo resident: Message {n} from the plaza"));
                            }
                        });
                        ui.add(egui::TextEdit::singleline(&mut draft).id(editor));
                    });
                });
                let painted = VrPanelFrame::new(&canvas.egui, out);
                canvas.paint_frame(&device, &queue, &target, painted, geometry.pixels, false);
                device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .expect("interactive panel pass completed");
                let gpu = canvas.collect_timing(&queue);
                if frame != 0
                    && let Some(gpu) = gpu
                {
                    gpu_ms += f64::from(gpu);
                    gpu_samples += 1;
                }
            }
            if timing {
                assert_eq!(gpu_samples, 32);
            }
            eprintln!(
                "XR headless panel activity={activity} renders=32 mean_gpu_pass_ms={:?}",
                (gpu_samples != 0).then(|| gpu_ms / f64::from(gpu_samples))
            );
        }

        // Native painters receive a complete image set, even across skipped
        // frames. Test repeat, replacement and eviction on the Vulkan device.
        let id = egui::TextureId::Managed(555);
        let mut image =
            egui::epaint::ImageDelta::full(egui::ColorImage::filled([8, 8], egui::Color32::WHITE), egui::TextureOptions::LINEAR);
        let native = egui::Context::default();
        for i in 0..4 {
            if i == 2 {
                let egui::ImageData::Color(bitmap) = &mut image.image;
                std::sync::Arc::make_mut(bitmap).pixels[0] = egui::Color32::BLACK;
            }
            let output = native.run_ui(Default::default(), |ui| {
                if i < 3 {
                    ui.painter().image(
                        id,
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(32., 32.)),
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        egui::Color32::WHITE,
                    );
                }
            });
            let mut drawing = VrPanelFrame::new(&native, output);
            drawing.textures.clear();
            drawing.native_images(|key| (key == id).then(|| image.clone()));
            canvas.paint_frame(&device, &queue, &target, drawing, geometry.pixels, false);
            assert_eq!(canvas.images.contains_key(&id), i < 3);
            assert_eq!(canvas.painter.texture(&id).is_some(), i < 3);
        }
    }
}
