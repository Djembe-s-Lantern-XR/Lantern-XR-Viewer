//! Local Bento rotations. Never write joint translations or change bone lengths.
use super::{Quat, Rig, Vec3};

#[derive(Clone, Copy, Default)]
pub(super) struct Digit {
    segments: [Vec3; 3],
    blend: f32,
}

impl Digit {
    pub(super) fn active(self) -> bool {
        self.blend > 0.
    }

    pub(super) fn update(&mut self, sample: Option<[[i8; 3]; 3]>, dt: f32) {
        let step = dt / 0.12;
        let directions = sample.and_then(|raw| {
            let [a, b, c] = raw.map(|v| Vec3::from_array(v.map(f32::from)).try_normalize());
            Some([a?, b?, c?])
        });
        if let Some(sample) = directions {
            let alpha = if self.active() { 1. - (-dt / 0.035).exp() } else { 1. };
            for (segment, target) in self.segments.iter_mut().zip(sample) {
                *segment = segment.lerp(target, alpha).try_normalize().unwrap_or(target);
            }
            self.blend = (self.blend + step).min(1.);
        } else {
            self.blend = (self.blend - step).max(0.);
        }
    }

    // Anatomical space has +X toward the thumb, +Y along the hand and
    // +Z into the palm. Unlike the other digits, the thumb crosses the
    // hand during opposition and cannot be constrained to one bend plane.
    fn targets(self, thumb: bool, spread: u8) -> [Vec3; 3] {
        if thumb {
            return self.segments;
        }
        let base = self.segments[0];
        // Avoid magnifying tiny lateral errors near a closed fist. Measure
        // the signed angle of each segment in a shared flexion plane so
        // sideways motion or extension cannot be mistaken for more curl.
        let projection = base.truncate().length();
        let spread_angle = base.x.atan2(base.y).clamp(-0.61, 0.61) * (projection / 0.4).min(1.);
        let (x, y) = spread_angle.sin_cos();
        let plane = Vec3::new(x, y, 0.);
        let (x, y) = (spread_angle * f32::from(spread.min(100)) * 0.01).sin_cos();
        let mut previous = 0.;
        let mut flex = 0.;
        std::array::from_fn(|k| {
            let segment = self.segments[k];
            let angle = segment.z.atan2(segment.dot(plane));
            let (sin, cos) = (angle - previous).sin_cos();
            previous = angle;
            let (min, max) = [(-0.25, 1.57), (-0.10, 1.9), (-0.12, 1.57)][k];
            flex += sin.atan2(cos).clamp(min, max);
            let (inward, along) = flex.sin_cos();
            Vec3::new(x * along, y * along, inward)
        })
    }
}

const DIGITS: [[[&str; 3]; 5]; 2] = [
    [
        ["mHandThumb1Left", "mHandThumb2Left", "mHandThumb3Left"],
        ["mHandIndex1Left", "mHandIndex2Left", "mHandIndex3Left"],
        ["mHandMiddle1Left", "mHandMiddle2Left", "mHandMiddle3Left"],
        ["mHandRing1Left", "mHandRing2Left", "mHandRing3Left"],
        ["mHandPinky1Left", "mHandPinky2Left", "mHandPinky3Left"],
    ],
    [
        ["mHandThumb1Right", "mHandThumb2Right", "mHandThumb3Right"],
        ["mHandIndex1Right", "mHandIndex2Right", "mHandIndex3Right"],
        ["mHandMiddle1Right", "mHandMiddle2Right", "mHandMiddle3Right"],
        ["mHandRing1Right", "mHandRing2Right", "mHandRing3Right"],
        ["mHandPinky1Right", "mHandPinky2Right", "mHandPinky3Right"],
    ],
];

pub(in crate::scene) fn tip_offsets(skeleton: &aurora_assets::Skeleton) -> [[Vec3; 5]; 2] {
    DIGITS.map(|hand| hand.map(|[_, _, tip]| skeleton.find(tip).map_or(Vec3::ZERO, |j| skeleton.joints[j].end)))
}

pub(super) struct Pose<'a> {
    pub rig: &'a Rig,
    pub rotations: &'a [Quat],
    pub positions: &'a [Vec3],
    pub scale: &'a [Vec3],
}

impl Pose<'_> {
    pub(super) fn apply(&self, digits: &[Digit; 5], i: usize, spread: u8, output: &mut Option<Vec<Quat>>) {
        let side = if i == 0 { 1. } else { -1. };
        let rig = self.rig;
        for (index, digit) in digits.iter().enumerate().filter(|(_, d)| d.active()) {
            let [Some(&a), Some(&b), Some(&c)] = DIGITS[i][index].map(|name| rig.names.get(name)) else {
                continue;
            };
            if rig.parent[b] != Some(a)
                || rig.parent[c] != Some(b)
                || rig.parent[a].is_none_or(|w| rig.names.get(super::BONES[i][2]) != Some(&w))
            {
                continue;
            }
            let offset = |j: usize| self.positions.get(j).copied().unwrap_or(rig.local_pos[j]);
            let displacements = [offset(b), offset(c), rig.finger_tips[i][index]];
            let targets = digit.targets(index == 0, spread).map(|v| Vec3::new(v.x, side * v.y, -v.z));
            let Some(local) = self.align([a, b, c], displacements, targets) else {
                continue;
            };
            let result = output.get_or_insert_with(|| self.rotations.to_vec());
            for (j, q) in [a, b, c].into_iter().zip(local) {
                result[j] = self.rotations[j].slerp(q, digit.blend).normalize();
            }
        }
    }

    // Map the actual scaled phalanx axis to the measured direction in the
    // parent frame. Applying a measured spread on top of bind rotations
    // leaves even a flat hand fanned out. Re-solve down the chain instead.
    fn align(&self, chain: [usize; 3], offsets: [Vec3; 3], targets: [Vec3; 3]) -> Option<[Quat; 3]> {
        let mut parent = Quat::IDENTITY;
        let mut local = [Quat::IDENTITY; 3];
        for (k, j) in chain.into_iter().enumerate() {
            let scale = self.scale.get(j).copied().unwrap_or(self.rig.scale[j]);
            let axis = (offsets[k] * scale).try_normalize()?;
            let rest = self.rig.local_rot[j];
            let wanted = (parent.inverse() * targets[k]).try_normalize()?;
            let bind = rest * axis;
            // Antipodal samples have no unique shortest rotation. Do not
            // let a single inferred joint flip a whole chain inside out.
            if bind.dot(wanted) < -0.98 {
                return None;
            }
            local[k] = (Quat::from_rotation_arc(bind, wanted) * rest).normalize();
            parent = (parent * local[k]).normalize();
        }
        Some(local)
    }
}
