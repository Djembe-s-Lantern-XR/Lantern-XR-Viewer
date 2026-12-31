//! App-thread ownership of XR actions. Poses and the physical mouse share State::hit.
use super::{Layout, MANAGER, Mode, Panels, State, Surface, Window, vr_placement};
use aurora_render::{SpatialFrame, SpatialPose as Pose, VrHand, VrWindowId};
use glam::{Quat, Vec2, Vec3};
use std::time::{Duration, Instant};

#[path = "vr_comfort.rs"]
pub(super) mod comfort;
#[path = "vr_motion.rs"]
pub(super) mod motion;
#[path = "vr_pointer.rs"]
mod pointer;
#[path = "vr_world.rs"]
pub(super) mod world;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
enum Toggle {
    X,
    Y,
    A,
    B,
    Menu,
    LeftStick,
    RightStick,
    Off,
}
impl Toggle {
    fn parse(key: &str, fallback: Self) -> Self {
        match key {
            "a" => Self::A,
            "b" => Self::B,
            "x" => Self::X,
            "y" => Self::Y,
            "menu" => Self::Menu,
            "off" => Self::Off,
            "leftstick" => Self::LeftStick,
            "rightstick" => Self::RightStick,
            _ => fallback,
        }
    }
    fn tracked(self, h: [VrHand; 2]) -> bool {
        let i = usize::from(matches!(self, Self::A | Self::B | Self::RightStick));
        self != Self::Off && (h[i].aim.is_some() || h[i].grip.is_some())
    }
    fn down(self, h: [VrHand; 2]) -> bool {
        match self {
            Self::X => h[0].primary,
            Self::Y => h[0].secondary,
            Self::A => h[1].primary,
            Self::B => h[1].secondary,
            Self::LeftStick => h[0].thumb,
            Self::RightStick => h[1].thumb,
            Self::Menu => h[0].menu,
            Self::Off => false,
        }
    }
}
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Config {
    pub(super) always_lasers: bool,
    pub(super) pointer: pointer::Options,
    pub(super) beam_scale: f32,
    gaze: bool,
    pub(super) comfort: motion::Comfort,
    reach: f32,
    pub(super) mirror: bool,
    pitch_dead: f32,
    gain: f32,
    pub(super) near_cm: f32,
    pub(super) move_hand: usize,
    dead: f32,
    angle: f32,
    speed: f32,
    orientation: String,
    toggle: Toggle,
    #[serde(alias = "keyboard")]
    dashboard: Toggle,
    cycle: Toggle,
    adjust: Toggle,
    pub(super) orbit_speed: f32,
    pub(super) elevation_speed: f32,
    pub(super) camera_ms: f32,
    pub(super) remember_camera: bool,
    pub(super) camera_button: bool,
    pub(super) prompts: bool,
    pub(super) badges: bool,
    grip_menu: bool,
    pub(super) protect_no_copy: bool,
    menu_range: f32,
    hold_ms: u32,
    depth_speed: f32,
    grip_dead: f32,
    grip_degrees: f32,
    flycam_boost: f32,
    lift_buttons: bool,
    pub(super) bend: f32,
    vertical: [Toggle; 3],
    latch: bool,
    long_press: Duration,
    smoothing: f32,
    tolerance: f32,
}
impl Default for Config {
    fn default() -> Self {
        let setting = |key: &str| std::env::var(format!("AURORA_XR_{key}")).unwrap_or_default().to_ascii_lowercase();
        let value = |key, default, min, max| {
            setting(key)
                .parse::<f32>()
                .ok()
                .filter(|x| x.is_finite())
                .unwrap_or(default)
                .clamp(min, max)
        };
        let toggle = Toggle::parse(&setting("HIDE_BUTTON"), Toggle::Y);
        let mut used = vec![toggle];
        let mut bind = |key, default| {
            let button = Toggle::parse(&setting(key), default);
            if used.contains(&button) {
                return Toggle::Off;
            }
            used.push(button);
            button
        };
        let dashboard = bind("DASHBOARD_BUTTON", Toggle::X);
        let vertical = [
            bind("JUMP_BUTTON", Toggle::A),
            bind("CROUCH_BUTTON", Toggle::RightStick),
            bind("DESCEND_BUTTON", Toggle::B),
        ];
        Self {
            gaze: true,
            pointer: Default::default(),
            comfort: Default::default(),
            reach: 8.,
            mirror: true,
            pitch_dead: 10.,
            gain: 1.,
            near_cm: 2.,
            always_lasers: false,
            beam_scale: 1.,
            move_hand: usize::from(setting("HANDEDNESS") == "left"),
            dead: value("DEAD_ZONE", 0.22, 0.05, 0.65),
            angle: value("SNAP_DEGREES", 30., 5., 90.).to_radians(),
            speed: value("SMOOTH_DPS", 0., 0., 240.).to_radians(),
            orientation: match setting("ORIENTATION").as_str() {
                "hand" => "hand",
                "rig" => "rig",
                _ => "head",
            }
            .to_owned(),
            toggle,
            dashboard,
            cycle: Toggle::Off,
            adjust: Toggle::Menu,
            orbit_speed: 90.,
            elevation_speed: 1.0,
            camera_ms: 55.,
            remember_camera: false,
            camera_button: true,
            prompts: true,
            badges: true,
            grip_menu: true,
            protect_no_copy: false,
            menu_range: 5.,
            hold_ms: 180,
            depth_speed: 1.2,
            grip_dead: 0.15,
            grip_degrees: 60.,
            flycam_boost: 3.,
            lift_buttons: true,
            bend: 12.,
            vertical,
            latch: setting("CROUCH_MODE") == "toggle",
            long_press: Duration::from_millis(value("FLIGHT_MS", 650., 350., 1600.) as u64),
            smoothing: value("AIM_MS", 10., 0., 40.),
            tolerance: value("CLICK_TOLERANCE", 8., 0., 20.),
        }
    }
}
impl Config {
    /// The offset maps panel-local coordinates into the physical hand.
    /// Rotate the basis on the right, never rotate the centre vector.
    /// Portal vertices may be edited off-centre, so pin their actual midpoint.
    fn grip_axes(&self, stick: Vec2) -> Vec2 {
        let dead = self.grip_dead.clamp(0., 0.65);
        let analog = |v: f32| v.signum() * ((v.abs() - dead) / (1. - dead)).clamp(0., 1.);
        Vec2::new(analog(stick.x), analog(stick.y))
    }
    fn edit_rate(&self, stick: Vec2) -> Vec2 {
        self.grip_axes(stick) * Vec2::new(self.grip_degrees.clamp(0., 180.).to_radians(), self.depth_speed.clamp(0.2, 3.))
    }
    pub(super) fn adjust_grip(&self, offset: &mut Pose, stick: Vec2, dt: f32, center: Vec3) {
        let Vec2 { x: turn, y: depth } = self.grip_axes(stick);
        if (turn == 0. && depth == 0.) || !stick.is_finite() || !dt.is_finite() || dt <= 0. {
            return;
        }
        let mut pivot = offset.position + offset.rotation * center;
        if depth != 0. {
            pivot = push_offset(pivot, depth, self.depth_speed, dt);
        }
        if turn != 0. {
            let radians = turn * self.grip_degrees.clamp(0., 180.).to_radians() * dt.min(0.05);
            offset.rotation = (offset.rotation * Quat::from_rotation_y(radians)).normalize();
        }
        offset.position = pivot - offset.rotation * center;
    }

    // Older profiles may already use Menu. Never steal another command,
    // including Y recovery, left-stick run or the editor's right-stick undo.
    fn available(&self, key: Toggle) -> bool {
        matches!(key, Toggle::Menu | Toggle::X | Toggle::A | Toggle::B)
            && ![self.toggle, self.dashboard, self.cycle].contains(&key)
            && !self.vertical.contains(&key)
    }

