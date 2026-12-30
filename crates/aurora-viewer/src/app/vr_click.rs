//! A press belongs to one viewport and one visible click target. Capture is
//! measured in egui points, after scroll clipping and layer transforms.
use egui::{Context, Event, Id, RawInput, Rect, ViewportId};
#[derive(Clone)]
struct Target {
    widget: Id,
    area: Rect,
    screen: Rect,
    scale: f32,
    invalid: bool,
}
fn key(id: ViewportId) -> Id {
    Id::unique(("xr press owner", id))
}

pub(crate) fn trace(msg: impl FnOnce() -> String) {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static LEFT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(180);
    if *ENABLED.get_or_init(|| std::env::var_os("LANTERN_XR_TRACE").is_some())
        && LEFT
            .try_update(std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed, |v| {
                v.checked_sub(1)
            })
            .is_ok()
    {
        log::info!("XR route {}", msg());
    }
}
fn clipped(ctx: &Context, r: &egui::Response) -> Rect {
    ctx.layer_transform_to_global(r.layer_id)
        .map_or(r.interact_rect, |m| m * r.interact_rect)
}
pub(crate) fn before(ctx: &Context, raw: &mut RawInput) {
    let id = raw.viewport_id;
    let capture = ctx.data(|d| d.get_temp::<Target>(key(id)));
    let primary = |e: &Event| {
        matches!(
            e,
            Event::PointerButton {
                button: egui::PointerButton::Primary,
                ..
            }
        )
    };
    let switching = !raw.focused || raw.events.iter().any(|e| matches!(e, Event::WindowFocused(false)));
    // A click-only response owns the release. The controller already filters
    // motion by its configured band. Correct residual edge jitter only for
    // this widget, never for sliders, scroll bars or editable text.
    if let Some(t) = &capture
        && !t.invalid
        && let Some(r) = ctx.read_response(t.widget)
        && r.enabled()
        && !r.sense.senses_drag()
        && clipped(ctx, &r) == t.area
    {
        let anchor = ctx.input_for(id, |i| i.pointer.press_origin());
        if let Some(anchor) = anchor.filter(|p| t.area.contains(*p)) {
            for event in &mut raw.events {
                if let Event::PointerButton { pos, .. } | Event::PointerMoved(pos) = event
                    && pos.distance(anchor) <= 8.
                {
                    *pos = anchor;
                }
            }
        }
    }
    let cancel = switching
        || capture.as_ref().is_some_and(|t| {
            t.invalid
                || raw.screen_rect != Some(t.screen)
                || raw
                    .viewports
                    .get(&id)
                    .and_then(|v| v.native_pixels_per_point)
                    .is_some_and(|s| (s * ctx.zoom_factor() - t.scale).abs() > 0.001)
                || raw.events.iter().any(|e| match e {
                    Event::PointerButton { pos, .. } | Event::PointerMoved(pos) => !t.area.expand(2.).contains(*pos),
                    Event::PointerGone => true,
                    _ => false,
                })
        });
    if raw.events.iter().any(primary) || capture.is_some() {
        raw.events.retain(|e| !matches!(e, Event::MouseWheel { .. }));
        ctx.input_mut_for(id, |i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    }
    if cancel {
        // A synthetic up at the last cursor is a click. Drop the gesture
        // instead and let a neutral pass clear egui's potential click.
        ctx.input_mut_for(id, |i| {
            i.pointer = Default::default();
            i.smooth_scroll_delta = egui::Vec2::ZERO;
        });
        ctx.data_mut(|d| d.remove::<Target>(key(id)));
        raw.events.retain(|e| !primary(e) && !matches!(e, Event::MouseWheel { .. }));
        if capture.is_some() {
            raw.events.push(Event::PointerGone);
            trace(|| {
                format!(
                    "cancel host={id:?} widget={:?} reason={}",
                    capture.as_ref().map(|t| t.widget),
                    if switching {
                        "focus"
                    } else if capture.as_ref().is_some_and(|t| t.invalid) {
                        "widget"
                    } else {
                        "bounds/scale"
                    }
                )
            });
        }
    }
    // The XR pointer can own a panel while the physical keyboard belongs
    // to a different Windows application. Keep the click and selection,
    // but only paint an active text caret after the keyboard returns.
    if raw.focused
        && ctx
            .data(|d| d.get_temp::<bool>(Id::unique("lantern keyboard away")))
            .unwrap_or(false)
    {
        raw.focused = false;
        if let Some(view) = raw.viewports.get_mut(&id) {
            view.focused = Some(false);
        }
    }
}
pub(crate) fn after(ctx: &Context) {
    let host = ctx.viewport_id();
    let key = key(host);
    let (down, pressed, point) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.primary_pressed(), i.pointer.interact_pos()));
    let clicked = ctx.interaction_snapshot(|s| s.clicked);
    if pressed || clicked.is_some() {
        trace(|| {
            format!(
                "host={host:?} pos={point:?} down={down} action={clicked:?} scale={}",
                ctx.pixels_per_point()
            )
        });
    }
    if !down && let Some(t) = ctx.data(|d| d.get_temp::<Target>(key)) {
        trace(|| format!("release host={host:?} widget={:?} clicked={}", t.widget, clicked == Some(t.widget)));
    }
    if !down {
        ctx.data_mut(|d| d.remove::<Target>(key));
        return;
    }
    if pressed {
        let ids = ctx.interaction_snapshot(|s| s.hovered.iter().copied().collect::<Vec<_>>());
        for widget in ids {
            if let Some(r) = ctx.read_response(widget)
                && r.is_pointer_button_down_on()
                && r.sense.senses_click()
                && !r.sense.senses_drag()
            {
                let area = clipped(ctx, &r);
                let t = Target {
                    widget,
                    area,
                    screen: ctx.content_rect(),
                    scale: ctx.pixels_per_point(),
                    invalid: point.is_none_or(|p| !area.contains(p)),
                };
                trace(|| format!("press {widget:?} clip={area:?}"));
                ctx.data_mut(|d| d.insert_temp(key, t));
                break;
            }
        }
    } else if let Some(mut t) = ctx.data(|d| d.get_temp::<Target>(key))
        && ctx.read_response(t.widget).is_none_or(|r| {
            !r.enabled() || !clipped(ctx, &r).expand(1.).contains_rect(t.area) || !t.area.expand(1.).contains_rect(clipped(ctx, &r))
        })
    {
        t.invalid = true;
        ctx.data_mut(|d| d.insert_temp(key, t));
    }
}

