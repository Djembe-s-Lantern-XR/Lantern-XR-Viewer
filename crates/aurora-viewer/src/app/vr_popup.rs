//! One transient host for Aurora's existing list or pie. Its egui context
//! never inherits the press that requested the pick or the desktop cursor.
use super::{Layout, MANAGER, Mode, POPUP, State, Visibility, VrPanelFrame, Window, cursor, default_layout, spatial};
use crate::{
    app::{App, object_menu::ObjectQuestion},
    ui::context::{self, CtxAction},
    world::{World, objects::ObjKey},
};
use aurora_render::SpatialPose;
use uuid::Uuid;

pub(super) struct Owner {
    opening: SpatialPose,
    offset: f32,
    measured: bool,
    bounds: egui::Rect,
    header: Option<u8>,
    key: Option<ObjKey>,
    uuid: Uuid,
    region: Option<u64>,
    revision: u64,
    demo_step: Option<u8>,
    edit_at: Option<egui::Pos2>,
}
impl Owner {
    fn valid(&self, world: &World, revision: u64) -> bool {
        self.region == world.main_region
            && self.revision == revision
            && self.key.is_none_or(|key| {
                world
                    .objects
                    .index_of(&key)
                    .and_then(|i| world.objects.get(i))
                    .is_some_and(|o| o.full_id == self.uuid)
            })
    }
}

/// Coordinates in the intersection of both eyes' tangent bounds. Leave
/// space for eye separation, the compositor edge and mild lens cropping.
fn landing(head: SpatialPose, offset: f32, bounds: egui::Rect, size: egui::Vec2) -> Layout {
    let mut layout = default_layout(POPUP, [0.; 2]);
    let z = 1.45;
    let cap = egui::Rect::from_center_size(egui::Pos2::ZERO, egui::vec2(1.12, 1.04));
    let mut view = bounds.intersect(cap);
    if view.width() < 0.25 || view.height() < 0.25 || !view.is_finite() {
        view = cap;
    }
    let safe = view.shrink2(egui::vec2(0.085, 0.065));
    let scale = 0.00178_f32.min(safe.width() * z / size.x).min(safe.height() * z / size.y);
    let metres = size * scale;
    let half = metres / (2. * z);
    let center = egui::pos2(offset, -0.075).clamp(safe.min + half, (safe.max - half).max(safe.min + half));
    layout.geometry.metres = metres.into();
    layout.logical = Some((size * layout.geometry.pixels_per_point()).into());
    layout.position = [center.x * z, center.y * z + layout.geometry.drop];
    layout.placement.depth = z - layout.geometry.distance;
    layout.visibility = Visibility::Visible;
    let pose = head.compose(spatial::as_pose(&layout));
    spatial::assign(&mut layout, pose);
    layout.placement.pinned = true;
    layout
}

fn forward(host: &egui::Context, root: &egui::Context) -> (bool, bool) {
    let mut selected = false;
    let mut workspace = false;
    for action in context::take_requests(host) {
        selected |= !matches!(action, CtxAction::SetVoiceVolume(..) | CtxAction::ToggleVoiceMute(_));
        // Native object callbacks decide whether a question is necessary. Opening
        // the workspace here would also expose it for actions needing no warning.
        workspace |= !matches!(
            action,
            CtxAction::Touch(_)
                | CtxAction::Delete(_)
                | CtxAction::DeleteConfirmed(_)
                | CtxAction::Take(_)
                | CtxAction::TakeCopy(_)
                | CtxAction::TakeSeparate { .. }
                | CtxAction::Return(_)
                | CtxAction::Drop(_)
                | CtxAction::Scripts { .. }
                | CtxAction::Open(_)
                | CtxAction::Buy(_)
                | CtxAction::Pay(_)
                | CtxAction::Edit(_)
                | CtxAction::EditAttachment(_)
                | CtxAction::EditLinkedParts(_)
                | CtxAction::Build
                | CtxAction::EditTerrain
                | CtxAction::SetVoiceVolume(..)
                | CtxAction::ToggleVoiceMute(_)
                | CtxAction::OpenAppearance { .. }
                | CtxAction::EditWorn(_)
                | CtxAction::Sit { .. }
                | CtxAction::StandUp
                | CtxAction::SitStand
                | CtxAction::SitAt(_)
                | CtxAction::SitGround
        );
        context::request(root, action);
    }
    (selected, workspace)
}