    pub(super) fn camera_preferences(&mut self, ui: &mut egui::Ui) {
        use aurora_i18n::tr;
        ui.separator();
        ui.strong(tr!("xr-avatar-adjust"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("xr-avatar-hold"));
            if !self.available(self.adjust) {
                self.adjust = Toggle::Off;
            }
            ui.selectable_value(&mut self.adjust, Toggle::Off, tr!("xr-avatar-unbound"));
            for key in [Toggle::Menu, Toggle::X, Toggle::A, Toggle::B] {
                if self.available(key) {
                    ui.selectable_value(&mut self.adjust, key, format!("{key:?}"));
                }
            }
        });
        ui.label(tr!("xr-avatar-help"));
        ui.add(
            egui::Slider::new(&mut self.orbit_speed, 15.0..=180.)
                .suffix("°/s")
                .text(tr!("xr-avatar-orbit")),
        );
        ui.add(
            egui::Slider::new(&mut self.elevation_speed, 0.1..=3.)
                .suffix(" m/s")
                .text(tr!("xr-avatar-elevation")),
        );
        ui.add(
            egui::Slider::new(&mut self.camera_ms, 0.0..=350.)
                .suffix(" ms")
                .text(tr!("xr-avatar-smoothing")),
        );
        ui.checkbox(&mut self.remember_camera, tr!("xr-avatar-remember"));
    }

    pub(super) fn preferences(&mut self, ui: &mut egui::Ui, movement: bool) {
        use aurora_i18n::tr;
        if movement {
            self.comfort.ui(ui);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!("ui-vr-move-stick"));
                ui.selectable_value(&mut self.move_hand, 0, tr!("ui-vr-left"));
                ui.selectable_value(&mut self.move_hand, 1, tr!("ui-vr-right"));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!("ui-vr-direction"));
                for (key, label) in [("head", tr!("ui-vr-head")), ("rig", tr!("ui-vr-rig")), ("hand", tr!("ui-vr-hand"))] {
                    ui.selectable_value(&mut self.orientation, key.to_owned(), label);
                }
            });
            ui.add(egui::Slider::new(&mut self.dead, 0.05..=0.65).text(tr!("ui-vr-stick-dead")));
            ui.add(
                egui::Slider::new(&mut self.depth_speed, 0.2..=3.)
                    .suffix(" m/s")
                    .text(tr!("ui-vr-grip-speed")),
            );
            ui.add(
                egui::Slider::new(&mut self.grip_degrees, 0.0..=180.)
                    .suffix("°/s")
                    .text(tr!("lx-grip-turn")),
            );
            ui.add(egui::Slider::new(&mut self.grip_dead, 0.0..=0.65).text(tr!("lx-grip-dead")));
            ui.small(tr!("lx-grip-guide"));
            ui.horizontal_wrapped(|ui| {
                ui.label(tr!("lx-flycam-boost"));
                for factor in [1.5, 2., 3., 5., 10.] {
                    ui.selectable_value(&mut self.flycam_boost, factor, format!("{factor}×"));
                }
            });
            ui.small(tr!("lx-boost-help"));
            ui.checkbox(&mut self.lift_buttons, tr!("ui-vr-lift-buttons"));
            let mut degrees = self.angle.to_degrees();
            if ui
                .add(egui::Slider::new(&mut degrees, 5.0..=90.).suffix("\u{b0}").text(tr!("ui-vr-snap")))
                .changed()
            {
                self.angle = degrees.to_radians();
            }
            let mut speed = self.speed.to_degrees();
            if ui
                .add(
                    egui::Slider::new(&mut speed, 0.0..=240.)
                        .suffix("\u{b0}/s")
                        .text(tr!("ui-vr-smooth")),
                )
                .changed()
            {
                self.speed = speed.to_radians();
            }
            ui.checkbox(&mut self.latch, tr!("ui-vr-crouch-toggle"));
            let mut ms = self.long_press.as_millis() as u64;
            if ui
                .add(egui::Slider::new(&mut ms, 350..=1600).suffix(" ms").text(tr!("ui-vr-hold")))
                .changed()
            {
                self.long_press = Duration::from_millis(ms);
            }
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.gaze, true, tr!("ui-vr-gaze"));
                ui.selectable_value(&mut self.gaze, false, tr!("ui-vr-horizontal"));
            });
            ui.add_enabled(self.gaze, egui::Slider::new(&mut self.gain, 0.25..=2.).text(tr!("ui-xr-gain")));
            ui.add_enabled(
                self.gaze,
                egui::Slider::new(&mut self.pitch_dead, 0.0..=40.)
                    .suffix("\u{b0}")
                    .text(tr!("ui-vr-pitch")),
            );
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut self.beam_scale, 0.55..=1.8).text(tr!("ui-xr-beam")));
            ui.label(tr!("ui-vr-lasers"));
            ui.selectable_value(&mut self.always_lasers, false, tr!("ui-vr-context"));
            ui.selectable_value(&mut self.always_lasers, true, tr!("ui-vr-always"));
        });
        ui.add(
            egui::Slider::new(&mut self.smoothing, 0.0..=40.)
                .suffix(" ms")
                .text(tr!("ui-vr-aim")),
        );
        ui.add(
            egui::Slider::new(&mut self.tolerance, 0.0..=20.)
                .suffix(" pt")
                .text(tr!("ui-vr-tolerance")),
        );
        let mut keys = [
            self.toggle,
            self.dashboard,
            self.vertical[0],
            self.vertical[1],
            self.vertical[2],
            self.cycle,
        ];
        for (i, label) in [
            tr!("ui-vr-hide"),
            tr!("ui-vr-hud-choose"),
            tr!("ui-vr-jump"),
            tr!("ui-vr-crouch"),
            tr!("ui-vr-descend"),
            tr!("ui-vr-cycle"),
        ]
        .into_iter()
        .enumerate()
        {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt(i)
                    .selected_text(format!("{:?}", keys[i]))
                    .show_ui(ui, |ui| {
                        use Toggle::*;
                        for k in [A, B, X, Y, Menu, RightStick, Off] {
                            if ui.selectable_label(k == keys[i], format!("{k:?}")).clicked() {
                                if k != Off
                                    && let Some(other) = keys.iter().position(|v| *v == k)
                                {
                                    keys.swap(i, other);
                                }
                                keys[i] = k;
                            }
                        }
                    });
                ui.label(label);
            });
        }
        self.toggle = keys[0];
        self.dashboard = keys[1];
        self.vertical = [keys[2], keys[3], keys[4]];
        self.cycle = keys[5];
        ui.checkbox(&mut self.protect_no_copy, tr!("lx-protect-no-copy"));
        ui.checkbox(&mut self.grip_menu, tr!("ui-vr-grip-menu"));
        if self.grip_menu {
            ui.add(
                egui::Slider::new(&mut self.menu_range, 1.0..=32.)
                    .suffix(" m")
                    .text(tr!("lx-menu-range")),
            );
            ui.add(
                egui::Slider::new(&mut self.hold_ms, 0..=800)
                    .suffix(" ms")
                    .text(tr!("lx-menu-delay")),
            );
        }
        ui.checkbox(&mut self.camera_button, tr!("ui-vr-camera-button"));
        ui.add(egui::Slider::new(&mut self.reach, 1.0..=32.).suffix(" m").text(tr!("ui-vr-reach")));
    }
    pub(super) fn display_settings(&mut self, ui: &mut egui::Ui) {
        use aurora_i18n::tr;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("ui-vr-mirror"));
            ui.selectable_value(&mut self.mirror, true, tr!("ui-vr-on"));
            ui.selectable_value(&mut self.mirror, false, tr!("ui-vr-off"));
        });
        ui.checkbox(&mut self.prompts, tr!("ui-vr-prompts-auto"));
        ui.checkbox(&mut self.badges, tr!("ui-vr-badges"));
        ui.add(egui::Slider::new(&mut self.bend, 0.0..=25.).text(tr!("ui-vr-bend")));
    }
    fn pitch(&self, head: Quat) -> f32 {
        let p = (head * Vec3::NEG_Z).y.clamp(-1., 1.).asin();
        if self.gaze && p.abs() > self.pitch_dead.to_radians() {
            crate::agent::clamp_pitch(p * self.gain.clamp(0.25, 2.))
        } else {
            0.
        }
    }
}
#[derive(Default)]
struct Stick {
    armed: bool,
}
impl Stick {
    fn turn(&mut self, x: f32, c: &Config, dt: f32) -> f32 {
        if x.abs() <= c.dead {
            self.armed = true;
            return 0.;
        }
        if !self.armed {
            return 0.;
        }
        if c.speed > 0. {
            return -x * c.speed * dt.clamp(0., 0.1);
        }
        if x.abs() < 0.72 {
            return 0.;
        }
        self.armed = false;
        -x.signum() * c.angle
    }
}
#[derive(Default, Clone, Copy)]
struct Buttons {
    trigger: bool,
    squeeze: bool,
}
fn digital(value: f32, held: bool) -> bool {
    value >= if held { 0.35 } else { 0.68 }
}
impl Buttons {
    fn sample(self, h: VrHand) -> Self {
        Self {
            trigger: digital(h.trigger, self.trigger),
            squeeze: h.squeeze >= if self.squeeze { 0.30 } else { 0.70 },
        }
    }
}
#[derive(Clone, Copy)]
struct Press {
    hand: usize,
    id: VrWindowId,
    pos: egui::Pos2,
    sent: bool,
    released: bool,
    dragged: bool,
    excursion: Option<egui::Pos2>,
    peak: f32,
    started: Instant,
}
#[derive(Clone, Copy)]
struct Grab {
    floater: Option<(egui::Id, egui::Vec2)>,
    hand: usize,
    id: VrWindowId,
    offset: Pose,
    resize: Option<(f32, [f32; 2])>,
    edge: Option<([bool; 2], Vec3)>,
}
#[derive(Default)]
pub(super) struct Input {
    pub(super) last_mouse: Option<Instant>,
    pub(super) mouse_gate: super::MouseIntent,
    pub(super) manual_navigation: bool,
    pub(super) world_click: bool,
    gates: [motion::Gate; 2],
    diagnostics: Option<(i32, u32, [u8; 2], bool)>,
    run: motion::Run,
    wait_right: bool,
    camera_stick: Option<Vec2>,
    boost_extra: f32,
    boost_blocked: bool,
    follow: motion::Follow,
    pub(super) config: Config,
    pub(super) scene: world::Routing,
    aim: [comfort::Aim; 2],
    vertical: comfort::Vertical,
    stick: Stick,
    pub(super) head: Pose,
    hands: [VrHand; 2],
    buttons: [Buttons; 2],
    pub(super) hand: Option<usize>,
    last: Option<Instant>,
    press: Option<Press>,
    // Keep the release frame stationary until egui has consumed the up event.
    release_frame: Option<Press>,
    shown: [Option<(VrWindowId, egui::Pos2)>; 2],
    onset: [Option<(VrWindowId, egui::Pos2)>; 2],
    grab: Option<Grab>,
    pub(super) hidden: bool,
    summon: Summon,
    flycam: bool,
    require_neutral: bool,

    pub(super) markers: pointer::Markers,
    move_armed: bool,
    turn: f32,
}
fn undo_edge(previous: VrHand, hands: [VrHand; 2], dead: f32) -> bool {
    let h = hands[1];
    !previous.thumb
        && h.thumb
        && previous.aim.is_some()
        && h.aim.is_some()
        && h.stick.length() <= dead
        && hands.iter().all(|hand| hand.trigger < 0.1 && hand.squeeze < 0.1)
}

