//! VR chat windows, shared input ownership, and synthetic chat traffic.
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use super::vr_input::{Mode, Router};
use crate::camera::vr::{FloorHeight, FloorMode};
#[cfg(windows)]
#[path = "vr_apps.rs"]
mod apps;
#[path = "vr_avatar_controls.rs"]
mod avatar_controls;
#[path = "vr_curve.rs"]
mod curve;
#[path = "vr_dashboard.rs"]
mod dashboard;
#[path = "vr_gear.rs"]
mod gear;
use gear::GEAR;
const PERF: VrWindowId = VrWindowId(19);
const APPS: VrWindowId = VrWindowId(17);
fn app_panel(id: VrWindowId) -> bool {
    (20..100).contains(&id.0)
}
#[cfg(all(test, windows))]
#[path = "vr_fixture.rs"]
mod fixture;
#[path = "vr_popup.rs"]
mod popup;
#[path = "vr_recovery.rs"]
mod recovery;
#[path = "vr_strip.rs"]
mod strip;
const POPUP: VrWindowId = VrWindowId(15);
#[path = "vr_keyboard.rs"]
mod keyboard;
#[path = "vr_notices.rs"]
mod notices;
#[path = "vr_physical.rs"]
mod physical;
#[path = "vr_spatial.rs"]
mod spatial;
#[path = "vr_placement.rs"]
mod vr_placement;
#[path = "vr_workspace_file.rs"]
mod vr_workspace_file;
#[path = "vr_wrist.rs"]
mod wrist;
const PROMPTS: VrWindowId = VrWindowId(13);
const DASH: VrWindowId = VrWindowId(14);
const SELECTOR: VrWindowId = VrWindowId(16);
#[derive(Default)]
struct Status {
    pending_recall: Option<VrWindowId>,
    entry: Entry,
    strip: strip::Strip,

    popup: Option<popup::Owner>,
    question: Option<super::object_menu::ObjectQuestion>,
    camera: Option<crate::camera::VrView>,
    header: String,
    volume: f32,
    muted: bool,
    delivery: notices::Delivery,

    pending: usize,
    filter: u8,
    history_query: String,
    clear_feedback: Option<(Instant, usize, usize)>,
    history_actions: Vec<crate::ui::notification_center::Ask>,
    unread: usize,
    sitting: bool,
    emoji: Option<crate::ui::emoji::Emoji>,
    replies: Vec<(u64, crate::world::notifications::Response)>,
    hud: dashboard::Runtime,
    detach_hud: Option<(uuid::Uuid, uuid::Uuid)>,
    resize: Option<(VrWindowId, [bool; 2])>,
}
#[derive(Default)]
struct Entry(Option<u64>);
impl Entry {
    fn begin(&mut self, world: bool, focused: bool, modal: bool, epoch: u64) -> bool {
        if !world || !focused || modal {
            self.0 = None;
        }
        world && focused && !modal && self.0.replace(epoch) != Some(epoch)
    }
}
impl Status {
    fn mode_name(&self) -> &'static str {
        match self.camera {
            Some(crate::camera::VrView::Flycam) => aurora_i18n::tr!("vr-mode-flycam"),
            Some(crate::camera::VrView::Avatar) => aurora_i18n::tr!("vr-mode-avatar"),
            _ => aurora_i18n::tr!("ui-options-camera-vr-view-first-person"),
        }
    }
}
use crate::scene::vr_arms::{ArmSettings, Source as ArmSource};
use crate::world::World;
use aurora_render::{PanelPlacement, VrChatRow, VrChatSnapshot, VrPanelFrame, VrPanelGeometry, VrPanelMailbox, VrWindowId};
use vr_workspace_file::Workspace;
use winit::{
    event::{KeyEvent, WindowEvent},
    window::{CursorGrabMode, Window},
};

const NEARBY: VrWindowId = VrWindowId(1);
const IM: VrWindowId = VrWindowId(2);
const TEST: VrWindowId = VrWindowId(3);
const MANAGER: VrWindowId = VrWindowId(4);
const WORKSPACE: VrWindowId = VrWindowId(5);
const KEYBOARD: VrWindowId = VrWindowId(12);
#[path = "vr_click.rs"]
pub(crate) mod click;
#[path = "vr_hosts.rs"]
pub(crate) mod hosts;
const LAYOUTS: VrWindowId = VrWindowId(1008);
const RESCUE: VrWindowId = VrWindowId(1007);
const SIGNOUT: VrWindowId = VrWindowId(1009);
const PHYSICAL: VrWindowId = VrWindowId(0);
pub(super) const TELEPORT: VrWindowId = VrWindowId(u64::MAX);
const MORE: VrWindowId = VrWindowId(11);
const MAP: VrWindowId = VrWindowId(1006);
const NATIVE_WINDOWS: [(VrWindowId, &str); 7] = [
    (VrWindowId(6), "conversation:nearby"),
    (VrWindowId(7), "conversations"),
    (VrWindowId(8), "inventory"),
    (VrWindowId(9), "people"),
    (VrWindowId(10), "preferences"),
    (TELEPORT, "portals"),
    (MAP, "minimap"),
];
pub(super) const PRIMARY_COMMANDS: [&str; 4] = ["conversations", "people", "inventory", "preferences"];

fn native_host(id: VrWindowId) -> bool {
    hosts::dynamic(id) || NATIVE_WINDOWS.iter().any(|(n, _)| *n == id)
}
fn demo_requests(list: &mut crate::world::notifications::Notifications) {
    use crate::world::notifications::{Data, Kind};
    let from = uuid::Uuid::from_u128(103);
    list.push(
        Kind::Teleport,
        "Demo · incoming offer",
        "Join Nova",
        Data::Lure {
            from,
            invite: 10301,
            change_rating: false,
        },
    );
    list.push(
        Kind::Teleport,
        "Demo · incoming request",
        "Nova asks to join you",
        Data::TeleportRequest { from, invite: 10302 },
    );
    list.push(
        Kind::Teleport,
        "Demo · reply to your request",
        "Nova invites you after your request",
        Data::Lure {
            from,
            invite: 10303,
            change_rating: false,
        },
    );
}
fn native_command(name: &str) -> Option<VrWindowId> {
    NATIVE_WINDOWS.iter().find(|(_, key)| *key == name).map(|(id, _)| *id)
}

type Panels = Vec<(VrWindowId, Arc<VrPanelMailbox>)>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Visibility {
    #[default]
    Visible,
    Minimized,
    Closed,
}

#[derive(Clone)]
pub(super) struct Layout {
    opacity: f32,
    title_alpha: f32,
    logical: Option<[f32; 2]>,
    position: [f32; 2],
    geometry: VrPanelGeometry,
    placement: PanelPlacement,
    behind: bool,
    world: Option<spatial::WorldPin>,
    origin: Option<(glam::Vec3, glam::Quat)>,
    visibility: Visibility,
    detached: bool,
}

#[derive(Clone, Copy)]
enum PresetAction {
    RecoverToolbar,
    RecoverAll,
    Duplicate,
    Startup,
    Previous,
    Resume,
    SaveNew,
    Update,
    Load,
    Rename,
    Delete,
    Defaults,
}

#[derive(Default, Clone)]
struct PresetUi {
    current: String,
    startup: String,
    resume: bool,
    picked: String,
    name: String,
    error: bool,
}

impl PresetUi {
    fn draw<'a>(&mut self, ui: &mut egui::Ui, names: impl Iterator<Item = &'a String>) -> Option<PresetAction> {
        ui.separator();
        egui::ComboBox::from_id_salt("vr-workspace-preset")
            .selected_text(if self.picked.is_empty() {
                aurora_i18n::tr!("ui-vr-presets")
            } else {
                &self.picked
            })
            .show_ui(ui, |ui| {
                for name in names {
                    ui.selectable_value(&mut self.picked, name.clone(), name);
                }
            });
        ui.label(format!(
            "{} {} · {} {}",
            aurora_i18n::tr!("lx-current"),
            self.current,
            aurora_i18n::tr!("lx-startup"),
            if self.resume { "—" } else { &self.startup }
        ));
        ui.text_edit_singleline(&mut self.name);
        if self.error {
            ui.label(aurora_i18n::tr!("ui-vr-preset-error"));
        }
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            for (label, choice) in [
                (aurora_i18n::tr!("lx-save-new"), PresetAction::SaveNew),
                (aurora_i18n::tr!("lx-update"), PresetAction::Update),
                (aurora_i18n::tr!("lx-load"), PresetAction::Load),
                (aurora_i18n::tr!("ui-vr-rename"), PresetAction::Rename),
                (aurora_i18n::tr!("lx-duplicate"), PresetAction::Duplicate),
                (aurora_i18n::tr!("ui-vr-delete"), PresetAction::Delete),
                (aurora_i18n::tr!("lx-start-layout"), PresetAction::Startup),
                (aurora_i18n::tr!("lx-prev-layout"), PresetAction::Previous),
                (aurora_i18n::tr!("ui-vr-defaults"), PresetAction::Defaults),
            ] {
                if ui.button(label).clicked() {
                    action = Some(choice);
                }
            }
        });
        if ui.checkbox(&mut self.resume, aurora_i18n::tr!("lx-resume-layout")).changed() {
            action = Some(PresetAction::Resume);
        }
        action
    }
    fn sync(&mut self, ws: &Workspace) {
        self.current.clone_from(&ws.current);
        self.startup.clone_from(&ws.startup);
        self.resume = ws.resume;
    }
}

pub(super) struct State {
    pub(super) edit_mesh: Option<Arc<aurora_render::vr_portal::Mesh>>,
    #[cfg(windows)]
    apps: apps::Manager,
    enabled: bool,
    demo_limit: usize,
    next_message: Option<Instant>,
    sent: usize,
    refresh_after: Option<Instant>,
    snapshot: Option<Arc<VrChatSnapshot>>,
    router: Router,
    surfaces: BTreeMap<VrWindowId, Surface>,
    keyboard: keyboard::Keyboard,
    floaters: std::collections::BTreeMap<VrWindowId, egui::Id>,
    physical: physical::Physical,
    spatial: spatial::Input,
    restored: std::collections::BTreeSet<VrWindowId>,
    stack: Vec<VrWindowId>,
    recover: Vec<VrWindowId>,
    recovery_note: Option<(&'static str, Instant)>,
    foreground_notice: Option<(VrWindowId, Instant)>,
    layouts: BTreeMap<VrWindowId, Layout>,
    workspace: Option<Workspace>,
    avatar_tools: avatar_controls::Tools,
    joint_status: JointStatus,
    native_workspace: bool,
    pub(super) desktop_windows: Option<[bool; 5]>,
    native_changes: BTreeMap<VrWindowId, bool>,
    toolbar_command: Option<&'static str>,
    next_workspace_save: Option<Instant>,
    presets: PresetUi,
    gear: Option<gear::Draft>,
    pending_preset: Option<PresetAction>,
    pub(super) open_vr_settings: bool,
    manager_position: [f32; 2],
    active: VrWindowId,
    im: OfflineIm,
    status: Status,
    dragging: Option<VrWindowId>,
    aim: egui::Vec2,
    offline_im_enabled: bool,
    modifiers: egui::Modifiers,
}

impl State {
    pub(super) fn new() -> Self {
        let enabled = cfg!(any(target_os = "linux", target_os = "windows")) && aurora_render::VrFeature::Panels.enabled();
        let mut workspace = if enabled {
            match Workspace::read(&Self::workspace_path()) {
                Ok(workspace) => Some(workspace),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    let mut fresh = Workspace::default();
                    fresh.toolbar.wrist_preset();
                    fresh.toolbar.wrist.anchor = if fresh.toolbar.controller.move_hand == 1 {
                        wrist::Anchor::Right
                    } else {
                        wrist::Anchor::Left
                    };
                    Some(fresh)
                }
                Err(error) => {
                    log::warn!("Could not load VR workspace settings: {error}");
                    None
                }
            }
        } else {
            None
        };
        let mut physical = if enabled { physical::Physical::load() } else { Default::default() };
        let mut presets = PresetUi::default();
        if let Some(ws) = &mut workspace {
            let startup = ws.startup.clone();
            if !ws.resume && !startup.is_empty() {
                if physical.compatible(ws.preset_toolbars.get(&startup).and_then(|t| t.physical.as_ref()))
                    && ws.edit(PresetAction::Load, &startup, "") == Some(true)
                {
                    physical.switch_layout(ws.toolbar.physical.as_ref());
                } else {
                    presets.error = true;
                }
            }
            presets.sync(ws);
            presets.picked.clone_from(&ws.current);
        }
        let layouts = workspace.as_ref().map_or_else(BTreeMap::new, |workspace| {
            workspace
                .last_used
                .iter()
                .map(|(&id, layout)| (VrWindowId(id), layout.restore()))
                .collect()
        });

        Self {
            #[cfg(windows)]
            apps: Default::default(),
            enabled,
            demo_limit: match std::env::var("AURORA_DEMO_VR_CHAT").as_deref() {
                Ok("1") => usize::MAX,
                Ok("static") => 4,
                _ => 0,
            },
            next_message: None,
            sent: 0,
            refresh_after: None,
            snapshot: None,
            router: Router::configure(),
            surfaces: BTreeMap::new(),
            keyboard: Default::default(),
            physical,
            spatial: Default::default(),
            restored: Default::default(),
            stack: Vec::new(),
            recover: Vec::new(),
            recovery_note: None,
            floaters: Default::default(),
            foreground_notice: None,
            layouts,
            workspace,
            joint_status: JointStatus::default(),
            desktop_windows: None,
            native_workspace: enabled && aurora_render::VrFeature::Workspace.enabled(),
            native_changes: BTreeMap::new(),
            toolbar_command: None,
            next_workspace_save: None,
            presets,
            gear: None,
            pending_preset: None,
            open_vr_settings: true,
            manager_position: manager_position(),
            active: NEARBY,
            im: OfflineIm::default(),
            edit_mesh: None,
            status: Status::default(),
            dragging: None,
            aim: egui::Vec2::ZERO,
            offline_im_enabled: std::env::var_os("AURORA_DEMO_VR_IM").is_some_and(|value| value == "1"),

            modifiers: egui::Modifiers::NONE,
            avatar_tools: Default::default(),
        }
    }

    pub(super) fn observe_joints(&mut self, sample: Option<&aurora_render::SpatialFrame>, focused: bool) {
        if !focused {
            self.joint_status = JointStatus::default();
        } else if let Some(sample) = sample {
            self.joint_status = JointStatus::from_frame(sample);
        }
    }

    pub(super) fn arm_settings(&self) -> ArmSettings {
        self.workspace
            .as_ref()
            .filter(|_| self.native_workspace)
            .map_or_else(ArmSettings::default, |ws| ws.arms)
    }

    pub(super) fn native_workspace_enabled(&self) -> bool {
        self.native_workspace
    }