impl State {
    pub(super) fn popup_cleanup(&mut self, window: &Window) {
        if !self.owns_popup() && self.surfaces.contains_key(&POPUP) {
            if self.active == POPUP {
                self.release(window);
                self.active = MANAGER;
            }
            if let Some(surface) = self.surfaces.remove(&POPUP) {
                // The render frame can still hold a clone of this mailbox.
                surface.mailbox.clear_ready();
            }
            self.stack.retain(|id| *id != POPUP);
        }
    }
    pub(in crate::app) fn owns_popup(&self) -> bool {
        self.status.popup.is_some() || self.showing_question()
    }
    pub(in crate::app) fn showing_question(&self) -> bool {
        self.status.question.is_some()
    }
    fn popup_bounds(&self) -> egui::Rect {
        self.surfaces
            .values()
            .find_map(|s| s.mailbox.view_bounds())
            .unwrap_or_else(|| egui::Rect::from_center_size(egui::Pos2::ZERO, egui::vec2(1.72, 1.46)))
    }
}

impl App {
    pub(in crate::app::vr_chat) fn xr_open_menu(&mut self, window: &Window, index: Option<usize>, opening: SpatialPose, aim: glam::Vec3) {
        let offset = (aim.x / (-aim.z).max(0.01) * 0.14).clamp(-0.11, 0.11);
        let obj = index.and_then(|i| self.world.objects.get(i));
        let state = &mut self.vr_chat;
        let bounds = state.popup_bounds();
        let l = landing(opening, offset, bounds, egui::vec2(640., 850.));
        state.status.popup = Some(Owner {
            opening,
            offset,
            measured: false,
            bounds,
            header: None,
            key: obj.map(|o| o.key),
            uuid: obj.map_or(Uuid::nil(), |o| o.full_id),
            region: self.world.main_region,
            revision: self.vr_revision,
            demo_step: (self.demo
                && obj.is_some_and(|o| o.full_id == crate::demo::action_id(976))
                && std::env::var_os("AURORA_DEMO_XR_MENU_CHECK").is_some())
            .then_some(0),
            edit_at: None,
        });
        self.xr_prepare_popup(window, l);
        if self.demo {
            log::info!("XR scene menu opened on independent surface");
        }
    }

    fn xr_prepare_popup(&mut self, window: &Window, l: Layout) {
        let state = &mut self.vr_chat;
        state.ensure_surface(window, POPUP);
        let s = state.surfaces.get_mut(&POPUP).unwrap();
        let fonts = crate::ui::fonts::installed_at(&self.egui_ctx);
        if s.fonts != Some(fonts) {
            s.context.set_fonts(self.egui_ctx.fonts(|f| f.definitions().clone()));
            s.fonts = Some(fonts);
        }
        s.context.set_global_style(self.egui_ctx.global_style());
        s.mailbox.clear_ready();
        s.layout = l;
        crate::ui::menu::spatial_surface(&s.context);
        s.mailbox.set_pin_origin(None);
        s.input.egui_input_mut().events.clear();
        s.mailbox.enable_alpha();
        spatial::apply(s);
        state.raise(POPUP);
    }

    pub(in crate::app) fn xr_cancel_object_question(&mut self, window: &Window) -> bool {
        let Some(which) = self.vr_chat.status.question.take() else {
            return false;
        };
        self.cancel_object_question(which);
        self.vr_chat.popup_cleanup(window);
        true
    }

    /// Reuse the transient menu layer after dispatch. The root egui context
    /// never receives a modal layer, so unrelated desktop dialogs keep their
    /// normal workspace fallback. A pending Take can span several frames.
    pub(in crate::app) fn xr_prepare_object_question(&mut self, window: &Window) {
        let Some(which) = self.object_question() else {
            self.vr_chat.status.question = None;
            return;
        };
        if self.vr_chat.status.popup.is_some() {
            return;
        }
        if self.vr_chat.status.question != Some(which) {
            let state = &mut self.vr_chat;
            state.status.question = Some(which);
            state.spatial.hidden = false;
            let size = if which == ObjectQuestion::ContentsCopy {
                egui::vec2(480., 560.)
            } else {
                QUESTION_SIZE
            };
            let layout = landing(state.spatial.head, 0., state.popup_bounds(), size);
            self.xr_prepare_popup(window, layout);
        }
    }

