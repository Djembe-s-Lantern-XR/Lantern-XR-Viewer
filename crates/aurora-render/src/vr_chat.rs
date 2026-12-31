//! Panel geometry and a latest-frame handoff that retains skipped atlas changes.

#[derive(Clone, Debug, PartialEq)]
pub struct VrChatRow {
    pub prefix: String,
    pub text: String,
    pub name_color: egui::Color32,
    pub text_color: egui::Color32,
    pub italic: bool,
}

#[derive(Debug, PartialEq)]
pub struct VrChatSnapshot {
    pub title: String,
    pub background: egui::Color32,
    pub foreground: egui::Color32,
    pub rows: Vec<VrChatRow>,
}

pub fn profile_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("AURORA_VR_CHAT_PROFILE").is_some_and(|value| value == "1"))
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
pub(crate) fn profile_frame(wall: std::time::Duration, eyes: Option<(f32, f32)>) {
    use std::cell::RefCell;
    #[derive(Default)]
    struct Batch {
        frames: usize,
        cpu_ms: f64,
        gpu_ms: f64,
        gpu_samples: usize,
    }
    thread_local! {
        static BATCH: RefCell<Batch> = RefCell::new(Batch::default());
    }
    BATCH.with_borrow_mut(|batch| {
        batch.frames += 1;
        batch.cpu_ms += wall.as_secs_f64() * 1000.0;
        if let Some((left, right)) = eyes {
            batch.gpu_ms += f64::from(left + right);
            batch.gpu_samples += 1;
        }
        if batch.frames == 180 {
            let eyes_ms = (batch.gpu_samples != 0).then(|| batch.gpu_ms / batch.gpu_samples as f64);
            log::info!(
                "XR chat comparison: frames={} render_submit_wall_ms={:.3} eye_gpu_ms={eyes_ms:?} eye_gpu_samples={}",
                batch.frames,
                batch.cpu_ms / batch.frames as f64,
                batch.gpu_samples
            );
            *batch = Batch::default();
        }
    });
}

#[derive(Clone, Debug)]
pub struct VrPanelGeometry {
    pub pixels: [u32; 2],
    pub metres: [f32; 2],
    pub distance: f32,
    pub drop: f32,
    pub text_scale: f32,
}

impl VrPanelGeometry {
    pub fn from_env() -> Self {
        Self::for_window("AURORA_VR_CHAT")
    }

    pub fn for_window(prefix: &str) -> Self {
        Self::with_dimensions(prefix, [0.96, 0.48])
    }

    pub fn with_dimensions(prefix: &str, defaults: [f32; 2]) -> Self {
        let value = |key, fallback, low, high| {
            std::env::var(format!("{prefix}_{key}"))
                .ok()
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|value| (low..=high).contains(value))
                .unwrap_or(fallback)
        };
        Self {
            pixels: [
                value("WIDTH_PX", 1280.0, 512.0, 2048.0) as u32,
                value("HEIGHT_PX", 640.0, 256.0, 1536.0) as u32,
            ],
            metres: [value("WIDTH_M", defaults[0], 0.35, 1.8), value("HEIGHT_M", defaults[1], 0.18, 1.0)],
            distance: value("DISTANCE_M", 1.5, 0.7, 3.0),
            drop: value("DROP_M", 0.32, 0.0, 0.8),
            text_scale: value("TEXT_SCALE", 1.0, 0.75, 2.0),
        }
    }
}

impl VrPanelGeometry {
    pub fn pixels_per_point(&self) -> f32 {
        self.pixels[0] as f32 / 640.0
    }

    pub fn rect(&self) -> egui::Rect {
        let [width, height] = self.pixels;
        let scale = self.pixels_per_point();
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32 / scale, height as f32 / scale))
    }
}

#[derive(Debug)]
pub struct VrPanelFrame {
    pub produced_us: u64,
    pub changed: bool,
    pub(crate) hosted: bool,
    #[cfg(windows)]
    pub sample: Option<(crate::xr_share::Sample, bool)>,
    pub(crate) primitives: Vec<egui::epaint::ClippedPrimitive>,
    pub(crate) pixels_per_point: f32,
    pub(crate) textures: egui::TexturesDelta,
}

impl VrPanelFrame {
    pub fn new(ctx: &egui::Context, output: egui::FullOutput) -> Self {
        Self {
            produced_us: 0,
            changed: false,
            hosted: false,
            #[cfg(windows)]
            sample: None,
            primitives: ctx.tessellate(output.shapes, output.pixels_per_point),
            pixels_per_point: output.pixels_per_point,
            textures: output.textures_delta,
        }
    }

