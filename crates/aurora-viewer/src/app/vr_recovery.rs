//! Explicit recovery leaves the last saved transform available for Undo.
use super::*;
use aurora_i18n::tr;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Clone, Copy)]
pub(super) enum Task {
    Recover,
    Gather,
    ReturnAll,
    Restore(VrWindowId),
    Keep(VrWindowId),
    Bring(VrWindowId),
    Pin(VrWindowId),
    Lock(VrWindowId),
    Reset(VrWindowId),
    Close(VrWindowId),
    Visibility(VrWindowId, bool),
}
pub(super) struct Row {
    id: VrWindowId,
    name: String,
    state: Visibility,
    reason: &'static str,
    missing: bool,
    fixed: bool,
    locked: bool,
    pinned: bool,
    host: VrWindowId,
    detail: String,
    temporary: bool,
}
fn reason(state: u32, ready: bool, in_view: bool) -> &'static str {
    match (ready, state) {
        (true, _) if !in_view => tr!("ui-xr-outside"),
        (true, _) => "",
        (_, 2) => tr!("ui-xr-suspended"),
        (_, 3) => tr!("ui-xr-tracking"),
        _ => tr!("ui-xr-retry"),
    }
}
impl State {
    pub(super) fn recovery_rows(&self) -> Vec<Row> {
        self.surfaces
            .iter()
            .filter(|(id, _)| !matches!(**id, MANAGER | POPUP | GEAR | RESCUE | SIGNOUT))
            .map(|(&id, s)| {
                let host = if native_host(id) && !s.layout.detached { WORKSPACE } else { id };
                let panel = self.surfaces.get(&host).unwrap_or(s);
                let m = &panel.mailbox;
                let ready = m.ready();
                let pose = m.view_pose().is_some();
                let stat = &m.capture_stats;
                let state = stat.state.load(Relaxed);
                let mut name = s.caption.clone().unwrap_or_else(|| title(id).to_owned());
                if dashboard::panel(id) {
                    name = self.status.hud.title(id).to_owned();
                }
                #[cfg(windows)]
                if app_panel(id) {
                    name = self.apps.label(id);
                }
                let requested = s.layout.visibility == Visibility::Visible && panel.layout.visibility == Visibility::Visible;
                let disconnected = {
                    #[cfg(windows)]
                    {
                        app_panel(id) && self.apps.paused(id)
                    }
                    #[cfg(not(windows))]
                    {
                        false
                    }
                };
                let detail = format!(
                    "#{} {:?} · rendered {} · XR {} · pose {} · tracking {} · host #{}",
                    id.0,
                    s.layout.visibility,
                    stat.painted.load(Relaxed),
                    state,
                    pose,
                    aurora_render::xr_metrics::TRACKED.load(Relaxed),
                    host.0
                );
                Row {
                    id,
                    name,
                    state: s.layout.visibility,
                    host,
                    fixed: self.fixed(host),
                    locked: panel.layout.world.is_some(),
                    pinned: panel.layout.placement.pinned,
                    detail,
                    temporary: s.temporary.is_some(),
                    reason: if s.layout.visibility == Visibility::Closed {
                        tr!("lx-state-closed")
                    } else if s.layout.visibility == Visibility::Minimized {
                        tr!("lx-state-min")
                    } else if self.spatial.hidden || !requested {
                        tr!("lx-state-hidden")
                    } else if disconnected {
                        tr!("lx-state-paused")
                    } else {
                        let why = reason(state, ready && pose, self.window_in_view(host));
                        if why.is_empty() { tr!("lx-state-shown") } else { why }
                    },
                    missing: requested && (!ready || !pose),
                }
            })
            .collect()
    }
    pub(super) fn recover_task(&mut self, window: &Window, task: Task, rows: &[Row]) {
        use Task::*;
        match task {
            Gather => {
                for row in rows.iter().filter(|row| {
                    row.state == super::Visibility::Visible && row.id == row.host && !matches!(row.id, MORE | KEYBOARD | WORKSPACE)
                }) {
                    self.bring_here(row.id);
                    if let Some(s) = self.surfaces.get_mut(&row.id) {
                        s.arriving = true;
                    }
                }
            }
            ReturnAll => {
                for row in rows.iter().filter(|row| row.temporary) {
                    self.recover_task(window, Restore(row.id), &[]);
                }
            }
            Restore(id) | Keep(id) => {
                if let Some(s) = self.surfaces.get_mut(&id)
                    && let Some(prev) = s.temporary.take()
                {
                    if matches!(task, Restore(_)) {
                        s.layout = prev;
                        s.layout.visibility = super::Visibility::Visible;
                        s.arriving = false;
                        spatial::apply(s);
                    }
                    s.next = None;
                }
            }
            Recover => {
                for r in rows.iter().filter(|r| r.missing && r.id == r.host) {
                    self.bring_here(r.id);
                }
            }
            Bring(id) => {
                if id == APPS {
                    #[cfg(windows)]
                    self.open_apps(window);
                }
                if !native_host(id) && !app_panel(id) && !dashboard::panel(id) {
                    self.ensure_surface(window, id);
                }
                self.summon_one(id);
            }
            Pin(id) => {
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.temporary = None;
                    spatial::cycle(s, self.spatial.head, self.spatial.scene.sample);
                    s.next = None;
                }
            }
            Lock(id) => {
                if let Some(ws) = &mut self.workspace {
                    if !ws.toolbar.fixed.remove(&id.0) {
                        ws.toolbar.fixed.insert(id.0);
                    }
                    if ws.write(&Self::workspace_path()).is_err() {
                        log::warn!("XR lock settings unavailable");
                    }
                }
            }
            Reset(id) => {
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.temporary = None;
                }
                self.recenter(id);
                self.raise(id);
            }
            Visibility(id, true) => {
                if native_host(id) {
                    self.show_native(id);
                }
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.layout.visibility = super::Visibility::Visible;
                    s.next = None;
                }
                self.raise(id);
            }
            Close(id) | Visibility(id, false) => {
                let close = matches!(task, Close(_));
                #[cfg(windows)]
                if app_panel(id) {
                    self.app_action(window, if close { apps::Action::Close(id) } else { apps::Action::Hide(id) });
                    return;
                }
                if close
                    && dashboard::panel(id)
                    && let Some(k) = self.status.hud.key(id)
                {
                    self.hud_action(window, dashboard::Action::Close(k));
                    return;
                }
                if let Some(s) = self.surfaces.get_mut(&id) {
                    if let Some(saved) = s.temporary.take() {
                        s.layout = saved;
                        spatial::apply(s);
                    }
                    s.layout.visibility = if close {
                        super::Visibility::Closed
                    } else {
                        super::Visibility::Minimized
                    };
                    s.mailbox.clear_ready();
                }
                if native_host(id) {
                    self.native_changes.insert(id, false);
                }
                if self.active == id || self.keyboard.owner == Some(id) {
                    self.release(window);
                }
            }
        }
    }
}
pub(super) fn draw(ui: &mut egui::Ui, rows: &[Row], out: &mut Option<Task>) {
    if ui.button(tr!("ui-xr-recover")).clicked() {
        *out = Some(Task::Recover);
    }
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr!("lx-gather")).clicked() {
            *out = Some(Task::Gather);
        }
        if rows.iter().any(|r| r.temporary) && ui.button(tr!("lx-return-all")).clicked() {
            *out = Some(Task::ReturnAll);
        }
    });
    ui.collapsing(tr!("ui-xr-windows"), |ui| {
        for r in rows {
            ui.push_id(r.id.0, |ui| {
                ui.strong(&r.name).on_hover_text(&r.detail);
                ui.horizontal_wrapped(|ui| {
                    if r.temporary {
                        if ui.button(tr!("lx-return-position")).clicked() {
                            *out = Some(Task::Restore(r.id));
                        }
                        if ui.button(tr!("lx-save-here")).clicked() {
                            *out = Some(Task::Keep(r.id));
                        }
                    }
                    let shown = r.state == Visibility::Visible;
                    for (label, task) in [
                        (
                            if shown { tr!("ui-vr-hide") } else { tr!("ui-vr-show") },
                            Task::Visibility(r.id, !shown),
                        ),
                        (tr!("ui-xr-bring"), Task::Bring(r.id)),
                        (
                            if r.fixed { tr!("lx-rescue-unlock") } else { tr!("lx-rescue-lock") },
                            Task::Lock(r.host),
                        ),
                        (tr!("common-reset"), Task::Reset(r.host)),
                        (
                            if r.locked {
                                tr!("ui-vr-unpin")
                            } else if r.pinned {
                                tr!("lx-world-lock")
                            } else {
                                tr!("ui-vr-pin")
                            },
                            Task::Pin(r.host),
                        ),
                        (tr!("common-close"), Task::Close(r.id)),
                    ] {
                        if ui.button(label).clicked() {
                            *out = Some(task);
                        }
                    }
                    if !r.reason.is_empty() {
                        ui.label(r.reason);
                    }
                });
                ui.separator();
            });
        }
    });
}
pub(super) fn button_owner(id: &str) -> Option<VrWindowId> {
    match id {
        "xr_build" => Some(super::hosts::build_id()),
        "xr_appearance" => Some(super::hosts::appearance_id()),
        "radar" => Some(VrWindowId(9)),
        "xr_quick" => Some(VrWindowId(10)),
        "xr_layouts" => Some(LAYOUTS),
        "xr_teleport" => Some(TELEPORT),
        "xr_physical" => Some(PHYSICAL),
        "xr_keyboard" => Some(KEYBOARD),
        "xr_prompts" => Some(PROMPTS),
        "xr_more" => Some(MORE),
        "xr_apps" => Some(APPS),
        "xr_hud" => Some(DASH),
        "xr_selector" => Some(SELECTOR),
        "xr_performance" => Some(PERF),
        "xr_workspace" => Some(WORKSPACE),
        _ => native_command(id),
    }
}
pub(super) fn reset_hold(ctx: &egui::Context, r: &egui::Response, pick: &mut Option<&'static str>) -> bool {
    let key = r.id.with("view-reset");
    let down = r.is_pointer_button_down_on();
    let now = Instant::now();
    ctx.data_mut(|d| {
        let (start, fired) = d.get_temp::<(Instant, bool)>(key).unwrap_or((now, false));
        if !down {
            d.remove::<(Instant, bool)>(key);
            return fired;
        }
        let fire = now.duration_since(start) >= Duration::from_millis(700);
        if fire && !fired {
            *pick = Some("xr_view_reset");
        }
        d.insert_temp(key, (start, fire || fired));
        fire || fired
    })
}
pub(super) fn hold(ctx: &egui::Context, r: &egui::Response, id: VrWindowId, seconds: f32) -> bool {
    let key = r.id.with("summon");
    if r.is_pointer_button_down_on() {
        ctx.request_repaint();
        let progress = ctx
            .data(|d| d.get_temp::<(Instant, bool)>(key))
            .map_or(0., |(start, _)| start.elapsed().as_secs_f32() / seconds.clamp(0.5, 3.));
        let rect = r.rect.shrink(4.);
        let a = rect.left_bottom();
        ctx.layer_painter(r.layer_id).line_segment(
            [a, a + egui::vec2(rect.width() * progress.min(1.), 0.)],
            egui::Stroke::new(4., ctx.global_style().visuals.selection.stroke.color),
        );
    }
    let down = r.is_pointer_button_down_on();
    let now = Instant::now();
    ctx.data_mut(|d| {
        let (start, fired) = d.get_temp::<(Instant, bool)>(key).unwrap_or((now, false));
        if !down {
            d.remove::<(Instant, bool)>(key);
            return fired;
        }
        let fire = now.duration_since(start).as_secs_f32() >= seconds.clamp(0.5, 3.);
        if fire && !fired {
            d.insert_temp(egui::Id::unique("xr-bring"), id.0);
        }
        d.insert_temp(key, (start, fire || fired));
        fire || fired
    })
}
// Recovery is transient. Reserve a system layer even when an application
// owns the desktop or the rest of the interface is hidden.
pub(super) fn rescue_menu(ui: &mut egui::Ui) -> Option<&'static str> {
    let mut picked = None;
    ui.spacing_mut().interact_size.y = 42.;
    ui.heading(tr!("lx-rescue"));
    let commands = [
        ("restore-wrist", tr!("lx-rescue-wrist")),
        ("xr_quick", tr!("lx-rescue-prefs")),
        ("show-all", tr!("lx-rescue-all")),
        ("gather", tr!("lx-rescue-gather")),
        ("return", tr!("lx-rescue-return")),
        ("focus", tr!("lx-recover-key")),
        ("xr_inputs", tr!("lx-recover")),
        ("reset-wrist", tr!("lx-rescue-reset")),
        ("show-notices", tr!("lx-rescue-notes")),
        ("xr_exit", tr!("lx-rescue-exit")),
        ("cancel", tr!("common-cancel")),
    ];
    let width = (ui.available_width() - 16.) * 0.5;
    for pair in commands.chunks(2) {
        ui.horizontal(|ui| {
            for &(cmd, label) in pair {
                if ui.add_sized([width, 54.], egui::Button::new(label)).clicked() {
                    picked = Some(cmd)
                }
            }
        });
    }
    picked
}
impl State {
    pub(in crate::app) fn emergency(&mut self, w: &Window) {
        if !self.native_workspace {
            return;
        }
        self.cancel_physical();
        self.physical_command(w, "xr_inputs");
        self.ensure_surface(w, RESCUE);
        if let Some(s) = self.surfaces.get_mut(&RESCUE) {
            s.layout = default_layout(RESCUE, [0., 0.]);
            s.layout.visibility = Visibility::Visible;
            s.layout.position = [0., s.layout.geometry.drop - 0.06];
            s.arriving = false;
            spatial::apply(s);
            s.next = None;
        }
        self.activate_native(w, RESCUE);
        log::info!("XR emergency recovery menu");
    }
    pub(super) fn rescue_command(&mut self, w: &Window, cmd: &'static str) {
        if cmd == "cancel" {
            self.release(w);
            return;
        }
        self.spatial.hidden = false;
        match cmd {
            "restore-wrist" | "reset-wrist" => {
                self.ensure_surface(w, MANAGER);
                if let Some(ws) = &mut self.workspace {
                    if cmd == "reset-wrist" {
                        ws.toolbar.wrist = Default::default();
                    }
                    ws.toolbar.wrist.anchor = if ws.toolbar.controller.move_hand == 1 {
                        wrist::Anchor::Right
                    } else {
                        wrist::Anchor::Left
                    };
                    if let Some(s) = self.surfaces.get_mut(&MANAGER) {
                        s.layout.visibility = Visibility::Visible;
                        s.next = None;
                        s.mount = Default::default();
                    }
                    if let Err(e) = ws.write(&Self::workspace_path()) {
                        log::warn!("XR wrist recovery save failed: {e}");
                    }
                }
                self.raise(MANAGER);
            }
            "show-all" => {
                let ids: Vec<_> = self
                    .surfaces
                    .iter()
                    .filter_map(|(&id, s)| {
                        (s.layout.visibility == Visibility::Minimized && !matches!(id, RESCUE | SIGNOUT | KEYBOARD | POPUP | GEAR))
                            .then_some(id)
                    })
                    .collect();
                for id in ids {
                    self.recover_task(w, Task::Visibility(id, true), &[]);
                }
            }
            "gather" => self.recover_task(w, Task::Gather, &self.recovery_rows()),
            "return" => self.recover_task(w, Task::ReturnAll, &self.recovery_rows()),
            "focus" => {
                #[cfg(windows)]
                self.viewer_click(w, None);
            }
            "show-notices" => {
                self.ensure_surface(w, PROMPTS);
                self.bring_here(PROMPTS);
                self.activate_native(w, PROMPTS);
                return;
            }
            _ => {}
        }
        self.release(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_lost_layer_differs_from_an_offscreen_pin() {
        assert_ne!(reason(2, false, false), reason(1, true, false));
        assert_eq!(reason(1, true, true), "");
        assert_eq!(button_owner("xr_prompts"), Some(PROMPTS));
    }
}
