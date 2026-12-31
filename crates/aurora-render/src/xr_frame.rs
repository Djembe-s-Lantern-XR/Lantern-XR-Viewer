//! Shared OpenXR frame ownership; native Vulkan or Metal image import.
use crate::stereo_view::{Anchor, EyeView, Fov, Pose};
#[cfg(not(target_os = "macos"))]
use ash::vk::{self, Handle};
use openxr as xr;
#[path = "xr_actions.rs"]
mod actions;
#[path = "xr_hands.rs"]
mod hands;
#[cfg(not(target_os = "macos"))]
use wgpu::hal;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[cfg(target_os = "macos")]
type GraphicsApi = crate::xr_device::Metal;
#[cfg(not(target_os = "macos"))]
type GraphicsApi = xr::Vulkan;
const VIEWS: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;
/// Frames in a row the head must hold within `SETTLE_STEP` (metres per
/// frame) before the view is anchored on it (`Session::begin`).
const SETTLE_FRAMES: u32 = 8;
const SETTLE_STEP: f32 = 0.05;
/// After anchoring, a head move over `JUMP` metres in one frame during
/// `WATCH` anchors again: no one moves that fast, a runtime fixing its pose
/// does.
const JUMP: f32 = 0.4;
const WATCH: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) struct Eyes {
    pub spatial: crate::SpatialFrame,
    pub cameras: [EyeView; 2],
    pub head_rotation: Option<glam::Quat>,
    pub head_position: glam::Vec3,
    pub reference_changed: bool,
    pub textures: [wgpu::Texture; 2],
}
#[cfg(not(target_os = "macos"))]
struct PortalLayer {
    eyes: [crate::xr_panel::Panel; 2],
    overlay: crate::vr_portal::Overlay,
    pixels: [u32; 2],
}
pub(crate) struct Session {
    actions: Option<actions::Actions>,
    joints: hands::Trackers,
    room: Option<crate::SpatialPose>,
    stage: Option<xr::Space>,
    last_change: Option<xr::Time>,
    changes: Vec<(xr::Time, Option<crate::SpatialPose>)>,
    tracking: crate::vr_portal::Tracking,
    overlay: crate::vr_portal::Overlay,
    #[cfg(not(target_os = "macos"))]
    cutout: Option<PortalLayer>,
    #[cfg(not(target_os = "macos"))]
    cutout_failed: bool,
    local_from_base: crate::SpatialPose,
    session: xr::Session<GraphicsApi>,
    waiter: xr::FrameWaiter,
    stream: xr::FrameStream<GraphicsApi>,
    local: xr::Space,
    head: xr::Space,
    swaps: Vec<xr::Swapchain<GraphicsApi>>,
    images: Vec<Vec<wgpu::Texture>>,
    pub width: u32,
    pub height: u32,
    pub default_resolution: [u32; 2],
    running: bool,
    pub focused: bool,
    anchor: Option<Anchor>,
    rig_revision: Option<u64>,
    /// Tracked head positions seen in a row, still within `SETTLE_STEP` of
    /// each other, before anchoring; then, for `WATCH`, the last one and
    /// when the anchor was taken (a jump means the pose it used was a
    /// placeholder).
    settle: (u32, Option<glam::Vec3>),
    anchored: Option<(std::time::Instant, glam::Vec3)>,
    frame: Option<(xr::Time, Vec<xr::View>)>,
    #[cfg(not(target_os = "macos"))]
    panels: std::collections::BTreeMap<crate::VrWindowId, crate::xr_panel::Panel>,
    #[cfg(not(target_os = "macos"))]
    panel_retry: std::collections::BTreeMap<crate::VrWindowId, std::time::Instant>,
    #[cfg(not(target_os = "macos"))]
    panel_backoff: Option<(usize, std::time::Instant)>,
    #[cfg(not(target_os = "macos"))]
    cylinders: bool,
    #[cfg(not(target_os = "macos"))]
    panel_limits: Option<xr::SystemGraphicsProperties>,
    #[cfg(not(target_os = "macos"))]
    panel_recenter: Option<xr::Time>,
    started: Option<std::time::Instant>,
    requested_stop: bool,
    stop_wanted: bool,
    /// Display-encoded eyes in the viewer's format. Submission copies the
    /// bytes to sRGB images or converts them to linear colour for UNORM.
    staging: Option<[wgpu::Texture; 2]>,
    submission: Option<crate::vr_mirror::HeadsetGrade>,
    /// The swapchain image acquired for each eye in `begin`.
    acquired: [usize; 2],
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// The runtime is going away (`runtime_gone`): set when `begin` ends
    /// the session for that reason.
    pub runtime_lost: bool,
}

/// Whether an OpenXR call failed because the runtime itself is gone (closed
/// by the user, or crashed), not only the session.
fn runtime_gone(result: xr::sys::Result) -> bool {
    matches!(
        result,
        xr::sys::Result::ERROR_INSTANCE_LOST | xr::sys::Result::ERROR_RUNTIME_FAILURE
    )
}

/// Between VR sessions: whether the runtime announced it is going away
/// (SteamVR closed by the user). The events of an ended session left in the
/// queue are dropped; nothing else reads the queue while no session runs.
///
/// The runtime ends the viewer's process a few seconds later if the
/// instance is still open then (SteamVR does, exit code 0): the caller lets
/// it go at once (`Renderer::vr_runtime_lost`).
pub(crate) fn runtime_leaving(instance: &xr::Instance) -> bool {
    let mut buffer = xr::EventDataBuffer::new();
    loop {
        match instance.poll_event(&mut buffer) {
            Ok(Some(xr::Event::InstanceLossPending(_))) => return true,
            Ok(Some(_)) => {}
            Ok(None) => return false,
            Err(e) => return runtime_gone(e),
        }
    }
}

