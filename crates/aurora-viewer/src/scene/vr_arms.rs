//! Local presentation only. Consume the same predicted XR frame as the
//! window manager, before pointer ownership or handedness changes. Neither
//! controller actions nor the simulator's animation state are modified.

use super::{anim::Rig, hand_ik};
use crate::camera::VrView;
mod fingers;
use aurora_render::{JointFrame, SpatialFrame, SpatialPose};
pub(super) use fingers::tip_offsets;
use glam::{Mat3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const MAX_AGE: Duration = Duration::from_millis(200);

/// Per-side selection is independent of the hand that operates the UI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Source {
    #[default]
    Controller,
    Auto,
    Joints,
    Animation,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ArmSettings {
    pub enabled: bool,
    pub strength: u8,
    pub wrist_pitch_deg: i16,
    /// Per bare hand, in the measured palm's local axes. Controller grip
    /// pitch remains a separate calibration in the controller frame.
    pub hand_trim_deg: [[i16; 3]; 2],
    pub finger_spread: u8,
    pub source: [Source; 2],
    pub follow_arms: bool,
    pub wrists: bool,
    pub steer_elbows: bool,
    pub swivel: u8,
    pub twist: u8,
    pub fingers: bool,
    /// Bare hands may animate the avatar without owning any controller actions.
    pub hand_interactions: bool,
}

impl Default for ArmSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            strength: 100,
            wrist_pitch_deg: -90,
            hand_trim_deg: [[0; 3]; 2],
            finger_spread: 100,
            source: [Source::Controller; 2],
            follow_arms: true,
            wrists: true,
            steer_elbows: true,
            swivel: 58,
            twist: 55,
            fingers: false,
            hand_interactions: false,
        }
    }
}

impl ArmSettings {
    fn palm_trim(&self, i: usize) -> Quat {
        let [pitch, yaw, roll] = self.hand_trim_deg[i].map(|a| f32::from(a.clamp(-180, 180)).to_radians());
        Quat::from_rotation_x(pitch) * Quat::from_rotation_y(-yaw) * Quat::from_rotation_z(-roll)
    }

    pub(crate) fn needs_joints(self) -> bool {
        self.optical_hands().contains(&true)
    }

    pub(crate) fn optical_hands(self) -> [bool; 2] {
        self.source
            .map(|s| self.enabled && (self.follow_arms || self.fingers) && matches!(s, Source::Auto | Source::Joints))
    }
}

#[derive(Clone, Copy, Default)]
struct Hand {
    digits: [fingers::Digit; 5],
    from_joints: bool,
    transition: f32,
    pose: SpatialPose,
    blend: f32,
}

