//! Only aim is filtered. Grip and thumbsticks retain their original frame samples.
use super::{Pose, Press, Toggle, VrHand};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(in crate::app::vr_chat) struct Aim {
    filtered: Option<Pose>,
    onset: Option<Pose>,
}
impl Aim {
    pub(in crate::app::vr_chat) fn sample(&mut self, h: VrHand, dt: f32, ms: f32, tolerance: f32) -> Option<Pose> {
        let Some(mut pose) = h.aim else {
            *self = Self::default();
            return None;
        };
        // The previous visible ray is a better estimate when the finger starts to squeeze.
        let previous = self.filtered.unwrap_or(pose);
        if ms > 0. && h.squeeze < 0.35 {
            let speed = (pose.rotation * glam::Vec3::NEG_Z).distance(previous.rotation * glam::Vec3::NEG_Z);
            let alpha = (1. - (-dt * 1000. / ms).exp()).max((speed * 20.).min(1.));
            pose.rotation = previous.rotation.slerp(pose.rotation, alpha);
            let travel = previous.position.distance(pose.position);
            pose.position = previous.position.lerp(pose.position, alpha.max((travel * 80.).min(1.)));
        }
        self.filtered = Some(pose);
        if h.trigger < 0.1 || h.squeeze >= 0.35 || tolerance == 0. {
            self.onset = None;
            return Some(pose);
        }
        let target = self.onset.get_or_insert(previous);
        let tip = |p: Pose| p.position + p.rotation * glam::Vec3::NEG_Z;
        if tip(*target).distance(tip(pose)) > tolerance * 0.001 || pose.position.distance(target.position) > 0.016 {
            *target = pose;
        }
        Some(*target)
    }
}

type Hit = (aurora_render::VrWindowId, egui::Pos2);

// Prefer the visible pre-squeeze endpoint only on the same host, within
// the user's local tolerance. A deliberate re-aim selects the new target.
pub(in crate::app::vr_chat) fn select(shown: Option<Hit>, current: Option<Hit>, tolerance: f32) -> Option<Hit> {
    match (shown, current) {
        (Some((a, p)), Some((b, q))) if a == b && p.distance(q) <= tolerance => shown,
        _ => current,
    }
}
impl Press {
    pub(super) fn update(&mut self, current: egui::Pos2, tolerance: f32) {
        let delta = current - self.pos;
        self.peak = self.peak.max(delta.length());
        if !self.dragged {
            if delta.length() <= tolerance {
                self.excursion = None;
                return;
            }
            // One outlier at trigger actuation must not turn a click into
            // a drag. Confirm a direction on the next sample.
            if tolerance > 0. && self.excursion.replace(current).is_none_or(|p| (p - self.pos).dot(delta) <= 0.) {
                return;
            }
            self.dragged = true;
        }
        self.pos = current;
    }
}