#[test]
fn vr_avatar_modifier_owns_only_turn_and_rearms_snap_at_neutral() {
    let mut input = Input {
        last: Some(Instant::now()),
        move_armed: true,
        ..Default::default()
    };
    input.config.move_hand = 0;
    input.config.speed = 0.;
    input.config.adjust = Toggle::Menu;
    input.hands = [VrHand {
        aim: Some(Default::default()),
        ..Default::default()
    }; 2];
    input.hands[0].stick = Vec2::Y;
    input.hands[0].menu = true;
    input.hands[1].stick = Vec2::ONE;
    input.turn = input.config.angle;
    input.route_camera(true);
    let (walk, turn, _) = input.motion(0.02);
    assert_eq!(walk, Vec2::Y);
    assert_eq!(turn, 0.);
    let delta = input.camera_delta(0.02);
    assert!(delta.x < 0. && delta.y > 0.);
    input.hands[0].menu = false;
    input.route_camera(true);
    assert_eq!(input.camera_delta(0.02), Vec2::ZERO);
    assert_eq!(input.motion(0.02).1, 0.);
    assert_eq!(input.stick.turn(1., &input.config, 0.), 0.);
    input.stick.turn(0., &input.config, 0.);
    assert_eq!(input.stick.turn(1., &input.config, 0.), -input.config.angle);
    input.config.speed = 1.;
    input.hands[0].menu = true;
    input.route_camera(true);
    assert_eq!(input.motion(0.02).1, 0.);
    input.hands[0].menu = false;
    input.route_camera(true);
    assert!(input.motion(0.02).1 < 0.);
}

#[test]
fn vr_avatar_modifier_defers_to_existing_bindings_grabs_focus_and_flycam() {
    let mut input = Input {
        last: Some(Instant::now()),
        ..Default::default()
    };
    input.hands = [VrHand {
        aim: Some(Default::default()),
        menu: true,
        stick: Vec2::X,
        ..Default::default()
    }; 2];
    for key in [Toggle::Y, Toggle::RightStick, Toggle::LeftStick, Toggle::Off] {
        assert!(!input.config.available(key));
    }
    input.config.dashboard = Toggle::Menu;
    input.route_camera(true);
    assert!(input.camera_stick.is_none());
    input.config.dashboard = Toggle::Off;
    input.flycam = true;
    input.route_camera(true);
    assert!(input.camera_stick.is_none());
    input.flycam = false;
    input.buttons[0].squeeze = true;
    input.route_camera(true);
    assert!(input.camera_stick.is_none());
    input.buttons[0].squeeze = false;
    input.route_camera(false);
    assert!(input.camera_stick.is_none());
    input.route_camera(true);
    assert!(input.camera_stick.is_some());
    input.disconnect();
    assert_eq!(input.camera_delta(0.1), Vec2::ZERO);
}

#[test]
fn vr1071_undo_only_on_a_neutral_tracked_press() {
    let hand = VrHand {
        aim: Some(Default::default()),
        ..Default::default()
    };
    let mut sample = [hand, hand];
    sample[1].thumb = true;
    assert!(undo_edge(hand, sample, 0.15));
    assert!(!undo_edge(sample[1], sample, 0.15));
    assert!(!undo_edge(Default::default(), sample, 0.15));
    sample[0].squeeze = 1.;
    assert!(!undo_edge(hand, sample, 0.15));
    sample[0].squeeze = 0.;
    sample[1].stick = Vec2::X;
    assert!(!undo_edge(hand, sample, 0.15));
}
impl Input {
    // Route at sample time, before the fast snap-turn edge *and* the
    // per-frame smooth turn. Only the turning hand changes ownership.
    fn route_camera(&mut self, allowed: bool) {
        let cfg = &self.config;
        let index = 1 - cfg.move_hand;
        let stick = self.hands[index].stick;
        let adjusting = allowed
            && !self.flycam
            && !self.require_neutral
            && !self.busy()
            && !self.wait_right
            && !self.buttons.iter().any(|b| b.trigger || b.squeeze)
            && cfg.available(cfg.adjust)
            && cfg.adjust.tracked(self.hands)
            && cfg.adjust.down(self.hands)
            && (self.hands[index].grip.is_some() || self.hands[index].aim.is_some());
        let released = self.camera_stick.is_some() && !adjusting;
        self.camera_stick = adjusting.then(|| {
            let dead = cfg.dead.clamp(0.05, 0.65);
            stick.map(|x| x.signum() * ((x.abs() - dead) / (1. - dead)).clamp(0., 1.))
        });
        if adjusting {
            self.turn = 0.;
            self.stick.armed = false;
        } else if released {
            self.stick.armed = cfg.speed > 0. || stick.x.abs() <= cfg.dead;
        }
    }

    pub(super) fn camera_delta(&self, dt: f32) -> Vec2 {
        if self.busy() || self.require_neutral || self.last.is_none_or(|t| t.elapsed() > Duration::from_millis(200)) {
            return Vec2::ZERO;
        }
        self.camera_stick.unwrap_or_default()
            * dt.clamp(0., 0.1)
            * Vec2::new(
                -self.config.orbit_speed.clamp(15., 180.).to_radians(),
                self.config.elevation_speed.clamp(0.1, 3.),
            )
    }

    pub(super) fn wrist_grip(&self, i: usize) -> Option<Pose> {
        self.hands[i].grip
    }
    pub(super) fn busy(&self) -> bool {
        self.scene.engaged() || self.press.is_some() || self.release_frame.is_some() || self.grab.is_some()
    }
    pub(super) fn cancel(&mut self) {
        self.press = None;
        self.release_frame = None;
        self.onset = [None; 2];
        self.shown = [None; 2];
        self.grab = None;
        self.scene.cancel_grip();
        self.scene.cancel_edit();
        self.hand = None;
    }
    pub(super) fn reset(&mut self) {
        if self.last.is_some() || self.busy() || !self.markers.empty() || self.hidden {
            *self = Self::default();
        }
    }
    // A grab disarms locomotion until both hands settle. The captured hand
    // must still deliver movement and release to move_grab during that time.
    fn waiting_for_neutral(&mut self) -> bool {
        if !self.require_neutral || self.grab.is_some() {
            return false;
        }
        if self
            .hands
            .iter()
            .all(|h| h.stick.length() <= self.config.dead && h.trigger < 0.1 && h.squeeze < 0.1 && !h.primary && !h.secondary && !h.thumb)
        {
            self.require_neutral = false;
            self.move_armed = true;
            self.stick.armed = true;
        }
        self.require_neutral
    }
    fn blocks_travel(&self) -> bool {
        self.busy() && !self.scene.carrying()
    }
    fn run_intent(&mut self, allowed: bool) -> bool {
        let hand = self.hands[0];
        let ok = allowed
            && !self.blocks_travel()
            && !self.flycam
            && !self.require_neutral
            && (hand.grip.is_some() || hand.aim.is_some())
            && self.last.is_some_and(|t| t.elapsed() < Duration::from_millis(200));
        self.run.sample(self.config.comfort.run, hand.thumb, ok);
        let movement = if self.scene.carrying() { 0 } else { self.config.move_hand };
        self.run.active() && self.move_armed && self.hands[movement].stick.length() > self.config.dead
    }
    fn permits(&self, mouse: bool) -> bool {
        !mouse && !self.busy()
    }
    fn cancel_boost(&mut self) {
        self.boost_extra = 0.;
        self.boost_blocked = self.hands[0].thumb;
    }
    fn camera_motion(&mut self, dt: f32, navigation: bool) -> (Vec2, f32, f32) {
        let (stick, yaw, _) = self.motion(dt);
        if !navigation
            || !self.flycam
            || self.require_neutral
            || self.blocks_travel()
            || (!self.scene.carrying() && self.buttons.iter().any(|button| button.squeeze || button.trigger))
            || self.last.is_none_or(|t| t.elapsed() > Duration::from_millis(200))
        {
            self.cancel_boost();
            return (Vec2::ZERO, 0., 0.);
        }
        let h = self.hands[1];
        let y = self.hands[1 - self.config.move_hand].stick.y;
        let mut lift = if !self.scene.carrying() && !self.wait_right && y.abs() > self.config.dead {
            y.clamp(-1., 1.)
        } else {
            0.
        };
        if self.config.lift_buttons && (h.aim.is_some() || h.grip.is_some()) && (h.primary || h.secondary) {
            lift = f32::from(u8::from(h.primary)) - f32::from(u8::from(h.secondary));
        }
        // Scale only controller translation before the viewer adds keyboard
        // and HID axes. A held thumb switch is a momentary modifier even
        // when the avatar run preference is toggle.
        let held = self.hands[0].thumb;
        if self.hands.iter().any(|hand| hand.grip.is_none() && hand.aim.is_none()) {
            self.cancel_boost();
        } else {
            self.boost_blocked &= held;
            let target = if held && !self.boost_blocked {
                self.config.flycam_boost.clamp(1., 10.) - 1.
            } else {
                0.
            };
            let blend = 1. - (-dt.clamp(0., 0.05) / 0.12).exp();
            self.boost_extra += (target - self.boost_extra) * blend;
            if (self.boost_extra - target).abs() < 0.001 {
                self.boost_extra = target;
            }
        }
        let factor = 1. + self.boost_extra;
        (stick * factor, yaw, lift * factor)
    }
    fn motion(&mut self, dt: f32) -> (Vec2, f32, Option<Quat>) {
        let c = &self.config;
        let moving = self.hands[if self.scene.carrying() { 0 } else { c.move_hand }];
        let turning = self.hands[1 - c.move_hand];
        let mut stick = moving.stick;
        if stick.length() <= c.dead {
            self.move_armed = true;
            stick = Vec2::ZERO;
        }
        let mut turn = std::mem::take(&mut self.turn);
        if self.scene.carrying() || self.wait_right || self.camera_stick.is_some() {
            turn = 0.;
            self.stick.armed = false;
        } else if c.speed > 0. {
            turn = self.stick.turn(turning.stick.x, c, dt);
        }
        if self.require_neutral || self.blocks_travel() || self.last.is_none() {
            self.move_armed = false;
            self.stick.armed = false;
            return (Vec2::ZERO, 0., None);
        }
        if !self.move_armed {
            stick = Vec2::ZERO
        }
        let direction = match c.orientation.as_str() {
            "rig" => Some(Quat::IDENTITY),
            "hand" => moving.aim.map(|p| p.rotation),
            _ => None,
        };
        (stick, turn, direction)
    }
}