pub(super) fn workspace(raw: &mut RawInput, ctx: &Context, rect: Rect, scale: f32, events: Vec<Event>, active: bool) {
    raw.events = if active { events } else { Vec::new() };
    raw.focused = active;
    raw.screen_rect = Some(rect);
    if let Some(v) = raw.viewports.get_mut(&raw.viewport_id) {
        v.native_pixels_per_point = Some(scale / ctx.zoom_factor());
        v.inner_rect = Some(rect);
        v.outer_rect = Some(rect);
        v.focused = Some(active);
    }
    before(ctx, raw);
}

#[cfg(test)]
mod tests {
    use super::super::{
        WORKSPACE, default_layout, panel_hit, spatial, toolbar_preferences, toolbar_preferences_id, vr_workspace_file::Toolbar, window_rect,
    };
    use super::*;
    use egui::{PointerButton, ViewportIdPair};
    use glam::{Quat, Vec3};

    #[test]
    fn vr1071_controller_click_is_not_proof_of_desktop_keyboard_focus() {
        let ctx = Context::default();
        for away in [false, true, true, false] {
            ctx.data_mut(|d| d.insert_temp(Id::unique("lantern keyboard away"), away));
            let mut input = RawInput {
                focused: true,
                events: vec![Event::PointerButton {
                    pos: egui::pos2(50., 40.),
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                }],
                ..Default::default()
            };
            before(&ctx, &mut input);
            assert_eq!(input.focused, !away);
            assert!(matches!(input.events.as_slice(), [Event::PointerButton { pressed: true, .. }]));
            if away {
                assert_eq!(input.viewports[&input.viewport_id].focused, Some(false));
            }
        }
    }

