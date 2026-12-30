//! Edit a draft in a separate host. Events over the inspector never
//! become clicks in a captured program or HUD underneath it.
use super::{State, Visibility, VrWindowId, Window, default_layout, reflow_host, spatial};
use aurora_i18n::tr;

pub(super) const GEAR: VrWindowId = VrWindowId(18);
pub(super) struct Draft {
    id: VrWindowId,
    metres: [f32; 2],
    scale: f32,
    opacity: f32,
    title_alpha: f32,
    desk: bool,
    can_bind: bool,
    over: bool,
    pinned: bool,
    undo: bool,
    label: String,
    #[cfg(windows)]
    app: Option<(super::apps::Settings, &'static str)>,
}
#[derive(Clone, Copy)]
pub(super) enum Edit {
    Apply,
    Reset,
    Undo,
    Temporary,
    Keep,
    Home,
}

impl Draft {
    #[cfg(all(test, windows))]
    pub(super) fn sample() -> Self {
        Self {
            id: VrWindowId(20),
            label: "Demo".into(),
            metres: [1.04, 0.78],
            scale: 1.,
            opacity: 1.,
            title_alpha: 1.,
            desk: false,
            can_bind: false,
            over: true,
            pinned: true,
            undo: false,
            app: Some((super::apps::Settings::new(1), "WGC · CPU")),
        }
    }
    pub(super) fn draw(&mut self, ui: &mut egui::Ui, p: &crate::theme::Palette, action: &mut Option<Edit>) {
        ui.heading(&self.label);
        ui.horizontal_wrapped(|ui| {
            if crate::ui::widgets::action_button(
                ui,
                p,
                "check",
                tr!("common-apply"),
                crate::ui::widgets::ActionKind::Primary,
                egui::vec2(104., 32.),
            )
            .clicked()
            {
                *action = Some(Edit::Apply)
            }
            if ui.button(tr!("ui-xr-bring")).clicked() {
                *action = Some(Edit::Temporary)
            }
            if self.undo && ui.button(tr!("lx-save-here")).clicked() {
                *action = Some(Edit::Keep)
            }
            if ui.button(tr!("common-reset")).clicked() {
                *action = Some(Edit::Reset)
            }
            if self.undo && ui.button(tr!("lx-return-position")).clicked() {
                *action = Some(Edit::Undo)
            }
            if ui.button(tr!("ui-vr-defaults")).clicked() {
                let layout = default_layout(self.id, [0.; 2]);
                self.metres = layout.geometry.metres;
                self.scale = layout.geometry.text_scale;
                self.pinned = true;
                self.opacity = 1.;
                self.title_alpha = 1.;
                #[cfg(windows)]
                if let Some((s, _)) = &mut self.app {
                    *s = s.defaults()
                }
            }
        });
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading(tr!("ui-xr-placement"));
            ui.checkbox(&mut self.over, tr!("lx-over-portals"));
            ui.add_enabled(self.can_bind || self.desk, egui::Checkbox::new(&mut self.desk, tr!("lx-bind")));
            if self.desk {
                self.pinned = true;
            } else {
                ui.checkbox(&mut self.pinned, tr!("ui-vr-pin"));
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Slider::new(&mut self.metres[0], 0.3..=4.).text(tr!("ui-xr-width")));
                ui.add(egui::Slider::new(&mut self.metres[1], 0.16..=3.).text(tr!("ui-xr-height")));
            });
            ui.separator();
            ui.heading(tr!("ui-xr-appearance"));
            if reflow_host(self.id) {
                ui.add(egui::Slider::new(&mut self.scale, 0.75..=2.).text(tr!("ui-xr-scale")));
            }
            if reflow_host(self.id) {
                ui.add(egui::Slider::new(&mut self.opacity, 0.0..=1.).text(tr!("lx-bg")));
                ui.add(egui::Slider::new(&mut self.title_alpha, 0.0..=1.).text(tr!("lx-title")));
            } else {
                ui.add(egui::Slider::new(&mut self.opacity, 0.2..=1.).text(tr!("lx-overall")));
            }
            #[cfg(windows)]
            if let Some((s, backend)) = &mut self.app {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.heading(tr!("ui-xr-capture"));
                    ui.label(*backend);
                    if ui.button(tr!("ui-xr-return")).clicked() {
                        *action = Some(Edit::Home)
                    }
                });
                s.draw(ui);
                ui.separator();
                ui.heading(tr!("ui-xr-interaction"));
                ui.label(tr!("ui-xr-desktop-help"));
                ui.collapsing(tr!("ui-xr-diagnostics"), |ui| {
                    ui.monospace(format!("{} · {:?} px", backend, s.resolution()));
                });
            }
        });
    }
}
impl State {
    pub(super) fn edit_surface(&mut self, window: &Window, id: VrWindowId) {
        let Some(s) = self.surfaces.get(&id) else { return };
        let mut label = s.caption.clone().unwrap_or_else(|| super::title(id).to_owned());
        if super::dashboard::panel(id) {
            label = self.status.hud.title(id).to_owned();
        }
        #[cfg(windows)]
        if super::app_panel(id) {
            label = self.apps.label(id);
        }
        self.gear = Some(Draft {
            id,
            label,
            metres: s.layout.geometry.metres,
            scale: s.layout.geometry.text_scale,
            opacity: s.layout.opacity,
            title_alpha: s.layout.title_alpha,
            desk: self.physical.bound(id),
            can_bind: self.physical.can_bind(),
            over: !s.layout.behind,
            pinned: s.layout.placement.pinned,
            undo: s.previous_pose.is_some() || s.temporary.is_some(),
            #[cfg(windows)]
            app: self.apps.settings(id),
        });
        self.ensure_surface(window, GEAR);
        let inspector = self.surfaces.get_mut(&GEAR).unwrap();
        inspector.layout.visibility = Visibility::Visible;
        inspector.next = None;
        inspector.arriving = true;
        self.raise(GEAR);
    }
    pub(super) fn finish_edit(&mut self, window: &Window, edit: Edit) {
        let Some(draft) = self.gear.take() else { return };
        let id = draft.id;
        if matches!(edit, Edit::Apply) && draft.desk != self.physical.bound(id) {
            self.set_desk(id, draft.desk)
        }
        if let Some(s) = self.surfaces.get_mut(&id) {
            match edit {
                Edit::Temporary => {
                    s.temporary.get_or_insert_with(|| s.layout.clone());
                    self.recenter(id);
                }
                Edit::Keep => {
                    s.temporary = None;
                    s.previous_pose = None;
                }
                Edit::Reset => {
                    s.temporary = None;
                    self.recenter(id)
                }
                Edit::Undo => {
                    if let Some(layout) = s.temporary.take() {
                        s.layout = layout;
                        s.layout.visibility = Visibility::Visible;
                        s.previous_pose = None;
                        s.arriving = false;
                        spatial::apply(s);
                    } else if let Some((position, placement)) = s.previous_pose.take() {
                        s.layout.position = position;
                        s.layout.placement = placement;
                        s.arriving = false;
                        spatial::apply(s);
                    }
                }
                Edit::Home => {
                    #[cfg(windows)]
                    self.apps.return_control();
                }
                Edit::Apply => {
                    s.layout.geometry.metres = draft.metres;
                    s.layout.geometry.text_scale = draft.scale;
                    s.layout.behind = !draft.over;
                    s.layout.opacity = draft.opacity;
                    s.layout.title_alpha = draft.title_alpha;
                    if draft.opacity < 1. {
                        s.mailbox.enable_alpha()
                    }
                    if s.layout.placement.pinned != draft.pinned {
                        s.layout.world = None;
                        spatial::toggle_pin(s, self.spatial.head)
                    }
                    spatial::apply(s);
                    s.last_shapes = None;
                    s.next = None;
                    #[cfg(windows)]
                    if let Some((settings, _)) = draft.app
                        && self.apps.settings(id).is_some_and(|(old, _)| old != settings)
                    {
                        self.app_action(window, super::apps::Action::Change(id, settings));
                    }
                }
            }
        }
        if let Some(s) = self.surfaces.get_mut(&GEAR) {
            s.layout.visibility = Visibility::Closed;
            s.mailbox.clear_ready();
        }
        self.release(window);
        self.raise(id);
        self.active = id;
    }
}
