//! Head-relative action rays. Never fall through a UI panel into the scene.
//! Resolve and dispatch on the app thread, without keeping a scene index across frames.
use super::super::{Visibility, WORKSPACE, window_rect};
use super::{SpatialFrame, State, Vec3, ray};
use crate::app::App;
use crate::interaction::{self, Action};

use std::time::Duration;

#[path = "vr_builder.rs"]
mod builder;
use builder::Edit;

#[derive(Clone, Copy)]
enum EditSource {
    Mouse,
    Trigger(usize),
    Grip(usize),
}
impl EditSource {
    fn hand(self) -> Option<usize> {
        match self {
            Self::Mouse => None,
            Self::Trigger(i) | Self::Grip(i) => Some(i),
        }
    }
}

type Ray = (Vec3, Vec3);
// The coarse avatar proxy can protrude through the actually visible attachment.
fn proxy_blocks(proxy: f32, face: f32, worn: bool) -> bool {
    proxy + if worn { 0.18 } else { 0. } < face
}

#[derive(Default)]
pub(in crate::app::vr_chat) struct Routing {
    pub(in crate::app::vr_chat) sample: Option<SpatialFrame>,
    pub(super) depth: [Option<f32>; 2],
    pub(super) mouse_depth: Option<f32>,
    pending: Option<(Ray, bool, SpatialFrame)>,
    pub(super) trigger: Option<usize>,
    pub(super) undo: bool,
    editing: Option<Edit>,
    camera: Option<crate::build::geom::Cam>,
    context_only: bool,
    deliberate: Option<Grip>,
    armed: Option<Destination>,
}
#[derive(Clone, Copy, PartialEq)]
enum MenuTarget {
    Object(uuid::Uuid),
    Land,
}
struct Grip {
    hand: usize,
    since: std::time::Instant,
    target: Option<(MenuTarget, Vec3)>,
}
impl Grip {
    fn sample(&mut self, target: MenuTarget, point: Vec3, held: bool, delay: Duration) -> Option<bool> {
        let (first, start) = *self.target.get_or_insert((target, point));
        if target != first || (target == MenuTarget::Land && point.distance(start) > 0.3) {
            return None;
        }
        if held {
            Some(false)
        } else if self.since.elapsed() >= delay {
            Some(true)
        } else {
            None
        }
    }
}
impl Routing {
    pub(in crate::app::vr_chat) fn engaged(&self) -> bool {
        self.editing.is_some()
    }
    pub(super) fn carrying(&self) -> bool {
        self.editing.is_some_and(|e| matches!(e.source, EditSource::Grip(_)))
    }
    pub(super) fn edit_hover(&self) -> bool {
        self.camera.is_some()
    }
    pub(in crate::app::vr_chat) fn mouse_edit(&self) -> bool {
        self.editing.is_some_and(|e| matches!(e.source, EditSource::Mouse))
    }
    pub(in crate::app::vr_chat) fn cancel_edit(&mut self) {
        self.editing = None;
    }
    pub(super) fn observe(&mut self, hands: [aurora_render::VrHand; 2], buttons: [super::Buttons; 2]) {
        let Some(edit) = &mut self.editing else { return };
        match edit.source {
            EditSource::Mouse => {}
            EditSource::Trigger(i) => {
                edit.cancel |= hands[i].aim.is_none() || buttons.iter().any(|b| b.squeeze);
                edit.finished |= !buttons[i].trigger;
            }
            EditSource::Grip(i) => {
                edit.cancel |= hands[i].aim.is_none() || hands[i].grip.is_none() || buttons.iter().any(|b| b.trigger);
                edit.finished |= !buttons[i].squeeze;
            }
        }
    }
    pub(super) fn start_grip(&mut self, hand: usize) {
        self.deliberate = Some(Grip {
            hand,
            since: std::time::Instant::now(),
            target: None,
        });
    }
    pub(super) fn cancel_grip(&mut self) {
        self.deliberate = None;
    }