pub(super) fn as_pose(layout: &Layout) -> Pose {
    let (position, rotation) = vr_placement::pose(layout);
    Pose { position, rotation }
}
pub(super) fn assign(layout: &mut Layout, p: Pose) {
    let (yaw, pitch, roll) = p.rotation.to_euler(glam::EulerRot::YXZ);
    layout.placement.yaw = yaw;
    layout.placement.pitch = pitch;
    layout.placement.roll = roll;
    layout.position = [p.position.x, p.position.y + layout.geometry.drop];
    layout.placement.depth = -p.position.z - layout.geometry.distance;
}
pub(super) fn apply(surface: &mut Surface) {
    let layout = &surface.layout;
    surface.mailbox.set_position(layout.position);
    surface.mailbox.set_placement(layout.placement);
    surface.mailbox.set_size(layout.geometry.metres);
}
pub(super) fn reanchor(surface: &mut Surface, head: Pose) {
    let pose = head.compose(as_pose(&surface.layout));
    assign(&mut surface.layout, pose);
    apply(surface);
}
pub(super) fn toggle_pin(surface: &mut Surface, head: Pose) {
    let layout = &mut surface.layout;
    let transform = if layout.placement.pinned { head.inverse() } else { head };
    let target = transform.compose(as_pose(layout));
    layout.placement.pinned = !layout.placement.pinned;
    assign(layout, target);
    apply(surface);
}

pub(super) fn scaled(start: [f32; 2], ratio: f32) -> [f32; 2] {
    let [width, height] = start;
    let scale = ratio.clamp((0.3 / width).max(0.16 / height), (4.0 / width).min(3.0 / height));
    [width * scale, height * scale]
}
// Radial adjustment in the grabbing hand's coordinates keeps the grip
// rotation and off-centre grab point stable as the hand moves.
fn push_offset(offset: Vec3, stick: f32, speed: f32, dt: f32) -> Vec3 {
    let next = (offset.length() + stick.clamp(-1., 1.) * speed.clamp(0.2, 3.) * dt.clamp(0., 0.05)).clamp(0.22, 5.7);
    offset.normalize_or(Vec3::NEG_Z) * next
}
fn ray(p: Pose) -> (Vec3, Vec3) {
    (p.position, p.rotation * Vec3::NEG_Z)
}

