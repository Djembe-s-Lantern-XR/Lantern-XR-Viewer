//! Requests cross to the rendering worker without moving graphics/session ownership.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

/// Startup capabilities are independent from the request to enter VR.
#[derive(Clone, Copy)]
pub enum VrFeature {
    Panels,
    Workspace,
    Controllers,
}

impl VrFeature {
    pub fn enabled(self) -> bool {
        let key = match self {
            Self::Panels => "AURORA_VR_NEARBY_CHAT",
            Self::Workspace => "AURORA_VR_NATIVE_WORKSPACE",
            Self::Controllers => "AURORA_VR_CONTROLLERS",
        };
        Self::resolve(std::env::var_os(key).as_deref(), cfg!(all(windows, feature = "vr-defaults")))
    }

    fn resolve(value: Option<&std::ffi::OsStr>, default: bool) -> bool {
        value.map_or(default, |v| v == "1")
    }
}

#[test]
fn vr_startup_respects_overrides_without_requiring_a_launcher() {
    use std::ffi::OsStr;
    for default in [true, false] {
        assert_eq!(VrFeature::resolve(None, default), default);
        assert!(VrFeature::resolve(Some(OsStr::new("1")), default));
        for off in ["0", "", "invalid"] {
            assert!(!VrFeature::resolve(Some(OsStr::new(off)), default));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VrState {
    Unavailable,
    Off,
    Starting,
    Active,
    Stopping,
    Failed,
}
impl VrState {
    pub fn engaged(self) -> bool {
        matches!(self, Self::Starting | Self::Active | Self::Stopping)
    }
}
/// One coherent predicted VIEW-space sample, with its coordinate/reference identity.
#[derive(Debug, Clone, Copy)]
pub struct HeadPose {
    pub rotation: glam::Quat,
    pub position: glam::Vec3,
    pub rig_position: glam::Vec3,
    pub generation: u64,
    pub origin: Option<u64>,
    pub revision: u64,
    pub sampled: std::time::Instant,
    pub mode: crate::stereo_view::RigMode,
}
impl HeadPose {
    pub fn fresh(&self) -> bool {
        self.sampled.elapsed() <= std::time::Duration::from_millis(250)
    }
    pub fn matches(&self, origin: Option<u64>, revision: u64) -> bool {
        self.fresh() && self.origin == origin && self.revision == revision
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpatialPose {
    pub position: glam::Vec3,
    pub rotation: glam::Quat,
}
impl SpatialPose {
    pub fn compose(self, child: Self) -> Self {
        Self {
            position: self.position + self.rotation * child.position,
            rotation: (self.rotation * child.rotation).normalize(),
        }
    }
    pub fn inverse(self) -> Self {
        let rotation = self.rotation.inverse();
        Self {
            position: rotation * -self.position,
            rotation,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct VrHand {
    pub aim: Option<SpatialPose>,
    pub grip: Option<SpatialPose>,
    pub trigger: f32,
    pub squeeze: f32,
    pub stick: glam::Vec2,
    pub thumb: bool,
    pub primary: bool,
    pub secondary: bool,
    pub menu: bool,
}

/// Anatomical samples share the predicted head space and timestamp with
/// controller actions, but never synthesize a grip, trigger or pointer.
#[derive(Clone, Copy, Debug)]
pub struct JointHand {
    pub palm: SpatialPose,
    /// Thumb through little finger, proximal to distal. Unit segment
    /// directions in the palm frame (thumbward, forward, inward), scaled
    /// by 127. A missing digit falls back to animation independently.
    pub digits: [Option<[[i8; 3]; 3]>; 5],
}

#[derive(Clone, Copy, Debug, Default)]
pub enum JointFrame {
    #[default]
    Off,
    Unavailable,
    Sampling([Option<JointHand>; 2]),
}

#[derive(Clone, Copy, Debug)]
pub struct SpatialFrame {
    pub tracking: crate::vr_portal::Tracking,
    /// Predicted head transform in the same region frame as this pair of eyes.
    pub world_from_head: glam::Mat4,
    pub origin: Option<u64>,
    pub revision: u64,
    pub hands: [VrHand; 2],
    pub joints: JointFrame,
    /// Head in a fresh session-relative room frame. Hands are in head space.
    pub head: SpatialPose,
    pub sampled: std::time::Instant,
    pub rebased: bool,
}

pub(crate) const HAND_ACTIONS: u8 = 1 << 2;

pub(crate) struct Control {
    spatial: Mutex<Vec<SpatialFrame>>,
    /// Bits 0 and 1 request poses. Bit 2 separately permits bare-hand actions.
    pub(crate) optical_hands: AtomicU8,
    wanted: AtomicBool,
    state: AtomicU8,
    focused: AtomicBool,
    head_pose: Mutex<Option<HeadPose>>,
    reference: AtomicU64,
    default_resolution: AtomicU64,
    /// The runtime announced it is going away (`xr_frame::runtime_leaving`):
    /// VR is over for this renderer, which the viewer replaces by one
    /// without the runtime.
    runtime_lost: AtomicBool,
}
impl Control {
    pub fn new(available: bool) -> Self {
        Self {
            spatial: Mutex::default(),
            optical_hands: AtomicU8::new(0),
            wanted: AtomicBool::new(false),
            focused: AtomicBool::new(false),
            head_pose: Mutex::new(None),
            reference: AtomicU64::new(0),
            default_resolution: AtomicU64::new(0),
            runtime_lost: AtomicBool::new(false),
            state: AtomicU8::new(if available { VrState::Off } else { VrState::Unavailable } as u8),
        }
    }
    pub fn default_resolution(&self) -> Option<[u32; 2]> {
        let packed = self.default_resolution.load(Ordering::Acquire);
        let size = [(packed >> 32) as u32, packed as u32];
        (size[0] != 0 && size[1] != 0).then_some(size)
    }

    pub fn set_default_resolution(&self, size: Option<[u32; 2]>) {
        let packed = size.map_or(0, |[w, h]| (u64::from(w) << 32) | u64::from(h));
        self.default_resolution.store(packed, Ordering::Release);
    }

    pub fn head_pose(&self) -> Option<HeadPose> {
        if !self.focused() {
            return None;
        }
        self.head_pose.try_lock().ok().and_then(|pose| *pose).filter(HeadPose::fresh)
    }
    pub fn reference(&self, changed: bool) -> u64 {
        if changed {
            self.reference.fetch_add(1, Ordering::AcqRel) + 1
        } else {
            self.reference.load(Ordering::Acquire)
        }
    }
    pub fn set_head_pose(&self, mut pose: HeadPose) {
        let length = pose.rotation.length_squared();
        if !pose.rotation.is_finite()
            || !length.is_finite()
            || length < 1e-8
            || !pose.position.is_finite()
            || !pose.rig_position.is_finite()
        {
            return;
        }
        pose.rotation = pose.rotation.normalize();
        if let Ok(mut head) = self.head_pose.try_lock() {
            *head = Some(pose);
        }
    }
    pub fn runtime_lost(&self) -> bool {
        self.runtime_lost.load(Ordering::Acquire)
    }
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos", test))]
    pub fn lose_runtime(&self) {
        self.runtime_lost.store(true, Ordering::Release);
        self.finish(false);
        self.state.store(VrState::Unavailable as u8, Ordering::Release);
    }
    pub fn focused(&self) -> bool {
        self.focused.load(Ordering::Acquire)
    }
    pub fn take_spatial(&self) -> Vec<SpatialFrame> {
        self.spatial.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
    }
    pub fn allow_optical_hands(&self, sides: [bool; 2], interactions: bool) -> bool {
        let poses = u8::from(sides[0]) | (u8::from(sides[1]) << 1);
        let mask = if interactions && poses != 0 { poses | HAND_ACTIONS } else { poses };
        if self.optical_hands.load(Ordering::Acquire) == mask {
            return false;
        }
        // Serialize this change with queue insertion, including an XR frame
        // already being rendered under the previous source policy.
        if let Ok(mut queue) = self.spatial.lock() {
            self.optical_hands.store(mask, Ordering::Release);
            queue.clear();
        }
        true
    }
    pub fn push_spatial(&self, mut frame: SpatialFrame, sampled_mask: u8) {
        if let Ok(mut queue) = self.spatial.lock() {
            if self.optical_hands.load(Ordering::Acquire) != sampled_mask {
                return;
            }
            // Preserve short presses between viewer ticks. After a stall,
            // cancel captures instead of replaying stale actions.
            if queue.len() >= 32 || frame.rebased {
                queue.clear();
                frame.rebased = true;
            }
            queue.push(frame);
        }
    }
    pub fn set_focused(&self, focused: bool) {
        if !focused {
            self.take_spatial();
        }
        self.focused.store(focused, Ordering::Release);
    }
    pub fn state(&self) -> VrState {
        match self.state.load(Ordering::Acquire) {
            1 => VrState::Off,
            2 => VrState::Starting,
            3 => VrState::Active,
            4 => VrState::Stopping,
            5 => VrState::Failed,
            _ => VrState::Unavailable,
        }
    }
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos", test))]
    pub fn wanted(&self) -> bool {
        self.wanted.load(Ordering::Acquire)
    }
    pub fn request(&self, on: bool) -> bool {
        if self.state() == VrState::Unavailable {
            return false;
        }
        self.wanted.store(on, Ordering::Release);
        if let Ok(mut head) = self.head_pose.try_lock() {
            *head = None;
        }
        self.set_focused(false);
        self.state.store(
            if on {
                VrState::Starting
            } else if self.state().engaged() {
                VrState::Stopping
            } else {
                VrState::Off
            } as u8,
            Ordering::Release,
        );
        true
    }
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos", test))]
    pub fn started(&self) {
        self.state.store(
            if self.wanted() { VrState::Active } else { VrState::Stopping } as u8,
            Ordering::Release,
        );
    }
    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos", test))]
    pub fn finish(&self, failed: bool) {
        self.wanted.store(false, Ordering::Release);
        self.set_focused(false);
        if let Ok(mut head) = self.head_pose.try_lock() {
            *head = None;
        }
        self.state
            .store(if failed { VrState::Failed } else { VrState::Off } as u8, Ordering::Release);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample(rotation: glam::Quat) -> HeadPose {
        HeadPose {
            rotation,
            position: glam::Vec3::ZERO,
            rig_position: glam::Vec3::ZERO,
            generation: 1,
            mode: crate::stereo_view::RigMode::FirstPerson,
            origin: Some(42),
            revision: 0,
            sampled: std::time::Instant::now(),
        }
    }
    #[test]
    fn resolution_metadata_is_available_before_headset_focus() {
        let control = Control::new(true);
        assert_eq!(control.default_resolution(), None);
        control.set_default_resolution(Some([1440, 1600]));
        assert_eq!(control.default_resolution(), Some([1440, 1600]));
        assert!(!control.focused());
        control.set_default_resolution(None);
        assert_eq!(control.default_resolution(), None);
    }

    #[test]
    fn vr_feedback_rejects_invalid_positions_quaternions_and_stale_samples() {
        let control = Control::new(true);
        control.set_focused(true);
        control.set_head_pose(sample(glam::Quat::from_xyzw(f32::MAX, 0.0, 0.0, 1.0)));
        assert!(control.head_pose().is_none());
        let mut pose = sample(glam::Quat::IDENTITY);
        pose.position.x = f32::NAN;
        control.set_head_pose(pose);
        assert!(control.head_pose().is_none());
        let mut pose = sample(glam::Quat::IDENTITY);
        pose.sampled -= std::time::Duration::from_secs(1);
        control.set_head_pose(pose);
        assert!(control.head_pose().is_none());
    }
    #[test]
    fn vr_head_pose_is_coherent_and_clears_across_sessions_and_focus_loss() {
        let control = Control::new(true);
        control.request(true);
        let mut pose = sample(glam::Quat::from_rotation_y(1.2));
        pose.position = glam::Vec3::new(2.0, 3.0, 4.0);
        control.set_head_pose(pose);
        control.set_focused(true);
        let received = control.head_pose().expect("pose");
        assert_eq!(
            (received.rotation, received.position, received.generation, received.origin),
            (pose.rotation, pose.position, 1, Some(42))
        );
        control.set_focused(false);
        assert!(control.head_pose().is_none());
        control.finish(false);
        control.request(true);
        control.set_focused(true);
        assert!(control.head_pose().is_none());
        assert_eq!(control.reference(true), 1);
        assert_eq!(control.reference(true), 2);
    }
    #[test]
    fn vr_same_region_short_teleport_rejects_fresh_in_flight_old_revision() {
        let mut before = sample(glam::Quat::IDENTITY);
        before.position = glam::Vec3::new(0.5, 0.0, 1.6);
        assert!(before.matches(Some(42), 0));
        assert!(
            !before.matches(Some(42), 1),
            "a fresh sample at the same region is still stale after teleport"
        );
        before.revision = 1;
        assert!(before.matches(Some(42), 1));
    }
    #[test]
    fn vr_control_repeated_start_stop_and_retry() {
        let c = Control::new(true);
        for _ in 0..3 {
            assert!(c.request(true));
            assert!(c.wanted());
            assert_eq!(c.state(), VrState::Starting);
            c.started();
            assert_eq!(c.state(), VrState::Active);
            assert!(c.request(false));
            assert_eq!(c.state(), VrState::Stopping);
            c.finish(false);
            assert_eq!(c.state(), VrState::Off);
        }
        c.request(true);
        c.finish(true);
        assert_eq!(c.state(), VrState::Failed);
        assert!(c.request(true));
        assert_eq!(c.state(), VrState::Starting);
    }
    #[test]
    fn vr_control_unavailable_and_cancelled_start() {
        let unavailable = Control::new(false);
        assert!(!unavailable.request(true));
        assert!(!unavailable.wanted());
        let c = Control::new(true);
        c.request(true);
        c.request(false);
        c.started();
        assert_eq!(c.state(), VrState::Stopping);
        assert!(!c.wanted());
        c.finish(false);
        assert!(!c.state().engaged());
    }

    #[test]
    fn a_runtime_that_goes_away_ends_vr_and_refuses_new_requests() {
        let c = Control::new(true);
        assert!(!c.runtime_lost());
        c.request(true);
        c.started();
        c.lose_runtime();
        assert!(c.runtime_lost());
        assert_eq!(c.state(), VrState::Unavailable);
        assert!(!c.wanted());
        assert!(!c.request(true));
    }
}

#[cfg(test)]
#[test]
fn vr_spatial_controller_queue_preserves_short_taps_and_clears_on_focus_loss() {
    let control = Control::new(true);
    let mut frame = SpatialFrame {
        tracking: Default::default(),
        world_from_head: glam::Mat4::IDENTITY,
        origin: None,
        revision: 0,
        hands: Default::default(),
        joints: Default::default(),
        head: Default::default(),
        sampled: std::time::Instant::now(),
        rebased: false,
    };
    assert!(control.allow_optical_hands([true, false], true));
    frame.hands[0].trigger = 1.;
    control.push_spatial(frame, 1 | HAND_ACTIONS);
    assert!(control.allow_optical_hands([true, false], false));
    control.push_spatial(frame, 1 | HAND_ACTIONS); // An in-flight press while disabling interactions.
    assert!(control.take_spatial().is_empty());
    control.push_spatial(frame, 1);
    assert!(control.allow_optical_hands([false, false], false));
    control.push_spatial(frame, 1); // Old-policy frame still in flight during Apply.
    assert!(control.take_spatial().is_empty());
    assert!(!control.allow_optical_hands([false, false], false));
    frame.hands[0].trigger = 0.;
    for t in [0., 1., 0.] {
        frame.hands[1].trigger = t;
        control.push_spatial(frame, 0);
    }
    let samples = control.take_spatial();
    assert_eq!(samples.iter().map(|f| f.hands[1].trigger).collect::<Vec<_>>(), vec![0., 1., 0.]);
    control.push_spatial(frame, 0);
    control.set_focused(false);
    assert!(control.take_spatial().is_empty());
    for _ in 0..33 {
        control.push_spatial(frame, 0);
    }
    let samples = control.take_spatial();
    assert_eq!(samples.len(), 1);
    assert!(samples[0].rebased);
}