    pub(super) fn workspace_input(&mut self, raw: &mut egui::RawInput, ctx: &egui::Context) -> bool {
        #[cfg(windows)]
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("lantern keyboard away"), self.keyboard_missing()));
        let active = self.focus_id() == WORKSPACE && self.mode() == Mode::Interface;
        let Some(surface) = self
            .surfaces
            .get_mut(&WORKSPACE)
            .filter(|surface| surface.layout.visibility == Visibility::Visible)
        else {
            return false;
        };
        let rect = window_rect(WORKSPACE, &surface.layout);
        let events = std::mem::take(&mut surface.input.egui_input_mut().events);
        click::workspace(
            raw,
            ctx,
            rect,
            hosted_pixels_per_point(WORKSPACE, &surface.layout.geometry),
            events,
            active,
        );
        true
    }

    pub(super) fn workspace_chrome(&mut self, ui: &mut egui::Ui, palette: &crate::theme::Palette, window: &Window) {
        let active = self.active == WORKSPACE && self.mode() == Mode::Interface;
        if let Some(surface) = self.surfaces.get(&WORKSPACE) {
            let controls = viewport_chrome(
                ui,
                title(WORKSPACE),
                palette,
                [surface.layout.opacity, surface.layout.title_alpha],
                surface.layout.geometry.text_scale,
                active,
                (surface.layout.placement.pinned, surface.layout.world.is_some()),
            );
            self.apply_host_controls(window, WORKSPACE, controls);
        }
    }

    fn apply_host_controls(&mut self, window: &Window, id: VrWindowId, controls: Controls) {
        #[cfg(windows)]
        if controls.return_now {
            self.viewer_click(window, None);
        }
        if controls.keyboard {
            self.attach_keyboard(id)
        }
        if controls.gear {
            self.edit_surface(window, id)
        }
        if controls.reset {
            self.recenter(id);
        }
        let fixed = self.fixed(id);
        if let Some(surface) = self.surfaces.get_mut(&id) {
            if controls.drag_started && !fixed && !self.spatial.busy() && self.spatial.hand.is_none() && self.router.left_captured() {
                self.dragging = Some(id);
            }
            if controls.pin {
                surface.temporary = None;
                spatial::cycle(surface, self.spatial.head, self.spatial.scene.sample);
            }
            if controls.close || controls.minimize {
                if let Some(saved) = surface.temporary.take() {
                    surface.layout = saved;
                    spatial::apply(surface);
                }
                surface.layout.visibility = if controls.close {
                    Visibility::Closed
                } else {
                    Visibility::Minimized
                };
                surface.mailbox.clear_ready();
                self.native_changes.insert(id, false);
                if surface.layout.detached {
                    self.restored.insert(id);
                }
                if self.active == id || self.keyboard.owner == Some(id) {
                    self.release(window);
                    self.active = MANAGER;
                }
            }
        }
    }

    pub(super) fn workspace_cursor(&mut self, ctx: &egui::Context) {
        self.observe_editor(WORKSPACE, ctx.text_edit_focused());
        if self.mode() == Mode::Interface
            && !self.spatial.cursor_visible()
            && let Some((WORKSPACE, point)) = self.hover()
        {
            cursor(ctx, point);
        }
    }

    pub(super) fn publish_workspace(
        &mut self,
        ctx: &egui::Context,
        shapes: &[egui::epaint::ClippedShape],
        pixels_per_point: f32,
        textures: &egui::TexturesDelta,
        shadow: &super::egui_shadow::EguiShadow,
    ) {
        if let Some(surface) = self.surfaces.get_mut(&WORKSPACE) {
            surface.host_context = Some(ctx.clone());
            surface.publish_host(ctx, shapes, pixels_per_point, textures, shadow);
        }
    }

    pub(super) fn dashboard_header(&mut self, clock: String, fps: f32, balance: Option<i32>, audio: &crate::settings::AudioSettings) {
        let money = balance.map_or_else(String::new, |v| format!("  L${v}"));
        self.status.strip.time.clone_from(&clock);
        self.status.strip.money.clone_from(&money);
        self.status.strip.fps = fps;
        self.status.header = format!("{clock}   {fps:.0} FPS{money}");
        self.status.volume = audio.volume[0];
        self.status.strip.volume = audio.volume;
        self.status.muted = audio.muted[0];
    }
    pub(super) fn dashboard_audio(&self, audio: &mut crate::settings::AudioSettings) {
        audio.volume[0] = self.status.volume;
        audio.volume[4..6].copy_from_slice(&self.status.strip.volume[4..6]);
        audio.muted[0] = self.status.muted;
    }
    pub(super) fn tools_visible(&self) -> bool {
        self.surfaces
            .get(&WORKSPACE)
            .is_some_and(|s| s.layout.visibility == Visibility::Visible && s.mailbox.ready())
    }
    pub(super) fn begin_world(&mut self, w: &Window, ctx: &egui::Context, world: bool, focused: bool, modal: bool) -> bool {
        let epoch = aurora_render::xr_metrics::SESSION_EPOCH.load(std::sync::atomic::Ordering::Relaxed);
        if !self.native_workspace || !self.status.entry.begin(world, focused, modal, epoch) {
            return false;
        }
        let stale = ctx.memory(|m| if m.top_modal_layer().is_none() { m.focused() } else { None });
        self.release(w);
        self.spatial.disconnect();
        self.router.lost_desktop_focus();
        self.dragging = None;
        self.status.resize = None;
        self.keyboard.owner = None;
        if let Some(id) = stale {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        log::info!(
            "XR world input handoff: epoch={epoch} stale_focus={} window_focus={}",
            stale.is_some(),
            w.has_focus()
        );
        #[cfg(windows)]
        self.entry_keyboard(w, epoch, ctx.memory(|m| m.top_modal_layer().is_some()));
        true
    }
    pub(super) fn dismiss_popup(&mut self, w: &Window) -> bool {
        if self.status.popup.is_some() && self.window_in_view(POPUP) {
            self.status.popup = None;
            self.popup_cleanup(w);
            return true;
        }
        false
    }
    pub(super) fn prompt_surface(&self) -> bool {
        self.native_workspace
            && self
                .surfaces
                .get(&PROMPTS)
                .is_some_and(|s| s.layout.visibility == Visibility::Visible)
    }
    pub(super) fn history_actions(&mut self) -> Vec<crate::ui::notification_center::Ask> {
        std::mem::take(&mut self.status.history_actions)
    }
    pub(super) fn prompt_replies(&mut self) -> Vec<(u64, crate::world::notifications::Response)> {
        std::mem::take(&mut self.status.replies)
    }
    pub(super) fn take_hud_removal(&mut self) -> Option<(uuid::Uuid, uuid::Uuid)> {
        self.status.detach_hud.take()
    }
    fn fixed(&self, id: VrWindowId) -> bool {
        id == RESCUE || self.workspace.as_ref().is_some_and(|ws| ws.toolbar.fixed.contains(&id.0))
    }
    pub(super) fn take_toolbar_command(&mut self) -> Option<&'static str> {
        self.toolbar_command.take()
    }

    pub(super) fn sync_native_visibility(&mut self, window: &Window, ctx: &egui::Context, opened: [bool; NATIVE_WINDOWS.len()]) {
        let mut relinquish = false;
        for ((id, name), open) in NATIVE_WINDOWS.into_iter().zip(opened) {
            if let Some(surface) = self.surfaces.get_mut(&id) {
                if open && !crate::ui::widgets::floater_minimized(ctx, name) {
                    surface.layout.visibility = Visibility::Visible;
                    continue;
                }
                if surface.layout.detached && surface.layout.visibility == Visibility::Visible {
                    self.restored.insert(id);
                }
                if open {
                    surface.layout.visibility = Visibility::Minimized;
                } else if surface.layout.visibility == Visibility::Visible {
                    surface.layout.visibility = Visibility::Closed;
                }
                surface.mailbox.clear_ready();
                relinquish |= self.active == id || self.keyboard.owner == Some(id);
            }
        }
        if relinquish {
            self.release(window);
            self.active = MANAGER;
        }
    }

    fn activate_native(&mut self, window: &Window, id: VrWindowId) {
        #[cfg(windows)]
        self.viewer_click(window, Some(id));
        if self.active != id || self.mode() != Mode::Interface {
            self.release(window);
            self.active = id;
            self.begin_input(None);
        }
        self.raise(id);
    }
    fn show_native(&mut self, id: VrWindowId) {
        let target = if self.surfaces.get(&id).is_some_and(|surface| surface.layout.detached) {
            id
        } else {
            WORKSPACE
        };
        // A deliberate reopening may rescue an off-screen saved pose.
        // Keep a temporary copy so that closing it restores the user's pin.
        if target == id
            && !self.window_in_view(target)
            && !self.physical.bound(target)
            && let Some(s) = self.surfaces.get_mut(&target)
            && s.layout.placement.pinned
            && !s.arriving
            && s.temporary.is_none()
            && s.mailbox
                .view_pose()
                .is_none_or(|(p, _)| p.z >= -0.05 || (p.x / p.z).abs() >= 0.78 || (p.y / p.z).abs() >= 0.70)
        {
            s.temporary = Some(s.layout.clone());
            s.layout.world = None;
            s.layout.placement = Default::default();
            s.layout.origin = None;
            s.mailbox.set_pin_origin(None);
            s.arriving = true;
            s.last_shapes = None;
        }
        if !self.window_in_view(target) && !self.restored.contains(&target) {
            self.recover.push(target);
        } else {
            self.raise(target);
        }
        if let Some(surface) = self.surfaces.get_mut(&id) {
            surface.layout.visibility = Visibility::Visible;
            self.native_changes.insert(id, true);
            if !surface.layout.detached
                && let Some(workspace) = self.surfaces.get_mut(&WORKSPACE)
            {
                workspace.layout.visibility = Visibility::Visible;
            }
        }
    }

    pub(super) fn native_window_inputs(
        &mut self,
        window: &Window,
        ctx: &egui::Context,
        outside: &mut crate::outside::Outside,
        engaged: bool,
    ) -> Vec<(&'static str, bool)> {
        outside.clear_xr_inputs();
        #[cfg(windows)]
        {
            let away = engaged && self.keyboard_missing();
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("lantern keyboard away"), away));
        }
        self.discover(ctx, window, engaged);
        let active = (self.mode() == Mode::Interface).then_some(self.focus_id());
        let hover = active.filter(|_| !self.spatial.cursor_visible()).and_then(|_| self.hover());
        let mut changes = Vec::new();
        let curved = self.workspace.as_ref().is_some_and(|w| w.toolbar.interface.curved);
        let mut rejoin_nearby = false;
        let mut bring_workspace = false;
        let mut foreground = None;
        for (id, window_id, name) in self.hosts() {
            let viewport = crate::outside::viewport(window_id);
            let request = crate::outside::xr_managed(ctx, window_id, engaged);
            let mut surface = self.surfaces.get_mut(&id).filter(|_| engaged);
            if let Some(surface) = surface.as_deref_mut()
                && let Some(detached) = request
            {
                if curved && id != VrWindowId(6) {
                    surface.layout.detached = detached;
                    surface.arriving = detached && !surface.layout.placement.pinned;
                    bring_workspace |= !detached;
                    if let Some(ws) = &mut self.workspace {
                        ws.toolbar.curved_hosts.insert(id.0, detached);
                    }
                } else {
                    surface.layout.detached = true;
                    if !detached && id == VrWindowId(6) {
                        rejoin_nearby = true;
                    }
                }
            }
            let detached = surface
                .as_ref()
                .is_some_and(|surface| surface.layout.detached && surface.layout.visibility == Visibility::Visible);
            crate::outside::set_xr(ctx, window_id, detached);
            if name.is_none() {
                ctx.data_mut(|d| {
                    d.insert_temp(
                        window_id.with("xr-hidden"),
                        surface.as_ref().is_some_and(|s| s.layout.visibility != Visibility::Visible),
                    )
                });
            }
            if let Some(surface) = surface {
                if let Some(open) = self.native_changes.remove(&id) {
                    if let Some(name) = name {
                        changes.push((name, open));
                    } else if !open && surface.layout.visibility == Visibility::Closed {
                        ctx.data_mut(|d| d.insert_temp(window_id.with("xr-close"), true));
                    }
                }
                if detached {
                    let mut raw = std::mem::take(surface.input.egui_input_mut());
                    raw.focused = active == Some(id);
                    if raw.focused {
                        foreground = Some(window_id);
                    }
                    outside.set_xr_input(
                        viewport,
                        crate::outside::XrInput {
                            raw,
                            pixels: surface.layout.viewport(),
                            scale: hosted_pixels_per_point(id, &surface.layout.geometry),
                            alpha: [surface.layout.opacity, surface.layout.title_alpha],
                            text_scale: surface.layout.geometry.text_scale,
                            pinned: (surface.layout.placement.pinned, surface.layout.world.is_some()),
                            finish: self.workspace.as_ref().map(|w| w.toolbar.finish).unwrap_or_default(),
                            cursor: hover.filter(|(owner, _)| *owner == id).map(|(_, point)| point),
                        },
                    );
                } else {
                    surface.mailbox.clear_ready();
                }
            }
        }
        crate::outside::xr_front(ctx, foreground);
        if bring_workspace && let Some(host) = self.surfaces.get_mut(&WORKSPACE) {
            host.layout.visibility = Visibility::Visible;
            self.activate_native(window, WORKSPACE);
        }
        if rejoin_nearby {
            changes.push(("conversation:nearby", false));
            changes.push(("conversations", true));
            self.activate_native(window, self.native_destination(VrWindowId(7)));
        }
        changes
    }

    pub(super) fn native_window_outputs(
        &mut self,
        ctx: &egui::Context,
        window: &Window,
        outside: &mut crate::outside::Outside,
        textures: &egui::TexturesDelta,
        shadow: &super::egui_shadow::EguiShadow,
    ) {
        for (id, window_id, _) in self.hosts() {
            let viewport = crate::outside::viewport(window_id);
            if let Some(surface) = self.surfaces.get_mut(&id).filter(|surface| surface.layout.detached) {
                if let Some((output, mut controls)) = outside.take_xr_output(viewport) {
                    surface.caption = controls.caption.take();
                    surface.publish_host(ctx, &output.shapes, output.pixels_per_point, textures, shadow);
                    self.observe_editor(id, controls.editing);
                    self.apply_host_controls(window, id, controls);
                } else {
                    surface.mailbox.clear_ready();
                }
            }
        }
    }

    pub(super) fn retain_rendered_hosts(&mut self, panels: &mut Panels) {
        panels.retain(|(id, _)| {
            if *id != WORKSPACE && !native_host(*id) {
                return true;
            }
            self.surfaces
                .get(id)
                .is_some_and(|surface| surface.host_rendered && surface.layout.visibility == Visibility::Visible)
        });
        self.desk_frame();
        if self.editing_physical() {
            panels.clear();
            self.physical.guide(panels);
            return;
        }
        self.wrist_frame();
        panels.retain(|(id, _)| !self.surfaces[id].mount.hidden);
        self.place_hosts(panels);
        for (id, m) in panels.iter() {
            m.behind_portals
                .store(self.surfaces[id].layout.behind, std::sync::atomic::Ordering::Relaxed);
        }
        if self.physical.shown() {
            self.stack.sort_by_key(|id| {
                self.surfaces
                    .get(id)
                    .is_some_and(|s| s.layout.behind && s.mailbox.mask_active.load(std::sync::atomic::Ordering::Relaxed))
            });
        }
        if self.spatial.hidden {
            panels.retain(|(id, _)| *id == RESCUE);
            if panels.is_empty() {
                return;
            }
        }
        self.draw_pointers(panels);
    }

    pub(super) fn toolbar_preferences_begin(&self, ctx: &egui::Context, engaged: bool) {
        ctx.data_mut(|data| {
            data.remove_temp::<vr_workspace_file::Toolbar>(toolbar_preferences_id());
            if self.native_workspace
                && let Some(workspace) = &self.workspace
            {
                let id = toolbar_preferences_id();
                data.insert_temp(id, workspace.toolbar.clone());
                data.insert_temp(id.with("floor"), workspace.floor);
                data.insert_temp(id.with("arms"), workspace.arms);
                data.insert_temp(
                    id.with("joint-status"),
                    if engaged { self.joint_status } else { JointStatus::default() },
                );
                data.remove_temp::<physical::Physical>(id.with("physical"));
                if (!engaged
                    || self
                        .surfaces
                        .get(&VrWindowId(10))
                        .is_some_and(|s| s.layout.visibility == Visibility::Visible))
                    && self
                        .surfaces
                        .get(&PHYSICAL)
                        .is_none_or(|s| s.layout.visibility != Visibility::Visible)
                {
                    let mut page = self.physical.clone();
                    if !engaged {
                        page.tracking.head = None;
                        page.tracked = [false; 2];
                    }
                    data.insert_temp(id.with("physical"), page);
                }
                data.insert_temp(
                    id.with("presets"),
                    (self.presets.clone(), workspace.presets.keys().cloned().collect::<Vec<_>>()),
                );
                data.insert_temp(id.with("tracking"), [0, 1].map(|i| engaged && self.spatial.wrist_grip(i).is_some()));
            }
        });
    }

    pub(super) fn toolbar_preferences_end(&mut self, ctx: &egui::Context, window: &Window, engaged: bool) {
        let id = toolbar_preferences_id();
        if let Some((presets, action)) = ctx.data_mut(|d| d.remove_temp::<(PresetUi, Option<PresetAction>)>(id.with("edit"))) {
            self.presets = presets;
            self.pending_preset = action;
        }
        self.physical_page(ctx, window);
        let mut edited = ctx.data_mut(|data| data.remove_temp::<vr_workspace_file::Toolbar>(id));
        let floor = ctx.data_mut(|data| data.remove_temp::<FloorHeight>(id.with("floor")));
        let arms = ctx.data_mut(|data| data.remove_temp::<ArmSettings>(id.with("arms")));
        if let (Some(old), Some(next)) = (self.workspace.as_ref().map(|ws| ws.toolbar.interface), edited.as_mut())
            && old != next.interface
        {
            self.arc_settings(old, next);
            if old.curved != next.interface.curved {
                self.release(window);
                self.active = if next.interface.curved { WORKSPACE } else { MANAGER };
            }
        }
        if let Some(toolbar) = edited.as_mut()
            && let Some(old) = self.workspace.as_ref().map(|ws| ws.toolbar.notices.clone())
            && toolbar.notices != old
        {
            self.notice_edit(toolbar.notices.clone(), &old);
            toolbar.notices.place = None;
        }
        if let (Some(edited), Some(workspace)) = (edited, &mut self.workspace)
            && (workspace.toolbar != edited || floor.is_some_and(|f| f != workspace.floor) || arms.is_some_and(|a| a != workspace.arms))
        {
            if let Some(floor) = floor {
                workspace.floor = floor;
            }
            if let Some(arms) = arms {
                workspace.arms = arms;
            }
            if edited.wrist.anchor != workspace.toolbar.wrist.anchor
                && let Some(s) = self.surfaces.get_mut(&MANAGER)
            {
                s.layout.visibility = Visibility::Visible;
                let pin = edited.wrist.anchor == wrist::Anchor::Room;
                if s.layout.placement.pinned != pin {
                    spatial::toggle_pin(s, self.spatial.head);
                }
            }
            if edited.keyboard_scale != workspace.toolbar.keyboard_scale
                && let Some(s) = self.surfaces.get_mut(&KEYBOARD)
            {
                s.layout.geometry.metres = spatial::scaled(
                    s.layout.geometry.metres,
                    edited.keyboard_scale / workspace.toolbar.keyboard_scale.max(0.1),
                );
                spatial::apply(s);
            }
            if !engaged
                && edited.wrist.anchor != workspace.toolbar.wrist.anchor
                && let Some(layout) = self.layouts.get_mut(&MANAGER)
            {
                layout.placement.pinned = edited.wrist.anchor == wrist::Anchor::Room;
            }
            if edited.keyboard_scale != workspace.toolbar.keyboard_scale
                && let Some(layout) = self.layouts.get_mut(&KEYBOARD)
            {
                layout.geometry.metres = spatial::scaled([0.96, 0.54], edited.keyboard_scale);
            }
            #[cfg(windows)]
            let changes = edited
                .apps
                .iter()
                .filter_map(|(&slot, &setting)| {
                    (workspace.toolbar.apps.get(&slot) != Some(&setting)).then_some((VrWindowId(slot), setting))
                })
                .collect::<Vec<_>>();
            workspace.toolbar = edited;
            if !workspace.toolbar.controller.remember_camera {
                workspace.avatar_camera = None;
            }
            if let Some(s) = self.surfaces.get_mut(&KEYBOARD) {
                s.next = None;
            }
            if let Some(toolbar) = self.surfaces.get_mut(&MANAGER) {
                toolbar.next = None;
            }
            if let Err(error) = workspace.write(&Self::workspace_path()) {
                log::warn!("Could not save VR toolbar settings: {error}");
            }
            #[cfg(windows)]
            for (id, settings) in changes {
                self.app_action(window, apps::Action::Change(id, settings));
            }
        }
        if !engaged && let Some(action) = self.pending_preset.take() {
            self.preset(window, action)
        }
    }

    pub(super) fn portal_input(&mut self, paste: bool, keyboard: bool) -> Option<String> {
        if keyboard {
            self.attach_keyboard(TELEPORT)
        }
        if paste {
            return self.surfaces.get_mut(&TELEPORT)?.input.clipboard_text();
        }
        None
    }
    pub(super) fn near_m(&self) -> f32 {
        self.workspace
            .as_ref()
            .map_or(0.02, |ws| ws.toolbar.controller.near_cm.clamp(1., 10.) * 0.01)
    }
    pub(super) fn floor_height(&self) -> FloorHeight {
        self.workspace.as_ref().map_or_else(FloorHeight::default, |ws| ws.floor)
    }
    pub(super) fn flight_pose(&self) -> f32 {
        self.workspace.as_ref().map_or(1., |ws| ws.toolbar.flight_pose.clamp(0., 1.))
    }
    fn workspace_path() -> std::path::PathBuf {
        Self::version_path("vr-workspace.json")
    }
    fn version_path(name: &str) -> std::path::PathBuf {
        let old = crate::settings::Settings::path().with_file_name(name);
        Self::seed_version(old, name)
    }
    fn seed_version(old: std::path::PathBuf, name: &str) -> std::path::PathBuf {
        // New layout bindings refer to one desk. Keep the previous viewer's
        // per-profile layouts intact for immediate rollback.
        let workspace = name == "vr-workspace.json";
        let original = old.with_file_name(format!("108-{name}"));
        let path = if workspace {
            old.with_file_name("108-desk-vr-workspace.json")
        } else {
            original.clone()
        };
        let stage = old.with_file_name(format!("1071-{name}"));
        let wrist = old.with_file_name(format!("1061-{name}"));
        let dimensional = old.with_file_name(format!("106d-{name}"));
        let latest = old.with_file_name(format!("106-{name}"));
        let corrected = old.with_file_name(format!("107-{name}"));
        let prior = if workspace && original.exists() {
            original
        } else if stage.exists() {
            stage
        } else if corrected.exists() {
            corrected
        } else if wrist.exists() {
            wrist
        } else if dimensional.exists() {
            dimensional
        } else if latest.exists() {
            latest
        } else {
            old.with_file_name(format!("105-{name}"))
        };
        let legacy = !prior.exists();
        let old = if legacy { old } else { prior };
        if !path.exists()
            && let Ok(mut bytes) = std::fs::read(old)
        {
            if legacy
                && name == "vr-workspace.json"
                && let Ok(mut json) = serde_json::from_slice::<serde_json::Value>(&bytes)
                && let Some(slot) = json.pointer_mut("/workspace/last_used/10/detached")
            {
                *slot = serde_json::Value::Bool(true);
                if let Ok(updated) = serde_json::to_vec_pretty(&json) {
                    bytes = updated
                }
            }
            if crate::atomic_file::write(&path, &bytes).is_err() {
                log::warn!("XR layout seed failed");
            }
        }
        path
    }

    pub(super) fn save_workspace(&mut self) {
        let Some(workspace) = &mut self.workspace else { return };
        let last_used = vr_workspace_file::snapshot(
            self.layouts.iter().map(|(&id, layout)| (id, layout)).chain(
                self.surfaces
                    .iter()
                    .map(|(&id, surface)| (id, surface.temporary.as_ref().unwrap_or(&surface.layout))),
            ),
        );
        #[cfg(windows)]
        let apps_dirty = self.apps.dirty;
        #[cfg(not(windows))]
        let apps_dirty = false;
        let binding = self.physical.binding();
        if binding == workspace.toolbar.physical
            && last_used == workspace.last_used
            && !self.status.hud.dirty
            && !apps_dirty
            && !self.avatar_tools.dirty
        {
            return;
        }
        workspace.toolbar.physical = binding;
        let file = Workspace {
            last_used,
            ..workspace.clone()
        };
        match file.write(&Self::workspace_path()) {
            Ok(()) => {
                workspace.last_used = file.last_used;
                self.avatar_tools.dirty = false;
                self.status.hud.dirty = false;
                #[cfg(windows)]
                {
                    self.apps.dirty = false;
                }
            }
            Err(error) => log::warn!("Could not save VR workspace settings: {error}"),
        }
    }

    fn preset(&mut self, window: &Window, action: PresetAction) {
        if matches!(action, PresetAction::RecoverToolbar | PresetAction::RecoverAll) {
            self.recover_interface(window, matches!(action, PresetAction::RecoverAll));
            return;
        }
        self.save_workspace();
        let Some(mut next) = self.workspace.clone() else { return };
        self.presets.error = true;
        let name = self.presets.name.trim().to_owned();
        let Some(apply) = next.edit(action, &self.presets.picked, &name) else {
            self.presets.sync(&next);
            return;
        };
        if apply && !self.physical.compatible(next.toolbar.physical.as_ref()) {
            return;
        }
        if next.write(&Self::workspace_path()).is_err() {
            return;
        }
        self.presets.sync(&next);
        self.presets.error = false;
        self.presets.picked = match action {
            PresetAction::Rename | PresetAction::Duplicate | PresetAction::SaveNew => name,
            PresetAction::Delete | PresetAction::Previous | PresetAction::Defaults => next.current.clone(),
            _ => self.presets.picked.clone(),
        };
        if apply {
            self.physical.switch_layout(next.toolbar.physical.as_ref());
            self.release(window);
            self.layouts = next.last_used.iter().map(|(&id, l)| (VrWindowId(id), l.restore())).collect();
            self.native_changes.clear();
            self.surfaces.clear();
            self.stack.clear();
            self.restored.clear();
            self.floaters = Default::default();
            self.gear = None;
            self.keyboard = Default::default();
            self.status.hud = dashboard::Runtime::default();

            self.spatial.reset();
            self.recover.clear();
            self.foreground_notice = None;
            self.active = MANAGER;
            #[cfg(windows)]
            self.detach_apps();
        }
        self.workspace = Some(next);
    }

    pub(super) fn demo_message(&mut self, position: glam::Vec3, vr: bool) -> Option<aurora_net::NetEvent> {
        if self.sent >= self.demo_limit || !vr {
            self.next_message = None;
            return None;
        }
        let now = Instant::now();
        if now < *self.next_message.get_or_insert(now + Duration::from_secs(2)) {
            return None;
        }
        self.next_message = Some(now + Duration::from_secs(2));
        let event = crate::demo::chat_range::line(self.sent, position);
        self.sent = self.sent.wrapping_add(1);
        Some(event)
    }

    pub(super) fn snapshot(&mut self, world: &World, background: egui::Color32, ink: egui::Color32) -> Option<Arc<VrChatSnapshot>> {
        if !self.enabled {
            return None;
        }
        let now = Instant::now();
        if self.refresh_after.is_none_or(|after| now >= after) {
            self.refresh_after = Some(now + Duration::from_millis(250));
            let started = aurora_render::vr_chat_profile_enabled().then(Instant::now);
            let candidate = VrChatSnapshot {
                title: aurora_i18n::tr!("ui-chat-conversations-nearby-chat").to_owned(),
                background: egui::Color32::from_rgb(background.r(), background.g(), background.b()),
                foreground: ink,
                rows: world
                    .chat
                    .iter()
                    .rev()
                    .filter(|line| !line.blocked)
                    .take(200)
                    .map(|line| crate::ui::chat::vr_row(world, line))
                    .collect(),
            };
            let changed = self.snapshot.as_deref() != Some(&candidate);
            if changed {
                self.snapshot = Some(Arc::new(candidate));
            }
            if let Some(started) = started {
                log::info!(
                    "XR Nearby Chat snapshot: changed={changed} cpu_ms={:.3}",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
        }
        self.snapshot.clone()
    }
}

#[derive(Default)]
struct OfflineIm {
    rows: Vec<VrChatRow>,
    reply: Option<Instant>,
}

impl OfflineIm {
    fn line(&mut self, sender: &str, text: String, name_color: egui::Color32, ink: egui::Color32) {
        if self.rows.len() == 200 {
            self.rows.pop();
        }
        self.rows.insert(
            0,
            VrChatRow {
                prefix: format!("{sender}: "),
                text,
                name_color,
                text_color: ink,
                italic: false,
            },
        );
    }

    fn snapshot(&mut self, background: egui::Color32, foreground: egui::Color32) -> VrChatSnapshot {
        if self.rows.is_empty() || self.reply.is_some_and(|time| time <= Instant::now()) {
            self.reply = None;
            self.line(
                "Nova",
                aurora_i18n::tr!("ui-vr-im-demo-reply").to_owned(),
                egui::Color32::LIGHT_BLUE,
                foreground,
            );
        }
        VrChatSnapshot {
            title: aurora_i18n::tr!("ui-vr-im-demo-title").to_owned(),
            background: egui::Color32::from_rgb(background.r(), background.g(), background.b()),
            foreground,
            rows: self.rows.clone(),
        }
    }

    fn send(&mut self, text: String, ink: egui::Color32) {
        self.line("Aurora Demo", text, egui::Color32::LIGHT_GREEN, ink);
        self.reply = Some(Instant::now() + Duration::from_millis(450));
    }
}

struct Surface {
    content_alpha: f32,
    mount: wrist::Mount,
    layout: Layout,
    pointer: Option<egui::Pos2>,
    icons: crate::ui::icons::Icons,
    host_rendered: bool,
    fonts: Option<Option<u64>>,
    draft: String,
    snapshot: Option<Arc<VrChatSnapshot>>,
    context: egui::Context,
    input: egui_winit::State,
    menu: crate::ui::text_menu::TextMenu,
    mailbox: Arc<VrPanelMailbox>,
    next: Option<Instant>,
    arriving: bool,
    temporary: Option<Layout>,
    previous_pose: Option<([f32; 2], PanelPlacement)>,
    caption: Option<String>,
    host_context: Option<egui::Context>,
    last_shapes: Option<(f32, Vec<egui::epaint::ClippedShape>)>,
    window: winit::window::WindowId,
}

fn hosted_pixels_per_point(id: VrWindowId, geometry: &VrPanelGeometry) -> f32 {
    if id == WORKSPACE {
        geometry.text_scale
    } else if native_host(id) {
        geometry.pixels_per_point() * geometry.text_scale
    } else {
        geometry.pixels_per_point()
    }
}

fn reflow_host(id: VrWindowId) -> bool {
    id == WORKSPACE || native_host(id)
}
impl Layout {
    fn viewport(&self) -> [u32; 2] {
        self.logical
            .map(|size| size.map(|x| x.round() as u32))
            .unwrap_or(self.geometry.pixels)
    }
    fn point(&self, id: VrWindowId, raw: egui::Pos2) -> egui::Pos2 {
        let rect = window_rect(id, self);
        let native = self.geometry.rect();
        egui::pos2(raw.x * rect.width() / native.width(), raw.y * rect.height() / native.height())
    }
    fn edges(&self, id: VrWindowId, pos: egui::Pos2) -> Option<[bool; 2]> {
        if !reflow_host(id) {
            return None;
        }
        let rect = window_rect(id, self);
        let corner = pos.x >= rect.width() - 36. && pos.y >= rect.height() - 36.;
        let edges = [corner || pos.x >= rect.width() - 9., corner || pos.y >= rect.height() - 9.];
        (edges[0] || edges[1]).then_some(edges)
    }
    fn reflow(&mut self, delta: [f32; 2], axes: [bool; 2]) {
        let mut pixels = self.logical.unwrap_or(self.geometry.pixels.map(|x| x as f32));
        for i in 0..2 {
            if !axes[i] {
                continue;
            }
            let old = self.geometry.metres[i];
            let next = (old + delta[i]).clamp([0.38, 0.24][i], [2.8, 2.1][i]);
            let wanted = (pixels[i] * next / old).clamp([512., 320.][i], [4096., 3072.][i]);
            self.geometry.metres[i] = old * wanted / pixels[i];
            pixels[i] = wanted;
        }
        self.logical = Some(pixels);
    }
}
fn window_rect(id: VrWindowId, layout: &Layout) -> egui::Rect {
    let [width, height] = layout.viewport();
    let scale = hosted_pixels_per_point(id, &layout.geometry);
    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, height as f32) / scale)
}

impl Surface {
    fn publish_host(
        &mut self,
        ctx: &egui::Context,
        shapes: &[egui::epaint::ClippedShape],
        pixels_per_point: f32,
        textures: &egui::TexturesDelta,
        shadow: &super::egui_shadow::EguiShadow,
    ) {
        self.host_rendered = true;
        let unchanged = self
            .last_shapes
            .as_ref()
            .is_some_and(|(scale, previous)| *scale == pixels_per_point && previous == shapes);
        if unchanged && textures.is_empty() {
            return;
        }
        self.last_shapes = Some((pixels_per_point, shapes.to_vec()));
        let output = egui::FullOutput {
            shapes: shapes.to_vec(),
            pixels_per_point,
            textures_delta: Default::default(),
            ..Default::default()
        };
        let mut frame = VrPanelFrame::new(ctx, output);
        // Hosted content stays opaque. Only the explicit backing and chrome receive opacity.
        frame.opacity(self.content_alpha);
        frame.native_images(|id| shadow.panel_image(id));
        frame.fit_viewport(self.layout.viewport(), self.layout.geometry.pixels);
        self.mailbox.publish_complete(frame);
    }

    fn new(window: &Window, layout: Layout) -> Self {
        let context = egui::Context::default();
        let input = egui_winit::State::new(context.clone(), egui::ViewportId::ROOT, window, Some(1.0), None, None);
        let mailbox = Arc::new(VrPanelMailbox::with_geometry(layout.geometry.clone()));
        mailbox.set_position(layout.position);
        mailbox.set_placement(layout.placement);
        mailbox.set_pin_origin(layout.origin);
        Self {
            layout,
            content_alpha: 1.,
            mount: Default::default(),
            pointer: None,
            icons: Default::default(),
            host_rendered: false,
            fonts: None,
            draft: String::new(),
            snapshot: None,
            context,
            input,
            menu: Default::default(),
            mailbox,
            next: None,
            arriving: false,
            previous_pose: None,
            temporary: None,
            caption: None,
            host_context: None,
            last_shapes: None,
            window: window.id(),
        }
    }
}

impl State {
    #[cfg(not(windows))]
    pub(in crate::app) fn apps_owned(&self) -> bool {
        false
    }
    pub(super) fn engaged(&mut self, window: &Window, focused: bool, engaged: bool) {
        if !engaged || !focused {
            self.avatar_tools.cancel_input();
            self.spatial.manual_navigation = false;
            self.suspended();
        }
        if !engaged || self.surfaces.values().any(|surface| surface.window != window.id()) {
            if !self.surfaces.is_empty() || self.avatar_tools.dirty {
                self.save_workspace();
            }
            self.avatar_tools.leave();
            self.release(window);
            #[cfg(windows)]
            self.detach_apps();
            self.stack.clear();
            self.restored.clear();
            if !self.surfaces.is_empty()
                && let Some(ws) = &mut self.workspace
                && !ws.toolbar.notices.resume
            {
                ws.toolbar.notices.active = false;
                let _ = ws.write(&Self::workspace_path());
            }
            self.status = Status {
                delivery: std::mem::take(&mut self.status.delivery),
                ..Default::default()
            };
            self.spatial.reset();
            self.recover.clear();
            self.foreground_notice = None;
            for (id, surface) in std::mem::take(&mut self.surfaces) {
                let mut layout = surface.temporary.unwrap_or(surface.layout);
                layout.origin = if self.native_workspace {
                    None
                } else {
                    surface.mailbox.pin_origin()
                };
                if !matches!(id, POPUP | GEAR | RESCUE | SIGNOUT) {
                    self.layouts.insert(id, layout);
                }
            }
        } else if !focused {
            self.release(window);
        }
    }

