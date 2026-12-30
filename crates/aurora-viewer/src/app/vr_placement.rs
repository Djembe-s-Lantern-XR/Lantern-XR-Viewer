//! Panel coordinates are metres. Bounds and the pointer use head-space x/-z, y/-z.
use super::{Layout, MANAGER, MORE, Panels, State, WORKSPACE};
use aurora_render::VrWindowId;
use egui::{Pos2, Rect, pos2, vec2};
use glam::{Quat, Vec3};

pub(super) fn pose(layout: &Layout) -> (Vec3, Quat) {
    let [x, y] = layout.position;
    let distance = layout.geometry.distance + layout.placement.depth;
    (
        Vec3::new(x, y - layout.geometry.drop, -distance),
        Quat::from_euler(
            glam::EulerRot::YXZ,
            layout.placement.yaw,
            layout.placement.pitch,
            layout.placement.roll,
        ),
    )
}

fn projected((center, rotation): (Vec3, Quat), [width, height]: [f32; 2]) -> Option<Rect> {
    let mut bounds = Rect::NOTHING;
    for x in [-0.5, 0.5] {
        for y in [-0.5, 0.5] {
            let point = center + rotation * Vec3::new(x * width, y * height, 0.0);
            if point.z >= -0.05 || !point.is_finite() {
                return None;
            }
            bounds.extend_with(pos2(point.x / -point.z, point.y / -point.z));
        }
    }
    Some(bounds)
}

fn fits(bounds: Rect, view: Rect, occupied: &[Rect]) -> bool {
    view.contains_rect(bounds) && occupied.iter().all(|other| !bounds.expand(0.018).intersects(*other))
}

/// Return true when the only reachable option is an overlapping foreground panel.
fn land(layout: &mut Layout, view: Rect, occupied: &[Rect]) -> bool {
    if layout.placement.pinned {
        return false;
    }
    let initial = pose(layout);
    let bounds = projected(initial, layout.geometry.metres);
    if bounds.is_some_and(|rect| fits(rect, view, occupied)) && (initial.1 * Vec3::Z).dot(-initial.0) > 0.05 {
        return false;
    }
    let distance = -initial.0.z;
    // Try a modest increase in distance before overlapping other windows.
    // Never shrink or displace a neighbour to make space.
    for factor in [1.0, 1.15, 1.3, 1.5] {
        let distance = (distance * factor).min(4.0);
        let mut best = None;
        // Search symmetrically outward, preferring central, fully visible landings.
        // A small grid also handles yawed quads, whose width changes off axis.
        for row in -30..=30 {
            for col in -38..=38 {
                let aim = vec2(col as f32, row as f32) * 0.03;
                let center = Vec3::new(aim.x, aim.y, -1.0) * distance;
                if (initial.1 * Vec3::Z).dot(-center) <= 0.05 {
                    continue;
                }
                let Some(bounds) = projected((center, initial.1), layout.geometry.metres) else {
                    continue;
                };
                let cost = aim.length_sq();
                if fits(bounds, view, occupied) && best.is_none_or(|(previous, _)| cost < previous) {
                    best = Some((cost, aim));
                }
            }
        }
        if let Some((_, aim)) = best {
            layout.placement.depth = distance - layout.geometry.distance;
            layout.position = [aim.x * distance, aim.y * distance + layout.geometry.drop];
            return false;
        }
        if distance >= 4.0 {
            break;
        }
    }
    // Keep the title reachable even for an oversized or edge-on saved pose.
    layout.placement = Default::default();
    let [width, height] = layout.geometry.metres;
    let depth = distance.max(width / view.width()).max(height / view.height()).min(4.0);
    layout.placement.depth = depth - layout.geometry.distance;
    layout.position = [view.center().x * depth, view.center().y * depth + layout.geometry.drop];
    true
}

