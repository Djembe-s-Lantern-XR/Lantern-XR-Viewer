//! Optional XR_EXT_hand_tracking. Keep handles and raw locations on the
//! session thread. The pose consumer receives only palm pose and segment directions.
use crate::{JointFrame, JointHand, SpatialPose};
use glam::{Mat3, Quat, Vec3};
use openxr as xr;

pub(super) struct Trackers {
    supported: bool,
    trackers: Option<[Option<xr::HandTracker>; 2]>,
    reported: u8,
}

impl Trackers {
    pub(super) fn new(instance: &xr::Instance, system: xr::SystemId) -> Self {
        let supported = instance.supports_hand_tracking(system).unwrap_or(false);
        log::info!("OpenXR hand joints supported={supported}");
        Self {
            supported,
            trackers: None,
            reported: 0,
        }
    }

    pub(super) fn sample(
        &mut self,
        session: &xr::Session<super::GraphicsApi>,
        head: &xr::Space,
        time: xr::Time,
        requested: bool,
        focused: bool,
    ) -> JointFrame {
        if !requested {
            self.trackers = None;
            return JointFrame::Off;
        }
        if !self.supported {
            return JointFrame::Unavailable;
        }
        if !focused {
            return JointFrame::Off;
        }
        let trackers = self.trackers.get_or_insert_with(|| {
            [xr::Hand::LEFT, xr::Hand::RIGHT].map(|side| match session.create_hand_tracker(side) {
                Ok(handle) => Some(handle),
                Err(e) => {
                    log::warn!("Optional OpenXR hand tracker unavailable for {side:?}: {e}");
                    None
                }
            })
        });
        if trackers.iter().all(Option::is_none) {
            return JointFrame::Unavailable;
        }
        let hands = std::array::from_fn(|i| {
            let data = head.locate_hand_joints(trackers[i].as_ref()?, time).ok()??;
            let tracked = xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::POSITION_TRACKED;
            let points = data.map(|j| {
                let p = j.pose.position;
                let v = Vec3::new(p.x, p.y, p.z);
                (j.location_flags.contains(tracked) && v.is_finite()).then_some(v)
            });
            retarget(&points, if i == 0 { 1.0 } else { -1.0 })
        });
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
