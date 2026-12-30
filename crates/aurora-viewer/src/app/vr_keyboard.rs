//! A keyboard is a pointer target, not a new text owner. Both the OS and
//! on-screen keys go through the original host's egui input queue.
use super::{KEYBOARD, MANAGER, Mode, State, Visibility, VrWindowId, WORKSPACE, Window};
use egui::{Event, Key, Modifiers, Pos2};

#[derive(Default)]
pub(super) struct Keyboard {
    pub owner: Option<VrWindowId>,
    pub editing: Option<VrWindowId>,
    pub attached: Option<VrWindowId>,
    pub manual: bool,
    shift: bool,
    caps: bool,
}
fn native(id: VrWindowId) -> bool {
    super::app_panel(id) || id == super::PROMPTS || id == WORKSPACE || super::native_host(id) || id == super::PHYSICAL
}
impl Keyboard {
    fn transfer(&mut self, from: VrWindowId, to: VrWindowId) -> bool {
        let editor = self.owner.unwrap_or(from);
        self.owner = None;
        if native(editor) && matches!(to, MANAGER | KEYBOARD) {
            self.owner = Some(editor);
            return true;
        }
        native(editor) && to == editor
    }
    fn text(&mut self, c: char) -> Event {
        let upper = self.shift ^ self.caps;
        self.shift = false;
        Event::Text(if upper { c.to_ascii_uppercase() } else { c }.to_string())
    }
    fn key(&mut self, key: Key) -> [Event; 2] {
        let shift = std::mem::take(&mut self.shift);
        [true, false].map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers {
                shift,
                ..Default::default()
            },
        })
    }
    pub(super) fn draw(&mut self, ui: &mut egui::Ui, events: &mut Vec<Event>, opacity: f32, p: &crate::theme::Palette) {
        let bounds = ui.available_rect_before_wrap().shrink(4.);
        let w = bounds.width() / 15.;
        let h = bounds.height() / 5.;
        let font = (w * 0.43).clamp(13., 30.).min(h * 0.6);
        // All five rows span fifteen US key units, with a shared gutter.
        for row in 0..5 {
            let mut x = 0.;
            let mut key = |label: &str, units: f32, on: bool| {
                let rect = egui::Rect::from_min_size(bounds.min + egui::vec2(x * w, row as f32 * h), egui::vec2(w * units, h)).shrink(2.);
                x += units;
                let fill = if on {
                    p.violet
                } else if units > 1. {
                    p.raised.lerp_to_gamma(p.ink, 0.09)
                } else {
                    p.raised
                };
                let size = font.min(rect.width() * 1.52 / label.chars().count() as f32);
                let button = egui::Button::new(
                    egui::RichText::new(label)
                        .strong()
                        .size(size)
                        .color(if on { p.on_accent } else { p.ink }),
                )
                .fill(fill.gamma_multiply(opacity));
                let r = ui.put(rect, button);
                if r.hovered() {
                    ui.painter().rect_stroke(
                        rect,
                        ui.visuals().widgets.hovered.corner_radius,
                        (2., p.ink),
                        egui::StrokeKind::Inside,
                    );
                }
                r.clicked()
            };
            if row == 4 {
                for (label, units, k) in [
                    ("Home", 1.5, Key::Home),
                    ("End", 1.5, Key::End),
                    ("Space", 6., Key::Space),
                    ("Left", 1.1, Key::ArrowLeft),
                    ("Up", 1.1, Key::ArrowUp),
                    ("Down", 1.1, Key::ArrowDown),
                    ("Right", 1.1, Key::ArrowRight),
                    ("Delete", 1.6, Key::Delete),
                ] {
                    if key(label, units, false) {
                        if k == Key::Space {
                            events.push(self.text(' '));
                        } else {
                            events.extend(self.key(k));
                        }
                    }
                }
                continue;
            }
            let (normal, upper) = match row {
                0 => ("`1234567890-=", "~!@#$%^&*()_+"),
                1 => {
                    if key("Tab", 1.5, false) {
                        events.extend(self.key(Key::Tab));
                    }
                    ("qwertyuiop[]", "QWERTYUIOP{}")
                }
                2 => {
                    if key("Caps Lock", 1.75, self.caps) {
                        self.caps = !self.caps;
                    }
                    ("asdfghjkl;'", "ASDFGHJKL:\"")
                }
                _ => {
                    if key("Shift", 2.25, self.shift) {
                        self.shift = !self.shift;
                    }
                    ("zxcvbnm,./", "ZXCVBNM<>?")
                }
            };
            for (lo, hi) in normal.chars().zip(upper.chars()) {
                let c = if self.shift ^ (self.caps && lo.is_ascii_alphabetic()) {
                    hi
                } else {
                    lo
                };
                if key(&c.to_string(), 1., false) {
                    events.push(self.text(c));
                }
            }
            match row {
                0 => {
                    if key("Backspace", 2., false) {
                        events.extend(self.key(Key::Backspace));
                    }
                }
                1 => {
                    let c = if self.shift { '|' } else { '\\' };
                    if key(&c.to_string(), 1.5, false) {
                        events.push(self.text(c));
                    }
                }
                2 => {
                    if key("Enter", 2.25, false) {
                        events.extend(self.key(Key::Enter));
                    }
                }
                _ => {
                    if key("Shift", 2.75, self.shift) {
                        self.shift = !self.shift;
                    }
                }
            }
        }
    }
}