    pub(super) fn clear_input(&mut self) {
        *self = Self::default();
    }
    fn block_for_question(&mut self) {
        // Other world-anchored panels still need this frame for their poses.
        let sample = self.sample.take();
        self.clear_input();
        self.sample = sample;
    }
    pub(in crate::app::vr_chat) fn secondary(&mut self, ray: Ray) {
        // A physical secondary press or world grip is a context request only.
        // Unlike the alternate binding, empty space must not stand the avatar.
        self.context_request(ray);
    }
    pub(super) fn grip(&mut self, ray: Ray) {
        self.context_request(ray);
    }
    fn context_request(&mut self, ray: Ray) {
        if self.pending.is_none() {
            self.request(ray, true);
            self.context_only = self.pending.is_some();
        }
    }
    pub(in crate::app::vr_chat) fn request(&mut self, ray: Ray, menu: bool) {
        if let Some(frame) = self.sample
            && self.pending.is_none()
        {
            self.trigger = None;
            self.pending = Some((ray, menu, frame));
        }
    }
}

fn transform(frame: SpatialFrame, (o, d): Ray, origin: Option<u64>, revision: u64) -> Option<Ray> {
    if frame.rebased || frame.origin != origin || frame.revision != revision || frame.sampled.elapsed() > Duration::from_millis(200) {
        return None;
    }
    let start = frame.world_from_head.transform_point3(o);
    let dir = frame.world_from_head.transform_vector3(d).try_normalize()?;
    start.is_finite().then_some((start, dir))
}

#[derive(Clone, Copy)]
struct Destination {
    moving: Option<uuid::Uuid>,
    item: uuid::Uuid,
    support: Option<uuid::Uuid>,
    point: Vec3,
    since: std::time::Instant,
}
impl Destination {
    fn matches(self, b: Self) -> bool {
        self.moving == b.moving && self.item == b.item && self.support == b.support && self.point.distance(b.point) < 0.35
    }
}
fn hint_id() -> egui::Id {
    egui::Id::unique("xr-rez-feedback")
}
pub(in crate::app::vr_chat) fn draw_hint(ui: &mut egui::Ui, p: &crate::theme::Palette) {
    if let Some((name, valid, moving)) = ui.ctx().data(|d| d.get_temp::<(String, bool, bool)>(hint_id())) {
        let label = if valid && moving {
            aurora_i18n::tr!("ui-xr-rez-move")
        } else if valid {
            aurora_i18n::tr!("ui-vr-rez-ready")
        } else {
            aurora_i18n::tr!("ui-vr-rez-blocked")
        };
        let color = if valid && moving {
            egui::Color32::from_rgb(255, 193, 79)
        } else if valid {
            p.success
        } else {
            p.danger
        };
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, hint_id()));
        let at = ui.ctx().content_rect().center_top() + egui::vec2(0., 75.);
        let galley = painter.layout(
            format!("{}  {label}", name.chars().take(36).collect::<String>()),
            egui::FontId::proportional(19.),
            color,
            500.,
        );
        let rect = egui::Rect::from_center_size(at, galley.size());
        painter.rect_filled(rect.expand(5.), ui.visuals().window_corner_radius, p.panel);
        painter.galley(rect.min, galley, color);
    }
}

