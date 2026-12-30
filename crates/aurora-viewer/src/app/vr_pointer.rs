//! Static alpha textures. Only the compositor poses and physical sizes move.
//! Appended after content for layer admission, drawn in front of it. Never mirrored.
use super::{Input, Mode, Panels, Pose, Quat, State, Vec3, VrWindowId, ray};
use aurora_render::{VrPanelFrame, VrPanelGeometry, VrPanelMailbox};
use egui::{Color32, Stroke};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(in super::super) struct Options {
    hide: bool,
    always: bool,
    gaze: bool,
    gaze_hover: bool,
    timeout: f32,
    fade: f32,
    size: f32,
    cyan: bool,
    pub(in super::super) hold: f32,
    pub(in super::super) buzz: bool,
    pub(in super::super) segment: u32,
    pub(in super::super) storage: u32,
    pub(in super::super) days: u32,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            hide: true,
            always: false,
            gaze: false,
            gaze_hover: false,
            timeout: 1.5,
            fade: 0.3,
            size: 1.,
            cyan: false,
            hold: 1.5,
            buzz: false,
            segment: 16,
            storage: 512,
            days: 30,
        }
    }
}
impl Options {
    fn alpha(&self, age: Option<f32>, captured: bool) -> u8 {
        if captured || self.always || !self.hide {
            return 255;
        }
        let Some(age) = age else { return 0 };
        (255. * (1. - (age - self.timeout) / self.fade.max(0.001)).clamp(0., 1.)).round() as u8
    }
    pub(in super::super) fn ui(&mut self, ui: &mut egui::Ui) {
        use aurora_i18n::tr;
        ui.checkbox(&mut self.hide, tr!("lx-auto-hide"));
        ui.checkbox(&mut self.always, tr!("lx-always"));
        ui.checkbox(&mut self.gaze, tr!("lx-reticle"));
        ui.checkbox(&mut self.gaze_hover, tr!("lx-gaze-hover"));
        ui.checkbox(&mut self.cyan, tr!("lx-cyan"));
        ui.add(egui::Slider::new(&mut self.timeout, 0.3..=10.).suffix(" s").text(tr!("lx-timeout")));
        ui.add(
            egui::Slider::new(&mut self.fade, 0.0..=1.5)
                .suffix(" s")
                .text(tr!("lx-cursor-fade")),
        );
        ui.add(egui::Slider::new(&mut self.size, 0.5..=2.5).text(tr!("lx-cursor-size")));
        ui.add(egui::Slider::new(&mut self.hold, 0.5..=3.).suffix(" s").text(tr!("lx-recall-time")));
        ui.checkbox(&mut self.buzz, tr!("lx-hold-buzz"));
    }
    pub(in super::super) fn recording(&mut self, ui: &mut egui::Ui) {
        use aurora_i18n::tr;
        ui.label(tr!("lx-next-report"));
        ui.add(egui::Slider::new(&mut self.segment, 1..=64).text(tr!("lx-part")));
        ui.add(egui::Slider::new(&mut self.storage, 256..=8192).text(tr!("lx-storage")));
        ui.add(egui::Slider::new(&mut self.days, 1..=365).text(tr!("lx-days")));
    }
}
#[test]
fn vr107_mouse_timeout_depends_only_on_physical_activity() {
    let p = Options::default();
    assert_eq!(p.alpha(None, false), 0);
    assert_eq!(p.alpha(Some(1.5), false), 255);
    assert!((120..=135).contains(&p.alpha(Some(1.65), false)));
    assert_eq!(p.alpha(Some(2.), false), 0);
    assert_eq!(p.alpha(Some(20.), true), 255);
}

// Visual hint only. Use the room pose so looking around a stationary
// controller cannot wake it. No input, focus, or world pick is generated.
#[derive(Default)]
struct BeamWake(Option<(Pose, Instant)>);
impl BeamWake {
    fn visible(&mut self, aim: Option<Pose>, now: Instant) -> bool {
        let Some(pose) = aim else {
            self.0 = None;
            return false;
        };
        let moved = self.0.is_none_or(|(old, _)| {
            pose.position.distance_squared(old.position) >= 0.06 * 0.06 || (old.rotation * Vec3::Z).dot(pose.rotation * Vec3::Z) < 0.990
        });
        if moved {
            self.0 = Some((pose, now));
        }
        self.0
            .is_some_and(|(_, at)| now.saturating_duration_since(at) < Duration::from_secs(2))
    }
}

