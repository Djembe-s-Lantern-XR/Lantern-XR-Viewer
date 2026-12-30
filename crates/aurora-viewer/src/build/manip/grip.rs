//! Controller input is a constraint on the native drag, never a separate edit transaction.
use super::*;
use glam::{Mat4, Vec2};

#[derive(Clone, Debug)]
pub(super) struct Carry {
    pub(super) direct: bool,
    pub(super) lock_z: bool,
    start: Vec3,
    forward: Vec3,
    world_from_room: Mat4,
    time: Instant,
    depth: f32,
    turn: f32,
    ring_base: Option<Quat>,
    span: Option<(f32, Vec3)>,
}

pub(crate) struct Sample {
    pub live: Vec3,
    pub room: Vec3,
    pub other: Option<Vec3>,
    pub second_down: bool,
    pub ray_room: (Vec3, Vec3),
    pub rate: Vec2,
    pub time: Instant,
}

impl Drag {
    pub(super) fn same_objects(&self, world: &World) -> bool {
        self.movers.iter().all(|m| {
            world.objects.get(m.idx).is_some_and(|o| {
                o.key == m.key
                    && o.full_id == m.id
                    && world
                        .objects
                        .parent_of(o)
                        .filter(|&p| world.objects.get(p).is_some_and(|o| !o.is_avatar()))
                        == m.parent_idx
            }) && m.children.iter().all(|c| {
                world
                    .objects
                    .get(c.idx)
                    .is_some_and(|o| o.full_id == c.id && world.objects.parent_of(o) == Some(m.idx))
            })
        })
    }

    pub(crate) fn accepts(&self, world: &World, sel: &[ObjKey], linked: bool, mode: EditMode) -> bool {
        self.linked == linked
            && self.mode == mode
            && sel.len() == self.movers.len()
            && self.same_objects(world)
            && self
                .movers
                .iter()
                .zip(sel)
                .all(|(m, key)| m.key == *key && super::super::can_transform(world, m.idx, linked, mode))
    }

    pub(crate) fn carry(&mut self, start: Vec3, world_from_room: Mat4, ray: (Vec3, Vec3), time: Instant, lock: bool) {
        self.xr = Some(ray);
        self.grip = Some(Carry {
            direct: self.mode == EditMode::Move,
            lock_z: lock && self.mode == EditMode::Move && self.part == Part::Free,
            start,
            forward: ray.1,
            world_from_room,
            time,
            depth: 0.,
            turn: 0.,
            ring_base: None,
            span: None,
        });
    }

    pub(crate) fn release_safe(&self, sample: &Sample) -> bool {
        self.grip.as_ref().is_some_and(|g| {
            sample.live.is_finite()
                && sample.room.is_finite()
                && sample.time >= g.time
                && sample.time.duration_since(g.time) <= Duration::from_millis(200)
                && (g.span.is_none() || sample.other.is_some_and(|p| p.is_finite()))
        })
    }

