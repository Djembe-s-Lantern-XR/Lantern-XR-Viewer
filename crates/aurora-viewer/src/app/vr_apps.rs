//! Session input ownership is never restored. Only a per-source grant can
//! authorize automatic window capture. Display capture always requires selection.
use super::{State, Visibility, VrWindowId, Window, spatial};
use aurora_i18n::tr;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[path = "vr_entry_focus.rs"]
mod entry_focus;
#[path = "vr_capture_status.rs"]
mod status;
use status::Status;
#[path = "vr_stats.rs"]
mod stats;
#[path = "vr_capture.rs"]
mod win;

pub(super) const MANAGER_APPS: VrWindowId = VrWindowId(17);
pub(super) fn panel(id: VrWindowId) -> bool {
    (20..100).contains(&id.0)
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Settings {
    #[serde(default)]
    duplication: bool,
    #[serde(default)]
    motion: bool,
    key: u64,
    hz: u32,
    width: u32,
    linear: bool,
    #[serde(default)]
    cpu: bool,
    #[serde(default)]
    gpu: bool,
    #[serde(default)]
    client: bool,
    #[serde(default)]
    crop: [u8; 4],
    #[serde(default)]
    fit: u8,
    #[serde(default = "one")]
    zoom: f32,
    #[serde(default = "one")]
    background: f32,
    #[serde(default = "yes")]
    adaptive: bool,
}
fn one() -> f32 {
    1.
}
fn yes() -> bool {
    true
}
impl Settings {
    pub(super) fn new(key: u64) -> Self {
        Self {
            key,
            duplication: false,
            motion: false,
            hz: 30,
            cpu: false,
            gpu: false,
            adaptive: true,
            client: false,
            crop: [0; 4],
            fit: 0,
            zoom: 1.,
            background: 1.,
            width: 2560,
            linear: true,
        }
    }
    // Legacy explicit CPU wins. Automatic deliberately uses compatibility
    // until live XR pacing supports promoting GPU Direct.
    fn use_cpu(self) -> bool {
        self.cpu || !self.gpu
    }
    pub(super) fn defaults(self) -> Self {
        Self::new(self.key)
    }
    pub(super) fn draw(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let mut mode = if self.cpu {
                1
            } else if self.gpu {
                2
            } else {
                0
            };
            ui.selectable_value(&mut mode, 0, tr!("ui-xr-automatic"));
            ui.selectable_value(&mut mode, 1, tr!("ui-xr-compat"));
            ui.selectable_value(&mut mode, 2, tr!("ui-xr-direct"));
            self.cpu = mode == 1;
            self.gpu = mode == 2;
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("ui-xr-resolution"));
            for width in [1280, 1920, 2560, 3840] {
                ui.selectable_value(&mut self.width, width, format!("{width}px"));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.client, false, tr!("ui-xr-source"));
            ui.selectable_value(&mut self.client, true, tr!("ui-xr-client"));
            ui.selectable_value(&mut self.fit, 0, tr!("ui-xr-fit"));
            ui.selectable_value(&mut self.fit, 1, tr!("ui-xr-fill"));
            ui.selectable_value(&mut self.fit, 2, tr!("ui-xr-stretch"));
        });
        ui.label(tr!("ui-xr-crop"));
        for (row, edges) in self.crop.chunks_mut(2).enumerate() {
            ui.horizontal(|ui| {
                for (i, v) in edges.iter_mut().enumerate() {
                    ui.add(egui::Slider::new(v, 0..=45).text(["←", "↑", "→", "↓"][row * 2 + i]));
                }
            });
        }
        ui.add(egui::Slider::new(&mut self.zoom, 1.0..=3.0).text(tr!("ui-xr-scale")));
        ui.add(egui::Slider::new(&mut self.background, 0.0..=1.0).text(tr!("ui-vr-opacity")));
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut self.hz, 5..=60).suffix(" Hz"));
            for rate in [15, 20, 30, 45, 60] {
                ui.selectable_value(&mut self.hz, rate, format!("{rate} Hz"));
            }
            ui.checkbox(&mut self.adaptive, tr!("ui-xr-adaptive"));
            ui.checkbox(&mut self.linear, tr!("ui-xr-filter"));

            ui.checkbox(&mut self.motion, tr!("ui-xr-motion"));
        });
    }
    fn mapping(self, available: egui::Rect, pixels: egui::Vec2, base: egui::Rect) -> Option<(egui::Rect, egui::Rect)> {
        let [left, top, right, bottom] = self.crop.map(|v| f32::from(v.min(45)) / 100.);
        let mut source = base.intersect(egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)));
        source = egui::Rect::from_min_max(
            source.min + egui::vec2(left, top) * source.size(),
            source.max - egui::vec2(right, bottom) * source.size(),
        );
        if !available.is_positive() || !source.is_positive() {
            return None;
        }
        let image = pixels * source.size();
        let ratio = available.size() / image;
        let dest = match self.fit {
            2 => available,
            1 => {
                source = egui::Rect::from_center_size(source.center(), source.size() * ratio / ratio.max_elem());
                available
            }
            _ => egui::Rect::from_center_size(available.center(), image * ratio.min_elem()),
        };
        Some((
            dest,
            egui::Rect::from_center_size(source.center(), source.size() / self.zoom.clamp(1., 3.)),
        ))
    }
    pub(super) fn resolution(self) -> [u32; 2] {
        let width = self.width.clamp(1024, 3840);
        [width, width * 3 / 4]
    }
}
#[derive(Default)]
pub(super) struct Manager {
    health: Option<Instant>,
    reconnect: Option<VrWindowId>,
    picking: Option<(VrWindowId, bool)>,
    launch_error: bool,
    choices: Vec<win::Choice>,
    monitors: Vec<win::Choice>,
    kind: u8,
    timing: stats::Timing,
    recording: bool,
    overlay: bool,
    paused: bool,
    initialized: bool,
    region: [u8; 4],
    duplication: bool,
    diagnostics: bool,
    pub(super) slots: BTreeMap<VrWindowId, Slot>,
    owner: Option<VrWindowId>,
    home: isize,
    recovery: Option<win::ReturnKey>,
    entry_focus: entry_focus::EntryFocus,
    denied: Option<win::Failure>,
    returning: bool,
    pub dirty: bool,
}
pub(super) struct Slot {
    target: win::Choice,
    recipient: win::Choice,
    settings: Settings,
    worker: Option<win::Capture>,
    texture: Option<egui::TextureHandle>,
    gpu_size: Option<[usize; 2]>,
    staged: bool,
    sample: Option<aurora_render::xr_share::Sample>,