    fn ensure_surface(&mut self, window: &Window, id: VrWindowId) {
        let manager_position = self.manager_position;
        if self
            .layouts
            .get(&id)
            .is_some_and(|layout| layout.visibility == Visibility::Visible || layout.detached)
        {
            self.restored.insert(id);
        }
        self.surfaces.entry(id).or_insert_with(|| {
            let arriving = self.native_workspace
                && !matches!(id, MANAGER | KEYBOARD | POPUP | PROMPTS)
                && self.layouts.get(&id).is_none_or(|l| {
                    !l.placement.pinned && l.visibility == Visibility::Closed && !l.detached && !app_panel(id) && !dashboard::panel(id)
                });
            let layout = self.layouts.remove(&id).unwrap_or_else(|| {
                let mut layout = default_layout(id, manager_position);
                if self.native_workspace && id == MANAGER {
                    layout.position = [0.0, 0.67];
                    layout.geometry.metres = [0.94, 0.25];
                    layout.geometry.pixels = [1920, 540];
                }
                if self.native_workspace && id == WORKSPACE {
                    // Size only a new workspace. Closed windows still own their
                    // room pin, physical geometry and logical desktop size.
                    layout.geometry.metres = [0.95, 0.59];
                    layout.geometry.pixels = [1440, 900];
                    layout.position = [0., 0.];
                }
                layout
            });
            let mut layout = layout;
            if self.native_workspace {
                standalone(id, &mut layout);
            }
            if self.native_workspace && id == MANAGER {
                // Old default height is clamped to 0.16 m when restored from disk.
                layout.visibility = Visibility::Visible;
                if layout.geometry.metres == [0.82, 0.15] || layout.geometry.metres == [0.82, 0.16] {
                    layout.geometry.metres = [0.94, 0.25];
                }
                layout.geometry.pixels = [1920, 540];
            }
            #[cfg(windows)]
            if app_panel(id)
                && let Some(settings) = self.workspace.as_ref().and_then(|ws| ws.toolbar.apps.get(&id.0))
            {
                layout.geometry.pixels = settings.resolution();
            }
            if arriving && let Some(ws) = self.workspace.as_ref() {
                layout.opacity = ws.toolbar.opacity_new.clamp(0.2, 1.)
            }
            let mut surface = Surface::new(window, layout);
            surface.arriving = arriving;
            if app_panel(id) {
                surface.mailbox.mark_capture()
            }
            if (reflow_host(id)
                || surface.layout.opacity < 1.
                || app_panel(id)
                || matches!(id, MANAGER | MORE | KEYBOARD)
                || dashboard::panel(id))
                && self.native_workspace
            {
                surface.mailbox.enable_alpha();
            }
            surface
        });
    }