impl State {
    pub(in crate::app) fn set_camera_mode(&mut self, mode: crate::camera::VrView) {
        if self.status.camera != Some(mode) {
            self.spatial.route_camera(false);
            self.avatar_tools.leave();
        }
        self.status.camera = Some(mode);
        let fly = mode == crate::camera::VrView::Flycam;
        if self.spatial.flycam != fly {
            self.spatial.cancel_boost();
            self.spatial.flycam = fly;
            self.spatial.require_neutral = true;
            self.spatial.turn = 0.;
            self.spatial.move_armed = false;
            self.spatial.stick.armed = false;
            self.spatial.vertical = Default::default();
        }
    }
    pub(in crate::app) fn controller_content_press(&self) -> bool {
        self.spatial.press.is_some() || self.spatial.release_frame.is_some()
    }
    // XR actions are owned by the runtime. A Virtual Desktop or
    // login window in front of the viewer isn't a capture grant.
    pub(in crate::app) fn external_input(&self) -> bool {
        #[cfg(windows)]
        {
            self.apps.owns()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
    fn desktop_away(&self) -> bool {
        #[cfg(windows)]
        {
            self.apps.away()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }
    pub(in crate::app) fn flycam_motion(&mut self, dt: f32) -> (Vec2, f32, f32) {
        let navigation =
            !self.external_input() && !self.editing_physical() && self.router.mode() == Mode::Navigation && !self.router.pointer_captured();
        self.spatial.camera_motion(dt, navigation)
    }
    pub(in crate::app) fn vertical_motion(&mut self, allowed: bool) -> comfort::Motion {
        if self.external_input()
            || self.spatial.flycam
            || self.spatial.require_neutral
            || !allowed
            || self.mode() != Mode::Navigation
            || self.spatial.blocks_travel()
        {
            self.spatial.vertical = Default::default();
        }
        self.spatial.vertical.consume(Instant::now())
    }
    pub(in crate::app) fn spatial_motion(&mut self, dt: f32) -> (Vec2, f32, Quat) {
        if self.editing_physical() || self.external_input() || self.spatial.flycam || self.spatial.require_neutral {
            return (Vec2::ZERO, 0., Quat::IDENTITY);
        }
        let (walk, turn, orientation) = self.spatial.motion(dt);
        let rotation = match self.spatial.config.orientation.as_str() {
            "rig" => Quat::IDENTITY,
            _ => orientation.unwrap_or(Quat::IDENTITY),
        };
        (walk, turn, rotation)
    }
    pub(in crate::app) fn run_request(&mut self, allowed: bool) -> bool {
        // Like spatial_motion, an idle panel hover does not own the walk stick.
        self.spatial
            .run_intent(allowed && !self.external_input() && !self.router.pointer_captured())
    }
    pub(in crate::app) fn body_turn(&mut self, angle: f32, dt: f32, allowed: bool) -> f32 {
        self.spatial.follow.step(&self.spatial.config.comfort, angle, dt, allowed)
    }
    pub(in crate::app) fn lock_body(&self) -> bool {
        self.spatial.config.comfort.follow != 0 || self.spatial.config.comfort.walk_cm <= 0.
    }
    pub(in crate::app) fn physical_threshold(&self) -> f32 {
        (self.spatial.config.comfort.walk_cm * 0.01).clamp(0.07, 1.)
    }
    pub(in crate::app) fn flight_pitch(&self, head: Quat, flying: bool, forward: bool) -> Option<f32> {
        if !self.native_workspace || !flying || !forward {
            return None;
        }
        Some(self.spatial.config.pitch(head))
    }
    pub(in crate::app) fn rig_movement(&self) -> bool {
        self.spatial.config.orientation == "rig"
    }
    pub(super) fn bound_mouse(&mut self) {
        let bounds = self
            .surfaces
            .get(&MANAGER)
            .and_then(|s| s.mailbox.view_bounds())
            .map(|b| b.shrink(0.05))
            .filter(|b| b.is_positive() && b.is_finite())
            .unwrap_or_else(|| egui::Rect::from_center_size(egui::Pos2::ZERO, egui::vec2(1.8, 1.6)));
        self.aim = bounds.clamp(self.aim.to_pos2()).to_vec2();
    }
    pub(super) fn current_ray(&self) -> (Vec3, Vec3) {
        if let Some(hand) = self.spatial.hand
            && let Some(p) = self.spatial.hands[hand].aim
        {
            return ray(p);
        }
        (Vec3::ZERO, Vec3::new(self.aim.x, self.aim.y, -1.0))
    }
    pub(super) fn toggle_all(&mut self, window: &Window) {
        if self.spatial.press.is_some() || self.spatial.grab.is_some() || self.dragging.is_some() {
            return;
        }
        self.release(window);

        self.spatial.hidden = !self.spatial.hidden;
        self.active = MANAGER;
        self.raise(MANAGER);
    }
    fn controller_focus(&mut self, window: &Window, id: VrWindowId, hand: usize, pos: egui::Pos2) {
        if (self.mode() != Mode::Interface || self.active != id) && !self.transfer_pointer(window, id, pos) {
            self.active = id;
            self.raise(id);
            if !self.desktop_away() {
                window.set_cursor_visible(false);
                let _ = window.set_cursor_grab(winit::window::CursorGrabMode::Confined);
            }
            self.begin_input(Some(pos));
            self.spatial.mouse_gate = Default::default();
            self.spatial.hand = Some(hand);
            return;
        }
        self.spatial.mouse_gate = Default::default();
        self.spatial.hand = Some(hand);
        let moved = self.router.set_cursor(Some(pos));
        if let Some(surface) = self.surfaces.get_mut(&id) {
            surface.input.egui_input_mut().events.push(moved);
            surface.next = None;
        }
    }
    fn deliver(&mut self, p: Press, down: bool) {
        if let Some(s) = self.surfaces.get_mut(&p.id) {
            let events = &mut s.input.egui_input_mut().events;
            events.push(egui::Event::PointerMoved(p.pos));
            events.push(egui::Event::PointerButton {
                pos: p.pos,
                button: egui::PointerButton::Primary,
                pressed: down,
                modifiers: self.modifiers,
            });
            s.next = None;
        }
    }
    pub(super) fn locked_hit(&self) -> Option<(VrWindowId, egui::Pos2)> {
        self.spatial.press.or(self.spatial.release_frame).map(|p| (p.id, p.pos))
    }
    fn advance_press(&mut self, window: &Window) {
        let Some(mut p) = self.spatial.press else { return };
        if self.active != p.id
            || !self
                .surfaces
                .get(&p.id)
                .is_some_and(|s| s.mailbox.ready() && s.layout.visibility == super::Visibility::Visible)
            || self.spatial.hands[p.hand].aim.is_none()
        {
            self.release(window);
            return;
        }
        if !p.sent {
            // Enable the new host and establish hover before its first press.
            self.deliver(p, true);
            p.sent = true;
        } else if p.released {
            log::info!(
                "XR release hand={} panel={} peak_points={:.1} drag={}",
                p.hand,
                p.id.0,
                p.peak,
                p.dragged
            );
            self.deliver(p, false);
            self.spatial.release_frame = Some(p);
            self.spatial.press = None;
            return;
        } else {
            let (o, d) = self.current_ray();
            let s = &self.surfaces[&p.id];
            if let Some((center, rotation)) = s.mailbox.view_pose() {
                let current = s
                    .hit_point(o, d, center, rotation)
                    .map(|pos| s.layout.point(p.id, pos))
                    .unwrap_or(egui::pos2(-100., -100.));
                let tolerance = self.spatial.config.tolerance;
                // Keep quick clicks locked across finger flex. Deliberate
                // motion can still start a drag immediately beyond the band.
                let initial = p.started.elapsed() < Duration::from_millis(105);
                if current.x < 0.
                    && !p.dragged
                    && !s
                        .host_context
                        .as_ref()
                        .is_some_and(|c| c.dragged_id().is_some() || egui::DragAndDrop::has_any_payload(c))
                {
                    self.release(window);
                    return;
                }
                if current.x >= 0. || p.dragged {
                    p.update(current, if initial { tolerance * 1.7 } else { tolerance });
                }
                let event = self.router.set_cursor(Some(p.pos));
                self.surfaces.get_mut(&p.id).unwrap().input.egui_input_mut().events.push(event);
            }
        }
        self.spatial.press = Some(p);
    }
    fn move_grab(&mut self, dt: f32) {
        let Some(mut g) = self.spatial.grab.take() else { return };
        let Some(s) = self
            .surfaces
            .get_mut(&g.id)
            .filter(|s| s.mailbox.ready() && s.layout.visibility == super::Visibility::Visible)
        else {
            return;
        };
        let Some(grip) = self.spatial.hands[g.hand].grip.filter(|_| self.spatial.buttons[g.hand].squeeze) else {
            self.spatial.turn = 0.;
            self.spatial.require_neutral = true;
            return;
        };
        if let Some((id, offset)) = g.floater {
            if let Some(ctx) = &s.host_context
                && let Some(aim) = self.spatial.hands[g.hand].aim
                && let Some((center, rotation)) = s.mailbox.view_pose()
            {
                let (o, d) = ray(aim);
                if let Some(pos) = s.hit_point(o, d, center, rotation) {
                    crate::ui::widgets::xr_position(ctx, id, s.layout.point(g.id, pos) + offset);
                }
                self.spatial.grab = Some(g);
            }
            return;
        }
        if let Some((axes, previous)) = g.edge {
            let current = if s.layout.placement.pinned {
                self.spatial.head.compose(grip).position
            } else {
                grip.position
            };
            let delta = as_pose(&s.layout).rotation.inverse() * (current - previous);
            s.layout.reflow([delta.x * 2., -delta.y * 2.], axes);
            s.last_shapes = None;
            g.edge = Some((axes, current));
            apply(s);
            self.spatial.grab = Some(g);
            return;
        }
        let other = 1 - g.hand;
        if let Some(second) = self.spatial.hands[other].grip.filter(|_| self.spatial.buttons[other].squeeze) {
            let distance = second.position.distance(grip.position).max(0.06);
            let (base, size) = *g.resize.get_or_insert((distance, s.layout.geometry.metres));
            s.layout.geometry.metres = scaled(size, distance / base);
        } else {
            g.resize = None;
        }
        self.spatial
            .config
            .adjust_grip(&mut g.offset, self.spatial.hands[g.hand].stick, dt, Vec3::ZERO);
        let mut pose = grip.compose(g.offset);
        pose.position.z = pose.position.z.clamp(-6., -0.25);
        if s.layout.placement.pinned {
            pose = self.spatial.head.compose(pose);
        }
        assign(&mut s.layout, pose);
        edit_world(&mut s.layout, self.spatial.scene.sample);
        apply(s);
        self.spatial.grab = Some(g);
    }
    fn sample_hand(&mut self, window: &Window, i: usize, old: Buttons) {
        let hand = self.spatial.hands[i];
        let buttons = self.spatial.buttons[i];
        if let Some(press) = self.spatial.press.as_mut().filter(|p| p.hand == i) {
            press.released |= !buttons.trigger;
        }
        if !self.spatial.permits(self.router.pointer_captured() || self.dragging.is_some()) {
            return;
        }
        let Some(aim) = hand.aim else { return };
        let squeeze = buttons.squeeze && !old.squeeze && hand.trigger < 0.10 && !self.spatial.hands.iter().any(|h| h.trigger >= 0.1);
        let trigger = buttons.trigger && !old.trigger && !self.spatial.buttons.iter().any(|b| b.squeeze);
        if !squeeze && !trigger {
            return;
        }
        let (origin, direction) = ray(aim);
        let current = self.hit(origin, direction);
        // If the rising edge crossed a panel boundary, never convert a
        // window click into a different app's click or a world touch.
        if trigger
            && let Some((seen, _)) = self.spatial.onset[i]
            && current.is_none_or(|(id, _)| id != seen)
        {
            log::info!("XR trigger cancelled at boundary panel={}", seen.0);
            return;
        }
        let target = if trigger && !buttons.squeeze {
            comfort::select(self.spatial.onset[i], current, self.spatial.config.tolerance)
        } else {
            current
        };
        #[cfg(windows)]
        if trigger {
            self.viewer_click(window, target.map(|(id, _)| id));
        }
        let Some((id, pos)) = target else {
            if squeeze
                && !buttons.trigger
                && (self.spatial.config.grip_menu || self.spatial.scene.edit_hover())
                && !self.spatial.buttons[1 - i].trigger
            {
                self.release(window);
                #[cfg(windows)]
                self.viewer_click(window, None);
                self.spatial.scene.start_grip(i);
            } else if trigger && !self.spatial.buttons.iter().any(|h| h.squeeze) {
                self.release(window);
                self.spatial.scene.request((origin, direction), false);
                self.spatial.scene.trigger = Some(i);
            }
            return;
        };
        if self.surfaces[&id].mount.hand == Some(i) {
            return;
        }
        if self.spatial.buttons.iter().any(|h| h.squeeze) {
            let floater = self.surfaces[&id]
                .host_context
                .as_ref()
                .and_then(|ctx| crate::ui::widgets::xr_floater(ctx, pos));
            let title = floater.is_some() || pos.y <= 54. || self.surfaces[&id].layout.edges(id, pos).is_some();
            if squeeze && !title && !buttons.trigger && (!super::app_panel(id) || i == 1) {
                #[cfg(windows)]
                self.viewer_click(window, Some(id));
                self.controller_focus(window, id, i, pos);
                if let Some(surface) = self.surfaces.get_mut(&id) {
                    let queue = &mut surface.input.egui_input_mut().events;
                    queue.push(egui::Event::PointerMoved(pos));
                    for pressed in [true, false] {
                        queue.push(egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Secondary,
                            pressed,
                            modifiers: self.modifiers,
                        });
                    }
                    surface.next = None;
                }
            } else if squeeze
                && !buttons.trigger
                && !self.fixed(id)
                && self.surfaces[&id].mount.size.is_none()
                && title
                && let Some(grip) = hand.grip
                && let Some((position, rotation)) = self.surfaces[&id].mailbox.view_pose()
            {
                self.raise(id);
                self.spatial.hand = Some(i);
                self.spatial.turn = 0.;
                self.spatial.require_neutral = true;
                if id == super::KEYBOARD {
                    self.keyboard.manual = true;
                }
                self.spatial.grab = Some(Grab {
                    floater,
                    hand: i,
                    id,
                    offset: grip.inverse().compose(Pose { position, rotation }),
                    edge: self.surfaces[&id].layout.edges(id, pos).map(|axes| {
                        (
                            axes,
                            if self.surfaces[&id].layout.placement.pinned {
                                self.spatial.head.compose(grip).position
                            } else {
                                grip.position
                            },
                        )
                    }),
                    resize: None,
                });
            }
            return;
        }
        // Identify only fixed commands on the primary toolbar. Never log
        // keyboard positions, widget labels, private text or chat contents.
        if id == MANAGER {
            let ctx = &self.surfaces[&id].context;
            if let Some(command) = super::PRIMARY_COMMANDS
                .into_iter()
                .chain(["xr_more", "xr_keyboard", "xr_hide"])
                .find(|key| {
                    ctx.read_response(crate::ui::bars::tool_button_id(key))
                        .is_some_and(|r| r.rect.contains(pos))
                })
            {
                log::info!("XR toolbar target={command}");
            }
        }
        log::info!(
            "XR press hand={} panel={} region={} onset_delta={:.1}",
            i,
            id.0,
            if pos.y < 48. { "chrome" } else { "content" },
            current.map_or(0., |(_, p)| p.distance(pos))
        );
        super::click::trace(|| format!("hand={i} surface={} point={pos:?} sampled={current:?}", id.0));
        self.controller_focus(window, id, i, pos);
        self.spatial.press = Some(Press {
            hand: i,
            id,
            pos,
            sent: false,
            released: false,
            dragged: false,
            excursion: None,
            peak: 0.,
            started: Instant::now(),
        });
    }
    pub(in crate::app) fn hand_sources_changed(&mut self, window: &Window) {
        if self.spatial.busy() {
            self.release(window);
        }
        self.spatial.disconnect();
        self.joint_status = Default::default();
    }

    pub(in crate::app) fn spatial_input(
        &mut self,
        window: &Window,
        frames: Vec<SpatialFrame>,
        focused: bool,
        flying: bool,
        grounded: bool,
    ) {
        if !self.native_workspace {
            return;
        }
        if !focused {
            if self.spatial.last.is_some() {
                log::info!(
                    "XR controls suspended at session={} sync={} world/focus/modal gate",
                    aurora_render::XR_SESSION.load(std::sync::atomic::Ordering::Relaxed),
                    aurora_render::XR_SYNC.load(std::sync::atomic::Ordering::Relaxed)
                );
            }
            self.suspended();
            self.spatial.disconnect();
            return;
        }
        if self.spatial.last.is_some_and(|t| t.elapsed() > Duration::from_millis(200)) {
            if self.spatial.press.is_some() {
                self.release(window);
            }
            self.spatial.disconnect();
        }
        if let Some(ws) = &self.workspace
            && self.spatial.config != ws.toolbar.controller
        {
            self.spatial.config = ws.toolbar.controller.clone();
            self.spatial.config.move_hand = self.spatial.config.move_hand.min(1);
            self.spatial.vertical = Default::default();
            self.spatial.stick.armed = false;
            self.spatial.move_armed = false;
        }
        self.spatial.release_frame = None;
        self.advance_press(window);
        for mut frame in frames {
            if frame.sampled.elapsed() > Duration::from_millis(200) {
                continue;
            }
            if frame.rebased {
                if self.spatial.busy() {
                    self.release(window);
                }
                self.spatial.disconnect();
            }
            for (gate, hand) in self.spatial.gates.iter_mut().zip(&mut frame.hands) {
                *hand = gate.sample(*hand, self.spatial.config.dead);
            }
            use std::sync::atomic::Ordering::Relaxed;
            let diag = (
                aurora_render::XR_SYNC.load(Relaxed),
                aurora_render::XR_ACTIVE.load(Relaxed),
                self.spatial.gates.map(|g| g.blocked()),
                window.has_focus(),
            );
            if self.spatial.diagnostics != Some(diag) {
                log::info!(
                    "XR input sync={} actions={} waiting_neutral={:?} desktop_focus={}",
                    diag.0,
                    diag.1,
                    diag.2,
                    diag.3
                );
                self.spatial.diagnostics = Some(diag);
            }
            if self.physical_input(window, &frame) {
                continue;
            }
            self.spatial.scene.sample = Some(frame);
            for s in self.surfaces.values_mut() {
                if let Some(pin) = s.layout.world
                    && let Some(room) = pin.room(&frame)
                {
                    s.layout.placement.pinned = true;
                    assign(&mut s.layout, room);
                    apply(s);
                    s.arriving = false;
                }
            }
            let old = self.spatial.buttons;
            let reserve_left = self.spatial.flycam || self.spatial.config.comfort.run < 2;
            let toggle = if reserve_left && self.spatial.config.toggle == Toggle::LeftStick {
                Toggle::Off
            } else {
                self.spatial.config.toggle
            };
            let (short_y, summon) = self
                .spatial
                .summon
                .sample(Toggle::Y.tracked(frame.hands), Toggle::Y.down(frame.hands), frame.sampled);
            if summon {
                self.emergency(window);
                self.spatial.summon = Summon(Some(frame.sampled), true);
                continue;
            }
            let mut previous = self.spatial.hands;
            self.spatial.hands = frame.hands;
            // Reserve the edge for native edit undo. Keep the real sample
            // above for debouncing, and mask it from crouch/flight below.
            if self.spatial.scene.edit_hover()
                && !self.spatial.flycam
                && ![toggle, self.spatial.config.dashboard, self.spatial.config.cycle].contains(&Toggle::RightStick)
            {
                if undo_edge(previous[1], frame.hands, self.spatial.config.dead)
                    && self.spatial.last.is_some()
                    && !self.spatial.require_neutral
                    && !self.spatial.busy()
                    && !self.router.pointer_captured()
                    && self.dragging.is_none()
                    && self.keyboard.editing.is_none()
                    && !self.external_input()
                    && !self.owns_popup()
                {
                    self.spatial.scene.undo = true;
                }
                previous[1].thumb = false;
                frame.hands[1].thumb = false;
            }
            self.spatial.head = frame.head;
            self.spatial.buttons = std::array::from_fn(|i| old[i].sample(frame.hands[i]));
            let elapsed = self
                .spatial
                .last
                .replace(frame.sampled)
                .map(|t| frame.sampled.saturating_duration_since(t).as_secs_f32().min(0.05));
            let c = &self.spatial.config;
            for (index, hand) in self.spatial.hands.iter_mut().enumerate() {
                // Stabilize onset only. Captured presses have their own local
                // tolerance and intentional drags should not move in steps.
                if hand.trigger < 0.1 || hand.aim.is_none() || hand.squeeze >= 0.35 {
                    self.spatial.onset[index] = None;
                } else if previous[index].trigger < 0.1 || !old[index].trigger && previous[index].trigger < 0.35 {
                    self.spatial.onset[index] = self.spatial.shown[index];
                }
                let onset = if old[index].trigger { 0. } else { c.tolerance };
                let raw = hand.aim;
                hand.aim = self.spatial.aim[index].sample(*hand, elapsed.unwrap_or(0.01), c.smoothing, onset);
                if self.spatial.buttons[index].trigger
                    && !old[index].trigger
                    && let (Some(raw), Some(filtered)) = (raw, hand.aim)
                {
                    log::info!(
                        "XR trigger hand={index} value={:.2} raw_filter_degrees={:.2}",
                        hand.trigger,
                        raw.rotation.angle_between(filtered.rotation).to_degrees()
                    );
                }
            }
            if self.spatial.scene.engaged() {
                self.spatial.camera_stick = None;
                self.spatial.turn = 0.;
                if self.spatial.scene.carrying() {
                    self.spatial.wait_right = true;
                    if !self.spatial.flycam {
                        self.spatial
                            .vertical
                            .sample(frame.sampled, previous, frame.hands, c, flying, grounded);
                    }
                } else {
                    self.spatial.cancel_boost();
                }
                self.spatial.scene.observe(self.spatial.hands, self.spatial.buttons);
                continue;
            }
            if self.spatial.wait_right {
                if frame.hands[1].stick.length() <= c.dead {
                    self.spatial.wait_right = false;
                    self.spatial.stick.armed = true;
                } else {
                    self.spatial.hands[1].stick = Vec2::ZERO;
                    frame.hands[1].stick = Vec2::ZERO;
                }
            }
            // The rising squeeze sample already belongs to manipulation.
            let gripping = self.spatial.buttons.iter().any(|button| button.squeeze);
            let available = self.status.camera == Some(crate::camera::VrView::Avatar) && self.camera_available();
            self.spatial.route_camera(available);
            let c = &self.spatial.config;
            if self.spatial.camera_stick.is_none() && !gripping && c.speed == 0. && !self.spatial.busy() && !self.spatial.require_neutral {
                self.spatial.turn += self.spatial.stick.turn(frame.hands[1 - c.move_hand].stick.x, c, 0.);
            }
            let Some(dt) = elapsed else { continue };
            let action = |key: Toggle| !(reserve_left && key == Toggle::LeftStick) && key.down(frame.hands) && !key.down(previous);
            let rising = if toggle == Toggle::Y { short_y } else { action(toggle) };
            let dashboard = action(c.dashboard);
            let cycle = action(c.cycle);
            if self.spatial.waiting_for_neutral() {
                continue;
            }
            let c = &self.spatial.config;
            let idle = !self.spatial.busy() && !self.router.pointer_captured() && self.dragging.is_none();
            if idle
                && !dashboard
                && !cycle
                && !self.spatial.flycam
                && !self.spatial.require_neutral
                && !rising
                && self.mode() == Mode::Navigation
                && !self.spatial.buttons.iter().any(|h| h.trigger || h.squeeze)
            {
                self.spatial
                    .vertical
                    .sample(frame.sampled, previous, frame.hands, c, flying, grounded);
            } else {
                self.spatial.vertical = Default::default();
            }
            if idle && !rising && (dashboard || cycle) && !self.spatial.buttons.iter().any(|h| h.trigger || h.squeeze) {
                if cycle {
                    self.toolbar_command = Some("xr_camera");
                    self.release(window);
                } else {
                    self.toggle_selector(window);
                }
                continue;
            }
            let turn_hand = 1 - c.move_hand;
            let scroll = frame.hands[turn_hand].stick;
            if self.spatial.camera_stick.is_none()
                && !gripping
                && scroll.y.abs() > c.dead
                && scroll.y.abs() > scroll.x.abs()
                && self.mode() == Mode::Interface
                && !self.spatial.require_neutral
                && !self.spatial.busy()
                && !self.router.pointer_captured()
                && self.spatial.hand.is_some()
                && self.hover().is_some_and(|(id, _)| id == self.active)
                && let Some(s) = self.surfaces.get_mut(&self.active)
            {
                s.input.egui_input_mut().events.push(egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., scroll.y * dt * 540.),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                });
                s.next = None;
            }
            if rising && !self.router.pointer_captured() && self.spatial.grab.is_none() {
                if self.spatial.press.is_some() {
                    self.release(window);
                }
                #[cfg(windows)]
                self.apps.home();
                self.toggle_all(window);
                continue;
            }
            for (i, button) in old.into_iter().enumerate() {
                if previous[i].aim.is_some() {
                    self.sample_hand(window, i, button);
                }
            }
            self.move_grab(dt);
            if self.spatial.hand.is_some_and(|i| self.spatial.hands[i].aim.is_none()) {
                if self.spatial.press.is_some() {
                    self.release(window);
                }
                self.spatial.cancel();
            }
        }
    }
}
#[derive(Default)]
struct Summon(Option<Instant>, bool);
impl Summon {
    // A release fires only if this hold has not already summoned the toolbar.
    fn sample(&mut self, tracked: bool, down: bool, now: Instant) -> (bool, bool) {
        if !tracked {
            *self = Self::default();
            return (false, false);
        }
        if !down {
            let short = self.0.take().is_some() && !self.1;
            self.1 = false;
            return (short, false);
        }
        let start = *self.0.get_or_insert(now);
        if !self.1 && now.saturating_duration_since(start) >= Duration::from_millis(1500) {
            self.1 = true;
            return (false, true);
        }
        (false, false)
    }
}
impl Input {
    pub(super) fn disconnect(&mut self) {
        self.camera_stick = None;
        self.require_neutral = true;
        self.cancel_boost();
        self.gates = Default::default();
        self.markers.rearm();
        self.run = Default::default();
        self.follow = Default::default();
        self.diagnostics = None;
        self.summon = Default::default();
        self.scene.clear_input();
        self.aim = Default::default();
        self.vertical = Default::default();
        self.cancel();
        self.hands = Default::default();
        self.buttons = Default::default();
        self.last = None;
        self.turn = 0.;
        self.move_armed = false;
        self.stick.armed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vr_grip_local_rotation_preserves_center_up_and_size_at_every_tilt() {
        let c = Config::default();
        let hand = Pose {
            position: Vec3::new(0.3, -0.2, -0.25),
            rotation: Quat::from_euler(glam::EulerRot::YXZ, 0.6, 0.1, -0.4),
        };
        for tilt in [30_f32, 45., 60.] {
            let before = Pose {
                position: Vec3::new(-0.25, 0.13, -1.42),
                rotation: Quat::from_euler(glam::EulerRot::YXZ, 0.3, tilt.to_radians(), -0.27),
            };
            let start = hand.inverse().compose(before);
            let mut offset = start;
            c.adjust_grip(&mut offset, Vec2::new(0.15, -0.14), 0.04, Vec3::ZERO);
            assert_eq!(offset.position, start.position);
            assert_eq!(offset.rotation, start.rotation);
            for _ in 0..72 {
                c.adjust_grip(&mut offset, Vec2::X, 1. / 72., Vec3::ZERO);
            }
            let rotated = hand.compose(offset);
            assert!(rotated.position.distance(before.position) < 1e-5);
            assert!((rotated.rotation * Vec3::Y).distance(before.rotation * Vec3::Y) < 1e-5);
            let expected = before.rotation * Quat::from_rotation_y(60_f32.to_radians());
            assert!(rotated.rotation.dot(expected).abs() > 0.999999);
            let mut layout = super::super::default_layout(MANAGER, [0., 0.]);
            let size = layout.geometry.metres;
            assign(&mut layout, rotated);
            let saved = super::super::vr_workspace_file::snapshot(std::iter::once((MANAGER, &layout)));
            let loaded = saved[&MANAGER.0].restore();
            assert!(as_pose(&loaded).rotation.dot(expected).abs() > 0.999999);
            assert_eq!(loaded.geometry.metres, size);
            let mut both = start;
            for _ in 0..30 {
                c.adjust_grip(&mut both, Vec2::new(-0.575, 0.6), 1. / 30., Vec3::ZERO);
            }
            assert!(both.position.length() > start.position.length());
            assert!(both.position.normalize().distance(start.position.normalize()) < 1e-5);
            assert!(
                both.rotation
                    .dot(start.rotation * Quat::from_rotation_y(-30_f32.to_radians()))
                    .abs()
                    > 0.999999
            );
        }
    }
    #[test]
    fn vr_grip_depth_is_hand_relative_bounded_and_owns_sticks() {
        let v = Vec3::new(0.1, 0.3, -1.);
        let away = push_offset(v, 1., 1., 0.04);
        assert!(away.length() > v.length() && away.normalize().distance(v.normalize()) < 0.001);
        assert!(push_offset(v, -1., 2., 0.04).length() < v.length());
        let mut input = Input {
            last: Some(Instant::now()),
            flycam: true,
            move_armed: true,
            ..Default::default()
        };
        input.hands[1].stick.y = 0.8;
        assert_eq!(input.camera_motion(0.02, true).2, 0.8);
        input.hands[1].stick.y = -0.8;
        assert_eq!(input.camera_motion(0.02, true).2, -0.8);
        input.grab = Some(Grab {
            floater: None,
            hand: 1,
            id: MANAGER,
            offset: Pose::default(),
            edge: None,
            resize: None,
        });
        assert_eq!(input.camera_motion(0.02, true), (Vec2::ZERO, 0., 0.));
    }
    #[test]
    fn vr_flycam_boost_ramps_translation_only_and_clears_on_capture_and_loss() {
        let mut input = Input {
            flycam: true,
            last: Some(Instant::now()),
            ..Default::default()
        };
        input.config.speed = 1.;
        input.config.move_hand = 0;
        input.config.dead = 0.22;
        assert_eq!(input.config.flycam_boost, 3.);
        for h in &mut input.hands {
            h.grip = Some(Pose::default());
        }
        input.camera_motion(0.02, true);
        input.hands[0].stick = Vec2::Y;
        input.hands[1].stick = Vec2::new(1., -0.5);
        let normal = input.camera_motion(0.02, true);
        assert_eq!(normal, (Vec2::Y, -0.02, -0.5));
        for factor in [1.5, 2., 3., 5., 10.] {
            input.config.flycam_boost = factor;
            input.hands[0].thumb = true;
            let initial = input.camera_motion(0.02, true);
            assert!(initial.0.y > 1. && initial.0.y < factor);
            for _ in 0..60 {
                input.camera_motion(0.02, true);
            }
            assert_eq!(input.camera_motion(0.02, true), (normal.0 * factor, normal.1, normal.2 * factor));
            input.hands[0].thumb = false;
            let decel = input.camera_motion(0.02, true);
            assert!(decel.0.y > 1. && decel.0.y < factor);
            for _ in 0..60 {
                input.camera_motion(0.02, true);
            }
            assert_eq!(input.camera_motion(0.02, true), normal);
        }
        input.hands[0].thumb = true;
        assert!(input.camera_motion(0.02, true).0.y > 1.);
        assert_eq!(input.camera_motion(0.02, false), (Vec2::ZERO, 0., 0.));
        assert_eq!(input.camera_motion(0.02, true), normal);
        input.hands[0].thumb = false;
        input.camera_motion(0.02, true);
        input.hands[0].thumb = true;
        assert!(input.camera_motion(0.02, true).0.y > 1.);
        input.hands[1].grip = None;
        assert_eq!(input.camera_motion(0.02, true), normal);
        input.disconnect();
        assert_eq!(input.camera_motion(0.02, true), (Vec2::ZERO, 0., 0.));
    }
    #[test]
    fn vr_flycam_accepts_sticks_and_lift_only_in_camera_navigation() {
        let mut i = Input {
            flycam: true,
            move_armed: true,
            last: Some(Instant::now()),
            ..Default::default()
        };
        i.config.speed = 1.;
        i.config.move_hand = 0;
        i.hands[1].aim = Some(Pose::default());
        // An already held stick on entry is ignored until it passes through neutral.
        i.hands[1].stick = Vec2::X;
        assert_eq!(i.camera_motion(0.01, true).1, 0.);
        i.hands[1].stick = Vec2::ZERO;
        assert_eq!(i.camera_motion(0.01, true).1, 0.);
        i.hands[0].stick = Vec2::Y;
        i.hands[1].stick = Vec2::X;
        i.hands[1].primary = true;
        assert_eq!(i.camera_motion(0.01, true), (Vec2::Y, -0.01, 1.));
        i.hands[1].primary = false;
        i.hands[1].secondary = true;
        assert_eq!(i.camera_motion(0.01, true).2, -1.);
        assert_eq!(i.camera_motion(0.01, false), (Vec2::ZERO, 0., 0.));
        i.require_neutral = true;
        assert_eq!(i.camera_motion(0.01, true), (Vec2::ZERO, 0., 0.));
        i.require_neutral = false;
        i.flycam = false;
        assert_eq!(i.camera_motion(0.01, true), (Vec2::ZERO, 0., 0.));
    }

    #[test]
    fn vr_spatial_actions_require_release_and_neutral_before_repeating() {
        let mut stick = Stick::default();
        let mut config = Config {
            angle: 30f32.to_radians(),
            speed: 0.,
            dead: 0.22,
            ..Default::default()
        };
        assert_eq!(stick.turn(1., &config, 0.01), 0.);
        assert_eq!(stick.turn(0.1, &config, 0.01), 0.);
        assert_eq!(stick.turn(0.9, &config, 0.01), -config.angle);
        for x in [0.9, 0.6, 0.9, -0.9] {
            assert_eq!(stick.turn(x, &config, 0.01), 0.);
        }
        stick.turn(0., &config, 0.01);
        assert_eq!(stick.turn(-1., &config, 0.01), config.angle);
        config.speed = 1.;
        stick.turn(0., &config, 0.01);
        assert_eq!(stick.turn(-1., &config, 0.05), 0.05);
        let mut hand = VrHand {
            trigger: 0.8,
            squeeze: 0.6,
            secondary: true,
            ..Default::default()
        };
        let down = Buttons::default().sample(hand);
        assert!(down.trigger && !down.squeeze);
        hand.trigger = 0.55;
        assert!(down.sample(hand).trigger);
        assert!(!Buttons::default().sample(hand).trigger);
        assert!(Toggle::Y.down([hand, VrHand::default()]));
        assert!(!Toggle::B.down([hand, VrHand::default()]));
    }

    #[test]
    fn vr_short_hide_and_long_summon_are_mutually_exclusive() {
        let mut s = Summon::default();
        let t = Instant::now();
        assert_eq!(s.sample(true, true, t), (false, false));
        assert_eq!(s.sample(true, false, t), (true, false));
        s.sample(true, true, t);
        let end = t + Duration::from_millis(1550);
        assert_eq!(s.sample(true, true, end), (false, true));
        assert_eq!(s.sample(true, false, end), (false, false));
        s.sample(true, true, t);
        s.sample(false, false, end);
        assert_eq!(s.sample(true, false, end), (false, false));
    }
    #[test]
    fn vr_head_pitch_controls_flight_beyond_dead_zone() {
        let mut c = Config::default();
        let head = |d: f32| Quat::from_rotation_x(d.to_radians());
        assert_eq!(c.pitch(head(4.)), 0.);
        assert!(c.pitch(head(-25.)) < 0.);
        let pitch = c.pitch(head(25.));
        c.gain = 0.5;
        assert!((c.pitch(head(25.)) - pitch * 0.5).abs() < 0.001);
        c.gaze = false;
        assert_eq!(c.pitch(head(25.)), 0.);
    }
    #[test]
    fn vr_spatial_trigger_and_grab_exclude_other_presses_and_disconnect_stops_walking() {
        let mut input = Input {
            last: Some(Instant::now()),
            ..Default::default()
        };
        input.config.move_hand = 1;
        assert_eq!(input.motion(0.02).0, Vec2::ZERO);
        input.hands[1].stick = Vec2::Y;
        assert_eq!(input.motion(0.02).0, Vec2::Y);
        assert!(!input.permits(true));
        input.press = Some(Press {
            hand: 1,
            id: MANAGER,
            pos: egui::Pos2::ZERO,
            sent: false,
            released: false,
            dragged: false,
            excursion: None,
            peak: 0.,
            started: Instant::now(),
        });
        assert!(!input.permits(false));
        assert_eq!(input.motion(0.02).0, Vec2::ZERO);
        input.cancel();
        input.grab = Some(Grab {
            floater: None,
            hand: 0,
            id: MANAGER,
            offset: Pose::default(),
            edge: None,
            resize: None,
        });
        assert!(!input.permits(false));
        input.disconnect();
        assert!(input.permits(false));
        assert_eq!(input.motion(0.02).0, Vec2::ZERO);
    }

    #[test]
    fn vr_grab_keeps_receiving_frames_and_release_before_controls_rearm() {
        for hand in 0..2 {
            let mut input = Input {
                last: Some(Instant::now()),
                require_neutral: true,
                grab: Some(Grab {
                    floater: None,
                    hand,
                    id: MANAGER,
                    offset: Pose::default(),
                    edge: None,
                    resize: None,
                }),
                ..Default::default()
            };
            input.hands[hand].squeeze = 1.;
            input.hands[hand].stick = Vec2::Y;
            for second in [0., 1., 0.] {
                input.hands[1 - hand].squeeze = second;
                assert!(!input.waiting_for_neutral());
                assert!(input.require_neutral && !input.permits(false));
                assert_eq!(input.motion(0.02).0, Vec2::ZERO);
            }
            // The frame that ends the grab must reach move_grab too.
            input.hands[hand].squeeze = 0.;
            assert!(!input.waiting_for_neutral());
            input.grab = None;
            assert!(input.waiting_for_neutral());
            input.hands[hand].stick = Vec2::ZERO;
            input.hands[1 - hand].trigger = 1.;
            assert!(input.waiting_for_neutral());
            input.hands[1 - hand].trigger = 0.;
            assert!(!input.waiting_for_neutral());
            assert!(input.move_armed && input.stick.armed && input.permits(false));
            input.disconnect();
            input.hands[hand].squeeze = 1.;
            assert!(input.waiting_for_neutral());
        }
    }
    #[test]
    fn vr_spatial_grip_preserves_offset_and_resizing_preserves_aspect() {
        let hand = Pose {
            position: Vec3::new(0.2, -0.3, -0.4),
            rotation: Quat::from_rotation_x(0.18),
        };
        let mut layout = super::super::default_layout(MANAGER, [0.2, 0.3]);
        let before = as_pose(&layout);
        let offset = hand.inverse().compose(before);
        assert!(hand.compose(offset).position.distance(before.position) < 1e-5);
        let moved = Pose {
            position: Vec3::new(-0.2, 0.1, -0.5),
            rotation: Quat::from_rotation_z(-0.3),
        };
        assign(&mut layout, moved.compose(offset));
        let local = moved.inverse().compose(as_pose(&layout));
        assert!(local.position.distance(offset.position) < 1e-5);
        assert!(local.rotation.dot(offset.rotation).abs() > 0.99999);
        for scale in [0.001, 1.3, 30.] {
            let [width, height] = scaled([0.9, 0.45], scale);
            assert!((width / height - 2.).abs() < 1e-4);
            assert!(width <= 4. && height >= 0.1599);
        }
    }

    #[test]
    fn vr_spatial_room_layout_is_relative_and_round_trips_out_of_view() {
        use super::super::vr_workspace_file::{Workspace, snapshot};
        let mut layout = super::super::default_layout(MANAGER, [0.; 2]);
        let head = Pose {
            position: Vec3::new(0.2, 0., 0.),
            rotation: Quat::from_rotation_y(2.1),
        };
        let original = as_pose(&layout);
        assign(&mut layout, head.compose(original));
        layout.placement.pinned = true;
        assert!(as_pose(&layout).position.z > 0.);
        let saved = snapshot(std::iter::once((MANAGER, &layout)));
        let config = Workspace {
            last_used: saved.clone(),
            presets: std::collections::BTreeMap::from([("Off axis".into(), saved)]),
            ..Default::default()
        };
        let bytes = serde_json::to_vec(&config).unwrap();
        let fresh: Workspace = serde_json::from_slice(&bytes).unwrap();
        for set in [&fresh.last_used, &fresh.presets["Off axis"]] {
            let pinned = set[&MANAGER.0].restore();
            assert!(pinned.placement.pinned && pinned.origin.is_none());
            let view = head.inverse().compose(as_pose(&pinned));
            assert!(view.position.distance(original.position) < 1e-5);
            assert!(view.rotation.dot(original.rotation).abs() > 0.99999);
        }
    }
}

// Region-local SL metres, converted through the same camera rig used by picking.
// Room-space quads keep native compositor stereo and predicted head tracking.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct WorldPin {
    region: u64,
    at: [f32; 3],
    turn: [f32; 4],
}
fn world_head(f: &aurora_render::SpatialFrame) -> Pose {
    Pose {
        position: f.world_from_head.transform_point3(Vec3::ZERO),
        rotation: glam::Quat::from_mat4(&f.world_from_head).normalize(),
    }
}
impl WorldPin {
    fn new(room: Pose, f: &aurora_render::SpatialFrame) -> Option<Self> {
        let pose = world_head(f).compose(f.head.inverse().compose(room));
        Some(Self {
            region: f.origin?,
            at: pose.position.to_array(),
            turn: pose.rotation.to_array(),
        })
    }
    fn room(self, f: &aurora_render::SpatialFrame) -> Option<Pose> {
        if f.origin != Some(self.region) || f.rebased {
            return None;
        }
        let local = world_head(f).inverse().compose(Pose {
            position: self.at.into(),
            rotation: glam::Quat::from_array(self.turn),
        });
        (local.position.length() <= 32. && local.rotation.is_finite()).then(|| f.head.compose(local))
    }
}
pub(super) fn available(s: &Surface, frame: Option<aurora_render::SpatialFrame>) -> bool {
    s.layout
        .world
        .is_none_or(|p| frame.is_some_and(|f| f.sampled.elapsed() < Duration::from_millis(250) && p.room(&f).is_some()))
}
pub(super) fn edit_world(layout: &mut Layout, frame: Option<aurora_render::SpatialFrame>) {
    if let Some(pin) = layout.world
        && let Some(f) = frame
        && pin.room(&f).is_some()
    {
        layout.world = WorldPin::new(as_pose(layout), &f);
    }
}
pub(super) fn cycle(s: &mut Surface, head: Pose, frame: Option<aurora_render::SpatialFrame>) {
    if s.layout.world.take().is_none()
        && s.layout.placement.pinned
        && let Some(f) = frame
        && !f.rebased
        && let Some(pin) = WorldPin::new(as_pose(&s.layout), &f)
    {
        s.layout.world = Some(pin);
        s.arriving = false;
    } else {
        toggle_pin(s, head)
    }
}

