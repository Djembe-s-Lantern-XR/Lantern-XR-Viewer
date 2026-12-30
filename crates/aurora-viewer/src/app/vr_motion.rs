//! Independent action rearming, native run intent and yaw-only avatar following.
use aurora_i18n::tr;
use aurora_render::VrHand;
use serde::{Deserialize, Serialize};

#[derive(Default, Copy, Clone)]
pub(super) struct Gate(u8);
impl Gate {
    pub fn sample(&mut self, mut h: VrHand, dead: f32) -> VrHand {
        if h.aim.is_none() && h.grip.is_none() {
            self.0 = 0;
            return Default::default();
        }
        let mut open = |bit: u8, neutral: bool| {
            if neutral {
                self.0 |= bit
            }
            self.0 & bit != 0
        };
        if !open(1, h.trigger < 0.1) {
            h.trigger = 0.;
        }
        if !open(2, h.squeeze < 0.2) {
            h.squeeze = 0.;
        }
        if !open(4, h.stick.length() <= dead) {
            h.stick = glam::Vec2::ZERO;
        }
        h.thumb &= open(8, !h.thumb);
        h.primary &= open(16, !h.primary);
        h.secondary &= open(32, !h.secondary);
        h.menu &= open(64, !h.menu);
        h
    }
    pub fn blocked(&self) -> u8 {
        127 & !self.0
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::app::vr_chat) struct Comfort {
    pub follow: u8,
    pub previous: u8,
    pub run: u8,
    pub start: f32,
    pub stop: f32,
    pub delay: f32,
    pub speed: f32,
    pub sensitivity: f32,
    pub walk_cm: f32,
}
impl Default for Comfort {
    fn default() -> Self {
        Self {
            follow: 0,
            previous: 0,
            run: 0,
            start: 45.,
            stop: 25.,
            delay: 250.,
            speed: 90.,
            sensitivity: 1.,
            walk_cm: 0.,
        }
    }
}
impl Comfort {
    pub fn lock(&mut self) {
        if self.follow == 2 {
            self.follow = self.previous.min(1)
        } else {
            self.previous = self.follow;
            self.follow = 2
        }
    }
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("lx-run"));
            for (n, label) in [tr!("lx-hold"), tr!("lx-toggle"), tr!("lx-off")].into_iter().enumerate() {
                ui.selectable_value(&mut self.run, n as u8, label);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("lx-body"));
            for (n, label) in [tr!("lx-natural"), tr!("lx-moving"), tr!("lx-lock")].into_iter().enumerate() {
                ui.selectable_value(&mut self.follow, n as u8, label);
            }
        });
        ui.add_enabled_ui(self.follow == 0, |ui| {
            ui.add(egui::Slider::new(&mut self.sensitivity, 0.0..=2.).text(tr!("lx-idle")));
            ui.add(egui::Slider::new(&mut self.walk_cm, 0.0..=100.).text(tr!("lx-walk")));
            ui.add(egui::Slider::new(&mut self.start, 5.0..=150.).text(tr!("lx-angle")));
            ui.add(egui::Slider::new(&mut self.stop, 0.0..=(self.start - 1.).max(0.)).text(tr!("lx-stop")));
            ui.add(egui::Slider::new(&mut self.delay, 0.0..=1500.).text(tr!("lx-delay")));
            ui.add(egui::Slider::new(&mut self.speed, 10.0..=240.).text(tr!("lx-speed")));
        });
    }
}

