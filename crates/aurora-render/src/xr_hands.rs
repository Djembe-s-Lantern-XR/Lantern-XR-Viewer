//! Keep raw joints and tracker handles on the XR thread. A runtime may
//! expose a bare hand as a Touch controller, complete with aim and trigger.
//! On runtimes with EXT hand source selection, restricted sides request
//! controller data only. Never send their joint locations to the viewer.
use crate::{JointFrame, JointHand, SpatialPose, VrHand};
use glam::{Mat3, Quat, Vec3};
use openxr as xr;
use std::ptr;
use xr::sys::{self, HandTrackingDataSourceEXT as Source};

pub(super) struct Trackers {
    supported: bool,
    source_selection: bool,
    trackers: [Option<xr::HandTracker>; 2],
    configured: [Option<bool>; 2],
    reported: u8,
}

impl Trackers {
    pub(super) fn new(instance: &xr::Instance, system: xr::SystemId) -> Self {
        let supported = instance.supports_hand_tracking(system).unwrap_or(false);
        let source_selection = supported && instance.exts().ext_hand_tracking_data_source.is_some();
        log::info!("OpenXR hand joints supported={supported} controller source filter={source_selection}");
        Self {
            supported,
            source_selection,
            trackers: Default::default(),
            configured: [None; 2],
            reported: 0,
        }
    }

