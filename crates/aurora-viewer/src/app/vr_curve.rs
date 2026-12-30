//! A cylindrical presentation of the same immediate-mode workspace. The
//! OpenXR layer and all hits refer to the original surface's midpoint.
use super::{State, Surface, Visibility, WORKSPACE, spatial};
use aurora_i18n::tr;
use glam::{Quat, Vec3};

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Interface {
    pub curved: bool,
    angle: f32,
    metres: [f32; 2],
    distance: f32,
    resolution: [u32; 2],
    opacity: f32,
}
impl Default for Interface {
    fn default() -> Self {
        Self {
            curved: false,
            angle: 75.,
            metres: [1.7, 0.95],
            distance: 1.4,
            resolution: [1920, 1080],
            opacity: 1.,
        }
    }
}
impl Interface {
    fn arc(self) -> f32 {
        if self.curved {
            self.angle.clamp(10., 145.).to_radians()
        } else {
            0.
        }
    }
    pub(super) fn ui(&mut self, ui: &mut egui::Ui) {
        ui.selectable_value(&mut self.curved, false, tr!("ui-xr-spatial-choice"));
        ui.selectable_value(&mut self.curved, true, tr!("ui-xr-cylinder-choice"));
        if self.curved {
            ui.add(
                egui::Slider::new(&mut self.angle, 10.0..=145.)
                    .suffix("°")
                    .text(tr!("ui-xr-curvature")),
            );
            ui.add(
                egui::Slider::new(&mut self.metres[0], 0.6..=3.0)
                    .suffix(" m")
                    .text(tr!("ui-xr-arc-width")),
            );
            ui.add(
                egui::Slider::new(&mut self.metres[1], 0.35..=1.8)
                    .suffix(" m")
                    .text(tr!("ui-xr-arc-height")),
            );
            ui.add(
                egui::Slider::new(&mut self.distance, 0.7..=3.)
                    .suffix(" m")
                    .text(tr!("ui-xr-arc-distance")),
            );
            ui.add(egui::Slider::new(&mut self.opacity, 0.3..=1.).text(tr!("ui-xr-opacity")));
            ui.horizontal_wrapped(|ui| {
                for res in [[1280, 800], [1440, 900], [1920, 1080], [2048, 1280]] {
                    ui.selectable_value(&mut self.resolution, res, format!("{} × {}", res[0], res[1]));
                }
            });
            ui.label(tr!("ui-xr-arc-help"));
        }
    }
}