#[test]
fn vr_106_world_locked_camera_walk_turn_range_and_restart() {
    let mut f = SpatialFrame {
        tracking: Default::default(),
        hands: Default::default(),
        joints: Default::default(),
        head: Pose::default(),
        sampled: std::time::Instant::now(),
        rebased: false,
        origin: Some(42),
        revision: 1,
        world_from_head: glam::Mat4::IDENTITY,
    };
    let pose = Pose {
        position: Vec3::new(0.2, 0.1, -1.5),
        rotation: glam::Quat::from_rotation_y(0.6),
    };
    let p = WorldPin::new(pose, &f).unwrap();
    let p: WorldPin = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    f.world_from_head = glam::Mat4::from_rotation_translation(glam::Quat::from_rotation_z(0.82), Vec3::new(3., 5., 1.));
    f.head.position = Vec3::new(-0.1, 0.2, 0.1);
    let restored = world_head(&f).compose(f.head.inverse().compose(p.room(&f).unwrap()));
    assert!(restored.position.distance(pose.position) < 0.001 && restored.rotation.dot(pose.rotation).abs() > 0.999);
    f.origin = Some(41);
    assert!(p.room(&f).is_none());
    f.origin = Some(42);
    f.world_from_head = glam::Mat4::from_translation(Vec3::X * 45.);
    assert!(p.room(&f).is_none());
    f.world_from_head = glam::Mat4::IDENTITY;
    assert!(p.room(&f).is_some());
}

