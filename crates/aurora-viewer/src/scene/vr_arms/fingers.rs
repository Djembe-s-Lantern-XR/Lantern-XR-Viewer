//! Local Bento rotations. Never write joint translations or change bone lengths.
use super::{Quat, Rig, Vec3};

#[derive(Clone, Copy, Default)]
pub(super) struct Digit {
    angles: [f32; 4],
    blend: f32,
}

impl Digit {
    pub(super) fn active(self) -> bool {
        self.blend > 0.
    }

    pub(super) fn update(&mut self, sample: Option<[i8; 4]>, dt: f32) {
        let step = dt / 0.12;
        if let Some(angles) = sample {
            let alpha = if self.active() { 1. - (-dt / 0.035).exp() } else { 1. };
            for (angle, degrees) in self.angles.iter_mut().zip(angles) {
                *angle += (f32::from(degrees).to_radians() - *angle) * alpha;
            }
            self.blend = (self.blend + step).min(1.);
        } else {
            self.blend = (self.blend - step).max(0.);
        }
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

pub(super) fn apply(digits: &[Digit; 5], i: usize, rig: &Rig, rotations: &[Quat], output: &mut Option<Vec<Quat>>) {
    let side = if i == 0 { 1. } else { -1. };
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
        // The thumb's bind axis is diagonal, the other fingers extend along
        // signed Y. Derive flexion from this avatar's bind pose, aiming into
        // the palm (-Z) on both sides. Retain the avatar's authored splay.
        let Some(axis) = rig.local_pos[b].cross(Vec3::NEG_Z).try_normalize() else {
            continue;
        };
        let result = output.get_or_insert_with(|| rotations.to_vec());
        for (k, j) in [a, b, c].into_iter().enumerate() {
            let mut motion = Quat::from_axis_angle(axis, digit.angles[k]);
            if k == 0 {
                motion = Quat::from_rotation_z(-side * digit.angles[3]) * motion;
            }
            result[j] = rotations[j].slerp((rig.local_rot[j] * motion).normalize(), digit.blend).normalize();
        }
    }
}
