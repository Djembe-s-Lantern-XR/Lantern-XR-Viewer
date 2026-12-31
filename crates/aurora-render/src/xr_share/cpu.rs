//! Opt-in CPU capture uploads. D3D readback and all pixel writes stay on
//! the capture worker. The panel only records a copy in its existing pass.
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use super::Sample;

// Worker, pending panel and in-flight GPU copy. Size changes reuse the
// same three credits, so repeatedly resizing cannot grow the upload ring.
const CAPACITY: usize = 3;
type Credit = Option<wgpu::Buffer>;

pub struct Uploads {
    device: wgpu::Device,
    free: Receiver<Credit>,
    give_back: SyncSender<Credit>,
    row: Vec<u32>,
}

#[derive(Debug)]
pub struct Upload {
    device: wgpu::Device,
    buffer: Credit,
    give_back: SyncSender<Credit>,
    extent: wgpu::Extent3d,
    pitch: u32,
}

fn layout([width, height]: [usize; 2]) -> Option<(u32, u64)> {
    if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
        return None;
    }
    let pitch = (width as u32 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let bytes = u64::from(pitch) * height as u64;
    // Large desktops retain the original compatibility path.
    (bytes <= 40 * 1024 * 1024).then_some((pitch, bytes))
}

fn opaque_bgra(src: &[u8], dst: &mut [u32]) {
    for (pixel, bytes) in dst.iter_mut().zip(src.as_chunks::<4>().0) {
        *pixel = u32::from_le_bytes(*bytes) | 0xff00_0000;
    }
}

impl Uploads {
    pub fn new(device: wgpu::Device) -> Self {
        let (give_back, free) = sync_channel(CAPACITY);
        for _ in 0..CAPACITY {
            give_back.try_send(None).expect("one credit per upload slot");
        }
        Self {
            device,
            free,
            give_back,
            row: Vec::new(),
        }
    }

    pub fn supports(&self, size: [usize; 2]) -> bool {
        layout(size).is_some_and(|(_, bytes)| bytes <= self.device.limits().max_buffer_size)
    }

    /// None means all slots are busy. Skip this arrival without a map or a wait.
    pub fn acquire(&mut self, size: [usize; 2]) -> Option<Upload> {
        let (pitch, bytes) = layout(size)?;
        let previous = self.free.try_recv().ok()?;
        let buffer = previous.filter(|b| b.size() == bytes).unwrap_or_else(|| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("XR CPU capture upload"),
                size: bytes,
                usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: true,
            })
        });
        Some(Upload {
            device: self.device.clone(),
            buffer: Some(buffer),
            give_back: self.give_back.clone(),
            extent: wgpu::Extent3d {
                width: size[0] as u32,
                height: size[1] as u32,
                depth_or_array_layers: 1,
            },
            pitch,
        })
    }

    pub fn fill<'a>(&mut self, upload: Upload, mut read_row: impl FnMut(usize) -> &'a [u8]) -> Option<Sample> {
        let width = upload.extent.width as usize;
        self.row.resize(width, 0);
        {
            let mut mapped = upload.buffer.as_ref()?.get_mapped_range_mut(..).ok()?;
            for y in 0..upload.extent.height as usize {
                let row = read_row(y);
                if row.len() != width * 4 {
                    return None;
                }
                opaque_bgra(row, &mut self.row);
                let offset = y * upload.pitch as usize;
                mapped
                    .slice(offset..offset + width * 4)
                    .copy_from_slice(bytemuck::cast_slice(&self.row));
            }
        }
        Some(Sample::Cpu(upload))
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        // A newer frame replaced this one before it reached the renderer.
        if let Some(buffer) = self.buffer.take() {
            let _ = self.give_back.try_send(Some(buffer));
        }
    }
}

impl Upload {
    /// Return a view to register only if the UI binding changed.
    pub(crate) fn encode(
        mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        cached: &mut Option<(wgpu::Texture, bool)>,
        linear: bool,
    ) -> Option<wgpu::Texture> {
        if &self.device != device {
            return None;
        }
        let buffer = self.buffer.take()?;
        buffer.unmap();
        let recreate = cached.as_ref().is_none_or(|(t, _)| t.size() != self.extent);
        if recreate {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("XR CPU capture panel"),
                size: self.extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Bgra8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            *cached = Some((texture, linear));
        }
        let (texture, filter) = cached.as_mut()?;
        encoder.copy_buffer_to_texture(
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.pitch),
                    rows_per_image: None,
                },
            },
            texture.as_image_copy(),
            self.extent,
        );
        let give_back = self.give_back.clone();
        let returned = buffer.clone();
        encoder.map_buffer_on_submit(&buffer, wgpu::MapMode::Write, .., move |result| {
            let _ = give_back.try_send(result.ok().map(|()| returned));
        });
        let bind = recreate || *filter != linear;
        *filter = linear;
        bind.then(|| texture.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_upload_pitch_and_limits() {
        assert_eq!(layout([65, 2]), Some((512, 1024)));
        assert_eq!(layout([1920, 1080]), Some((7680, 8294400)));
        assert_eq!(layout([2560, 1440]), Some((10240, 14745600)));
        assert!(layout([3840, 2160]).is_some());
        assert!(layout([8192, 8192]).is_none());
        assert!(layout([0, 10]).is_none());
    }

    #[test]
    fn capture_upload_preserves_bgra_and_forces_opaque_like_egui() {
        let mut row = [0; 2];
        opaque_bgra(&[5, 10, 15, 0, 230, 140, 80, 35], &mut row);
        assert_eq!(row, [0xff0f0a05, 0xff508ce6]);
    }

    #[test]
    fn capture_upload_gpu_is_bounded_and_reuses_completed_buffers() {
        let _gpu = crate::test_gpu::lock();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
            eprintln!("XR upload skipped without Vulkan");
            return;
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let mut pool = Uploads::new(device.clone());
        let held = (0..CAPACITY).map(|_| pool.acquire([65, 2]).unwrap()).collect::<Vec<_>>();
        assert!(pool.acquire([65, 2]).is_none());
        drop(held);
        let mut cached = None;
        for (width, linear, bind) in [
            (65, true, true),
            (65, true, false),
            (65, false, true),
            (77, false, true),
            (77, false, false),
        ] {
            let row = vec![43; width * 4];
            let next = pool.acquire([width, 2]).unwrap();
            let Some(Sample::Cpu(frame)) = pool.fill(next, |_| &row) else {
                panic!("upload mapping failed")
            };
            let mut encoder = device.create_command_encoder(&Default::default());
            assert_eq!(frame.encode(&device, &mut encoder, &mut cached, linear).is_some(), bind);
            queue.submit([encoder.finish()]);
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        }
        let all = (0..CAPACITY).filter_map(|_| pool.acquire([77, 2])).collect::<Vec<_>>();
        assert_eq!(all.len(), CAPACITY);
    }
}