#[derive(Default)]
pub(in super::super) struct Markers {
    wake: [BeamWake; 2],
    previous_request: u8,
    report: Option<(Instant, [u8; 4])>,
    layers: [Option<Arc<VrPanelMailbox>>; 5],
    depth: f32,
    mouse: (u8, bool),
    previous: (u8, bool),
}
impl Markers {
    pub(super) fn rearm(&mut self) {
        self.wake = Default::default();
        self.previous_request = 0;
    }

    // A successful input sync alone cannot say whether a beam was drawn.
    // Only log state changes, without coordinates or keystrokes.
    fn report(&mut self, now: Instant, tracked: u8, requested: u8) {
        let previous = std::mem::replace(&mut self.previous_request, requested);
        if self.report.is_some_and(|(at, _)| now.duration_since(at) < Duration::from_secs(2)) {
            return;
        }
        let mut ready = 0;
        let mut capacity = 0;
        for i in 0..2 {
            if previous & (1 << i) != 0
                && let Some(m) = &self.layers[3 + i]
            {
                if m.ready() {
                    ready |= 1 << i;
                } else if m.capture_stats.state.load(std::sync::atomic::Ordering::Relaxed) == 2 {
                    capacity |= 1 << i;
                }
            }
        }
        let state = [tracked, requested, ready, capacity];
        if self.report.is_none_or(|(_, last)| state != last) {
            log::info!("XR beams tracked={tracked} requested={requested} last_ready={ready} capacity={capacity}");
            self.report = Some((now, state));
        }
    }
    pub(super) fn empty(&self) -> bool {
        self.layers.iter().all(Option::is_none)
    }
    fn show(&mut self, panels: &mut Panels, index: usize, pose: Pose, size: [f32; 2]) {
        let mailbox = self.layers[index].get_or_insert_with(|| {
            let geometry = VrPanelGeometry {
                pixels: [128, 128],
                metres: [0.04, 0.04],
                distance: 1.,
                drop: 0.,
                text_scale: 1.,
            };
            let mailbox = Arc::new(VrPanelMailbox::with_geometry(geometry));
            mailbox.enable_alpha();
            mailbox
        });
        if !mailbox.ready() || index == 0 && self.mouse != self.previous {
            if index == 0 {
                self.previous = self.mouse;
            }
            let ctx = egui::Context::default();
            let output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(128.))),
                    ..Default::default()
                },
                |ui| {
                    if index == 0 {
                        ui.multiply_opacity(self.mouse.0 as f32 / 255.);
                    }
                    let p = ui.painter();
                    let c = egui::pos2(64., 64.);
                    let color = if index == 0 && self.mouse.1 || index == 1 || index == 3 {
                        Color32::from_rgb(0, 232, 255)
                    } else {
                        Color32::from_rgb(255, 196, 48)
                    };
                    if index == 0 {
                        p.circle_stroke(c, 49., Stroke::new(12., Color32::BLACK));
                        p.circle_stroke(c, 49., Stroke::new(6., Color32::WHITE));
                        p.circle_filled(c, 17., Color32::BLACK);
                        p.circle_filled(c, 11., color);
                    } else if index <= 2 {
                        p.circle_filled(c, 49., Color32::BLACK);
                        p.circle_filled(c, 39., color);
                        p.circle_filled(c, 16., Color32::WHITE);
                    } else {
                        p.rect_filled(ui.max_rect(), 0., color.gamma_multiply(0.78));
                    }
                },
            );
            mailbox.publish(VrPanelFrame::new(&ctx, output));
        }
        mailbox.set_pointer(pose);
        mailbox.set_size(size);
        panels.push((VrWindowId(1000 + index as u64), mailbox.clone()));
    }
}
impl Input {
    // Only actual mouse events can acquire a mouse hover. Between them, keep
    // the existing tooltip while the cursor is visible and still over the
    // same point. A moving headset or wrist must not highlight a new widget.
    pub(in super::super) fn passive_hover(&self, old: Option<egui::Pos2>, hit: Option<egui::Pos2>) -> Option<egui::Pos2> {
        if let Some(i) = self.hand {
            return self.hands[i].aim.and(hit);
        }
        let options = &self.config.pointer;
        if options.gaze_hover {
            return hit;
        }
        let age = self.last_mouse?.elapsed().as_secs_f32();
        let point = old?;
        (options.alpha(Some(age), false) > 0 && hit?.distance_sq(point) <= 4.).then_some(point)
    }
    pub(in super::super) fn gaze_hover(&self) -> bool {
        self.config.pointer.gaze_hover
    }