// Try a short diagonal first. Leave an exposed strip of each older
// title for a grip, and avoid the toolbar. Fall back to the full FOV search.
fn cascade(l: &mut Layout, view: Rect, occupied: &[Rect], toolbar: Option<Rect>, count: usize, step_cm: f32) -> bool {
    l.placement = Default::default();
    let [w, h] = l.geometry.metres;
    let base = l.geometry.distance.max(w / view.width()).max(h / view.height());
    for n in count.min(6)..=6 {
        let step = n as f32 * step_cm.clamp(3., 12.) * 0.01;
        let d = base + step;
        if d > 6. {
            break;
        }
        let center = Vec3::new(step, step, -d);
        let Some(rect) = projected((center, Quat::IDENTITY), [w, h]) else {
            continue;
        };
        if !view.contains_rect(rect) || toolbar.is_some_and(|t| t.expand(0.008).intersects(rect)) {
            continue;
        }
        if occupied.iter().any(|r| {
            let strip = Rect::from_min_max(pos2(r.left(), r.bottom() - 0.03), r.max);
            strip.intersects(rect) && rect.left() - strip.left() < 0.026 && strip.right() - rect.right() < 0.026
        }) {
            continue;
        }
        l.position = [step, step + l.geometry.drop];
        l.placement.depth = d - l.geometry.distance;
        return false;
    }
    l.position = [0., l.geometry.drop];
    land(l, view, occupied)
}

impl State {
    pub(super) fn raise(&mut self, id: VrWindowId) {
        self.stack.retain(|other| *other != id);
        self.stack.insert(0, id);
    }