    /// Map an already reflowed logical viewport into the fixed resolution
    /// XR image. The physical quad and pointer use the inverse mapping.
    pub fn fit_viewport(&mut self, layout: [u32; 2], target: [u32; 2]) {
        if layout == target {
            return;
        }
        let s = egui::vec2(target[0] as f32 / layout[0] as f32, target[1] as f32 / layout[1] as f32);
        let scale = |p: egui::Pos2| egui::pos2(p.x * s.x, p.y * s.y);
        for clipped in &mut self.primitives {
            clipped.clip_rect = egui::Rect::from_min_max(scale(clipped.clip_rect.min), scale(clipped.clip_rect.max));
            if let egui::epaint::Primitive::Mesh(mesh) = &mut clipped.primitive {
                for v in &mut mesh.vertices {
                    v.pos = scale(v.pos);
                }
            } else if let egui::epaint::Primitive::Callback(cb) = &mut clipped.primitive {
                cb.rect = egui::Rect::from_min_max(scale(cb.rect.min), scale(cb.rect.max));
            }
        }
    }
    pub fn opacity(&mut self, alpha: f32) {
        if alpha < 1. {
            for primitive in &mut self.primitives {
                if let egui::epaint::Primitive::Mesh(mesh) = &mut primitive.primitive {
                    for vertex in &mut mesh.vertices {
                        vertex.color = vertex.color.gamma_multiply(alpha);
                    }
                }
            }
        }
    }
    /// Resolve retained native rows before selecting images and scaling their
    /// vertices. Every published panel is independently paintable, even if a
    /// newer drawing overtook an older one before the next XR frame.
    pub fn native_images(&mut self, mut lookup: impl FnMut(egui::TextureId) -> Option<egui::epaint::ImageDelta>) {
        self.hosted = true;
        crate::ui_kept::flatten(&mut self.primitives);
        for clipped in &self.primitives {
            if let egui::epaint::Primitive::Mesh(mesh) = &clipped.primitive
                && let egui::TextureId::Managed(_) = mesh.texture_id
                && !self.textures.set.contains_key(&mesh.texture_id)
                && let Some(image) = lookup(mesh.texture_id)
            {
                self.textures.set.insert(mesh.texture_id, [image].into_iter().collect());
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VrWindowId(pub u64);

#[derive(Debug, Default)]
pub struct VrPanelMailbox {
    // Requested and successfully submitted angles are distinct: the UI
    // must hit the flat image when the runtime cannot present cylinders.
    arc: AtomicU32,
    visible_arc: AtomicU32,
    pub mask_active: std::sync::atomic::AtomicBool,
    pub behind_portals: std::sync::atomic::AtomicBool,
    pub capture_stats: CaptureStats,
    #[cfg(windows)]
    pub capture_device: std::sync::OnceLock<wgpu::Device>,
    pointer: parking_lot::Mutex<Option<crate::SpatialPose>>,
    pending: parking_lot::Mutex<Option<VrPanelFrame>>,
    external: std::sync::atomic::AtomicBool,
    ready: std::sync::atomic::AtomicBool,
    alpha: std::sync::atomic::AtomicBool,
    position: parking_lot::Mutex<[f32; 2]>,
    placement: parking_lot::Mutex<PanelPlacement>,
    geometry: Option<VrPanelGeometry>,
    size: parking_lot::Mutex<Option<[f32; 2]>>,
    pin_origin: parking_lot::Mutex<Option<(glam::Vec3, glam::Quat)>>,
    view_pose: parking_lot::Mutex<Option<(glam::Vec3, glam::Quat)>>,
    view_bounds: parking_lot::Mutex<Option<egui::Rect>>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PanelPlacement {
    pub pitch: f32,
    pub roll: f32,
    pub depth: f32,
    pub yaw: f32,
    pub pinned: bool,
}

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering as Order};
#[derive(Debug, Default)]
pub struct CaptureStats {
    pub state: AtomicU32,
    pub painted: AtomicU64,
    pub repeat: AtomicU64,
    pub stamp: AtomicU64,
    pub gaps: crate::xr_metrics::Histogram,
    pub age: crate::xr_metrics::Histogram,
    pub displayed: AtomicU64,
    pub replaced: AtomicU64,
    pub submit_us: AtomicU64,
    /// Unlike frame intervals, samples use nanoseconds and bins are microseconds.
    pub upload_gpu: crate::xr_metrics::Histogram,
    pub(crate) fresh: std::sync::atomic::AtomicBool,
}
pub static XR_SESSION: AtomicI32 = AtomicI32::new(0);
pub static XR_SYNC: AtomicI32 = AtomicI32::new(i32::MIN);
pub static XR_ACTIVE: AtomicU32 = AtomicU32::new(0);
pub static XR_NEAR_MM: AtomicU32 = AtomicU32::new(0);
pub static XR_PACING: AtomicU32 = AtomicU32::new(0);
impl VrPanelMailbox {
    pub fn with_geometry(geometry: VrPanelGeometry) -> Self {
        Self {
            geometry: Some(geometry),
            ..Self::default()
        }
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn geometry(&self) -> VrPanelGeometry {
        self.geometry.clone().unwrap_or_else(VrPanelGeometry::from_env)
    }

    pub fn set_arc(&self, angle: f32) {
        self.arc
            .store(if angle.is_finite() { angle.clamp(0., 2.8).to_bits() } else { 0 }, Order::Relaxed);
    }
    pub fn visible_arc(&self) -> f32 {
        f32::from_bits(self.visible_arc.load(Order::Acquire))
    }
    pub(crate) fn arc(&self) -> f32 {
        f32::from_bits(self.arc.load(Order::Relaxed))
    }
    pub(crate) fn presented_arc(&self, angle: f32) {
        self.visible_arc.store(angle.to_bits(), Order::Release);
    }
    pub fn mark_capture(&self) {
        self.external.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn has_capture(&self) -> bool {
        self.external.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn enable_alpha(&self) {
        self.alpha.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn alpha(&self) -> bool {
        self.alpha.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn set_pointer(&self, pose: crate::SpatialPose) {
        *self.pointer.lock() = Some(pose);
    }
    pub fn is_pointer(&self) -> bool {
        self.pointer.lock().is_some()
    }
    pub(crate) fn pointer(&self) -> Option<crate::SpatialPose> {
        *self.pointer.lock()
    }
    pub fn set_size(&self, size: [f32; 2]) {
        *self.size.lock() = Some(size);
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn size(&self) -> Option<[f32; 2]> {
        *self.size.lock()
    }

    pub fn pin_origin(&self) -> Option<(glam::Vec3, glam::Quat)> {
        *self.pin_origin.lock()
    }

    pub fn set_pin_origin(&self, value: Option<(glam::Vec3, glam::Quat)>) {
        *self.pin_origin.lock() = value;
    }

    pub fn set_placement(&self, placement: PanelPlacement) {
        *self.placement.lock() = placement;
        if !placement.pinned {
            self.set_pin_origin(None);
        }
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn placement(&self) -> PanelPlacement {
        *self.placement.lock()
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn set_view_pose(&self, position: glam::Vec3, rotation: glam::Quat) {
        *self.view_pose.lock() = Some((position, rotation));
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn clear_view_pose(&self) {
        *self.view_pose.lock() = None;
    }

    /// Tangent-space bounds shared by the two OpenXR eye frusta.
    pub fn view_bounds(&self) -> Option<egui::Rect> {
        *self.view_bounds.lock()
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn set_view_bounds(&self, bounds: egui::Rect) {
        *self.view_bounds.lock() = Some(bounds);
    }

    pub fn view_pose(&self) -> Option<(glam::Vec3, glam::Quat)> {
        *self.view_pose.lock()
    }

    pub fn publish(&self, mut frame: VrPanelFrame) {
        let mut pending = self.pending.lock();
        if let Some(mut skipped) = pending.take() {
            #[cfg(windows)]
            if !frame.changed && frame.sample.is_none() {
                frame.sample = skipped.sample.take();
            }
            if skipped.changed && frame.changed {
                self.capture_stats.replaced.fetch_add(1, Order::Relaxed);
            }
            if !frame.changed {
                frame.produced_us = skipped.produced_us;
            }
            frame.changed |= skipped.changed;
            skipped.textures.append(frame.textures);
            frame.textures = skipped.textures;
        }
        *pending = Some(frame);
    }

    /// A complete atlas snapshot supersedes the previous unpublished frame.
    pub fn publish_complete(&self, frame: VrPanelFrame) {
        *self.pending.lock() = Some(frame);
    }

    /// Head-relative position in metres, offset from Nearby Chat's default.
    pub fn set_position(&self, position: [f32; 2]) {
        *self.position.lock() = position;
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn position(&self) -> [f32; 2] {
        *self.position.lock()
    }

    pub fn clear_ready(&self) {
        self.ready.store(false, std::sync::atomic::Ordering::Release);
    }

    pub fn ready(&self) -> bool {
        self.ready.load(std::sync::atomic::Ordering::Acquire)
    }

    #[cfg(any(target_os = "linux", target_os = "windows", test))]
    pub(crate) fn take(&self) -> Option<VrPanelFrame> {
        self.pending.try_lock()?.take()
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn set_ready(&self, ready: bool) {
        self.ready.store(ready, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vr_chat_mailbox_preserves_texture_updates_from_skipped_frames() {
        let mailbox = VrPanelMailbox::default();
        let id = egui::TextureId::Managed(0);
        let mut full = egui::TexturesDelta::default();
        full.push(
            id,
            egui::epaint::ImageDelta::full(egui::ColorImage::filled([2, 2], egui::Color32::WHITE), egui::TextureOptions::LINEAR),
        );
        let mut patch = egui::TexturesDelta::default();
        patch.push(
            id,
            egui::epaint::ImageDelta::partial(
                [1, 1],
                egui::ColorImage::filled([1, 1], egui::Color32::BLACK),
                egui::TextureOptions::LINEAR,
            ),
        );
        mailbox.publish(VrPanelFrame {
            produced_us: 0,
            changed: false,
            hosted: false,
            #[cfg(windows)]
            sample: None,
            primitives: vec![],
            pixels_per_point: 1.0,
            textures: full,
        });
        mailbox.publish(VrPanelFrame {
            produced_us: 0,
            changed: false,
            hosted: false,
            #[cfg(windows)]
            sample: None,
            primitives: vec![],
            pixels_per_point: 2.0,
            textures: patch,
        });
        let frame = mailbox.take().unwrap();
        assert_eq!(frame.pixels_per_point, 2.0);
        assert_eq!(frame.textures.set.get(&id).unwrap().len(), 2);
        assert!(mailbox.take().is_none());
    }
}