    fn recover_interface(&mut self, window: &Window, all: bool) {
        let until = Instant::now() + Duration::from_secs(4);
        self.recovery_note = Some((aurora_i18n::tr!("lx-toolbar-ok"), until));
        #[cfg(windows)]
        self.apps.home();
        self.release(window);
        self.spatial.hidden = false;
        // A desktop rescue is a temporary override. Never rewrite the selected wrist.
        if self
            .workspace
            .as_ref()
            .is_some_and(|ws| matches!(ws.toolbar.wrist.anchor, wrist::Anchor::Left | wrist::Anchor::Right))
            && !all
            && !self.surfaces.is_empty()
        {
            self.ensure_surface(window, MANAGER);
            let toolbar = self.surfaces.get_mut(&MANAGER).unwrap();
            toolbar.layout.visibility = Visibility::Visible;
            toolbar.mount.recall_until = Some(until);
            toolbar.next = None;
            self.raise(MANAGER);
            return;
        }
        if self.surfaces.is_empty() {
            let ids: Vec<_> = self.layouts.keys().copied().collect();
            for id in ids.into_iter().chain([MANAGER]) {
                let l = self.layouts.entry(id).or_insert_with(|| default_layout(id, [0., 0.]));
                if id == MANAGER {
                    l.visibility = Visibility::Visible;
                    l.position = [0., l.geometry.drop + 0.14];
                    l.placement = Default::default();
                } else if all && l.visibility == Visibility::Visible && !l.placement.pinned {
                    l.position = [0., l.geometry.drop];
                    l.placement = Default::default();
                }
            }
            self.save_workspace();
            return;
        }
        if all {
            let targets: Vec<_> = self
                .surfaces
                .iter()
                .filter_map(|(&id, s)| {
                    (s.layout.visibility == Visibility::Visible
                        && !matches!(id, MANAGER | KEYBOARD | POPUP)
                        && (s.layout.detached || !native_host(id)))
                    .then_some(id)
                })
                .collect();
            for id in targets {
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.temporary.get_or_insert_with(|| s.layout.clone());
                }
                self.recenter(id)
            }
        }
        self.ensure_surface(window, MANAGER);
        if let Some(s) = self.surfaces.get_mut(&MANAGER) {
            s.mount.recall_until = Some(until);
            s.temporary.get_or_insert_with(|| s.layout.clone());
        }
        self.recenter(MANAGER);
        self.active = MANAGER;
        self.raise(MANAGER);
        #[cfg(windows)]
        if self.apps.owns() {
            self.open_apps(window);
        }
    }
    fn summon_one(&mut self, id: VrWindowId) {
        if id == hosts::appearance_id() && !self.floaters.contains_key(&id) {
            self.status.pending_recall = Some(id);
            self.toolbar_command = Some("xr_appearance_open");
            return;
        }
        if id == hosts::build_id() && !self.floaters.contains_key(&id) {
            self.status.pending_recall = Some(id);
            self.toolbar_command = Some("xr_build_open");
            return;
        }
        if native_host(id)
            && let Some(s) = self.surfaces.get_mut(&id)
        {
            s.temporary.get_or_insert_with(|| s.layout.clone());
            s.layout.detached = true;
        }
        self.reveal_hud_for_recall(id);
        self.bring_here(id);
        if let Some(s) = self.surfaces.get_mut(&id) {
            s.layout.placement.depth = (s.layout.geometry.metres[0] * 0.83).clamp(1., 2.) - s.layout.geometry.distance;
            s.layout.position = [0., s.layout.geometry.drop - 0.08];
            spatial::toggle_pin(s, self.spatial.head);
            s.arriving = false;
        }
    }
    fn bring_here(&mut self, id: VrWindowId) {
        let target = if native_host(id) && self.surfaces.get(&id).is_some_and(|s| !s.layout.detached) {
            WORKSPACE
        } else {
            id
        };
        if native_host(id) {
            self.show_native(id);
        }
        if let Some(s) = self.surfaces.get_mut(&target) {
            s.temporary.get_or_insert_with(|| s.layout.clone());
            s.layout.visibility = Visibility::Visible;
            s.layout.world = None;
            s.layout.placement = Default::default();
            s.layout.position = [0., s.layout.geometry.drop];
            s.layout.origin = None;
            s.mailbox.set_pin_origin(None);
            spatial::apply(s);
            s.arriving = false;
            s.next = None;
            s.last_shapes = None;
            self.recover.retain(|item| *item != target);
            self.raise(target);
        }
    }
    fn recenter(&mut self, id: VrWindowId) {
        if let Some(s) = self.surfaces.get_mut(&id) {
            if id != MANAGER {
                s.previous_pose.get_or_insert((s.layout.position, s.layout.placement));
            }
            s.arriving = !matches!(id, MANAGER | KEYBOARD | POPUP);
            s.layout.position = [0., s.layout.geometry.drop + if id == MANAGER { 0.14 } else { 0. }];
            s.layout.world = None;
            s.layout.placement = Default::default();
            s.layout.visibility = Visibility::Visible;
            spatial::apply(s);
            s.next = None;
            self.recover.push(id);
        }
    }

    pub(super) fn mode(&self) -> Mode {
        self.router.mode()
    }

    pub(super) fn toggle_key(&mut self, key: &KeyEvent) -> bool {
        self.enabled
            && (self.modifiers == egui::Modifiers::NONE || self.native_workspace && self.modifiers == egui::Modifiers::SHIFT)
            && (self.native_workspace && self.modifiers.shift
                || self.spatial.hidden
                || self
                    .surfaces
                    .values()
                    .any(|surface| surface.mailbox.ready() || surface.mailbox.view_pose().is_some()))
            && self.router.toggle(key)
    }

    pub(super) fn switch(&mut self, window: &Window) {
        self.spatial.manual_navigation = false;
        if self.spatial.hidden && !self.modifiers.shift {
            self.toggle_all(window);
            return;
        }
        if self.native_workspace && self.modifiers.shift {
            self.emergency(window);
            return;
        }
        if self.mode() == Mode::Interface {
            self.release(window);
            self.spatial.manual_navigation = true;
            if self.surfaces.get(&MANAGER).is_some_and(|surface| !surface.mailbox.ready()) {
                self.active = MANAGER;
            }
            return;
        }
        if window
            .set_cursor_grab(CursorGrabMode::Confined)
            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Locked))
            .is_err()
        {
            log::warn!("XR interface: window system could not confine the mouse");
            return;
        }
        window.set_cursor_visible(false);
        if !self.native_workspace && !self.window_in_view(MANAGER) {
            self.recenter(MANAGER);
        }
        if let Some(manager) = self.surfaces.get_mut(&MANAGER) {
            manager.layout.visibility = Visibility::Visible;
        }
        if !self.window_in_view(self.active) {
            self.active = MANAGER;
        }
        if self.native_workspace {
            self.raise(self.active);
        }
        self.begin_input(None);
    }

    fn window_in_view(&self, id: VrWindowId) -> bool {
        self.surfaces.get(&id).is_some_and(|surface| {
            surface.layout.visibility == Visibility::Visible
                && surface.mailbox.ready()
                && surface
                    .mailbox
                    .view_pose()
                    .is_some_and(|(point, _)| point.z < -0.05 && (point.x / point.z).abs() < 0.78 && (point.y / point.z).abs() < 0.70)
        })
    }

    fn begin_input(&mut self, initial: Option<egui::Pos2>) {
        let rect = self.surfaces.get(&self.active).map_or_else(
            || VrPanelGeometry::from_env().rect(),
            |surface| window_rect(self.active, &surface.layout),
        );
        let center = self.router.begin(rect);
        let moved = match initial {
            Some(pos) => self.router.set_cursor(Some(pos)),
            None if self.native_workspace && !self.spatial.gaze_hover() => self.router.set_cursor(None),
            None => center,
        };
        if let Some((point, _)) = self.surfaces.get(&self.active).and_then(|s| s.mailbox.view_pose())
            && point.z < -0.05
        {
            self.aim = egui::vec2(point.x, point.y) / -point.z;
        }
        if let Some(surface) = self.surfaces.get_mut(&self.active) {
            surface.next = None;
            surface
                .context
                .memory_mut(|memory| memory.request_focus(egui::Id::unique("vr-nearby-draft")));
            surface.input.egui_input_mut().events.push(moved);
        }
        log::info!("XR interface input active");
    }

    pub(super) fn release(&mut self, window: &Window) {
        self.spatial.world_click = false;
        self.spatial.last_mouse = None;
        self.spatial.mouse_gate = Default::default();
        #[cfg(windows)]
        self.apps.release_buttons();
        if self.mode() == Mode::Navigation {
            return;
        }
        self.spatial.cancel();
        self.keyboard.owner = None;
        self.keyboard.editing = None;
        self.router.end();
        self.status.resize = None;
        self.dragging = None;
        let _ = window.set_cursor_grab(CursorGrabMode::None);
        window.set_cursor_visible(true);
        window.set_ime_allowed(false);
        if let Some(surface) = self.surfaces.get_mut(&self.active) {
            surface.next = None;
            let raw = surface.input.egui_input_mut();
            raw.events.clear();
            if reflow_host(self.active) {
                raw.events.push(egui::Event::PointerGone);
            } else {
                self.router.cancel_pointer(&mut raw.events);
            }
            surface.menu = Default::default();
            surface.context.memory_mut(|memory| {
                if let Some(id) = memory.focused() {
                    memory.surrender_focus(id);
                }
            });
        }
        log::info!("XR navigation input active");
    }

    pub(super) fn focus_lost(&mut self, window: &Window) {
        self.release(window);
        self.router.lost_desktop_focus();
        self.modifiers = egui::Modifiers::NONE;
    }

    // Device adapters can supply either a mouse-derived ray or an XR aim ray.
    fn hit(&self, origin: glam::Vec3, direction: glam::Vec3) -> Option<(VrWindowId, egui::Pos2)> {
        self.stack
            .iter()
            .copied()
            .chain(self.surfaces.keys().copied().filter(|id| !self.stack.contains(id)))
            .filter(|id| self.status.question.is_none() || matches!(*id, POPUP | RESCUE | SIGNOUT))
            .find_map(|id| {
                let surface = self.surfaces.get(&id)?;
                if !spatial::available(surface, self.spatial.scene.sample)
                    || !self.active_hud_panel(id)
                    || self.spatial.hidden && id != RESCUE
                    || surface.mount.hidden
                    || surface.layout.visibility != Visibility::Visible
                    || !surface.mailbox.ready()
                {
                    return None;
                }
                let (center, rotation) = surface.mailbox.view_pose()?;
                surface
                    .hit_point(origin, direction, center, rotation)
                    .filter(|p| !dashboard::panel(id) || p.y <= if id == DASH { 82. } else { 54. })
                    .filter(|point| {
                        !surface.layout.behind
                            || !surface.mailbox.mask_active.load(std::sync::atomic::Ordering::Relaxed)
                            || !self.physical.occludes(*point, &surface.hit_geometry(), center, rotation)
                    })
                    .map(|point| (id, surface.layout.point(id, point)))
            })
    }

    fn hover(&self) -> Option<(VrWindowId, egui::Pos2)> {
        if let Some(hit) = self.locked_hit() {
            return Some(hit);
        }
        let (origin, direction) = self.current_ray();
        self.hit(origin, direction)
    }

    fn update_pointer(&mut self, mouse_event: bool) {
        if self.router.pointer_captured() || self.dragging.is_some() || self.spatial.busy() {
            return;
        }
        let position = self
            .hover()
            .filter(|(index, _)| *index == self.active)
            .map(|(_, position)| position);
        let position = if self.native_workspace && !mouse_event {
            self.spatial.passive_hover(self.router.cursor(), position)
        } else {
            position
        };
        if self.router.cursor() == position {
            return;
        }
        let event = self.router.set_cursor(position);
        if let Some(surface) = self.surfaces.get_mut(&self.active) {
            let events = &mut surface.input.egui_input_mut().events;
            if matches!(events.last(), Some(egui::Event::PointerMoved(_) | egui::Event::PointerGone)) {
                events.pop();
            }
            events.push(event);
        }
    }

    // Hover has no keyboard ownership. Only a deliberate press or a wheel
    // over a panel enters its input router. Leave navigation keys untouched
    // when a mouse merely crosses the view.
    pub(super) fn auto_press(&mut self, event: &WindowEvent) -> bool {
        if !self.native_workspace
            || self.surfaces.is_empty()
            || self.spatial.hidden
            || self.spatial.manual_navigation
            || self.mode() != Mode::Navigation
            || self.spatial.busy()
            || self.apps_owned()
            || self.editing_physical()
        {
            return false;
        }
        match event {
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left | winit::event::MouseButton::Right,
                ..
            } => {}
            WindowEvent::MouseWheel { .. } => {}
            _ => return false,
        }
        self.spatial.hand = None;
        self.spatial.last_mouse = Some(Instant::now());
        let hit = self.hover();
        if hit.is_none() && matches!(event, WindowEvent::MouseWheel { .. }) {
            return false;
        }
        self.spatial.world_click = hit.is_none();
        if let Some((id, _)) = hit {
            self.active = id;
            self.raise(id);
        }
        true
    }
    pub(super) fn capture_mouse(&mut self, window: &Window) {
        let _ = window
            .set_cursor_grab(CursorGrabMode::Confined)
            .or_else(|_| window.set_cursor_grab(CursorGrabMode::Locked));
        window.set_cursor_visible(false);
        let rect = self
            .surfaces
            .get(&self.active)
            .map_or_else(|| VrPanelGeometry::from_env().rect(), |s| window_rect(self.active, &s.layout));
        self.router.begin(rect);
        self.router.set_cursor(None);
        self.update_pointer(true);
    }
    pub(super) fn motion(&mut self, delta: (f64, f64), auto: bool) -> bool {
        let navigating = self.mode() == Mode::Navigation;
        if navigating
            && (!auto || !self.native_workspace || self.spatial.hidden || self.surfaces.is_empty() || self.spatial.manual_navigation)
        {
            return false;
        }
        if !delta.0.is_finite() || !delta.1.is_finite() {
            return true;
        }
        if self.spatial.busy() && !self.spatial.scene.mouse_edit() {
            return true;
        }
        if delta.0.abs() + delta.1.abs() < 0.01 {
            return true;
        }
        let now = Instant::now();
        let ours = self.spatial.hand.is_none()
            && (self.router.pointer_captured() || self.spatial.last_mouse.is_some_and(|t| now.duration_since(t).as_secs_f32() < 0.25));
        if !ours && !self.spatial.mouse_gate.intent(delta, now) {
            return true;
        }
        self.spatial.last_mouse = Some(now);
        self.spatial.hand = None;
        if navigating {
            self.aim += egui::vec2(delta.0 as f32, -delta.1 as f32) * 0.0007;
            self.bound_mouse();
            return true;
        }
        if let Some(owner) = self.dragging {
            if let Some(surface) = self.surfaces.get_mut(&owner) {
                let layout = &mut surface.layout;
                if let Some((_, edges)) = self.status.resize.filter(|(id, _)| *id == owner) {
                    layout.reflow([delta.0 as f32 * 0.002, delta.1 as f32 * 0.002], edges);
                    surface.mailbox.set_size(layout.geometry.metres);
                    surface.last_shapes = None;
                } else if self.modifiers.shift {
                    layout.placement.yaw = (layout.placement.yaw + delta.0 as f32 * 0.004).clamp(-1.1, 1.1);
                } else if self.modifiers.ctrl {
                    layout.placement.depth = (layout.placement.depth + delta.1 as f32 * 0.002)
                        .clamp(0.65 - layout.geometry.distance, 4.0 - layout.geometry.distance);
                } else if self.modifiers.alt && reflow_host(owner) {
                    layout.reflow([delta.0 as f32 * 0.002, delta.1 as f32 * 0.002], [true, true]);
                    surface.mailbox.set_size(layout.geometry.metres);
                    surface.last_shapes = None;
                } else if self.modifiers.alt && app_panel(owner) {
                    layout.geometry.metres =
                        spatial::scaled(layout.geometry.metres, 1. + delta.0 as f32 * 0.002 / layout.geometry.metres[0]);
                    surface.mailbox.set_size(layout.geometry.metres);
                } else if self.modifiers.alt {
                    let [width, height] = layout.geometry.metres;
                    layout.geometry.metres = [
                        (width + delta.0 as f32 * 0.002).clamp(0.3, 4.),
                        (height + delta.1 as f32 * 0.002).clamp(0.16, 3.),
                    ];
                    surface.mailbox.set_size(layout.geometry.metres);
                } else {
                    layout.position = move_window(layout.position, delta, layout.geometry.drop);
                }
                spatial::edit_world(layout, self.spatial.scene.sample);
                surface.mailbox.set_position(layout.position);
                surface.mailbox.set_placement(layout.placement);
                if let Some(point) = self.router.cursor() {
                    let rect = window_rect(owner, layout);
                    let [w, h] = layout.geometry.metres;
                    let (center, rotation) = vr_placement::pose(layout);
                    let mut at =
                        center + rotation * glam::Vec3::new((point.x / rect.width() - 0.5) * w, (0.5 - point.y / rect.height()) * h, 0.);
                    if layout.placement.pinned {
                        let inv = self.spatial.head.inverse();
                        at = inv.position + inv.rotation * at;
                    }
                    if at.z < -0.05 {
                        self.aim = egui::vec2(at.x, at.y) / -at.z;
                    }
                }
            }
        } else {
            self.aim += egui::vec2(delta.0 as f32, -delta.1 as f32) * 0.0007;
            self.bound_mouse();
            if self.router.pointer_captured() {
                // Match the ray used for hover and release on tilted, scaled
                // and curved panels. Outside the bounds keep the same owner.
                let projected = self.hover().filter(|(id, _)| *id == self.active).map(|(_, pos)| pos);
                if let Some(surface) = self.surfaces.get_mut(&self.active)
                    && let Some(event) = self.router.motion(window_rect(self.active, &surface.layout), delta, projected)
                {
                    surface.input.egui_input_mut().events.push(event);
                }
            } else {
                self.update_pointer(true);
            }
        }
        true
    }

    pub(super) fn event(&mut self, window: &Window, event: &WindowEvent, alt_text: Option<String>) -> bool {
        // A late up must not switch the pointer away from a newly focused hand.
        if self.router.cancelled_release(event) {
            return true;
        }
        let interface = self.mode() == Mode::Interface;
        if self.spatial.scene.mouse_edit()
            && matches!(
                event,
                WindowEvent::MouseInput {
                    button: winit::event::MouseButton::Right,
                    state: winit::event::ElementState::Pressed,
                    ..
                }
            )
        {
            self.spatial.scene.cancel_edit();
            return true;
        }
        if matches!(event, WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. }) {
            if self.spatial.busy() && !self.spatial.scene.mouse_edit() {
                return true;
            }
            self.spatial.last_mouse = Some(Instant::now());
            self.spatial.hand = None;
            if interface {
                self.update_pointer(true);
            }
        }
        if matches!(
            event,
            WindowEvent::MouseInput {
                state: winit::event::ElementState::Released,
                button: winit::event::MouseButton::Left,
                ..
            }
        ) {
            self.status.resize = None;
            self.dragging = None;
        }
        let (keyboard, to_editor) = match event {
            WindowEvent::KeyboardInput { event, .. } => self.router.key(event.physical_key, event.state, event.repeat),
            WindowEvent::ModifiersChanged(_) | WindowEvent::Ime(_) => (interface, interface),
            _ => (false, false),
        };
        if let WindowEvent::ModifiersChanged(changed) = event {
            let state = changed.state();
            self.modifiers = egui::Modifiers {
                alt: state.alt_key(),
                ctrl: state.control_key(),
                shift: state.shift_key(),
                mac_cmd: cfg!(target_os = "macos") && state.super_key(),
                command: if cfg!(target_os = "macos") {
                    state.super_key()
                } else {
                    state.control_key()
                },
            };
        }
        // The first secondary press belongs to the window under the mouse
        // just like a primary press. Only primary presses can resize chrome.
        if interface
            && !self.router.pointer_captured()
            && let WindowEvent::MouseInput {
                state: winit::event::ElementState::Pressed,
                button: button @ (winit::event::MouseButton::Left | winit::event::MouseButton::Right),
                ..
            } = event
        {
            let primary = *button == winit::event::MouseButton::Left;
            #[cfg(windows)]
            self.viewer_click(window, self.hover().map(|(id, _)| id));
            if let Some((index, position)) = self.hover() {
                if primary
                    && self.spatial.hand.is_none()
                    && !self.spatial.busy()
                    && !self.fixed(index)
                    && let Some(edges) = self.surfaces[&index].layout.edges(index, position)
                {
                    self.status.resize = Some((index, edges));
                    if index == KEYBOARD {
                        self.keyboard.manual = true;
                    }
                    self.dragging = Some(index);
                    self.raise(index);
                    self.router.capture_press(winit::event::MouseButton::Left);
                    return true;
                }
                if index != self.active && !self.transfer_pointer(window, index, position) {
                    let aim = self.aim;
                    self.active = index;
                    self.raise(index);
                    if window
                        .set_cursor_grab(CursorGrabMode::Confined)
                        .or_else(|_| window.set_cursor_grab(CursorGrabMode::Locked))
                        .is_err()
                    {
                        return true;
                    }
                    window.set_cursor_visible(false);
                    self.begin_input(Some(position));
                    self.spatial.last_mouse = Some(Instant::now());
                    self.aim = aim;
                    // Deliver this same press to the new owner below.
                }
            } else {
                if self.native_workspace && self.spatial.hand.is_none() {
                    let ray = self.current_ray();
                    if primary {
                        self.spatial.scene.request(ray, false);
                    } else {
                        self.spatial.scene.secondary(ray);
                    }
                }
                self.router.capture_press(*button);
                return true;
            }
        }
        let (mouse, pointer) = self.router.mouse(event, self.modifiers);
        if !interface
            && matches!(event, WindowEvent::ModifiersChanged(_))
            && let Some(surface) = self.surfaces.get_mut(&self.active)
        {
            let _ = surface.input.on_window_event(window, event);
        }
        let recipient = if to_editor { self.focus_id() } else { self.active };
        #[cfg(windows)]
        if interface && to_editor && !app_panel(recipient) && self.keyboard_missing() {
            return true;
        }
        if let Some(surface) = self.surfaces.get_mut(&recipient).filter(|_| interface) {
            if to_editor {
                if let Some(text) = alt_text {
                    surface.input.egui_input_mut().events.push(egui::Event::Text(text));
                } else {
                    let _ = surface.input.on_window_event(window, event);
                    if matches!(event, WindowEvent::KeyboardInput { .. }) {
                        surface.next = None;
                        click::trace(|| {
                            format!(
                                "physical input host={} editing={} text_event={}",
                                recipient.0,
                                self.keyboard.editing == Some(recipient),
                                surface.input.egui_input().events.iter().any(|e| matches!(e, egui::Event::Text(_)))
                            )
                        });
                    }
                }
            }
            if let Some(pointer) = pointer {
                surface.input.egui_input_mut().events.push(pointer);
            }
        }
        if self.spatial.world_click
            && !self.router.pointer_captured()
            && matches!(
                event,
                WindowEvent::MouseInput {
                    state: winit::event::ElementState::Released,
                    ..
                }
            )
        {
            self.release(window);
            self.spatial.last_mouse = Some(Instant::now());
        }
        keyboard || mouse
    }

    #[cfg(target_os = "windows")]
    pub(super) fn alt_text(&self, key: &KeyEvent) -> Option<String> {
        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
        let surface = self.surfaces.get(&self.focus_id())?;
        let mods = self.modifiers;
        if self.mode() != Mode::Interface
            || key.state != winit::event::ElementState::Pressed
            || !mods.ctrl
            || !mods.alt
            || !(surface.context.text_edit_focused() || self.keyboard.editing == Some(self.focus_id()))
        {
            return None;
        }
        let text = key.text_with_all_modifiers()?;
        let base = key.key_without_modifiers();
        (Some(text) != base.to_text() && !text.is_empty() && text.chars().all(|c| !c.is_control())).then(|| text.to_owned())
    }

    pub(super) fn frame(
        &mut self,
        window: &Window,
        world: &mut World,
        palette: &crate::theme::Palette,
        binds: &crate::keybinds::KeyBindings,
        native: &egui::Context,
        demo: bool,
    ) -> (Panels, Option<crate::ui::chat::OutgoingChat>) {
        if !self.enabled {
            return (Vec::new(), None);
        }
        // The independent native Conversations view already owns its rows.
        // Snapshot the transcript only for the older standalone chat demo.
        let nearby = if self.native_workspace {
            None
        } else {
            self.snapshot(world, palette.panel, palette.ink)
        };
        let now = Instant::now();
        if !self.native_workspace {
            self.ensure_surface(window, NEARBY);
        }
        let starting = !self.surfaces.contains_key(&MANAGER);
        self.ensure_surface(window, MANAGER);
        if starting
            && self.surfaces[&MANAGER].layout.placement.pinned
            && self
                .workspace
                .as_ref()
                .is_some_and(|w| matches!(w.toolbar.wrist.anchor, wrist::Anchor::Head))
            && let Some(ws) = &mut self.workspace
        {
            ws.toolbar.wrist.anchor = wrist::Anchor::Room;
        }
        if self.native_workspace {
            let first = !self.surfaces.contains_key(&WORKSPACE);
            self.ensure_surface(window, WORKSPACE);
            self.update_arc(first);
            self.ensure_surface(window, MORE);
            self.ensure_surface(window, KEYBOARD);
            self.popup_cleanup(window);
            #[cfg(windows)]
            {
                if first {
                    self.load_apps(window);
                }
                self.apps_tick(window);
                if first && std::env::var_os("AURORA_VR_REHEARSAL").is_some() {
                    self.app_action(window, apps::Action::Performance);
                }
                if first && self.layouts.contains_key(&APPS) {
                    self.ensure_surface(window, APPS);
                }
            }
            self.ensure_surface(window, PROMPTS);
            self.ensure_surface(window, DASH);
            self.ensure_surface(window, SELECTOR);
            self.ensure_surface(window, PHYSICAL);
            self.sync_huds(window);
            if let Some(ws) = &self.workspace {
                let requested = self.status.inbox(world, &ws.toolbar);
                if let Some(surface) = self.surfaces.get_mut(&PROMPTS)
                    && notices::auto_present(&mut surface.layout, requested && !self.spatial.hidden)
                {
                    surface.arriving = false;
                    surface.next = None;
                    self.status.filter = 0;
                }
            }
            if first && self.active == NEARBY {
                self.active = WORKSPACE;
            }
            for (id, _) in NATIVE_WINDOWS {
                let initial = !self.surfaces.contains_key(&id);
                self.ensure_surface(window, id);
                if initial {
                    self.host_presentation(id);
                    self.native_changes
                        .insert(id, self.surfaces[&id].layout.visibility == Visibility::Visible);
                }
            }
        }
        if demo && !self.native_workspace {
            self.ensure_surface(window, TEST);
            if self.offline_im_enabled {
                self.ensure_surface(window, IM);
            }
        }
        if let Some(surface) = self.surfaces.get_mut(&IM)
            && (surface.snapshot.is_none() || self.im.reply.is_some_and(|time| time <= now))
        {
            surface.snapshot = Some(Arc::new(self.im.snapshot(palette.panel, palette.ink)));
            surface.next = None;
        }
        if self.mode() == Mode::Interface {
            self.bound_mouse();
            self.update_pointer(false);
        }
        let hover = (self.mode() == Mode::Interface
            && !self.spatial.cursor_visible()
            && self.dragging.is_none()
            && !self.router.pointer_captured())
        .then(|| self.hover())
        .flatten();
        let entries: Vec<_> = self
            .surfaces
            .iter()
            .filter(|(id, _)| **id != MANAGER && **id != GEAR && **id != POPUP && !app_panel(**id) && (id.0 < 100 || native_host(**id)))
            .map(|(id, surface)| {
                (
                    *id,
                    surface
                        .caption
                        .as_deref()
                        .map_or_else(|| std::borrow::Cow::Borrowed(title(*id)), |t| std::borrow::Cow::Owned(t.to_owned())),
                    surface.layout.visibility,
                    if native_host(*id) && !surface.layout.detached {
                        self.tools_visible()
                    } else {
                        surface.mailbox.ready() && self.window_in_view(*id)
                    },
                    surface.layout.detached,
                )
            })
            .collect();
        let mut toolbar = self
            .workspace
            .as_ref()
            .map(|workspace| workspace.toolbar.clone())
            .unwrap_or_default();
        if self.native_workspace
            && let Some(manager) = self.surfaces.get_mut(&MANAGER)
        {
            let px = strip::pixels(&toolbar);
            if px != manager.layout.geometry.pixels {
                let mut layout = manager.layout.clone();
                layout.geometry.pixels = px;
                *manager = Surface::new(window, layout);
                manager.mailbox.enable_alpha();
            }
            if toolbar.compact {
                toolbar.button_size = toolbar.button_size.min(72.);
            }
        }
        if let Some(manager) = self.surfaces.get(&MANAGER) {
            toolbar.button_size *= manager.layout.geometry.text_scale;
        }
        let recovery_rows = if self.surfaces.get(&MORE).is_some_and(|s| s.layout.visibility == Visibility::Visible) {
            self.recovery_rows()
        } else {
            Vec::new()
        };
        let mut task = None;
        let mut changed_toolbar = false;
        let mut manager_action = None;
        let mut detach = None;
        let mut preset_action = self.pending_preset.take();
        let notice = self
            .recovery_note
            .filter(|(_, until)| *until > now)
            .map(|(t, _)| t.to_owned())
            .or_else(|| {
                self.foreground_notice
                    .filter(|(_, until)| *until > now)
                    .map(|(id, _)| format!("{} · {}", title(id), aurora_i18n::tr!("ui-vr-in-front")))
            });
        let notice = notice.or_else(|| {
            self.status
                .delivery
                .preview
                .map(|(label, _)| format!("{label} · {}", self.status.unread))
        });
        let mut virtual_keys = Vec::new();
        let mut keyboard_closed = false;
        let mut toolbar_pick = None;
        let original_arms = self.arm_settings();
        let mut wrist_arms = original_arms;
        let editing_before = self.editing_physical();
        let windows_owner = self.apps_owned();
        #[cfg(windows)]
        let keyboard_away = self.keyboard_missing();
        #[cfg(not(windows))]
        let keyboard_away = false;
        let notice = if keyboard_away {
            Some(aurora_i18n::tr!("lx-focus-retry").to_owned())
        } else {
            notice
        };
        let prompt_in_view = self.window_in_view(PROMPTS);
        let mut prompt_editing = None;
        if demo && starting && std::env::var_os("AURORA_DEMO_XR_REQUESTS").is_some() {
            demo_requests(&mut world.notifications);
        }
        let paint_inbox = self.prompt_surface()
            && !self.spatial.hidden
            && self.surfaces.get(&PROMPTS).is_some_and(|s| {
                self.active == PROMPTS
                    || self.keyboard.owner == Some(PROMPTS)
                    || hover.is_some_and(|(id, _)| id == PROMPTS)
                    || !s.input.egui_input().events.is_empty()
                    || s.next.is_none_or(|next| next <= now)
            });
        let mut prompt_ui = if paint_inbox {
            world
                .notifications
                .list
                .iter()
                .filter(|n| !n.transient || n.interactive())
                .cloned()
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        #[cfg(windows)]
        let mut app_action = None;
        let mut key_target = None;
        let mut gear_open = None;
        let mut gear_edit = None;
        let mut hud_action = None;
        let mut outgoing = None;
        let mut im_outgoing = None;
        let mut release = false;
        for (&index, surface) in self.surfaces.iter_mut() {
            surface.host_rendered = false;
            if self.spatial.hidden && index != RESCUE {
                surface.mailbox.clear_ready();
                continue;
            }
            if surface.layout.visibility != Visibility::Visible {
                surface.mailbox.clear_ready();
                continue;
            }
            if matches!(index, WORKSPACE | POPUP) || native_host(index) {
                continue;
            }
            let pointer = hover.filter(|(target, _)| *target == index).map(|(_, point)| point);
            if surface.pointer != pointer {
                surface.pointer = pointer;
                surface.next = None;
            }
            let changed = index == NEARBY
                && nearby
                    .as_ref()
                    .is_some_and(|rows| surface.snapshot.as_ref().is_none_or(|last| !Arc::ptr_eq(last, rows)));
            if changed {
                surface.snapshot = nearby.clone();
            }

            let target = self.active == index;
            let active = (target || index == PROMPTS && self.keyboard.owner == Some(index)) && self.router.mode() == Mode::Interface;
            // An inactive wrist needs live status, but no frame-rate polling.
            // Input and explicit changes always bypass this cadence.
            if index == PROMPTS && !paint_inbox {
                continue;
            }
            if index == MANAGER && !active && surface.input.egui_input().events.is_empty() && surface.next.is_some_and(|when| when > now) {
                continue;
            }
            if !app_panel(index)
                && !matches!(
                    index,
                    LAYOUTS | SIGNOUT | RESCUE | PHYSICAL | GEAR | APPS | PERF | MANAGER | PROMPTS | MORE | SELECTOR
                )
                && !dashboard::panel(index)
                && surface.input.egui_input().events.is_empty()
                && !changed
                && surface.next.is_some_and(|next| next > now)
            {
                continue;
            }
            let started = aurora_render::vr_chat_profile_enabled().then(Instant::now);
            let mut input = surface.input.take_egui_input(window);
            let keyboard = input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Ime(_)));
            let scroll = input.events.iter().any(|event| matches!(event, egui::Event::MouseWheel { .. }));
            if active {
                surface.menu.prepare_clipboard(|| surface.input.clipboard_text());
                surface.menu.before(&surface.context, &mut input.events, None);
            }
            let fonts = crate::ui::fonts::installed_at(native);
            if surface.fonts != Some(fonts) {
                surface.context.set_fonts(native.fonts(|f| f.definitions().clone()));
                surface.fonts = Some(fonts);
            }
            surface.context.set_global_style(native.global_style());
            input.focused = active && !keyboard_away;
            input.screen_rect = Some(surface.layout.geometry.rect());
            let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).expect("root viewport");
            viewport.native_pixels_per_point = Some(surface.layout.geometry.pixels_per_point());
            viewport.inner_rect = input.screen_rect;
            viewport.outer_rect = input.screen_rect;
            viewport.focused = Some(input.focused);
            crate::ui::chat::shortcuts::publish(&surface.context, binds);
            let mut controls = Controls {
                omit_gear: matches!(index, GEAR | MANAGER | KEYBOARD),
                allow_keys: index == PROMPTS || app_panel(index),
                #[cfg(windows)]
                show_return: self.apps.away() && (app_panel(index) || index == MANAGER),
                offline_im: index == IM,
                locked: surface.layout.world.is_some(),
                pinned: surface.layout.placement.pinned,
                ..Default::default()
            };
            #[cfg(windows)]
            let app_events = if active && app_panel(index) {
                input.events.clone()
            } else {
                Vec::new()
            };
            #[cfg(windows)]
            let background = self.apps.background(index);
            #[cfg(not(windows))]
            let background = 1.;
            if !app_panel(index) {
                click::before(&surface.context, &mut input);
            }
            let mut output = surface.context.run_ui(input, |ui| {
                if self.native_workspace && !dashboard::panel(index) {
                    crate::ui::spatial_style::configure(ui.ctx(), Some(toolbar.finish));
                    crate::ui::spatial_style::surface(ui, palette);
                    if !app_panel(index) {
                        crate::ui::spatial_style::bezel(ui, palette, ui.ctx().content_rect(), active, surface.layout.opacity);
                    }
                }
                if let Some(snapshot) = &surface.snapshot {
                    draw(
                        ui,
                        snapshot,
                        surface.layout.geometry.text_scale,
                        &mut surface.draft,
                        active,
                        &mut outgoing,
                        &mut controls,
                    );
                } else {
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::new()
                                .fill(if dashboard::panel(index) {
                                    egui::Color32::TRANSPARENT
                                } else if index == KEYBOARD {
                                    palette.navy.gamma_multiply(toolbar.keyboard_background)
                                } else if matches!(index, MANAGER | MORE) && self.native_workspace {
                                    palette.panel.gamma_multiply(if surface.mount.hand.is_some() {
                                        toolbar.wrist.opacity
                                    } else {
                                        toolbar.opacity
                                    })
                                } else {
                                    palette.panel.gamma_multiply(background)
                                })
                                .inner_margin(10),
                        )
                        .show(ui, |ui| {
                            if dashboard::panel(index) {
                                egui::Frame::new().fill(palette.panel.gamma_multiply(0.90)).show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    chrome(ui, self.status.hud.title(index), palette, 0.8, active, &mut controls);
                                    if index == DASH {
                                        ui.horizontal(|ui| {
                                            ui.label(&self.status.header);
                                            ui.add_enabled(
                                                active,
                                                egui::Slider::new(&mut self.status.volume, 0.0..=1.0)
                                                    .show_value(false)
                                                    .text(crate::settings::audio_channels()[0]),
                                            );
                                            ui.add_enabled(
                                                active,
                                                egui::Checkbox::new(&mut self.status.muted, aurora_i18n::tr!("common-mute")),
                                            );
                                        });
                                    }
                                });
                                self.status.hud.draw_labels(ui, index, surface.layout.geometry.metres, &toolbar);
                            } else if index != RESCUE {
                                #[cfg(windows)]
                                let app_label = self.apps.label(index);
                                #[cfg(not(windows))]
                                let app_label = String::new();
                                chrome(
                                    ui,
                                    if app_panel(index) {
                                        &app_label
                                    } else if index == MANAGER {
                                        notice.as_deref().unwrap_or_else(|| self.status.mode_name())
                                    } else {
                                        title(index)
                                    },
                                    palette,
                                    surface.layout.geometry.text_scale,
                                    active,
                                    &mut controls,
                                );
                            }
                            if index == RESCUE {
                                ui.add_enabled_ui(active, |ui| {
                                    if let Some(cmd) = recovery::rescue_menu(ui) {
                                        controls.close = true;
                                        toolbar_pick = Some(cmd);
                                    }
                                });
                                return;
                            }
                            if index == SIGNOUT {
                                ui.add_enabled_ui(active, |ui| {
                                    ui.spacing_mut().interact_size.y = 54.;
                                    ui.heading(aurora_i18n::tr!("exit-logout-hint"));
                                    for (cmd, label) in [
                                        ("xr_exit", aurora_i18n::tr!("lx-rescue-exit")),
                                        ("xr_quit", aurora_i18n::tr!("lx-rescue-quit")),
                                    ] {
                                        if ui.button(label).clicked() {
                                            controls.close = true;
                                            toolbar_pick = Some(cmd);
                                        }
                                    }
                                    if ui.button(aurora_i18n::tr!("common-cancel")).clicked() {
                                        controls.close = true;
                                    }
                                    if ui.button(aurora_i18n::tr!("exit-logout")).clicked() {
                                        controls.close = true;
                                        toolbar_pick = Some("xr_logout_confirmed");
                                    }
                                });
                                return;
                            }
                            if index == LAYOUTS {
                                ui.spacing_mut().interact_size.y = 42.;
                                ui.add_enabled_ui(active, |ui| {
                                    egui::ScrollArea::vertical().show(ui, |ui| {
                                        if let Some(ws) = &mut self.workspace {
                                            preset_action = self.presets.draw(ui, ws.presets.keys()).or(preset_action);
                                            #[cfg(windows)]
                                            self.apps.connections(ui, &mut ws.toolbar, &mut app_action);
                                        }
                                    });
                                });
                                return;
                            }
                            if index == PHYSICAL {
                                ui.spacing_mut().interact_size.y = toolbar.row.clamp(40., 64.);
                                ui.spacing_mut().icon_width = 24.;
                                ui.spacing_mut().item_spacing = egui::vec2(8., 7.);
                                ui.add_enabled_ui(active, |ui| self.physical.workspace_ui(ui, palette, true));
                            } else if index == GEAR {
                                if let Some(draft) = &mut self.gear {
                                    ui.add_enabled_ui(active, |ui| draft.draw(ui, palette, &mut gear_edit));
                                }
                                return;
                            }
                            #[cfg(windows)]
                            if index == PERF {
                                ui.add_enabled_ui(active, |ui| self.apps.performance(ui));
                                return;
                            } else if index == APPS {
                                ui.add_enabled_ui(active, |ui| self.apps.manager(ui, &mut app_action, toolbar.controller.pointer.hold));
                                return;
                            } else if app_panel(index) {
                                if !self.apps.slots.contains_key(&index) {
                                    ui.add_enabled_ui(active, |ui| self.apps.placeholder(index, ui, &toolbar, &mut app_action));
                                    return;
                                }
                                self.apps.content(
                                    &mut app_action,
                                    index,
                                    ui,
                                    &app_events,
                                    window,
                                    self.spatial.hand.is_some(),
                                    &surface.mailbox,
                                );
                                return;
                            }
                            if index == SELECTOR {
                                ui.add_enabled_ui(active, |ui| self.status.hud.selector(ui, &toolbar, &mut hud_action));
                            } else if index == PROMPTS {
                                use aurora_i18n::tr;
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("xr-notifications"), true));
                                ui.add_enabled_ui(active, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(tr!("notifications-unread-count", count = self.status.unread));
                                        if ui.button(tr!("lx-notice-read")).clicked() {
                                            world.notifications.mark_all_read();
                                            for n in &mut prompt_ui {
                                                n.read = true;
                                            }
                                        }
                                        if ui.button(tr!("lx-notice-clear")).clicked() {
                                            world.notifications.list.retain(|n| !n.read || n.interactive());
                                            prompt_ui.retain(|n| !n.read || n.interactive());
                                        }
                                        if self.status.filter != 3 {
                                            notices::clear_button(
                                                ui,
                                                &mut world.notifications,
                                                &mut prompt_ui,
                                                &mut self.status.clear_feedback,
                                            );
                                        }
                                    });
                                    ui.horizontal_wrapped(|ui| {
                                        for (i, label) in
                                            [tr!("ui-xr-all"), tr!("ui-xr-notices"), tr!("ui-xr-requests"), tr!("ui-xr-history")]
                                                .into_iter()
                                                .enumerate()
                                        {
                                            ui.selectable_value(&mut self.status.filter, i as u8, label);
                                        }
                                    });
                                    if let Some((when, cleared, kept)) = self.status.clear_feedback
                                        && when.elapsed() < Duration::from_secs(4)
                                        && self.status.filter != 3
                                    {
                                        ui.label(tr!("ui-vr-notices-cleared", count = cleared, kept = kept));
                                    }
                                });
                                if self.status.filter == 3 {
                                    let mut history = std::mem::take(&mut world.notification_history);
                                    crate::ui::notification_center::history_list(
                                        ui,
                                        palette,
                                        &surface.icons,
                                        world,
                                        &mut history,
                                        &mut self.status.history_query,
                                        ui.available_height().max(70.),
                                        &mut self.status.history_actions,
                                        &Default::default(),
                                    );
                                    world.notification_history = history;
                                    return;
                                }
                                let emoji = self.status.emoji.get_or_insert_with(crate::ui::emoji::Emoji::load);
                                let images = Default::default();
                                let mut wanted = Default::default();
                                let scroll = egui::ScrollArea::vertical();
                                prompt_ui.sort_by_key(|n| (!n.interactive(), std::cmp::Reverse(n.id)));
                                scroll.show(ui, |ui| {
                                    for n in &mut prompt_ui {
                                        if self.status.filter == 1 && n.interactive() || self.status.filter == 2 && !n.interactive() {
                                            continue;
                                        }
                                        let card = ui.push_id(n.id, |ui| {
                                            if let Some(answer) = crate::ui::notifications::card(
                                                ui,
                                                palette,
                                                &surface.icons,
                                                world,
                                                &images,
                                                emoji,
                                                &mut wanted,
                                                n,
                                                false,
                                                true,
                                            ) && active
                                                && !self.status.replies.iter().any(|(id, _)| *id == n.id)
                                            {
                                                self.status.replies.push((n.id, answer));
                                            }
                                        });
                                        if active && prompt_in_view && ui.is_rect_visible(card.response.rect) {
                                            n.read = true;
                                        }
                                    }
                                });
                            } else if index == MANAGER && self.native_workspace {
                                ui.add_enabled_ui(active, |ui| {
                                    if self.avatar_tools.open && self.status.camera == Some(crate::camera::VrView::Avatar) {
                                        toolbar_pick = self.avatar_tools.draw(ui);
                                        return;
                                    }
                                    strip::bands(ui, &toolbar, &mut self.status, false);
                                    if self.status.strip.performance {
                                        self.status.strip.performance = false;
                                        toolbar_pick = Some("xr_performance");
                                    }
                                    if let Some(command) = toolbar_row(ui, palette, &mut surface.icons, &toolbar, &entries, &self.status) {
                                        if command == "xr_camera" && self.status.camera == Some(crate::camera::VrView::Avatar) {
                                            self.avatar_tools.open = true;
                                        } else {
                                            toolbar_pick = Some(command);
                                        }
                                    }
                                    strip::bands(ui, &toolbar, &mut self.status, true);
                                    if wrist_controls(ui, &toolbar, &mut wrist_arms) {
                                        toolbar_pick = Some("xr_view_reset");
                                    }
                                });
                            } else if index == KEYBOARD {
                                self.keyboard.draw(ui, &mut virtual_keys, toolbar.key_opacity, palette);
                            } else if index == MORE || index == MANAGER {
                                ui.add_enabled_ui(active, |ui| {
                                    egui::ScrollArea::vertical().show(ui, |ui| {
                                        if index == MORE {
                                            ui.horizontal_wrapped(|ui| {
                                                #[cfg(windows)]
                                                if self.apps.away() && ui.button(aurora_i18n::tr!("lx-recover-key")).clicked() {
                                                    app_action = Some(apps::Action::Home);
                                                }
                                                if ui.button(aurora_i18n::tr!("lx-menus")).clicked() {
                                                    toolbar_pick = Some("xr_workspace");
                                                }
                                                if ui.button(aurora_i18n::tr!("lx-vr-quick")).clicked() {
                                                    toolbar_pick = Some("xr_quick");
                                                }
                                                if ui.button(aurora_i18n::tr!("ui-chat-attach-to-conversations")).clicked() {
                                                    detach = Some((VrWindowId(6), false));
                                                }
                                                if ui.button(aurora_i18n::tr!("lx-layouts")).clicked() {
                                                    toolbar_pick = Some("xr_layouts");
                                                }
                                                if ui.button(aurora_i18n::tr!("exit-logout")).clicked() {
                                                    toolbar_pick = Some("xr_logout");
                                                }
                                                #[cfg(windows)]
                                                if ui.button(aurora_i18n::tr!("ui-xr-apps-desktops")).clicked() {
                                                    toolbar_pick = Some("xr_apps");
                                                }
                                                if ui.button(aurora_i18n::tr!("ui-vr-hud-choose")).clicked() {
                                                    toolbar_pick = Some("xr_selector");
                                                }
                                                if ui.button(aurora_i18n::tr!("ui-vr-dashboard")).clicked() {
                                                    toolbar_pick = Some("xr_hud");
                                                }
                                                if ui.button(aurora_i18n::tr!("ui-vr-prompts")).clicked() {
                                                    toolbar_pick = Some("xr_prompts");
                                                }
                                                if ui.button(aurora_i18n::tr!("lx-physical")).clicked() {
                                                    toolbar_pick = Some("xr_physical");
                                                }
                                                if ui.selectable_label(toolbar.notices.active, aurora_i18n::tr!("lx-stage")).clicked() {
                                                    toolbar_pick = Some("xr_stage");
                                                }
                                                if ui.button(aurora_i18n::tr!("ui-context-reset-camera")).clicked() {
                                                    toolbar_pick = Some("xr_view_reset");
                                                }
                                                if ui.button(self.status.mode_name()).clicked() {
                                                    toolbar_pick = Some("xr_camera");
                                                }
                                            });
                                            if let Some(ws) = self.workspace.as_mut() {
                                                ui.collapsing(aurora_i18n::tr!("ui-xr-customize"), |ui| {
                                                    let before = ws.toolbar.clone();
                                                    customize(ui, &mut ws.toolbar);
                                                    changed_toolbar = ws.toolbar != before;
                                                });
                                            }
                                            recovery::draw(ui, &recovery_rows, &mut task);
                                            self.status.hud.manager(ui, &toolbar, &mut hud_action);
                                            let commands = crate::ui::toolbar::COMMANDS
                                                .iter()
                                                .filter(|cmd| {
                                                    cmd.ready
                                                        && !cmd.id.starts_with("toolbar_")
                                                        && !cmd.id.starts_with("drawer:")
                                                        && !toolbar.primary.iter().any(|id| id == cmd.id)
                                                })
                                                .map(|cmd| (cmd.id, cmd.icon, aurora_i18n::text(cmd.key)))
                                                .collect::<Vec<_>>();
                                            let size = toolbar.button_size.clamp(68., 114.);
                                            let gap = toolbar.spacing.clamp(2., 16.);
                                            let columns = (((ui.available_width() + gap) / (size + gap)).floor() as usize).max(1);
                                            ui.spacing_mut().item_spacing.y = gap;
                                            // Allocate scrolling rows, loading SVGs only for those on screen.
                                            ui.collapsing(aurora_i18n::tr!("ui-vr-layout-controls"), |ui| {
                                                manager_controls(ui, &entries, &mut manager_action, &mut detach, toolbar.interface.curved);
                                                if let Some(workspace) = &self.workspace {
                                                    preset_action = self.presets.draw(ui, workspace.presets.keys()).or(preset_action);
                                                }
                                            });
                                            for row in commands.chunks(columns) {
                                                let (rect, _) =
                                                    ui.allocate_exact_size(egui::vec2(ui.available_width(), size), egui::Sense::hover());
                                                if ui.is_rect_visible(rect) {
                                                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                                                    if let Some(pick) = command_row(
                                                        &mut child,
                                                        palette,
                                                        &mut surface.icons,
                                                        &toolbar,
                                                        &entries,
                                                        row.to_vec(),
                                                    ) {
                                                        toolbar_pick = Some(pick);
                                                    }
                                                }
                                            }
                                            return;
                                        }
                                        manager_controls(ui, &entries, &mut manager_action, &mut detach, toolbar.interface.curved);
                                        if let Some(workspace) = &self.workspace {
                                            preset_action = self.presets.draw(ui, workspace.presets.keys()).or(preset_action);
                                        }
                                    });
                                });
                            } else {
                                ui.label(aurora_i18n::tr!("ui-vr-registry-check"));
                                ui.add_enabled(
                                    active,
                                    egui::TextEdit::singleline(&mut surface.draft).id(egui::Id::unique("vr-nearby-draft")),
                                );
                            }
                        });
                }
                if active && !app_panel(index) {
                    surface.menu.after(ui.ctx(), palette);
                }
                if active && let Some(pos) = self.router.cursor() {
                    if !self.spatial.cursor_visible() && !(app_panel(index) && windows_owner) {
                        cursor(ui.ctx(), pos);
                    }
                } else if let Some(pos) = pointer {
                    cursor(ui.ctx(), pos);
                }
                if !app_panel(index) {
                    click::after(ui.ctx());
                }
            });
            if index == PROMPTS {
                prompt_editing = Some(surface.context.text_edit_focused());
            }
            if active && !app_panel(index) {
                output.platform_output.cursor_icon = egui::CursorIcon::None;
                surface
                    .input
                    .handle_platform_output(window, std::mem::take(&mut output.platform_output));
            }
            let repaint = output
                .viewport_output
                .get(&egui::ViewportId::ROOT)
                .map_or(Duration::MAX, |root| root.repaint_delay);
            let repaint = if matches!(index, MANAGER | PROMPTS) && !active && pointer.is_none() {
                Duration::from_millis(125)
            } else {
                repaint
            };
            surface.next = now.checked_add(repaint).or_else(|| now.checked_add(Duration::from_secs(3600)));
            #[cfg(windows)]
            if controls.return_now {
                app_action = Some(apps::Action::Home);
            }
            #[cfg(windows)]
            let sample = self.apps.sample(index);
            #[cfg(windows)]
            let fresh = sample.is_some();
            #[cfg(not(windows))]
            let fresh = false;
            let publish = fresh
                || !output.textures_delta.is_empty()
                || surface
                    .last_shapes
                    .as_ref()
                    .is_none_or(|(scale, shapes)| *scale != output.pixels_per_point || *shapes != output.shapes);
            if publish {
                surface.last_shapes = Some((output.pixels_per_point, output.shapes.clone()));
                let mut frame = VrPanelFrame::new(&surface.context, output);
                frame.opacity(surface.layout.opacity);
                #[cfg(windows)]
                let frame = {
                    let mut f = frame;
                    f.changed = self.apps.changed(index);
                    f.produced_us = self.apps.produced(index);
                    f.sample = sample;
                    f
                };
                surface.mailbox.publish(frame);
            }
            if let Some(started) = started {
                let activity = if keyboard {
                    "keyboard"
                } else if scroll {
                    "scroll"
                } else if changed {
                    "messages"
                } else {
                    "repaint"
                };
                log::info!(
                    "XR chat UI: activity={activity} cpu_ms={:.3} published={publish} panel={index:?}",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
            if active {
                if controls.drag_started
                    && !toolbar.fixed.contains(&index.0)
                    && index != RESCUE
                    && !self.spatial.busy()
                    && self.spatial.hand.is_none()
                    && self.router.left_captured()
                    && surface.mount.size.is_none()
                {
                    if index == KEYBOARD {
                        self.keyboard.manual = true;
                    }
                    self.dragging = Some(index);
                }
                if controls.pin {
                    surface.temporary = None;
                    if index == KEYBOARD {
                        self.keyboard.manual = true;
                    }
                    spatial::cycle(surface, self.spatial.head, self.spatial.scene.sample);
                    if index == MANAGER
                        && let Some(ws) = self.workspace.as_mut()
                    {
                        ws.toolbar.wrist.anchor = if surface.layout.placement.pinned {
                            wrist::Anchor::Room
                        } else {
                            wrist::Anchor::Head
                        };
                    }
                    surface.next = None;
                }
                if controls.keyboard {
                    key_target = Some(index)
                }
                if controls.gear {
                    gear_open = Some(index)
                }
                if controls.reset {
                    surface.layout.world = None;
                }
                if controls.reset && index != MANAGER {
                    surface
                        .previous_pose
                        .get_or_insert((surface.layout.position, surface.layout.placement));
                    surface.arriving = !matches!(index, KEYBOARD | POPUP);
                }
                if controls.reset && dashboard::panel(index) {
                    surface.layout.placement = Default::default();
                    surface.layout.position = [0., surface.layout.geometry.drop];
                    surface.layout.visibility = Visibility::Visible;
                    spatial::reanchor(surface, self.spatial.head);
                    surface.next = None;
                } else if controls.reset {
                    if index == MANAGER
                        && let Some(ws) = self.workspace.as_mut()
                    {
                        ws.toolbar.wrist.anchor = wrist::Anchor::Head;
                    }
                    self.recover.push(index);
                    surface.layout.position = if index == MANAGER && self.native_workspace {
                        [0.0, 0.67]
                    } else if index == MANAGER {
                        self.manager_position
                    } else {
                        [0.0, 0.12]
                    };
                    surface.layout.placement = PanelPlacement::default();
                    surface.mailbox.set_placement(surface.layout.placement);
                    surface.mailbox.set_position(surface.layout.position);
                    surface.next = None;
                }
                if index == MANAGER && (controls.close || controls.minimize) {
                    controls.close = false;
                    controls.minimize = false;
                    toolbar_pick = Some("xr_rescue");
                }
                if controls.close || controls.minimize {
                    if let Some(saved) = surface.temporary.take() {
                        surface.layout = saved;
                        spatial::apply(surface);
                    }
                    surface.layout.visibility = if controls.close {
                        Visibility::Closed
                    } else {
                        Visibility::Minimized
                    };
                    surface.mailbox.clear_ready();
                    #[cfg(windows)]
                    if app_panel(index) {
                        app_action = Some(if controls.close {
                            apps::Action::Close(index)
                        } else {
                            apps::Action::Hide(index)
                        });
                    }
                    if index.0 >= 100
                        && let Some(key) = self.status.hud.key(index)
                    {
                        hud_action = Some(dashboard::Action::Close(key));
                    }
                    if index == KEYBOARD {
                        keyboard_closed = true;
                    } else {
                        release = true;
                    }
                }
                if index == IM {
                    im_outgoing = controls.im_outgoing;
                }
            }
        }
        if let Some(id) = key_target {
            #[cfg(windows)]
            let ok = !app_panel(id) || self.keyboard.attached == Some(id) || self.apps.keyboard_for(id, window);
            #[cfg(not(windows))]
            let ok = true;
            if ok {
                self.attach_keyboard(id)
            }
        }
        if let Some(text) = im_outgoing {
            self.im.send(text, palette.ink);
            if let Some(surface) = self.surfaces.get_mut(&IM) {
                surface.snapshot = Some(Arc::new(self.im.snapshot(palette.panel, palette.ink)));
                surface.next = None;
            }
        }
        if let Some(edit) = prompt_editing {
            self.observe_editor(PROMPTS, edit);
            for n in prompt_ui {
                if let Some(original) = world.notifications.list.iter_mut().find(|m| m.id == n.id) {
                    original.read |= n.read;
                    original.text = n.text;
                }
            }
        }
        #[cfg(windows)]
        if let Some(action) = app_action {
            self.app_action(window, action);
        }
        if let Some(action) = hud_action {
            self.hud_action(window, action);
        }
        self.emit_keys(virtual_keys);
        if keyboard_closed {
            self.leave_keyboard();
        }
        if release {
            self.release(window);
            self.active = MANAGER;
        }
        for id in [MANAGER, MORE, APPS, SELECTOR, DASH] {
            if let Some(s) = self.surfaces.get(&id)
                && let Some(target) = s.context.data_mut(|d| d.remove_temp::<u64>(egui::Id::unique("xr-bring")))
            {
                task = Some(recovery::Task::Bring(VrWindowId(target)));
                if self.spatial.config.pointer.buzz
                    && let Some(hand) = self.spatial.hand
                {
                    aurora_render::vr_portal::HAPTIC.store(hand + 1, std::sync::atomic::Ordering::Relaxed);
                }
                toolbar_pick = None;
            }
        }
        if let Some(t) = task {
            self.recover_task(window, t, &recovery_rows);
        }
        if wrist_arms != original_arms
            && let Some(workspace) = &mut self.workspace
        {
            workspace.arms = wrist_arms;
            changed_toolbar = true;
            if let Some(s) = self.surfaces.get_mut(&MANAGER) {
                s.next = None;
            }
        }
        if changed_toolbar {
            if let Some(ws) = &self.workspace {
                let _ = ws.write(&Self::workspace_path());
            }
            self.save_workspace();
        }
        self.finish_physical(window, editing_before);
        if let Some(command) = toolbar_pick {
            if self.spatial.hand.is_some() {
                log::info!("XR action toolbar command={command}");
            }
            if matches!(
                command,
                "restore-wrist" | "reset-wrist" | "show-all" | "gather" | "return" | "focus" | "show-notices" | "cancel"
            ) {
                self.rescue_command(window, command);
            } else if command == "xr_stage" {
                self.toggle_stage();
            } else if self.physical_command(window, command) {
                self.release(window);
            } else if matches!(command, "xr_layouts" | "xr_logout") {
                let id = if command == "xr_layouts" { LAYOUTS } else { SIGNOUT };
                self.ensure_surface(window, id);
                self.bring_here(id);
                self.activate_native(window, id);
            } else if matches!(
                command,
                "xr_appearance" | "xr_build" | "xr_camera" | "xr_exit" | "xr_quit" | "xr_view_reset" | "xr_stand" | "xr_logout_confirmed"
            ) {
                self.toolbar_command = Some(command);
                self.release(window);
            } else if command == "xr_teleport" {
                if let Some(s) = self.surfaces.get_mut(&TELEPORT) {
                    s.layout.detached = true;
                }
                self.show_native(TELEPORT);
                self.activate_native(window, TELEPORT);
            } else if command == "xr_audio" {
                self.status.strip.audio_preferences();
            } else if command == "xr_rescue" {
                self.emergency(window);
            } else if command == "xr_quick" {
                self.spatial.hidden = false;
                self.open_vr_settings = true;
                self.show_native(VrWindowId(10));
                self.activate_native(window, VrWindowId(10));
            } else if command == "xr_workspace" {
                self.recover_task(window, recovery::Task::Visibility(WORKSPACE, !self.tools_visible()), &[]);
            } else if command == "xr_recover" {
                self.recover_task(window, recovery::Task::Recover, &self.recovery_rows());
            } else if command == "xr_performance" {
                #[cfg(windows)]
                self.app_action(window, apps::Action::Performance);
            } else if command == "xr_apps" {
                #[cfg(windows)]
                self.open_apps(window);
            } else if command == "xr_selector" {
                self.toggle_selector(window);
            } else if command == "xr_hud" {
                self.toggle_dashboard(window);
            } else if command == "xr_prompts" {
                let s = self.surfaces.get_mut(&PROMPTS).unwrap();
                if s.layout.visibility == Visibility::Visible && s.mailbox.ready() {
                    s.layout.visibility = Visibility::Minimized;
                    s.mailbox.clear_ready();
                } else {
                    s.layout.visibility = Visibility::Visible;
                    s.arriving = false;
                    s.next = None;
                    self.activate_native(window, PROMPTS);
                }
            } else if command == "xr_keyboard" {
                self.toggle_keyboard();
            } else if command == "xr_hide" {
                self.toggle_all(window);
            } else if command == "radar" {
                self.show_native(VrWindowId(9));
                self.activate_native(window, self.native_destination(VrWindowId(9)));
                self.toolbar_command = Some("xr_radar");
            } else if let Some(id) = native_command(command) {
                if entries.iter().any(|e| e.0 == id && e.3)
                    && self.surfaces.get(&id).is_some_and(|s| {
                        native_visible(
                            &s.layout,
                            self.surfaces
                                .get(&WORKSPACE)
                                .is_some_and(|w| w.layout.visibility == Visibility::Visible),
                        )
                    })
                {
                    self.apply_host_controls(
                        window,
                        id,
                        Controls {
                            close: true,
                            ..Default::default()
                        },
                    );
                } else {
                    self.show_native(id);
                    let target = if self.surfaces.get(&id).is_some_and(|s| s.layout.detached) {
                        id
                    } else {
                        WORKSPACE
                    };
                    self.activate_native(window, target);
                }
            } else if command == "xr_more" {
                if self
                    .surfaces
                    .get(&MORE)
                    .is_some_and(|s| s.layout.visibility == Visibility::Visible && s.mailbox.ready())
                {
                    self.surfaces.get_mut(&MORE).unwrap().layout.visibility = Visibility::Minimized;
                    self.surfaces[&MORE].mailbox.clear_ready();
                } else {
                    self.recover.push(MORE);
                    if let Some(surface) = self.surfaces.get_mut(&MORE) {
                        surface.layout.visibility = Visibility::Visible;
                        surface.next = None;
                    }
                }
            } else {
                self.toolbar_command = Some(command);
            }
        }
        if let Some((id, separate)) = detach {
            let target = if id == VrWindowId(6) {
                self.native_changes.insert(id, false);
                VrWindowId(7)
            } else {
                if let Some(ws) = &mut self.workspace {
                    ws.toolbar.curved_hosts.insert(id.0, separate);
                }
                if let Some(s) = self.surfaces.get_mut(&id) {
                    s.layout.detached = separate;
                    s.arriving = separate && !s.layout.placement.pinned;
                    s.mailbox.clear_ready();
                    s.last_shapes = None;
                }
                id
            };
            self.show_native(target);
            self.activate_native(window, self.native_destination(target));
            self.save_workspace();
        }
        if let Some((id, hide, recenter)) = manager_action {
            if native_host(id) {
                if hide {
                    self.native_changes.insert(id, false);
                } else {
                    self.show_native(id);
                }
            }
            if hide {
                if let Some(surface) = self.surfaces.get_mut(&id) {
                    surface.layout.visibility = Visibility::Minimized;
                    surface.mailbox.clear_ready();
                }
            } else {
                if recenter {
                    self.bring_here(id);
                }
                if let Some(surface) = self.surfaces.get_mut(&id) {
                    surface.layout.visibility = Visibility::Visible;
                    surface.next = None;
                }
                // Selecting a suspended window gives it a slot even when the
                // toolbar and only one content window fit the runtime budget.
                if self.surfaces.get(&id).is_some_and(|surface| {
                    !surface.mailbox.ready() && (surface.layout.detached || !NATIVE_WINDOWS.iter().any(|(native, _)| *native == id))
                }) {
                    self.release(window);
                    self.active = id;
                }
            }
        }
        if let Some(id) = gear_open {
            self.edit_surface(window, id)
        }
        if let Some(edit) = gear_edit {
            self.finish_edit(window, edit)
        }
        if let Some(action) = preset_action {
            self.preset(window, action);
        }
        self.follow_keyboard();
        let panels: Panels = std::iter::once(self.active)
            .chain(std::iter::once(MANAGER).filter(|id| *id != self.active))
            .chain(self.surfaces.keys().copied().filter(|id| *id != self.active && *id != MANAGER))
            .filter_map(|id| {
                let surface = self.surfaces.get(&id)?;
                (self.active_hud_panel(id)
                    && spatial::available(surface, self.spatial.scene.sample)
                    && surface.layout.visibility == Visibility::Visible
                    && (surface.layout.detached || !native_host(id)))
                .then(|| (id, surface.mailbox.clone()))
            })
            .collect();
        if !self.native_workspace {
            self.stack = panels.iter().map(|(id, _)| *id).collect();
            self.recover.clear();
        }
        if self.next_workspace_save.is_none_or(|next| now >= next) {
            self.next_workspace_save = Some(now + Duration::from_secs(2));
            self.save_workspace();
        }
        (panels, outgoing)
    }
}