    retry: Option<Instant>,
    checked: Option<Instant>,
    reason: Status,
    hidden: bool,
    mouse_start: Option<egui::Pos2>,
    down: bool,
    wheel: f32,
    last_point: Option<egui::Pos2>,
    frames: u32,
    total_ms: f64,
    meter: stats::Meter,
    fallback: bool,
    fresh: bool,
    unavailable: bool,
}
impl Slot {
    fn new(target: win::Choice, settings: Settings) -> Self {
        Self {
            recipient: target.clone(),
            target,
            settings,
            worker: None,
            texture: None,
            gpu_size: None,
            staged: false,
            sample: None,

            retry: None,
            checked: None,
            reason: Status::Waiting,
            hidden: false,
            mouse_start: None,
            down: false,
            wheel: 0.,
            last_point: None,
            frames: 0,
            total_ms: 0.,
            meter: Default::default(),
            fallback: false,
            fresh: false,
            unavailable: false,
        }
    }
    fn up(&mut self) {
        if std::mem::take(&mut self.down) {
            win::mouse(Some(false), 0);
        }
    }
    fn pause(&mut self) {
        self.up();
        self.texture = None;
        self.gpu_size = None;
        self.staged = false;
        self.sample = None;
        self.worker = None;
        self.meter = Default::default();
        self.frames = 0;
        self.total_ms = 0.;

        self.mouse_start = None;
        self.last_point = None;
    }
    fn update(&mut self, ctx: &egui::Context, mailbox: &aurora_render::VrPanelMailbox) {
        let now = Instant::now();
        self.hidden = false;
        self.check_source(now);
        if self.target.monitor.is_some() && !self.target.alive() {
            self.reason = Status::Missing;
            self.pause();
            self.unavailable = true;
            return;
        }
        let slow = self.worker.as_ref().is_some_and(|w| {
            w.busy
                .try_lock()
                .ok()
                .is_some_and(|t| t.is_some_and(|t| t.elapsed() > Duration::from_millis(900)))
        });
        // Silence alone can mean a static page. Abandon only a known in-progress
        // GPU transfer. Never wait for a driver on the frame thread.
        if slow && !self.fallback && !self.settings.use_cpu() {
            self.worker = None;
            self.retry = None;
            self.fallback = true;
            log::warn!("XR capture GPU transfer exceeded 900 ms. Switching to CPU for this surface.");
        }
        if self.worker.is_none() && self.retry.is_none_or(|t| t <= now) {
            self.retry = Some(now + Duration::from_secs(1));
            if self.target.ready()
                && let Some(device) = mailbox.capture_device.get()
            {
                self.meter.first = Some(now);
                self.worker = win::Capture::start(
                    self.target.clone(),
                    self.settings,
                    win::transport(device, self.settings.use_cpu() || self.fallback),
                )
                .ok();
                self.reason = if self.worker.is_none() { Status::Failed } else { Status::Waiting };
            }
        }
        match self.worker.as_ref().and_then(|worker| worker.frame()) {
            Some(Ok(frame)) => {
                self.fresh = true;
                self.staged = matches!(frame.sample, Some(aurora_render::xr_share::Sample::Cpu(_)));
                self.unavailable = false;
                self.meter.record(&frame, Instant::now());
                self.frames += 1;
                self.total_ms += frame.started.elapsed().as_secs_f64() * 1000.;
                if self.frames == 1 || self.frames.is_multiple_of(120) {
                    log::info!(
                        "XR Apps: pixels={:?} backend={} skipped={} delivered={} mean worker-to-ui={:.2}ms",
                        frame.size,
                        if self.staged {
                            "CPU-staged"
                        } else if frame.sample.is_some() {
                            "GPU"
                        } else {
                            "CPU"
                        },
                        frame.skipped,
                        self.frames,
                        self.total_ms / self.frames as f64
                    );
                }
                self.sample = frame.sample;
                let Some(image) = frame.image else {
                    self.texture = None;
                    self.gpu_size = Some(frame.size);
                    return;
                };
                self.gpu_size = None;
                let options = if self.settings.linear {
                    egui::TextureOptions::LINEAR
                } else {
                    egui::TextureOptions::NEAREST
                };
                if let Some(tex) = &mut self.texture {
                    tex.set(image, options);
                } else {
                    self.texture = Some(ctx.load_texture("xr-window", image, options));
                }
            }
            Some(Err(_)) => {
                self.pause();
                self.reason = Status::Failed;
                self.checked = None;
                self.unavailable = true;
                self.retry = Some(now + Duration::from_secs(1));
            }
            None => {}
        }
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        self.up();
    }
}
pub(super) enum Action {
    Pick(VrWindowId, bool),
    Replace(VrWindowId, win::Choice),
    Resume(VrWindowId),
    Reconnect(VrWindowId),
    Attach(VrWindowId, win::Choice),
    Launch(VrWindowId),
    Open(win::Choice),
    Show(VrWindowId),
    Hide(VrWindowId),
    Reset(VrWindowId),
    Close(VrWindowId),
    Change(VrWindowId, Settings),
    Performance,
    Refresh,
    Restart(VrWindowId),
    Home,
}