    /// Run once after the root pass, including the usual expiry and permission
    /// checks. Never deliver the opening menu click to a new question.
    pub(in crate::app) fn xr_draw_object_question(&mut self, window: &Window, actions: &mut crate::app::UiActions) {
        let Some(which) = self.vr_chat.status.question else { return };
        if self.object_question() != Some(which) {
            self.vr_chat.status.question = None;
            self.vr_chat.popup_cleanup(window);
            return;
        }
        let state = &mut self.vr_chat;
        let active = state.active == POPUP && state.router.mode() == Mode::Interface;
        let pointer = state.router.cursor().filter(|_| active && !state.spatial.cursor_visible());
        let Some(surface) = state.surfaces.get_mut(&POPUP) else {
            // A layout reset can retire the transient layer between passes.
            state.status.question = None;
            return;
        };
        let ctx = surface.context.clone();
        let mut input = popup_input(&surface.layout);
        let events = std::mem::take(&mut surface.input.egui_input_mut().events);
        if active {
            input.events = events;
        }
        let p = self.palette;
        let mut output = ctx.run_ui(input, |ui| {
            match which {
                ObjectQuestion::Delete => self.object_delete_question(ui.ctx(), &p),
                ObjectQuestion::Menu => self.object_menu_question(ui.ctx(), &p),
                ObjectQuestion::BuildDelete => crate::build::ui::object_delete(ui.ctx(), &p, &mut self.build, &mut self.world),
                ObjectQuestion::ContentsDelete => self.contents_delete_dialog(ui.ctx()),
                ObjectQuestion::ContentsCopy => self.contents_copy_question(ui.ctx(), &p),
                ObjectQuestion::Payment => self.object_payment_question(ui.ctx(), &p, actions),
            }
            if let Some(at) = pointer {
                cursor(ui.ctx(), at);
            }
        });
        self.xr_popup_shadow.note(&output.textures_delta);
        output.textures_delta.clear();
        if self.object_question() != Some(which) {
            self.vr_chat.status.question = None;
            self.vr_chat.popup_cleanup(window);
            return;
        }
        let surface = &self.vr_chat.surfaces[&POPUP];
        let mut frame = VrPanelFrame::new(&ctx, output);
        frame.native_images(|id| self.xr_popup_shadow.panel_image(id).or_else(|| self.egui_shadow.panel_image(id)));
        frame.fit_viewport(surface.layout.viewport(), surface.layout.geometry.pixels);
        surface.mailbox.publish_complete(frame);
    }