// Older workspace snapshots may contain a visible wall and docked tools.
// Reserve the old ID only for requested menu commands or a root dialog.
fn standalone(id: VrWindowId, layout: &mut Layout) {
    if native_host(id) {
        layout.detached = true;
    } else if id == WORKSPACE {
        layout.visibility = Visibility::Closed;
    }
}
fn native_visible(layout: &Layout, workspace_open: bool) -> bool {
    layout.visibility == Visibility::Visible && (layout.detached || workspace_open)
}

#[cfg(test)]
pub(crate) fn seed_vr_preferences(ctx: egui::Context) -> impl Fn() -> bool {
    let id = toolbar_preferences_id();
    ctx.data_mut(|d| d.insert_temp(id, vr_workspace_file::Toolbar::default()));
    move || ctx.data(|d| d.get_temp::<vr_workspace_file::Toolbar>(id).unwrap().wrist.anchor == wrist::Anchor::Left)
}

fn toolbar_preferences_id() -> egui::Id {
    egui::Id::unique("VR toolbar preferences")
}

pub(super) fn physical_section(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(toolbar_preferences_id().with("section"), 8usize));
}
fn floor_controls(ui: &mut egui::Ui, floor: &mut FloorHeight) {
    use aurora_i18n::tr;
    ui.separator();
    ui.strong(tr!("lx-floor-title"));
    ui.label(tr!("lx-floor-help"));
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut floor.use_height, FloorMode::Avatar, tr!("lx-floor-auto"));
        ui.selectable_value(&mut floor.use_height, FloorMode::Standing, tr!("lx-floor-stand"));
        ui.selectable_value(&mut floor.use_height, FloorMode::Sitting, tr!("lx-floor-sit"));
    });
    for (value, label) in [
        (&mut floor.standing_cm, tr!("lx-floor-stand")),
        (&mut floor.sitting_cm, tr!("lx-floor-sit")),
    ] {
        ui.add(egui::Slider::new(value, FloorHeight::CM).suffix(" cm").text(label));
    }
    let reset = ui.button(tr!("lx-floor-reset"));
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(toolbar_preferences_id().with("floor-reset"), reset.rect));
    if reset.clicked() {
        *floor = FloorHeight::default();
    }
}

#[derive(Default, Clone, Copy)]
struct JointStatus {
    unavailable: bool,
    controllers: [bool; 2],
    fingers: [Option<usize>; 2],
}

impl JointStatus {
    fn from_frame(frame: &aurora_render::SpatialFrame) -> Self {
        use aurora_render::JointFrame;
        let fingers = match frame.joints {
            JointFrame::Sampling(hands) => hands.map(|hand| hand.map(|h| h.digits.iter().flatten().count())),
            _ => [None; 2],
        };
        Self {
            unavailable: matches!(frame.joints, JointFrame::Unavailable),
            controllers: frame.hands.map(|h| h.grip.is_some()),
            fingers,
        }
    }
}

fn tracking_controls(ui: &mut egui::Ui, arms: &mut ArmSettings, status: JointStatus) {
    use aurora_i18n::tr;
    let master = ui.checkbox(&mut arms.enabled, tr!("ui-vr-apply-tracking"));
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(toolbar_preferences_id().with("tracking-master"), master.rect));
    #[cfg(not(test))]
    let _ = master;
    ui.label(tr!("ui-vr-arms-help"));
    if !arms.enabled {
        return;
    }
    for (i, label) in [tr!("ui-vr-left-hand"), tr!("ui-vr-right-hand")].into_iter().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(label);
                for (source, name) in [
                    (ArmSource::Controller, tr!("ui-vr-grip-source")),
                    (ArmSource::Auto, tr!("ui-vr-auto-source")),
                    (ArmSource::Joints, tr!("ui-vr-joint-source")),
                    (ArmSource::Animation, tr!("ui-vr-anim-source")),
                ] {
                    ui.selectable_value(&mut arms.source[i], source, name);
                }
            });
            let selected = arms.source[i];
            if selected == ArmSource::Animation {
                return;
            }
            if selected != ArmSource::Joints && status.controllers[i] {
                ui.weak(tr!("ui-vr-grip-live"));
            } else if selected != ArmSource::Controller && status.unavailable {
                ui.weak(tr!("ui-vr-joints-unavailable"));
            } else if selected != ArmSource::Controller
                && let Some(n) = status.fingers[i]
            {
                ui.weak(format!("{} {n}/5", tr!("ui-vr-joints-live")));
            } else {
                ui.weak(tr!("ui-vr-no-pose"));
            }
        });
    }
    ui.add_enabled_ui(arms.needs_joints(), |ui| {
        ui.checkbox(&mut arms.hand_interactions, tr!("ui-vr-hand-input"));
    });
    ui.label(tr!("ui-vr-hand-help"));
    ui.label(tr!("ui-vr-auto-help"));
    ui.separator();
    ui.checkbox(&mut arms.follow_arms, tr!("ui-vr-follow-arms"));
    if arms.follow_arms {
        ui.add(
            egui::Slider::new(&mut arms.strength, 1..=100)
                .suffix("%")
                .text(tr!("ui-vr-arms-strength")),
        );
        ui.checkbox(&mut arms.steer_elbows, tr!("ui-vr-steer-elbows"));
        if arms.steer_elbows {
            ui.add(egui::Slider::new(&mut arms.swivel, 0..=100).suffix("%").text(tr!("ui-vr-swivel")));
        }
        ui.checkbox(&mut arms.wrists, tr!("ui-vr-follow-wrists"));
        if arms.wrists {
            ui.add(
                egui::Slider::new(&mut arms.twist, 0..=100)
                    .suffix("%")
                    .text(tr!("ui-vr-share-twist")),
            );
        }
        if arms.source.iter().any(|s| matches!(s, ArmSource::Controller | ArmSource::Auto)) && (arms.wrists || arms.steer_elbows) {
            ui.add(
                egui::Slider::new(&mut arms.wrist_pitch_deg, -180..=180)
                    .suffix("°")
                    .text(tr!("ui-vr-arms-pitch")),
            );
            ui.horizontal_wrapped(|ui| {
                for angle in [-90, 0, 90] {
                    ui.selectable_value(&mut arms.wrist_pitch_deg, angle, format!("{angle}°"));
                }
            });
            ui.label(tr!("ui-vr-arms-pitch-help"));
        }
    }
    if arms.follow_arms && (arms.wrists || arms.steer_elbows) && arms.needs_joints() {
        ui.separator();
        ui.strong(tr!("ui-vr-bare-wrist"));
        ui.label(tr!("ui-vr-bare-wrist-help"));
        for (i, label) in [tr!("ui-vr-left-hand"), tr!("ui-vr-right-hand")].into_iter().enumerate() {
            if matches!(arms.source[i], ArmSource::Controller | ArmSource::Animation) {
                continue;
            }
            ui.push_id(("palm-trim", i), |ui| {
                let trim = &mut arms.hand_trim_deg[i];
                ui.horizontal_wrapped(|ui| {
                    ui.strong(label);
                    if ui.button(tr!("common-reset")).clicked() {
                        *trim = [0; 3];
                    }
                });
                for (angle, text) in trim
                    .iter_mut()
                    .zip([tr!("ui-vr-hand-pitch"), tr!("ui-vr-hand-yaw"), tr!("ui-vr-hand-roll")])
                {
                    ui.add(egui::Slider::new(angle, -180..=180).suffix("°").text(text));
                }
            });
        }
    }
    ui.checkbox(&mut arms.fingers, tr!("ui-vr-follow-digits"));
    if arms.fingers && arms.needs_joints() {
        ui.add(
            egui::Slider::new(&mut arms.finger_spread, 0..=100)
                .suffix("%")
                .text(tr!("ui-vr-finger-spread")),
        );
        ui.label(tr!("ui-vr-finger-spread-help"));
    }
    ui.label(tr!("ui-vr-digit-help"));
}

