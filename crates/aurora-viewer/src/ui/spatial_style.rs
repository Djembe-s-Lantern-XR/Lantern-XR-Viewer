//! Local paint only. The native controls still own focus, gestures, hit boxes,
//! custom icons and accessible names. No blur, animation or depth readback.
use crate::theme::Palette;
use egui::{Color32, Context, Id, Painter, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Finish {
    pub simple: bool,
    pub glow: f32,
    pub brightness: f32,
    pub hints: bool,
}
impl Default for Finish {
    fn default() -> Self {
        Self {
            simple: false,
            glow: 0.8,
            brightness: 1.,
            hints: false,
        }
    }
}
fn key(ctx: &Context) -> Id {
    Id::unique(("spatial finish", ctx.viewport_id()))
}
pub(crate) fn configure(ctx: &Context, finish: Option<Finish>) {
    let id = key(ctx);
    ctx.data_mut(|data| {
        if let Some(value) = finish {
            data.insert_temp(id, value);
        } else {
            data.remove::<Finish>(id)
        }
    });
}
pub(crate) fn current(ctx: &Context) -> Option<Finish> {
    let id = key(ctx);
    ctx.data(|d| d.get_temp(id))
}
pub(crate) fn surface(ui: &mut Ui, p: &Palette) {
    let Some(f) = current(ui.ctx()) else { return };
    if f.simple {
        return;
    }
    let visuals = ui.visuals_mut();
    visuals.panel_fill = p.panel;
    visuals.extreme_bg_color = p.field;
    visuals.selection.bg_fill = p.indigo;
    visuals.widgets.inactive.bg_fill = p.raised;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.5, p.violet_light);
    visuals.widgets.active.bg_fill = p.indigo;
    let radius = visuals.widgets.inactive.corner_radius;
    visuals.widgets.hovered.corner_radius = radius;
    visuals.widgets.active.corner_radius = radius;
}
fn rim(painter: &Painter, rect: Rect, r: u8, width: f32, color: Color32) {
    painter.rect_stroke(rect, r, Stroke::new(width, color), StrokeKind::Inside);
}
pub(crate) fn bezel(ui: &Ui, p: &Palette, rect: Rect, active: bool, alpha: f32) {
    let Some(f) = current(ui.ctx()) else { return };
    if f.simple || alpha <= 0. {
        return;
    }
    let painter = ui
        .ctx()
        .layer_painter(egui::LayerId::new(egui::Order::Foreground, key(ui.ctx()).with("bezel")));
    let light = if active { p.violet_light } else { p.muted_dim };
    let strength = f.glow.clamp(0., 1.) * alpha;
    let outer = ui.visuals().window_corner_radius.nw.saturating_mul(2);
    rim(&painter, rect, outer, 4., p.bar.gamma_multiply(alpha));
    rim(
        &painter,
        rect.shrink(1.),
        outer.saturating_sub(1),
        1.,
        p.ink.gamma_multiply(0.32 * alpha),
    );
    if strength > 0. {
        rim(
            &painter,
            rect.shrink(2.),
            outer.saturating_sub(2),
            5.,
            light.gamma_multiply(strength * 0.22),
        );
        rim(
            &painter,
            rect.shrink(3.),
            outer.saturating_sub(3),
            1.8,
            light.gamma_multiply(strength),
        );
    }
    if active {
        let at = rect.center_bottom() - vec2(0., 4.);
        painter.rect_filled(
            Rect::from_center_size(at, vec2(42., 3.)),
            super::widgets::TRACK_RADIUS,
            p.teal.gamma_multiply(alpha),
        );
    }
}
/// Interpolate tone along a rounded rim. All keys share the white atlas texel.
fn ramp(painter: &Painter, rect: Rect, radius: f32, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    let inner = rect.shrink(radius);
    let mut vertex = |at: egui::Pos2| {
        let y = ((at.y - rect.top()) / rect.height()).clamp(0., 1.);
        mesh.colored_vertex(at, top.lerp_to_gamma(bottom, y));
    };
    vertex(rect.center());
    for (corner, center) in [inner.right_bottom(), inner.left_bottom(), inner.left_top(), inner.right_top()]
        .iter()
        .enumerate()
    {
        for i in 0..=5 {
            let angle = std::f32::consts::FRAC_PI_2 * (corner as f32 + i as f32 / 5.);
            vertex(*center + egui::Vec2::angled(angle) * radius);
        }
    }
    for k in 1..=24 {
        mesh.add_triangle(0, k, 1 + k % 24);
    }
    painter.add(egui::Shape::mesh(mesh));
}
pub(crate) fn keycap(ui: &Ui, p: &Palette, rect: Rect, lit: bool, hovered: bool, down: bool) -> bool {
    let Some(f) = current(ui.ctx()) else { return false };
    if f.simple || rect.width() < 12. || rect.height() < 12. {
        return false;
    }
    let painter = ui.painter();
    let r = (rect.width().min(rect.height()) * 0.18).min(f32::from(ui.visuals().widgets.inactive.corner_radius.nw) * 2.);
    let depth = if down { 1. } else { (rect.height() * 0.067).clamp(2., 5.) };
    let face = Rect::from_min_max(rect.min + vec2(1., if down { 2. } else { 0. }), rect.max - vec2(1., depth));
    painter.rect_filled(rect, r, p.navy);
    let accent = if lit { p.violet } else { p.raised };
    let high = accent.lerp_to_gamma(p.ink, if lit { 0.25 } else { 0.12 });
    let low = if lit { p.indigo } else { p.panel };
    let b = f.brightness.clamp(0.4, 1.);
    ramp(
        painter,
        face,
        r.min(face.height() * 0.4),
        if down { low } else { high }.gamma_multiply(b),
        low.gamma_multiply(b),
    );
    let edge = if hovered {
        p.violet_light
    } else {
        p.ink.gamma_multiply(if lit { 0.65 } else { 0.28 })
    };
    if hovered && f.glow > 0. {
        rim(painter, rect, r as u8, 4., edge.gamma_multiply(0.35 * f.glow));
    }
    rim(painter, face, r as u8, if hovered { 2. } else { 1. }, edge);
    if lit {
        let at = pos2(face.center().x, face.bottom() - 3.);
        painter.rect_filled(
            Rect::from_center_size(at, vec2(face.width() * 0.27, 2.7)),
            super::widgets::TRACK_RADIUS,
            p.teal,
        );
    }
    true
}