    pub(in crate::app) fn xr_draw_menu(&mut self, facts: &context::Facts, pie: bool) -> bool {
        let state = &mut self.vr_chat;
        if state.showing_question() {
            return false;
        }
        let valid = state
            .status
            .popup
            .as_ref()
            .is_some_and(|owner| owner.valid(&self.world, self.vr_revision));
        let Some(surface) = state.surfaces.get_mut(&POPUP).filter(|_| valid && self.context_menu.is_some()) else {
            self.context_menu = None;
            state.status.popup = None;
            return false;
        };
        let active = state.active == POPUP && state.router.mode() == Mode::Interface;
        let rect = super::window_rect(POPUP, &surface.layout);
        let mut input = popup_input(&surface.layout);
        input.safe_area_insets = Some(egui::SafeAreaInsets(
            egui::Margin {
                top: 52,
                ..Default::default()
            }
            .into(),
        ));
        let events = std::mem::take(&mut surface.input.egui_input_mut().events);
        if active {
            input.events = events;
        }
        // Exercise the actual enabled Edit row through egui, never emit a
        // command directly. No synthetic pointer enters a live session.
        let owner = state.status.popup.as_mut().unwrap();
        // Keep the original popup from treating a chrome drag/pin as an outside click.
        let mut close = false;
        let pin_start = rect.right() - 139.;
        let close_start = rect.right() - 54.;
        let zone = |x| {
            if x >= close_start {
                2
            } else if x >= pin_start {
                1
            } else {
                0
            }
        };
        input.events.retain(|ev| {
            if let egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                ..
            } = ev
            {
                if *pressed && pos.y < 52. {
                    owner.header = Some(zone(pos.x));
                    if owner.header == Some(0) && state.spatial.hand.is_none() && state.router.left_captured() {
                        state.dragging = Some(POPUP);
                    }
                    return false;
                }
                if !pressed && let Some(start) = owner.header.take() {
                    if pos.y < 52. && zone(pos.x) == start {
                        if start == 1 {
                            spatial::toggle_pin(surface, state.spatial.head);
                        }
                        close = start == 2;
                    }
                    return false;
                }
            }
            true
        });
        if let Some(step) = &mut owner.demo_step {
            *step = step.saturating_add(1);
            if let Some(pos) = owner.edit_at {
                input.events.push(egui::Event::PointerMoved(pos));
                if matches!(*step, 12 | 14) {
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: *step == 12,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
            }
        }
        if let Some(menu) = &mut self.context_menu {
            menu.pos = if pie {
                rect.center() + egui::vec2(0., 26.)
            } else {
                egui::pos2(4., 54.)
            };
        }
        let ctx = &surface.context;
        let p = &self.palette;
        let mut changed = false;
        let mut output = ctx.run_ui(input, |ui| {
            let paint = ui.painter().with_clip_rect(rect);
            let box_at = |a, b| egui::Rect::from_min_max(egui::pos2(a, 0.), egui::pos2(b, 50.));
            paint.rect_filled(box_at(0., rect.right()), 6., p.navy);
            paint.rect_filled(box_at(close_start, rect.right()), 6., p.danger);
            paint.text(
                egui::pos2(8., 25.),
                egui::Align2::LEFT_CENTER,
                aurora_i18n::tr!("area-search-actions"),
                egui::FontId::proportional(18.),
                p.ink,
            );
            let pin = if surface.layout.placement.pinned {
                aurora_i18n::tr!("ui-vr-unpin")
            } else {
                aurora_i18n::tr!("ui-vr-pin")
            };
            paint.text(
                box_at(pin_start, close_start).center(),
                egui::Align2::CENTER_CENTER,
                pin,
                egui::FontId::proportional(17.),
                p.ink,
            );
            paint.text(
                box_at(close_start, rect.right()).center(),
                egui::Align2::CENTER_CENTER,
                "×",
                egui::FontId::proportional(38.),
                p.navy,
            );
            changed |= context::show(
                ui.ctx(),
                p,
                &mut self.context_menu,
                facts,
                pie,
                &mut self.settings.world_context_menus,
                &mut self.context_customization,
            );
            if active
                && !state.spatial.cursor_visible()
                && let Some(at) = state.router.cursor()
            {
                cursor(ui.ctx(), at);
            }
        });
        if let Some(step) = owner.demo_step
            && step < 10
        {
            for shape in &output.shapes {
                if let egui::epaint::Shape::Text(label) = &shape.shape
                    && label.galley.text().trim() == aurora_i18n::tr!("common-edit")
                {
                    owner.edit_at = Some(label.pos + label.galley.size() * 0.5);
                }
            }
            if step == 9 {
                log::info!(
                    "XR fixture: popup shapes={} Edit enabled={} row={} ready={}",
                    output.shapes.len(),
                    facts.object.edit,
                    owner.edit_at.is_some(),
                    surface.mailbox.ready()
                );
            }
        }
        // The popup owns its font atlas, but native menu::paint_icon reads
        // handles from the root skin. Resolve both for its independent painter.
        self.xr_popup_shadow.note(&output.textures_delta);
        output.textures_delta.clear();
        let (selected, workspace) = forward(ctx, &self.egui_ctx);
        if close || selected || self.context_menu.is_none() {
            self.context_customization.close(ctx, &mut self.settings.world_context_menus);
            self.context_menu = None;
            state.status.popup = None;
            surface.layout.visibility = Visibility::Closed;
            surface.mailbox.clear_ready();
            if workspace {
                state.reveal();
            }
        } else {
            let mut frame = VrPanelFrame::new(ctx, output);
            frame.native_images(|id| self.xr_popup_shadow.panel_image(id).or_else(|| self.egui_shadow.panel_image(id)));
            // Measure once, before input or grips can take ownership. Never
            // re-fit a submenu or chase the live headset on subsequent frames.
            if !owner.measured {
                // The completed Area already knows its size during a sizing
                // pass, when read_response can still refer to the prior menu.
                let id = egui::Id::unique("world_context_menu");
                let measured = egui::AreaState::load(ctx, id)
                    .and_then(|area| area.size)
                    .or_else(|| ctx.read_response(id).map(|r| r.rect.size()))
                    .filter(|s| s.is_finite() && s.x > 10. && s.y > 10.)
                    .map(|s| egui::vec2((s.x + 300.).clamp(520., 640.), (s.y + 72.).clamp(340., 850.)));
                let size = if pie {
                    egui::vec2(420., 496.)
                } else {
                    measured.unwrap_or(rect.size())
                };
                owner.measured = true;
                surface.layout = landing(owner.opening, owner.offset, owner.bounds, size);
                spatial::apply(surface);
                if (size - rect.size()).length() > 1. {
                    // First pass has sizing-only shapes and the old viewport.
                    surface.next = None;
                    return changed;
                }
            }
            frame.fit_viewport(surface.layout.viewport(), surface.layout.geometry.pixels);
            surface.mailbox.publish_complete(frame);
        }
        changed
    }
}
const QUESTION_SIZE: egui::Vec2 = egui::vec2(440., 320.);