    fn laser_visible(&self, i: usize, interactive: bool) -> bool {
        self.config.always_lasers
            || interactive
            || self.press.or(self.release_frame).is_some_and(|p| p.hand == i)
            || self.grab.is_some_and(|g| g.hand == i || g.resize.is_some())
    }
    pub(in super::super) fn cursor_visible(&self) -> bool {
        let index = self.hand.map_or(0, |hand| hand + 1);
        index == 0 || self.markers.layers[index].as_ref().is_some_and(|m| m.ready())
    }
}

fn distance(origin: Vec3, d: Vec3, pose: Pose) -> Option<f32> {
    let normal = pose.rotation * Vec3::Z;
    let t = normal.dot(pose.position - origin) / normal.dot(d);
    (t.is_finite() && t > 0.).then_some(t)
}
fn beam(start: Vec3, end: Vec3) -> Option<(Pose, [f32; 2])> {
    let y = (end - start).try_normalize()?;
    let x = y.cross(-start).try_normalize()?;
    let rotation = Quat::from_mat3(&glam::Mat3::from_cols(x, y, x.cross(y)));
    Some((
        Pose {
            position: (start + end) * 0.5,
            rotation,
        },
        [0.003, start.distance(end)],
    ))
}
impl State {
    fn ray_distance(&self, o: Vec3, d: Vec3) -> Option<f32> {
        let (id, _) = self.hit(o, d)?;
        let (position, rotation) = self.surfaces[&id].mailbox.view_pose()?;
        let s = &self.surfaces[&id];
        if s.mailbox.visible_arc() > 0. {
            return s.curved_hit(o, d, position, rotation).map(|p| p.1);
        }
        distance(o, d, Pose { position, rotation })
    }
    pub(in super::super) fn draw_pointers(&mut self, panels: &mut Panels) {
        let c = &self.spatial.config.pointer;
        let alpha = c.alpha(
            self.spatial.last_mouse.map(|t| t.elapsed().as_secs_f32()),
            self.router.pointer_captured() || self.dragging.is_some(),
        );
        let mouse = (self.mode() == Mode::Interface || self.spatial.last_mouse.is_some()) && alpha > 0;
        if self.spatial.hand.is_none() && (mouse || c.gaze) {
            self.spatial.markers.mouse = (if mouse { alpha } else { 255 }, c.cyan);
            let d = if mouse { Vec3::new(self.aim.x, self.aim.y, -1.) } else { -Vec3::Z };
            if let Some(depth) = self.ray_distance(Vec3::ZERO, d).or(self.spatial.scene.mouse_depth) {
                self.spatial.markers.depth = depth;
            }
            let z = if self.spatial.markers.depth > 0. {
                self.spatial.markers.depth
            } else {
                1.5
            };
            self.spatial.markers.show(
                panels,
                0,
                Pose {
                    position: d * z,
                    rotation: Quat::IDENTITY,
                },
                [z * 0.029 * c.size.clamp(0.5, 2.5); 2],
            );
        }
        let mut lines = [None; 2];
        let mut hints = [false; 2];
        let mut tracked = 0;
        let now = Instant::now();
        let recovering = panels.iter().any(|(id, _)| *id == super::super::RESCUE);
        self.spatial.shown = [None; 2];
        let first_marker = panels.len();
        for (i, line) in lines.iter_mut().enumerate() {
            let aim = self.spatial.hands[i].aim;
            let wake = self.spatial.markers.wake[i].visible(aim.map(|p| self.spatial.head.compose(p)), now);
            let Some(aim) = aim else { continue };
            tracked |= 1 << i;
            let (start, d) = ray(aim);
            let target = self.hit(start, d);
            self.spatial.shown[i] = target;
            let world_depth = self.spatial.scene.depth[i];
            hints[i] = !self.spatial.laser_visible(i, target.is_some() || world_depth.is_some());
            if hints[i] && !recovering && !wake {
                continue;
            }
            let hit = target.and_then(|(id, _)| {
                let (position, rotation) = self.surfaces[&id].mailbox.view_pose()?;
                let s = &self.surfaces[&id];
                if s.mailbox.visible_arc() > 0. {
                    return s.curved_hit(start, d, position, rotation).map(|p| p.1);
                }
                distance(start, d, Pose { position, rotation })
            });
            // A captured click has the same endpoint in egui and the headset.
            let captured = self
                .spatial
                .press
                .or(self.spatial.release_frame)
                .filter(|press| press.hand == i && !press.dragged)
                .and_then(|press| {
                    let s = self.surfaces.get(&press.id)?;
                    let (center, rotation) = s.mailbox.view_pose()?;
                    let g = s.hit_geometry();
                    let rect = super::super::window_rect(press.id, &s.layout);
                    Some(
                        center
                            + rotation
                                * super::super::curve::local(
                                    press.pos.x / rect.width(),
                                    press.pos.y / rect.height(),
                                    g.metres,
                                    s.mailbox.visible_arc(),
                                ),
                    )
                });
            let hit = hit.or(world_depth);
            let end = captured.unwrap_or(start + d * hit.unwrap_or(2.5));
            if end.z >= -0.04 {
                continue;
            }
            let size = end.length()
                * self.spatial.config.beam_scale.clamp(0.55, 1.8)
                * if captured.is_some() {
                    0.013
                } else if hit.is_some() {
                    0.020
                } else {
                    0.009
                };
            self.spatial.markers.show(
                panels,
                1 + i,
                Pose {
                    position: end,
                    rotation: Quat::IDENTITY,
                },
                [size; 2],
            );
            *line = beam(start, end);
        }
        let mut requested = 0;
        for (i, line) in lines.into_iter().enumerate() {
            if let Some((pose, size)) = line {
                requested |= 1 << i;
                self.spatial.markers.show(panels, 3 + i, pose, size);
            }
        }
        // Spare layers go to real targets before reacquisition hints.
        if hints[0] != hints[1] {
            panels[first_marker..].sort_by_key(|(id, _)| hints[((id.0 - 1001) % 2) as usize]);
        }
        self.spatial.markers.report(now, tracked, requested);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_looking_without_a_mouse_cannot_create_or_move_a_hover() {
        let mut input = Input::default();
        let p = egui::pos2(20., 10.);
        let q = egui::pos2(80., 60.);
        for gaze in [false, true] {
            input.config.pointer.gaze = gaze;
            assert_eq!(input.passive_hover(None, Some(p)), None);
        }
        input.last_mouse = Some(Instant::now());
        assert_eq!(input.passive_hover(Some(p), Some(p)), Some(p));
        assert_eq!(input.passive_hover(Some(p), Some(q)), None);
        assert_eq!(input.passive_hover(None, Some(q)), None);
        input.last_mouse = Some(Instant::now() - Duration::from_secs(3));
        assert_eq!(input.passive_hover(Some(p), Some(p)), None);
        input.config.pointer.gaze_hover = true;
        assert_eq!(input.passive_hover(None, Some(q)), Some(q));
        input.hand = Some(0);
        assert_eq!(input.passive_hover(None, Some(q)), None);
        input.hands[0].aim = Some(Pose::default());
        input.config.pointer.gaze_hover = false;
        assert_eq!(input.passive_hover(Some(p), Some(q)), Some(q));
        let opts: Options = serde_json::from_str(r#"{"gaze":true}"#).unwrap();
        assert!(opts.gaze && !opts.gaze_hover);
    }

    #[test]
    fn vr_walk_then_switch_back_to_both_lasers_without_a_trigger() {
        use winit::{
            event::ElementState,
            keyboard::{KeyCode, PhysicalKey},
        };
        let mut state = super::super::super::tests::offline_state();
        state.native_workspace = true;
        let mut panels = Panels::new();
        for key in [KeyCode::KeyW, KeyCode::ArrowRight] {
            for edge in [ElementState::Pressed, ElementState::Released] {
                assert_eq!(state.router.key(PhysicalKey::Code(key), edge, false), (false, false));
            }
            for (i, hand) in state.spatial.hands.iter_mut().enumerate() {
                hand.aim = Some(Pose {
                    position: Vec3::new(if i == 0 { -0.22 } else { 0.22 }, -0.20, -0.32),
                    rotation: Quat::IDENTITY,
                });
            }
            for interface in [false, true] {
                if interface {
                    state.begin_input(None);
                    assert!(state.router.cursor().is_none());
                }
                state.draw_pointers(&mut panels);
                let ids: Vec<_> = panels.drain(..).map(|(id, _)| id.0).collect();
                assert_eq!(ids, vec![1001, 1002, 1003, 1004]);
                assert!(state.spatial.hand.is_none() && !state.spatial.busy());
            }
            state.router.end();
            state.spatial.disconnect();
            state.draw_pointers(&mut panels);
            assert!(panels.is_empty());
        }
    }

    #[test]
    fn vr_beams_reappear_after_tracking_or_deliberate_motion_without_a_click() {
        let mut wake = BeamWake::default();
        let t = Instant::now();
        let rest = Pose {
            position: Vec3::new(0.15, -0.1, -0.4),
            rotation: Quat::IDENTITY,
        };
        assert!(wake.visible(Some(rest), t));
        let later = t + Duration::from_secs(3);
        let head = Pose {
            position: Vec3::X * 0.1,
            rotation: Quat::from_rotation_y(0.4),
        };
        assert!(!wake.visible(Some(head.compose(head.inverse().compose(rest))), later));
        assert!(!wake.visible(
            Some(Pose {
                position: rest.position + Vec3::X * 0.002,
                ..rest
            }),
            later
        ));
        let hand = Pose {
            rotation: Quat::from_rotation_x(0.25),
            ..rest
        };
        assert!(wake.visible(Some(hand), later));
        assert!(!wake.visible(None, later));
        assert!(wake.visible(Some(hand), later));
        let later = later + Duration::from_secs(3);
        assert!(wake.visible(
            Some(Pose {
                position: hand.position + Vec3::X * 0.09,
                ..hand
            }),
            later
        ));
        let mut m = Markers::default();
        m.wake[1].visible(Some(rest), t);
        assert!(!m.wake[1].visible(Some(rest), later));
        m.rearm();
        assert!(m.wake[1].visible(Some(rest), later));
    }

    #[test]
    fn vr_lasers_are_contextual_per_hand() {
        let mut input = Input::default();
        assert!(!input.laser_visible(0, false) && input.laser_visible(0, true));
        input.grab = Some(super::super::Grab {
            floater: None,
            hand: 1,
            id: VrWindowId(4),
            offset: Pose::default(),
            edge: None,
            resize: None,
        });
        assert!(!input.laser_visible(0, false) && input.laser_visible(1, false));
        input.config.always_lasers = true;
        assert!(input.laser_visible(0, false));
    }
    #[test]
    fn vr_spatial_ray_ends_at_the_visible_hit() {
        let origin = Vec3::new(0.3, -0.4, -0.2);
        let panel = Pose {
            position: Vec3::new(0., 0., -1.5),
            rotation: Quat::from_rotation_y(0.4),
        };
        let dir = (panel.position - origin).normalize();
        let end = origin + dir * distance(origin, dir, panel).unwrap();
        let (p, size) = beam(origin, end).unwrap();
        assert!(end.distance(panel.position) < 1e-5);
        assert!((p.position + p.rotation * Vec3::Y * size[1] * 0.5).distance(end) < 1e-5);
    }
}