pub(crate) fn toolbar_preferences(ui: &mut egui::Ui, palette: &crate::theme::Palette) {
    let id = toolbar_preferences_id();
    let Some(mut toolbar) = ui.ctx().data(|data| data.get_temp::<vr_workspace_file::Toolbar>(id)) else {
        return;
    };
    use aurora_i18n::tr;
    let mut floor = ui.ctx().data(|d| d.get_temp::<FloorHeight>(id.with("floor"))).unwrap_or_default();
    let mut arms = ui.ctx().data(|d| d.get_temp::<ArmSettings>(id.with("arms"))).unwrap_or_default();
    let mut section = ui.ctx().data(|d| d.get_temp::<usize>(id.with("section"))).unwrap_or_default();
    let marker = id.with("reported").with(ui.ctx().viewport_id());
    if ui.ctx().data(|d| d.get_temp::<bool>(marker)).is_none() {
        log::info!(
            "XR preferences native VR page rendered, detached={}",
            ui.ctx().viewport_id() != egui::ViewportId::ROOT
        );
        ui.ctx().data_mut(|d| d.insert_temp(marker, true));
    }
    ui.push_id(id, |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(7., 6.);
        let row = toolbar.row.clamp(40., 64.);
        ui.spacing_mut().interact_size.y = row;
        ui.spacing_mut().icon_width = 24.;
        ui.spacing_mut().button_padding = egui::vec2(10., (row - 18.) * 0.5);
        ui.spacing_mut().combo_height = row * 6.;
        ui.heading(tr!("ui-vr-workspace-settings"));
        ui.horizontal_wrapped(|ui| {
            for (label, action) in [
                (tr!("ui-xr-restorebar"), PresetAction::RecoverToolbar),
                (tr!("ui-xr-restoreui"), PresetAction::RecoverAll),
            ] {
                if ui.button(label).clicked()
                    && let Some((p, _)) = ui.ctx().data(|d| d.get_temp::<(PresetUi, Vec<String>)>(id.with("presets")))
                {
                    ui.ctx().data_mut(|d| d.insert_temp(id.with("edit"), (p, Some(action))));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [
                tr!("ui-vr-toolbar-wrist"),
                tr!("lx-pointers"),
                tr!("ui-vr-flight"),
                tr!("ui-vr-keyboard"),
                tr!("ui-vr-layout-controls"),
                tr!("lx-display-perf"),
                tr!("lx-appearance"),
                tr!("ui-xr-apps-desktops"),
                tr!("lx-physical"),
                tr!("common-general"),
                tr!("lx-avatar-camera"),
                tr!("common-advanced"),
                tr!("ui-vr-prompts"),
                tr!("lx-stage"),
                tr!("lx-reports"),
                tr!("ui-xr-interface-section"),
                tr!("ui-xr-tracking"),
            ]
            .into_iter()
            .enumerate()
            {
                // Keep each button directly in the wrapping row. A scope here consumes the
                // remaining row width before the parent can wrap the next button.
                let response = ui.selectable_value(&mut section, i, label);
                if response.clicked() {
                    click::trace(|| format!("section={i} id={:?}", response.id));
                }
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(id.with(("probe", i)), response.rect));
            }
        });
        ui.separator();
        // Like Aurora's main settings these preview live. Only roll back if
        // neither a layout load nor another editor has replaced this version.
        let checkpoint = id.with("preview");
        type Values = (vr_workspace_file::Toolbar, FloorHeight, ArmSettings);
        type Preview = (Values, Values);
        let before = (toolbar.clone(), floor, arms);
        let mut baseline = ui
            .ctx()
            .data_mut(|d| d.remove_temp::<Preview>(checkpoint))
            .and_then(|(saved, last)| (last == before).then_some(saved));
        // A constant-height row keeps the source controls under the pointer
        // when an edit starts. Keep the original footer for long calibration pages.
        if section == 16 {
            ui.horizontal_wrapped(|ui| {
                ui.strong(tr!("ui-xr-tracking"));
                // Hit testing uses the previous pass, when the change below may
                // not yet have been observed. Keep both targets interactive.
                let pending = baseline.is_some();
                let apply = ui.add(egui::Button::new(tr!("common-apply")).selected(pending));
                let cancel = ui.button(tr!("common-cancel"));
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(id.with("tracking-apply"), apply.rect);
                    d.insert_temp(id.with("tracking-cancel"), cancel.rect);
                });
                if apply.clicked() {
                    baseline = None;
                } else if cancel.clicked()
                    && let Some(saved) = baseline.take()
                {
                    (toolbar, floor, arms) = saved;
                }
            });
        }
        // A cancellation above is the new starting point for this pass.
        let before = if section == 16 { (toolbar.clone(), floor, arms) } else { before };
        ui.push_id(section, |ui| match section {
            16 => {
                let status = ui
                    .ctx()
                    .data(|d| d.get_temp::<JointStatus>(id.with("joint-status")))
                    .unwrap_or_default();
                tracking_controls(ui, &mut arms, status);
            }
            15 => toolbar.interface.ui(ui),
            14 => toolbar.controller.pointer.recording(ui),
            12 => {
                ui.checkbox(&mut toolbar.controller.prompts, tr!("ui-vr-prompts-auto"));
                ui.checkbox(&mut toolbar.controller.badges, tr!("ui-vr-badges"));
                toolbar.notices.notices(ui);
            }
            13 => {
                toolbar.notices.preferences(ui);
                ui.checkbox(&mut toolbar.controller.badges, tr!("ui-vr-badges"));
            }
            5 => {
                toolbar.controller.display_settings(ui);
                ui.add(egui::Slider::new(&mut toolbar.hud_text, 0.6..=2.5).text(tr!("ui-xr-letters")));
            }
            9 => {
                ui.checkbox(&mut toolbar.auto_keyboard, tr!("ui-vr-keyboard-auto"));
                ui.checkbox(&mut toolbar.finish.hints, tr!("lx-help-keys"));
                ui.add(egui::Slider::new(&mut toolbar.row, 40.0..=64.).text(tr!("lx-row")));
            }
            11 => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr!("ui-xr-near"));
                    for cm in [1., 2., 5., 10.] {
                        ui.selectable_value(&mut toolbar.controller.near_cm, cm, format!("{cm}"));
                    }
                });
            }
            10 => {
                ui.checkbox(&mut toolbar.controller.camera_button, tr!("ui-vr-camera-button"));
                toolbar.controller.camera_preferences(ui);
                ui.add(egui::Slider::new(&mut toolbar.flight_pose, 0.0..=1.).text(tr!("ui-xr-pose")));
                if ui.button(tr!("ui-xr-tracking")).clicked() {
                    section = 16;
                }
                floor_controls(ui, &mut floor);
            }
            6 => {
                ui.strong(tr!("ui-xr-defaults"));
                ui.checkbox(&mut toolbar.room, tr!("ui-xr-room"));
                ui.add(egui::Slider::new(&mut toolbar.step, 3.0..=12.).text(tr!("ui-xr-cascade")));
                ui.add(egui::Slider::new(&mut toolbar.opacity_new, 0.2..=1.).text(tr!("ui-xr-opacity")));
            }
            #[cfg(windows)]
            7 => {
                ui.strong(tr!("ui-xr-defaults"));
                toolbar.capture.draw(ui);
                for (n, setting) in &mut toolbar.apps {
                    ui.collapsing(format!("{} #{n}", tr!("ui-xr-apps-desktops")), |ui| setting.draw(ui));
                }
            }
            8 => {
                let key = id.with("physical");
                if let Some(mut page) = ui.ctx().data_mut(|d| d.remove_temp::<physical::Physical>(key)) {
                    page.workspace_ui(ui, palette, false);
                    ui.ctx().data_mut(|d| d.insert_temp(key.with("apply"), page));
                } else if ui.button(tr!("lx-physical")).clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(key.with("open"), true));
                }
            }
            1 => {
                toolbar.controller.pointer.ui(ui);
                toolbar.controller.preferences(ui, false);
            }
            2 => toolbar.controller.preferences(ui, true),
            3 => {
                ui.add(egui::Slider::new(&mut toolbar.tilt, 20.0..=90.).text(tr!("ui-xr-tilt")));
                ui.add(egui::Slider::new(&mut toolbar.gap, 0.025..=0.4).text(tr!("ui-xr-gap")));
                ui.add(egui::Slider::new(&mut toolbar.closer, -0.15..=0.45).text(tr!("ui-xr-depth")));
                ui.checkbox(&mut toolbar.auto_keyboard, tr!("ui-vr-keyboard-auto"));
                ui.add(egui::Slider::new(&mut toolbar.key_opacity, 0.4..=1.).text(tr!("ui-vr-key-opacity")));
                ui.add(egui::Slider::new(&mut toolbar.keyboard_background, 0.15..=1.).text(tr!("ui-vr-opacity")));
                ui.add(egui::Slider::new(&mut toolbar.keyboard_scale, 0.6..=1.6).text(tr!("ui-vr-key-scale")));
            }
            4 => {
                if let Some((mut presets, names)) = ui.ctx().data(|d| d.get_temp::<(PresetUi, Vec<String>)>(id.with("presets"))) {
                    let action = presets.draw(ui, names.iter());
                    if action.is_some()
                        || ui
                            .ctx()
                            .data(|d| d.get_temp::<(PresetUi, Option<PresetAction>)>(id.with("edit")))
                            .is_none()
                    {
                        ui.ctx().data_mut(|d| d.insert_temp(id.with("edit"), (presets, action)));
                    }
                }
            }
            _ => {
                let tracking = ui.ctx().data(|d| d.get_temp::<[bool; 2]>(id.with("tracking"))).unwrap_or_default();
                toolbar.wrist.preferences(ui, tracking);
                customize(ui, &mut toolbar);
            }
        });
        if toolbar != before.0 || floor != before.1 || arms != before.2 {
            baseline.get_or_insert(before);
        }
        if let Some(saved) = baseline {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr!("common-apply")).clicked() {
                    // Accept the live preview. Calibration and layout commands
                    // already own their own confirmations and undo records.
                } else if ui.button(tr!("common-cancel")).clicked() {
                    (toolbar, floor, arms) = saved;
                } else {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(checkpoint, (saved, (toolbar.clone(), floor, arms))));
                }
            });
        }
        ui.separator();
    });
    ui.ctx().data_mut(|data| {
        data.insert_temp(id.with("section"), section);
        data.insert_temp(id.with("floor"), floor);
        data.insert_temp(id.with("arms"), arms);
        data.insert_temp(id, toolbar);
    });
}

type WindowEntry = (VrWindowId, std::borrow::Cow<'static, str>, Visibility, bool, bool);

fn manager_controls(
    ui: &mut egui::Ui,
    entries: &[WindowEntry],
    manager_action: &mut Option<(VrWindowId, bool, bool)>,
    detach: &mut Option<(VrWindowId, bool)>,
    curved: bool,
) {
    for &(id, ref title, visibility, ready, detached) in entries {
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(title.as_ref()).truncate());
            let native = native_host(id);
            let visible = visibility == Visibility::Visible;
            let label = if visible && (ready || native && !detached) {
                aurora_i18n::tr!("ui-vr-hide")
            } else {
                aurora_i18n::tr!("ui-vr-show")
            };
            if ui.button(label).clicked() {
                *manager_action = Some((id, visible && (ready || native && !detached), false));
            }
            if curved
                && native
                && id != VrWindowId(6)
                && ui
                    .button(if detached {
                        aurora_i18n::tr!("xr108-join")
                    } else {
                        aurora_i18n::tr!("ui-vr-detach")
                    })
                    .clicked()
            {
                *detach = Some((id, !detached));
            }
            if id == VrWindowId(6) && visible && ui.button(aurora_i18n::tr!("ui-chat-attach-to-conversations")).clicked() {
                *detach = Some((id, !detached));
            }
            if ui.button(aurora_i18n::tr!("ui-xr-bring")).clicked() {
                *manager_action = Some((id, false, true));
            }
        });
    }
}

fn customize(ui: &mut egui::Ui, toolbar: &mut vr_workspace_file::Toolbar) {
    use aurora_i18n::tr;
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::Slider::new(&mut toolbar.row, 40.0..=64.).text(tr!("lx-row")));
        ui.checkbox(&mut toolbar.compact, tr!("ui-xr-compact"));
        ui.add(egui::Slider::new(&mut toolbar.rows, 1..=4).text(tr!("ui-xr-rows")));
        ui.add(egui::Slider::new(&mut toolbar.columns, 3..=12).text(tr!("ui-xr-columns")));
    });
    for (i, name) in [tr!("ui-xr-nav"), tr!("ui-xr-status"), tr!("ui-xr-audio")].into_iter().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut toolbar.sections[i], name);
                ui.checkbox(&mut toolbar.below[i], tr!("ui-xr-below"));
            })
        });
    }
    let prior_order = (toolbar.primary.clone(), toolbar.extras.clone());
    let restore_keys = ui.button(tr!("lx-standard-keys")).clicked();
    if restore_keys {
        toolbar.wrist_preset();
    }
    ui.checkbox(&mut toolbar.controller.camera_button, tr!("ui-vr-camera-button"));
    ui.checkbox(&mut toolbar.notices.button, tr!("lx-stage-button"));
    if ui.button(tr!("lx-starter")).clicked() {
        for action in [
            "xr_physical",
            "xr_draw",
            "xr_mask",
            "xr_align",
            "xr_points",
            "xr_lock",
            "xr_inputs",
            "xr_teleport",
        ] {
            if !toolbar.extras.iter().any(|k| k == action) {
                toolbar.extras.push(action.into())
            }
        }
        toolbar.reference_order = false;
        toolbar.rows = toolbar.rows.max(2);
    }
    for (id, _, name) in strip::commands() {
        let mut shown = toolbar.extras.iter().any(|v| v == id);
        ui.horizontal(|ui| {
            if ui.checkbox(&mut shown, name).changed() {
                toolbar.extras.retain(|v| v != id);
                if shown {
                    toolbar.extras.push(id.to_owned());
                }
            }
            if let Some(i) = toolbar.extras.iter().position(|v| v == id) {
                ui.label((i + 1).to_string());
                if i > 0 && ui.small_button("<").clicked() {
                    toolbar.extras.swap(i, i - 1);
                }
                if i + 1 < toolbar.extras.len() && ui.small_button(">").clicked() {
                    toolbar.extras.swap(i, i + 1);
                }
            }
        });
    }
    ui.strong(tr!("ui-vr-toolbar"));
    ui.checkbox(&mut toolbar.finish.simple, tr!("lx-flat"));
    ui.add(egui::Slider::new(&mut toolbar.finish.glow, 0.0..=1.).text(tr!("lx-rim")));
    ui.add(egui::Slider::new(&mut toolbar.finish.brightness, 0.4..=1.).text(tr!("lx-key-light")));
    ui.checkbox(&mut toolbar.finish.hints, tr!("lx-help-keys"));
    ui.add(egui::Slider::new(&mut toolbar.opacity, 0.15..=1.0).text(aurora_i18n::tr!("ui-vr-opacity")));
    ui.add(egui::Slider::new(&mut toolbar.button_opacity, 0.4..=1.).text(tr!("ui-vr-button-opacity")));
    ui.add(egui::Slider::new(&mut toolbar.button_size, 68.0..=114.0).text(aurora_i18n::tr!("ui-vr-button-size")));
    ui.add(egui::Slider::new(&mut toolbar.spacing, 2.0..=16.0).text(aurora_i18n::tr!("ui-vr-button-spacing")));
    ui.checkbox(&mut toolbar.labels, aurora_i18n::tr!("ui-vr-button-labels"));
    let mut move_button = None;
    let mut remove = None;
    for (index, key) in toolbar.primary.iter().enumerate() {
        ui.horizontal(|ui| {
            if let Some(command) = crate::ui::toolbar::command(key) {
                ui.label(aurora_i18n::text(command.key));
            }
            if ui.add_enabled(index > 0, egui::Button::new("↑")).clicked() {
                move_button = Some((index, index - 1));
            }
            if ui.add_enabled(index + 1 < toolbar.primary.len(), egui::Button::new("↓")).clicked() {
                move_button = Some((index, index + 1));
            }
            if ui.small_button("×").clicked() {
                remove = Some(index);
            }
        });
    }
    if let Some((from, to)) = move_button {
        toolbar.primary.swap(from, to);
    }
    if let Some(index) = remove {
        toolbar.primary.remove(index);
    }
    if toolbar.primary.len() < 10 {
        egui::ComboBox::from_id_salt("vr-toolbar-add")
            .selected_text(aurora_i18n::tr!("ui-vr-add-command"))
            .show_ui(ui, |ui| {
                for command in crate::ui::toolbar::COMMANDS {
                    if command.ready
                        && !command.id.starts_with("toolbar_")
                        && !command.id.starts_with("drawer:")
                        && !toolbar.primary.iter().any(|id| id == command.id)
                        && ui.selectable_label(false, aurora_i18n::text(command.key)).clicked()
                    {
                        toolbar.primary.push(command.id.to_owned());
                        ui.close();
                    }
                }
            });
    }
    if !restore_keys && (toolbar.primary != prior_order.0 || toolbar.extras != prior_order.1) {
        toolbar.reference_order = false;
    }
}

// Keep camera recovery and tracking on a fixed row outside the configurable grid.
// The wrist changes both sides. Preferences can still select Auto or mixed sources.
fn wrist_controls(ui: &mut egui::Ui, toolbar: &vr_workspace_file::Toolbar, arms: &mut ArmSettings) -> bool {
    use aurora_i18n::tr;
    let mut reset = false;
    let side = (toolbar.button_size * 0.55).clamp(42., 58.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.;
        let width = (ui.available_width() - 3. * side - 168.).clamp(152., 215.);
        let space = ((ui.available_width() - width - 3. * side - 162.) * 0.5).max(0.);
        ui.add_space(space);
        let ctx = ui.ctx().clone();
        let button = |asset, label: &'static str| {
            let text = egui::RichText::new(label).size(17.).strong();
            if let Some(icon) = icon_texture(&ctx, asset) {
                egui::Button::image_and_text(egui::Image::new((icon.id(), egui::vec2(24., 24.))), text)
            } else {
                egui::Button::new(text)
            }
        };
        let recenter = button("focus-centered", tr!("xr108-recenter"));
        reset = ui
            .add_sized([width, side], recenter)
            .on_hover_text(tr!("xr108-recenter-help"))
            .clicked();
        ui.add_space(4.);
        for (source, asset, tip) in [
            (ArmSource::Joints, "hand-stop", tr!("ui-vr-wrist-hands")),
            (ArmSource::Controller, "lx-controller", tr!("ui-vr-wrist-grips")),
            (ArmSource::Animation, "x", tr!("ui-vr-wrist-animation")),
        ] {
            let active = if !arms.enabled {
                source == ArmSource::Animation
            } else {
                arms.source == [source; 2]
            };
            let choice = icon_texture(ui.ctx(), asset).map_or_else(
                || egui::Button::new(tip),
                |tex| {
                    egui::Button::image(egui::Image::new((tex.id(), egui::Vec2::splat(side * 0.64))).tint(ui.visuals().strong_text_color()))
                },
            );
            let response = ui.add_sized([side, side], choice.selected(active)).on_hover_text(tip);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::unique(("wrist-source", asset)), response.rect));
            if response.clicked() {
                arms.enabled = true;
                arms.source = [source; 2];
                if source != ArmSource::Animation {
                    arms.follow_arms = true;
                }
                if source == ArmSource::Joints {
                    arms.fingers = true;
                }
            }
        }
        ui.add_space(4.);
        let optical = arms.needs_joints();
        let on = optical && arms.hand_interactions;
        let label = if on { tr!("ui-vr-hand-on") } else { tr!("ui-vr-hand-off") };
        let toggle = button("hand-click", label).min_size(egui::vec2(130., side)).selected(on);
        let response = ui
            .add_enabled(optical, toggle)
            .on_hover_text(tr!("ui-vr-hand-help"))
            .on_disabled_hover_text(tr!("ui-vr-digit-help"));
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::unique(("wrist-source", "hand-click")), response.rect));
        if response.clicked() {
            arms.hand_interactions = !arms.hand_interactions;
        }
    });
    reset
}
fn toolbar_row(
    ui: &mut egui::Ui,
    palette: &crate::theme::Palette,
    icons: &mut crate::ui::icons::Icons,
    toolbar: &vr_workspace_file::Toolbar,
    entries: &[WindowEntry],
    status: &Status,
) -> Option<&'static str> {
    use crate::ui::toolbar::command;
    let mut commands = toolbar
        .primary
        .iter()
        .filter_map(|id| command(id))
        .map(|item| (item.id, item.icon, aurora_i18n::text(item.key)))
        .chain(
            toolbar
                .controller
                .camera_button
                .then_some(("xr_camera", "camera-filled", status.mode_name())),
        )
        .chain(
            status
                .sitting
                .then_some(("xr_stand", "arrow-up", aurora_i18n::tr!("common-stand-up"))),
        )
        .chain(toolbar.notices.button.then_some((
            "xr_stage",
            "microphone-filled",
            if toolbar.notices.active {
                aurora_i18n::tr!("lx-stage-on")
            } else {
                aurora_i18n::tr!("lx-stage-off")
            },
        )))
        .chain(Some(("xr_more", "dots", aurora_i18n::tr!("ui-vr-more"))))
        .chain(
            toolbar
                .extras
                .iter()
                .filter_map(|id| strip::commands().into_iter().find(|(cmd, _, _)| id == cmd)),
        )
        .collect::<Vec<_>>();
    if toolbar.reference_order {
        let order = [
            "conversations",
            "people",
            "inventory",
            "xr_selector",
            "xr_apps",
            "preferences",
            "xr_camera",
            "xr_audio",
            "xr_mask",
            "xr_layouts",
            "xr_teleport",
            "xr_more",
        ];
        commands.sort_by_key(|(id, _, _)| order.iter().position(|k| k == id).unwrap_or(12));
    }
    let mut pick = None;
    for row in commands.chunks(strip::columns(toolbar, commands.len())) {
        pick = command_row(ui, palette, icons, toolbar, entries, row.to_vec()).or(pick);
    }
    if let Some((label, _)) = status.delivery.preview
        && ui.button(format!("{label} · {}", status.unread)).clicked()
    {
        pick = Some("xr_prompts");
    }
    if toolbar.controller.badges
        && status.unread > 0
        && let Some(r) = ui
            .ctx()
            .read_response(crate::ui::bars::tool_button_id("xr_prompts"))
            .or_else(|| ui.ctx().read_response(crate::ui::bars::tool_button_id("xr_more")))
    {
        let at = r.rect.right_top() + egui::vec2(-10., 12.);
        ui.painter().circle_filled(at, 13., egui::Color32::from_rgb(185, 34, 48));
        ui.painter().text(
            at,
            egui::Align2::CENTER_CENTER,
            status.unread.min(99),
            egui::FontId::proportional(15.),
            egui::Color32::WHITE,
        );
    }
    pick
}

fn command_row(
    ui: &mut egui::Ui,
    palette: &crate::theme::Palette,
    icons: &mut crate::ui::icons::Icons,
    toolbar: &vr_workspace_file::Toolbar,
    entries: &[WindowEntry],
    commands: Vec<(&'static str, &'static str, &'static str)>,
) -> Option<&'static str> {
    use crate::ui::bars;
    let count = commands.len() as f32;
    let gap = toolbar.spacing.clamp(2.0, 16.0);
    let size = toolbar.button_size.clamp(68.0, 114.0);
    let width = size.min((ui.available_width() - (count - 1.0) * gap) / count);
    let height = size.min(ui.available_height());
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.multiply_opacity(toolbar.button_opacity);
        ui.spacing_mut().item_spacing.x = gap;
        ui.add_space(((ui.available_width() - width * count - gap * (count - 1.0)) * 0.5).max(0.0));
        for (id, icon, label) in commands {
            use aurora_i18n::tr;
            let tip = match id {
                "xr_camera" if label == tr!("vr-mode-avatar") => tr!("xr-avatar-tip"),
                "xr_camera" => tr!("lx-cam-tip"),
                _ => label,
            };
            let label = match id {
                "conversations" => tr!("common-chat"),
                "xr_selector" => tr!("lx-huds"),
                "xr_apps" => tr!("lx-short-apps"),
                "preferences" => tr!("lx-settings-key"),
                "xr_camera" => label,
                "xr_stage" => tr!("lx-stage"),
                "xr_mask" => tr!("lx-passthrough-key"),
                "xr_teleport" => tr!("common-teleport"),
                _ => label,
            };
            let icon = match id {
                "preferences" => "settings-filled",
                "xr_more" => "dots",
                "xr_selector" => "device-vision-pro-filled",
                "xr_mask" => "eye-filled",
                _ => icon,
            };
            icons.prepare_toolbar_icon(ui.ctx(), icon);
            let owner = recovery::button_owner(id);
            let lit = id == "xr_stage" && toolbar.notices.active
                || (id == "xr_lock" && toolbar.controller.comfort.follow == 2)
                || entries
                    .iter()
                    .any(|(window, _, state, ready, _)| Some(*window) == owner && *state == Visibility::Visible && *ready);
            let look = bars::ButtonLook {
                size: egui::vec2(width, height),
                icon: width.min(height) * if toolbar.labels || id == "xr_stand" { 0.47 } else { 0.64 },
                dock: true,
                editing: true,
                ..bars::ButtonLook::bar(width)
            };
            let response = bars::tool_button(ui, palette, icons, id, icon, label, tip, lit, true, look, 0, 0.0, false);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            if toolbar.labels || id == "xr_stand" {
                let font = egui::FontId::proportional((height * 0.17).clamp(12.0, 18.0));
                let galley = ui.painter().layout_no_wrap(label.to_owned(), font, palette.ink);
                let at = response.rect.center_bottom()
                    - egui::vec2(
                        galley.size().x * 0.5,
                        galley.size().y + if response.is_pointer_button_down_on() { 5. } else { 10. },
                    );
                if galley.size().x <= width - 4.0 {
                    ui.painter().galley(at, galley, palette.ink);
                } else {
                    crate::ui::widgets::paint_elided(
                        ui,
                        label,
                        egui::pos2(response.rect.left() + 3.0, at.y + galley.size().y * 0.5),
                        width - 6.0,
                        egui::FontId::proportional(12.0),
                        palette.ink,
                    );
                }
            }
            let held = owner.is_some_and(|owner| recovery::hold(ui.ctx(), &response, owner, toolbar.controller.pointer.hold));
            if id == "xr_camera" && recovery::reset_hold(ui.ctx(), &response, &mut picked) {
                continue;
            }
            if !held && response.clicked() {
                click::trace(|| format!("executed toolbar={id}"));
                picked = Some(id);
            }
        }
    });
    picked
}