    pub(super) fn place_hosts(&mut self, panels: &mut Panels) {
        let bounds = panels
            .iter()
            .find_map(|(_, mailbox)| mailbox.view_bounds())
            .unwrap_or_else(|| Rect::from_center_size(Pos2::ZERO, vec2(1.86, 1.68)));
        // Leave a binocular margin and stay within the physical mouse's aim range.
        let view = bounds.shrink(0.09).intersect(Rect::from_center_size(Pos2::ZERO, vec2(2.4, 1.86)));
        if view.width() < 0.3 || view.height() < 0.3 {
            return;
        }
        self.stack.retain(|id| panels.iter().any(|(other, _)| other == id));
        let mut occupied = Vec::new();
        let mut incoming = Vec::new();
        let mut toolbar = None;
        let mut count = 0;
        for (id, mailbox) in panels.iter() {
            let layout = &self.surfaces[id].layout;
            let new = !self.stack.contains(id);
            let restored = self.restored.remove(id);
            if matches!(*id, super::SIGNOUT | super::RESCUE) {
                continue;
            }
            if *id == super::POPUP || *id == super::KEYBOARD && self.keyboard.attached.is_some() {
                continue;
            }
            if *id != super::PROMPTS
                && (self.surfaces[id].arriving
                    || (*id != MANAGER && !layout.placement.pinned && ((new && !restored) || self.recover.contains(id))))
            {
                incoming.push(*id);
                continue;
            }
            let panel_pose = if layout.placement.pinned || self.surfaces[id].mount.size.is_some() {
                mailbox.view_pose().unwrap_or_else(|| pose(layout))
            } else {
                pose(layout)
            };
            if let Some(bounds) = projected(panel_pose, self.surfaces[id].hit_geometry().metres) {
                if *id == MANAGER {
                    toolbar = Some(bounds)
                } else if view.intersects(bounds) {
                    count += 1
                }
                occupied.push(bounds);
            }
            if new || self.recover.contains(id) {
                self.raise(*id);
            }
        }
        self.recover.clear();
        incoming.sort_by_key(|id| (*id != WORKSPACE, *id == MORE, *id));
        for id in incoming {
            let surface = self.surfaces.get_mut(&id).expect("registered panel");
            let layout = &mut surface.layout;
            let arrival = std::mem::take(&mut surface.arriving);
            let overlap = if arrival {
                cascade(
                    layout,
                    view,
                    &occupied,
                    toolbar,
                    count,
                    self.workspace.as_ref().map_or(5., |ws| ws.toolbar.step),
                )
            } else {
                land(layout, view, &occupied)
            };
            count += 1;
            surface.mailbox.set_position(layout.position);
            surface.mailbox.set_placement(layout.placement);
            if let Some(rect) = projected(pose(layout), layout.geometry.metres) {
                occupied.push(rect);
            }
            if arrival && self.workspace.as_ref().is_none_or(|ws| ws.toolbar.room) {
                super::spatial::toggle_pin(surface, self.spatial.head)
            }
            if overlap {
                self.foreground_notice = Some((id, std::time::Instant::now() + std::time::Duration::from_secs(5)));
            }
            self.raise(id);
        }
        // Keep the toolbar within a two-quad layer budget. Hit testing uses
        // exactly this order and OpenXR submits these quads back to front.
        if let Some(index) = self.stack.iter().position(|id| *id == MANAGER)
            && index > 1
        {
            self.stack.remove(index);
            self.stack.insert(1, MANAGER);
        }
        if self.stack.contains(&MANAGER) && self.surfaces[&MANAGER].mount.size.is_some() {
            // The near hand panel must remain above the workspace in both orders.
            self.raise(MANAGER);
        }
        if panels.iter().any(|(id, _)| *id == super::POPUP) {
            self.raise(super::POPUP);
        }
        for critical in [super::SIGNOUT, super::RESCUE] {
            if panels.iter().any(|(id, _)| *id == critical) {
                self.raise(critical);
            }
        }
        panels.sort_by_key(|(id, _)| self.stack.iter().position(|other| other == id).unwrap_or(usize::MAX));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::vr_chat::default_layout;

    #[test]
    fn vr_apps_room_landing_at_four_head_angles() {
        use aurora_render::SpatialPose;
        let view = Rect::from_center_size(Pos2::ZERO, vec2(1.62, 1.4));
        for (yaw, pitch) in [(1.3, 0.), (-1.3, 0.), (0., 0.9), (0., -0.9)] {
            let head = SpatialPose {
                position: Vec3::new(0.3, 1.4, -0.2),
                rotation: Quat::from_euler(glam::EulerRot::YXZ, yaw, pitch, 0.),
            };
            let mut l = default_layout(VrWindowId(17), [0.; 2]);
            assert!(!cascade(&mut l, view, &[], None, 0, 5.));
            let (position, rotation) = pose(&l);
            super::super::spatial::assign(&mut l, head.compose(SpatialPose { position, rotation }));
            let (position, rotation) = pose(&l);
            let p = head.inverse().compose(SpatialPose { position, rotation });
            let rect = projected((p.position, p.rotation), l.geometry.metres).unwrap();
            assert!(view.contains_rect(rect) && rect.center().distance(Pos2::ZERO) < 0.001);
        }
    }
    #[test]
    fn vr_domino_is_bounded_and_keeps_a_grip_strip() {
        let view = Rect::from_center_size(Pos2::ZERO, vec2(1.7, 1.6));
        let mut others = Vec::new();
        for n in 0..10 {
            let mut l = default_layout(VrWindowId(8), [0.; 2]);
            cascade(&mut l, view, &others, None, n, 5.);
            let p = pose(&l);
            if n < 2 {
                assert!((p.0.x - n as f32 * 0.05).abs() < 0.001)
            }
            let r = projected(p, l.geometry.metres).unwrap();
            assert!(view.contains_rect(r));
            others.push(r);
        }
    }
    #[test]
    fn vr_placement_consecutive_detaches_clear_workspace_and_toolbar() {
        for workspace in [false, true] {
            let view = Rect::from_center_size(Pos2::ZERO, vec2(1.68, 1.50));
            let mut occupied = vec![Rect::from_center_size(pos2(0.0, 0.25), vec2(0.6, 0.16))];
            if workspace {
                occupied.push(Rect::from_center_size(pos2(0.0, -0.27), vec2(1.07, 0.60)));
            }
            for id in [8, 9, 7] {
                let mut layout = default_layout(VrWindowId(id), [0.0; 2]);
                layout.position = [0.0, 0.32];
                assert!(!land(&mut layout, view, &occupied));
                let bounds = projected(pose(&layout), layout.geometry.metres).unwrap();
                assert!(fits(bounds, view, &occupied));
                occupied.push(bounds);
            }
        }
    }

    #[test]
    fn vr_placement_preserves_pins_and_accessible_poses_and_flags_full_views() {
        let view = Rect::from_center_size(Pos2::ZERO, vec2(1.8, 1.5));
        let mut layout = default_layout(VrWindowId(8), [0.0; 2]);
        layout.placement.yaw = 0.52;
        layout.placement.depth = 0.4;
        let saved = layout.position;
        assert!(!land(&mut layout, view, &[]));
        assert_eq!(layout.position, saved);
        layout.placement.pinned = true;
        assert!(!land(&mut layout, view, &[view]));
        assert_eq!(layout.position, saved);
        layout.placement.pinned = false;
        layout.position = [3.0, 2.0];
        assert!(!land(&mut layout, view, &[]));
        assert!(view.contains_rect(projected(pose(&layout), layout.geometry.metres).unwrap()));
        assert!(land(&mut layout, view, &[view]));
        assert!(view.contains_rect(projected(pose(&layout), layout.geometry.metres).unwrap()));
    }
}