#[test]
fn vr1071_walk_hold_run_release_and_carry() {
    use crate::agent::{AgentState, MoveInput};
    let mut input = Input {
        move_armed: true,
        last: Some(Instant::now()),
        ..Default::default()
    };
    input.hands[0].grip = Some(Default::default());
    input.config.move_hand = 0;
    input.config.comfort.run = 0;
    for axis in [Vec2::Y, Vec2::NEG_Y, Vec2::X, Vec2::NEG_X] {
        input.hands[0].stick = axis;
        let mut avatar = AgentState::default();
        for (press, expected) in [(false, 3.2), (true, 5.13), (false, 3.2)] {
            let start = avatar.server_pos;
            for _ in 0..120 {
                input.last = Some(Instant::now());
                input.hands[0].thumb = press;
                let mut movement = MoveInput {
                    run: input.run_intent(true),
                    ..Default::default()
                };
                crate::app::joystick::apply_walk_stick(&mut movement, input.motion(1. / 60.).0);
                avatar.simulate_locally(&movement, false, Some(0.), 1. / 60., false);
            }
            let speed = (avatar.server_pos - start).truncate().length() / 2.;
            println!("stick {axis:?}, press {press}, measured {speed:.3} m/s");
            assert!((speed - expected).abs() < 0.003);
        }
    }
    input.hands[0].thumb = true;
    assert!(!input.run_intent(false));
    input.flycam = true;
    assert!(!input.run_intent(true));
    input.flycam = false;
    input.hands[0].grip = None;
    assert!(!input.run_intent(true));
}