struct Pick {
    index: usize,
    point: Vec3,
    ray: Ray,
    depth: f32,
    hud: bool,
}
impl State {
    pub(in crate::app) fn xr_mirror(&self) -> bool {
        !self.native_workspace
            || self
                .workspace
                .as_ref()
                .map_or(self.spatial.config.mirror, |ws| ws.toolbar.controller.mirror)
    }
    pub(in crate::app) fn reveal(&mut self) -> egui::Pos2 {
        self.spatial.hidden = false;
        let recover = !self.window_in_view(WORKSPACE);
        let Some(s) = self.surfaces.get_mut(&WORKSPACE) else {
            return egui::pos2(300., 200.);
        };
        s.layout.visibility = Visibility::Visible;
        s.next = None;
        let center = window_rect(WORKSPACE, &s.layout).center();
        if recover && !s.layout.placement.pinned {
            self.recover.push(WORKSPACE);
        }
        self.raise(WORKSPACE);
        center
    }
}
impl App {
    fn xr_pick(&self, local: Ray, frame: SpatialFrame, menu: bool) -> Option<Pick> {
        let ray = transform(frame, local, self.world.main_region, self.vr_revision)?;
        let far = self.vr_chat.spatial.config.reach.clamp(1., 32.).min(self.settings.draw_distance);
        if self.huds_shown()
            && let Some((index, point, hud_ray, depth)) = self.vr_chat.hud_pick(&self.world, &self.scene, local, menu)
        {
            return Some(Pick {
                index,
                point,
                ray: hud_ray,
                depth,
                hud: true,
            });
        }
        // Selection traces visible object faces. Aurora's inventory probe also
        // supplies terrain occlusion and the viewer's avatar body proxy.
        let obstacle = self.scene.inventory_surface(&self.world, ray, far, &mut Vec::new());
        let limit = obstacle.filter(|(_, idx)| idx.is_none_or(|i| self.world.objects.get(i).is_some_and(|o| o.is_avatar())));
        let (point, index) = if menu {
            self.scene.selection_pick(&self.world, Some(ray), None, false, false, far)
        } else {
            self.scene.left_selection_pick(&self.world, Some(ray), None, false, false, far)
        };
        let face = point.zip(index).filter(|(p, _)| p.distance(ray.0) <= far);
        if let Some((point, index)) = limit.filter(|(p, proxy)| {
            face.is_none_or(|(q, idx)| {
                let worn = proxy.is_some()
                    && self
                        .world
                        .objects
                        .get(crate::build::root_of(&self.world, idx))
                        .is_some_and(|o| o.is_attachment());
                proxy_blocks(p.distance(ray.0), q.distance(ray.0), worn)
            })
        }) {
            return Some(Pick {
                index: index?,
                point,
                ray,
                depth: point.distance(ray.0),
                hud: false,
            });
        }
        let (point, index) = face?;
        Some(Pick {
            index,
            point,
            ray,
            depth: point.distance(ray.0),
            hud: false,
        })
    }

