//! Headset-only, after grading and desktop presentation. No camera access.
use crate::{SpatialPose, pipeline_cache::CachedPipelines};
use glam::Mat4;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed},
};
pub static HAPTIC: AtomicUsize = AtomicUsize::new(0);
pub static ENCODE_US: AtomicU64 = AtomicU64::new(0);
pub static TRIANGLES: AtomicUsize = AtomicUsize::new(0);
pub static COUNT: AtomicUsize = AtomicUsize::new(0);
#[derive(Default, Clone, Copy, Debug)]
pub struct Tracking {
    pub head: Option<SpatialPose>,
    pub stage: bool,
    pub epoch: u64,
    pub revision: u64,
    pub correction: SpatialPose,
    pub lost: u64,
}
#[derive(Debug)]
pub struct Mesh {
    pub vertices: Vec<[f32; 7]>,
    pub count: usize,
    pub epoch: u64,
    pub revision: u64,
}
static MASK: Mutex<Option<Arc<Mesh>>> = Mutex::new(None);
#[cfg(not(target_os = "macos"))]
pub(crate) fn active(t: Tracking) -> bool {
    t.head.is_some()
        && MASK.try_lock().ok().is_some_and(|m| {
            m.as_ref()
                .is_some_and(|m| m.epoch == t.epoch && m.revision == t.revision && m.count > 0)
        })
}
/// A recreated session may invalidate the render-side copy independently.
/// A busy renderer is not evidence of loss. Try again on the next frame.
pub fn current(t: Tracking) -> bool {
    MASK.try_lock()
        .map_or(true, |m| m.as_ref().is_some_and(|m| m.epoch == t.epoch && m.revision == t.revision))
}
pub fn publish(mesh: Option<Mesh>) {
    *MASK.lock().unwrap() = mesh.map(Arc::new);
}

const SHADER: &str = r#"
@group(0) @binding(0) var<uniform> transform: mat4x4f;
struct Out { @builtin(position) p:vec4f, @location(0) rgba:vec4f }
@vertex fn vs(@location(0) xyz:vec3f,@location(1) rgba:vec4f)->Out {
    return Out(transform*vec4f(xyz,1.0),rgba);
}
@fragment fn fs(in:Out)->@location(0) vec4f {
    // A chroma mask must output either the key or the original scene. Fractional
 // coverage uses a fixed Bayer pattern rather than a halo of mixed colours.
 if (in.rgba.a < 1.0) {
   let rank = array<u32,16>(0u,8u,2u,10u,12u,4u,14u,6u,3u,11u,1u,9u,15u,7u,13u,5u);
   let cell = (u32(in.p.x) & 3u) + 4u * (u32(in.p.y) & 3u);
   if (in.rgba.a * 16.0 <= f32(rank[cell]) + 0.5) {discard;}
 }
 let c=in.rgba.rgb;
    let linear=select(c/12.92,pow((c+0.055)/1.055,vec3f(2.4)),c>vec3f(0.04045));
    return vec4f(linear,1.0);
}
"#;