impl State {
    pub(super) fn native_destination(&self, id: super::VrWindowId) -> super::VrWindowId {
        if self.surfaces.get(&id).is_some_and(|s| !s.layout.detached) {
            WORKSPACE
        } else {
            id
        }
    }
    pub(super) fn host_presentation(&mut self, id: super::VrWindowId) {
        if let (Some(ws), Some(s)) = (&self.workspace, self.surfaces.get_mut(&id)) {
            s.layout.detached = separate(&ws.toolbar, id, &s.layout);
        }
    }
    pub(super) fn arc_settings(&mut self, old: Interface, toolbar: &mut super::vr_workspace_file::Toolbar) {
        let next = toolbar.interface;
        if old.curved != next.curved {
            for (&id, s) in &mut self.surfaces {
                if super::native_host(id) {
                    s.layout.detached = separate(toolbar, id, &s.layout);
                    s.last_shapes = None;
                    s.next = None;
                }
            }
        }
        if let Some(s) = self.surfaces.get_mut(&WORKSPACE) {
            let pixels = s.layout.geometry.pixels;
            size(&mut s.layout, old, toolbar);
            if pixels != s.layout.geometry.pixels {
                let m = aurora_render::VrPanelMailbox::with_geometry(s.layout.geometry.clone());
                m.enable_alpha();
                m.set_pin_origin(s.mailbox.pin_origin());
                s.mailbox = std::sync::Arc::new(m);
            }
            s.mailbox.set_arc(next.arc());
            s.content_alpha = if next.curved { next.opacity.clamp(0.3, 1.) } else { 1. };
            spatial::apply(s);
            s.last_shapes = None;
            s.next = None;
        } else if let Some(l) = self.layouts.get_mut(&WORKSPACE) {
            size(l, old, toolbar);
            if let Some(ws) = &mut self.workspace {
                ws.last_used.insert(WORKSPACE.0, (&*l).into());
            }
        }
    }
    pub(super) fn update_arc(&mut self, first: bool) {
        let opt = self.workspace.as_ref().map(|ws| ws.toolbar.interface).unwrap_or_default();
        if first && opt.curved {
            if let Some(mut t) = self
                .workspace
                .as_ref()
                .filter(|w| w.toolbar.spatial_size.is_none())
                .map(|w| w.toolbar.clone())
            {
                self.arc_settings(Default::default(), &mut t);
                if let Some(w) = &mut self.workspace {
                    w.toolbar.spatial_size = t.spatial_size;
                }
            }
            if let Some(s) = self.surfaces.get_mut(&WORKSPACE) {
                s.layout.visibility = Visibility::Visible;
            }
        }
        if let Some(s) = self.surfaces.get_mut(&WORKSPACE) {
            s.mailbox.set_arc(opt.arc());
            s.content_alpha = if opt.curved { opt.opacity.clamp(0.3, 1.) } else { 1. };
        }
    }
}
fn separate(toolbar: &super::vr_workspace_file::Toolbar, id: super::VrWindowId, l: &super::Layout) -> bool {
    !toolbar.interface.curved
        || id == super::VrWindowId(6)
        || toolbar
            .curved_hosts
            .get(&id.0)
            .copied()
            .unwrap_or(l.placement.pinned || l.world.is_some())
}
fn size(l: &mut super::Layout, old: Interface, toolbar: &mut super::vr_workspace_file::Toolbar) {
    let next = toolbar.interface;
    if next.curved {
        if !old.curved {
            toolbar.spatial_size = Some((&*l).into());
            l.visibility = Visibility::Visible;
        }
        if !old.curved || next.metres != old.metres {
            l.geometry.metres = [next.metres[0].clamp(0.6, 3.), next.metres[1].clamp(0.35, 1.8)];
        }
        if (!old.curved || next.distance != old.distance) && !l.placement.pinned && l.world.is_none() {
            l.placement.depth = next.distance.clamp(0.7, 3.) - l.geometry.distance;
        }
        if !old.curved || next.resolution != old.resolution {
            l.geometry.pixels = [next.resolution[0].clamp(512, 2048), next.resolution[1].clamp(256, 1536)];
            l.logical = None;
        }
    } else if old.curved
        && let Some(flat) = toolbar.spatial_size.take()
    {
        let original = flat.restore();
        l.geometry = original.geometry;
        l.logical = original.logical;
        if !l.placement.pinned && l.world.is_none() && !original.placement.pinned {
            l.placement.depth = original.placement.depth;
        }
        l.visibility = original.visibility;
    }
}
#[test]
fn vr108_switches_workspace_without_duplicating_hosts_or_losing_flat_geometry() {
    use super::{VrWindowId, default_layout, vr_workspace_file::Toolbar};
    let mut flat = default_layout(WORKSPACE, [0.; 2]);
    flat.geometry.metres = [1.23, 0.85];
    let mut t = Toolbar::default();
    let id = VrWindowId(8);
    assert!(separate(&t, id, &flat));
    t.interface.curved = true;
    size(&mut flat, Interface::default(), &mut t);
    assert!(!separate(&t, id, &flat));
    t.curved_hosts.insert(id.0, true);
    let mut t: Toolbar = serde_json::from_slice(&serde_json::to_vec(&t).unwrap()).unwrap();
    assert!(separate(&t, id, &flat));
    let prior = t.interface;
    t.interface.curved = false;
    size(&mut flat, prior, &mut t);
    assert_eq!(flat.geometry.metres, [1.23, 0.85]);
    assert!(t.spatial_size.is_none());
}
/// Cylinder centred on local +Z, with an inward-facing visible arc.
fn intersect(o: Vec3, d: Vec3, [w, h]: [f32; 2], angle: f32) -> Option<(egui::Pos2, f32)> {
    let r = w / angle;
    let a = d.x * d.x + d.z * d.z;
    if a < 1e-9 || !r.is_finite() || r <= 0. {
        return None;
    }
    let z = o.z - r;
    let b = d.x * o.x + d.z * z;
    let c = o.x * o.x + z * z - r * r;
    let t = ((b * b - a * c).sqrt() - b) / a;
    if !(t > 0. && t.is_finite()) {
        return None;
    }
    let p = o + t * d;
    let u = 0.5 + p.x.atan2(r - p.z) / angle;
    let v = 0.5 - p.y / h;
    if !(-0.00001..=1.00001).contains(&u) || !(-0.00001..=1.00001).contains(&v) {
        return None;
    }
    Some((egui::pos2(u.clamp(0., 1.), v.clamp(0., 1.)), t))
}
pub(super) fn local(u: f32, v: f32, [w, h]: [f32; 2], angle: f32) -> Vec3 {
    if angle < 0.01 {
        return Vec3::new((u - 0.5) * w, (0.5 - v) * h, 0.);
    }
    let r = w / angle;
    let a = (u - 0.5) * angle;
    Vec3::new(r * a.sin(), (0.5 - v) * h, r * (1. - a.cos()))
}
impl Surface {
    pub(super) fn curved_hit(&self, o: Vec3, d: Vec3, center: Vec3, q: Quat) -> Option<(egui::Pos2, f32)> {
        let g = self.hit_geometry();
        let (uv, t) = intersect(q.inverse() * (o - center), q.inverse() * d, g.metres, self.mailbox.visible_arc())?;
        let rect = g.rect();
        Some((egui::pos2(uv.x * rect.width(), uv.y * rect.height()), t))
    }
    pub(super) fn hit_point(&self, o: Vec3, d: Vec3, center: Vec3, q: Quat) -> Option<egui::Pos2> {
        if self.mailbox.visible_arc() >= 0.01 {
            self.curved_hit(o, d, center, q).map(|v| v.0)
        } else {
            super::panel_hit(o, d, center, q, &self.hit_geometry())
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vr108_workspace_edges_and_drag_points_round_trip() {
        let size = [1.85, 1.02];
        for degrees in [10_f32, 45., 75., 120., 145.] {
            let angle = degrees.to_radians();
            for u in [0., 0.1, 0.5, 0.95, 1.] {
                for v in [0., 0.5, 1.] {
                    let p = local(u, v, size, angle);
                    let o = Vec3::new(-0.12, 0.13, 1.32);
                    let (uv, t) = intersect(o, p - o, size, angle).unwrap();
                    assert!(uv.distance(egui::pos2(u, v)) < 0.0001 && (t - 1.).abs() < 0.0001);
                }
            }
            assert!(intersect(Vec3::Z, Vec3::Y, size, angle).is_none());
            assert!(intersect(Vec3::Z, Vec3::Z, size, angle).is_none());
        }
        assert_eq!(Interface::default().arc(), 0.);
    }
}