    #[test]
    fn vr_docked_physical_routes_same_widget_across_resize_scroll_and_zoom() {
        let ids = ViewportIdPair {
            parent: ViewportId::ROOT,
            this: ViewportId::from_hash_of("preferences"),
        };
        for detached in [false, true] {
            for (ms, tolerance) in [(40., 20.), (10., 8.)] {
                for input in 0..3 {
                    let ctx = Context::default();
                    let key = toolbar_preferences_id();
                    ctx.data_mut(|d| d.insert_temp(key, Toolbar::default()));
                    let id = if detached { aurora_render::VrWindowId(10) } else { WORKSPACE };
                    let mut layout = default_layout(id, [0.; 2]);
                    let mut selected = 0;
                    for (step, scale) in [1., 1.5].into_iter().enumerate() {
                        layout.geometry.text_scale = scale;
                        let dpi = super::super::hosted_pixels_per_point(id, &layout.geometry);
                        layout.logical = Some([1024. * dpi, (720. + step as f32 * 80.) * dpi]);
                        let [w, h] = layout.viewport();
                        let rect = window_rect(id, &layout);
                        let target = if step == 0 { 8usize } else { 1usize };
                        let mut pass = |events: Vec<Event>| {
                            let mut raw = RawInput::default();
                            if detached {
                                raw.events = events;
                                raw = crate::outside::pass_input(raw, ids, (w, h), dpi, 1., true, (0., 0.016, 4096));
                                before(&ctx, &mut raw);
                            } else {
                                workspace(&mut raw, &ctx, rect, dpi, events, true);
                            }
                            crate::ui::login::test_output(ctx.run_ui(raw, |ui| {
                                egui::Panel::top("chrome").exact_size(48.).show(ui, |_| {});
                                egui::CentralPanel::default().show(ui, |ui| {
                                    egui::ScrollArea::vertical().vertical_scroll_offset(22.).show(ui, |ui| {
                                        ui.add_space(48.);
                                        toolbar_preferences(ui, &crate::theme::Theme::default().palette());
                                        ui.add_space(900.);
                                    });
                                });
                                after(ui.ctx());
                            }));
                            selected = ctx.data(|d| d.get_temp(key.with("section"))).unwrap();
                            ctx.data(|d| d.get_temp::<Rect>(key.with(("probe", target)))).unwrap().center()
                        };
                        for _ in 0..3 {
                            pass(vec![]);
                        }
                        let want = pass(vec![]);
                        let g = &layout.geometry;
                        let center = Vec3::NEG_Z * 1.4;
                        let xyz = center
                            + Vec3::new(
                                (want.x / rect.width() - 0.5) * g.metres[0],
                                (0.5 - want.y / rect.height()) * g.metres[1],
                                0.,
                            );
                        let start = Vec3::X * (input as f32 - 1.) * 0.19;
                        let mut aim = spatial::comfort::Aim::default();
                        let h = aurora_render::VrHand {
                            aim: Some(aurora_render::SpatialPose {
                                position: start,
                                rotation: Quat::from_rotation_arc(Vec3::NEG_Z, (xyz - start).normalize()),
                            }),
                            ..Default::default()
                        };
                        let hit = |ray| {
                            layout.point(
                                id,
                                panel_hit(start, ray, center, Quat::IDENTITY, g).unwrap_or_else(|| {
                                    panic!("point={want:?} panel={rect:?} detached={detached} step={step} input={input}")
                                }),
                            )
                        };
                        let pos = if input == 1 {
                            hit(xyz - start)
                        } else {
                            aim.sample(h, 0.016, ms, tolerance);
                            let ray = aim
                                .sample(aurora_render::VrHand { trigger: 0.9, ..h }, 0.016, ms, tolerance)
                                .unwrap()
                                .rotation
                                * Vec3::NEG_Z;
                            spatial::comfort::select(Some((id, want)), Some((id, hit(ray))), tolerance)
                                .unwrap()
                                .1
                        };
                        assert!(want.distance(pos) < 0.01);
                        pass(vec![Event::PointerMoved(pos)]);
                        for pressed in [true, false] {
                            pass(vec![
                                Event::PointerMoved(pos),
                                Event::PointerButton {
                                    button: PointerButton::Primary,
                                    pos,
                                    pressed,
                                    modifiers: Default::default(),
                                },
                            ]);
                        }
                        assert_eq!(selected, target, "detached={detached} input={input} smoothing={ms}");
                    }
                }
            }
        }
    }
    #[test]
    fn vr_recovery_cancels_click_and_queued_wheel_on_focus_or_layout_loss() {
        let ctx = Context::default();
        for lost in [false, true] {
            let host = ViewportId::ROOT;
            let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600., 500.));
            ctx.data_mut(|d| {
                d.insert_temp(
                    key(host),
                    Target {
                        widget: Id::unique("button"),
                        area: screen,
                        screen,
                        scale: 1.,
                        invalid: false,
                    },
                )
            });
            let mut raw = RawInput {
                focused: !lost,
                screen_rect: Some(if lost { screen } else { screen.shrink(1.) }),
                events: vec![
                    Event::PointerButton {
                        button: PointerButton::Primary,
                        pos: screen.center(),
                        pressed: false,
                        modifiers: Default::default(),
                    },
                    Event::MouseWheel {
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., -50.),
                        modifiers: Default::default(),
                    },
                ],
                ..Default::default()
            };
            before(&ctx, &mut raw);
            assert_eq!(raw.events, vec![Event::PointerGone]);
        }
    }
}

