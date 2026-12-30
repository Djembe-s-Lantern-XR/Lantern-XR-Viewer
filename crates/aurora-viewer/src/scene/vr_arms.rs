//! Local presentation only. Consume the same predicted grip samples as the
//! window manager, before pointer ownership or handedness changes. Neither
//! controller actions nor the simulator's animation state are modified.

use super::{anim::Rig, hand_ik};
use crate::camera::VrView;
use aurora_render::{SpatialFrame, SpatialPose};
use glam::{Mat3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const MAX_AGE: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ArmSettings {
    pub enabled: bool,
    pub strength: u8,
    pub wrist_pitch_deg: i16,
}

impl Default for ArmSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            strength: 100,
            wrist_pitch_deg: -90,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Hand {
    pose: SpatialPose,
    blend: f32,
}

#[derive(Default)]
pub(crate) struct Tracker {
    space: Option<(u64, u64, VrView)>,
    last: Option<Instant>,
    hands: [Hand; 2],
}

// Normalize the basis independently. A shaped avatar joint can include
// nonuniform scale, which must never become a part of a wrist rotation.
fn rotation(m: Mat4) -> Option<Quat> {
    let axes = Mat3::from_cols(
        m.x_axis.truncate().try_normalize()?,
        m.y_axis.truncate().try_normalize()?,
        m.z_axis.truncate().try_normalize()?,
    );
    (axes.determinant() > 0.999).then(|| Quat::from_mat3(&axes).normalize())
}

impl Tracker {
    pub(crate) fn update(
        &mut self,
        sample: Option<&SpatialFrame>,
        view: Option<VrView>,
        origin: Option<u64>,
        revision: u64,
        settings: ArmSettings,
        now: Instant,
    ) {
        let (Some(origin), Some(mode @ (VrView::FirstPerson | VrView::Avatar))) = (origin, view) else {
            *self = Self::default();
            return;
        };
        let space = Some((origin, revision, mode));
        if !settings.enabled || space != self.space || self.last.is_some_and(|t| now.saturating_duration_since(t) > MAX_AGE) {
            *self = Self::default();
        }
        // The application may poll more often than the XR render thread.
        let Some(frame) = sample.filter(|_| settings.enabled) else { return };
        let head = frame.world_from_head;
        let Some(q) = rotation(head).filter(|_| {
            !frame.rebased
                && frame.origin == Some(origin)
                && frame.revision == revision
                && now.saturating_duration_since(frame.sampled) <= MAX_AGE
                && head.is_finite()
        }) else {
            *self = Self::default();
            return;
        };
        let dt = self
            .last
            .map_or(1.0 / 72.0, |last| frame.sampled.saturating_duration_since(last).as_secs_f32());
        self.last = Some(frame.sampled);
        self.space = space;
        // Rotate in each grip's local frame before mapping the skeleton.
        // The controller centre is still the palm contact. Input rays,
        // grip actions and the wrist toolbar keep the original XR poses.
        let pitch = Quat::from_rotation_x(f32::from(settings.wrist_pitch_deg.clamp(-180, 180)).to_radians());
        for (hand, input) in self.hands.iter_mut().zip(&frame.hands) {
            let grip = input.grip.filter(|g| g.position.is_finite() && g.rotation.is_normalized());
            let target = if let Some(g) = grip {
                // Orbit camera translation must not pull the hands away from
                // the avatar. Its offset is reconstructed from the posed eyes.
                hand.pose.position = if mode == VrView::Avatar {
                    head.transform_vector3(g.position)
                } else {
                    head.transform_point3(g.position)
                };
                hand.pose.rotation = (q * g.rotation * pitch).normalize();
                f32::from(settings.strength.clamp(1, 100)) / 100.0
            } else {
                0.0
            };
            // Ease each side in/out separately. Do not add latency to the
            // controller trajectory itself while the pose is valid.
            let step = dt / 0.12;
            hand.blend += (target - hand.blend).clamp(-step, step);
        }
    }

    pub(super) fn targets(&self, model: Mat4) -> Option<Targets> {
        let (.., view) = self.space?;
        if self.hands.iter().all(|h| h.blend <= 0.0) || !model.is_finite() || model.determinant() <= 0.00001 {
            return None;
        }
        let inverse = model.inverse();
        let q = rotation(inverse)?;
        let relative = view == VrView::Avatar;
        let hands = self.hands.map(|mut hand| {
            hand.pose.position = if relative {
                inverse.transform_vector3(hand.pose.position)
            } else {
                inverse.transform_point3(hand.pose.position)
            };
            hand.pose.rotation = (q * hand.pose.rotation).normalize();
            hand
        });
        Some(Targets { hands, relative })
    }
}

pub(super) struct Targets {
    hands: [Hand; 2],
    relative: bool,
}

const BONES: [[&str; 3]; 2] = [
    ["mShoulderLeft", "mElbowLeft", "mWristLeft"],
    ["mShoulderRight", "mElbowRight", "mWristRight"],
];

impl Targets {
    pub(super) fn solve(&self, rig: &Rig, rotations: &[Quat], pelvis: Vec3, positions: &[Vec3], scale: &[Vec3]) -> Option<Vec<Quat>> {
        let world = rig.world_with(rotations, pelvis, positions, scale);
        let point = |i: usize| world[i].w_axis.truncate();
        let offset = if self.relative {
            match (rig.names.get("mEyeLeft"), rig.names.get("mEyeRight")) {
                (Some(&l), Some(&r)) => (point(l) + point(r)) * 0.5,
                _ => point(*rig.names.get("mHead")?),
            }
        } else {
            Vec3::ZERO
        };
        let mut output = None;
        for (i, hand) in self.hands.iter().enumerate() {
            if hand.blend <= 0.0 {
                continue;
            }
            let [Some(&a), Some(&b), Some(&w)] = BONES[i].map(|name| rig.names.get(name)) else {
                continue;
            };
            if rig.parent[b] != Some(a) || rig.parent[w] != Some(b) {
                continue;
            }
            let Some(parent) = rig.parent[a].and_then(|p| rotation(world[p])) else {
                continue;
            };
            let [Some(qa), Some(qb), Some(qw)] = [a, b, w].map(|j| rotation(world[j])) else {
                continue;
            };
            // SL fingers extend along +/-Y and thumbs towards +X. In calibrated
            // grip space point fingers down -Z, thumb up and palms inward.
            let side = if i == 0 { 1.0 } else { -1.0 };
            let basis = Mat3::from_cols(Vec3::Y, -side * Vec3::Z, -side * Vec3::X);
            let target = hand_ik::Target {
                position: offset + hand.pose.position,
                rotation: Some((hand.pose.rotation * Quat::from_mat3(&basis)).normalize()),
                contact: Vec3::Y * (side * 0.065 * scale.get(w).unwrap_or(&rig.scale[w]).y),
            };
            // The elbow pole is in the avatar's frame, down and out.
            let pole = Vec3::new(-0.4, side * 0.7, -1.0);
            let Some(solved) = hand_ik::solve([a, b, w].map(point), [qa, qb, qw], parent, target, pole) else {
                continue;
            };
            let result = output.get_or_insert_with(|| rotations.to_vec());
            for (j, q) in [a, b, w].into_iter().zip(solved) {
                result[j] = rotations[j].slerp(q, hand.blend).normalize();
            }
        }
        output
    }
}

#[cfg(test)]
mod tests;