#[test]
fn vr1071_gaze_in_live_controls_matches_simulation() {
    use crate::agent::{AgentState, MoveInput};
    let cam = crate::camera::Camera::default();
    let mut a = AgentState::default();
    a.flying = true;
    a.yaw = 0.8;
    let c = Config {
        gaze: true,
        pitch_dead: 10.,
        gain: 1.,
        ..Default::default()
    };
    for deg in [-35f32, -5., 0., 5., 35.] {
        let pitch = c.pitch(Quat::from_rotation_x(deg.to_radians()));
        let mut i = MoveInput {
            forward: true,
            vr_flight_pitch: Some(pitch),
            ..Default::default()
        };
        let sent = a.controls(&i, &cam, 32.);
        let climb = (sent.body_rotation * Vec3::X).z;
        assert!((climb - pitch.sin()).abs() < 1e-5);
        assert_eq!(climb.abs() > 0.01, deg.abs() > 10.);
        let old = cam.position;
        i.down = true;
        assert!((a.controls(&i, &cam, 32.).body_rotation * Vec3::X).z.abs() < 1e-6);
        i.down = false;
        i.forward = false;
        assert_eq!(a.vr_pitch(&i), None);
        i.forward = true;
        a.flying = false;
        assert_eq!(a.vr_pitch(&i), None);
        a.flying = true;
        assert_eq!(cam.position, old);
    }
}