fn keyboard_pose(
    parent: aurora_render::SpatialPose,
    height: f32,
    key_height: f32,
    tilt: f32,
    gap: f32,
    closer: f32,
) -> aurora_render::SpatialPose {
    // Local +Z faces the user. The keyboard's lower edge is nearest.
    let angle = (tilt.clamp(20., 90.) - 90.).to_radians();
    parent.compose(aurora_render::SpatialPose {
        rotation: glam::Quat::from_rotation_x(angle),
        position: glam::Vec3::new(
            0.,
            -0.5 * (height + key_height * angle.cos()) - gap.clamp(0.025, 0.4),
            closer.clamp(-0.15, 0.45),
        ),
    })
}
impl State {
    pub(super) fn focus_id(&self) -> VrWindowId {
        self.keyboard.owner.unwrap_or(self.active)
    }
    pub(super) fn observe_editor(&mut self, id: VrWindowId, editing: bool) {
        if self.mode() != Mode::Interface || id != self.focus_id() {
            return;
        }
        let first = self.keyboard.editing != Some(id);
        self.keyboard.editing = editing.then_some(id);
        if first
            && editing
            && self.workspace.as_ref().is_some_and(|ws| ws.toolbar.auto_keyboard)
            && self
                .surfaces
                .get(&KEYBOARD)
                .is_some_and(|s| s.layout.visibility != Visibility::Visible)
        {
            self.attach_keyboard(id);
        }
    }
    pub(super) fn emit_keys(&mut self, events: Vec<Event>) {
        if events.is_empty() || self.mode() != Mode::Interface {
            return;
        }
        let owner = self.focus_id();
        // A stale attachment or refused foreground transfer must never
        // redirect text into a different editor or the previous Windows app.
        if self.keyboard.attached.is_some_and(|id| id != owner) {
            return;
        }
        #[cfg(windows)]
        if self.apps.keyboard(owner, &events) {
            return;
        }
        if native(owner)
            && self.keyboard.editing == Some(owner)
            && let Some(s) = self
                .surfaces
                .get_mut(&owner)
                .filter(|s| s.layout.visibility == Visibility::Visible && s.mailbox.ready())
        {
            s.input.egui_input_mut().events.extend(events);
            s.next = None;
        }
    }
    pub(super) fn attach_keyboard(&mut self, id: VrWindowId) {
        let Some(s) = self.surfaces.get_mut(&KEYBOARD) else { return };
        if self.keyboard.attached == Some(id) && s.layout.visibility == Visibility::Visible {
            self.keyboard.attached = None;
            self.toggle_keyboard();
            return;
        }
        self.keyboard.attached = Some(id);
        self.keyboard.manual = false;
        self.keyboard.owner = (self.active != id).then_some(id);
        s.layout.visibility = Visibility::Visible;
        s.next = None;
        self.raise(KEYBOARD);
        self.follow_keyboard();
    }
    pub(super) fn follow_keyboard(&mut self) {
        let Some(id) = self.keyboard.attached else { return };
        let Some(owner) = self
            .surfaces
            .get(&id)
            .filter(|s| s.layout.visibility == Visibility::Visible && (s.layout.detached || !super::native_host(id)))
        else {
            self.keyboard.attached = None;
            if let Some(s) = self.surfaces.get_mut(&KEYBOARD) {
                s.layout.visibility = Visibility::Minimized;
                s.mailbox.clear_ready();
            }
            self.leave_keyboard();
            return;
        };
        if self.keyboard.manual || self.physical.bound(KEYBOARD) {
            return;
        }
        let Some(ws) = &self.workspace else { return };
        let Some(s) = self.surfaces.get(&KEYBOARD) else { return };
        if s.layout.visibility != Visibility::Visible {
            return;
        }
        let (center, rotation) = super::vr_placement::pose(&owner.layout);
        let parent = aurora_render::SpatialPose {
            position: center,
            rotation,
        };
        let pinned = owner.layout.placement.pinned;
        let t = &ws.toolbar;
        let size = super::spatial::scaled([0.96, 0.54], t.keyboard_scale);
        let target = keyboard_pose(parent, owner.layout.geometry.metres[1], size[1], t.tilt, t.gap, t.closer);
        let s = self.surfaces.get_mut(&KEYBOARD).unwrap();
        s.layout.geometry.metres = size;
        s.layout.placement.pinned = pinned;
        super::spatial::assign(&mut s.layout, target);
        super::spatial::apply(s);
    }
    pub(super) fn toggle_keyboard(&mut self) {
        self.keyboard.attached = None;
        if let Some(s) = self.surfaces.get_mut(&KEYBOARD) {
            if s.layout.visibility == Visibility::Visible {
                s.layout.visibility = Visibility::Minimized;
                s.mailbox.clear_ready();
                self.leave_keyboard();
            } else {
                s.layout.visibility = Visibility::Visible;
                s.next = None;
                self.recover.push(KEYBOARD);
            }
        }
    }
    pub(super) fn leave_keyboard(&mut self) {
        if self.active == KEYBOARD {
            self.active = self.keyboard.owner.take().unwrap_or(MANAGER);
            self.router.set_cursor(None);
        }
    }
    pub(super) fn transfer_pointer(&mut self, window: &Window, to: VrWindowId, pos: Pos2) -> bool {
        if self.mode() != Mode::Interface || !self.keyboard.transfer(self.active, to) {
            self.release(window);
            return false;
        }
        if let Some(old) = self.surfaces.get_mut(&self.active) {
            old.input.egui_input_mut().events.push(Event::PointerGone);
            old.next = None;
        }
        self.active = to;
        self.raise(to);
        let moved = self.router.set_cursor(Some(pos));
        if let Some(target) = self.surfaces.get_mut(&to) {
            target.input.egui_input_mut().events.push(moved);
            target.next = None;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_keyboard_tracks_rotated_parent_and_clears_its_lower_edge() {
        let parent = aurora_render::SpatialPose {
            position: glam::Vec3::new(0.2, 0.1, -1.6),
            rotation: glam::Quat::from_rotation_y(0.65),
        };
        let pose = parent.inverse().compose(keyboard_pose(parent, 0.8, 0.54, 60., 0.055, 0.08));
        let top = pose.position + pose.rotation * glam::Vec3::Y * 0.27;
        assert!(top.x.abs() < 0.001 && (top.y + 0.455).abs() < 0.001);
        assert!(((pose.rotation * glam::Vec3::Z).y - 0.5).abs() < 0.001);
    }
    #[test]
    fn vr_keyboard_staggers_rows_and_emits_once() {
        let mut f = crate::ui::widgets::elide_tests::Frames::new();
        f.screen_size = egui::vec2(880., 380.);
        let mut kb = Keyboard::default();
        let mut events = Vec::new();
        let palette = crate::theme::Theme::default().palette();
        let mut draw = |ui: &mut egui::Ui| kb.draw(ui, &mut events, 1., &palette);
        let keys = f.run(vec![], &mut draw);
        let at = |label: &str| {
            keys.iter()
                .find(|t| t.source == label)
                .unwrap_or_else(|| panic!("{label}"))
                .rect
                .center()
        };
        assert!(at("q").x < at("a").x && at("a").x < at("z").x);
        assert!(at("Backspace").y < at("Tab").y && at("Enter").y < at("Space").y);
        f.click(at("Shift"), &mut draw);
        f.click(at("1"), &mut draw);
        assert_eq!(events, vec![Event::Text("!".into())]);
    }
    #[test]
    fn vr_keyboard_auxiliary_clicks_keep_native_focus() {
        for editor in [WORKSPACE, VrWindowId(7), VrWindowId(8), VrWindowId(10)] {
            let mut kb = Keyboard::default();
            assert!(kb.transfer(editor, MANAGER));
            assert!(kb.transfer(MANAGER, KEYBOARD));
            assert_eq!(kb.owner, Some(editor));
            assert!(kb.transfer(KEYBOARD, editor));
            assert!(kb.owner.is_none());
            assert!(kb.transfer(editor, KEYBOARD));
            assert!(!kb.transfer(KEYBOARD, VrWindowId(9)));
            assert!(kb.owner.is_none());
        }
    }
    #[test]
    fn vr_keyboard_physical_and_virtual_events_share_a_real_text_edit() {
        use crate::ui::widgets::elide_tests::Frames;
        let mut frame = Frames::new();
        let mut kb = Keyboard::default();
        let mut draft = String::new();
        let mut draw = |ui: &mut egui::Ui| {
            ui.text_edit_singleline(&mut draft).request_focus();
        };
        frame.run(vec![], &mut draw);
        kb.shift = true;
        let mut events = vec![Event::Text("real ".into()), kb.text('a'), kb.text('b')];
        kb.caps = true;
        events.push(kb.text('c'));
        events.extend(kb.key(Key::ArrowLeft));
        events.extend(kb.key(Key::Backspace));
        frame.run(events, &mut draw);
        assert_eq!(draft, "real AC");
    }
}