#[derive(Default)]
pub(crate) struct Overlay(Option<Draw>, bool);
struct Draw {
    pipeline: wgpu::RenderPipeline,
    eyes: [(wgpu::Buffer, wgpu::BindGroup); 2],
    vertices: wgpu::Buffer,
    mesh: Arc<Mesh>,
}
fn upload(d: &wgpu::Device, m: &Mesh) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Desk masks"),
        contents: bytemuck::cast_slice(&m.vertices),
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
    })
}
impl Draw {
    fn new(d: &wgpu::Device, format: wgpu::TextureFormat, m: Arc<Mesh>) -> Self {
        let shader = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = d.create_render_pipeline_cached(&wgpu::RenderPipelineDescriptor {
            label: Some("Desk masks"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 28,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x4],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let layout = pipeline.get_bind_group_layout(0);
        let eyes = std::array::from_fn(|_| {
            let b = d.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let g = d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: b.as_entire_binding(),
                }],
            });
            (b, g)
        });
        Self {
            pipeline,
            eyes,
            vertices: upload(d, &m),
            mesh: m,
        }
    }
}
pub(crate) fn matrix(p: SpatialPose) -> Mat4 {
    Mat4::from_rotation_translation(p.rotation, p.position)
}
impl Overlay {
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn separate() -> Self {
        Self(None, true)
    }
    pub fn render(
        &mut self,
        d: &wgpu::Device,
        q: &wgpu::Queue,
        targets: [&wgpu::Texture; 2],
        sample: Tracking,
        project: impl FnOnce() -> Option<[Mat4; 2]>,
    ) -> bool {
        let Some(mesh) = MASK
            .try_lock()
            .ok()
            .and_then(|m| m.clone())
            .filter(|m| m.epoch == sample.epoch && m.revision == sample.revision && sample.head.is_some() && !m.vertices.is_empty())
        else {
            if TRIANGLES.load(Relaxed) != 0 {
                TRIANGLES.store(0, Relaxed);
                COUNT.store(0, Relaxed);
                ENCODE_US.store(0, Relaxed);
            }
            return false;
        };
        let start = std::time::Instant::now();
        let Some(matrices) = project() else { return false };
        self.draw(d, q, targets, matrices, &mesh, None);
        TRIANGLES.store(mesh.vertices.len() / 3, Relaxed);
        COUNT.store(mesh.count, Relaxed);
        ENCODE_US.store(start.elapsed().as_micros() as u64, Relaxed);
        true
    }
    pub(crate) fn draw(
        &mut self,
        d: &wgpu::Device,
        q: &wgpu::Queue,
        targets: [&wgpu::Texture; 2],
        matrices: [Mat4; 2],
        mesh: &Arc<Mesh>,
        timer: Option<&wgpu::QuerySet>,
    ) {
        let draw = self.0.get_or_insert_with(|| Draw::new(d, targets[0].format(), mesh.clone()));
        if !Arc::ptr_eq(&draw.mesh, mesh) {
            let bytes = bytemuck::cast_slice(&mesh.vertices);
            if draw.vertices.size() >= bytes.len() as u64 {
                q.write_buffer(&draw.vertices, 0, bytes)
            } else {
                draw.vertices = upload(d, mesh)
            }
            draw.mesh = mesh.clone();
        }
        let mut encoder = d.create_command_encoder(&Default::default());
        for (i, target) in targets.into_iter().enumerate() {
            let view = target.create_view(&Default::default());
            let (buf, group) = &draw.eyes[i];
            q.write_buffer(buf, 0, bytemuck::bytes_of(&matrices[i]));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Physical workspace"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if self.1 {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: timer.map(|query_set| wgpu::RenderPassTimestampWrites {
                    query_set,
                    beginning_of_pass_write_index: (i == 0).then_some(0),
                    end_of_pass_write_index: (i == 1).then_some(1),
                }),
                ..Default::default()
            });
            pass.set_pipeline(&draw.pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.set_vertex_buffer(0, draw.vertices.slice(..));
            pass.draw(0..mesh.vertices.len() as u32, 0..1);
        }
        q.submit([encoder.finish()]);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_portal_stereo_key_and_timing() {
        let _lock = crate::test_gpu::lock();
        let instance = wgpu::Instance::default();
        let Ok(a) = pollster::block_on(instance.request_adapter(&Default::default())) else {
            return;
        };
        let features = a.features() & wgpu::Features::TIMESTAMP_QUERY;
        let (d, q) = pollster::block_on(a.request_device(&wgpu::DeviceDescriptor {
            required_features: features,
            ..Default::default()
        }))
        .unwrap();
        let benchmark = std::env::var_os("LANTERN_PORTAL_BENCH").is_some();
        let size = if benchmark { 2048 } else { 128 };
        let textures = [0, 1].map(|_| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
        });
        let targets = [&textures[0], &textures[1]];
        let timer = (!features.is_empty()).then(|| {
            d.create_query_set(&wgpu::QuerySetDescriptor {
                label: None,
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            })
        });
        let resolved = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 256,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: crate::readback::readback_size(768),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut overlay = Overlay::default();
        let matrices = [0., 0.6].map(|x| Mat4::from_translation(glam::vec3(x, 0., 0.)));
        for count in [0, 1, 5, 10] {
            let mut vertices = Vec::new();
            for i in 0..count {
                let x = if i == 0 { 0. } else { (i % 3) as f32 * 0.28 - 0.35 };
                let y = if i == 0 { 0. } else { 0.26 + (i / 3) as f32 * 0.18 };
                for [u, v] in [[-1., -1.], [1., -1.], [1., 1.], [1., 1.], [-1., 1.], [-1., -1.]] {
                    vertices.push([x + u * 0.14, y + v * 0.08, 0.5, 0., 0., 180. / 255., 1.])
                }
            }
            let mesh = Arc::new(Mesh {
                vertices,
                count,
                epoch: 0,
                revision: 0,
            });
            let mut cpu = vec![];
            let mut gpu = vec![];
            for _ in 0..if benchmark { 33 } else { 1 } {
                let start = std::time::Instant::now();
                if count == 0 {
                    overlay.render(&d, &q, targets, Tracking::default(), || None);
                } else {
                    overlay.draw(&d, &q, targets, matrices, &mesh, timer.as_ref());
                }
                cpu.push(start.elapsed().as_nanos() as u64);
                if count == 0 {
                    continue;
                }
                let mut enc = d.create_command_encoder(&Default::default());
                if let Some(t) = &timer {
                    enc.resolve_query_set(t, 0..2, &resolved, 0);
                    enc.copy_buffer_to_buffer(&resolved, 0, &read, 0, 16);
                }
                for (i, t) in targets.iter().enumerate() {
                    let mut src = t.as_image_copy();
                    src.origin.x = size / 2;
                    src.origin.y = size / 2;
                    enc.copy_texture_to_buffer(
                        src,
                        wgpu::TexelCopyBufferInfo {
                            buffer: &read,
                            layout: wgpu::TexelCopyBufferLayout {
                                offset: (i as u64 + 1) * 256,
                                bytes_per_row: Some(256),
                                rows_per_image: None,
                            },
                        },
                        wgpu::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                q.submit([enc.finish()]);
                read.map_async(wgpu::MapMode::Read, .., |r| r.unwrap());
                d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let data = read.get_mapped_range(..).unwrap();
                assert_eq!(&data[256..260], &[0, 0, 180, 255]);
                assert_ne!(&data[512..516], &data[256..260]);
                let ts: &[u64] = bytemuck::cast_slice(&data[0..16]);
                gpu.push((ts[1].saturating_sub(ts[0]) as f32 * q.get_timestamp_period()) as u64);
                drop(data);
                read.unmap();
            }
            cpu.sort();
            gpu.sort();
            println!(
                "portal bench {} size={} count={} CPU_ns={} GPU_ns={:?}",
                a.get_info().name,
                size,
                count,
                cpu[cpu.len() / 2],
                gpu.get(gpu.len() / 2)
            );
        }
    }
}