fn title(id: VrWindowId) -> &'static str {
    match id {
        NEARBY => aurora_i18n::tr!("ui-chat-conversations-nearby-chat"),
        IM => aurora_i18n::tr!("ui-vr-im-demo-title"),
        TEST => aurora_i18n::tr!("ui-vr-test-title"),
        WORKSPACE => aurora_i18n::tr!("lx-menus"),
        VrWindowId(6) => aurora_i18n::tr!("common-nearby-chat"),
        VrWindowId(7) => aurora_i18n::tr!("ui-vr-conversations"),
        VrWindowId(8) => aurora_i18n::tr!("ui-vr-inventory"),
        VrWindowId(9) => aurora_i18n::tr!("ui-vr-people"),
        VrWindowId(10) => aurora_i18n::tr!("common-preferences"),
        PROMPTS => aurora_i18n::tr!("ui-vr-prompts"),
        DASH => aurora_i18n::tr!("ui-vr-dashboard"),
        GEAR => aurora_i18n::tr!("ui-xr-settings"),
        LAYOUTS => aurora_i18n::tr!("lx-layouts"),
        SIGNOUT => aurora_i18n::tr!("exit-logout"),
        RESCUE => aurora_i18n::tr!("lx-rescue"),
        PHYSICAL => aurora_i18n::tr!("lx-physical"),
        TELEPORT => aurora_i18n::tr!("lx-teleport"),
        MAP => aurora_i18n::tr!("common-mini-map"),
        PERF => aurora_i18n::tr!("ui-xr-performance"),
        APPS | VrWindowId(20..=99) => aurora_i18n::tr!("ui-xr-apps-desktops"),
        SELECTOR => aurora_i18n::tr!("ui-vr-hud-choose"),
        id if hosts::dynamic(id) => aurora_i18n::tr!("lx-window"),
        VrWindowId(n) if n >= 100 => aurora_i18n::tr!("ui-vr-hud-item"),
        KEYBOARD => aurora_i18n::tr!("ui-vr-keyboard"),
        MORE => aurora_i18n::tr!("ui-vr-more"),
        _ => aurora_i18n::tr!("ui-vr-manager-title"),
    }
}

fn manager_position() -> [f32; 2] {
    let x = std::env::var("AURORA_VR_MANAGER_X_M")
        .ok()
        .and_then(|value| value.parse::<f32>().ok());
    let y = std::env::var("AURORA_VR_MANAGER_Y_M")
        .ok()
        .and_then(|value| value.parse::<f32>().ok());
    [
        x.filter(|value| (-0.75..=0.75).contains(value)).unwrap_or(0.0),
        y.filter(|value| (-0.35..=0.65).contains(value)).unwrap_or(-0.38),
    ]
}

fn default_layout(id: VrWindowId, manager_position: [f32; 2]) -> Layout {
    let (geometry, position) = match id {
        NEARBY => (VrPanelGeometry::from_env(), [0.0, 0.0]),
        IM => (VrPanelGeometry::for_window("AURORA_VR_IM"), [0.0, 0.54]),
        TEST => (VrPanelGeometry::for_window("AURORA_VR_TEST"), [0.72, 0.45]),
        WORKSPACE => (VrPanelGeometry::with_dimensions("AURORA_VR_WORKSPACE", [1.6, 0.9]), [0.0, 0.35]),
        VrWindowId(6) => (VrPanelGeometry::for_window("AURORA_VR_NATIVE"), [-0.55, -0.02]),
        VrWindowId(7) => (VrPanelGeometry::for_window("AURORA_VR_NATIVE"), [0.55, 0.05]),
        VrWindowId(8) => (VrPanelGeometry::for_window("AURORA_VR_NATIVE"), [-0.57, 0.55]),
        VrWindowId(9) => (VrPanelGeometry::for_window("AURORA_VR_NATIVE"), [0.57, 0.55]),
        VrWindowId(10) => {
            let mut geometry = VrPanelGeometry::for_window("AURORA_VR_PREFERENCES");
            geometry.pixels[1] = geometry.pixels[1].max(900);
            (geometry, [0.2, 0.18])
        }
        SELECTOR => {
            let mut g = VrPanelGeometry::with_dimensions("AURORA_VR_HUD_LIST", [0.54, 0.57]);
            g.pixels = [1280, 1344];
            g.drop = 0.;
            g.distance = 1.35;
            (g, [-0.65, 0.02])
        }
        PERF => (VrPanelGeometry::with_dimensions("AURORA_VR_PERF", [0.68, 0.36]), [0., 0.]),
        RESCUE | LAYOUTS | SIGNOUT | PHYSICAL => (VrPanelGeometry::with_dimensions("AURORA_VR_PHYSICAL", [1.10, 0.94]), [0., 0.]),
        MAP => (VrPanelGeometry::with_dimensions("AURORA_VR_MAP", [0.68, 0.68]), [0.26, 0.]),
        TELEPORT => (VrPanelGeometry::with_dimensions("AURORA_VR_TELEPORT", [0.85, 0.69]), [0., 0.]),
        GEAR | APPS => (VrPanelGeometry::with_dimensions("AURORA_VR_APPS", [1.04, 0.78]), [0., 0.]),
        VrWindowId(20..=99) => {
            let mut g = VrPanelGeometry::with_dimensions("AURORA_VR_APP", [1.60, 1.20]);
            g.pixels = [2560, 1920];
            g.drop = 0.;
            (g, [0., 0.])
        }
        POPUP => {
            let mut g = VrPanelGeometry::with_dimensions("AURORA_VR_MENU", [0.60, 0.8]);
            g.pixels = [1152, 1536];
            g.drop = 0.;
            g.distance = 1.2;
            (g, [0., 0.])
        }
        PROMPTS => (VrPanelGeometry::with_dimensions("AURORA_VR_PROMPTS", [0.67, 0.62]), [0.52, -0.07]),
        id if hosts::dynamic(id) => {
            let mut g = VrPanelGeometry::with_dimensions("AURORA_VR_FLOATER", [0.88, 0.72]);
            g.pixels = [1280, 960];
            (g, [0., 0.])
        }
        id if dashboard::panel(id) => return dashboard::layout(id),
        KEYBOARD => {
            let mut geometry = VrPanelGeometry::with_dimensions("AURORA_VR_KEYBOARD", [0.96, 0.54]);
            geometry.pixels = [1536, 864];
            (geometry, [0., -0.34])
        }
        MORE => (VrPanelGeometry::with_dimensions("AURORA_VR_MORE", [0.72, 0.62]), [0.0, 0.0]),
        _ => {
            let geometry = VrPanelGeometry::with_dimensions("AURORA_VR_MANAGER", [0.62, 0.24]);
            (geometry, manager_position)
        }
    };
    Layout {
        opacity: 1.,
        title_alpha: 1.,
        logical: None,
        position,
        geometry,
        placement: PanelPlacement::default(),
        origin: None,
        world: None,
        behind: false,
        visibility: if matches!(
            id,
            MORE | KEYBOARD | PROMPTS | SELECTOR | POPUP | APPS | PERF | GEAR | PHYSICAL | LAYOUTS | SIGNOUT | RESCUE
        ) || native_host(id)
        {
            Visibility::Closed
        } else {
            Visibility::Visible
        },
        detached: native_host(id),
    }
}

fn panel_hit(
    ray_origin: glam::Vec3,
    ray_direction: glam::Vec3,
    center: glam::Vec3,
    rotation: glam::Quat,
    geometry: &VrPanelGeometry,
) -> Option<egui::Pos2> {
    let inverse = rotation.inverse();
    let origin = inverse * (ray_origin - center);
    let direction = inverse * ray_direction;
    if direction.z >= -0.0001 {
        return None;
    }
    let t = -origin.z / direction.z;
    if !t.is_finite() || t <= 0.0 {
        return None;
    }
    let at = origin + direction * t;
    let uv = egui::pos2(0.5 + at.x / geometry.metres[0], 0.5 - at.y / geometry.metres[1]);
    if !(0.0..=1.0).contains(&uv.x) || !(0.0..=1.0).contains(&uv.y) {
        return None;
    }
    let rect = geometry.rect();
    Some(egui::pos2(uv.x * rect.width(), uv.y * rect.height()))
}

fn move_window([x, y]: [f32; 2], (dx, dy): (f64, f64), drop: f32) -> [f32; 2] {
    if !dx.is_finite() || !dy.is_finite() {
        return [x, y];
    }
    [
        (x + dx as f32 * 0.0015).clamp(x.min(-0.75), x.max(0.75)),
        (y - dy as f32 * 0.0015).clamp(y.min(drop - 0.55), y.max(drop + 0.55)),
    ]
}

#[derive(Default)]
pub(crate) struct Controls {
    pub(crate) caption: Option<String>,
    pub(crate) editing: bool,
    keyboard: bool,
    allow_keys: bool,
    show_return: bool,
    #[cfg(windows)]
    return_now: bool,
    gear: bool,
    omit_gear: bool,
    offline_im: bool,
    locked: bool,
    pinned: bool,
    pin: bool,
    im_outgoing: Option<String>,
    drag_started: bool,
    minimize: bool,
    reset: bool,
    close: bool,
}

fn draw(
    ui: &mut egui::Ui,
    snapshot: &VrChatSnapshot,
    scale: f32,
    draft: &mut String,
    active: bool,
    send: &mut Option<crate::ui::chat::OutgoingChat>,
    controls: &mut Controls,
) -> f32 {
    egui::Panel::bottom("vr-chat-composer")
        .frame(egui::Frame::new().fill(snapshot.background).inner_margin(12))
        .show(ui, |ui| {
            if controls.offline_im {
                controls.im_outgoing = crate::ui::chat::offline_im_panel(ui, draft, scale, active);
            } else if let Some(crate::ui::chat::ConvAction::Local(outgoing)) = crate::ui::chat::vr_compose(ui, draft, scale, active) {
                *send = Some(outgoing);
            }
        });
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(snapshot.background).inner_margin(14))
        .show(ui, |ui| {
            chrome(
                ui,
                &snapshot.title,
                &crate::theme::Palette {
                    ink: snapshot.foreground,
                    ..crate::theme::Theme::default().palette()
                },
                scale,
                active,
                controls,
            );
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("vr-chat-history")
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for row in snapshot.rows.iter().rev() {
                        let mut job = egui::text::LayoutJob::default();
                        let font_id = egui::FontId::proportional(20.0 * scale);
                        job.append(
                            &row.prefix,
                            0.0,
                            egui::TextFormat {
                                font_id: font_id.clone(),
                                color: row.name_color,
                                ..Default::default()
                            },
                        );
                        job.append(
                            &row.text,
                            0.0,
                            egui::TextFormat {
                                font_id,
                                color: row.text_color,
                                italics: row.italic,
                                ..Default::default()
                            },
                        );
                        ui.add(egui::Label::new(job).wrap().selectable(true));
                    }
                })
                .state
                .clamped_offset()
                .y
        })
        .inner
}

pub(crate) fn viewport_chrome(
    ui: &mut egui::Ui,
    title: &str,
    palette: &crate::theme::Palette,
    alpha: [f32; 2],
    scale: f32,
    active: bool,
    pinned: (bool, bool),
) -> Controls {
    let mut controls = Controls {
        allow_keys: true,
        pinned: pinned.0,
        locked: pinned.1,
        ..Default::default()
    };
    let title = if active
        && ui
            .ctx()
            .data(|d| d.get_temp::<bool>(egui::Id::unique("lantern keyboard away")))
            .unwrap_or(false)
    {
        #[cfg(windows)]
        {
            controls.show_return = true;
        }
        aurora_i18n::tr!("lx-focus-retry")
    } else {
        title
    };
    crate::ui::spatial_style::surface(ui, palette);
    crate::ui::spatial_style::bezel(ui, palette, ui.ctx().content_rect(), active, alpha[0].max(alpha[1]));
    spatial::world::draw_hint(ui, palette);
    let corner = ui.ctx().content_rect().right_bottom();
    let painter = ui
        .ctx()
        .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("xr-resize")));
    for d in [9., 16., 23.] {
        painter.line_segment(
            [corner - egui::vec2(d, 3.), corner - egui::vec2(3., d)],
            egui::Stroke::new(2., palette.ink),
        );
    }
    egui::Panel::top("xr-window-chrome")
        .frame(egui::Frame::new().fill(palette.panel.gamma_multiply(alpha[1])).inner_margin(6))
        .show(ui, |ui| chrome(ui, title, palette, scale, active, &mut controls));
    ui.painter()
        .rect_filled(ui.available_rect_before_wrap(), 0., egui::Color32::BLACK.gamma_multiply(alpha[0]));
    controls
}

fn title_icon(ui: &mut egui::Ui, key: &'static str, tip: &str, enabled: bool, p: &crate::theme::Palette) -> egui::Response {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new("").min_size(egui::vec2(46., 42.)).selected(key == "pinned"),
    );
    crate::ui::spatial_style::keycap(
        ui,
        p,
        response.rect,
        key == "pinned" || key == "lock",
        response.hovered(),
        response.is_pointer_button_down_on(),
    );
    let color = match key {
        "x" => p.danger,
        "pinned" => p.teal,
        _ if response.hovered() => p.violet_light,
        _ => p.ink,
    };
    let asset = match key {
        "pinned" => "pin-filled",
        "pin" => "lx-pin",
        "keyboard" => "keyboard-filled",
        "lock" => "world-filled",
        "settings" => "settings-filled",
        _ => key,
    };
    let handle = icon_texture(ui.ctx(), asset);
    if let Some(h) = handle {
        ui.painter().image(
            h.id(),
            egui::Rect::from_center_size(response.rect.center(), egui::Vec2::splat(30.)),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            color,
        );
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    response.on_hover_text(tip)
}
pub(crate) fn icon_texture(ctx: &egui::Context, asset: &'static str) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("lantern mask", asset));
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(tex);
    }
    let tex = ctx.load_texture(asset, crate::ui::icons::raster(asset, 96)?, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
}
fn chrome(ui: &mut egui::Ui, title: &str, palette: &crate::theme::Palette, scale: f32, active: bool, controls: &mut Controls) {
    if ui.input(|i| i.pointer.primary_released()) {
        let (clicked, dragged) = ui.ctx().interaction_snapshot(|s| (s.clicked.is_some(), s.drag_stopped.is_some()));
        log::info!("XR egui result click={clicked} drag_end={dragged}");
    }
    ui.horizontal(|ui| {
        let title = egui::RichText::new(title).size(23.0 * scale).strong().color(palette.ink);
        controls.drag_started |= ui
            .add_enabled_ui(active, |ui| {
                ui.add_sized(
                    [
                        (ui.available_width() - if controls.show_return { 455. } else { 340. }).max(56.),
                        42.,
                    ],
                    egui::Label::new(title).truncate().selectable(false).sense(egui::Sense::drag()),
                )
            })
            .inner
            .on_hover_text(aurora_i18n::tr!("ui-vr-drag-help"))
            .drag_started_by(egui::PointerButton::Primary);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            controls.close |= title_icon(ui, "x", aurora_i18n::tr!("common-close"), active, palette).clicked();
            #[cfg(windows)]
            if controls.show_return {
                controls.return_now |= ui
                    .add_enabled(
                        active,
                        egui::Button::new(aurora_i18n::tr!("lx-recover-key")).min_size(egui::vec2(110., 40.)),
                    )
                    .clicked();
            }
            if controls.allow_keys {
                let id = ui.scope_id().with("xr-keep-caret");
                if ui.ctx().text_edit_focused()
                    && let Some(editor) = ui.memory(|m| m.focused())
                {
                    ui.ctx().data_mut(|d| d.insert_temp(id, editor));
                }
                let key = title_icon(ui, "keyboard", aurora_i18n::tr!("ui-vr-keyboard"), active, palette);
                if key.clicked() {
                    controls.keyboard = true;
                    if let Some(editor) = ui.ctx().data(|d| d.get_temp::<egui::Id>(id)) {
                        ui.memory_mut(|m| m.request_focus(editor));
                    }
                }
            }
            if !controls.omit_gear {
                controls.gear |= title_icon(ui, "settings", aurora_i18n::tr!("ui-xr-settings"), active, palette).clicked();
            }
            controls.minimize |= title_icon(ui, "minus", aurora_i18n::tr!("ui-vr-hide"), active, palette).clicked();
            controls.reset |= ui
                .add_enabled(active, egui::Button::new(aurora_i18n::tr!("common-reset")))
                .clicked();
            let pin = if controls.pinned && !controls.locked {
                aurora_i18n::tr!("lx-world-lock")
            } else if controls.locked {
                aurora_i18n::tr!("ui-vr-unpin")
            } else {
                aurora_i18n::tr!("ui-vr-pin")
            };
            controls.pin |= title_icon(
                ui,
                if controls.locked {
                    "lock"
                } else if controls.pinned {
                    "pinned"
                } else {
                    "pin"
                },
                pin,
                active,
                palette,
            )
            .clicked();
        });
    });
}