// A cross-viewport drop is a one-frame offer to the receiving viewport.
// Never synthesize a pointer release over the world, or pass the payload
// to two egui hosts. The receiver validates its active pane again on release.
#[derive(Clone, Default)]
pub(crate) struct Delivery {
    viewport: ViewportId,
    point: egui::Pos2,
    items: Vec<uuid::Uuid>,
    permitted: bool,
    release: bool,
    recipient: Option<uuid::Uuid>,
    seen: bool,
}
fn drop_key() -> Id {
    Id::unique("lantern cross viewport inventory")
}
pub(crate) fn clear_drop(ctx: &Context) -> Option<Delivery> {
    ctx.data_mut(|d| d.remove_temp(drop_key()))
}
pub(crate) fn route_drop(
    ctx: &Context,
    viewport: ViewportId,
    point: egui::Pos2,
    items: Vec<uuid::Uuid>,
    permitted: bool,
    release: bool,
    previous: Option<Delivery>,
) {
    let recipient = previous
        .filter(|p| p.permitted && p.viewport == viewport && p.items == items && !p.release)
        .and_then(|p| p.recipient);
    ctx.data_mut(|d| {
        d.insert_temp(
            drop_key(),
            Delivery {
                viewport,
                point,
                items,
                permitted,
                release,
                recipient,
                seen: false,
            },
        )
    });
}
pub(crate) fn conversation_drop(ui: &egui::Ui, pane: Rect, to: Option<uuid::Uuid>, p: &crate::theme::Palette) -> Option<Vec<uuid::Uuid>> {
    let ctx = ui.ctx();
    let mut event = ctx.data(|d| d.get_temp::<Delivery>(drop_key()))?;
    if event.viewport != ctx.viewport_id() || event.seen {
        return None;
    }
    let zone = ui.clip_rect().intersect(pane);
    let global = ctx.layer_transform_to_global(ui.layer_id()).map_or(zone, |m| m * zone);
    if !global.contains(event.point) || ctx.layer_id_at(event.point) != Some(ui.layer_id()) || ctx.memory(|m| m.top_modal_layer().is_some())
    {
        return None;
    }
    let allowed = event.permitted && to.is_some();
    let commit = allowed && event.release && event.recipient == to;
    ui.painter().rect_stroke(
        zone.shrink(2.),
        ui.visuals().window_corner_radius,
        egui::Stroke::new(3., if allowed { p.success } else { p.danger }),
        egui::StrokeKind::Inside,
    );
    if !allowed {
        ui.painter().text(
            zone.center(),
            egui::Align2::CENTER_CENTER,
            aurora_i18n::tr!("lx-drop-blocked"),
            egui::FontId::proportional(19.),
            p.danger,
        );
    }
    event.recipient = to;
    event.seen = true;
    let result = commit.then(|| event.items.clone());
    ctx.data_mut(|d| d.insert_temp(drop_key(), event));
    result
}

#[test]
fn vr_106_click_delivers_small_checkbox_and_button_without_redirect() {
    let ctx = Context::default();
    let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640., 480.));
    let mut count = 0;
    let mut checked = false;
    let mut pass = |events| {
        let mut raw = RawInput {
            events,
            focused: true,
            screen_rect: Some(screen),
            ..Default::default()
        };
        before(&ctx, &mut raw);
        let mut targets = [Rect::NOTHING; 2];
        crate::ui::login::test_output(ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let r = ui.small_button("A");
                targets[0] = r.rect;
                if r.clicked() {
                    count += 1;
                }
                targets[1] = ui.checkbox(&mut checked, "B").rect;
            });
            after(ui.ctx());
        }));
        targets
    };
    pass(vec![]);
    for k in [0, 1, 0, 0] {
        let r = pass(vec![])[k];
        let pos = r.right_center() - egui::vec2(1., 0.);
        pass(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            let pos = if pressed { pos } else { pos + egui::vec2(6., 0.) };
            pass(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]);
        }
    }
    assert_eq!(count, 3);
    assert!(checked);
}
#[test]
fn vr_106_cross_viewport_requires_two_matching_private_pane_frames() {
    use crate::ui::widgets::elide_tests::Frames;
    let mut frames = Frames::new();
    let palette = crate::theme::Theme::default().palette();
    let to = uuid::Uuid::new_v4();
    let item = uuid::Uuid::new_v4();
    let pane = Rect::from_min_size(egui::pos2(40., 40.), egui::vec2(240., 160.));
    let mut pass = |recipient, release, permitted| {
        let old = clear_drop(&frames.ctx);
        route_drop(&frames.ctx, ViewportId::ROOT, pane.center(), vec![item], permitted, release, old);
        let mut result = None;
        frames.run(vec![], |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                if let Some(items) = conversation_drop(ui, pane, recipient, &palette) {
                    result = Some(items);
                }
            });
        });
        result
    };
    pass(None, false, true);
    assert!(pass(Some(to), false, true).is_none());
    assert!(pass(Some(uuid::Uuid::new_v4()), true, true).is_none());
    pass(Some(to), false, true);
    assert!(pass(None, true, true).is_none());
    pass(Some(to), false, true);
    assert!(pass(Some(to), true, false).is_none());
    pass(Some(to), false, true);
    assert_eq!(pass(Some(to), true, true), Some(vec![item]));
}