#[derive(Default)]
pub(super) struct Vertical {
    started: Option<(Instant, bool)>,
    ascending: bool,
    up_until: Option<Instant>,
    latched: bool,
    down: bool,
    toggle_flight: bool,
    neutral: bool,
}
#[derive(Debug, Default, PartialEq)]
pub(in crate::app) struct Motion {
    pub up: bool,
    pub down: bool,
    pub fly: bool,
}
impl Vertical {
    pub(super) fn sample(
        &mut self,
        now: Instant,
        previous: [VrHand; 2],
        hands: [VrHand; 2],
        config: &super::Config,
        flying: bool,
        grounded: bool,
    ) {
        let [jump, crouch, descend] = config.vertical;
        let held = |button: Toggle| (button != Toggle::LeftStick || config.comfort.run >= 2) && button.down(hands) && button.tracked(hands);
        if !self.neutral {
            self.neutral = !held(jump) && !held(crouch) && !held(descend);
            return;
        }
        self.ascending = false;
        if !jump.tracked(hands) {
            self.started = None;
            self.up_until = None;
        } else if held(jump) && !jump.down(previous) {
            self.started = Some((now, flying));
            self.latched = false;
            self.up_until = (!flying && grounded).then_some(now + Duration::from_millis(135));
        }
        if let Some((at, began_in_flight)) = self.started {
            let long = now.saturating_duration_since(at) >= config.long_press;
            if !held(jump) {
                self.started = None;
                self.toggle_flight |= began_in_flight && flying && !long;
            } else if flying {
                self.ascending = true;
            } else if long && !began_in_flight {
                // One takeoff attempt per hold. A denied takeoff must never
                // inject another jump or turn into automatic flight.
                self.started = Some((at, true));
                self.toggle_flight = true;
                self.ascending = true;
            }
        }
        if flying || !crouch.tracked(hands) {
            self.latched = false
        } else if config.latch && held(crouch) && !crouch.down(previous) {
            self.latched = !self.latched;
        }
        self.down = if flying {
            held(descend)
        } else if config.latch {
            self.latched
        } else {
            held(crouch)
        };
    }
    pub(super) fn consume(&mut self, now: Instant) -> Motion {
        if std::mem::take(&mut self.toggle_flight) {
            self.down = false;
            self.latched = false;
            return Motion {
                fly: true,
                up: self.ascending,
                down: false,
            };
        }
        let up = self.ascending || self.up_until.is_some_and(|until| now < until);
        Motion {
            up,
            down: !up && self.down,
            fly: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Config, MANAGER};
    use super::*;
    #[test]
    fn vr_comfort_click_jitter_cannot_retarget_or_end_drag() {
        let mut press = Press {
            hand: 0,
            id: MANAGER,
            pos: egui::pos2(53., 20.),
            sent: true,
            released: false,
            dragged: false,
            excursion: None,
            peak: 0.,
            started: Instant::now(),
        };
        let original = press.pos;
        for delta in [2., -6., 5., -3.] {
            press.update(original + egui::vec2(delta, 0.), 7.);
            assert_eq!(press.pos, original);
        }
        press.update(egui::pos2(61., 20.), 7.);
        assert!(!press.dragged);
        press.update(egui::pos2(63., 20.), 7.);
        assert!(press.dragged);
        press.update(egui::pos2(62., 20.), 7.);
        assert_eq!(press.pos.x, 62.);
        assert_eq!(press.id, MANAGER);
    }
    #[test]
    fn vr_trigger_edge_activates_only_the_displayed_egui_button() {
        let mut f = crate::ui::widgets::elide_tests::Frames::new();
        let mut buttons = [egui::Rect::NOTHING; 2];
        let mut clicks = [0; 2];
        let mut frame = |events| {
            f.run(events, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    for i in 0..2 {
                        let response = ui.add_sized([60., 48.], egui::Button::new("test"));
                        buttons[i] = response.rect;
                        clicks[i] += usize::from(response.clicked());
                    }
                });
            });
            buttons
        };
        let r = frame(vec![]);
        let shown = r[0].right_center() - egui::vec2(2., 0.);
        let neighbor = r[1].left_center() + egui::vec2(2., 0.);
        let (_, pos) = select(Some((MANAGER, shown)), Some((MANAGER, neighbor)), 8.).unwrap();
        assert_eq!(pos, shown);
        assert_eq!(
            select(Some((MANAGER, shown)), Some((MANAGER, r[1].center())), 8.).unwrap().1,
            r[1].center()
        );
        frame(vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        frame(vec![egui::Event::PointerMoved(neighbor)]);
        assert_eq!(clicks, [1, 0]);
    }
    #[test]
    fn vr_comfort_squeeze_preserves_onset_but_fast_aim_and_disconnect_reset() {
        let mut aim = Aim::default();
        let mut h = VrHand {
            aim: Some(Pose::default()),
            ..Default::default()
        };
        let first = aim.sample(h, 0.01, 10., 7.);
        h.trigger = 0.75;
        h.aim.as_mut().unwrap().rotation = glam::Quat::from_rotation_y(0.005);
        assert_eq!(first, aim.sample(h, 0.01, 10., 7.));
        h.aim.as_mut().unwrap().rotation = glam::Quat::from_rotation_y(0.4);
        assert_ne!(first, aim.sample(h, 0.01, 10., 7.));
        assert!(aim.sample(VrHand::default(), 0.01, 10., 7.).is_none());
        assert_eq!(h.aim, aim.sample(h, 0.01, 0., 0.));
    }
    #[test]
    fn vr_comfort_jump_takeoff_hold_ascent_short_tap_landing_and_crouch() {
        let config = Config {
            vertical: [Toggle::A, Toggle::RightStick, Toggle::B],
            long_press: Duration::from_millis(600),
            latch: true,
            ..Default::default()
        };
        let mut state = Vertical::default();
        let t = Instant::now();
        let mut last = [VrHand::default(); 2];
        let mut step = |ms, primary, secondary, thumb, flying| {
            let h = VrHand {
                aim: Some(Pose::default()),
                primary,
                secondary,
                thumb,
                ..Default::default()
            };
            let now = t + Duration::from_millis(ms);
            state.sample(now, last, [h, h], &config, flying, !flying);
            last = [h, h];
            state.consume(now)
        };
        step(0, false, false, false, false);
        assert!(step(10, true, false, false, false).up);
        assert!(step(120, false, false, false, false).up);
        assert!(step(400, true, false, false, false).up);
        assert_eq!(
            step(1001, true, false, false, false),
            Motion {
                fly: true,
                up: true,
                down: false,
            }
        );
        assert_eq!(step(1600, false, false, false, true), Motion::default());
        assert!(step(1700, true, false, false, true).up);
        assert!(step(1800, false, false, false, true).fly);
        assert!(step(2100, false, true, false, true).down);
        step(2300, true, false, false, true);
        assert!(step(2950, true, false, false, true).up);
        assert_eq!(step(3000, false, false, false, true), Motion::default());
        assert!(step(3100, false, false, true, false).down);
        assert!(step(3200, false, false, false, false).down);
        assert!(!step(3400, false, false, true, false).down);
    }

    #[test]
    fn vr_airborne_hold_skips_jump_and_gaze_has_a_horizontal_zone() {
        let c = Config {
            vertical: [Toggle::A, Toggle::RightStick, Toggle::B],
            ..Default::default()
        };
        let mut v = Vertical::default();
        let t = Instant::now();
        let h = [VrHand {
            grip: Some(Pose::default()),
            ..Default::default()
        }; 2];
        let mut down = h;
        down[1].primary = true;
        v.sample(t, h, h, &c, false, false);
        v.sample(t, h, down, &c, false, false);
        assert_eq!(v.consume(t), Motion::default());
        v.sample(t + c.long_press, down, down, &c, false, false);
        assert!(v.consume(t + c.long_press).fly);
        let pitch = glam::Quat::from_rotation_x;
        assert_eq!(c.pitch(pitch(0.1)), 0.);
        assert!(c.pitch(pitch(0.4)) > 0.39 && c.pitch(pitch(-0.4)) < -0.39);
        assert_eq!(Config { gaze: false, ..c }.pitch(pitch(0.4)), 0.);
    }
    #[test]
    fn vr_comfort_hold_and_loss_do_not_latch_motion() {
        let config = Config {
            vertical: [Toggle::A, Toggle::RightStick, Toggle::B],
            latch: false,
            ..Default::default()
        };
        let mut v = Vertical::default();
        let now = Instant::now();
        let rest = [VrHand {
            grip: Some(Pose::default()),
            ..Default::default()
        }; 2];
        let mut down = rest;
        down[1].thumb = true;
        v.sample(now, rest, rest, &config, false, true);
        v.sample(now, rest, down, &config, false, true);
        assert!(v.consume(now).down);
        v.sample(now, down, rest, &config, false, true);
        assert_eq!(v.consume(now), Motion::default());
        down[1].primary = true;
        v.sample(now, rest, down, &config, false, true);
        v.sample(now + Duration::from_secs(1), down, Default::default(), &config, false, true);
        assert_eq!(v.consume(now + Duration::from_secs(1)), Motion::default());
    }
}
