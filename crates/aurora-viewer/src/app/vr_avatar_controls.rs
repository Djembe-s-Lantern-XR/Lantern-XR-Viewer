//! Avatar camera input lives before world picking and panel auto-capture.
//! Nothing here emulates a desktop click or submits a movement command.
use super::{Mode, State, WindowEvent, icon_texture};
use crate::camera::{
    Camera, ToolMode,
    vr_avatar::{Adjustment, Position},
};
use aurora_i18n::tr;
use glam::Vec2;
use std::f32::consts::{FRAC_PI_2, PI};
use winit::event::{ElementState, MouseButton, MouseScrollDelta};

#[derive(Default)]
pub(super) struct Tools {
    pub(super) open: bool,
    pub(super) dirty: bool,
    shown: Position,
    pending: Option<Adjustment>,
    restored: bool,
    dragging: bool,
}

impl Tools {
    #[cfg(test)]
    pub(super) fn selection(&self) -> Option<f32> {
        self.pending.and_then(|edit| edit.preset)
    }

    pub(super) fn cancel_input(&mut self) {
        self.dragging = false;
        self.pending = None;
    }

    pub(super) fn leave(&mut self) {
        *self = Self {
            dirty: self.dirty,
            ..Self::default()
        };
    }

    pub(super) fn draw(&mut self, ui: &mut egui::Ui) -> Option<&'static str> {
        let mut picked = None;
        let mut edit = Adjustment::default();
        let mut changed = false;
        let w = ((ui.available_width() - 3. * ui.spacing().item_spacing.x) / 4.).max(50.);
        ui.horizontal(|ui| {
            for (label, yaw) in [
                (tr!("controls-view-front"), PI),
                (tr!("controls-view-rear"), 0.),
                (tr!("ui-vr-left"), -FRAC_PI_2),
                (tr!("ui-vr-right"), FRAC_PI_2),
            ] {
                let active = (self.shown.yaw - yaw).cos() > 0.999;
                let button = ui.add_sized([w, 44.], egui::Button::new(label).selected(active));
                #[cfg(test)]
                ui.ctx()
                    .data_mut(|d| d.insert_temp(egui::Id::unique(("avatar-view", label)), button.rect));
                if button.clicked() {
                    edit.preset = Some(yaw);
                    changed = true;
                }
            }
        });
        ui.spacing_mut().slider_width = (ui.available_width() * 0.55).max(95.);
        ui.spacing_mut().interact_size.y = 34.;
        let mut percent = self.shown.distance * 100.;
        if ui
            .add(
                egui::Slider::new(&mut percent, 25.0..=800.)
                    .logarithmic(true)
                    .suffix("%")
                    .text(tr!("common-distance")),
            )
            .changed()
        {
            edit.distance = Some(percent / 100.);
            changed = true;
        }
        let mut height = self.shown.height;
        if ui
            .add(
                egui::Slider::new(&mut height, -2.0..=4.)
                    .suffix(" m")
                    .text(tr!("director-shot-height")),
            )
            .changed()
        {
            edit.height = Some(height);
            changed = true;
        }
        if changed {
            self.pending = Some(edit);
        }
        ui.horizontal_wrapped(|ui| {
            for (label, asset, command) in [
                (tr!("common-back"), "arrow-left", None),
                (tr!("ui-context-reset-camera"), "focus-centered", Some("xr_view_reset")),
                (tr!("ui-vr-cycle"), "camera-filled", Some("xr_camera")),
            ] {
                let button = icon_texture(ui.ctx(), asset).map_or_else(
                    || egui::Button::new(label),
                    |tex| egui::Button::image_and_text(egui::Image::new((tex.id(), egui::Vec2::splat(23.))), label),
                );
                if ui.add(button.min_size(egui::vec2(85., 42.))).clicked() {
                    self.open = false;
                    picked = command;
                }
            }
        });
        picked
    }
}