pub(crate) fn cursor(ctx: &egui::Context, at: egui::Pos2) {
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("vr-pointer")));
    let panel = ctx.content_rect();
    let inward_x = if at.x + 18.0 > panel.right() { -1.0 } else { 1.0 };
    let inward_y = if at.y + 22.0 > panel.bottom() { -1.0 } else { 1.0 };
    painter.add(egui::Shape::convex_polygon(
        vec![
            at,
            at + egui::vec2(3.0 * inward_x, 21.0 * inward_y),
            at + egui::vec2(16.0 * inward_x, 14.0 * inward_y),
        ],
        egui::Color32::from_rgb(255, 236, 90),
        egui::Stroke::new(1.7, egui::Color32::BLACK),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracking_frame(ctx: &egui::Context, click: Option<egui::Id>, mut render: impl FnMut(&mut egui::Ui)) {
        let position = click.map(|id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap().center());
        for pressed in [true, false] {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640., 720.))),
                ..Default::default()
            };
            if let Some(pos) = position {
                input.events = vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ];
            }
            crate::ui::login::test_output(ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| render(ui));
            }));
        }
    }

    #[test]
    fn vr_avatar_camera_wrist_presets_accept_primary_clicks() {
        use aurora_i18n::tr;
        let ctx = egui::Context::default();
        let mut tools = avatar_controls::Tools::default();
        let draw = |tools: &mut avatar_controls::Tools, id| {
            tracking_frame(&ctx, id, |ui| {
                let start = ui.next_widget_position().y;
                assert!(tools.draw(ui).is_none());
                assert!(ui.next_widget_position().y - start < 225.);
            })
        };
        draw(&mut tools, None);
        let mut right = 0.;
        use std::f32::consts::PI;
        for (label, yaw) in [
            (tr!("controls-view-front"), PI),
            (tr!("controls-view-rear"), 0.),
            (tr!("ui-vr-left"), -PI / 2.),
            (tr!("ui-vr-right"), PI / 2.),
        ] {
            let id = egui::Id::unique(("avatar-view", label));
            let rect = ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
            assert!(rect.left() >= right && rect.height() >= 40. && rect.right() <= 640.);
            right = rect.right();
            draw(&mut tools, Some(id));
            assert_eq!(tools.selection(), Some(yaw));
        }
    }

    #[test]
    fn vr_tracking_apply_is_above_calibration_and_cancel_restores_the_applied_value() {
        let ctx = egui::Context::default();
        let id = toolbar_preferences_id();
        let initial = ArmSettings {
            enabled: true,
            source: [ArmSource::Joints; 2],
            fingers: true,
            ..Default::default()
        };
        ctx.data_mut(|d| {
            d.insert_temp(id, vr_workspace_file::Toolbar::default());
            d.insert_temp(id.with("arms"), initial);
            d.insert_temp(id.with("section"), 16usize);
        });
        let pass = |click| tracking_frame(&ctx, click, |ui| toolbar_preferences(ui, &crate::theme::Theme::default().palette()));
        pass(None);
        let apply = id.with("tracking-apply");
        let master = id.with("tracking-master");
        let rect = |key| ctx.data(|d| d.get_temp::<egui::Rect>(key)).unwrap();
        let enabled = || ctx.data(|d| d.get_temp::<ArmSettings>(id.with("arms"))).unwrap().enabled;
        let fixed = rect(apply);
        assert!(fixed.bottom() < rect(master).top() && rect(master).bottom() < 720.);
        pass(Some(master));
        assert!(!enabled());
        assert_eq!(fixed, rect(apply));
        pass(Some(apply));
        type Values = (vr_workspace_file::Toolbar, FloorHeight, ArmSettings);
        assert!(ctx.data(|d| d.get_temp::<(Values, Values)>(id.with("preview"))).is_none());
        pass(Some(master));
        assert!(enabled());
        pass(Some(id.with("tracking-cancel")));
        assert!(!enabled());
    }

    #[test]
    fn vr_tracking_wrist_modes_clicks_and_calibration_are_independent() {
        let ctx = egui::Context::default();
        let toolbar = vr_workspace_file::Toolbar::default();
        let mut arms = ArmSettings {
            wrist_pitch_deg: -68,
            hand_trim_deg: [[3, 7, 4], [-6, 5, 1]],
            ..Default::default()
        };
        let original = arms;
        let key = |asset: &'static str| egui::Id::unique(("wrist-source", asset));
        let pass = |arms: &mut ArmSettings, click| {
            tracking_frame(&ctx, click, |ui| {
                assert!(!wrist_controls(ui, &toolbar, arms));
            })
        };
        pass(&mut arms, None);
        let mut edge = 0.;
        for asset in ["hand-stop", "lx-controller", "x", "hand-click"] {
            assert!(icon_texture(&ctx, asset).is_some());
            let rect = ctx.data(|d| d.get_temp::<egui::Rect>(key(asset))).unwrap();
            assert!(
                rect.width() >= 40. && rect.height() >= 40. && rect.left() > edge && rect.right() <= 640.,
                "{asset} {rect:?}"
            );
            edge = rect.right();
        }
        pass(&mut arms, Some(key("hand-stop")));
        assert_eq!(arms.optical_hands(), [true; 2]);
        assert!(arms.fingers && arms.follow_arms && !arms.hand_interactions);
        for on in [true, false] {
            pass(&mut arms, Some(key("hand-click")));
            assert_eq!(arms.hand_interactions, on);
            assert!(arms.needs_joints() && arms.fingers);
        }
        for (asset, mode) in [("lx-controller", ArmSource::Controller), ("x", ArmSource::Animation)] {
            pass(&mut arms, Some(key(asset)));
            assert_eq!(arms.source, [mode; 2]);
            assert!(!arms.needs_joints());
            pass(&mut arms, Some(key("hand-click")));
            assert!(!arms.hand_interactions);
        }
        assert_eq!(arms.wrist_pitch_deg, original.wrist_pitch_deg);
        assert_eq!(arms.hand_trim_deg, original.hand_trim_deg);
    }

    #[test]
    fn vr_floor_reset_uses_native_preferences_and_leaves_toolbar_alone() {
        let ctx = egui::Context::default();
        let key = toolbar_preferences_id();
        let original = vr_workspace_file::Toolbar::default();
        let floor = FloorHeight {
            standing_cm: 5,
            sitting_cm: -3,
            use_height: FloorMode::Sitting,
        };
        ctx.data_mut(|d| {
            d.insert_temp(key, original.clone());
            d.insert_temp(key.with("floor"), floor);
            d.insert_temp(key.with("section"), 10usize);
        });
        let pass = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900., 1200.))),
                events,
                ..Default::default()
            };
            crate::ui::login::test_output(ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    toolbar_preferences(ui, &crate::theme::Theme::default().palette());
                });
            }));
        };
        pass(vec![]);
        pass(vec![]);
        assert_eq!(ctx.data(|d| d.get_temp::<FloorHeight>(key.with("floor"))), Some(floor));
        let pos = ctx.data(|d| d.get_temp::<egui::Rect>(key.with("floor-reset"))).unwrap().center();
        for pressed in [true, false] {
            pass(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
        assert_eq!(
            ctx.data(|d| d.get_temp::<FloorHeight>(key.with("floor"))),
            Some(FloorHeight::default())
        );
        assert!(ctx.data(|d| d.get_temp::<vr_workspace_file::Toolbar>(key)) == Some(original));
    }

    #[test]
    fn vr_old_docked_layout_opens_independent_tools_without_wall() {
        for (id, _) in NATIVE_WINDOWS {
            let mut layout = default_layout(id, [0.; 2]);
            layout.visibility = Visibility::Visible;
            layout.detached = false;
            standalone(id, &mut layout);
            assert!(native_visible(&layout, false));
        }
        let mut wall = default_layout(WORKSPACE, [0.; 2]);
        wall.visibility = Visibility::Visible;
        standalone(WORKSPACE, &mut wall);
        assert!(wall.visibility == Visibility::Closed);
        let mut chat = crate::ui::chat::ChatUi::default();
        let ctx = egui::Context::default();
        chat.set_vr_nearby(&ctx, true);
        assert!(chat.nearby_apart());
        chat.set_vr_nearby(&ctx, false);
        assert!(!chat.nearby_apart());
    }

    #[test]
    fn vr_1061_closed_workspace_retains_geometry_across_repeated_restores() {
        let mut wall = default_layout(WORKSPACE, [0.; 2]);
        wall.position = [-1.33, 0.52];
        wall.geometry.metres = [1.78, 1.02];
        wall.geometry.pixels = [1280, 640];
        wall.placement.pinned = true;
        wall.placement.yaw = 0.63;
        wall.placement.pitch = -0.33;
        wall.placement.roll = 0.11;
        for _ in 0..16 {
            wall.visibility = Visibility::Visible;
            standalone(WORKSPACE, &mut wall);
            wall = vr_workspace_file::snapshot([(WORKSPACE, &wall)].into_iter())[&WORKSPACE.0].restore();
            assert!(wall.visibility == Visibility::Closed && wall.placement.pinned);
            assert_eq!(wall.geometry.metres, [1.78, 1.02]);
            assert_eq!(wall.geometry.pixels, [1280, 640]);
            assert_eq!(wall.position, [-1.33, 0.52]);
            assert_eq!([wall.placement.yaw, wall.placement.pitch, wall.placement.roll], [0.63, -0.33, 0.11]);
        }
    }
    #[test]
    fn vr_world_entry_after_login_waits_for_focus_and_modal() {
        let mut edge = Entry::default();
        assert!(!edge.begin(false, true, false, 2));
        assert!(!edge.begin(true, false, false, 2));
        assert!(!edge.begin(true, true, true, 2));
        assert!(edge.begin(true, true, false, 2));
        assert!(!edge.begin(true, true, false, 2));
        assert!(!edge.begin(true, false, false, 2));
        assert!(edge.begin(true, true, false, 2));
        assert!(edge.begin(true, true, false, 3));
    }
    #[test]
    fn vr_offline_teleport_offer_request_and_return_offer() {
        let mut world = World::new(Arc::new(crate::scene::avatar::AvatarLibrary::load()));
        demo_requests(&mut world.notifications);
        assert_eq!(world.notifications.list.iter().filter(|n| n.interactive()).count(), 3);
        let mut status = Status::default();
        assert!(status.inbox(&world, &Default::default()));
        assert!(status.replies.is_empty());
    }
    #[test]
    fn vr_native_background_and_title_restore_without_dimming_text() {
        let ctx = egui::Context::default();
        let palette = crate::theme::Theme::default().palette();
        for title in ["Conversations", "Inventory", "People", "Preferences"] {
            for alpha in [1., 0.99, 0.6, 0., 1.] {
                let output = crate::ui::login::test_output(ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960., 650.))),
                        ..Default::default()
                    },
                    |ui| {
                        viewport_chrome(ui, title, &palette, [alpha, 1.], 1., true, (true, false));
                        ui.colored_label(egui::Color32::WHITE, "Message");
                    },
                ));
                let mut background = 0;
                let mut text = false;
                let mut header = false;
                for shape in output.shapes {
                    match shape.shape {
                        egui::Shape::Rect(r) if r.rect.width() > 850. && r.rect.height() > 300. => background = r.fill.a(),
                        egui::Shape::Rect(r) if r.rect.width() > 850. && r.fill == palette.panel => header = true,
                        egui::Shape::Text(t) if t.galley.text() == "Message" => text = true,
                        _ => {}
                    }
                }
                assert_eq!(background, egui::Color32::BLACK.gamma_multiply(alpha).a(), "{title}");
                assert!(header && text, "{title}: header {header}, text {text}");
            }
        }
    }
    #[test]
    fn vr_title_masks_have_visible_ink() {
        let ctx = egui::Context::default();
        for name in [
            "lx-physical-workspace",
            "lx-draw-portal",
            "lx-passthrough",
            "lx-teleport",
            "lx-calibrate",
            "lx-realign",
            "lx-edit-points",
            "lx-add-point",
            "lx-proximity",
            "lx-controller",
            "lx-laser-depth",
            "lx-body-lock",
            "lx-pin",
            "pin-filled",
            "keyboard-filled",
            "world-filled",
            "device-vision-pro-filled",
            "layout-grid-filled",
            "settings-filled",
            "lx-settings",
            "lx-keyboard",
            "lx-close",
            "lx-recover",
            "lx-toolbar",
            "lx-favorites",
            "lx-notifications",
            "lx-desktop-apps",
            "lx-desk-bind",
            "lx-lock",
            "lx-more",
            "minus",
        ] {
            let icon = crate::ui::icons::raster(name, 48).unwrap();
            assert!(
                icon.pixels.iter().any(|v| v.a() > 200) && icon.pixels.iter().any(|v| v.a() == 0),
                "{name}"
            );
            assert_eq!(icon_texture(&ctx, name).unwrap().size(), [96, 96]);
        }
    }
    #[test]
    fn vr_notifications_only_raise_new_requests_and_track_seating() {
        use crate::world::notifications::{Data, Kind};
        let mut world = World::new(Arc::new(crate::scene::avatar::AvatarLibrary::load()));
        let mut t = vr_workspace_file::Toolbar::default();
        let mut status = Status::default();
        world.notifications.push(Kind::Info, "Passive", "", Data::None);
        assert!(!status.inbox(&world, &t));
        assert_eq!(status.pending, 0);
        world.notifications.push(
            Kind::Teleport,
            "One",
            "",
            Data::TeleportRequest {
                from: uuid::Uuid::nil(),
                invite: 1,
            },
        );
        assert!(status.inbox(&world, &t));
        assert_eq!(status.sitting, world.agent.is_sitting());
        assert!(!status.inbox(&world, &t));
        t.notices.active = true;
        world.notifications.push(
            Kind::Teleport,
            "Two",
            "",
            Data::TeleportRequest {
                from: uuid::Uuid::nil(),
                invite: 2,
            },
        );
        assert!(!status.inbox(&world, &t));
        t.notices.active = false;
        assert!(!status.inbox(&world, &t));
        assert!(status.replies.is_empty());
        assert!(status.delivery.preview.is_some());
        world.notifications.clear_info();
        assert_eq!(world.notifications.list.len(), 2);
        assert_eq!(status.pending, 2);
        assert!(world.notifications.list.iter().all(|n| n.interactive()));
    }

    #[test]
    fn vr_1061_wrist_toggle_is_independent_and_preserves_custom_commands() {
        use crate::ui::{bars, icons, widgets::elide_tests::Frames};
        let mut frames = Frames::new();
        frames.screen_size = egui::vec2(1250., 450.);
        let mut t = vr_workspace_file::Toolbar::default();
        t.notices.button = true;
        let mut textures = icons::Icons::default();
        let p = crate::theme::Theme::default().palette();
        let mut hit = None;
        let mut draw = |ui: &mut egui::Ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                hit = toolbar_row(ui, &p, &mut textures, &t, &[], &Status::default());
            });
        };
        frames.run(vec![], &mut draw);
        frames.run(vec![], &mut draw);
        let at = frames.ctx.read_response(bars::tool_button_id("xr_stage")).unwrap().rect.center();
        for pressed in [true, false] {
            frames.run(
                vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                &mut draw,
            );
        }
        assert_eq!(hit, Some("xr_stage"));
        assert!(!t.notices.active);
        assert_eq!(native_command("minimap"), Some(MAP));
        assert_eq!(recovery::button_owner("radar"), Some(VrWindowId(9)));
    }
    #[test]
    fn vr_1061_emergency_is_not_part_of_any_saved_preset() {
        let l = default_layout(RESCUE, [0.; 2]);
        assert!(!dashboard::panel(RESCUE) && !native_host(RESCUE) && !app_panel(RESCUE));
        assert!(vr_workspace_file::snapshot([(RESCUE, &l), (SIGNOUT, &l)].into_iter()).is_empty());
        for _ in 0..64 {
            let mut l = default_layout(MAP, [0.; 2]);
            standalone(MAP, &mut l);
            assert!(l.detached);
            let restored = vr_workspace_file::snapshot([(MAP, &l)].into_iter())[&MAP.0].restore();
            assert!(restored.detached);
        }
    }
    #[test]
    fn vr_reflow_changes_one_axis_without_changing_render_target() {
        let mut layout = default_layout(WORKSPACE, [0.; 2]);
        let before = layout.viewport();
        let p = layout.geometry.rect().center();
        layout.reflow([0.2, 0.1], [true, false]);
        assert!(layout.viewport()[0] > before[0]);
        assert_eq!(layout.viewport()[1], before[1]);
        let width = layout.viewport()[0];
        layout.reflow([0.2, 0.1], [false, true]);
        assert_eq!(width, layout.viewport()[0]);
        assert!(layout.viewport()[1] > before[1]);
        assert_eq!(layout.geometry.pixels, before);
        assert!(layout.point(WORKSPACE, p).distance(window_rect(WORKSPACE, &layout).center()) < 0.01);
        assert_eq!(
            layout.edges(WORKSPACE, window_rect(WORKSPACE, &layout).right_bottom()),
            Some([true, true])
        );
    }

    #[test]
    fn vr_placement_toolbar_renders_catalogue_icons_and_scales_pointer_targets() {
        use crate::ui::{bars, icons, toolbar, widgets::elide_tests::Frames};
        let mut frame = Frames::new();
        frame.screen_size = egui::vec2(640.0, 180.0);
        let mut textures = icons::Icons::default();
        let palette = crate::theme::Theme::default().palette();
        let mut settings = vr_workspace_file::Toolbar::default();
        let mut previous = 0.0;
        for size in [68.0, 106.0] {
            settings.button_size = size;
            settings.labels = size > 70.0;
            let mut picked = None;
            let mut draw = |ui: &mut egui::Ui| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().inner_margin(10))
                    .show(ui, |ui| {
                        chrome(ui, title(MANAGER), &palette, 1.0, true, &mut Controls::default());
                        ui.add_enabled_ui(true, |ui| {
                            picked = toolbar_row(ui, &palette, &mut textures, &settings, &[], &Status::default());
                        });
                    });
            };
            // egui resolves pointer ownership against the preceding pass.
            frame.run(vec![], &mut draw);
            frame.run(vec![], &mut draw);
            let mut last_right = 0.0;
            for id in PRIMARY_COMMANDS.into_iter().chain(["xr_more", "xr_keyboard", "xr_hide"]) {
                let response = frame.ctx.read_response(bars::tool_button_id(id)).unwrap();
                assert!(response.rect.left() >= last_right);
                assert!(response.rect.right() <= frame.screen_size.x);
                assert!(response.rect.height() > previous, "{id}: {:?}, previous {previous}", response.rect);
                last_right = response.rect.right();
            }
            let button = frame.ctx.read_response(bars::tool_button_id("inventory")).unwrap();
            previous = button.rect.height();
            let pos = button.rect.center();
            for pressed in [true, false] {
                frame.run(
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    &mut draw,
                );
            }
            assert_eq!(picked, Some("inventory"));
            for key in PRIMARY_COMMANDS {
                let icon = if key == "preferences" {
                    "settings-filled"
                } else {
                    toolbar::command(key).unwrap().icon
                };
                assert!(icons::raster(icons::alias_target(icon).unwrap_or(icon), 144).is_some());
                assert_eq!(textures.get(icon).unwrap().size(), [144, 144]);
            }
        }
    }

    #[test]
    fn vr_toolbar_toggle_tracks_docked_and_detached_ownership() {
        let mut layout = default_layout(native_command("inventory").unwrap(), [0., 0.]);
        layout.visibility = Visibility::Visible;
        assert!(layout.detached);
        layout.detached = false;
        assert!(native_visible(&layout, true));
        assert!(!native_visible(&layout, false));
        layout.detached = true;
        layout.placement.pinned = true;
        let original = layout.position;
        for _ in 0..4 {
            layout.visibility = if native_visible(&layout, false) {
                Visibility::Closed
            } else {
                Visibility::Visible
            };
        }
        assert!(native_visible(&layout, false) && layout.placement.pinned);
        assert_eq!(layout.position, original);
    }
    #[test]
    fn vr_registry_retains_independent_native_layouts() {
        let mut layouts = BTreeMap::new();
        for id in [NEARBY, IM, TEST, MANAGER] {
            layouts.insert(id, default_layout(id, [0.0, -0.38]));
        }
        let nearby = layouts[&NEARBY].position;
        let im = layouts.get_mut(&IM).unwrap();
        im.position = [0.4, 0.2];
        im.visibility = Visibility::Minimized;
        assert_eq!(layouts.len(), 4);
        assert_eq!(layouts[&NEARBY].position, nearby);
        assert!(layouts[&TEST].visibility == Visibility::Visible);
        assert_eq!(layouts[&IM].position, [0.4, 0.2]);
    }

    #[test]
    fn vr_window_motion_is_bounded_independently_of_the_other_panel() {
        assert_eq!(move_window([0.0, 0.0], (2000.0, 2000.0), 0.0), [0.75, -0.55]);
        assert_eq!(move_window([0.0, 0.0], (-2000.0, -2000.0), 0.0), [-0.75, 0.55]);
        assert_eq!(move_window([0.2, 0.3], (f64::NAN, 20.0), 0.0), [0.2, 0.3]);
    }

    #[test]
    fn vr_offline_im_composer_leaves_nearby_draft_and_dispatch_untouched() {
        use crate::ui::widgets::elide_tests::Frames;
        let mut frame = Frames::new();
        let mut draft = String::from("hello Nova");
        frame.run(vec![], |ui| {
            crate::ui::chat::offline_im_panel(ui, &mut draft, 1.0, true);
        });
        frame
            .ctx
            .memory_mut(|memory| memory.request_focus(egui::Id::unique("vr-nearby-draft")));
        let mut sent = None;
        frame.run(
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: Some(egui::Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            |ui| sent = crate::ui::chat::offline_im_panel(ui, &mut draft, 1.0, true),
        );
        assert_eq!(sent.as_deref(), Some("hello Nova"));
        assert!(draft.is_empty());
    }

    #[test]
    fn vr_offline_im_keeps_outgoing_and_demo_reply_in_its_own_history() {
        let mut im = OfflineIm::default();
        let ink = egui::Color32::WHITE;
        assert_eq!(im.snapshot(egui::Color32::BLACK, ink).rows.len(), 1);
        im.send("hello".to_owned(), ink);
        assert_eq!(im.rows[0].text, "hello");
        im.reply = Some(Instant::now());
        let snapshot = im.snapshot(egui::Color32::BLACK, ink);
        assert_eq!(snapshot.rows.len(), 3);
        assert_eq!(snapshot.rows[0].prefix, "Nova: ");
        assert_eq!(snapshot.rows[1].text, "hello");
        assert!(im.reply.is_none());
    }

    #[test]
    fn vr_avatar_mouse_capture_respects_editors_and_window_grabs() {
        use winit::event::{DeviceId, ElementState, MouseButton};
        let mut state = offline_state();
        let event = |state| WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        };
        let down = event(ElementState::Pressed);
        let up = event(ElementState::Released);
        assert!(!state.avatar_mouse(&down, true));
        state.modifiers.alt = true;
        state.keyboard.editing = Some(NEARBY);
        assert!(!state.avatar_mouse(&down, true));
        state.keyboard.editing = None;
        state.dragging = Some(MANAGER);
        assert!(!state.avatar_mouse(&down, true));
        state.dragging = None;
        assert!(state.avatar_mouse(&down, true));
        state.modifiers.ctrl = true;
        assert!(state.avatar_drag(glam::Vec2::ONE, 900., 2.));
        state.modifiers.alt = false;
        assert!(state.avatar_mouse(&up, true));
        assert!(!state.avatar_drag(glam::Vec2::ONE, 900., 2.));
        assert!(!state.avatar_mouse(&up, true));
        state.modifiers.alt = true;
        assert!(state.avatar_mouse(&down, true));
        state.avatar_tools.cancel_input();
        assert!(!state.avatar_drag(glam::Vec2::ONE, 900., 2.));
    }

    pub(super) fn offline_state() -> State {
        State {
            avatar_tools: Default::default(),
            #[cfg(windows)]
            apps: Default::default(),
            enabled: true,
            demo_limit: usize::MAX,
            next_message: None,
            sent: 0,
            refresh_after: None,
            snapshot: None,
            router: Router::configure(),
            surfaces: BTreeMap::new(),
            keyboard: Default::default(),
            physical: Default::default(),
            spatial: Default::default(),
            restored: Default::default(),
            stack: Vec::new(),
            recover: Vec::new(),
            recovery_note: None,
            floaters: Default::default(),
            foreground_notice: None,
            layouts: BTreeMap::new(),
            workspace: None,
            joint_status: JointStatus::default(),
            desktop_windows: None,
            native_workspace: false,
            native_changes: BTreeMap::new(),
            toolbar_command: None,
            next_workspace_save: None,
            presets: PresetUi::default(),
            gear: None,
            pending_preset: None,
            open_vr_settings: true,
            manager_position: [0.0, -0.25],
            active: NEARBY,
            im: OfflineIm::default(),
            offline_im_enabled: false,
            edit_mesh: None,
            status: Status::default(),
            dragging: None,
            aim: egui::Vec2::ZERO,

            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn vr_chat_demo_messages_refresh_the_nearby_snapshot() {
        let mut state = offline_state();
        let mut world = World::new(Arc::new(crate::scene::avatar::AvatarLibrary::load()));
        let ink = egui::Color32::WHITE;
        let background = egui::Color32::BLACK;
        let before = state.snapshot(&world, background, ink).unwrap();
        let position = glam::Vec3::new(128.0, 128.0, 20.0);
        assert!(state.demo_message(position, false).is_none());
        for _ in 0..2 {
            state.next_message = Some(Instant::now());
            let incoming = state.demo_message(position, true).expect("scheduled demo chat message");
            world.apply(incoming);
        }
        state.refresh_after = None;
        let after = state.snapshot(&world, background, ink).unwrap();
        assert!(!Arc::ptr_eq(&before, &after));
        assert_eq!(after.rows.len(), 2);
        assert_ne!(after.rows[0].prefix, after.rows[1].prefix);
        assert!(after.rows.iter().all(|row| row.prefix.starts_with('[') && !row.text.is_empty()));
        assert!(Arc::ptr_eq(&after, &state.snapshot(&world, background, ink).unwrap()));
    }

    #[test]
    fn vr_chat_scrolling_stays_on_older_rows_when_new_chat_arrives() {
        use crate::ui::widgets::elide_tests::Frames;
        let mut frame = Frames::new();
        frame.screen_size = egui::vec2(640.0, 320.0);
        let mut chat = VrChatSnapshot {
            title: "Nearby Chat".into(),
            background: egui::Color32::BLACK,
            foreground: egui::Color32::WHITE,
            rows: (0..40)
                .rev()
                .map(|n| aurora_render::VrChatRow {
                    prefix: "[12:34] Demo: ".into(),
                    text: format!("Message {n}"),
                    name_color: egui::Color32::LIGHT_BLUE,
                    text_color: egui::Color32::WHITE,
                    italic: false,
                })
                .collect(),
        };
        let mut draft = String::new();
        let run = |frame: &mut Frames, chat: &VrChatSnapshot, draft: &mut String, events| {
            let mut offset = 0.0;
            frame.run(events, |ui| {
                offset = draw(ui, chat, 1.0, draft, true, &mut None, &mut Controls::default());
            });
            offset
        };
        run(&mut frame, &chat, &mut draft, vec![]);
        let bottom = run(&mut frame, &chat, &mut draft, vec![]);
        run(
            &mut frame,
            &chat,
            &mut draft,
            vec![
                egui::Event::PointerMoved(egui::pos2(100.0, 100.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, 7.0),
                    modifiers: egui::Modifiers::NONE,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                },
            ],
        );
        let mut scrolled = 0.0;
        for _ in 0..40 {
            scrolled = run(&mut frame, &chat, &mut draft, vec![]);
        }
        assert!(
            scrolled < bottom - 20.0,
            "wheel should move toward old messages ({scrolled} < {bottom})"
        );
        let mut row = chat.rows[0].clone();
        row.text = "New phone-free demo message".into();
        chat.rows.insert(0, row);
        let with_new = run(&mut frame, &chat, &mut draft, vec![]);
        assert!(
            (scrolled - with_new).abs() < 1.0,
            "reading position changed: {scrolled} -> {with_new}"
        );
    }

    #[test]
    fn vr_chat_composer_edits_pastes_and_sends_through_the_demo_echo() {
        use crate::ui::widgets::elide_tests::Frames;
        let mut frame = Frames::new();
        let draft_id = egui::Id::unique("vr-nearby-draft");
        let mut draft = String::new();
        let mut outgoing = None;
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        };
        frame.run(vec![], |ui| {
            crate::ui::chat::vr_compose(ui, &mut draft, 1.0, true);
        });
        frame.ctx.memory_mut(|memory| memory.request_focus(draft_id));
        frame.run(
            vec![
                egui::Event::Paste("hello!".into()),
                key(egui::Key::Backspace, egui::Modifiers::NONE),
            ],
            |ui| {
                crate::ui::chat::vr_compose(ui, &mut draft, 1.0, true);
            },
        );
        assert_eq!(draft, "hello");
        let command = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let (_, platform) = frame.run_with_output(vec![key(egui::Key::A, command), egui::Event::Copy], |ui| {
            crate::ui::chat::vr_compose(ui, &mut draft, 1.0, true);
        });
        assert!(
            platform
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(text) if text == "hello"))
        );
        frame.run(vec![key(egui::Key::Enter, egui::Modifiers::NONE)], |ui| {
            if let Some(crate::ui::chat::ConvAction::Local(chat)) = crate::ui::chat::vr_compose(ui, &mut draft, 1.0, true) {
                outgoing = Some(chat);
            }
        });
        let outgoing = outgoing.expect("Enter dispatches local chat");
        assert!(draft.is_empty());
        let replies = crate::demo::demo_reply(&aurora_net::NetCommand::Chat {
            message: outgoing.message,
            channel: outgoing.channel,
            chat_type: outgoing.chat_type,
        });
        assert!(
            replies
                .iter()
                .any(|event| matches!(event, aurora_net::NetEvent::Chat(chat) if chat.message == "hello"))
        );
    }

    #[test]
    fn vr_chat_profile_cpu_for_idle_scroll_and_keyboard_frames() {
        use crate::ui::widgets::elide_tests::Frames;
        let mut frame = Frames::new();
        frame.screen_size = egui::vec2(640.0, 320.0);
        let chat = VrChatSnapshot {
            title: "Nearby Chat".into(),
            background: egui::Color32::BLACK,
            foreground: egui::Color32::WHITE,
            rows: (0..40)
                .rev()
                .map(|n| aurora_render::VrChatRow {
                    prefix: "[12:34] Demo: ".into(),
                    text: format!("Demo message {n} in the test plaza"),
                    name_color: egui::Color32::LIGHT_BLUE,
                    text_color: egui::Color32::WHITE,
                    italic: false,
                })
                .collect(),
        };
        let mut draft = String::new();
        frame.run(vec![], |ui| {
            draw(ui, &chat, 1.0, &mut draft, true, &mut None, &mut Controls::default());
        });
        for phase in ["idle", "scroll", "keyboard"] {
            if phase == "keyboard" {
                frame
                    .ctx
                    .memory_mut(|memory| memory.request_focus(egui::Id::unique("vr-nearby-draft")));
            }
            let mut elapsed = Duration::ZERO;
            for n in 0..32 {
                let events = match phase {
                    "scroll" => vec![
                        egui::Event::PointerMoved(egui::pos2(120.0, 120.0)),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Line,
                            delta: egui::vec2(0.0, if n % 2 == 0 { 2.0 } else { -1.0 }),
                            modifiers: egui::Modifiers::NONE,
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Wheel,
                        },
                    ],
                    "keyboard" => vec![egui::Event::Text("a".into())],
                    _ => vec![],
                };
                let start = Instant::now();
                frame.run(events, |ui| {
                    draw(ui, &chat, 1.0, &mut draft, true, &mut None, &mut Controls::default());
                });
                elapsed += start.elapsed();
            }
            eprintln!(
                "VR chat headless UI phase={phase} frames=32 mean_cpu_ms={:.3}",
                elapsed.as_secs_f64() * 1000.0 / 32.0
            );
        }
        assert_eq!(draft.len(), 32);
    }
}

#[derive(Default)]
struct MouseIntent(Option<(Instant, f64, f64)>);
impl MouseIntent {
    fn intent(&mut self, d: (f64, f64), now: Instant) -> bool {
        let (at, x, y) = self
            .0
            .filter(|(t, _, _)| now.duration_since(*t).as_millis() <= 65)
            .unwrap_or((now, 0., 0.));
        let (x, y) = (x + d.0, y + d.1);
        let ready = x * x + y * y >= 4.;
        self.0 = (!ready).then_some((at, x, y));
        ready
    }
}
#[test]
fn vr108_deliberate_mouse_takes_pointer_without_drift() {
    let mut gate = MouseIntent::default();
    let now = Instant::now();
    assert!(!gate.intent((1., 0.), now));
    assert!(!gate.intent((-1., 0.), now));
    assert!(!gate.intent((1., 0.), now));
    assert!(!gate.intent((1., 0.), now + std::time::Duration::from_millis(100)));
    assert!(gate.intent((1., 0.), now + std::time::Duration::from_millis(101)));
    assert!(gate.intent((-8., 2.), now + std::time::Duration::from_millis(102)));
}

#[test]
fn vr_shared_desk_workspace_forks_once_and_keeps_original() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&root).unwrap();
    let old = root.join("108-vr-workspace.json");
    std::fs::write(&old, b"original").unwrap();
    let seed = || State::seed_version(root.join("vr-workspace.json"), "vr-workspace.json");
    let path = seed();
    assert_ne!(path, old);
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    std::fs::write(&path, b"candidate").unwrap();
    assert_eq!(std::fs::read(seed()).unwrap(), b"candidate");
    assert_eq!(std::fs::read(&old).unwrap(), b"original");
    for file in [old, path] {
        std::fs::remove_file(file).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn vr108_migration_seeds_just_once_and_leaves_stage_unchanged() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&root).unwrap();
    for name in ["xr-physical.json", "vr-workspace.json"] {
        let old = root.join(format!("1071-{name}"));
        std::fs::write(&old, b"stage").unwrap();
        let new = State::seed_version(root.join(name), name);
        assert_eq!(std::fs::read(&new).unwrap(), b"stage");
        std::fs::write(&new, b"new").unwrap();
        assert_eq!(std::fs::read(State::seed_version(root.join(name), name)).unwrap(), b"new");
        assert_eq!(std::fs::read(&old).unwrap(), b"stage");
        std::fs::remove_file(new).unwrap();
        std::fs::remove_file(old).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
}