    fn xr_drag(&mut self, frame: SpatialFrame) {
        use crate::ui::inventory::InvDrag;
        let old = self.vr_chat.spatial.scene.armed.take();
        use super::super::click;
        let previous = click::clear_drop(&self.egui_ctx);
        let Some(items) = crate::ui::inventory::drag::give_ids(&self.egui_ctx) else {
            return;
        };
        let state = &self.vr_chat;
        let controller = state.spatial.press.filter(|p| p.dragged && p.sent && p.id == state.active);
        let mouse = state.spatial.hand.is_none() && state.mode() == super::Mode::Interface;
        let mouse_up = mouse
            && state.surfaces.get(&state.active).is_some_and(|s| {
                s.input.egui_input().events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::PointerButton {
                            pressed: false,
                            button: egui::PointerButton::Primary,
                            ..
                        }
                    )
                })
            });
        let release = controller.is_some_and(|p| p.released) || mouse_up;
        if !(controller.is_some() || mouse && (state.router.pointer_captured() || mouse_up)) {
            return;
        }
        let local = state.current_ray();
        if let Some((id, point)) = state.hit(local.0, local.1) {
            if id != state.active {
                if release {
                    egui::DragAndDrop::clear_payload(&self.egui_ctx);
                }
                let viewport = if id == WORKSPACE {
                    egui::ViewportId::ROOT
                } else if let Some((_, key, _)) = state.hosts().into_iter().find(|(n, _, _)| *n == id) {
                    crate::outside::viewport(key)
                } else {
                    return;
                };
                let worn = crate::ui::appearance::items::worn_items(&self.world);
                let permitted = self.inventory_ui.dialog.is_none()
                    && !items.is_empty()
                    && items
                        .iter()
                        .all(|item| crate::world::inventory::actions::offer(&self.world.inventory, *item, &worn).is_ok())
                    && !state.modifiers.ctrl
                    && !state.modifiers.alt
                    && controller.is_none_or(|p| state.spatial.hands[p.hand].aim.is_some() && state.spatial.hands[p.hand].squeeze <= 0.35);
                click::route_drop(&self.egui_ctx, viewport, point, items, permitted, release, previous);
            }
            return;
        }
        if previous.is_some() && release {
            egui::DragAndDrop::clear_payload(&self.egui_ctx);
            return;
        }
        let Some(item) = egui::DragAndDrop::payload::<InvDrag>(&self.egui_ctx).map(|p| p.0) else {
            return;
        };
        // Outside the source, only an explicit release after a stable valid
        // preview can dispatch. Never hand this payload to desktop picking.
        if release && egui::DragAndDrop::take_payload::<InvDrag>(&self.egui_ctx).is_none_or(|p| p.0 != item) {
            return;
        }
        let Some(ray) = transform(frame, local, self.world.main_region, self.vr_revision) else {
            return;
        };
        let name = self.world.inventory.items.get(&item).map(|i| i.name.clone()).unwrap_or_default();
        let blocked = state.modifiers.ctrl
            || state.modifiers.alt
            || state.modifiers.shift
            || state.dragging.is_some()
            || controller.is_some_and(|p| state.spatial.hands[p.hand].aim.is_none() || state.spatial.hands[p.hand].squeeze > 0.35)
            || self.xr_pick(local, frame, false).is_some_and(|p| p.hud);
        let surface = (!blocked)
            .then(|| {
                self.scene.inventory_surface(
                    &self.world,
                    ray,
                    state.spatial.config.reach.clamp(1., 32.).min(self.settings.draw_distance),
                    &mut Vec::new(),
                )
            })
            .flatten();
        let mut valid = false;
        let mut moving = false;
        if let Some(surface) = surface {
            if let Some(p) = controller {
                self.vr_chat.spatial.scene.depth[p.hand] = Some(ray.0.distance(surface.0));
            }
            let protect_no_copy = self.vr_chat.spatial.config.protect_no_copy;
            let landmark = self.xr_landmark(item, surface);
            let plan = if landmark.is_none() {
                self.xr_inventory_drop(item, ray, surface)
                    .filter(|(_, consumed)| !protect_no_copy || consumed.is_none())
            } else {
                None
            };
            if landmark == Some(true) || plan.is_some() {
                let consumed = plan.as_ref().and_then(|(_, u)| *u);
                moving = consumed.is_some();
                let dest = Destination {
                    moving: consumed,
                    item,
                    support: surface.1.and_then(|i| self.world.objects.get(i)).map(|o| o.full_id),
                    point: surface.0,
                    since: std::time::Instant::now(),
                };
                let stable = old.filter(|v| v.matches(dest)).unwrap_or(dest);
                valid = stable.since.elapsed() >= Duration::from_millis(180);
                if !release {
                    self.vr_chat.spatial.scene.armed = Some(stable);
                } else if valid {
                    self.inventory_ui.release_world_drag_focus(&self.egui_ctx);
                    if let Some((drop, _)) = plan {
                        self.apply_inventory_drop(drop);
                    } else {
                        self.queue_landmark_portal(item, surface.0);
                    }
                }
            }
        }
        if !release {
            self.egui_ctx.data_mut(|d| d.insert_temp(hint_id(), (name, valid, moving)));
        }
    }
    // Re-pick while held. Storing the UUID instead of the scene index prevents
    // switching to a different object during streaming or region changes.
    fn check_world_grip(&mut self, frame: SpatialFrame) -> Option<()> {
        let mut selection = self.vr_chat.spatial.scene.deliberate.take()?;
        let i = selection.hand;
        if selection.target.is_none() && self.xr_edit_grip(i, frame) {
            return None;
        }
        let controls = &self.vr_chat.spatial;
        let held = controls.buttons[i].squeeze;
        let delay = Duration::from_millis(controls.config.hold_ms.min(800) as u64);
        let local = ray(controls.hands[i].aim?);
        if controls.busy()
            || controls.buttons[1 - i].squeeze
            || controls.hands.iter().any(|h| h.trigger >= 0.1)
            || self.vr_chat.hit(local.0, local.1).is_some()
            || !controls.config.grip_menu
        {
            return None;
        }
        let limit = controls
            .config
            .menu_range
            .clamp(1., 32.)
            .min(controls.config.reach)
            .min(self.settings.draw_distance);
        let world = transform(frame, local, self.world.main_region, self.vr_revision)?;
        let (key, at) = if let Some(hit) = self.xr_pick(local, frame, true) {
            if hit.depth > limit || !self.world.rlva_can_designate(hit.index, Some(hit.point)) {
                return None;
            }
            (MenuTarget::Object(self.world.objects.get(hit.index)?.full_id), hit.point)
        } else {
            let (at, None) = self.scene.inventory_surface(&self.world, world, limit, &mut Vec::new())? else {
                return None;
            };
            if at.distance(world.0) > limit {
                return None;
            }
            (MenuTarget::Land, at)
        };
        if selection.sample(key, at, held, delay)? {
            self.vr_chat.spatial.scene.grip(local);
        } else {
            self.vr_chat.spatial.scene.deliberate = Some(selection);
        }
        Some(())
    }
    pub(in crate::app) fn xr_world_input(&mut self, window: &winit::window::Window) {
        self.egui_ctx.data_mut(|d| d.remove::<(String, bool, bool)>(hint_id()));
        // Synthetic rays only in opt-in, disposable, offline test sessions.
        if self.demo
            && self.vr_focused
            && (380..880).contains(&self.frame_count)
            && std::env::var_os("AURORA_DEMO_XR_MENU_CHECK").is_some()
            && !self.vr_chat.owns_popup()
            && !self.build.open
            && let Some(frame) = self.vr_chat.spatial.scene.sample
            && let Some(idx) = self.world.objects.index_of_uuid(&crate::demo::action_id(976))
            && let Some((at, _, _)) = crate::scene::Scene::object_transform(&self.world, idx, std::time::Instant::now(), 0)
        {
            let inv = frame.world_from_head.inverse();
            let ray = (inv.transform_point3(at - Vec3::X * 1.6), inv.transform_vector3(Vec3::X));
            if self.frame_count.is_multiple_of(60) {
                log::info!("XR fixture: menu ray");
            }
            self.vr_chat.spatial.scene.grip(ray);
        }

        self.vr_chat.spatial.scene.depth = [None; 2];
        self.vr_chat.spatial.scene.mouse_depth = None;
        if self.vr_chat.external_input()
            || !self.vr_focused
            || !self.in_world()
            || self.world.teleporting
            || !self.world.movement_complete
            || self.egui_ctx.memory(|m| m.top_modal_layer().is_some())
            || self.avatar_studio.active
            || self.photo_full_frame()
        {
            self.vr_chat.spatial.scene.clear_input();
            super::super::click::clear_drop(&self.egui_ctx);
            return;
        }
        if self.object_question().is_some() || self.vr_chat.showing_question() {
            self.vr_chat.spatial.scene.block_for_question();
            super::super::click::clear_drop(&self.egui_ctx);
            return;
        }
        let Some(frame) = self.vr_chat.spatial.scene.sample else {
            self.vr_chat.spatial.scene.cancel_grip();
            return;
        };
        let undo = std::mem::take(&mut self.vr_chat.spatial.scene.undo);
        if self.xr_edit_held(frame) {
            return;
        }
        if undo
            && self.build.open
            && self.build.tool == crate::build::Tool::Edit
            && !self.build.place.active
            && self.build.manip.drag.is_none()
            && self.world.rlva_can_build()
            && !self.vr_chat.owns_popup()
            && self.build.can_undo(&self.world, false)
            && self.vr_chat.spatial.scene.pending.is_none()
            && self.vr_chat.spatial.scene.deliberate.is_none()
            && crate::ui::inventory::drag::give_count(&self.egui_ctx).is_none()
            && transform(frame, (Vec3::ZERO, -Vec3::Z), self.world.main_region, self.vr_revision).is_some()
        {
            self.build.undo(&self.world, false);
            return;
        }
        self.check_world_grip(frame);
        if self.vr_chat.spatial.scene.engaged() {
            return;
        }
        let context_only = std::mem::take(&mut self.vr_chat.spatial.scene.context_only);
        let pending = self.vr_chat.spatial.scene.pending.take();
        for i in 0..2 {
            let Some(aim) = self.vr_chat.spatial.hands[i].aim else { continue };
            let (o, d) = ray(aim);
            if self.vr_chat.hit(o, d).is_none()
                && let Some(pick) = self.xr_pick((o, d), frame, false)
                && self.world.rlva_can_designate(pick.index, Some(pick.point))
            {
                self.vr_chat.spatial.scene.depth[i] = Some(pick.depth);
            }
        }
        if self.vr_chat.mode() == super::Mode::Interface && self.vr_chat.spatial.hand.is_none() {
            let local = self.vr_chat.current_ray();
            if self.vr_chat.hit(local.0, local.1).is_none()
                && let Some(hit) = self.xr_pick(local, frame, false)
            {
                self.vr_chat.spatial.scene.mouse_depth = Some(if hit.hud { hit.depth } else { hit.depth / local.1.length() });
            }
        }
        let dragging = crate::ui::inventory::drag::give_count(&self.egui_ctx).is_some();
        self.xr_drag(frame);
        if dragging {
            return;
        }
        if self.build.open && self.build.tool == crate::build::Tool::Edit {
            self.xr_edit_hover(frame);
        } else {
            self.vr_chat.spatial.scene.camera = None;
        }
        let Some((local, menu, frame)) = pending else { return };
        if self.vr_chat.hit(local.0, local.1).is_some()
            || self.interactions.held.is_some()
            || transform(frame, local, self.world.main_region, self.vr_revision).is_none()
        {
            return;
        }
        if !menu && self.build.open {
            self.xr_edit_press(local, frame);
            return;
        }
        let Some(pick) = self.xr_pick(local, frame, menu) else {
            if menu
                && let Some(ray) = transform(frame, local, self.world.main_region, self.vr_revision)
                && let Some((point, None)) = self.scene.inventory_surface(
                    &self.world,
                    ray,
                    self.vr_chat.spatial.config.reach.min(self.settings.draw_distance),
                    &mut Vec::new(),
                )
            {
                self.object_menu_pick(None, Some(ray), Some(ray), Vec::new(), false);
                self.context_menu = None;
                self.menu_at_pick(None, point);
                if self.context_menu.is_some() {
                    self.xr_open_menu(window, None, frame.head, local.1);
                }
            } else if !context_only && menu && self.world.agent.is_sitting() {
                self.sit_stand_shortcut();
            }
            return;
        };
        let Pick {
            index, point, ray, hud, ..
        } = pick;

        let Some(obj) = self.world.objects.get(index) else { return };
        if !self.world.rlva_can_designate(index, Some(point)) || self.world.is_local_copy(&obj.full_id) {
            return;
        }
        if menu {
            self.object_menu_pick(Some(index), Some(ray), Some(ray), Vec::new(), false);
            self.object_menu.near = (!hud && point.distance(self.world.agent.position) <= 1.5)
                .then(|| self.world.objects.get(crate::build::root_of(&self.world, index)).map(|o| o.key))
                .flatten();
            self.context_menu = None;
            self.menu_at_pick(Some(index), point);
            if self.context_menu.is_some() {
                self.xr_open_menu(window, Some(index), frame.head, local.1);
            }
            return;
        }
        let Some(target) = interaction::target(&self.world, index, &self.interactions.props) else {
            return;
        };
        let surface = self.scene.left_touch_surface(&self.world, index, ray);
        if matches!(target.action, Action::Touch | Action::Grab) && surface.is_none() {
            return;
        }
        // Open, Buy and Pay already use Aurora's independently hosted floaters.
        if matches!(target.action, Action::OpenMedia) {
            self.vr_chat.reveal();
        }
        self.activate_object_action_at(target, index, point, Some(ray), surface);
        // A discrete Touch must release the same surface, never resample
        // at the desktop cursor or start desktop object manipulation.
        if self.interactions.held.is_some() {
            self.release_object_hold();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_popup_grip_and_right_click_queue_one_context_pick_without_a_touch() {
        let frame = SpatialFrame {
            tracking: Default::default(),
            world_from_head: glam::Mat4::IDENTITY,
            origin: Some(5),
            revision: 1,
            hands: Default::default(),
            joints: Default::default(),
            head: Default::default(),
            sampled: std::time::Instant::now(),
            rebased: false,
        };
        let ray = (Vec3::ZERO, Vec3::NEG_Z);
        for open in [Routing::grip, Routing::secondary] {
            let mut route = Routing {
                sample: Some(frame),
                ..Default::default()
            };
            open(&mut route, ray);
            route.request((Vec3::X, Vec3::NEG_Z), false);
            let (picked, menu, _) = route.pending.take().unwrap();
            assert_eq!(picked, ray);
            assert!(menu && route.context_only);
            assert!(route.pending.is_none());
            route.request(ray, false);
            route.block_for_question();
            assert!(route.pending.is_none() && !route.context_only);
            assert_eq!(route.sample.unwrap().revision, frame.revision);
        }
    }

    #[test]
    fn vr_avatar_trigger_and_grip_routes() {
        assert!(proxy_blocks(1., 1.05, false));
        assert!(!proxy_blocks(1., 1.05, true));
        assert!(proxy_blocks(1., 2., true));
        let f = SpatialFrame {
            tracking: Default::default(),
            world_from_head: glam::Mat4::IDENTITY,
            origin: None,
            revision: 1,
            hands: Default::default(),
            joints: Default::default(),
            head: Default::default(),
            sampled: std::time::Instant::now(),
            rebased: false,
        };
        let mut r = Routing {
            sample: Some(f),
            ..Default::default()
        };
        let ray = (Vec3::ZERO, Vec3::NEG_Z);
        r.request(ray, false);
        r.grip(ray);
        assert!(!r.pending.take().unwrap().1);
        r.grip(ray);
        assert!(r.pending.take().unwrap().1)
    }
    #[test]
    fn vr_rez_rearms_on_new_item_moved_target_or_surface() {
        let a = Destination {
            moving: None,
            item: uuid::Uuid::from_u128(1),
            support: None,
            point: Vec3::ZERO,
            since: std::time::Instant::now(),
        };
        assert!(a.matches(a));
        assert!(!a.matches(Destination { moving: Some(a.item), ..a }));
        assert!(!a.matches(Destination {
            item: uuid::Uuid::nil(),
            ..a
        }));
        assert!(!a.matches(Destination {
            support: Some(uuid::Uuid::nil()),
            ..a
        }));
        assert!(!a.matches(Destination { point: Vec3::Y, ..a }));
    }
    #[test]
    fn vr_world_uses_controller_origin_and_rejects_stale_region() {
        let mut f = SpatialFrame {
            tracking: Default::default(),
            hands: Default::default(),
            joints: Default::default(),
            head: Default::default(),
            sampled: std::time::Instant::now(),
            rebased: false,
            origin: Some(5),
            revision: 1,
            world_from_head: glam::Mat4::from_rotation_translation(
                glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                Vec3::splat(20.),
            ),
        };
        let ray = (Vec3::new(0.2, -0.4, -0.3), Vec3::NEG_Z);
        let (o, d) = transform(f, ray, Some(5), 1).unwrap();
        assert!(o.distance(Vec3::new(20.2, 20.3, 19.6)) < 0.001 && d.distance(Vec3::Y) < 0.001);
        assert!(transform(f, ray, Some(6), 1).is_none() && transform(f, ray, Some(5), 2).is_none());
        f.rebased = true;
        assert!(transform(f, ray, Some(5), 1).is_none());
        let mut router = Routing {
            sample: Some(f),
            ..Default::default()
        };
        router.secondary(ray);
        assert!(router.pending.unwrap().1 && router.context_only);
        router.clear_input();
        router.sample = Some(f);
        router.grip(ray);
        router.request(ray, false);
        assert!(router.context_only && router.pending.unwrap().1);
        router.clear_input();
        assert!(router.pending.is_none() && !router.context_only);
        router.sample = Some(f);
        router.request(ray, false);
        router.request(ray, true);
        assert!(!router.pending.take().unwrap().1 && router.pending.is_none());
    }
}

#[test]
fn vr_deliberate_grip_rejects_bumps_and_switches() {
    let mut r = Routing::default();
    r.start_grip(0);
    let mut g = r.deliberate.unwrap();
    let delay = Duration::from_millis(180);
    assert_eq!(g.sample(MenuTarget::Land, Vec3::ZERO, true, delay), Some(false));
    assert_eq!(g.sample(MenuTarget::Land, Vec3::ZERO, false, delay), None);
    g.since -= Duration::from_millis(200);
    assert_eq!(g.sample(MenuTarget::Object(uuid::Uuid::nil()), Vec3::ZERO, false, delay), None);
    assert_eq!(g.sample(MenuTarget::Land, Vec3::X, false, delay), None);
    assert_eq!(g.sample(MenuTarget::Land, Vec3::ZERO, false, delay), Some(true));
}