impl State {
    pub(super) fn camera_available(&self) -> bool {
        !self.editing_physical()
            && !self.apps_owned()
            && !self.owns_popup()
            && self.keyboard.editing.is_none()
            && self.dragging.is_none()
            && !self.router.pointer_captured()
            && !self.spatial.busy()
    }

    pub(in crate::app) fn avatar_mouse(&mut self, event: &WindowEvent, ready: bool) -> bool {
        if !ready || !self.camera_available() {
            self.avatar_tools.dragging = false;
            return false;
        }
        match event {
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Released,
                ..
            } => std::mem::take(&mut self.avatar_tools.dragging),
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Pressed,
                ..
            } if self.modifiers.alt => {
                self.avatar_tools.dragging = true;
                true
            }
            WindowEvent::MouseWheel { delta, .. }
                if self.avatar_tools.dragging
                    || self.modifiers.alt
                    || (!self.modifiers.ctrl
                        && !self.modifiers.shift
                        && (self.spatial.hidden
                            || self.spatial.manual_navigation
                            || self.hover().is_none() && (self.mode() == Mode::Navigation || self.native_workspace))) =>
            {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 60.,
                };
                self.avatar_tools.pending.get_or_insert_default().zoom += Adjustment::wheel(steps).zoom;
                true
            }
            _ => false,
        }
    }

    pub(in crate::app) fn avatar_drag(&mut self, delta: Vec2, width: f32, distance: f32) -> bool {
        if !self.avatar_tools.dragging {
            return false;
        }
        if self.camera_available() && delta.is_finite() {
            let mode = ToolMode::from_mods(self.modifiers.ctrl, self.modifiers.shift);
            let edit = Adjustment::drag(mode, delta, width, distance);
            let pending = self.avatar_tools.pending.get_or_insert_default();
            pending.yaw += edit.yaw;
            pending.pan += edit.pan;
            pending.zoom += edit.zoom;
        }
        true
    }

    pub(in crate::app) fn clear_avatar_position(&mut self) {
        self.avatar_tools.pending = None;
        self.avatar_tools.shown = Position::default();
        if let Some(ws) = &mut self.workspace
            && ws.avatar_camera.take().is_some()
        {
            self.avatar_tools.dirty = true;
        }
    }

    pub(in crate::app) fn avatar_frame(
        &mut self,
        camera: &mut Camera,
        dt: f32,
        rig: f32,
        agent: &mut crate::agent::AgentState,
        settings: &crate::camera::CameraSettings,
    ) {
        let stick = if self.camera_available() {
            self.spatial.camera_delta(dt)
        } else {
            Vec2::ZERO
        };
        let state = &mut self.avatar_tools;
        let mut edit = state.pending.take();
        if stick != Vec2::ZERO {
            let motion = edit.get_or_insert_default();
            motion.yaw += stick.x;
            motion.pan.y += stick.y;
        }
        let Some(ws) = &mut self.workspace else {
            if let Some(edit) = edit {
                camera.adjust_avatar(edit, rig, agent, settings, self.spatial.config.camera_ms * 0.001);
            }
            return;
        };
        let cfg = &ws.toolbar.controller;
        if !state.restored {
            state.restored = true;
            if cfg.remember_camera
                && let Some(saved) = ws.avatar_camera
            {
                camera.adjust_avatar(
                    Adjustment {
                        preset: Some(saved.yaw),
                        height: Some(saved.height),
                        distance: Some(saved.distance),
                        pan: Vec2::X * saved.side,
                        ..Adjustment::default()
                    },
                    rig,
                    agent,
                    settings,
                    0.,
                );
            }
        }
        if let Some(edit) = edit {
            camera.adjust_avatar(edit, rig, agent, settings, cfg.camera_ms * 0.001);
        }
        let current = camera.avatar_position();
        state.shown = current.unwrap_or_default();
        let saved = if cfg.remember_camera { current.or(ws.avatar_camera) } else { None };
        if ws.avatar_camera != saved {
            ws.avatar_camera = saved;
            state.dirty = true;
        }
    }
}