fn uv(rect: egui::Rect, p: egui::Pos2) -> Option<egui::Vec2> {
    if !rect.is_positive() || !rect.contains(p) {
        return None;
    }
    let v = (p - rect.min) / rect.size();
    (v.x < 1. && v.y < 1.).then_some(v)
}
impl Manager {
    pub(super) fn paused(&self, id: VrWindowId) -> bool {
        self.slots.get(&id).is_none_or(|slot| slot.worker.is_none())
    }
    pub(super) fn background(&self, id: VrWindowId) -> f32 {
        self.slots.get(&id).map_or(1., |s| s.settings.background.clamp(0., 1.))
    }
    pub(super) fn settings(&self, id: VrWindowId) -> Option<(Settings, &'static str)> {
        let slot = self.slots.get(&id)?;
        Some((
            slot.settings,
            if slot.status(self.paused) != Status::Live {
                slot.status(self.paused).label()
            } else if slot.staged {
                if slot.settings.duplication {
                    "DXGI · CPU staged"
                } else {
                    "WGC · CPU staged"
                }
            } else if slot.settings.duplication && slot.gpu_size.is_some() {
                "DXGI · Vulkan GPU"
            } else if slot.settings.duplication && slot.texture.is_some() {
                "DXGI · CPU"
            } else if slot.gpu_size.is_some() {
                "WGC · Vulkan GPU"
            } else if slot.texture.is_some() {
                "WGC · CPU"
            } else {
                slot.status(self.paused).label()
            },
        ))
    }
    pub(super) fn keyboard_for(&mut self, id: VrWindowId, window: &Window) -> bool {
        if !self.owns() && win::front() != self.home {
            return false;
        }
        let Some(slot) = self.slots.get(&id) else { return false };
        if let Err(error) = slot.recipient.preflight() {
            self.denied = Some(error);
            return false;
        }
        let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
        window.set_cursor_visible(true);
        if !slot.recipient.activate() {
            self.denied = Some(win::Failure::Focus);
            return false;
        }
        if self.owner != Some(id) {
            self.recovery = win::ReturnKey::arm(self.home, slot.recipient.clone());
        }
        self.owner = Some(id);
        self.returning = false;
        self.denied = None;
        true
    }
    pub(super) fn keep(&self, id: VrWindowId) -> bool {
        panel(id) || id == super::KEYBOARD && !self.returning
    }
    fn bind(&mut self, w: &Window) {
        if let Ok(handle) = w.window_handle()
            && let RawWindowHandle::Win32(h) = handle.as_raw()
        {
            self.home = h.hwnd.get();
        }
    }
    pub(super) fn owns(&self) -> bool {
        self.owner
            .and_then(|id| self.slots.get(&id))
            .is_some_and(|s| s.recipient.hwnd != 0 && win::front() == s.recipient.hwnd)
    }
    pub(super) fn away(&self) -> bool {
        self.home != 0 && win::front() != self.home
    }
    pub(super) fn return_control(&mut self) -> bool {
        if self.home == 0 {
            return false;
        }
        if self.owns() {
            return self.home();
        }
        self.home();
        let ok = !self.away() || win::activate(self.home);
        self.denied = (!ok).then_some(win::Failure::Focus);
        ok
    }
    pub(super) fn home(&mut self) -> bool {
        for slot in self.slots.values_mut() {
            slot.up();
        }
        if self.owner.is_none() {
            self.denied = None;
            self.returning = false;
            return true;
        }
        if win::front() != self.home && !self.owns() {
            self.owner = None;
            self.recovery = None;
            self.returning = false;
            return false;
        }
        self.returning = !win::activate(self.home);
        self.denied = self.returning.then_some(win::Failure::Focus);
        if !self.returning {
            self.owner = None;
            self.recovery = None;
        } else {
            log::warn!("XR Apps: Windows refused return focus")
        }
        !self.returning
    }
    pub(super) fn release_buttons(&mut self) {
        for slot in self.slots.values_mut() {
            slot.up();
        }
    }
    pub(super) fn keyboard(&mut self, requested: VrWindowId, events: &[egui::Event]) -> bool {
        if self.returning || self.owner.is_some_and(|id| id != requested || self.denied.is_some()) {
            return true;
        }
        let Some(slot) = self.owner.and_then(|id| self.slots.get(&id)) else {
            return false;
        };
        for e in events {
            if !slot.recipient.key(e) {
                self.denied = Some(win::Failure::Keys);
                break;
            }
        }
        true
    }
    pub(super) fn produced(&self, id: VrWindowId) -> u64 {
        self.slots.get(&id).and_then(|s| s.meter.last).map_or(0, |t| {
            aurora_render::xr_metrics::now_us().saturating_sub(t.elapsed().as_micros() as u64)
        })
    }
    fn switches(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.recording, tr!("ui-xr-record"));
        ui.checkbox(&mut self.paused, tr!("ui-xr-suspend"));
    }
    pub(super) fn performance(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| self.switches(ui));
        ui.separator();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.monospace(&self.timing.summary);
            for (id, s) in &self.slots {
                if s.worker.is_some() {
                    ui.monospace(format!("#{} {}", id.0, s.meter.summary));
                }
            }
            if self.recording {
                ui.label(stats::report_status());
            }
        });
    }
    pub(super) fn manager(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>, hold: f32) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!("ui-xr-refresh")).clicked() {
                *action = Some(Action::Refresh);
            }
            if self.away() && ui.button(tr!("lx-recover-key")).clicked() {
                *action = Some(Action::Home);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!("ui-xr-performance")).clicked() {
                *action = Some(Action::Performance);
            }
            self.switches(ui);
        });
        ui.checkbox(&mut self.diagnostics, tr!("ui-xr-diag"));
        if self.diagnostics {
            ui.small(&self.timing.line);
        }
        ui.label(tr!("ui-xr-desktop-help"));
        if let Some(reason) = self.denied {
            ui.label(reason.label());
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (&id, slot) in &self.slots {
                ui.push_id(id.0, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&slot.target.name);
                        if let Some((_, backend)) = self.settings(id) {
                            ui.label(backend);
                        }
                        if self.owner == Some(id) {
                            ui.label(tr!("ui-xr-owner"));
                        }
                        let show = ui.button(tr!("common-show"));
                        if !super::recovery::hold(ui.ctx(), &show, id, hold) && show.clicked() {
                            *action = Some(Action::Show(id));
                        }
                        if ui.button(tr!("ui-vr-hide")).clicked() {
                            *action = Some(Action::Hide(id));
                        }
                        if ui.button(tr!("common-reset")).clicked() {
                            *action = Some(Action::Reset(id));
                        }
                        if ui.button(tr!("common-close")).clicked() {
                            *action = Some(Action::Close(id));
                        }
                    });
                    if self.diagnostics {
                        ui.small(&slot.meter.line);
                    }
                    if slot.unavailable && slot.target.monitor.is_some() {
                        ui.label(tr!("ui-xr-desk-missing"));
                    }
                    status::actions(ui, id, action, slot.target.monitor.is_none());
                    let mut settings = slot.settings;
                    ui.horizontal_wrapped(|ui| {
                        for width in [1280, 1920, 2560, 3840] {
                            ui.selectable_value(&mut settings.width, width, format!("{width}px"));
                        }
                        ui.checkbox(&mut settings.linear, tr!("ui-xr-filter"));
                        ui.add(egui::Slider::new(&mut settings.hz, 5..=60).suffix(" Hz"));
                    });
                    if settings != slot.settings {
                        *action = Some(Action::Change(id, settings));
                    }
                    ui.separator();
                });
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.kind, 0, tr!("ui-xr-individual"));
                ui.selectable_value(&mut self.kind, 1, tr!("ui-xr-desk"));
                ui.selectable_value(&mut self.kind, 2, tr!("ui-xr-region"));
            });
            if self.kind != 0 {
                ui.strong(tr!("ui-xr-warn"));
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.duplication, false, "WGC");
                    ui.selectable_value(&mut self.duplication, true, "DXGI");
                });
            }
            if self.kind == 2 {
                ui.label(tr!("ui-xr-crop"));
                ui.spacing_mut().slider_width = 68.;
                ui.horizontal_wrapped(|ui| {
                    for (v, side) in self.region.iter_mut().zip(["←", "↑", "→", "↓"]) {
                        ui.add(egui::Slider::new(v, 0..=45).text(side));
                    }
                });
                if self.region == [0; 4] {
                    return;
                }
            }
            let list = if self.kind == 0 { &self.choices } else { &self.monitors };
            for (i, choice) in list.iter().enumerate() {
                ui.push_id(i, |ui| {
                    if ui
                        .add_sized(
                            [ui.available_width(), 36.],
                            egui::Button::new(format!("{} · {}", choice.name, choice.title)).truncate(),
                        )
                        .clicked()
                    {
                        let mut pick = choice.clone();
                        if self.kind == 2 {
                            pick.key ^= 1 << 63;
                        }
                        *action = Some(Action::Open(pick));
                    }
                });
            }
        });
    }
    pub(super) fn label(&self, id: VrWindowId) -> String {
        let name = self.slots.get(&id).map_or("", |s| s.target.name.as_str());
        let status = if let Some(reason) = self.denied {
            reason.label()
        } else if self.owner == Some(id) {
            tr!("ui-xr-owner")
        } else {
            ""
        };
        format!("{} {status}", name.chars().take(18).collect::<String>())
    }
    pub(super) fn changed(&mut self, id: VrWindowId) -> bool {
        self.slots.get_mut(&id).is_some_and(|s| std::mem::take(&mut s.fresh))
    }
    pub(super) fn sample(&mut self, id: VrWindowId) -> Option<(aurora_render::xr_share::Sample, bool)> {
        let slot = self.slots.get_mut(&id)?;
        Some((slot.sample.take()?, slot.settings.linear))
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn content(
        &mut self,
        action: &mut Option<Action>,
        id: VrWindowId,
        ui: &mut egui::Ui,
        events: &[egui::Event],
        window: &Window,
        controller: bool,
        mailbox: &aurora_render::VrPanelMailbox,
    ) {
        if self.picker(id, ui, action) {
            return;
        }
        let verified_front = win::front();
        let verified_parent = verified_front == self.home || self.owns();
        let Some(slot) = self.slots.get_mut(&id) else {
            return;
        };
        if self.paused {
            if slot.worker.is_some() {
                slot.pause();
            }
            ui.heading(Status::User.label());
            if ui.button(tr!("xr-cap-resume")).clicked() {
                *action = Some(Action::Resume(id))
            }
            return;
        }
        slot.update(ui.ctx(), mailbox);
        if self.diagnostics || self.overlay || self.recording {
            slot.report(id, mailbox, self.owner == Some(id), self.recording);
        }
        let Some((texture, size)) = slot
            .gpu_size
            .map(|size| (egui::TextureId::User(0), size))
            .or_else(|| slot.texture.as_ref().map(|tex| (tex.id(), tex.size())))
        else {
            ui.heading(slot.status(self.paused).label());
            status::actions(ui, id, action, slot.target.monitor.is_none());
            ui.checkbox(&mut self.diagnostics, tr!("ui-xr-diag"));
            if self.diagnostics {
                ui.small(&self.timing.line);
            }
            ui.label(tr!("ui-xr-desktop-help"));
            return;
        };
        if self.denied.is_some() && self.owner == Some(id) {
            ui.label(Status::Input.label());
        }
        let image = egui::vec2(size[0] as f32, size[1] as f32);
        let available = ui.available_rect_before_wrap();
        let base = if slot.settings.client && slot.target.monitor.is_none() {
            let Some(client) = slot.target.client(size) else {
                ui.label(tr!("ui-xr-fail-bounds"));
                return;
            };
            client
        } else {
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.))
        };
        let Some((rect, source)) = slot.settings.mapping(available, image, base) else {
            return;
        };
        ui.painter().image(texture, rect, source, egui::Color32::WHITE);
        // WGC's embedded pointer is disabled. An ordinary Windows pointer is
        // sampled at UI cadence even when a score produces no new pixels.
        if !controller
            && self.owner == Some(id)
            && let Some(uv) = slot.recipient.cursor(size)
        {
            let at = rect.min + (uv - source.min.to_vec2()) / source.size() * rect.size();
            if rect.contains(at) {
                super::cursor(ui.ctx(), at);
            }
        }
        let uv = |rect, p| uv(rect, p).map(|v| source.min.to_vec2() + v * source.size());
        for event in events {
            match event {
                egui::Event::PointerMoved(p) => {
                    slot.last_point = Some(*p);
                    if slot.down && !uv(rect, *p).is_some_and(|v| slot.recipient.aim(v, size, false)) {
                        slot.up();
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: button @ (egui::PointerButton::Primary | egui::PointerButton::Secondary),
                    pressed,
                    ..
                } => {
                    let secondary = *button == egui::PointerButton::Secondary;
                    if secondary && !pressed {
                        continue;
                    }
                    if controller && !*pressed {
                        slot.up();
                        continue;
                    }
                    if !secondary && !controller && *pressed {
                        slot.mouse_start = uv(rect, *pos).map(|_| *pos);
                        continue;
                    }
                    if !secondary && !controller && slot.mouse_start.take().is_none_or(|p| p.distance(*pos) > 8.) {
                        continue;
                    }
                    let Some(point) = uv(rect, *pos) else {
                        continue;
                    };
                    let previous = self.owner;
                    self.denied = (|| {
                        if slot.down || win::left_held() {
                            return Err(win::Failure::Busy);
                        }
                        let recipient = slot.target.at(point, size)?;
                        // A previous focus request may have settled after the
                        // deadline. A fresh click can claim that exact target.
                        if (!verified_parent && verified_front != recipient.hwnd) || win::front() != verified_front {
                            return Err(win::Failure::Focus);
                        }
                        recipient.preflight()?;
                        slot.recipient = recipient;
                        let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
                        window.set_cursor_visible(true);
                        if !slot.recipient.activate() {
                            return Err(win::Failure::Focus);
                        }
                        self.returning = false;
                        self.owner = Some(id);
                        if previous != Some(id) || self.recovery.is_none() || slot.target.monitor.is_some() {
                            self.recovery = win::ReturnKey::arm(self.home, slot.recipient.clone());
                        }
                        // Activation can finish before the DWM Z order changes. Never
                        // block the render thread or inject a click into the covering app.
                        if let Err(error) = slot.recipient.verify(point, size, true) {
                            self.owner = None;
                            return Err(error);
                        }
                        if !slot.recipient.foreground() {
                            return Err(win::Failure::Focus);
                        }
                        if secondary {
                            return win::context_click().then_some(()).ok_or(win::Failure::Mouse);
                        }
                        if !win::mouse(Some(true), 0) {
                            return Err(win::Failure::Mouse);
                        }
                        slot.down = true;
                        if !controller {
                            slot.up()
                        }
                        Ok(())
                    })()
                    .err();
                    if let Some(err) = self.denied {
                        log::warn!("XR Apps: panel={} rejected={err:?}", id.0)
                    } else {
                        log::info!("XR Apps: panel={} SendInput accepted", id.0)
                    }
                }
                egui::Event::MouseWheel { delta, .. } if self.owner == Some(id) => {
                    if let Some(point) = slot.last_point.and_then(|pos| uv(rect, pos))
                        && slot.recipient.aim(point, size, false)
                    {
                        slot.wheel += delta.y * 3.;
                        let ticks = slot.wheel.trunc() as i32;
                        slot.wheel -= ticks as f32;
                        if ticks != 0 {
                            self.denied = (!win::mouse(None, ticks)).then_some(win::Failure::Mouse);
                        }
                    }
                }
                egui::Event::PointerGone => slot.up(),
                _ => {}
            }
        }
    }
}
impl State {
    pub(in crate::app) fn apps_owned(&self) -> bool {
        self.apps.owns()
    }
    pub(super) fn entry_keyboard(&mut self, w: &Window, epoch: u64, modal: bool) {
        self.apps.bind(w);
        if self.apps.home == 0 {
            return;
        }
        let here = win::keyboard_here(self.apps.home);
        let visible = w.is_visible() == Some(true) && w.is_minimized() != Some(true);
        let action = self
            .apps
            .entry_focus
            .handoff(epoch, self.apps.owner.is_some(), here, visible && !modal);
        match action {
            entry_focus::Action::Keep => {}
            entry_focus::Action::Request => self.viewer_click(w, None),
            entry_focus::Action::Shortcut => self.arm_keyboard_return(None),
        }
        log::info!(
            "XR keyboard handoff: epoch={epoch} action={action:?} before={here} after={} recovery={}",
            win::keyboard_here(self.apps.home),
            self.apps.recovery.is_some()
        );
    }
    // Also called on desktop focus loss while already in VR. Only prepare
    // the shortcut here. A deliberate application switch must be respected.
    pub(in crate::app) fn arm_keyboard_return(&mut self, notify: Option<&Window>) {
        if self.apps.home == 0 || self.apps.owner.is_some() {
            return;
        }
        let front = win::front();
        if self.apps.recovery.as_ref().is_some_and(|key| key.covers(front)) {
            return;
        }
        self.apps.recovery = None;
        self.apps.recovery = win::ReturnKey::for_foreground(self.apps.home, front);
        if let Some(w) = notify {
            w.request_user_attention(Some(winit::window::UserAttentionType::Informational));
        }
        log::info!("XR keyboard return armed={}", self.apps.recovery.is_some());
    }
    pub(super) fn viewer_click(&mut self, w: &Window, hit: Option<VrWindowId>) {
        self.apps.bind(w);
        if hit.is_some_and(|id| self.apps.keep(id) && (panel(id) || self.apps.owns())) {
            return;
        }
        let already = win::keyboard_here(self.apps.home);
        if already && self.apps.owner.is_none() {
            return;
        }
        self.apps.release_buttons();
        self.apps.owner = None;
        self.apps.returning = false;
        if !already && w.is_visible() == Some(false) {
            w.set_visible(true);
        }
        let ok = already || win::focus_viewer(self.apps.home);
        if ok {
            self.apps.recovery = None;
        } else {
            self.arm_keyboard_return(Some(w));
        }
        w.request_redraw();
        self.apps.denied = (!ok).then_some(win::Failure::Focus);
        self.recovery_note = Some((
            if ok {
                aurora_i18n::tr!("lx-focus-good")
            } else {
                aurora_i18n::tr!("lx-focus-retry")
            },
            std::time::Instant::now() + std::time::Duration::from_secs(4),
        ));
        super::click::trace(|| format!("native foreground={} keyboard={ok}", !self.apps.away()));
    }
    pub(super) fn keyboard_missing(&self) -> bool {
        self.apps.home != 0 && !win::keyboard_here(self.apps.home) && !self.apps.owns()
    }
    pub(super) fn apps_tick(&mut self, window: &Window) {
        self.apps.bind(window);
        if win::EMERGENCY.swap(false, std::sync::atomic::Ordering::AcqRel) {
            self.emergency(window);
        }
        if let Some(key) = &self.apps.recovery {
            let front = win::front();
            if front != self.apps.home && !key.covers(front) {
                self.apps.recovery = None;
            }
        }
        if self.apps.owner.is_none() && self.apps.recovery.is_some() && !self.apps.away() && win::focus_viewer(self.apps.home) {
            self.apps.recovery = None;
            self.apps.denied = None;
            self.recovery_note = Some((aurora_i18n::tr!("lx-focus-good"), Instant::now() + Duration::from_secs(3)));
            log::info!("XR native keyboard focus restored");
        }
        if !self.apps.initialized {
            self.apps.initialized = true;
            self.apps.recording = std::env::var_os("AURORA_VR_CAPTURE_TIMING").is_some();
        }
        if self.apps.health.is_none_or(|t| t.elapsed() >= Duration::from_millis(800)) {
            self.apps.slots.retain(|_, slot| slot.target.alive());
            self.apps.health = Some(Instant::now());
        }
        self.apps.overlay = self
            .surfaces
            .get(&super::PERF)
            .is_some_and(|s| s.layout.visibility == Visibility::Visible);
        let c = &self.spatial.config.pointer;
        stats::limits(c.segment, c.storage, c.days);
        let on = self.apps.overlay || self.apps.diagnostics || self.apps.recording;
        if self.apps.timing.tick(on, self.apps.recording, self.apps.paused, &self.apps.slots) && self.apps.recording {
            use std::fmt::Write;
            use std::sync::atomic::Ordering::Relaxed;
            let mut data = format!(
                "interface={} active={} hidden={} external={} mirror={} pending={} layers",
                self.mode() == super::Mode::Interface,
                self.active.0,
                self.spatial.hidden,
                self.apps.owns(),
                self.xr_mirror(),
                self.status.pending
            );
            for (id, s) in &self.surfaces {
                let m = &s.mailbox;
                let _ = write!(
                    data,
                    " {}:{:?}/{}/{}/{}/{}/{}",
                    id.0,
                    s.layout.visibility,
                    u8::from(m.ready()),
                    u8::from(m.view_pose().is_some()),
                    m.capture_stats.state.load(Relaxed),
                    m.capture_stats.painted.load(Relaxed),
                    u8::from(s.layout.placement.pinned)
                );
            }
            stats::layers(data);
        }
        if self.apps.paused && self.apps.owner.is_some() {
            self.apps.return_control();
        }
        if let Some(id) = self.apps.owner {
            if !self.apps.owns() {
                self.apps.release_buttons();
                self.apps.owner = None;
                self.apps.returning = false;
                self.apps.recovery = None;
                self.release(window);
            } else if (self.spatial.hidden
                || self
                    .surfaces
                    .get(&id)
                    .is_none_or(|s| s.layout.visibility != Visibility::Visible || !s.mailbox.ready()))
                && !self.apps.returning
                && self.apps.home()
            {
                self.release(window);
            }
        }
        for (&id, slot) in &mut self.apps.slots {
            if self.apps.paused || self.spatial.hidden || self.surfaces.get(&id).is_none_or(|s| s.layout.visibility != Visibility::Visible)
            {
                slot.pause();
                slot.hidden = true;
                slot.checked = None;
            }
        }
    }
    pub(super) fn open_apps(&mut self, window: &Window) {
        self.apps.bind(window);
        self.apps.choices = win::choices();
        self.apps.monitors = win::displays();
        self.ensure_surface(window, MANAGER_APPS);
        self.surfaces.get_mut(&MANAGER_APPS).unwrap().layout.visibility = Visibility::Visible;
        let s = self.surfaces.get_mut(&MANAGER_APPS).unwrap();
        if !s.layout.placement.pinned && s.layout.placement.yaw == 0. && s.layout.placement.depth == 0. {
            self.recenter(MANAGER_APPS);
        }
        self.raise(MANAGER_APPS);
    }
    pub(super) fn app_action(&mut self, window: &Window, action: Action) {
        match action {
            Action::Performance => {
                self.ensure_surface(window, super::PERF);
                self.surfaces.get_mut(&super::PERF).unwrap().layout.visibility = Visibility::Visible;
                self.recenter(super::PERF);
                self.raise(super::PERF);
            }
            Action::Pick(id, change) => {
                if !self.apps.slots.contains_key(&id) {
                    return;
                }
                self.apps.home();
                self.apps.choices = win::choices();
                self.apps.picking = Some((id, change));
                self.app_action(window, Action::Show(id));
            }
            Action::Replace(id, choice) => {
                let Some((picked, change)) = self.apps.picking else { return };
                if picked != id
                    || choice.monitor.is_some()
                    || !choice.ready()
                    || self
                        .apps
                        .slots
                        .iter()
                        .any(|(other, s)| *other != id && s.target.hwnd == choice.hwnd)
                {
                    return;
                }
                let Some(old) = self.apps.slots.get(&id) else { return };
                if !change && !Source::new(&old.target).same(&choice) {
                    return;
                }
                let mut settings = old.settings;
                settings.key = choice.key;
                settings.duplication = false;
                if let Some(ws) = self.workspace.as_mut() {
                    // Every manual replacement starts without permission to auto-reconnect.
                    ws.toolbar.apps.insert(id.0, settings);
                    ws.toolbar.sources.insert(id.0, Source::new(&choice));
                }
                self.apps.slots.insert(id, Slot::new(choice, settings));
                self.apps.picking = None;
                self.apps.dirty = true;
                if let Some(surface) = self.surfaces.get_mut(&id) {
                    surface.mailbox.clear_ready();
                    surface.next = None
                }
            }
            Action::Resume(id) => {
                self.apps.paused = false;
                self.app_action(window, Action::Restart(id));
                self.app_action(window, Action::Show(id));
            }
            Action::Restart(id) => {
                if let Some(s) = self.apps.slots.get_mut(&id) {
                    s.pause();
                    s.checked = None;
                    s.reason = Status::Waiting;
                    s.fallback = false;
                    s.retry = None;
                }
            }
            Action::Refresh => {
                self.apps.choices = win::choices();
                self.apps.monitors = win::displays();
            }
            Action::Home => {
                self.viewer_click(window, None);
            }
            Action::Reconnect(id) => {
                self.apps.reconnect = Some(id);
                self.apps.choices = win::choices();
                self.apps.monitors = win::displays();
            }
            Action::Launch(id) => {
                if let Some(src) = self.workspace.as_ref().and_then(|w| w.toolbar.sources.get(&id.0)) {
                    self.apps.launch_error = !src.launch();
                }
            }
            Action::Attach(id, choice) => {
                if let Some(ws) = &mut self.workspace
                    && let Some(settings) = ws.toolbar.apps.get(&id.0).copied()
                    && settings.key == choice.key
                    && choice.alive()
                    && ws.toolbar.sources.get(&id.0).is_none_or(|src| src.same(&choice))
                    && !self.apps.in_use(&choice)
                {
                    ws.toolbar.sources.entry(id.0).or_insert_with(|| Source::new(&choice));
                    self.apps.slots.insert(id, Slot::new(choice, settings));
                    self.apps.reconnect = None;
                    self.apps.dirty = true;
                    self.ensure_surface(window, id);
                    self.app_action(window, Action::Show(id));
                }
            }
            Action::Open(choice) => {
                if !choice.alive() {
                    self.apps.choices = win::choices();
                    return;
                }
                let Some(ws) = self.workspace.as_mut() else {
                    return;
                };
                let initial = Settings {
                    key: choice.key,
                    ..ws.toolbar.capture
                };
                let settings = &mut ws.toolbar.apps;
                let existing = self
                    .apps
                    .slots
                    .iter()
                    .find(|(_, s)| {
                        s.target.hwnd == choice.hwnd
                            && s.target.key == choice.key
                            && s.target.alive()
                            && (choice.monitor.is_none() || s.settings.crop == if self.apps.kind == 2 { self.apps.region } else { [0; 4] })
                    })
                    .map(|(id, _)| *id);
                let saved = settings
                    .iter()
                    .find(|(id, s)| {
                        panel(VrWindowId(**id))
                            && s.key == choice.key
                            && !ws.toolbar.sources.contains_key(id)
                            && (choice.monitor.is_none() || s.crop == if self.apps.kind == 2 { self.apps.region } else { [0; 4] })
                            && self.apps.slots.get(&VrWindowId(**id)).is_none_or(|s| !s.target.alive())
                    })
                    .map(|(&n, _)| VrWindowId(n));
                let Some(id) = existing
                    .or(saved)
                    .or_else(|| (20..100).find(|n| !settings.contains_key(n)).map(VrWindowId))
                else {
                    return;
                };
                let entry = settings.entry(id.0).or_insert(initial);
                if choice.monitor.is_some() {
                    entry.crop = if self.apps.kind == 2 { self.apps.region } else { [0; 4] };
                    entry.client = false;
                    entry.duplication = self.apps.duplication;
                }
                let setting = *entry;
                ws.toolbar.sources.entry(id.0).or_insert_with(|| Source::new(&choice));
                self.apps.dirty = true;
                if existing.is_none() || choice.monitor.is_some() {
                    self.apps.slots.insert(id, Slot::new(choice, setting));
                    self.ensure_surface(window, id);
                }
                self.app_action(window, Action::Show(id));
                if let Some(m) = self.surfaces.get_mut(&MANAGER_APPS) {
                    m.layout.visibility = Visibility::Minimized;
                    m.mailbox.clear_ready();
                }
            }
            Action::Change(id, settings) => {
                if let Some(ws) = &mut self.workspace
                    && let Some(slot) = self.apps.slots.get_mut(&id)
                {
                    ws.toolbar.apps.insert(id.0, settings);
                    self.apps.dirty = true;
                    slot.pause();
                    slot.settings = settings;
                    slot.fallback = false;
                    slot.retry = None;
                    if let Some(surface) = self.surfaces.remove(&id) {
                        let mut l = surface.layout;
                        l.geometry.pixels = settings.resolution();
                        let mut next = super::Surface::new(window, l);
                        next.previous_pose = surface.previous_pose;
                        next.arriving = surface.arriving;
                        next.temporary = surface.temporary;
                        next.mailbox.enable_alpha();
                        next.mailbox.mark_capture();
                        self.surfaces.insert(id, next);
                        self.restored.insert(id);
                    }
                }
            }
            Action::Reset(id) => {
                self.recenter(id);
                self.app_action(window, Action::Show(id));
            }
            Action::Show(id) => {
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.layout.visibility = Visibility::Visible;
                    s.next = None;
                    spatial::apply(s);
                    self.raise(id);
                }
            }
            Action::Hide(id) | Action::Close(id) => {
                if std::env::var_os("LANTERN_XR_TRACE").is_some() {
                    let monitor = self.apps.slots.get(&id).is_some_and(|s| s.target.monitor.is_some());
                    log::info!(
                        "XR capture transition close={} monitor={} slots={} viewer_focus={} hidden={} layers={}",
                        matches!(action, Action::Close(_)),
                        monitor,
                        self.apps.slots.len(),
                        win::keyboard_here(self.apps.home),
                        self.spatial.hidden,
                        aurora_render::xr_metrics::LIMIT.load(std::sync::atomic::Ordering::Relaxed)
                    );
                }
                if self.apps.owner == Some(id) {
                    self.apps.home();
                }
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.layout.visibility = if matches!(action, Action::Close(_)) {
                        Visibility::Closed
                    } else {
                        Visibility::Minimized
                    };
                    s.mailbox.clear_ready();
                }
                if matches!(action, Action::Close(_)) {
                    self.apps.slots.remove(&id);
                    if let Some(s) = self.surfaces.remove(&id) {
                        self.layouts.insert(id, s.layout);
                    }
                }
            }
        }
    }
    pub(super) fn load_apps(&mut self, window: &Window) {
        let Some(ws) = &self.workspace else { return };
        let choices = if ws.toolbar.sources.values().any(|s| s.granted)
            && self.demo_limit == 0
            && std::env::var_os("AURORA_VR_NO_RECONNECT").is_none()
        {
            win::choices()
        } else {
            vec![]
        };
        let mut restore = vec![];
        for (&n, &opts) in &ws.toolbar.apps {
            let id = VrWindowId(n);
            let Some(layout) = self.layouts.get(&id).filter(|_| panel(id)) else {
                continue;
            };
            let choice = ws
                .toolbar
                .sources
                .get(&n)
                .and_then(|s| s.unique(&choices))
                .filter(|w| w.key == opts.key);
            restore.push((id, opts, choice, layout.visibility == Visibility::Visible));
        }
        for &(id, opts, choice, visible) in &restore {
            if visible
                && let Some(w) = choice
                && w.alive()
                && restore
                    .iter()
                    .filter(|(_, _, c, v)| *v && c.is_some_and(|other| other.hwnd == w.hwnd))
                    .count()
                    == 1
            {
                self.apps.slots.insert(id, Slot::new(w.clone(), opts));
            }
            self.ensure_surface(window, id);
        }
    }
    pub(super) fn detach_apps(&mut self) {
        aurora_render::xr_metrics::ENABLED.store(false, std::sync::atomic::Ordering::Relaxed);
        self.apps.home();
        self.apps = Manager::default();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_apps_stale_focus_consumes_keys_without_forwarding() {
        let mut manager = Manager {
            owner: Some(VrWindowId(21)),
            ..Default::default()
        };
        assert!(manager.keyboard(VrWindowId(22), &[]));
        manager.returning = true;
        assert!(manager.keyboard(VrWindowId(21), &[]));
    }
    #[test]
    fn vr_apps_crop_mapping_and_old_presets() {
        let mut s: Settings = serde_json::from_str(r#"{"key":1,"hz":20,"width":1920,"linear":true}"#).unwrap();
        assert!(!s.cpu && !s.client && s.adaptive && s.use_cpu());
        let direct = Settings { gpu: true, ..s };
        assert!(!direct.use_cpu());
        assert!(Settings { cpu: true, ..direct }.use_cpu());
        let available = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., 600.));
        let client = egui::Rect::from_min_max(egui::pos2(0., 0.1), egui::pos2(1., 1.));
        s.crop = [10, 0, 20, 0];
        for mode in 0..3 {
            s.fit = mode;
            let (r, source) = s.mapping(available, egui::vec2(1000., 800.), client).unwrap();
            assert!(available.expand(0.01).contains_rect(r));
            let p = source.min.to_vec2() + uv(r, r.center()).unwrap() * source.size();
            assert!((p - egui::vec2(0.45, 0.55)).length() < 0.001);
            assert!(client.expand(0.001).contains_rect(source));
        }
    }
    #[test]
    fn vr_apps_letterbox_rejects_padding_and_preserves_center() {
        let rect = egui::Rect::from_min_size(egui::pos2(30., 70.), egui::vec2(600., 250.));
        assert_eq!(uv(rect, rect.center()), Some(egui::Vec2::splat(0.5)));
        assert!(uv(rect, egui::pos2(190., 50.)).is_none());
        assert!(uv(rect, rect.max).is_none());
    }
    #[test]
    fn vr_apps_namespaces_and_settings_have_no_private_identity() {
        let s = Settings::new(4363);
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), s);
        assert!(!text.contains("hwnd") && !text.contains("title"));
        assert!(!panel(super::super::IM));
        assert!(!panel(super::super::POPUP));
        for i in 20..100 {
            assert!(!super::super::dashboard::panel(VrWindowId(i)));
        }
    }
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Source {
    exe: String,
    class: String,
    caption_contains: String,
    granted: bool,
}
impl Source {
    fn new(w: &win::Choice) -> Self {
        Self {
            exe: w.exe.clone(),
            class: w.class.clone(),
            caption_contains: String::new(),
            granted: false,
        }
    }
    fn name(&self) -> &str {
        std::path::Path::new(&self.exe)
            .file_stem()
            .and_then(|p| p.to_str())
            .unwrap_or(tr!("lx-monitor"))
    }
    fn same(&self, w: &win::Choice) -> bool {
        self.exe.eq_ignore_ascii_case(&w.exe) && self.class == w.class
    }
    fn ready(&self) -> bool {
        !self.exe.is_empty()
            && !self.class.is_empty()
            && (!matches!(
                self.name().to_ascii_lowercase().as_str(),
                "chrome" | "firefox" | "brave" | "msedge" | "opera" | "vivaldi" | "waterfox" | "librewolf" | "chromium" | "arc" | "zen"
            ) || !self.caption_contains.trim().is_empty())
    }
    fn unique<'a>(&self, choices: &'a [win::Choice]) -> Option<&'a win::Choice> {
        if !self.granted || !self.ready() {
            return None;
        }
        let hint = self.caption_contains.trim().to_lowercase();
        let mut matches = choices
            .iter()
            .filter(|w| w.monitor.is_none() && self.same(w) && w.title.to_lowercase().contains(&hint));
        let w = matches.next()?;
        matches.next().is_none().then_some(w)
    }
    fn launch(&self) -> bool {
        let path = std::path::Path::new(&self.exe);
        path.is_absolute()
            && !self.exe.starts_with('\\')
            && path.extension().is_some_and(|s| s.eq_ignore_ascii_case("exe"))
            && path.is_file()
            && aurora_child::spawn(&mut std::process::Command::new(path)).is_ok()
    }
}
impl Manager {
    fn in_use(&self, w: &win::Choice) -> bool {
        w.monitor.is_none() && self.slots.values().any(|s| s.target.hwnd == w.hwnd)
    }
    pub(super) fn connections(&mut self, ui: &mut egui::Ui, toolbar: &mut super::vr_workspace_file::Toolbar, action: &mut Option<Action>) {
        for (n, opts) in toolbar.apps.clone() {
            let id = VrWindowId(n);
            if !panel(id) {
                continue;
            }
            ui.push_id(n, |ui| {
                ui.separator();
                if let Some(src) = toolbar.sources.get_mut(&n) {
                    ui.strong(format!("#{} · {}", n, src.name()));
                    if !src.exe.is_empty() {
                        ui.label(tr!("lx-title-hint"));
                        if ui
                            .add(egui::TextEdit::singleline(&mut src.caption_contains).char_limit(128))
                            .changed()
                        {
                            src.granted = false;
                            self.dirty = true;
                        }
                        if ui
                            .add_enabled(src.ready(), egui::Checkbox::new(&mut src.granted, tr!("lx-restore-app")))
                            .changed()
                        {
                            self.dirty = true;
                        }
                    }
                }
                if self.slots.contains_key(&id) {
                    if ui.button(tr!("lx-show-app")).clicked() {
                        *action = Some(Action::Show(id));
                    }
                } else {
                    self.placeholder(id, ui, toolbar, action);
                }
                if opts.cpu {
                    ui.label(tr!("ui-xr-cpu"));
                }
            });
        }
    }
    pub(super) fn placeholder(
        &self,
        id: VrWindowId,
        ui: &mut egui::Ui,
        t: &super::vr_workspace_file::Toolbar,
        action: &mut Option<Action>,
    ) {
        let src = t.sources.get(&id.0);
        ui.heading(format!("#{} · {} · {}", id.0, src.map_or("", Source::name), tr!("lx-missing-app")));
        if ui.button(tr!("lx-reconnect")).clicked() {
            *action = Some(Action::Reconnect(id));
        }
        if self.reconnect != Some(id) {
            return;
        }
        for w in self
            .choices
            .iter()
            .chain(&self.monitors)
            .filter(|w| t.apps.get(&id.0).is_some_and(|s| s.key == w.key) && src.is_none_or(|s| s.same(w)))
        {
            if ui
                .add_enabled(!self.in_use(w), egui::Button::new(format!("{} · {}", w.name, w.title)))
                .clicked()
            {
                *action = Some(Action::Attach(id, w.clone()));
            }
        }
        if let Some(src) = src.filter(|s| !s.exe.is_empty()) {
            ui.label(&src.exe);
            if ui.button(tr!("lx-launch-app")).clicked() {
                *action = Some(Action::Launch(id));
            }
            if self.launch_error {
                ui.label(tr!("lx-launch-error"));
            }
        }
    }
}