fn popup_input(layout: &Layout) -> egui::RawInput {
    let rect = super::window_rect(POPUP, layout);
    let mut input = egui::RawInput {
        focused: true,
        screen_rect: Some(rect),
        ..Default::default()
    };
    let vp = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    vp.focused = Some(true);
    vp.inner_rect = Some(rect);
    vp.native_pixels_per_point = Some(layout.geometry.pixels_per_point());
    input
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr_menu_lands_wholly_in_view_then_stays_in_the_room() {
        use glam::{Quat, Vec3};
        let view = egui::Rect::from_min_max(egui::pos2(-0.52, -0.43), egui::pos2(0.48, 0.51));
        for yaw in [-1.4, 0., 1.4] {
            for pitch in [-0.8, 0., 0.8] {
                for size in [
                    egui::vec2(640., 850.),
                    egui::vec2(520., 340.),
                    egui::vec2(420., 496.),
                    QUESTION_SIZE,
                ] {
                    let head = SpatialPose {
                        position: Vec3::new(0.1, 1.6, 0.5),
                        rotation: Quat::from_euler(glam::EulerRot::YXZ, yaw, pitch, 0.12),
                    };
                    let l = landing(head, yaw * 0.075, view, size);
                    assert!(l.placement.pinned);
                    let room = spatial::as_pose(&l);
                    let relative = head.inverse().compose(room);
                    let [w, h] = l.geometry.metres;
                    for x in [-0.5, 0.5] {
                        for y in [-0.5, 0.5] {
                            let corner = relative.position + relative.rotation * Vec3::new(w * x, h * y, 0.);
                            assert!(view.shrink(0.06).contains(egui::pos2(corner.x / -corner.z, corner.y / -corner.z)));
                        }
                    }
                    let leaned = SpatialPose {
                        position: head.position + Vec3::X * 0.25,
                        rotation: head.rotation * Quat::from_rotation_y(0.5),
                    };
                    let later = leaned.inverse().compose(room);
                    assert!(later.position.distance(relative.position) > 0.2);
                    assert!(leaned.compose(later).position.abs_diff_eq(room.position, 0.0001));
                }
            }
        }
    }
    #[test]
    fn vr107_edit_dispatch_leaves_workspace_closed() {
        let panel = egui::Context::default();
        let root = egui::Context::default();
        context::request(&panel, CtxAction::Edit(Uuid::from_u128(3)));
        assert_eq!(forward(&panel, &root), (true, false));
        assert!(matches!(context::take_requests(&root).as_slice(), [CtxAction::Edit(_)]));
    }
    #[test]
    fn vr_popup_forwards_edit_and_delete_unconfirmed_once() {
        let panel = egui::Context::default();
        let root = egui::Context::default();
        let id = Uuid::from_u128(12);
        for a in [CtxAction::Edit(id), CtxAction::Delete(id)] {
            context::request(&panel, a);
        }
        assert_eq!(forward(&panel, &root), (true, false));
        assert_eq!(forward(&panel, &root), (false, false));
        assert!(matches!(context::take_requests(&root).as_slice(),[CtxAction::Edit(a),CtxAction::Delete(b)] if *a==id && *b==id));
    }

    #[test]
    fn vr_popup_object_questions_do_not_request_the_workspace() {
        let panel = egui::Context::default();
        let root = egui::Context::default();
        let id = Uuid::from_u128(12);
        for action in [
            CtxAction::Delete(id),
            CtxAction::Take(id),
            CtxAction::TakeCopy(id),
            CtxAction::TakeSeparate { id, copy: false },
            CtxAction::TakeSeparate { id, copy: true },
            CtxAction::Return(id),
            CtxAction::Open(id),
            CtxAction::Buy(id),
            CtxAction::Pay(id),
            CtxAction::Drop(ObjKey { region: 1, local_id: 12 }),
            CtxAction::Scripts {
                id,
                action: crate::build::script_queue::QueueKind::Reset,
            },
        ] {
            let kind = std::mem::discriminant(&action);
            context::request(&panel, action);
            assert_eq!(forward(&panel, &root), (true, false));
            let sent = context::take_requests(&root);
            assert_eq!(sent.len(), 1);
            assert_eq!(std::mem::discriminant(&sent[0]), kind);
            assert_eq!(forward(&panel, &root), (false, false));
        }
        context::request(&panel, CtxAction::Inspect(id));
        assert_eq!(forward(&panel, &root), (true, true));
    }

    #[test]
    fn vr_popup_native_confirm_and_cancel_are_reachable_without_a_root_modal() {
        use aurora_i18n::tr;
        let root = egui::Context::default();
        let p = crate::theme::Theme::default().palette();
        let bounds = egui::Rect::from_center_size(egui::Pos2::ZERO, egui::vec2(1., 1.));
        let layout = landing(SpatialPose::default(), 0., bounds, QUESTION_SIZE);
        let warning = context::DeleteWarning::from_flags([0]).unwrap().text();
        for delete in [true, false] {
            for accept in [true, false] {
                let panel = egui::Context::default();
                let yes = if delete { tr!("common-delete") } else { tr!("common-ok") };
                let no = tr!("common-cancel");
                let target = if accept { yes } else { no };
                let mut button = None;
                let mut answers = Vec::new();
                for frame in 0..6 {
                    let mut input = popup_input(&layout);
                    if frame >= 3 {
                        let pos = button.expect("the native answer fits on the floating panel");
                        input.events.push(egui::Event::PointerMoved(pos));
                        if frame < 5 {
                            input.events.push(egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed: frame == 3,
                                modifiers: Default::default(),
                            });
                        }
                    }
                    let mut output = panel.run_ui(input, |ui| {
                        let answer = if delete {
                            context::delete_confirm(ui.ctx(), &p, &warning)
                        } else {
                            let question = context::Question {
                                id: "object_take_confirm",
                                title: tr!("ui-context-take"),
                                text: tr!("ui-context-take-question"),
                                yes,
                                no,
                                allow_ignore: false,
                            };
                            context::ask(ui.ctx(), &p, &question, &mut false)
                        };
                        answers.extend(answer);
                    });
                    output.textures_delta.clear();
                    for shape in output.shapes {
                        if let egui::epaint::Shape::Text(label) = shape.shape
                            && label.galley.text().trim() == target
                        {
                            let pos = label.pos + label.galley.size() * 0.5;
                            assert!(super::super::window_rect(POPUP, &layout).contains(pos));
                            button = Some(pos);
                        }
                    }
                    assert!(root.memory(|m| m.top_modal_layer().is_none()));
                    assert!(context::take_requests(&root).is_empty());
                }
                assert_eq!(answers, [accept]);
            }
        }
    }
}