fn head_tracked(flags: xr::SpaceLocationFlags) -> bool {
    flags.contains(
        xr::SpaceLocationFlags::POSITION_VALID
            | xr::SpaceLocationFlags::ORIENTATION_VALID
            | xr::SpaceLocationFlags::POSITION_TRACKED
            | xr::SpaceLocationFlags::ORIENTATION_TRACKED,
    )
}

pub(crate) fn default_resolution(instance: &xr::Instance, system: xr::SystemId, device_limit: u32) -> Option<[u32; 2]> {
    let views = instance.enumerate_view_configuration_views(system, VIEWS).ok()?;
    let [left, right] = views.as_slice() else { return None };
    let size = eye_resolution(None, left, right, device_limit);
    (size[0] != 0 && size[1] != 0).then_some(size)
}

fn eye_resolution(
    resolution: Option<[u32; 2]>,
    left: &xr::ViewConfigurationView,
    right: &xr::ViewConfigurationView,
    device_limit: u32,
) -> [u32; 2] {
    let [width, height] = resolution.map_or_else(
        || {
            [
                left.recommended_image_rect_width.max(right.recommended_image_rect_width).min(1600),
                left.recommended_image_rect_height
                    .max(right.recommended_image_rect_height)
                    .min(1600),
            ]
        },
        |size| size.map(|n| n.clamp(256, 8192)),
    );
    [
        width
            .min(left.max_image_rect_width)
            .min(right.max_image_rect_width)
            .min(device_limit),
        height
            .min(left.max_image_rect_height)
            .min(right.max_image_rect_height)
            .min(device_limit),
    ]
}

// Optional host-side cadence at successful xrEndFrame. No titles, input,
// pixels or system identifiers. Does not measure compositor/display latency.
#[cfg(not(target_os = "macos"))]
fn trace_delivery(count: usize) {
    use std::time::Instant;
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("AURORA_VR_CAPTURE_TIMING").is_some()) {
        return;
    }
    #[derive(Default)]
    struct Series {
        previous: Option<Instant>,
        count: usize,
        ms: Vec<f32>,
    }
    thread_local! {static SERIES:std::cell::RefCell<Series>=std::cell::RefCell::new(Series::default());}
    SERIES.with_borrow_mut(|s| {
        let now = Instant::now();
        let Some(previous) = s.previous.replace(now) else {
            s.count = count;
            return;
        };
        let elapsed = (now - previous).as_secs_f32() * 1000.;
        if count != s.count || elapsed >= 1000. {
            s.ms.clear();
            s.count = count;
            return;
        }
        s.ms.push(elapsed);
        if s.ms.len() == 600 {
            s.ms.sort_unstable_by(f32::total_cmp);
            log::info!(
                "XR delivery apps={count} n=600 submit_interval_ms median={:.2} p95={:.2} p99={:.2} max={:.2} over25={}",
                s.ms[299],
                s.ms[569],
                s.ms[593],
                s.ms[599],
                s.ms.iter().filter(|v| **v > 25.).count()
            );
            s.ms.clear();
        }
    });
}