#[test]
fn vr_106_source_grants_fail_closed_and_follow_song_changes() {
    let one = win::fixture("Tomplay", 1, "First");
    let two = win::fixture("Tomplay", 202, "Second");
    let mut src = Source::new(&one);
    assert!(src.unique(std::slice::from_ref(&one)).is_none());
    src.granted = true;
    assert!(src.unique(&[]).is_none());
    let mut wrong = two.clone();
    wrong.class = "Other".into();
    assert!(src.unique(&[wrong]).is_none());
    assert_eq!(src.unique(&[two]).unwrap().hwnd, 202);
    let list = [
        win::fixture("brave", 100, "Stage Desk"),
        win::fixture("brave", 101, "Desk Calendar"),
    ];
    let mut browser = Source::new(&list[0]);
    browser.granted = true;
    assert!(browser.unique(&list[..1]).is_none());
    browser.caption_contains = "desk".into();
    assert!(browser.unique(&list).is_none());
    browser.caption_contains = "stage".into();
    assert_eq!(browser.unique(&list).unwrap().hwnd, 100);
}
#[test]
fn vr_106_layout_switch_persists_app_sources_after_full_reload() {
    use super::{
        PresetAction::*,
        vr_workspace_file::{Workspace, snapshot},
    };
    let path = std::env::temp_dir().join(format!("lantern-{}.json", uuid::Uuid::new_v4()));
    let mut w = Workspace::default();
    let mut opts = Settings::new(42);
    opts.cpu = true;
    opts.width = 1920;
    opts.linear = false;
    opts.hz = 60;
    opts.background = 0.34;
    let mut src = Source::new(&win::fixture("Tomplay", 44, "Private Song"));
    src.granted = true;
    let mut l = super::default_layout(VrWindowId(20), [0.; 2]);
    l.placement.roll = 0.45;
    l.position = [1., 2.];
    l.behind = true;
    w.last_used = snapshot([(VrWindowId(20), &l)].into_iter());
    w.toolbar.apps.insert(20, opts);
    w.toolbar.sources.insert(20, src.clone());
    assert_eq!(w.edit(SaveNew, "", "Music"), Some(false));
    w.edit(Startup, "Music", "").unwrap();
    w.last_used.clear();
    w.toolbar.apps.clear();
    w.toolbar.sources.clear();
    w.edit(SaveNew, "", "Travel").unwrap();
    w.write(&path).unwrap();
    drop(w);
    assert!(!std::fs::read_to_string(&path).unwrap().contains("Private Song"));
    let mut w = Workspace::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(w.startup, "Music");
    assert_eq!(w.edit(Load, "Music", ""), Some(true));
    assert_eq!(w.toolbar.apps[&20], opts);
    assert!(w.toolbar.sources[&20] == src);
    let loaded = w.last_used[&20].restore();
    assert_eq!(loaded.position, l.position);
    assert!(loaded.behind && loaded.placement.roll == 0.45);
    w.edit(Duplicate, "Music", "Backup").unwrap();
    w.edit(Rename, "Music", "Concert").unwrap();
    assert_eq!(w.startup, "Concert");
    w.edit(Delete, "Backup", "").unwrap();
    for _ in 0..6 {
        w.edit(Previous, "", "").unwrap();
        assert!(w.toolbar.apps.is_empty() && w.current == "Travel");
        w.edit(Previous, "", "").unwrap();
        assert_eq!(w.toolbar.apps[&20], opts);
    }
    w.edit(Resume, "", "").unwrap();
    assert!(w.resume);
}