    pub(super) fn sample(
        &mut self,
        session: &xr::Session<super::GraphicsApi>,
        head: &xr::Space,
        time: xr::Time,
        optical_hands: u8,
        focused: bool,
        actions: &mut [Permission; 2],
    ) -> JointFrame {
        if !focused {
            *actions = [Permission(false); 2];
            return JointFrame::Off;
        }
        if !self.supported {
            return if optical_hands == 0 {
                JointFrame::Off
            } else {
                JointFrame::Unavailable
            };
        }
        let mut hands = [None; 2];
        let mut available = false;
        for (i, side) in [xr::Hand::LEFT, xr::Hand::RIGHT].into_iter().enumerate() {
            let optical = optical_hands & (1 << i) != 0;
            if self.configured[i] != Some(optical) {
                // Release the previous handle before changing sources. Each
                // side has its own lifetime, including failed creation.
                self.trackers[i] = None;
                self.configured[i] = Some(optical);
                self.reported &= !(1 << i);
                if optical || self.source_selection {
                    let result = if self.source_selection {
                        source_tracker(session, side, optical)
                    } else {
                        session.create_hand_tracker(side)
                    };
                    match result {
                        Ok(handle) => self.trackers[i] = Some(handle),
                        Err(e) => log::warn!("OpenXR tracker unavailable for {side:?}, optical={optical}: {e}"),
                    }
                }
            }
            let allow = optical && optical_hands & crate::vr_control::HAND_ACTIONS != 0;
            let tracker = self.trackers[i].as_ref();
            available |= optical && tracker.is_some();
            if self.source_selection {
                // Locate once. The same predicted sample determines both pose and
                // input ownership, including the transition back to a controller.
                let mut data = [xr::HandJointLocation::default(); xr::HAND_JOINT_COUNT];
                let source = tracker.and_then(|t| locate_source(session, head, time, t, &mut data));
                actions[i] = Permission::for_source(source, allow);
                if optical && source == Some(Source::UNOBSTRUCTED) {
                    hands[i] = tracked_pose(data, i);
                }
            } else if optical {
                // Without source labels there is no reliable way to tell a real
                // trigger from a pinch. Keep a pose-only side strictly passive.
                actions[i] = Permission(allow);
                if let Some(t) = tracker
                    && let Ok(Some(data)) = head.locate_hand_joints(t, time)
                {
                    hands[i] = tracked_pose(data, i);
                }
            }
        }
        if optical_hands == 0 {
            return JointFrame::Off;
        }
        if !available {
            return JointFrame::Unavailable;
        }
        // Capability diagnostics once per side, never record poses.
        for (i, hand) in hands.iter().enumerate() {
            if let Some(hand) = hand
                && self.reported & (1 << i) == 0
            {
                log::info!("OpenXR hand joints active side={i} digits={}", hand.digits.iter().flatten().count());
                self.reported |= 1 << i;
            }
        }
        JointFrame::Sampling(hands)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Permission(pub(super) bool);

impl Permission {
    fn for_source(source: Option<Source>, interactions: bool) -> Self {
        Self(source == Some(Source::CONTROLLER) || (interactions && source == Some(Source::UNOBSTRUCTED)))
    }

    // Treat an unconfirmed controller as tracking loss, never a deliberate
    // button release. Don't even locate its grip, pointer or read a trigger.
    pub(super) fn sample(self, read: impl FnOnce() -> VrHand) -> VrHand {
        if self.0 { read() } else { VrHand::default() }
    }
}

fn source_tracker(session: &xr::Session<super::GraphicsApi>, hand: xr::Hand, optical: bool) -> xr::Result<xr::HandTracker> {
    use sys::Handle as _;
    let fp = session
        .instance()
        .exts()
        .ext_hand_tracking
        .as_ref()
        .ok_or(sys::Result::ERROR_EXTENSION_NOT_PRESENT)?;
    let mut requested = [Source::CONTROLLER, Source::UNOBSTRUCTED];
    let source = sys::HandTrackingDataSourceInfoEXT {
        ty: sys::HandTrackingDataSourceInfoEXT::TYPE,
        next: ptr::null(),
        requested_data_source_count: if optical { 2 } else { 1 },
        requested_data_sources: requested.as_mut_ptr(),
    };
    let info = sys::HandTrackerCreateInfoEXT {
        ty: sys::HandTrackerCreateInfoEXT::TYPE,
        next: ptr::from_ref(&source).cast(),
        hand,
        hand_joint_set: sys::HandJointSetEXT::DEFAULT,
    };
    let mut handle = sys::HandTrackerEXT::NULL;
    // SAFETY: both extensions are enabled, the chain and its source array
    // live through the call. Restricted sides request only CONTROLLER.
    let result = unsafe { (fp.create_hand_tracker)(session.as_raw(), &info, &mut handle) };
    if result != sys::Result::SUCCESS {
        return Err(result);
    }
    // SAFETY: the new handle belongs to this session and ownership transfers once.
    Ok(unsafe { xr::HandTracker::from_raw(session, handle) })
}

fn locate_source(
    session: &xr::Session<super::GraphicsApi>,
    head: &xr::Space,
    time: xr::Time,
    tracker: &xr::HandTracker,
    data: &mut [xr::HandJointLocation; xr::HAND_JOINT_COUNT],
) -> Option<Source> {
    let fp = session.instance().exts().ext_hand_tracking.as_ref()?;
    let info = sys::HandJointsLocateInfoEXT {
        ty: sys::HandJointsLocateInfoEXT::TYPE,
        next: ptr::null(),
        base_space: head.as_raw(),
        time,
    };
    let mut state = sys::HandTrackingDataSourceStateEXT {
        ty: sys::HandTrackingDataSourceStateEXT::TYPE,
        next: ptr::null_mut(),
        is_active: false.into(),
        data_source: Source::from_raw(0),
    };
    let mut output = sys::HandJointLocationsEXT {
        ty: sys::HandJointLocationsEXT::TYPE,
        next: ptr::from_mut(&mut state).cast(),
        is_active: false.into(),
        joint_count: xr::HAND_JOINT_COUNT as u32,
        joint_locations: data.as_mut_ptr(),
    };
    // SAFETY: source_tracker chained the required source selection.
    // Head and tracker belong to this session. All output storage is local.
    let result = unsafe { (fp.locate_hand_joints)(tracker.as_raw(), &info, &mut output) };
    (result == sys::Result::SUCCESS && bool::from(output.is_active) && bool::from(state.is_active)).then_some(state.data_source)
}

fn tracked_pose(data: [xr::HandJointLocation; xr::HAND_JOINT_COUNT], i: usize) -> Option<JointHand> {
    let tracked = xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::POSITION_TRACKED;
    let points = data.map(|j| {
        let p = j.pose.position;
        let v = Vec3::new(p.x, p.y, p.z);
        (j.location_flags.contains(tracked) && v.is_finite()).then_some(v)
    });
    retarget(&points, if i == 0 { 1.0 } else { -1.0 })
}

type Points = [Option<Vec3>; xr::HAND_JOINT_COUNT];

fn direction(delta: Vec3) -> Option<Vec3> {
    (0.002..0.24).contains(&delta.length()).then(|| delta.normalize())
}

// The anatomical frame is independent of the controller pitch calibration.
// +Y points across the palm toward the thumb, -Z along the middle finger.
// Joint order is the core EXT default joint set, including thumb metacarpal.
fn retarget(p: &Points, side: f32) -> Option<JointHand> {
    let wrist = p[1]?;
    let middle = p[12]?;
    let forward = direction(middle - wrist)?;
    let across = direction(p[7]? - p[22]?)?;
    let right = forward.cross(across);
    if right.length_squared() < 0.25 {
        return None;
    }
    let right = right.normalize();
    let up = right.cross(forward);
    let palm = SpatialPose {
        position: wrist.lerp(middle, 0.68),
        rotation: Quat::from_mat3(&Mat3::from_cols(right, up, -forward)).normalize(),
    };
    // Signed directions preserve thumb opposition, spread and extension.
    // No controller pitch or avatar bind-pose assumptions on the XR thread.
    let segment = |i: usize| {
        let v = direction(p[i + 1]? - p[i]?)?;
        Some([v.dot(up), v.dot(forward), side * v.dot(right)].map(|x| (x * 127.).round() as i8))
    };
    let digits = [2, 7, 12, 17, 22].map(|i| Some([segment(i)?, segment(i + 1)?, segment(i + 2)?]));
    Some(JointHand { palm, digits })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xr_hands_controller_filter_blocks_every_emulated_action_and_keeps_real_grips() {
        let full = VrHand {
            aim: Some(SpatialPose::default()),
            grip: Some(SpatialPose::default()),
            trigger: 1.,
            squeeze: 1.,
            stick: glam::Vec2::ONE,
            thumb: true,
            primary: true,
            secondary: true,
            menu: true,
        };
        for invalid in [None, Some(Source::UNOBSTRUCTED), Some(Source::from_raw(0))] {
            let off = Permission::for_source(invalid, false).sample(|| panic!("read a blocked hand"));
            let on = Permission::for_source(Some(Source::CONTROLLER), false).sample(|| full);
            assert!(off.aim.is_none() && off.grip.is_none());
            assert_eq!((off.trigger, off.squeeze, off.stick), (0., 0., glam::Vec2::ZERO));
            assert!(!(off.primary || off.secondary || off.thumb || off.menu));
            assert!(on.aim.is_some() && on.grip.is_some());
            assert_eq!((on.trigger, on.squeeze, on.stick), (1., 1., glam::Vec2::ONE));
            assert!(on.primary && on.secondary && on.thumb && on.menu);
        }
    }

    #[test]
    fn xr_hands_passive_fingers_keep_poses_but_never_generate_a_click() {
        let mut data = [xr::HandJointLocation::default(); xr::HAND_JOINT_COUNT];
        for (joint, p) in data.iter_mut().zip(sample()) {
            if let Some(p) = p {
                joint.location_flags = xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::POSITION_TRACKED;
                joint.pose.position = xr::Vector3f { x: p.x, y: p.y, z: p.z };
            }
        }
        assert!(tracked_pose(data, 0).is_some());
        for enabled in [false, true] {
            assert_eq!(Permission::for_source(Some(Source::UNOBSTRUCTED), enabled).0, enabled);
            assert!(Permission::for_source(Some(Source::CONTROLLER), enabled).0);
            assert!(!Permission::for_source(None, enabled).0);
            assert!(!Permission::for_source(Some(Source::from_raw(0)), enabled).0);
        }
    }

    fn sample() -> Points {
        let mut p = [None; xr::HAND_JOINT_COUNT];
        p[1] = Some(Vec3::ZERO);
        for (i, start) in [2, 7, 12, 17, 22].into_iter().enumerate() {
            for j in 0..4 {
                p[start + j] = Some(Vec3::new(0., (2. - i as f32) * 0.021, -0.09 - j as f32 * 0.025));
            }
        }
        p
    }

    #[test]
    fn xr_hands_mirrored_curl_and_incomplete_digit() {
        for side in [-1., 1.] {
            let mut p = sample();
            let flat = retarget(&p, side).unwrap();
            assert!(flat.palm.rotation.dot(Quat::IDENTITY).abs() > 0.999);
            assert_eq!(flat.digits[1], Some([[0, 127, 0]; 3]));
            p[9] = Some(p[8].unwrap() + Vec3::X * side * 0.03);
            p[10] = Some(p[9].unwrap() + Vec3::Z * 0.02);
            p[20] = None;
            let bent = retarget(&p, side).unwrap();
            assert_eq!(bent.digits[1], Some([[0, 127, 0], [0, 0, 127], [0, -127, 0]]));
            assert!(bent.digits[3].is_none());
            assert!(bent.digits[4].is_some());
            assert_eq!(bent.palm, flat.palm);
        }
    }

    #[test]
    fn xr_hands_preserve_outward_extension_and_thumb_opposition_after_rigid_motion() {
        let q = Quat::from_rotation_y(0.63) * Quat::from_rotation_x(-0.82);
        for side in [-1., 1.] {
            let mut p = sample();
            p[9] = Some(p[8].unwrap() - Vec3::X * side * 0.02);
            p[10] = Some(p[9].unwrap() - Vec3::X * side * 0.02);
            p[5] = Some(p[4].unwrap() - Vec3::Y * 0.02);
            let turned = p.map(|v| v.map(|x| q * x + Vec3::new(-0.32, 0.64, 0.08)));
            let h = retarget(&turned, side).unwrap();
            assert_eq!(h.digits[1].unwrap()[1], [0, 0, -127]);
            assert_eq!(h.digits[0].unwrap()[2], [-127, 0, 0]);
            assert!(h.palm.rotation.dot(q).abs() > 0.99999);
        }
    }

    #[test]
    fn xr_hands_rejects_collapsed_unknown_and_invalid_palm() {
        let mut p = sample();
        p[7] = p[22];
        assert!(retarget(&p, 1.).is_none());
        p[7] = Some(Vec3::NAN);
        assert!(retarget(&p, 1.).is_none());
        p[1] = None;
        assert!(retarget(&p, -1.).is_none());
    }
}