#[derive(Default)]
pub(super) struct Follow {
    time: f32,
    velocity: f32,
    direction: f32,
}
impl Follow {
    pub fn step(&mut self, c: &Comfort, delta: f32, dt: f32, allow: bool) -> f32 {
        let dt = dt.clamp(0., 0.05);
        let error = (delta.sin().atan2(delta.cos())).to_degrees();
        let stop = c.stop.clamp(0., c.start.clamp(5., 150.) - 1.);
        if !allow || c.sensitivity <= 0. || c.follow != 0 || error.abs() <= stop || error.signum() * self.direction < 0. {
            *self = Self::default();
            return 0.;
        }
        if self.direction == 0. {
            if error.abs() < c.start {
                self.time = 0.;
                return 0.;
            }
            self.time += dt;
            if self.time * 1000. < c.delay {
                return 0.;
            }
            self.direction = error.signum();
        }
        let remaining = error.abs() - stop;
        let speed = c.speed.clamp(10., 240.) * c.sensitivity.clamp(0., 2.);
        let accel = speed * 5.;
        self.velocity = (self.velocity + accel * dt).min(speed).min((2. * accel * remaining).sqrt());
        let result = (self.velocity * dt).min(remaining);
        let sign = self.direction;
        if remaining <= result + 0.005 {
            *self = Self::default();
        }
        (result * sign).to_radians()
    }
}
#[derive(Default)]
pub(super) struct Run {
    held: bool,
    on: bool,
}
impl Run {
    pub fn sample(&mut self, mode: u8, held: bool, allowed: bool) {
        self.on = allowed
            && match mode {
                0 => held,
                1 => self.on ^ (held && !self.held),
                _ => false,
            };
        self.held = held;
    }
    pub fn active(&self) -> bool {
        self.on
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_wake_each_control_after_neutral() {
        let mut gates = [Gate::default(); 2];
        let mut h = VrHand {
            aim: Some(Default::default()),
            trigger: 1.,
            stick: glam::Vec2::X,
            ..Default::default()
        };
        assert_eq!(gates[0].sample(h, 0.22).trigger, 0.);
        h.trigger = 0.;
        gates[1].sample(h, 0.22);
        h.trigger = 1.;
        let ok = gates[1].sample(h, 0.22);
        assert_eq!(ok.trigger, 1.);
        assert_eq!(ok.stick, glam::Vec2::ZERO);
        gates[1].sample(Default::default(), 0.22);
        assert_eq!(gates[1].sample(h, 0.22).trigger, 0.);
        assert_eq!(gates[0].sample(h, 0.22).trigger, 0.);
    }
    #[test]
    fn vr_run_cancel_and_toggle() {
        let mut r = Run::default();
        for (mode, down, ok, expected) in [
            (0, true, true, true),
            (0, false, true, false),
            (1, true, true, true),
            (1, false, true, true),
            (1, false, false, false),
            (2, true, true, false),
        ] {
            r.sample(mode, down, ok);
            assert_eq!(r.active(), expected)
        }
    }
    #[test]
    fn vr_idle_modes_ignore_stationary_turns_and_restore_deliberate_input() {
        let mut c = Comfort::default();
        assert_eq!(c.walk_cm, 0.);
        let mut f = Follow::default();
        for mode in [1, 2, 0] {
            c.follow = mode;
            c.sensitivity = if mode == 0 { 0. } else { 1. };
            for k in 0..120 {
                let angle = 1.8 + (k as f32).sin() * 0.005;
                assert_eq!(f.step(&c, angle, 1. / 72., true), 0.);
            }
        }
        c.sensitivity = 1.;
        assert_eq!(f.step(&c, 1.8, 0.04, true), 0.);
    }

    #[test]
    fn vr_body_delayed_hysteresis_and_lock() {
        let mut c = Comfort::default();
        let mut f = Follow::default();
        for _ in 0..20 {
            assert_eq!(f.step(&c, 0.6, 0.05, true), 0.)
        }
        for _ in 0..4 {
            assert_eq!(f.step(&c, 1., 0.05, true), 0.)
        }
        assert!(f.step(&c, 1., 0.05, true) > 0.);
        assert!(f.step(&c, 0.6, 0.05, true) > 0.);
        assert_eq!(f.step(&c, 0.3, 0.05, true), 0.);
        assert_eq!(f.step(&c, 0.6, 0.05, true), 0.);
        c.delay = 0.;
        assert_eq!(f.step(&c, 1., 0.05, false), 0.);
        c.lock();
        assert_eq!(f.step(&c, 1., 0.05, true), 0.);
        c.lock();
        assert!(f.step(&c, -1., 0.05, true) < 0.);
    }
}