    pub(crate) fn advance(&mut self, sample: Sample, s: &BuildSettings) -> bool {
        let Some(g) = &mut self.grip else { return false };
        let Sample {
            live,
            room,
            other,
            second_down,
            ray_room,
            rate,
            time,
        } = sample;
        if !live.is_finite() || !room.is_finite() || !rate.is_finite() || time < g.time {
            return false;
        }
        let dt = time.duration_since(g.time).as_secs_f32();
        if dt > 0.2 {
            return false;
        }
        g.time = time;
        let step = rate * dt.min(0.05);
        // Only Move follows avatar travel. Rotation and size use a frozen room transform
        // so navigating cannot unintentionally change angle, size or the anchor.
        if self.mode != EditMode::Move {
            let Some(dir) = g.world_from_room.transform_vector3(ray_room.1).try_normalize() else {
                return false;
            };
            let origin = g.world_from_room.transform_point3(ray_room.0);
            if !origin.is_finite() {
                return false;
            }
            self.xr = Some((origin, dir));
        }
        let grid = s.grid_resolution.max(0.001) / s.max_subdivision();
        let snap = |x| if s.snap { round_to(x, grid) } else { x };
        match self.mode {
            EditMode::Move => {
                g.depth += step.y;
                let travel = live - g.start;
                let mut delta = match self.part {
                    Part::Arrow(_) => self.axis * snap(travel.dot(self.axis) + g.depth),
                    Part::Plane(i) => {
                        let mut local = self.grid.rotation.inverse() * (travel + g.forward * g.depth);
                        local[i] = 0.;
                        self.grid.rotation * local.map(snap)
                    }
                    Part::Free => {
                        g.turn -= step.x;
                        self.rotation = Quat::from_rotation_z(g.turn);
                        let mut free = travel + g.forward * g.depth;
                        if g.lock_z {
                            free.z = 0.;
                        }
                        free
                    }
                    _ => return false,
                };
                if let Some(limit) = s.drag_limit() {
                    delta = delta.clamp_length_max(limit);
                }
                if !delta.is_finite() {
                    return false;
                }
                self.delta = delta;
                self.started |= delta.length() > 0.003 || g.turn.abs() > 0.001;
            }
            EditMode::Rotate => {
                if step.x != 0. {
                    // Once the stick takes over, the ray must not re-apply the same turn.
                    let base = *g.ring_base.get_or_insert(self.rotation);
                    g.direct = true;
                    g.turn -= step.x;
                    let angle = if s.snap {
                        round_to(g.turn, s.rotation_step.max(0.01).to_radians())
                    } else {
                        g.turn
                    };
                    let axis = match self.part {
                        Part::Ring(_) => self.axis,
                        Part::Roll => self.camera.at,
                        _ => Vec3::Z,
                    };
                    self.rotation = (Quat::from_axis_angle(axis, angle) * base).normalize();
                    self.started |= angle.abs() > 0.001;
                }
            }
            EditMode::Stretch => {
                if g.span.is_some() && other.is_none() {
                    return false;
                }
                if !second_down {
                    g.span = None;
                    return true;
                }
                let Some(other) = other.filter(|p| p.is_finite()) else {
                    return false;
                };
                let separation = g.world_from_room.transform_vector3(other - room);
                let span = match self.part {
                    Part::Face(i, _) => separation.dot(self.bounds.rotation * unit(i)).abs(),
                    Part::Corner(_) => separation.length(),
                    _ => return false,
                };
                if !span.is_finite() {
                    return false;
                }
                g.direct = true;
                let Some((start, base)) = g.span else {
                    if span >= 0.03 {
                        g.span = Some((span, self.factor));
                    }
                    return true;
                };
                if (span - start).abs() < 0.002 && self.factor == base {
                    return true;
                }
                if let Part::Face(i, _) = self.part {
                    let size = 2. * self.bounds.half[i];
                    if size <= 0.0001 {
                        return false;
                    }
                    self.factor[i] = self.limits.clamp(size * base[i] + snap(span - start)) / size;
                } else {
                    let mut lo = 0.0_f32;
                    let mut hi = f32::MAX;
                    for m in &self.movers {
                        for scale in std::iter::once(m.scale).chain(m.children.iter().filter(|_| !self.linked).map(|c| c.scale)) {
                            lo = lo.max(self.limits.min / scale.min_element().max(1e-6));
                            hi = hi.min(self.limits.max / scale.max_element().max(1e-6));
                        }
                    }
                    if lo > hi {
                        return false;
                    }
                    self.factor = Vec3::splat((base.x * (1. + snap(span - start) / start)).clamp(lo, hi));
                }
                self.started |= self.factor != base;
            }
            _ => return false,
        }
        self.factor.is_finite() && self.rotation.is_finite() && self.rotation.is_normalized()
    }

    pub(crate) fn direct_grip(&self) -> bool {
        self.grip.as_ref().is_some_and(|g| g.direct)
    }
}
