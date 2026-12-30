//! Presentation transforms only. World records and the attachment inventory never change.
use super::{DASH, Layout, SELECTOR, State, Visibility, Window, vr_placement, vr_workspace_file::Toolbar};
use crate::scene::Scene;
use crate::world::World;
use aurora_render::{HudView, SpatialPose, VrHudBatch, VrPanelGeometry, VrWindowId};
use glam::{Mat4, Quat, Vec3};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;
use uuid::Uuid;

pub(super) fn panel(id: VrWindowId) -> bool {
    id == DASH || id.0 >= 100 && !matches!(id, super::LAYOUTS | super::SIGNOUT | super::RESCUE) && !super::native_host(id)
}
pub(super) fn layout(id: VrWindowId) -> Layout {
    let main = id == DASH;
    let mut g = VrPanelGeometry::with_dimensions("AURORA_VR_DASHBOARD", if main { [2.8, 1.8] } else { [1.05, 0.8] });
    g.distance = if main { 3.05 } else { 1.7 };
    g.drop = 0.;
    g.pixels = if main { [1280, 820] } else { [1024, 780] };
    Layout {
        opacity: 1.,
        title_alpha: 1.,
        position: if main { [0., 0.] } else { [0.14, 0.] },
        geometry: g,
        origin: None,
        world: None,
        behind: false,
        placement: aurora_render::PanelPlacement {
            pinned: true,
            ..Default::default()
        },
        visibility: Visibility::Closed,
        detached: false,
        logical: None,
    }
}
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Options {
    selected: BTreeSet<Uuid>,
    multiple: bool,
    hidden: BTreeSet<Uuid>,
    removed: BTreeSet<Uuid>,
    enlarged: BTreeSet<Uuid>,
    detached: BTreeMap<Uuid, u64>,
    next: u64,
}
impl Options {
    fn slot(&mut self, key: Uuid) -> VrWindowId {
        if let Some(n) = self.detached.get(&key).filter(|n| **n >= 100) {
            return VrWindowId(*n);
        }
        self.next = self.next.max(99) + 1;
        // IDs 1000..1004 are the controller and mouse overlays.
        if (1000..1010).contains(&self.next) {
            self.next = 1010;
        }
        self.detached.insert(key, self.next);
        VrWindowId(self.next)
    }
    fn choose(&mut self, key: Uuid) -> Option<VrWindowId> {
        if self.selected.remove(&key) {
            return None;
        }
        if !self.multiple {
            self.selected.clear();
        }
        self.selected.insert(key);
        self.hidden.remove(&key);
        Some(self.slot(key))
    }
}
#[derive(Default)]
pub(super) struct Runtime {
    items: Vec<Item>,
    view: Option<HudView>,
    labels: Vec<(usize, crate::ui::hud::AttachmentLabel)>,
    planes: Vec<Plane>,
    locked: bool,
    reported: bool,
    pub(super) dirty: bool,
}
struct Item {
    key: Uuid,
    root: usize,
    identity: Uuid,
    name: String,
    rect: [f32; 4],
    records: BTreeSet<u32>,
    slot: Option<VrWindowId>,
}
struct Plane {
    root: usize,
    identity: Uuid,
    transform: Mat4,
    priority: usize,
}
pub(super) enum Action {
    Choose(Uuid),
    Close(Uuid),
    Multiple(bool),
    Show(Uuid),
    Enlarge(Uuid),
    Float(Uuid),
    Reset,
    Recover(Uuid),
    Remove(Uuid),
    Restore(Uuid),
    Pin(Uuid),
    Lock(Uuid),
    Priority(Uuid),
    Detach(Uuid, Uuid),
}
impl Runtime {
    pub(super) fn owned_item(&self, id: Uuid, w: &World) -> Option<Uuid> {
        let root = w.hud_root(w.objects.index_of_uuid(&id)?)?;
        self.items
            .iter()
            .find(|i| i.root == root && w.objects.get(root).is_some_and(|o| o.full_id == i.identity))
            .map(|i| i.key)
    }
    pub(super) fn key(&self, id: VrWindowId) -> Option<Uuid> {
        self.items.iter().find(|i| i.slot == Some(id)).map(|i| i.key)
    }
    pub(super) fn selector(&self, ui: &mut egui::Ui, toolbar: &Toolbar, out: &mut Option<Action>) {
        let prefs = &toolbar.huds;
        let mut multiple = prefs.multiple;
        if ui.checkbox(&mut multiple, aurora_i18n::tr!("ui-vr-hud-multi")).changed() {
            *out = Some(Action::Multiple(multiple));
        }
        if self.items.is_empty() {
            ui.label(aurora_i18n::tr!("ui-vr-hud-empty"));
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.collapsing(aurora_i18n::tr!("lx-hud-manage"), |ui| {
                for item in self
                    .items
                    .iter()
                    .filter(|i| prefs.removed.contains(&i.key) || prefs.hidden.contains(&i.key))
                {
                    ui.push_id(item.key, |ui| {
                        if ui
                            .button(format!(
                                "{} · {} · {}",
                                aurora_i18n::tr!("ui-vr-show"),
                                item.name,
                                &item.key.to_string()[..8]
                            ))
                            .clicked()
                        {
                            *out = Some(Action::Restore(item.key));
                        }
                    });
                }
            });
            for item in self.items.iter().filter(|i| !prefs.removed.contains(&i.key) || self.locked) {
                let key = item.key;
                ui.push_id(key, |ui| {
                    ui.horizontal(|ui| {
                        let selected = prefs.selected.contains(&key);
                        let w = (ui.available_width() - 105.).max(80.);
                        if ui
                            .add_sized(
                                [w, 48.],
                                egui::Button::new(egui::RichText::new(&item.name).size(18.))
                                    .selected(selected)
                                    .truncate(),
                            )
                            .on_hover_text(&item.name)
                            .clicked()
                        {
                            *out = Some(Action::Choose(key));
                        }
                        if selected && ui.button(aurora_i18n::tr!("common-reset")).clicked() {
                            *out = Some(Action::Recover(key));
                        }
                    });
                    ui.collapsing(format!("{} · {}", item.name, &key.to_string()[..8]), |ui| {
                        use aurora_i18n::tr;
                        ui.horizontal_wrapped(|ui| {
                            let show = ui.add_enabled(
                                !self.locked,
                                egui::Button::new(if prefs.hidden.contains(&key) {
                                    tr!("ui-vr-show")
                                } else {
                                    tr!("ui-vr-hide")
                                }),
                            );
                            let held = item
                                .slot
                                .is_some_and(|id| super::recovery::hold(ui.ctx(), &show, id, toolbar.controller.pointer.hold));
                            if !held && show.clicked() {
                                *out = Some(Action::Show(key));
                            }
                            if ui.selectable_label(prefs.enlarged.contains(&key), tr!("ui-vr-enlarge")).clicked() {
                                *out = Some(Action::Enlarge(key));
                            }
                            if let Some(id) = item.slot {
                                if ui.button(tr!("lx-hud-pin")).clicked() {
                                    *out = Some(Action::Pin(key));
                                }
                                if ui
                                    .button(if toolbar.fixed.contains(&id.0) {
                                        tr!("lx-rescue-unlock")
                                    } else {
                                        tr!("lx-rescue-lock")
                                    })
                                    .clicked()
                                {
                                    *out = Some(Action::Lock(key));
                                }
                                if ui.button(tr!("common-reset")).clicked() {
                                    *out = Some(Action::Recover(key));
                                }
                                if ui.button(tr!("ui-vr-dashboard")).clicked() {
                                    *out = Some(Action::Float(key));
                                }
                            } else if ui.button(tr!("lx-hud-place")).clicked() {
                                *out = Some(Action::Choose(key));
                            }
                            if ui.add_enabled(!self.locked, egui::Button::new(tr!("lx-hud-remove"))).clicked() {
                                *out = Some(Action::Remove(key));
                            }
                            if ui
                                .selectable_label(toolbar.notices.priority_id(key), tr!("lx-stage-equipment"))
                                .on_hover_text(key.to_string())
                                .clicked()
                            {
                                *out = Some(Action::Priority(key));
                            }
                            let confirm = ui.scope_id().with(("detach", item.identity));
                            let asking = ui
                                .ctx()
                                .data(|d| d.get_temp::<Instant>(confirm))
                                .is_some_and(|at| at.elapsed().as_secs() < 8);
                            if ui
                                .add_enabled(
                                    !self.locked,
                                    egui::Button::new(if asking {
                                        tr!("lx-hud-detach-confirm")
                                    } else {
                                        tr!("lx-hud-detach-avatar")
                                    }),
                                )
                                .clicked()
                            {
                                if asking {
                                    *out = Some(Action::Detach(key, item.identity));
                                    ui.ctx().data_mut(|d| d.remove::<Instant>(confirm));
                                } else {
                                    ui.ctx().data_mut(|d| d.insert_temp(confirm, Instant::now()));
                                }
                            }
                            if asking && ui.button(tr!("common-cancel")).clicked() {
                                ui.ctx().data_mut(|d| d.remove::<Instant>(confirm));
                            }
                        });
                    });
                });
            }
        });
    }
    pub(super) fn title(&self, id: VrWindowId) -> &str {
        self.items
            .iter()
            .find(|item| item.slot == Some(id))
            .map_or_else(|| aurora_i18n::tr!("ui-vr-dashboard"), |item| item.name.as_str())
    }
    pub(super) fn manager(&self, ui: &mut egui::Ui, toolbar: &Toolbar, out: &mut Option<Action>) {
        ui.collapsing(aurora_i18n::tr!("ui-vr-hud-manager"), |ui| {
            let prefs = &toolbar.huds;
            for item in &self.items {
                let key = item.key;
                ui.push_id(key, |ui| {
                    ui.label(&item.name);
                    ui.horizontal_wrapped(|ui| {
                        let show = ui.add_enabled(
                            !self.locked,
                            egui::Button::new(if prefs.hidden.contains(&key) {
                                aurora_i18n::tr!("ui-vr-show")
                            } else {
                                aurora_i18n::tr!("ui-vr-hide")
                            }),
                        );
                        let held = item
                            .slot
                            .is_some_and(|id| super::recovery::hold(ui.ctx(), &show, id, toolbar.controller.pointer.hold));
                        if !held && show.clicked() {
                            *out = Some(Action::Show(key));
                        }
                        if ui
                            .selectable_label(prefs.enlarged.contains(&key), aurora_i18n::tr!("ui-vr-enlarge"))
                            .clicked()
                        {
                            *out = Some(Action::Enlarge(key));
                        }
                        if ui
                            .button(if item.slot.is_some() {
                                aurora_i18n::tr!("ui-vr-dashboard")
                            } else {
                                aurora_i18n::tr!("ui-vr-detach")
                            })
                            .clicked()
                        {
                            *out = Some(Action::Float(key));
                        }
                        if item.slot.is_some() && ui.button(aurora_i18n::tr!("common-reset")).clicked() {
                            *out = Some(Action::Recover(key));
                        }
                    });
                });
            }
            if ui.button(aurora_i18n::tr!("ui-vr-restore-huds")).clicked() {
                *out = Some(Action::Reset);
            }
        });
    }
}
// A tangent plane per linkset keeps the scripted faces planar, including
// invisible buttons. At zero bend all linksets share the original mapping.
fn map(view: HudView, rect: [f32; 4], size: [f32; 2], detached: bool, enlarged: bool, bend: f32) -> Mat4 {
    let [l, t, r, b] = rect;
    let center = Vec3::new((l + r) / view.width - 1., 1. - (t + b) / view.height, 0.);
    let aspect = view.height / view.width;
    // Keep both the header and the volume row clear of clickable HUD faces.
    let available = size[1] * if detached { 0.80 } else { 0.72 };
    let base = size[0].min(available / aspect);
    let scale = if detached {
        (size[0] * 0.92 * view.width / (r - l).max(1.))
            .min(available * view.width / (b - t).max(1.))
            .min(60.)
    } else {
        base
    };
    let angle = if detached {
        0.
    } else {
        center.x.clamp(-1., 1.) * bend.clamp(0., 25.).to_radians()
    };
    let x = center.x * base * 0.5;
    let at = if detached {
        Vec3::new(0., -size[1] * 0.07, 0.)
    } else {
        Vec3::new(x, center.y * base * aspect * 0.5 - size[1] * 0.10, x * (angle * 0.5).tan())
    };
    let half = scale * if enlarged { 0.72 } else { 0.5 };
    Mat4::from_scale_rotation_translation(Vec3::new(half, half * aspect, 1.), Quat::from_rotation_y(angle), at)
        * Mat4::from_translation(-center)
}
fn label_point(view: HudView, m: Mat4, [x, y]: [f32; 2], metres: [f32; 2], rect: egui::Rect) -> egui::Pos2 {
    let p = m.transform_point3(Vec3::new(2. * x / view.width - 1., 1. - 2. * y / view.height, 0.));
    rect.center() + egui::vec2(p.x * rect.width() / metres[0], -p.y * rect.height() / metres[1])
}
impl Runtime {
    pub(super) fn draw_labels(&self, ui: &mut egui::Ui, id: VrWindowId, metres: [f32; 2], toolbar: &Toolbar) {
        let Some(view) = self.view else { return };
        let rect = ui.ctx().content_rect();
        let clip = ui.available_rect_before_wrap();
        let painter = ui.painter().with_clip_rect(clip);
        for (root, label) in &self.labels {
            let Some(item) = self.items.iter().find(|item| item.root == *root && item.slot.unwrap_or(DASH) == id) else {
                continue;
            };
            if !self.locked && (toolbar.huds.hidden.contains(&item.key) || toolbar.huds.removed.contains(&item.key)) {
                continue;
            }
            let m = map(
                view,
                item.rect,
                metres,
                id != DASH,
                toolbar.huds.enlarged.contains(&item.key),
                toolbar.controller.bend,
            );
            let point = label_point(view, m, label.pixel, metres, rect);
            let scale = m.x_axis.truncate().length() * 2. / view.width * rect.width() / metres[0];
            label.paint(&painter, point, scale.clamp(1.15, 3.) * toolbar.hud_text.clamp(0.6, 2.5), view.zoom);
        }
    }
}
fn plane_hit(transform: Mat4, view: HudView, (origin, direction): (Vec3, Vec3)) -> Option<((f32, f32), f32)> {
    let local = transform.inverse();
    let o = local.transform_point3(origin);
    let d = local.transform_vector3(direction);
    let t = -o.z / d.z;
    if !t.is_finite() || t <= 0. || d.z >= -0.00001 {
        return None;
    }
    let pos = o + d * t;
    if !pos.is_finite() || pos.x.abs() > 1. || pos.y.abs() > 1. {
        return None;
    }
    Some((((1. + pos.x) * 0.5 * view.width, (1. - pos.y) * 0.5 * view.height), t))
}
impl State {
    pub(super) fn reveal_hud_for_recall(&mut self, id: VrWindowId) {
        if let Some(key) = self.status.hud.key(id)
            && !self.status.hud.locked
            && let Some(ws) = &mut self.workspace
        {
            ws.toolbar.huds.hidden.remove(&key);
            ws.toolbar.huds.selected.insert(key);
        }
    }