#[test]
#[ignore = "Requires isolated, marked Lantern XR test forms"]
fn vr_106_hot_switch_capture() {
    use super::{PresetAction::*, vr_workspace_file::Workspace};
    let mark = std::env::var("LANTERN_FIXTURE_MARK").unwrap();
    assert!(mark.len() == 32 && mark.bytes().all(|b| b.is_ascii_hexdigit()));
    let pid = std::env::var("LANTERN_FIXTURE_PID").unwrap().parse::<u32>().unwrap();
    let windows = win::choices()
        .into_iter()
        .filter(|w| {
            w.process == pid && w.name.eq_ignore_ascii_case("powershell") && w.title.starts_with(&format!("LanternXR-Probe-{mark}-"))
        })
        .collect::<Vec<_>>();
    assert_eq!(windows.len(), 2);
    let mut w = Workspace::default();
    w.edit(SaveNew, "", "off").unwrap();
    for n in [1, 2] {
        let caption = format!("LanternXR-Probe-{mark}-{n}");
        let target = windows.iter().find(|c| c.title == caption).unwrap();
        let mut source = Source::new(target);
        source.granted = true;
        source.caption_contains = caption;
        let mut settings = Settings::new(target.key);
        settings.cpu = true;
        settings.width = 1920;
        w.toolbar.apps.insert(20, settings);
        w.toolbar.sources.insert(20, source);
        w.edit(SaveNew, "", &n.to_string()).unwrap();
    }
    for name in ["2", "1", "off", "2"] {
        w.edit(Load, name, "").unwrap();
        if name == "off" {
            assert!(w.toolbar.apps.is_empty());
            continue;
        }
        let target = w.toolbar.sources[&20].unique(&windows).unwrap();
        assert!(target.alive());
        let opts = w.toolbar.apps[&20];
        assert!(opts.cpu);
        let stream = win::Capture::start(target.clone(), opts, None).unwrap();
        let t = Instant::now();
        let mut delivered = 0;
        while t.elapsed() < Duration::from_secs(4) && delivered < 8 {
            if let Some(frame) = stream.frame() {
                assert!(frame.unwrap().image.is_some());
                delivered += 1;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(delivered >= if name == "2" { 3 } else { 1 });
        drop(stream);
        assert!(windows.iter().all(win::Choice::alive));
        println!("Fixture {name}: {delivered} CPU frames, both sources still running");
    }
}