impl Session {
    pub fn new(
        instance: &xr::Instance,
        system: xr::SystemId,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        resolution: Option<[u32; 2]>,
    ) -> Result<Self> {
        #[cfg(not(target_os = "macos"))]
        let (session, waiter, stream) = {
            // SAFETY: Borrow live Vulkan handles; session retains the device for its full lifetime.
            let h = unsafe { device.as_hal::<hal::api::Vulkan>() }.ok_or("Not a Vulkan device")?;
            let vi = h.shared_instance().raw_instance();
            // SAFETY: The handles and queue are from this runtime-compatible device.
            let (session, waiter, stream) = unsafe {
                instance
                    .create_session::<xr::Vulkan>(
                        system,
                        &xr::vulkan::SessionCreateInfo {
                            instance: vi.handle().as_raw() as _,
                            physical_device: h.raw_physical_device().as_raw() as _,
                            device: h.raw_device().handle().as_raw() as _,
                            queue_family_index: h.queue_family_index(),
                            queue_index: h.queue_index(),
                        },
                    )
                    .map_err(|e| format!("xrCreateSession: {e}"))?
            };
            (session, waiter, stream)
        };
        #[cfg(target_os = "macos")]
        let (session, waiter, stream) = crate::xr_device::create_session(instance, system, queue)?;
        // The viewer's UNORM output already contains display-encoded bytes.
        // Prefer an sRGB runtime image so its compositor decodes those bytes.
        // UNORM-only runtimes receive linear colour through a submission pass.
        let offered = session.enumerate_swapchain_formats()?;
        let srgb = format.add_srgb_suffix();
        let eye_format = if offered.contains(&raw_format(srgb)?) {
            srgb
        } else if offered.contains(&raw_format(format.remove_srgb_suffix())?) {
            format.remove_srgb_suffix()
        } else {
            log::warn!("XR world: the runtime offers only these image formats: {offered:?}");
            return Err("Runtime does not support the viewer output format".into());
        };
        let format_raw = raw_format(eye_format)?;
        let needs_staging = eye_format != format || !eye_format.is_srgb();
        let views = instance.enumerate_view_configuration_views(system, VIEWS)?;
        let [left, right] = views.as_slice() else {
            return Err("Expected stereo views".into());
        };
        let [width, height] = eye_resolution(resolution, left, right, device.limits().max_texture_dimension_2d);
        if width == 0 || height == 0 {
            return Err("Runtime reported an empty eye image".into());
        }
        let local = session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)?;
        let head = session.create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY)?;
        let mut swap_usage =
            xr::SwapchainUsageFlags::COLOR_ATTACHMENT | xr::SwapchainUsageFlags::TRANSFER_SRC | xr::SwapchainUsageFlags::SAMPLED;
        let mut eye_usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING;
        if needs_staging && eye_format.is_srgb() {
            swap_usage |= xr::SwapchainUsageFlags::TRANSFER_DST;
            eye_usage |= wgpu::TextureUsages::COPY_DST;
        }
        let mut swaps = Vec::new();
        let mut images = Vec::new();
        for _ in 0..2 {
            let swap = session.create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: swap_usage,
                format: format_raw,
                sample_count: 1,
                width,
                height,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })?;
            let desc = wgpu::TextureDescriptor {
                label: Some("XR world eye"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: eye_format,
                usage: eye_usage,
                view_formats: &[],
            };
            let mut imported = Vec::new();
            for image in swap.enumerate_images()? {
                #[cfg(not(target_os = "macos"))]
                {
                    // SAFETY: The session retains the live compatible Vulkan device.
                    let h = unsafe { device.as_hal::<hal::api::Vulkan>() }.ok_or("Not Vulkan")?;
                    let hd = hal::TextureDescriptor {
                        label: desc.label,
                        size: desc.size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: desc.dimension,
                        format: eye_format,
                        usage: wgpu::TextureUses::COLOR_TARGET
                            | wgpu::TextureUses::COPY_SRC
                            | wgpu::TextureUses::RESOURCE
                            | if needs_staging && eye_format.is_srgb() {
                                wgpu::TextureUses::COPY_DST
                            } else {
                                wgpu::TextureUses::empty()
                            },
                        memory_flags: hal::MemoryFlags::empty(),
                        view_formats: vec![],
                    };
                    // SAFETY: This runtime-owned image belongs to the bound device and matches hd.
                    // External memory and no-op destruction retain ownership in OpenXR. The
                    // imported wrappers are destroyed before the swapchains in Drop below.
                    let raw = unsafe {
                        h.texture_from_raw(
                            vk::Image::from_raw(image),
                            &hd,
                            Some(Box::new(|| {})),
                            hal::vulkan::TextureMemory::External,
                        )
                    };
                    // SAFETY: Raw image and descriptor agree; initial content may be discarded.
                    imported
                        .push(unsafe { device.create_texture_from_hal::<hal::api::Vulkan>(raw, &desc, wgpu::TextureUses::UNINITIALIZED) });
                }
                #[cfg(target_os = "macos")]
                imported.push(crate::xr_device::import_texture(device, image, &desc)?);
            }
            swaps.push(swap);
            images.push(imported);
        }
        let staging = needs_staging.then(|| {
            let desc = wgpu::TextureDescriptor {
                label: Some("XR world eye, staged for the runtime"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            };
            [device.create_texture(&desc), device.create_texture(&desc)]
        });
        let submission = if !eye_format.is_srgb() {
            staging
                .as_ref()
                .map(|sources| crate::vr_mirror::HeadsetGrade::from_sources(device, sources.clone(), eye_format))
        } else {
            None
        };
        Ok(Self {
            actions: actions::Actions::optional(instance, &session),
            joints: hands::Trackers::new(instance, system),
            room: None,
            stage: session
                .create_reference_space(xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY)
                .ok(),
            last_change: None,
            changes: Vec::new(),
            tracking: Default::default(),
            overlay: Default::default(),
            #[cfg(not(target_os = "macos"))]
            cutout: None,
            #[cfg(not(target_os = "macos"))]
            cutout_failed: false,
            local_from_base: Default::default(),
            session,
            waiter,
            stream,
            local,
            head,
            swaps,
            images,
            width,
            height,
            default_resolution: eye_resolution(None, left, right, device.limits().max_texture_dimension_2d),
            running: false,
            focused: false,
            anchor: None,
            rig_revision: None,
            settle: (0, None),
            anchored: None,
            frame: None,
            #[cfg(not(target_os = "macos"))]
            panels: Default::default(),
            #[cfg(not(target_os = "macos"))]
            panel_retry: Default::default(),
            panel_backoff: None,
            #[cfg(not(target_os = "macos"))]
            cylinders: instance.exts().khr_composition_layer_cylinder.is_some(),
            #[cfg(not(target_os = "macos"))]
            panel_limits: instance
                .system_properties(system)
                .ok()
                .map(|properties| properties.graphics_properties),
            #[cfg(not(target_os = "macos"))]
            panel_recenter: None,
            started: None,
            requested_stop: false,
            stop_wanted: false,
            staging,
            submission,
            acquired: [0; 2],
            device: device.clone(),
            queue: queue.clone(),
            runtime_lost: false,
        })
    }
    pub fn request_stop(&mut self) {
        self.stop_wanted = true;
    }

    pub fn begin(
        &mut self,
        instance: &xr::Instance,
        desktop_view: glam::Mat4,
        near: f32,
        rig_mode: crate::stereo_view::RigMode,
        revision: u64,
        optical_hands: u8,
    ) -> Result<Option<Eyes>> {
        let mut event_buffer = xr::EventDataBuffer::new();
        loop {
            let event = match instance.poll_event(&mut event_buffer) {
                Ok(Some(event)) => event,
                Ok(None) => break,
                Err(e) => {
                    self.runtime_lost = runtime_gone(e);
                    return Err(e.into());
                }
            };
            if let xr::Event::InteractionProfileChanged(e) = event
                && e.session() == self.session.as_raw()
            {
                log::info!("XR interaction profile changed");
            }
            if let xr::Event::ReferenceSpaceChangePending(e) = event
                && e.session() == self.session.as_raw()
                && e.reference_space_type()
                    == if self.stage.is_some() {
                        xr::ReferenceSpaceType::STAGE
                    } else {
                        xr::ReferenceSpaceType::LOCAL
                    }
            {
                let delta = e
                    .pose_valid()
                    .then(|| actions::transform(e.pose_in_previous_space()).inverse())
                    .filter(|p| p.position.is_finite() && p.rotation.is_finite());
                let at = e.change_time();
                if self.last_change.is_none_or(|t| t.as_nanos() < at.as_nanos()) {
                    if let Some((_, earlier)) = self.changes.iter_mut().find(|(t, _)| *t == at) {
                        // A repeated notification may supply a previously missing pose.
                        *earlier = earlier.or(delta);
                    } else {
                        self.changes.push((at, delta));
                        self.changes.sort_by_key(|p| p.0.as_nanos());
                    }
                }
            }
            if let xr::Event::InstanceLossPending(_) = event {
                self.runtime_lost = true;
                return Err("the XR runtime is closing".into());
            } else if let xr::Event::SessionStateChanged(e) = event {
                // a session dropped while being set up leaves its own events
                // in the instance's queue; its READY would begin this one a
                // second time (XR_ERROR_SESSION_RUNNING)
                if e.session() != self.session.as_raw() {
                    continue;
                }
                log::info!("XR world session: {:?}", e.state());
                crate::XR_SESSION.store(e.state().into_raw(), std::sync::atomic::Ordering::Relaxed);
                self.focused = e.state() == xr::SessionState::FOCUSED;
                if !self.focused {
                    crate::XR_ACTIVE.store(0, std::sync::atomic::Ordering::Relaxed);
                    crate::XR_SYNC.store(i32::MIN, std::sync::atomic::Ordering::Relaxed);
                }
                if e.state() == xr::SessionState::READY {
                    crate::xr_metrics::SESSION_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                match e.state() {
                    xr::SessionState::READY => {
                        self.session.begin(VIEWS)?;
                        self.running = true;
                        self.started = Some(std::time::Instant::now());
                    }
                    xr::SessionState::STOPPING => {
                        self.session.end()?;
                        self.running = false;
                    }
                    xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => return Err("XR session finished".into()),
                    _ => {}
                }
            } else if let xr::Event::ReferenceSpaceChangePending(e) = event
                && e.session() == self.session.as_raw()
                && e.reference_space_type() == xr::ReferenceSpaceType::LOCAL
            {
                // the runtime recentred the space the head is located in
                // (Virtual Desktop does it once at the start of its first
                // session): anchor again, or the old origin's height stays
                // between the eyes and the avatar's
                log::info!("XR world: the runtime recentred the local space, anchoring again");
                self.anchor = None;
                self.settle = (0, None);
                self.anchored = None;
                #[cfg(not(target_os = "macos"))]
                {
                    self.panel_recenter = Some(e.change_time());
                }
            }
        }
        if !self.running {
            return Ok(None);
        }
        if !self.requested_stop
            && (self.stop_wanted
                || (std::env::var_os("AURORA_DEMO_XR_WORLD").is_some() && self.started.is_some_and(|s| s.elapsed().as_secs() >= 15)))
        {
            self.session.request_exit()?;
            self.requested_stop = true;
        }
        let started = std::time::Instant::now();
        let frame = self.waiter.wait()?;
        crate::xr_metrics::elapsed(&crate::xr_metrics::WAIT_FRAME_US, started);
        crate::xr_metrics::PREDICTED_US.store(
            (frame.predicted_display_period.as_nanos().max(0) as u64) / 1000,
            std::sync::atomic::Ordering::Relaxed,
        );
        self.stream.begin()?;
        let (flags, views) = self.session.locate_views(VIEWS, frame.predicted_display_time, &self.local)?;
        if !frame.should_render
            || views.len() != 2
            || !flags.contains(xr::ViewStateFlags::POSITION_VALID | xr::ViewStateFlags::ORIENTATION_VALID)
        {
            self.stream
                .end(frame.predicted_display_time, xr::EnvironmentBlendMode::OPAQUE, &[])?;
            return Ok(None);
        }
        // Virtual Desktop's first frames can report a tracked head at a
        // placeholder place (0, -1.64, 0 on 2026-11-01), then the real one:
        // anchored on the placeholder, the view floated above the avatar.
        // The head must hold still for a few frames before anchoring, and a
        // jump soon after anchors again.
        if let Some((at, last)) = self.anchored {
            if at.elapsed() < WATCH {
                let head = self.head.locate(&self.local, frame.predicted_display_time)?;
                let p = head.pose.position;
                let now = glam::Vec3::new(p.x, p.y, p.z);
                if head_tracked(head.location_flags) && now.distance(last) > JUMP {
                    log::info!(
                        "XR world: the head jumped {:.2} m after anchoring, anchoring again",
                        now.distance(last)
                    );
                    self.anchor = None;
                    self.settle = (0, None);
                    self.anchored = None;
                } else if head_tracked(head.location_flags) {
                    self.anchored = Some((at, now));
                }
            } else {
                self.anchored = None;
            }
        }
        let reference_changed = self.anchor.is_none();
        if self.anchor.is_none() {
            let head = self.head.locate(&self.local, frame.predicted_display_time)?;
            // tracked, not only valid: a first session's pose can be a
            // runtime's placeholder until the headset reports itself
            if !head.location_flags.contains(
                xr::SpaceLocationFlags::POSITION_VALID
                    | xr::SpaceLocationFlags::ORIENTATION_VALID
                    | xr::SpaceLocationFlags::POSITION_TRACKED
                    | xr::SpaceLocationFlags::ORIENTATION_TRACKED,
            ) {
                self.settle = (0, None);
                self.stream
                    .end(frame.predicted_display_time, xr::EnvironmentBlendMode::OPAQUE, &[])?;
                return Ok(None);
            }
            let p = head.pose.position;
            let now = glam::Vec3::new(p.x, p.y, p.z);
            let still = self.settle.1.is_some_and(|last| now.distance(last) <= SETTLE_STEP);
            self.settle = (if still { self.settle.0 + 1 } else { 0 }, Some(now));
            if self.settle.0 < SETTLE_FRAMES {
                self.stream
                    .end(frame.predicted_display_time, xr::EnvironmentBlendMode::OPAQUE, &[])?;
                return Ok(None);
            }
            self.anchored = Some((std::time::Instant::now(), now));
            self.anchor = Anchor::new(desktop_view, pose(head.pose));
            let at = desktop_view.inverse().w_axis.truncate();
            let h = head.pose.position;
            log::info!(
                "XR world anchored at the desktop view {:.2} {:.2} {:.2}, head at {:.2} {:.2} {:.2} in the local space",
                at.x,
                at.y,
                at.z,
                h.x,
                h.y,
                h.z
            );
        }
        let head = self.head.locate(&self.local, frame.predicted_display_time)?;
        if !head
            .location_flags
            .contains(xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID)
        {
            self.stream
                .end(frame.predicted_display_time, xr::EnvironmentBlendMode::OPAQUE, &[])?;
            return Ok(None);
        }
        let tracked = head_tracked(head.location_flags);
        let anchor = self.anchor.as_mut().ok_or("Invalid desktop anchor")?;
        anchor
            .follow_head(desktop_view, pose(head.pose), rig_mode)
            .ok_or("Invalid moving VR view")?;
        if tracked && self.rig_revision != Some(revision) && matches!(rig_mode, crate::stereo_view::RigMode::FirstPerson) {
            anchor.recenter_first_person(pose(head.pose)).ok_or("Invalid VR head recenter")?;
        }
        if tracked {
            self.rig_revision = Some(revision);
        }
        let near = match crate::XR_NEAR_MM.load(std::sync::atomic::Ordering::Relaxed) {
            0 => near,
            mm => mm as f32 / 1000.,
        };
        let camera = |i: usize| -> Result<EyeView> {
            let v = views[i];
            anchor
                .eye(
                    pose(v.pose),
                    Fov {
                        left: v.fov.angle_left,
                        right: v.fov.angle_right,
                        down: v.fov.angle_down,
                        up: v.fov.angle_up,
                    },
                    near,
                )
                .ok_or_else(|| "Invalid runtime eye pose".into())
        };
        let cameras = [camera(0)?, camera(1)?];
        let head_position = anchor.head_position(pose(head.pose)).ok_or("Invalid tracked head position")?;
        let head_rotation = tracked.then(|| anchor.relative_head_rotation(pose(head.pose))).flatten();
        let current = actions::transform(head.pose);
        #[cfg(not(target_os = "macos"))]
        if self
            .panel_recenter
            .is_some_and(|change| frame.predicted_display_time.as_nanos() >= change.as_nanos())
        {
            self.room = None;
        }
        let rebased = self.room.is_none();
        let room = *self.room.get_or_insert(current);
        let actions = self
            .actions
            .as_ref()
            .filter(|actions| self.focused && tracked && actions.sync(&self.session));
        let time = frame.predicted_display_time;
        let t = &mut self.tracking;
        t.stage = self.stage.is_some();
        t.epoch = crate::xr_metrics::SESSION_EPOCH.load(std::sync::atomic::Ordering::Relaxed);
        while self.changes.first().is_some_and(|(at, _)| at.as_nanos() <= time.as_nanos()) {
            let (at, change) = self.changes.remove(0);
            self.last_change = Some(at);
            t.revision += 1;
            if let Some(delta) = change {
                t.correction = delta.compose(t.correction)
            } else {
                t.lost += 1;
                t.correction = Default::default()
            }
            log::info!(
                "XR physical origin stage={} revision={} valid={}",
                t.stage,
                t.revision,
                change.is_some()
            );
        }
        t.head = if self.focused && tracked {
            if let Some(stage) = &self.stage {
                self.head
                    .locate(stage, time)
                    .ok()
                    .filter(|loc| head_tracked(loc.location_flags))
                    .map(|loc| actions::transform(loc.pose))
            } else {
                Some(current)
            }
        } else {
            None
        };
        if let Some(h) = t.head {
            self.local_from_base = current.compose(h.inverse())
        }
        let mut permissions = [hands::Permission(true); 2];
        let joints = self.joints.sample(
            &self.session,
            &self.head,
            time,
            optical_hands,
            self.focused && tracked && !rebased,
            &mut permissions,
        );
        let hands = actions
            .map(|actions| actions.sample(&self.session, &self.head, time, permissions))
            .unwrap_or_default();
        let spatial = crate::SpatialFrame {
            tracking: *t,
            world_from_head: anchor.world_from_pose(pose(head.pose)).ok_or("Invalid tracked head transform")?,
            origin: None,
            revision: 0,
            hands,
            joints,
            head: room.inverse().compose(current),
            sampled: std::time::Instant::now(),
            rebased,
        };
        let mut output = Vec::new();
        for i in 0..2 {
            let begin_wait = std::time::Instant::now();
            let index = self.swaps[i].acquire_image()? as usize;
            self.swaps[i].wait_image(xr::Duration::INFINITE)?;
            crate::xr_metrics::elapsed(&crate::xr_metrics::WAIT_EYE_US, begin_wait);
            self.acquired[i] = index;
            output.push(match &self.staging {
                Some(staging) => staging[i].clone(),
                None => self.images[i][index].clone(),
            });
        }
        self.frame = Some((frame.predicted_display_time, views));
        Ok(Some(Eyes {
            spatial,
            cameras,
            head_rotation,
            head_position,
            reference_changed,
            textures: [output.remove(0), output.remove(0)],
        }))
    }
    pub fn output_template(&self) -> &wgpu::Texture {
        self.staging.as_ref().map_or(&self.images[0][0], |eyes| &eyes[0])
    }

    pub fn grades_on_submission(&self) -> bool {
        self.submission.is_some()
    }

    pub fn end(
        &mut self,
        grade: [f32; 2],
        #[cfg_attr(target_os = "macos", allow(unused_variables))] panels: &[(crate::VrWindowId, std::sync::Arc<crate::VrPanelMailbox>)],
    ) -> Result<()> {
        let (time, views) = self.frame.take().ok_or("No acquired XR frame")?;
        if let Some(submission) = &self.submission {
            let targets = std::array::from_fn(|i| self.images[i][self.acquired[i]].clone());
            submission.encode_colour(
                &self.device,
                &self.queue,
                &targets,
                grade,
                [submission.sources[0].format().is_srgb(), true],
            );
        } else if let Some(staging) = &self.staging {
            // after the eyes' drawing on the same queue, before the release
            let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("XR world eye copy"),
            });
            for (i, eye) in staging.iter().enumerate() {
                encoder.copy_texture_to_texture(
                    eye.as_image_copy(),
                    self.images[i][self.acquired[i]].as_image_copy(),
                    wgpu::Extent3d {
                        width: self.width,
                        height: self.height,
                        depth_or_array_layers: 1,
                    },
                );
            }
            // OpenXR takes the image back in the colour attachment layout; the
            // copy left it as a transfer destination. An empty pass that keeps
            // its content moves it there.
            for (i, eyes) in self.images.iter().enumerate() {
                let view = eyes[self.acquired[i]].create_view(&wgpu::TextureViewDescriptor::default());
                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("XR world eye layout"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            self.queue.submit([encoder.finish()]);
        }
        let base = self.local_from_base;
        let project = || {
            let eye = |v: &xr::View| {
                let fov = Fov {
                    left: v.fov.angle_left,
                    right: v.fov.angle_right,
                    up: v.fov.angle_up,
                    down: v.fov.angle_down,
                };
                Some(fov.projection(0.012)? * crate::vr_portal::matrix(actions::transform(v.pose).inverse().compose(base)))
            };
            Some([eye(&views[0])?, eye(&views[1])?])
        };
        // When requested, put the existing chroma mesh in a transparent
        // projection between two groups of quads. Cost is one layer for
        // the whole workspace regardless of the number of covered panels.
        #[cfg(not(target_os = "macos"))]
        let separate = if !self.cutout_failed
            && self.panel_limits.is_some_and(|l| l.max_layer_count >= 3)
            && panels
                .iter()
                .any(|(_, m)| m.behind_portals.load(std::sync::atomic::Ordering::Relaxed))
            && crate::vr_portal::active(self.tracking)
        {
            if self.cutout.is_none() {
                let limits = self.panel_limits.unwrap();
                let mut g = crate::VrPanelGeometry::from_env();
                g.pixels = [self.width.min(1536), self.height.min(1536)];
                let make = || crate::xr_panel::Panel::new(&self.session, &self.device, limits, g.clone());
                match make().and_then(|left| Ok([left, make()?])) {
                    Ok(eyes) => {
                        self.cutout = Some(PortalLayer {
                            eyes,
                            overlay: crate::vr_portal::Overlay::separate(),
                            pixels: g.pixels,
                        })
                    }
                    Err(e) => {
                        self.cutout_failed = true;
                        log::warn!("XR portal layer unavailable: {e}");
                    }
                }
            }
            if let Some(mask) = self.cutout.as_mut() {
                let [left, right] = &mut mask.eyes;
                let l = left.mask_image()?;
                let r = match right.mask_image() {
                    Ok(r) => r,
                    Err(e) => {
                        left.release_mask()?;
                        return Err(e);
                    }
                };
                let drawn = mask.overlay.render(&self.device, &self.queue, [&l, &r], self.tracking, project);
                let a = left.release_mask();
                let b = right.release_mask();
                a?;
                b?;
                drawn
            } else {
                false
            }
        } else {
            false
        };
        #[cfg(target_os = "macos")]
        let separate = false;
        if !separate {
            self.overlay.render(
                &self.device,
                &self.queue,
                std::array::from_fn(|i| &self.images[i][self.acquired[i]]),
                self.tracking,
                project,
            );
        }
        for swap in &mut self.swaps {
            swap.release_image()?;
        }
        let rect = xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: 0 },
            extent: xr::Extent2Di {
                width: self.width as i32,
                height: self.height as i32,
            },
        };
        let layers: Vec<_> = views
            .iter()
            .enumerate()
            .map(|(i, v)| {
                xr::CompositionLayerProjectionView::new().pose(v.pose).fov(v.fov).sub_image(
                    xr::SwapchainSubImage::new()
                        .swapchain(&self.swaps[i])
                        .image_array_index(0)
                        .image_rect(rect),
                )
            })
            .collect();
        let projection = xr::CompositionLayerProjection::new().space(&self.local).views(&layers);
        #[cfg(not(target_os = "macos"))]
        {
            if self.panel_recenter.is_some_and(|change| time.as_nanos() >= change.as_nanos()) {
                self.panel_recenter = None;
                for panel in self.panels.values() {
                    panel.reset_anchor();
                }
                for (_, mailbox) in panels {
                    mailbox.set_pin_origin(None);
                }
            }
            let head = (!panels.is_empty())
                .then(|| self.head.locate(&self.local, time).ok())
                .flatten()
                .filter(|head| {
                    head.location_flags
                        .contains(xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID)
                });
            let bounds = views.iter().fold(egui::Rect::EVERYTHING, |bounds, view| {
                let fov = view.fov;
                bounds.intersect(egui::Rect::from_min_max(
                    egui::pos2(fov.angle_left.tan(), fov.angle_down.tan()),
                    egui::pos2(fov.angle_right.tan(), fov.angle_up.tan()),
                ))
            });
            use crate::xr_metrics as metrics;
            use std::sync::atomic::Ordering::Relaxed;
            let now = std::time::Instant::now();
            self.panel_retry.retain(|_, until| *until > now);
            let panel_started = std::time::Instant::now();
            metrics::REQUESTS.store(panels.len() as u32, Relaxed);
            if panels.is_empty() {
                metrics::SUBMITTED.store(0, Relaxed);
            }
            metrics::TRACKED.store(head.is_some(), Relaxed);
            let mut accepted = Vec::new();
            let budget = self
                .panel_limits
                .map_or(0, |limits| limits.max_layer_count.saturating_sub(1 + u32::from(separate))) as usize;
            metrics::LIMIT.store(budget as u32, Relaxed);
            let budget = self
                .panel_backoff
                .filter(|(_, until)| *until > now)
                .map_or(budget, |(n, _)| n.min(budget));
            for (id, mailbox) in panels {
                mailbox.mask_active.store(separate, Relaxed);
                mailbox.set_view_bounds(bounds);
                // 1 submitted, 2 deferred for capacity, 3 tracking, 4 new
                // texture, 5 transient failure. Re-evaluate on every frame.
                let status = if accepted.len() >= budget {
                    2
                } else if head.is_none() && mailbox.placement().pinned {
                    3
                } else if self.panel_retry.contains_key(id) {
                    5
                } else {
                    0
                };
                mailbox.capture_stats.state.store(status, Relaxed);
                if status != 0 {
                    mailbox.set_ready(false);
                    mailbox.clear_view_pose();
                    continue;
                }
                let result = (|| -> Result<_> {
                    let geometry = mailbox.geometry();
                    if self.panels.get(id).is_some_and(|panel| !panel.matches_geometry(&geometry)) {
                        crate::device_lost::poll_guarded(&self.device, wgpu::PollType::wait_indefinitely()).ok_or("XR device lost")??;
                        self.panels.remove(id);
                    }
                    if let std::collections::btree_map::Entry::Vacant(entry) = self.panels.entry(*id) {
                        let limits = self.panel_limits.ok_or("No OpenXR graphics limits")?;
                        entry.insert(crate::xr_panel::Panel::new(&self.session, &self.device, limits, geometry)?);
                    }
                    let panel = self.panels.get_mut(id).expect("panel initialized");
                    panel.update(&self.device, &self.queue, mailbox)?;
                    // A newly allocated swapchain has no released image until
                    // the app has painted its first frame. Never submit it.
                    if !panel.painted(mailbox) {
                        return Ok(None);
                    }
                    if mailbox.placement().pinned
                        && let Some(room) = self.room
                    {
                        mailbox.set_pin_origin(Some((room.position, room.rotation)));
                    }
                    let (pose, pinned) = panel.pose(mailbox, head.as_ref().map_or(xr::Posef::IDENTITY, |head| head.pose));
                    let p = pose.position;
                    let q = pose.orientation;
                    if ![p.x, p.y, p.z, q.x, q.y, q.z, q.w].iter().all(|v| v.is_finite())
                        || !(0.999..=1.001).contains(&(q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w))
                        || !mailbox.size().iter().flatten().all(|s| s.is_finite() && *s > 0.)
                    {
                        mailbox.capture_stats.state.store(3, Relaxed);
                        return Ok(None);
                    }
                    Ok(Some((pose, pinned)))
                })();
                match result {
                    Ok(Some((pose, pinned))) => accepted.push((*id, mailbox, pose, pinned)),
                    Ok(None) => {
                        let _ = mailbox.capture_stats.state.compare_exchange(0, 4, Relaxed, Relaxed);
                        mailbox.set_ready(false);
                        mailbox.clear_view_pose();
                    }
                    Err(error) => {
                        self.panel_retry.insert(*id, now + std::time::Duration::from_millis(500));
                        mailbox.capture_stats.state.store(5, Relaxed);
                        mailbox.set_ready(false);
                        log::warn!("XR panel {id:?} unavailable: {error}");
                    }
                }
            }
            if !accepted.is_empty() {
                // Overlay adornments consume only spare layers, but composite last.
                accepted.sort_by_key(|(_, m, _, _)| (separate && m.behind_portals.load(Relaxed), !m.is_pointer()));
                let quads: Vec<_> = accepted
                    .iter()
                    .rev()
                    .map(|(id, mailbox, pose, pinned)| {
                        self.panels[id].layer(
                            if *pinned { &self.local } else { &self.head },
                            *pose,
                            mailbox.size(),
                            mailbox.alpha(),
                            if self.cylinders { mailbox.arc() } else { 0. },
                        )
                    })
                    .collect();
                let mut layers: Vec<&xr::CompositionLayerBase<'_, xr::Vulkan>> = vec![&projection];
                let mask_views: Vec<_> = self
                    .cutout
                    .iter()
                    .filter(|_| separate)
                    .flat_map(|m| {
                        views.iter().enumerate().map(move |(i, v)| {
                            xr::CompositionLayerProjectionView::new().pose(v.pose).fov(v.fov).sub_image(
                                xr::SwapchainSubImage::new()
                                    .swapchain(m.eyes[i].mask_swap())
                                    .image_rect(xr::Rect2Di {
                                        offset: xr::Offset2Di { x: 0, y: 0 },
                                        extent: xr::Extent2Di {
                                            width: m.pixels[0] as i32,
                                            height: m.pixels[1] as i32,
                                        },
                                    }),
                            )
                        })
                    })
                    .collect();
                let mask = xr::CompositionLayerProjection::new()
                    .space(&self.local)
                    .layer_flags(xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA)
                    .views(&mask_views);
                let behind = if separate {
                    accepted.iter().filter(|(_, m, _, _)| m.behind_portals.load(Relaxed)).count()
                } else {
                    0
                };
                layers.extend(quads[..behind].iter().map(|layer| layer.base()));
                if separate {
                    layers.push(&mask);
                }
                layers.extend(quads[behind..].iter().map(|layer| layer.base()));
                metrics::elapsed(&metrics::PANELS_US, panel_started);
                let end_started = std::time::Instant::now();
                let result = self.stream.end(time, xr::EnvironmentBlendMode::OPAQUE, &layers);
                metrics::elapsed(&metrics::END_FRAME_US, end_started);
                match result {
                    Ok(()) => {
                        trace_delivery(accepted.iter().filter(|(_, m, _, _)| m.has_capture()).count());
                        metrics::SUBMITTED.store(accepted.len() as u32, Relaxed);
                        for ((_, mailbox, _, _), layer) in accepted.iter().zip(quads.iter().rev()) {
                            if layer.angle() > 0. && mailbox.visible_arc() == 0. {
                                log::info!("XR workspace cylinder submitted at {:.1} degrees", layer.angle().to_degrees());
                            }
                            mailbox.presented_arc(layer.angle());
                            mailbox.capture_stats.state.store(1, Relaxed);
                            if mailbox.capture_stats.fresh.swap(false, std::sync::atomic::Ordering::AcqRel) {
                                mailbox.capture_stats.displayed.fetch_add(1, Relaxed);
                                let t = metrics::now_us();
                                mailbox.capture_stats.gaps.mark(t);
                                let src = mailbox.capture_stats.stamp.load(Relaxed);
                                if src != 0 {
                                    mailbox.capture_stats.age.record(t.saturating_sub(src))
                                }
                            } else if mailbox.has_capture() {
                                mailbox.capture_stats.repeat.fetch_add(1, Relaxed);
                            }
                            mailbox.set_ready(true);
                        }
                        return Ok(());
                    }
                    Err(error @ (xr::sys::Result::ERROR_LAYER_INVALID | xr::sys::Result::ERROR_LAYER_LIMIT_EXCEEDED)) => {
                        // xrEndFrame rejects the submission, not a known
                        // window. Reduce the batch briefly, then retry the
                        // runtime budget. No window ID is blacklisted.
                        metrics::SUBMITTED.store(0, Relaxed);
                        if error == xr::sys::Result::ERROR_LAYER_INVALID && quads.iter().any(|l| l.angle() > 0.) {
                            // xrEndFrame consumed this frame. Reuse its swapchain as a quad next frame.
                            self.cylinders = false;
                            for (_, m, _, _) in &accepted {
                                m.set_ready(false);
                                m.clear_view_pose();
                                m.presented_arc(0.);
                            }
                            metrics::REJECTED.fetch_add(1, Relaxed);
                            log::warn!("XR runtime rejected curved submission, using flat surfaces for this session");
                            return Ok(());
                        }
                        if separate {
                            self.cutout_failed = true;
                        }
                        metrics::REJECTED.fetch_add(1, Relaxed);
                        let limit = accepted.len().saturating_sub(1);
                        self.panel_backoff = Some((limit, now + std::time::Duration::from_millis(750)));
                        for (_, m, _, _) in &accepted {
                            m.set_ready(false);
                            m.capture_stats.state.store(5, Relaxed);
                            m.clear_view_pose();
                        }
                        log::warn!("XR layer batch rejected ({error}), temporarily allowing {limit} panels");
                        return Ok(());
                    }
                    Err(error) => return Err(error.into()),
                }
            }
        }
        crate::xr_metrics::SUBMITTED.store(0, std::sync::atomic::Ordering::Relaxed);
        self.stream.end(time, xr::EnvironmentBlendMode::OPAQUE, &[&projection])?;
        #[cfg(not(target_os = "macos"))]
        trace_delivery(0);
        Ok(())
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        // Teardown only: keep runtime-owned images alive until submitted
        // rendering completes; a lost device has nothing left to finish.
        let _ = crate::device_lost::poll_guarded(&self.device, wgpu::PollType::wait_indefinitely());
        #[cfg(not(target_os = "macos"))]
        drop(std::mem::take(&mut self.panels));
        self.images.clear();
    }
}
/// The runtime's image format code for an eye format.
#[cfg(not(target_os = "macos"))]
fn raw_format(format: wgpu::TextureFormat) -> Result<u32> {
    let raw = match format {
        wgpu::TextureFormat::Bgra8Unorm => vk::Format::B8G8R8A8_UNORM,
        wgpu::TextureFormat::Rgba8Unorm => vk::Format::R8G8B8A8_UNORM,
        wgpu::TextureFormat::Bgra8UnormSrgb => vk::Format::B8G8R8A8_SRGB,
        wgpu::TextureFormat::Rgba8UnormSrgb => vk::Format::R8G8B8A8_SRGB,
        _ => return Err("Unsupported eye output format".into()),
    };
    Ok(raw.as_raw() as u32)
}
#[cfg(target_os = "macos")]
fn raw_format(format: wgpu::TextureFormat) -> Result<u32> {
    crate::xr_device::image_format(format)
}
fn pose(p: xr::Posef) -> Pose {
    Pose {
        position: glam::Vec3::new(p.position.x, p.position.y, p.position.z),
        orientation: glam::Quat::from_xyzw(p.orientation.x, p.orientation.y, p.orientation.z, p.orientation.w),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(width: u32, height: u32) -> xr::ViewConfigurationView {
        xr::ViewConfigurationView {
            recommended_image_rect_width: width,
            recommended_image_rect_height: height,
            max_image_rect_width: 4096,
            max_image_rect_height: 4096,
            recommended_swapchain_sample_count: 1,
            max_swapchain_sample_count: 1,
        }
    }

    #[test]
    fn resolution_defaults_follow_runtime_shape_and_main_cap() {
        assert_eq!(eye_resolution(None, &view(1440, 1600), &view(1440, 1600), 8192), [1440, 1600]);
        assert_eq!(eye_resolution(None, &view(2000, 1800), &view(1800, 2200), 8192), [1600, 1600]);
        let mut right = view(1000, 1000);
        right.max_image_rect_width = 1200;
        assert_eq!(eye_resolution(Some([2560, 2160]), &view(1000, 1000), &right, 2000), [1200, 2000]);
        assert_eq!(
            eye_resolution(Some([2048, 2304]), &view(1440, 1600), &view(1440, 1600), 8192),
            [2048, 2304]
        );
    }

    #[test]
    fn inferred_valid_head_is_renderable_but_cannot_drive_movement() {
        let valid = xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID;
        assert!(!head_tracked(valid));
        assert!(!head_tracked(valid | xr::SpaceLocationFlags::ORIENTATION_TRACKED));
        assert!(head_tracked(
            valid | xr::SpaceLocationFlags::POSITION_TRACKED | xr::SpaceLocationFlags::ORIENTATION_TRACKED
        ));
    }
}