#[derive(Default)]
pub(crate) struct Tracker {
    settings: ArmSettings,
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
        self.settings = settings;
        for (i, hand) in self.hands.iter_mut().enumerate() {
            let input = frame.hands[i];
            let grip = input.grip.filter(|g| g.position.is_finite() && g.rotation.is_normalized());
            let joints = match frame.joints {
                JointFrame::Sampling(values) => values[i].filter(|h| h.palm.position.is_finite() && h.palm.rotation.is_normalized()),
                _ => None,
            };
            let from_joints = match settings.source[i] {
                Source::Animation => {
                    *hand = Hand::default();
                    continue;
                }
                Source::Controller => false,
                Source::Auto => grip.is_none(),
                Source::Joints => true,
            };
            let digits = joints.filter(|_| settings.fingers && from_joints);
            for (n, digit) in hand.digits.iter_mut().enumerate() {
                digit.update(digits.and_then(|h| h.digits[n]), dt);
            }
            let sample = if from_joints {
                joints.map(|h| SpatialPose {
                    rotation: (h.palm.rotation * settings.palm_trim(i)).normalize(),
                    ..h.palm
                })
            } else {
                grip.map(|mut g| {
                    g.rotation *= pitch;
                    g
                })
            };
            let target = if let Some(g) = sample.filter(|_| settings.follow_arms) {
                let position = if mode == VrView::Avatar {
                    head.transform_vector3(g.position)
                } else {
                    head.transform_point3(g.position)
                };
                let rotation = (q * g.rotation).normalize();
                if hand.blend > 0. && hand.from_joints != from_joints {
                    hand.transition = 0.1;
                }
                hand.from_joints = from_joints;
                if hand.transition > 0. && hand.blend > 0. {
                    let t = (dt / hand.transition).min(1.);
                    hand.pose.position = hand.pose.position.lerp(position, t);
                    hand.pose.rotation = hand.pose.rotation.slerp(rotation, t).normalize();
                    hand.transition -= dt;
                } else {
                    hand.pose = SpatialPose { position, rotation };
                    hand.transition = 0.;
                }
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
        if self.hands.iter().all(|h| h.blend <= 0.0 && h.digits.iter().all(|d| !d.active()))
            || !model.is_finite()
            || model.determinant() <= 0.00001
        {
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
        Some(Targets {
            hands,
            relative,
            settings: self.settings,
        })
    }
}

pub(super) struct Targets {
    settings: ArmSettings,
    hands: [Hand; 2],
    relative: bool,
}

const BONES: [[&str; 3]; 2] = [
    ["mShoulderLeft", "mElbowLeft", "mWristLeft"],
    ["mShoulderRight", "mElbowRight", "mWristRight"],
];

// Swivel the bend plane about the reach vector, never the hand target.
// Thumb roll gives a signed cue bounded at either extreme without an
// atan2 discontinuity across +/-180 degrees. Include gentle yaw steering.
fn elbow_pole(side: f32, orientation: Quat, reach: Vec3, settings: ArmSettings) -> Vec3 {
    let rest = Vec3::new(-0.4, side * 0.7, -1.0);
    let Some(axis) = reach.try_normalize().filter(|_| settings.steer_elbows) else {
        return rest;
    };
    let thumb = orientation * Vec3::Y;
    let forward = orientation * Vec3::NEG_Z;
    let roll = thumb.dot(axis.cross(Vec3::Z));
    let turn = forward.dot(Vec3::Y);
    let angle = (roll - 0.45 * turn).clamp(-1., 1.) * f32::from(settings.swivel.min(100)) * 0.013;
    Quat::from_axis_angle(axis, angle) * rest
}

fn distribute_twist(solved: &mut [Quat; 3], rest: Quat, axis: Vec3, amount: u8) {
    let Some(axis) = axis.try_normalize() else { return };
    let delta = solved[2] * rest.inverse();
    // Sine of the axial component. Invariant to quaternion sign and
    // continuous even if a controller goes all the way around.
    let angle = 2. * delta.w * delta.xyz().dot(axis) * (f32::from(amount.min(100)) * 0.01);
    let twist = Quat::from_axis_angle(axis, angle);
    solved[1] = (solved[1] * twist).normalize();
    solved[2] = (twist.inverse() * solved[2]).normalize();
}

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
        let bones = fingers::Pose {
            rig,
            rotations,
            positions,
            scale,
        };
        for (i, hand) in self.hands.iter().enumerate() {
            bones.apply(&hand.digits, i, self.settings.finger_spread, &mut output);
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
                rotation: self
                    .settings
                    .wrists
                    .then(|| (hand.pose.rotation * Quat::from_mat3(&basis)).normalize()),
                contact: Vec3::Y * (side * 0.065 * scale.get(w).unwrap_or(&rig.scale[w]).y),
            };
            let pole = elbow_pole(side, hand.pose.rotation, target.position - point(a), self.settings);
            let Some(mut solved) = hand_ik::solve([a, b, w].map(point), [qa, qb, qw], parent, target, pole) else {
                continue;
            };
            if self.settings.wrists && self.settings.twist > 0 {
                // The elbow-to-wrist axis is in the elbow's local space.
                // Twisting about it preserves the segment. Counter-rotate the
                // wrist so the rendered palm still meets the same target.
                let axis = qb.inverse() * (point(w) - point(b));
                distribute_twist(&mut solved, rig.local_rot[w], axis, self.settings.twist);
            }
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
