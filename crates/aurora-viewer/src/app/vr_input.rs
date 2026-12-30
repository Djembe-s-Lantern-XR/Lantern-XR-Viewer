use std::collections::HashSet;

use egui::{Event, Modifiers, PointerButton, Pos2, Rect};
use winit::{
    event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{KeyCode, PhysicalKey},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Mode {
    #[default]
    Navigation,
    Interface,
}

/// Owns native input until release, including buttons or keys held across a mode change.
/// A surface supplies its logical rectangle and consumes egui events.
pub(super) struct Router {
    mode: Mode,
    cursor: Option<Pos2>,
    keys: HashSet<PhysicalKey>,
    blocked_keys: HashSet<PhysicalKey>,
    buttons: HashSet<MouseButton>,
    // Consume the up from a cancelled drag without holding off XR hands.
    cancelled: HashSet<MouseButton>,
    toggle: KeyCode,
}

impl Default for Router {
    fn default() -> Self {
        Self::new(KeyCode::F8)
    }
}

impl Router {
    pub(super) fn new(toggle: KeyCode) -> Self {
        Self {
            mode: Mode::Navigation,
            cursor: None,
            keys: HashSet::new(),
            blocked_keys: HashSet::new(),
            buttons: HashSet::new(),
            cancelled: HashSet::new(),
            toggle,
        }
    }

    pub(super) fn configure() -> Self {
        let code = match std::env::var("AURORA_VR_INTERFACE_KEY").as_deref() {
            Ok("F6") => KeyCode::F6,
            Ok("F7") => KeyCode::F7,
            Ok("F9") => KeyCode::F9,
            Ok("F10") => KeyCode::F10,
            Ok("F11") => KeyCode::F11,
            Ok("F12") => KeyCode::F12,
            _ => KeyCode::F8,
        };
        Self::new(code)
    }

    pub(super) fn mode(&self) -> Mode {
        self.mode
    }

    pub(super) fn cursor(&self) -> Option<Pos2> {
        self.cursor.filter(|_| self.mode == Mode::Interface)
    }

    pub(super) fn begin(&mut self, rect: Rect) -> Event {
        self.blocked_keys.extend(self.keys.drain());
        self.mode = Mode::Interface;
        let cursor = self.cursor.get_or_insert(rect.center());
        *cursor = rect.clamp(*cursor);
        Event::PointerMoved(*cursor)
    }

    pub(super) fn end(&mut self) {
        self.cancelled.extend(self.buttons.drain());
        if self.mode == Mode::Interface {
            self.blocked_keys.extend(self.keys.drain());
            self.mode = Mode::Navigation;
        }
    }

    pub(super) fn cancel_pointer(&self, events: &mut Vec<Event>) {
        let outside = egui::pos2(-100.0, -100.0);
        events.push(Event::PointerMoved(outside));
        for button in [PointerButton::Primary, PointerButton::Secondary, PointerButton::Middle] {
            events.push(Event::PointerButton {
                pos: outside,
                button,
                pressed: false,
                modifiers: Modifiers::NONE,
            });
        }
        events.extend([Event::PointerGone, Event::WindowFocused(false)]);
    }

    pub(super) fn lost_desktop_focus(&mut self) {
        self.end();
        self.keys.clear();
        self.blocked_keys.clear();
        self.cancelled.clear();
    }

    pub(super) fn toggle(&mut self, key: &KeyEvent) -> bool {
        if key.physical_key != PhysicalKey::Code(self.toggle) || key.state != ElementState::Pressed || key.repeat {
            return false;
        }
        self.blocked_keys.insert(key.physical_key);
        true
    }

    /// Returns whether to claim the event and whether to give it to egui.
    pub(super) fn key(&mut self, key: PhysicalKey, state: ElementState, repeat: bool) -> (bool, bool) {
        let interface = self.mode == Mode::Interface;
        if state == ElementState::Released {
            self.keys.remove(&key);
            return if self.blocked_keys.remove(&key) {
                (true, false)
            } else {
                (interface, interface)
            };
        }
        if repeat && self.blocked_keys.contains(&key) {
            return (true, false);
        }
        if !repeat {
            self.blocked_keys.remove(&key);
            self.keys.insert(key);
        }
        (interface, interface)
    }

    pub(super) fn set_cursor(&mut self, position: Option<Pos2>) -> Event {
        self.cursor = position;
        position.map_or(Event::PointerGone, Event::PointerMoved)
    }

    pub(super) fn capture_press(&mut self, button: MouseButton) {
        self.cancelled.remove(&button);
        self.buttons.insert(button);
    }

    pub(super) fn left_captured(&self) -> bool {
        self.buttons.contains(&MouseButton::Left)
    }
    pub(super) fn cancelled_release(&mut self, event: &WindowEvent) -> bool {
        matches!(event, WindowEvent::MouseInput { state: ElementState::Released, button, .. } if self.cancelled.remove(button))
    }

    pub(super) fn pointer_captured(&self) -> bool {
        !self.buttons.is_empty()
    }

    pub(super) fn motion(&mut self, rect: Rect, delta: (f64, f64), projected: Option<Pos2>) -> Option<Event> {
        if self.mode != Mode::Interface {
            return None;
        }
        let cursor = self.cursor.get_or_insert(rect.center());
        *cursor = rect.clamp(projected.unwrap_or_else(|| *cursor + egui::vec2(delta.0 as f32 * 0.65, delta.1 as f32 * 0.65)));
        Some(Event::PointerMoved(*cursor))
    }

    pub(super) fn mouse(&mut self, event: &WindowEvent, modifiers: Modifiers) -> (bool, Option<Event>) {
        if let WindowEvent::MouseInput { state, button, .. } = event {
            let pressed = *state == ElementState::Pressed;
            if self.cancelled.remove(button) && !pressed {
                return (true, None);
            }
            let Some(pos) = self.cursor() else {
                let swallow = !pressed && self.buttons.remove(button);
                if pressed && self.mode == Mode::Interface {
                    self.buttons.insert(*button);
                } else if pressed {
                    self.buttons.remove(button);
                }
                return (swallow || self.mode == Mode::Interface, None);
            };
            let matched = if pressed {
                self.buttons.insert(*button)
            } else {
                self.buttons.remove(button)
            };
            let button = match button {
                MouseButton::Left => Some(PointerButton::Primary),
                MouseButton::Right => Some(PointerButton::Secondary),
                MouseButton::Middle => Some(PointerButton::Middle),
                _ => None,
            };
            return (
                true,
                button.filter(|_| matched).map(|button| Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                }),
            );
        }
        if self.mode != Mode::Interface {
            return (false, None);
        }
        match event {
            WindowEvent::CursorMoved { .. } | WindowEvent::CursorEntered { .. } | WindowEvent::CursorLeft { .. } => (true, None),
            WindowEvent::MouseWheel { delta, .. } => {
                let (unit, delta) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (egui::MouseWheelUnit::Line, egui::vec2(*x, *y)),
                    MouseScrollDelta::PixelDelta(p) => (egui::MouseWheelUnit::Point, egui::vec2(p.x as f32, p.y as f32)),
                };
                (
                    true,
                    Some(Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                    }),
                )
            }
            _ => (false, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vr_input_capture_keeps_release_and_repeats_out_of_navigation() {
        let mut router = Router::default();
        let rect = Rect::from_min_max(Pos2::ZERO, egui::pos2(640.0, 320.0));
        let w = PhysicalKey::Code(KeyCode::KeyW);
        assert_eq!(router.key(w, ElementState::Pressed, false), (false, false));
        router.begin(rect);
        assert_eq!(router.key(w, ElementState::Pressed, true), (true, false));
        assert_eq!(router.key(w, ElementState::Released, false), (true, false));
        assert_eq!(router.key(w, ElementState::Pressed, false), (true, true));
        assert!(matches!(router.motion(rect, (10000.0, -10000.0),None), Some(Event::PointerMoved(p)) if p == egui::pos2(640.0, 0.0)));
        router.end();
        assert!(router.motion(rect, (1.0, 1.0), None).is_none());
        assert_eq!(router.key(w, ElementState::Pressed, true), (true, false));
        assert_eq!(router.key(w, ElementState::Released, false), (true, false));
        assert_eq!(router.key(w, ElementState::Pressed, false), (false, false));
        router.begin(rect);
        router.key(w, ElementState::Pressed, false);
        router.lost_desktop_focus();
        assert_eq!(router.mode(), Mode::Navigation);
        assert_eq!(router.key(w, ElementState::Pressed, false), (false, false));
    }

    #[test]
    fn vr_input_mouse_release_cannot_fall_through_to_world_picking() {
        let mut router = Router::default();
        let rect = Rect::from_min_max(Pos2::ZERO, egui::pos2(640.0, 320.0));
        let button = |state| WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        };
        router.begin(rect);
        assert!(matches!(
            router.mouse(&button(ElementState::Pressed), Modifiers::NONE),
            (true, Some(Event::PointerButton { pos, pressed: true, .. })) if pos == rect.center()
        ));
        let mut cancelled = Vec::new();
        router.cancel_pointer(&mut cancelled);
        assert!(cancelled.iter().any(|event| matches!(
            event,
            Event::PointerButton {
                button: PointerButton::Primary,
                pressed: false,
                ..
            }
        )));
        router.end();
        assert!(!router.pointer_captured());
        assert_eq!(router.mouse(&button(ElementState::Released), Modifiers::NONE), (true, None));
        assert_eq!(router.mouse(&button(ElementState::Pressed), Modifiers::NONE), (false, None));
        for _ in 0..3 {
            router.begin(rect);
            assert_eq!(router.mode(), Mode::Interface);
            router.lost_desktop_focus();
            assert_eq!(router.mode(), Mode::Navigation);
        }
    }
    #[test]
    fn vr_input_keyboard_travel_and_recovery_cannot_latch_a_cancelled_mouse_drag() {
        let mut router = Router::default();
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(640., 320.));
        for key in [
            KeyCode::KeyW,
            KeyCode::KeyA,
            KeyCode::KeyS,
            KeyCode::KeyD,
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
        ] {
            router.begin(rect);
            router.capture_press(MouseButton::Left);
            router.end();
            for state in [ElementState::Pressed, ElementState::Released] {
                assert_eq!(router.key(PhysicalKey::Code(key), state, false), (false, false));
                assert!(!router.pointer_captured());
            }
            router.begin(rect);
            let click = |state| WindowEvent::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state,
                button: MouseButton::Left,
            };
            assert_eq!(router.mouse(&click(ElementState::Released), Modifiers::NONE), (true, None));
            assert!(!router.left_captured());
            assert!(router.mouse(&click(ElementState::Pressed), Modifiers::NONE).1.is_some());
            router.end();
            router.begin(rect);
            // The lost release might never come. A new press is still valid.
            assert!(router.mouse(&click(ElementState::Pressed), Modifiers::NONE).1.is_some());
            router.end();
        }
    }

    #[test]
    fn vr_input_secondary_uses_projected_drag_position_and_releases_once() {
        let mut router = Router::default();
        let rect = Rect::from_min_max(Pos2::ZERO, egui::pos2(725., 500.));
        router.begin(rect);
        let click = |button, state| WindowEvent::MouseInput {
            device_id: winit::event::DeviceId::dummy(),
            state,
            button,
        };
        let send = |r: &mut Router, b, s| r.mouse(&click(b, s), Modifiers::NONE);
        send(&mut router, MouseButton::Left, ElementState::Pressed);
        let to = egui::pos2(611.3, 408.2);
        assert_eq!(router.motion(rect, (4., 7.), Some(to)), Some(Event::PointerMoved(to)));
        send(&mut router, MouseButton::Left, ElementState::Released);
        for state in [ElementState::Pressed, ElementState::Released] {
            let (consumed, event) = send(&mut router, MouseButton::Right, state);
            assert!(consumed);
            assert!(
                matches!(event,Some(Event::PointerButton{pos,button:PointerButton::Secondary,pressed,..}) if pos==to && pressed==state.is_pressed())
            );
            assert_eq!(router.pointer_captured(), state.is_pressed());
        }
        assert_eq!(send(&mut router, MouseButton::Right, ElementState::Released), (true, None));
    }
}
