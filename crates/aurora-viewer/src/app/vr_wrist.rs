//! The toolbar has one surface. Wrist tracking overrides its submitted pose,
//! never the user's floating or room-relative fallback layout.
use super::{MANAGER, PanelPlacement, State, Surface, VrPanelGeometry, spatial};
use aurora_render::SpatialPose as Pose;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Default, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Anchor {
    #[default]
    Head,
    Room,
    Left,
    Right,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Wrist {
    pub anchor: Anchor,
    offset: [f32; 3],
    angles: [f32; 3],
    scale: f32,
    pub opacity: f32,
    gesture: bool,
}
impl Default for Wrist {
    fn default() -> Self {
        Self {
            anchor: Anchor::Head,
            offset: [0.055, 0.11, 0.065],
            angles: [-42., 0., 0.],
            scale: 0.39,
            opacity: 0.95,
            gesture: false,
        }
    }
}
impl Wrist {
    fn hand(&self) -> Option<usize> {
        match self.anchor {
            Anchor::Left => Some(0),
            Anchor::Right => Some(1),
            _ => None,
        }
    }
    fn pose(&self, grip: Pose) -> Pose {
        let mirror = if self.anchor == Anchor::Right { -1. } else { 1. };
        let [pitch, yaw, roll] = self.angles.map(f32::to_radians);
        let mut position = Vec3::from_array(self.offset);
        position.x *= mirror;
        grip.compose(Pose {
            position,
            rotation: Quat::from_euler(glam::EulerRot::YXZ, yaw * mirror, pitch, roll * mirror),
        })
    }
    pub(super) fn preferences(&mut self, ui: &mut egui::Ui, tracking: [bool; 2]) {
        use Anchor::*;
        ui.horizontal_wrapped(|ui| {
            for (anchor, label) in [
                (Head, aurora_i18n::tr!("ui-vr-anchor-head")),
                (Room, aurora_i18n::tr!("ui-vr-anchor-room")),
                (Left, aurora_i18n::tr!("ui-vr-anchor-left")),
                (Right, aurora_i18n::tr!("ui-vr-anchor-right")),
            ] {
                ui.selectable_value(&mut self.anchor, anchor, label);
            }
        });
        let Some(i) = self.hand() else { return };
        ui.horizontal_wrapped(|ui| {
            if ui.button(aurora_i18n::tr!("ui-vr-reset-wrist")).clicked() {
                *self = Self {
                    anchor: self.anchor,
                    ..Default::default()
                };
            }
            ui.label(if tracking[i] {
                aurora_i18n::tr!("ui-vr-tracked")
            } else {
                aurora_i18n::tr!("ui-vr-wrist-paused")
            });
        });
        ui.checkbox(&mut self.gesture, aurora_i18n::tr!("ui-vr-wrist-facing"));
        ui.add(egui::Slider::new(&mut self.scale, 0.2..=0.8).text(aurora_i18n::tr!("ui-vr-wrist-scale")));
        ui.add(egui::Slider::new(&mut self.opacity, 0.15..=1.).text(aurora_i18n::tr!("ui-vr-wrist-opacity")));
        ui.horizontal_wrapped(|ui| {
            for (axis, v) in ["X", "Y", "Z"].into_iter().zip(&mut self.offset) {
                ui.add(egui::DragValue::new(v).speed(0.002).range(-0.4..=0.4).prefix(axis).suffix(" m"));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (axis, v) in ["X", "Y", "Z"].into_iter().zip(&mut self.angles) {
                ui.add(
                    egui::DragValue::new(v)
                        .speed(0.5)
                        .range(-180.0..=180.)
                        .prefix(axis)
                        .suffix("\u{b0}"),
                );
            }
        });
    }
}
fn visible(p: Pose, was_visible: bool) -> bool {
    let facing = (p.rotation * Vec3::Z).dot((-p.position).normalize_or_zero());
    p.position.z < -0.08 && facing > if was_visible { 0.42 } else { 0.68 }
}

#[derive(Default)]
pub(super) struct Mount {
    pub size: Option<[f32; 2]>,
    pub hidden: bool,
    pub hand: Option<usize>,
    pub recall_until: Option<Instant>,
}
impl Mount {
    fn update(&mut self, w: &Wrist, grip: Option<Pose>) -> Option<Pose> {
        // Only a deliberate toolbar recall gets a temporary head-relative pose.
        // Tracking gaps and keyboard focus messages must never summon a panel.
        if self.recall_until.is_some_and(|until| Instant::now() < until) {
            self.hidden = false;
            self.hand = None;
            self.size = Some([0.68, 0.18]);
            return Some(Pose {
                position: Vec3::new(0., -0.32, -1.05),
                rotation: Quat::IDENTITY,
            });
        }
        self.recall_until = None;
        let Some(p) = grip.filter(|p| p.position.is_finite() && p.rotation.is_finite() && p.rotation.is_normalized()) else {
            self.hidden = true;
            self.hand = None;
            self.size = None;
            return None;
        };
        let pose = w.pose(p);
        self.hidden = w.gesture && !visible(pose, self.hand == w.hand() && !self.hidden);
        self.hand = w.hand();
        self.size = Some([0.94, 0.25].map(|m| m * w.scale.clamp(0.2, 0.8)));
        Some(pose)
    }
}
impl Surface {
    pub(super) fn hit_geometry(&self) -> VrPanelGeometry {
        let mut geometry = self.layout.geometry.clone();
        if let Some(size) = self.mount.size {
            geometry.metres = size;
        }
        geometry
    }
}
impl State {
    pub(super) fn wrist_frame(&mut self) {
        let Some(s) = self.surfaces.get_mut(&MANAGER) else { return };
        let Some(w) = self.workspace.as_ref().map(|ws| &ws.toolbar.wrist) else {
            return;
        };
        if let Some(i) = w.hand() {
            let grip = self.spatial.wrist_grip(i);
            let before = s.mount.hand;
            let was_hidden = s.mount.hidden;
            let p = s.mount.update(w, grip);
            if let Some(size) = &mut s.mount.size {
                size[1] *= s.layout.geometry.pixels[1] as f32 / 540.;
            }
            if was_hidden != s.mount.hidden {
                s.next = None;
            }
            if s.mount.hand != before {
                log::info!(
                    "XR toolbar mount hand={:?} tracked={} recalled={}",
                    w.anchor,
                    s.mount.hand.is_some(),
                    s.mount.recall_until.is_some()
                );
                s.next = None;
            }
            let Some(p) = p else {
                s.mailbox.clear_ready();
                return;
            };
            let (yaw, pitch, roll) = p.rotation.to_euler(glam::EulerRot::YXZ);
            s.mailbox.set_position([p.position.x, p.position.y + s.layout.geometry.drop]);
            s.mailbox.set_size(s.mount.size.unwrap_or(s.layout.geometry.metres));
            s.mailbox.set_placement(PanelPlacement {
                depth: -p.position.z - s.layout.geometry.distance,
                yaw,
                pitch,
                roll,
                pinned: false,
            });
            if s.mount.hidden {
                s.mailbox.clear_ready();
            }
        } else {
            s.mount = Mount::default();
            spatial::apply(s);
            if s.layout.geometry.pixels[1] > 540 {
                let mut size = s.layout.geometry.metres;
                size[1] *= s.layout.geometry.pixels[1] as f32 / 540.;
                s.mailbox.set_size(size);
                s.mount.size = Some(size);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_wrist_follows_selected_grip_and_hides_on_loss() {
        let mut mount = Mount::default();
        for (i, anchor) in [Anchor::Left, Anchor::Right].into_iter().enumerate() {
            let w = Wrist {
                anchor,
                ..Default::default()
            };
            let mut grip = Pose {
                position: Vec3::new(0.1, 0., -0.55),
                rotation: Quat::from_rotation_y(0.3),
            };
            let first = mount.update(&w, Some(grip)).unwrap();
            assert_eq!(mount.hand, Some(i));
            grip.position.y += 0.1;
            assert!((mount.update(&w, Some(grip)).unwrap().position.y - first.position.y - 0.1).abs() < 1e-5);
            assert!(!mount.hidden);
            assert!(mount.update(&w, None).is_none());
            assert!(mount.hidden && mount.hand.is_none());
        }
    }
    #[test]
    fn vr_1061_sleep_invalid_tracking_and_wake_do_not_rewrite_anchor() {
        let wrist = Wrist {
            anchor: Anchor::Right,
            ..Default::default()
        };
        let before = wrist.clone();
        let mut m = Mount::default();
        for _ in 0..64 {
            let p = m.update(&wrist, None);
            assert!(p.is_none() && m.hidden);
            let p = m.update(
                &wrist,
                Some(Pose {
                    position: Vec3::splat(f32::NAN),
                    rotation: Quat::IDENTITY,
                }),
            );
            assert!(p.is_none() && m.hidden && m.hand.is_none());
            let grip = Pose {
                position: Vec3::NEG_Z,
                rotation: Quat::IDENTITY,
            };
            let pose = m.update(&wrist, Some(grip)).unwrap();
            assert_eq!(pose.position, wrist.pose(grip).position);
            assert!(!m.hidden);
            assert_eq!(m.hand, Some(1));
            assert!(before == wrist);
        }
    }
    #[test]
    fn vr_wrist_hysteresis_and_tracking_recovery() {
        let mut mount = Mount::default();
        let w = Wrist {
            anchor: Anchor::Left,
            gesture: true,
            offset: [0.; 3],
            angles: [0.; 3],
            ..Default::default()
        };
        for (dot, hidden) in [(0.9f32, false), (0.55, false), (0.3, true), (0.55, true), (0.8, false)] {
            mount
                .update(
                    &w,
                    Some(Pose {
                        position: Vec3::NEG_Z,
                        rotation: Quat::from_rotation_y(dot.acos()),
                    }),
                )
                .unwrap();
            assert_eq!(mount.hidden, hidden);
        }
        assert!(mount.update(&w, None).is_none());
        assert!(mount.hidden && mount.hand.is_none());
        let mut grip = Pose {
            position: Vec3::NEG_Z,
            rotation: Quat::from_rotation_y(0.55_f32.acos()),
        };
        mount.update(&w, Some(grip)).unwrap();
        assert!(mount.hidden);
        grip.rotation = Quat::IDENTITY;
        mount.update(&w, Some(grip)).unwrap();
        assert!(!mount.hidden && mount.hand == Some(0));
        let right = Wrist {
            anchor: Anchor::Right,
            ..Default::default()
        };
        assert!(right.pose(Pose::default()).position.x < 0.);
    }

    #[test]
    fn vr_wrist_only_explicit_recall_can_show_without_tracking() {
        let w = Wrist {
            anchor: Anchor::Left,
            ..Default::default()
        };
        let mut mount = Mount::default();
        assert!(mount.update(&w, None).is_none());
        mount.recall_until = Some(Instant::now() + std::time::Duration::from_secs(4));
        let recalled = mount.update(&w, None).unwrap();
        assert!(recalled.position.z < 0. && !mount.hidden);
        mount.recall_until = Some(Instant::now());
        assert!(mount.update(&w, None).is_none());
        assert!(mount.hidden && mount.recall_until.is_none());
        let grip = Pose {
            position: Vec3::NEG_Z,
            rotation: Quat::IDENTITY,
        };
        assert_eq!(mount.update(&w, Some(grip)).unwrap().position, w.pose(grip).position);
        assert_eq!(mount.hand, Some(0));
    }

    #[test]
    fn vr_wrist_preset_persists_offsets_and_old_workspaces_default_to_manual_keyboard() {
        use super::super::vr_workspace_file::Workspace;
        let mut ws: Workspace = serde_json::from_str(r#"{"last_used":{},"presets":{},"toolbar":{"labels":true}}"#).unwrap();
        assert!(!ws.toolbar.auto_keyboard);
        ws.toolbar.wrist = Wrist {
            anchor: Anchor::Right,
            angles: [-25., 10., 22.],
            offset: [0.02, 0.09, 0.12],
            scale: 0.52,
            gesture: true,
            opacity: 0.71,
        };
        ws.preset_toolbars.insert("Music".into(), ws.toolbar.clone());
        let roundtrip: Workspace = serde_json::from_slice(&serde_json::to_vec(&ws).unwrap()).unwrap();
        assert!(roundtrip.preset_toolbars["Music"].wrist == ws.toolbar.wrist);
    }
}