    pub(in crate::app) fn list_huds(&mut self, world: &World, scene: &Scene, names: impl Fn(&Uuid) -> Option<String>) {
        let runtime = &mut self.status.hud;
        runtime.items.clear();
        runtime.view = scene.lists.hud_view;
        runtime.labels.clear();
        runtime.locked = world.rlva_has_locked_hud();
        let Some(view) = scene.lists.hud_view else { return };
        runtime.labels = crate::ui::hud::attachment_labels(world, scene, view)
            .into_iter()
            .filter_map(|label| {
                // A visible sibling must never make a parked page's text appear.
                view.visible_rect(scene.hud_prim_rect(world, label.index, view)?)?;
                Some((world.hud_root(label.index)?, label))
            })
            .collect();
        let mut seen = BTreeSet::new();
        for &idx in &scene.hud_own {
            let Some(root) = world.hud_root(idx).filter(|r| seen.insert(*r)) else {
                continue;
            };
            let Some(o) = world.objects.get(root) else { continue };
            let key = o.attachment_item_id().filter(|id| !id.is_nil()).unwrap_or(o.full_id);
            let name = world
                .inventory
                .items
                .get(&key)
                .map(|i| i.name.clone())
                .or_else(|| names(&o.full_id))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("HUD {} ({})", o.attachment_point(), &o.full_id.to_string()[..6]));
            let rect = scene
                .xr_visible_rect(world, root, view)
                .unwrap_or([0., 0., view.width, view.height]);
            let records = crate::build::family(world, root)
                .into_iter()
                .filter_map(|i| scene.gpu.get(i))
                .flat_map(|g| g.faces.iter().map(|f| f.record))
                .collect();
            runtime.items.push(Item {
                key,
                root,
                identity: o.full_id,
                name,
                rect,
                records,
                slot: None,
            });
        }
        runtime.items.sort_by(|a, b| a.name.cmp(&b.name).then(a.key.cmp(&b.key)));
    }
    pub(super) fn dash_visible(&self) -> bool {
        self.surfaces.get(&DASH).is_some_and(|s| s.layout.visibility == Visibility::Visible)
    }
    fn selector_visible(&self) -> bool {
        self.surfaces
            .get(&SELECTOR)
            .is_some_and(|s| s.layout.visibility == Visibility::Visible)
    }
    fn hud_visible(&self) -> bool {
        self.dash_visible() || self.selector_visible()
    }
    pub(super) fn toggle_selector(&mut self, window: &Window) {
        self.ensure_surface(window, SELECTOR);
        let visible = self.hud_visible();
        if self.dash_visible() && !self.status.hud.locked {
            self.surfaces.get_mut(&DASH).unwrap().layout.visibility = Visibility::Closed;
        }
        if self.selector_visible() || !visible || self.status.hud.locked {
            let show = !self.selector_visible();
            let s = self.surfaces.get_mut(&SELECTOR).unwrap();
            s.layout.visibility = if show { Visibility::Visible } else { Visibility::Closed };
            s.next = None;
            if show {
                self.raise(SELECTOR);
            }
        }
        if visible && (panel(self.active) || self.active == SELECTOR) {
            self.release(window);
        }
    }
    pub(super) fn toggle_dashboard(&mut self, window: &Window) {
        self.ensure_surface(window, DASH);
        let visible = self.dash_visible();
        if !visible && let Some(s) = self.surfaces.get_mut(&SELECTOR) {
            s.layout.visibility = Visibility::Closed;
        }
        if visible && self.status.hud.locked {
            return;
        }
        let s = self.surfaces.get_mut(&DASH).unwrap();
        s.layout.visibility = if visible { Visibility::Closed } else { Visibility::Visible };
        s.next = None;
        if visible && panel(self.active) {
            self.release(window);
        }
        if !visible {
            self.raise(DASH);
        }
    }
    pub(super) fn sync_huds(&mut self, window: &Window) {
        if self.status.hud.locked {
            self.surfaces.get_mut(&DASH).unwrap().layout.visibility = Visibility::Visible;
        }
        let mut assigned = Vec::new();
        if let Some(ws) = &self.workspace {
            for item in &mut self.status.hud.items {
                item.slot = ws
                    .toolbar
                    .huds
                    .detached
                    .get(&item.key)
                    .filter(|n| **n >= 100)
                    .copied()
                    .map(VrWindowId);
                if let Some(id) = item.slot {
                    assigned.push(id);
                }
            }
        }
        for id in assigned {
            self.ensure_surface(window, id);
        }
    }
    pub(super) fn active_hud_panel(&self, id: VrWindowId) -> bool {
        if !panel(id) || id == DASH {
            return true;
        }
        let Some(key) = self.status.hud.key(id) else { return false };
        let Some(ws) = &self.workspace else { return false };
        self.status.hud.locked
            || (self.hud_visible()
                && !ws.toolbar.huds.hidden.contains(&key)
                && !ws.toolbar.huds.removed.contains(&key)
                && (self.dash_visible() || ws.toolbar.huds.selected.contains(&key)))
    }
    pub(super) fn hud_action(&mut self, window: &Window, action: Action) {
        let selector_action = self.selector_visible() || matches!(action, Action::Choose(_) | Action::Multiple(_) | Action::Close(_));
        let Some(ws) = &mut self.workspace else { return };
        let prefs = &mut ws.toolbar.huds;
        self.status.hud.dirty = true;
        let mut reset = None;
        let mut open = None;
        match action {
            Action::Priority(key) => ws.toolbar.notices.toggle_equipment(key),
            Action::Detach(key, identity) => {
                if !self.status.hud.locked
                    && self
                        .status
                        .hud
                        .items
                        .iter()
                        .any(|item| item.key == key && item.identity == identity)
                {
                    self.status.detach_hud = Some((key, identity));
                }
            }
            Action::Remove(key) => {
                if !self.status.hud.locked {
                    prefs.removed.insert(key);
                    prefs.hidden.insert(key);
                    prefs.selected.remove(&key);
                }
            }
            Action::Restore(key) => {
                prefs.removed.remove(&key);
                prefs.hidden.remove(&key);
                if let Some(slot) = prefs.detached.get(&key) {
                    prefs.selected.insert(key);
                    open = Some(VrWindowId(*slot));
                } else {
                    open = Some(DASH);
                }
            }
            Action::Lock(key) => {
                if let Some(slot) = prefs.detached.get(&key)
                    && !ws.toolbar.fixed.remove(slot)
                {
                    ws.toolbar.fixed.insert(*slot);
                }
            }
            Action::Pin(key) => {
                if let Some(slot) = prefs.detached.get(&key)
                    && !ws.toolbar.fixed.contains(slot)
                    && let Some(s) = self.surfaces.get_mut(&VrWindowId(*slot))
                {
                    s.temporary = None;
                    super::spatial::cycle(s, self.spatial.head, self.spatial.scene.sample);
                    s.next = None;
                }
            }
            Action::Choose(key) => {
                open = prefs.choose(key);
            }
            Action::Multiple(on) => {
                prefs.multiple = on;
                if !on {
                    prefs.selected = prefs.selected.iter().take(1).copied().collect();
                }
            }
            Action::Close(key) => {
                prefs.selected.remove(&key);
                prefs.hidden.insert(key);
            }
            Action::Show(key) => {
                if !prefs.hidden.remove(&key) {
                    prefs.hidden.insert(key);
                } else if let Some(id) = prefs.detached.get(&key)
                    && let Some(s) = self.surfaces.get_mut(&VrWindowId(*id))
                {
                    s.layout.visibility = Visibility::Visible;
                    s.next = None;
                }
            }
            Action::Enlarge(key) => {
                if !prefs.enlarged.remove(&key) {
                    prefs.enlarged.insert(key);
                }
                prefs.hidden.remove(&key);
            }
            Action::Float(key) => {
                prefs.selected.remove(&key);
                if prefs.detached.remove(&key).is_none() {
                    let id = prefs.slot(key);
                    prefs.hidden.remove(&key);
                    reset = Some(id);
                }
            }
            Action::Recover(key) => {
                prefs.hidden.remove(&key);
                reset = prefs.detached.get(&key).copied().map(VrWindowId);
            }
            Action::Reset => {
                prefs.removed.clear();
                prefs.hidden.clear();
                prefs.selected.clear();
                prefs.detached.clear();
                prefs.enlarged.clear();
                ws.toolbar.controller.bend = 0.;
                reset = Some(DASH);
            }
        }
        if !selector_action && !self.dash_visible() {
            self.toggle_dashboard(window);
        }
        self.sync_huds(window);
        if let Some(id) = open {
            let s = self.surfaces.get_mut(&id).unwrap();
            s.layout.visibility = Visibility::Visible;
            s.next = None;
            self.raise(id);
        }
        if let Some(id) = reset {
            self.recenter(id);
            self.raise(id);
        }
    }
    pub(in crate::app) fn xr_huds(&mut self, scene: &Scene) -> Option<std::sync::Arc<[VrHudBatch]>> {
        self.status.hud.planes.clear();
        if self.spatial.hidden || !self.native_workspace || !self.hud_visible() {
            return None;
        }
        let view = scene.lists.hud_view?;
        let toolbar = &self.workspace.as_ref()?.toolbar;
        let mut batches = Vec::new();
        for item in &self.status.hud.items {
            if !self.status.hud.locked && (toolbar.huds.hidden.contains(&item.key) || toolbar.huds.removed.contains(&item.key)) {
                continue;
            }
            let id = item.slot.unwrap_or(DASH);
            if !self.active_hud_panel(id) || id == DASH && !self.dash_visible() {
                continue;
            }
            let Some(surface) = self.surfaces.get(&id).filter(|s| s.layout.visibility == Visibility::Visible) else {
                continue;
            };
            let (position, rotation) = vr_placement::pose(&surface.layout);
            let local = map(
                view,
                item.rect,
                surface.layout.geometry.metres,
                id != DASH,
                toolbar.huds.enlarged.contains(&item.key),
                toolbar.controller.bend,
            );
            let anchor = SpatialPose { position, rotation };
            let in_room = surface.layout.placement.pinned;
            let p = if in_room {
                self.spatial.head.inverse().compose(anchor)
            } else {
                anchor
            };
            let transform = Mat4::from_rotation_translation(p.rotation, p.position) * local;
            let priority = self.stack.iter().position(|w| *w == id).unwrap_or(usize::MAX);
            let draws = |cmds: &[aurora_render::DrawCmd]| cmds.iter().copied().filter(|c| item.records.contains(&c.record)).collect();
            let batch = VrHudBatch {
                anchor,
                local,
                in_room,
                opaque: draws(&scene.lists.hud_opaque),
                blend: draws(&scene.lists.hud_blend),
            };
            batches.push((priority, batch));
            self.status.hud.planes.push(Plane {
                root: item.root,
                identity: item.identity,
                transform,
                priority,
            });
        }
        if !self.status.hud.reported && !batches.is_empty() {
            let faces: usize = batches.iter().map(|(_, b)| b.opaque.len() + b.blend.len()).sum();
            log::info!("XR dashboard: {} linksets, {} face draws", batches.len(), faces);
            self.status.hud.reported = faces > 0;
        }
        self.status.hud.planes.sort_by_key(|p| p.priority);
        // Paint from back to front, including ties between linksets on one dashboard.
        batches.sort_by_key(|(priority, _)| *priority);
        batches.reverse();
        (!batches.is_empty()).then(|| batches.into_iter().map(|(_, batch)| batch).collect())
    }
    pub(super) fn hud_pick(&self, world: &World, scene: &Scene, ray: (Vec3, Vec3), menu: bool) -> Option<(usize, Vec3, (Vec3, Vec3), f32)> {
        let view = scene.lists.hud_view?;
        if !self.hud_visible() {
            return None;
        }
        let mut found = None;
        for p in &self.status.hud.planes {
            if world.objects.get(p.root).is_none_or(|o| o.full_id != p.identity) {
                continue;
            }
            if let Some((pixel, t)) = plane_hit(p.transform, view, ray)
                && let Some((i, point, line)) = scene.xr_hud_pick(world, pixel, menu, p.root)
            {
                found = Some((i, point, line, t));
                break;
            }
        }
        found
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_hud_label_projects_to_same_face_as_pick() {
        let view = HudView::new([1600, 900], 1., -1., 1.);
        let size = [1., 0.8];
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000., 800.));
        for zoom in [true, false] {
            let m = map(view, [100., 240., 500., 360.], size, true, zoom, 0.);
            let p = label_point(view, m, [310., 290.], size, rect);
            let hit = plane_hit(m, view, (Vec3::new(p.x / 1000. - 0.5, 0.4 - p.y / 1000., 1.), -Vec3::Z))
                .unwrap()
                .0;
            assert!((hit.0 - 310.).abs() < 0.01 && (hit.1 - 290.).abs() < 0.01);
        }
    }
    #[test]
    fn vr_hud_selector_preserves_identity_pose_and_hidden_page_clipping() {
        let mut o = Options::default();
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let first = o.choose(a).unwrap();
        let second = o.choose(b).unwrap();
        assert_ne!(first, second);
        assert!(!o.selected.contains(&a));
        o.multiple = true;
        assert_eq!(o.choose(a), Some(first));
        assert!(o.selected.contains(&b));
        let mut left = layout(first);
        left.position = [-0.42, 0.2];
        left.placement.pinned = false;
        let right = layout(second);
        let saved = super::super::vr_workspace_file::snapshot([(first, &left), (second, &right)].into_iter());
        assert_eq!(saved[&first.0].restore().position, left.position);
        assert!(saved[&second.0].restore().placement.pinned && !saved[&first.0].restore().placement.pinned);
        let view = HudView::new([1600, 900], 1., -1., 1.);
        for zoom in [false, true] {
            let m = Mat4::from_translation(Vec3::NEG_Z) * map(view, [0., 20., 300., 300.], [1., 0.8], true, zoom, 0.);
            for x in [-1.1, -0.99, 1.01] {
                let p = m.transform_point3(Vec3::new(x, 0.7, 0.));
                assert_eq!(plane_hit(m, view, (Vec3::ZERO, p.normalize())).is_some(), x.abs() < 1.);
            }
        }
    }
    #[test]
    fn vr_hud_presets_keep_selection_separate_from_global_visibility() {
        let mut t = Toolbar::default();
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        t.huds.hidden.insert(a);
        t.huds.detached.insert(b, 100);
        t.huds.enlarged.insert(b);
        let mut dash = layout(DASH);
        for v in [Visibility::Visible, Visibility::Closed, Visibility::Visible] {
            dash.visibility = v;
            let saved = serde_json::to_string(&t).unwrap();
            let saved: Toolbar = serde_json::from_str(&saved).unwrap();
            assert!(t.huds == saved.huds && saved.huds.detached[&b] == 100 && saved.huds.hidden.contains(&a));
            assert_eq!(super::super::vr_workspace_file::WindowLayout::from(&dash).restore().visibility, v);
        }
    }
    #[test]
    fn vr_hud_tangent_panel_hit_agrees_after_detach_zoom_and_rotation() {
        let view = HudView::new([1600, 900], 1., -1., 1.);
        for floating in [true, false] {
            for bend in [0., 20.] {
                let m = Mat4::from_rotation_translation(Quat::from_rotation_y(-0.2), Vec3::NEG_Z * 3.05)
                    * map(view, [1200., 200., 1490., 400.], [2.8, 1.8], floating, true, bend);
                let at = m.transform_point3(Vec3::new(0.7, 0.3, 0.));
                let origin = Vec3::new(0.2, -0.3, -0.2);
                let ((x, y), _) = plane_hit(m, view, (origin, (at - origin).normalize())).unwrap();
                assert!((x - 1360.).abs() < 0.01 && (y - 315.).abs() < 0.01);
            }
        }
        assert!(layout(DASH).placement.pinned && layout(DASH).visibility == Visibility::Closed);
    }
}
