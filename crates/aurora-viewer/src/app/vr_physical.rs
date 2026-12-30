//! Physical positions are metres in the runtime base. A desk uses +X right,
//! +Y toward the back and +Z up. No simulator, rig or avatar transform enters here.
#[path = "vr_edit.rs"]
mod edit;
use super::{MANAGER, State, VrWindowId, Window, spatial};
use aurora_i18n::tr;
use aurora_render::{
    SpatialFrame, SpatialPose as Pose,
    vr_portal::{self, Tracking},
};
use glam::{Mat3, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::atomic::Ordering::Relaxed};

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
struct Transform([f32; 3], [f32; 4]);
impl From<Pose> for Transform {
    fn from(p: Pose) -> Self {
        Self(p.position.to_array(), p.rotation.to_array())
    }
}
impl Transform {
    fn pose(self) -> Pose {
        Pose {
            position: self.0.into(),
            rotation: Quat::from_array(self.1).normalize(),
        }
    }
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Desk {
    base: Transform,
    points: [[f32; 3]; 3],
    stage: bool,
    width: f32,
    depth: f32,
    #[serde(default)]
    uncertain: bool,
    // A room frame uses the same +Z-up coordinates as saved portals, but
    // does not constitute a measurement or permit equipment bindings.
    #[serde(default)]
    room_only: bool,
}
fn calibrate(points: [Vec3; 3], stage: bool) -> Option<Desk> {
    let [a, b, c] = points;
    let x = (b - a).try_normalize()?;
    let up = x.cross(c - a).try_normalize()?;
    let y = up.cross(x);
    let width = b.distance(a);
    let depth = (c - a).dot(y);
    if !points.iter().all(|v| v.is_finite())
        || !(0.2..=4.).contains(&width)
        || !(0.12..=2.5).contains(&depth)
        || (c - a).dot(x).abs() > 0.35 * depth
        || up.y < 0.83
        || x.y.abs() > 0.25
    {
        return None;
    }
    Some(Desk {
        base: Pose {
            position: a,
            rotation: Quat::from_mat3(&Mat3::from_cols(x, y, up)),
        }
        .into(),
        points: points.map(|v| v.to_array()),
        stage,
        width,
        depth,
        uncertain: false,
        room_only: false,
    })
}
impl Desk {
    fn rebase(&mut self, delta: Pose) {
        self.base = delta.compose(self.base.pose()).into();
        for p in &mut self.points {
            *p = (delta.position + delta.rotation * Vec3::from(*p)).to_array()
        }
    }
}
fn stable(v: &[Vec3]) -> Option<Vec3> {
    let mean = v.iter().sum::<Vec3>() / v.len().max(1) as f32;
    (v.len() >= 8 && v.iter().all(|p| p.distance(mean) < 0.012)).then_some(mean)
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Portal {
    #[serde(default)]
    family: Option<uuid::Uuid>,
    #[serde(default)]
    shared: bool,
    #[serde(default = "uuid::Uuid::new_v4")]
    uid: uuid::Uuid,
    name: String,
    plane: Transform,
    points: Vec<[f32; 2]>,
    visible: bool,
    locked: bool,
    gaze: bool,
    border: bool,
    feather: f32,
    #[serde(default)]
    nearby: bool,
    #[serde(default)]
    fade: bool,
    #[serde(default = "range_default")]
    range: f32,
    #[serde(default)]
    inset: f32,
    #[serde(default)]
    primitive: Option<usize>,
}
impl Portal {
    fn scale(&mut self, k: f32) {
        if self.points.iter().all(|p| Vec2::from(*p).length() * k < 4.) && self.points.iter().any(|p| Vec2::from(*p).length() * k > 0.012) {
            for p in &mut self.points {
                *p = (Vec2::from(*p) * k).to_array()
            }
        }
    }
}
#[derive(Default, Clone, Serialize, Deserialize, PartialEq)]
struct Profile {
    #[serde(default)]
    uid: uuid::Uuid,
    name: String,
    desk: Option<Desk>,
    previous: Option<Desk>,
    windows: BTreeMap<u64, Transform>,
    portals: Vec<Portal>,
    #[serde(default)]
    prefs: Drawing,
}
use library::File;
fn range_default() -> f32 {
    1.5
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Drawing {
    mode: u8,
    shape: usize,
    tilt: f32,
    height: f32,
    depth: f32,
    feet: bool,
    laser_m: f32,
}
#[derive(Clone, Default, PartialEq, Copy)]
enum Tool {
    #[default]
    Idle,
    Calibrate,
    Draw,
    Adjust,
    Align,
    Points,
}
#[derive(Clone, Default)]
pub(super) struct Physical {
    file: File,
    pub(super) tracking: Tracking,
    room: Option<Pose>,
    local_ok: bool,
    draft_room: Option<Desk>,
    guide_hover: Option<usize>,
    guide_held: bool,
    manage_open: bool,
    preset_name: String,
    pub(super) tracked: [bool; 2],
    selected: usize,
    shape: usize,
    plane_depth: f32,
    tilt: f32,
    height: f32,
    laser: bool,
    patch: bool,
    tool: Tool,
    points: Vec<Vec3>,
    samples: Vec<Vec3>,
    preview: Option<Desk>,
    invalid: bool,
    waiting: bool,
    prev: [bool; 4],
    drag: Option<(Pose, Option<f32>)>,
    original: Option<Portal>,
    recover: bool,
    delete: bool,
    delete_profile: bool,
    save: bool,
    refresh: bool,
    published: bool,
    written: BTreeMap<u64, Transform>,
    last_save: Option<std::time::Instant>,
    gaze: Vec<bool>,
    failed: bool,
    draft: Option<[u8; 3]>,
    depth_laser: bool,
    laser_m: f32,
    resume: bool,
    full_tilt: bool,
    anchors: usize,
    aligning: Option<(Pose, Desk)>,
    last_sample: Option<std::time::Instant>,
    inside: Vec<bool>,
    coverage: Vec<u8>,
    heights: Vec<f32>,
    warning: bool,
    target: Option<(usize, bool)>,
    moving: Option<usize>,
    undo: Vec<Portal>,
    redo: Vec<Portal>,
    guide: Option<(String, std::sync::Arc<aurora_render::VrPanelMailbox>)>,
    linked: Vec<(Pose, [f32; 2])>,
    convert: bool,
    rejected: bool,
    library: library::Library,
}
impl Physical {
    pub(super) fn load() -> Self {
        let file = File::read();
        let mut s = Self {
            rejected: file.is_none(),
            file: file.unwrap_or_default(),
            ..Default::default()
        };
        s.reset();
        if !s.rejected {
            s.changed();
            s.flush(true);
        }
        s
    }
    fn changed(&mut self) {
        if self.file.current().uid.is_nil() {
            self.file.active().uid = uuid::Uuid::new_v4();
        }
        self.save = true;
        self.refresh = true
    }
    pub(super) fn flush(&mut self, force: bool) {
        if self.rejected
            || self.tool != Tool::Idle
            || !self.save
            || (!force && self.last_save.is_some_and(|t| t.elapsed().as_millis() < 700))
        {
            return;
        }
        self.last_save = Some(std::time::Instant::now());
        self.failed = serde_json::to_vec_pretty(&self.file)
            .ok()
            .is_none_or(|bytes| crate::atomic_file::write(&File::path(), &bytes).is_err());
        self.save = self.failed;
        if self.failed {
            log::warn!("XR physical save failed")
        }
    }
    fn base(&self) -> Option<Pose> {
        let d = self.draft_room.as_ref().or(self.file.current().desk.as_ref())?;
        (self.tracking.head.is_some() && d.stage == self.tracking.stage && !d.uncertain && (d.stage || self.local_ok))
            .then(|| d.base.pose())
    }
    pub(super) fn can_bind(&self) -> bool {
        self.room_desk().is_some()
    }
    fn room_desk(&self) -> Option<Pose> {
        if self.file.current().desk.as_ref()?.room_only {
            return None;
        }
        Some(self.room?.compose(self.base()?))
    }
    pub(super) fn bound(&self, id: VrWindowId) -> bool {
        self.file.current().windows.contains_key(&id.0)
    }
    fn reset(&mut self) {
        self.library = Default::default();
        let d = &self.file.current().prefs;
        self.shape = d.shape.min(4);
        self.laser = d.mode == 1;
        self.depth_laser = d.mode == 2;
        self.laser_m = if d.laser_m > 0. { d.laser_m.clamp(0.1, 4.) } else { 0.8 };
        self.tilt = d.tilt;
        self.height = d.height;
        self.plane_depth = d.depth;
        self.inside.clear();
        self.resume = false;
        self.convert = false;
        self.written.clear();
        self.preview = None;
        self.refresh = true;
        self.points.clear();
        self.invalid = false;
        self.delete = false;
        self.delete_profile = false;
        self.selected = 0;
    }
    fn track(&mut self, frame: &SpatialFrame) {
        let t = frame.tracking;
        let old = self.tracking;
        let new = t.epoch != old.epoch;
        if t.epoch < old.epoch || (t.epoch == old.epoch && t.revision < old.revision) {
            return;
        }
        if new || frame.rebased || t.stage != old.stage {
            self.written.clear();
            self.refresh = true
        }
        if new || t.stage != old.stage {
            self.abort();
            self.local_ok = false;
            self.preview = None;
        }
        if t.revision != if new { 0 } else { old.revision } {
            let delta = if new {
                t.correction
            } else {
                t.correction.compose(old.correction.inverse())
            };
            {
                let profile = self.file.active();
                for desk in [&mut profile.desk, &mut profile.previous]
                    .into_iter()
                    .flatten()
                    .filter(|d| d.stage == t.stage)
                {
                    if t.lost != if new { 0 } else { old.lost } {
                        desk.uncertain = true
                    } else if !desk.uncertain {
                        desk.rebase(delta)
                    }
                }
            }
            self.abort();
            self.preview = None;
            self.written.clear();
            self.changed();
        }
        self.tracking = t;
        self.tracked = frame.hands.map(|h| h.grip.is_some());
        let room = t.head.map(|head| frame.head.compose(head.inverse()));
        // A LOCAL recenter can move the room-to-local mapping without changing
        // STAGE. Invalidate cached desk children, never change STAGE geometry.
        if let (Some(prior), Some(next)) = (self.room, room)
            && (prior.position.distance(next.position) > 0.02 || prior.rotation.dot(next.rotation).abs() < 0.9999)
        {
            self.written.clear();
            self.refresh = true;
        }
        self.room = room;
        if t.head.is_none() {
            self.preview = None;
            self.written.clear();
            self.abort();
        }
        if t.head.is_some() != old.head.is_some() || t.revision != old.revision || new || t.stage != old.stage {
            self.inside.clear();
            self.gaze.clear();
            self.written.clear();
            super::click::trace(|| {
                format!(
                    "space stage={} revision={} tracking={} saved={} resolved={}",
                    t.stage,
                    t.revision,
                    t.head.is_some(),
                    self.file.current().portals.len(),
                    self.base().is_some()
                )
            });
            self.refresh = true;
        }
    }
    fn begin(&mut self, tool: Tool) {
        self.tool = tool;
        self.points.clear();
        self.samples.clear();
        self.invalid = false;
        self.preview = None;
        self.patch = false;
        self.waiting = true;
        self.drag = None;
        self.refresh = true;
        self.aligning = None;
        self.moving = None;
        self.target = None;
        self.heights.clear();
        self.warning = false;
        self.last_sample = None;
        self.undo.clear();
        self.redo.clear();
        self.guide = None;
        self.guide_hover = None;
        self.guide_held = false;
        if tool == Tool::Align {
            self.preview = self.file.current().desk.clone();
        }
        self.original = matches!(tool, Tool::Adjust | Tool::Points).then(|| self.file.current().portals[self.selected].clone());
    }
    fn commit_portal(&mut self) {
        self.original = None;
    }
    fn abort(&mut self) {
        if let Some(original) = self.original.take()
            && let Some(p) = self.file.active().portals.get_mut(self.selected)
        {
            *p = original
        }
        if self.preview.is_none() {
            self.resume = false;
        }
        self.guide = None;
        self.guide_held = false;
        self.guide_hover = None;
        self.draft_room = None;
        self.aligning = None;
        self.tool = Tool::Idle;
        self.drag = None;
        self.patch = false;
        self.points.clear();
        self.refresh = true;
        self.samples.clear();
    }
    fn plane(&self) -> Pose {
        Pose {
            position: Vec3::Z * self.height + Vec3::Y * self.plane_depth,
            rotation: Quat::from_rotation_x(self.tilt.to_radians()),
        }
    }
    fn sample(&mut self, frame: &SpatialFrame, controls: &spatial::Config) {
        let i = self.file.hand;
        let h = frame.hands[i];
        let dt = self
            .last_sample
            .replace(frame.sampled)
            .map_or(0., |t| frame.sampled.saturating_duration_since(t).as_secs_f32().min(0.05));
        let Some(head) = self.tracking.head else { return };
        let Some(hand) = h.grip.map(|p| head.compose(p)) else {
            self.samples.clear();
            self.waiting = true;
            self.drag = None;
            self.aligning = None;
            self.moving = None;
            if self.depth_laser && self.tool == Tool::Draw {
                self.abort();
            }
            return;
        };
        let now = [
            h.trigger > if self.prev[0] { 0.35 } else { 0.72 },
            frame.hands[1].primary,
            frame.hands[1].secondary,
            h.squeeze > 0.55,
        ];
        let edge = std::array::from_fn::<_, 4, _>(|k| now[k] && !self.prev[k]);
        self.prev = now;
        if self.waiting {
            self.waiting = now.iter().any(|d| *d);
            return;
        }
        // Aim and guide are both head-relative. Keep trigger ownership
        // until release even if the ray leaves a button during the press.
        self.guide_hover = h.aim.and_then(Self::strip_hit);
        if self.guide_held {
            self.guide_held = now[0];
            return;
        }
        if let Some(button) = self.guide_hover
            && edge[0]
            && self.guide.as_ref().is_some_and(|(_, m)| m.ready())
        {
            self.guide_held = true;
            self.strip_action(button);
            return;
        }
        if self.tool == Tool::Align {
            self.move_desk(hand, now, edge, h.stick, dt);
            return;
        }
        if self.tool == Tool::Points {
            self.edit_marker(hand, h, now, edge);
            return;
        }
        if edge[1] && self.tool != Tool::Adjust {
            self.heights.pop();
            self.warning = false;
            self.points.pop();
            self.invalid = false;
        }
        let tip = hand.position + hand.rotation * Vec3::from(self.file.tip);
        let target = if self.tool != Tool::Draw {
            Some(tip)
        } else {
            let Some(base) = self.base() else {
                self.abort();
                return;
            };
            let plane = base.compose(self.plane());
            if self.depth_laser {
                if h.stick.y.abs() > 0.22 {
                    self.laser_m = (self.laser_m + dt * h.stick.y.powi(3) * 0.8).clamp(0.10, 4.);
                }
                h.aim.map(|p| {
                    let ray = head.compose(p);
                    ray.position + ray.rotation * Vec3::NEG_Z * self.laser_m
                })
            } else if self.laser {
                h.aim.and_then(|p| intersect(plane, head.compose(p)))
            } else {
                Some(tip)
            }
        };
        let Some(target) = target else {
            self.samples.clear();
            return;
        };
        self.samples.push(target);
        if self.samples.len() > 10 {
            self.samples.remove(0);
        }
        if self.tool == Tool::Calibrate {
            if edge[2] {
                self.abort();
                return;
            }
            if edge[0] {
                if let Some(p) = stable(&self.samples) {
                    self.points.push(p);
                    self.invalid = false;
                    vr_portal::HAPTIC.store(i + 1, Relaxed);
                    self.samples.clear();
                    if self.anchors > 0 && self.points.len() == self.anchors {
                        if let Some(d) = self.realign() {
                            self.begin(Tool::Align);
                            self.preview = Some(d);
                        } else {
                            self.invalid = true;
                            self.points.pop();
                        }
                    } else if self.anchors == 0
                        && let Ok(points) = self.points.as_slice().try_into()
                    {
                        if let Some(d) = calibrate(points, self.tracking.stage) {
                            self.begin(Tool::Align);
                            self.preview = Some(d);
                        } else {
                            self.points.pop();
                            self.invalid = true;
                        }
                    }
                } else {
                    self.invalid = true;
                }
            }
            return;
        }
        let Some(base) = self.base() else { return };
        if self.tool == Tool::Adjust {
            if edge[2] || edge[0] {
                self.commit_portal();
                self.abort();
                self.changed();
                return;
            }
            if edge[1] {
                self.abort();
                return;
            }
            if now[3] {
                let other = frame.hands[1 - i];
                let dist = other
                    .grip
                    .filter(|_| other.squeeze > 0.55)
                    .map(|o| head.compose(o).position.distance(hand.position).max(0.05));
                let p = &mut self.file.active().portals[self.selected];
                let (offset, second) = self
                    .drag
                    .get_or_insert_with(|| (hand.inverse().compose(base.compose(p.plane.pose())), None));
                if let (Some(before), Some(after)) = (*second, dist) {
                    p.scale((after / before).clamp(0.85, 1.15))
                }
                *second = dist;
                let (min, max) = p
                    .points
                    .iter()
                    .copied()
                    .map(Vec2::from)
                    .fold((Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)), |(lo, hi), q| {
                        (lo.min(q), hi.max(q))
                    });
                let center = ((min + max) * 0.5).extend(0.);
                if center.is_finite() {
                    controls.adjust_grip(offset, h.stick, dt, center);
                }
                p.plane = base.inverse().compose(hand.compose(*offset)).into();
            } else {
                self.drag = None
            }
            return;
        }
        let inv = base.compose(self.plane()).inverse();
        let local = inv.position + inv.rotation * target;
        if self.points.is_empty() && edge[0] && !self.laser {
            // Put the drawing plane through the first actual tip/ray point.
            let shift = self.plane().rotation * Vec3::Z * local.z;
            self.height += shift.z;
            self.plane_depth += shift.y;
        }
        let at = local.truncate().extend(0.);
        let dz = if self.points.is_empty() { 0. } else { local.z };
        if !self.laser && dz.abs() > 0.025 && (edge[0] || self.shape == 4 && now[0]) && !self.warning {
            self.warning = true;
            return;
        }
        if self.warning && !edge[0] {
            return;
        }
        self.warning = false;
        if !at.is_finite() || at.length() > 5. {
            return;
        }
        if (edge[0] || self.shape == 4 && now[0] && self.points.last().is_none_or(|p| p.distance(at) > 0.012)) && self.points.len() < 160 {
            self.points.push(at);
            self.heights.push(dz);
            if edge[0] {
                vr_portal::HAPTIC.store(i + 1, Relaxed);
            }
        }
        if edge[2] || (self.shape < 3 && self.points.len() == 2) {
            self.finish_outline();
        }
    }
    fn finish_outline(&mut self) {
        if self.points.len() < if self.shape < 3 { 2 } else { 3 } {
            self.invalid = true;
            return;
        }
        let points = outline(self.shape, &self.points);
        if triangles(&points).is_empty() {
            self.invalid = true;
            if self.shape < 3 {
                self.points.clear()
            }
            return;
        }
        let center = points.iter().sum::<Vec2>() / points.len() as f32;
        let mut plane = self.plane();
        plane.position += plane.rotation * center.extend(0.);
        self.selected = self.file.current().portals.len();
        let name = (self.selected + 1).to_string();
        if let Some(room) = self.draft_room.take() {
            self.file.active().desk = Some(room);
            self.changed();
        }
        self.file.active().portals.push(Portal {
            family: None,
            shared: false,
            uid: uuid::Uuid::new_v4(),
            name,
            plane: plane.into(),
            points: points.into_iter().map(|p| (p - center).to_array()).collect(),
            visible: true,
            locked: false,
            gaze: false,
            border: false,
            feather: 0.,
            nearby: false,
            fade: false,
            range: range_default(),
            inset: 0.,
            primitive: (self.shape < 3).then_some(self.shape),
        });
        self.file.enabled = true;
        self.remember();
        self.abort();
        self.changed();
    }
}
fn intersect(plane: Pose, ray: Pose) -> Option<Vec3> {
    let n = plane.rotation * Vec3::Z;
    let d = ray.rotation * Vec3::NEG_Z;
    let t = n.dot(plane.position - ray.position) / n.dot(d);
    (0.01..=5.).contains(&t).then_some(ray.position + t * d)
}

fn outline(shape: usize, v: &[Vec3]) -> Vec<Vec2> {
    if shape >= 3 {
        return v.iter().map(|p| p.truncate()).collect();
    }
    if v.len() < 2 {
        return vec![];
    }
    let a = v[0].truncate();
    let b = v[1].truncate();
    let half = (a - b).abs() * 0.5;
    if half.min_element() < 0.008 {
        return vec![];
    }
    let c = (a + b) * 0.5;
    if shape == 0 {
        return [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
            .map(|(x, y)| c + half * Vec2::new(x, y))
            .to_vec();
    }
    (0..48)
        .map(|i| {
            let dir = Vec2::from_angle((i as f32 + 0.5) * std::f32::consts::TAU / 48.);
            if shape == 2 {
                c + half * dir
            } else {
                let r = half.min_element() * 0.33;
                c + dir.signum() * (half - Vec2::splat(r)) + r * dir
            }
        })
        .collect()
}
// Ear clipping allows concave outlines. Reject intersecting edges instead of filling the wrong area.
fn triangles(v: &[Vec2]) -> Vec<[usize; 3]> {
    let n = v.len();
    if !(3..=160).contains(&n) || !v.iter().all(|p| p.is_finite()) {
        return vec![];
    }
    let cross = |a: usize, b: usize, c: usize| (v[b] - v[a]).perp_dot(v[c] - v[a]);
    let mut area = 0.;
    for a in 0..n {
        let b = (a + 1) % n;
        area += v[a].perp_dot(v[b]);
        for c in a + 1..n {
            let d = (c + 1) % n;
            if cross(a, b, c) * cross(a, b, d) < 0. && cross(c, d, a) * cross(c, d, b) < 0. {
                return vec![];
            }
        }
    }
    if area.abs() < 0.0002 {
        return vec![];
    }
    let mut indices = (0..n).collect::<Vec<_>>();
    if area < 0. {
        indices.reverse()
    }
    let mut out = vec![];
    while indices.len() >= 3 {
        let m = indices.len();
        let Some(i) = (0..m).find(|i| {
            let (a, b, c) = (indices[(i + m - 1) % m], indices[*i], indices[(i + 1) % m]);
            cross(a, b, c) > 0.0000001
                && !indices
                    .iter()
                    .any(|&p| p != a && p != b && p != c && cross(a, b, p) >= 0. && cross(b, c, p) >= 0. && cross(c, a, p) >= 0.)
        }) else {
            return vec![];
        };
        out.push([indices[(i + m - 1) % m], indices[i], indices[(i + 1) % m]]);
        indices.remove(i);
    }
    out
}
type Verts = Vec<[f32; 7]>;
fn vertex(p: Vec3, c: [f32; 3], alpha: f32) -> [f32; 7] {
    [p.x, p.y, p.z, c[0], c[1], c[2], alpha]
}
fn quad(v: &mut Verts, p: [Vec3; 4], rgb: [f32; 3], fade: bool) {
    for i in [0, 1, 2, 2, 3, 0] {
        v.push(vertex(p[i], rgb, if fade && i > 1 { 0. } else { 1. }))
    }
}
fn rect(v: &mut Verts, p: Pose, half: Vec2, rgb: [f32; 3]) {
    let x = p.rotation * Vec3::X * half.x;
    let y = p.rotation * Vec3::Y * half.y;
    let c = p.position;
    quad(v, [c - x - y, c + x - y, c + x + y, c - x + y], rgb, false)
}
fn line(v: &mut Verts, a: Vec3, b: Vec3, normal: Vec3, w: f32, rgb: [f32; 3], fade: bool) {
    let side = (b - a).cross(normal).normalize_or_zero() * w;
    quad(v, [a, b, b + side, a + side], rgb, fade)
}
fn dot(v: &mut Verts, head: Pose, p: Vec3, rgb: [f32; 3]) {
    rect(v, Pose { position: p, ..head }, Vec2::splat(0.006), rgb);
}
impl Physical {
    fn render(&mut self) {
        let Some(head) = self.tracking.head else {
            self.clear();
            return;
        };
        let editing = self.tool != Tool::Idle;
        let profile = self.file.current();
        let aligning = self.preview.is_some();
        let base = self.preview.as_ref().map(|d| d.base.pose()).or_else(|| self.base());
        let forward = head.rotation * Vec3::NEG_Z;
        let mut visible = 0;
        self.inside.resize(profile.portals.len(), false);
        self.coverage.resize(profile.portals.len(), 16);
        if self.gaze.len() != profile.portals.len() {
            self.gaze.resize(profile.portals.len(), false);
            self.refresh = true;
        }
        if let Some(base) = base
            && (self.file.enabled || editing || aligning)
        {
            for (k, p) in profile.portals.iter().enumerate() {
                if !p.visible {
                    self.inside[k] = false;
                    self.refresh |= self.gaze[k];
                    self.gaze[k] = false;
                    self.coverage[k] = 16;
                    continue;
                }
                let plane = base.compose(p.plane.pose());
                let dist = p.distance(plane.rotation.inverse() * (head.position - plane.position));
                self.inside[k] = dist <= p.range + if self.inside[k] { 0.15 } else { 0. };
                let level = if p.nearby && p.fade {
                    (((p.range + 0.15 - dist) / 0.15).clamp(0., 1.) * 16.).round() as u8
                } else {
                    16
                };
                if self.coverage[k] != level {
                    self.coverage[k] = level;
                    self.refresh = true;
                }
                let shown = self.file.enabled
                    && (!p.nearby || self.inside[k])
                    && (!p.gaze
                        || (base.compose(p.plane.pose()).position - head.position)
                            .normalize_or_zero()
                            .dot(forward)
                            > 0.74);
                if self.gaze[k] != shown {
                    self.gaze[k] = shown;
                    self.refresh = true
                }
                visible += usize::from(shown);
            }
        }
        if !editing && !self.patch && self.preview.is_none() && visible == 0 {
            self.clear();
            return;
        }
        if !editing && !self.patch && !self.refresh && self.published && vr_portal::current(self.tracking) {
            return;
        }
        let mut v = vec![];
        let rgb = if self.patch {
            self.draft.unwrap_or(self.file.rgb)
        } else {
            self.file.rgb
        }
        .map(|x| x as f32 / 255.);
        let accent = [1., 0.65, 0.08];
        if editing || self.patch {
            let dist = if editing { 3. } else { 1.2 };
            rect(
                &mut v,
                Pose {
                    position: head.position + forward * dist,
                    ..head
                },
                if editing { Vec2::splat(7.) } else { Vec2::splat(0.16) },
                rgb,
            );
        }
        if let Some(base) = base
            && (self.file.enabled || editing || aligning)
        {
            for (k, p) in profile.portals.iter().enumerate() {
                let selected = self.selected == k && matches!(self.tool, Tool::Adjust | Tool::Points);
                if !(self.gaze[k] || selected || (aligning && p.visible)) {
                    continue;
                }
                let plane = base.compose(p.plane.pose());
                let mut poly = p.points.iter().copied().map(Vec2::from).collect::<Vec<_>>();
                if p.inset > 0. && !selected {
                    let mid = poly.iter().copied().sum::<Vec2>() / poly.len().max(1) as f32;
                    for q in &mut poly {
                        *q += (mid - *q).normalize_or_zero() * p.inset;
                    }
                }
                let first = v.len();
                let world = |i: usize| plane.position + plane.rotation * poly[i].extend(0.);
                let tris = triangles(&poly);
                if tris.is_empty() && !selected {
                    continue;
                }
                for tri in tris {
                    for i in tri {
                        v.push(vertex(world(i), rgb, 1.));
                    }
                }
                for i in 0..poly.len() {
                    let j = (i + 1) % poly.len();
                    let normal = plane.rotation * Vec3::Z;
                    if p.feather > 0. {
                        line(&mut v, world(i), world(j), normal, p.feather, rgb, true);
                        line(&mut v, world(i), world(j), -normal, p.feather, rgb, true);
                    }
                    if p.border || editing || aligning || self.convert && k == self.selected {
                        line(&mut v, world(i), world(j), normal, 0.004, accent, false)
                    }
                }
                if selected && self.tool == Tool::Points {
                    let handles = p.handles();
                    for (j, &q) in handles.iter().enumerate() {
                        for (pt, insert) in [(q, false), ((q + handles[(j + 1) % handles.len()]) * 0.5, true)] {
                            if insert && p.primitive.is_some() {
                                continue;
                            }
                            let color = if self.target == Some((j, insert)) || self.moving == Some(j) && !insert {
                                [0., 1., 0.2]
                            } else if insert {
                                [0., 0.85, 1.]
                            } else {
                                accent
                            };
                            dot(&mut v, head, plane.position + plane.rotation * pt.extend(0.), color);
                        }
                    }
                }
                if !editing && !aligning && self.coverage[k] < 16 {
                    for vertex in &mut v[first..] {
                        vertex[6] *= self.coverage[k] as f32 / 16.;
                    }
                }
            }
        }
        if let Some(d) = &self.preview {
            let p = d.base.pose();
            for (relative, [w, h]) in &self.linked {
                let win = p.compose(*relative);
                let a = win.rotation * Vec3::X * (*w * 0.5);
                let b = win.rotation * Vec3::Y * (*h * 0.5);
                let pts = [-a - b, a - b, a + b, b - a];
                for i in 0..4 {
                    line(
                        &mut v,
                        win.position + pts[i],
                        win.position + pts[(i + 1) % 4],
                        win.rotation * Vec3::Z,
                        0.005,
                        [0., 1., 1.],
                        false,
                    );
                }
            }
            let corners =
                [Vec3::ZERO, Vec3::X * d.width, Vec3::new(d.width, d.depth, 0.), Vec3::Y * d.depth].map(|a| p.position + p.rotation * a);
            for i in 0..4 {
                line(&mut v, corners[i], corners[(i + 1) % 4], p.rotation * Vec3::Z, 0.004, accent, false)
            }
        }
        if editing {
            let calibration = self.tool == Tool::Calibrate;
            let plane = if calibration {
                Pose::default()
            } else {
                base.unwrap_or_default().compose(self.plane())
            };
            let pos = |p: Vec3| plane.position + plane.rotation * p;
            for &p in &self.points {
                dot(&mut v, head, pos(p), accent)
            }
            let cursor = self.samples.last().copied();
            if self.tool == Tool::Draw
                && let Some(end) = cursor
            {
                if self.depth_laser {
                    dot(&mut v, head, end, [0., 1., 1.]);
                }
                let local = plane.rotation.inverse() * (end - plane.position);
                if !self.points.is_empty() && local.z.abs() > 0.005 {
                    let projected = pos(local.truncate().extend(0.));
                    dot(&mut v, head, projected, accent);
                    line(&mut v, end, projected, plane.rotation * Vec3::X, 0.002, accent, false);
                }
            }
            let mut path = self.points.clone();
            if let Some(p) = cursor {
                dot(
                    &mut v,
                    head,
                    p,
                    if self.invalid {
                        [1., 0., 0.]
                    } else if calibration && stable(&self.samples).is_none() {
                        accent
                    } else {
                        [0., 1., 0.35]
                    },
                );
                if !calibration {
                    path.push((plane.rotation.inverse() * (p - plane.position)).truncate().extend(0.))
                }
            }
            if self.tool == Tool::Draw && self.shape < 3 && path.len() > 1 {
                path = outline(self.shape, &path).iter().map(|p| p.extend(0.)).collect();
                if !path.is_empty() {
                    path.push(path[0])
                }
            }
            for pair in path.windows(2) {
                line(
                    &mut v,
                    pos(pair[0]),
                    pos(pair[1]),
                    if calibration { Vec3::Y } else { plane.rotation * Vec3::Z },
                    0.004,
                    accent,
                    false,
                )
            }
        }
        vr_portal::publish(Some(vr_portal::Mesh {
            vertices: v,
            count: visible,
            epoch: self.tracking.epoch,
            revision: self.tracking.revision,
        }));
        self.refresh = false;
        self.published = true;
    }
    fn clear(&mut self) {
        if self.published {
            vr_portal::publish(None);
            self.published = false
        }
    }
}
impl Physical {
    pub(super) fn workspace_ui(&mut self, ui: &mut egui::Ui, palette: &crate::theme::Palette, scroll: bool) {
        if self.rejected {
            ui.colored_label(egui::Color32::RED, tr!("lx-unreadable"));
            return;
        }
        let before = self.file.clone();
        let ready = self.tracking.head.is_some();
        let tracked = ready && self.tracked[self.file.hand];
        let calibrated = self.base().is_some();
        let has = self.file.current().desk.is_some();
        ui.spacing_mut().interact_size.y = ui.spacing().interact_size.y.max(32.);
        if self.tool != Tool::Idle {
            return;
        }
        let header = ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                let pending = self.preview.is_some();
                if ui
                    .add_enabled(tracked && (has || pending), egui::Button::new(tr!("desk-align")))
                    .clicked()
                {
                    let current = self.preview.take();
                    self.begin(Tool::Align);
                    if current.is_some() {
                        self.preview = current;
                    }
                }
                if ui
                    .add_enabled(ready && pending, egui::Button::new(tr!("lx-confirm")).selected(pending))
                    .clicked()
                {
                    self.accept();
                }
                if ui
                    .add_enabled(tracked && !pending, egui::Button::new(tr!("lx-calibrate")))
                    .on_hover_text(tr!("lx-guide"))
                    .clicked()
                {
                    self.anchors = 0;
                    self.begin(Tool::Calibrate);
                }
                if pending && ui.button(tr!("common-cancel")).clicked() {
                    self.preview = None;
                    self.resume = false;
                    self.refresh = true;
                }
            });
            ui.label(if self.preview.is_some() {
                tr!("desk-preview")
            } else if !ready {
                tr!("lx-untracked")
            } else if !has {
                tr!("desk-first")
            } else if !calibrated {
                tr!("desk-check")
            } else if !tracked {
                tr!("lx-hand")
            } else {
                tr!("desk-help")
            });
        });
        if self.preview.is_some() && !scroll {
            header.response.scroll_to_me(Some(egui::Align::Min));
        }
        if self.failed {
            ui.colored_label(egui::Color32::RED, tr!("lx-failed"));
        }
        if self.preview.is_some() || self.tool != Tool::Idle {
            return;
        }
        if scroll {
            egui::ScrollArea::vertical()
                .id_salt("desk-controls")
                .show(ui, |ui| self.controls(ui, palette, ready, tracked, has));
        } else {
            self.controls(ui, palette, ready, tracked, has);
        }
        self.remember();
        if before != self.file {
            self.changed();
        }
    }
    fn controls(&mut self, ui: &mut egui::Ui, palette: &crate::theme::Palette, ready: bool, tracked: bool, has: bool) {
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(tracked, egui::Button::new(tr!("lx-create"))).clicked() {
                self.create();
            }
            crate::ui::widgets::checkbox(ui, palette, &mut self.file.enabled, tr!("lx-show"));
        });
        self.preset_ui(ui);
        self.library_ui(ui, palette);
        ui.small(tr!("lx-boundary"));
        egui::CollapsingHeader::new(tr!("lx-draw")).default_open(false).show(ui, |ui| {
            ui.label(tr!("lx-draw-help"));
            ui.horizontal_wrapped(|ui| {
                for (i, n) in [tr!("lx-rect"), tr!("lx-round"), tr!("lx-ellipse"), tr!("lx-poly"), tr!("lx-free")]
                    .iter()
                    .enumerate()
                {
                    ui.selectable_value(&mut self.shape, i, *n);
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(!self.laser && !self.depth_laser, tr!("lx-direct")).clicked() {
                    self.laser = false;
                    self.depth_laser = false;
                }
                if ui.selectable_label(self.laser, tr!("lx-plane")).clicked() {
                    self.laser = true;
                    self.depth_laser = false;
                }
                if ui.selectable_label(self.depth_laser, tr!("lx-depth")).clicked() {
                    self.laser = false;
                    self.depth_laser = true;
                }
                if self.depth_laser {
                    ui.add(egui::Slider::new(&mut self.laser_m, 0.1..=4.).suffix(" m"));
                }
                ui.small(tr!("lx-plane-help"));
            });
            ui.collapsing(tr!("common-advanced"), |ui| {
                ui.add(egui::Slider::new(&mut self.tilt, -90.0..=90.).text(tr!("lx-tilt")));
                ui.add(egui::Slider::new(&mut self.plane_depth, -5.0..=5.).text("Y (m)"));
                ui.add(egui::Slider::new(&mut self.height, -5.0..=5.0).text(tr!("lx-height")));
            });
            if ui.add_enabled(tracked, egui::Button::new(tr!("lx-draw"))).clicked() {
                self.create();
            }
        });
        ui.collapsing(tr!("xr108-advanced"), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(if !ready {
                    tr!("lx-untracked")
                } else if self.tracking.stage {
                    "STAGE"
                } else {
                    "LOCAL"
                });
                for (i, name) in [tr!("ui-vr-left"), tr!("ui-vr-right")].iter().enumerate() {
                    ui.label(format!("{} {}", name, if self.tracked[i] { "✓" } else { "—" }));
                }
                self.recover |= ui.button(tr!("lx-recover")).clicked();
            });
            ui.collapsing(tr!("lx-setup"), |ui| {
                ui.label(tr!("lx-config"));
                ui.label(tr!("lx-spill"));
                let rgb = self.draft.get_or_insert(self.file.rgb);
                ui.horizontal_wrapped(|ui| {
                    ui.color_edit_button_srgb(rgb);
                    for v in rgb.iter_mut() {
                        ui.add(egui::DragValue::new(v));
                    }
                    ui.checkbox(&mut self.patch, tr!("lx-patch"));
                    if ui.button(tr!("common-apply")).clicked() {
                        self.file.rgb = *rgb;
                        self.patch = false;
                    }
                    if ui.button(tr!("lx-undo")).clicked() {
                        *rgb = self.file.rgb;
                        self.patch = false;
                    }
                });
            });
            if has {
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.full_tilt, tr!("lx-tilt-all"));
                    for (n, label) in [(1, tr!("lx-one")), (2, tr!("lx-two"))] {
                        if ui.add_enabled(tracked, egui::Button::new(label)).clicked() {
                            self.anchors = n;
                            self.begin(Tool::Calibrate);
                        }
                    }
                    if self.file.current().previous.is_some() && ui.button(tr!("lx-restore")).clicked() {
                        self.restore();
                    }
                });
            }
            if let Some(d) = self.file.current().desk.as_ref().filter(|d| !d.room_only) {
                ui.label(format!(
                    "{}  {:.3} × {:.3} m  {}",
                    if d.stage { "STAGE" } else { "LOCAL" },
                    d.width,
                    d.depth,
                    if self.base().is_some() { tr!("lx-valid") } else { tr!("lx-align") }
                ));
            } else {
                ui.label(tr!("desk-first"));
            }
            ui.collapsing(tr!("lx-calibrate"), |ui| {
                ui.label(tr!("lx-guide"));
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.file.hand, 0, tr!("ui-vr-left"));
                    ui.selectable_value(&mut self.file.hand, 1, tr!("ui-vr-right"));
                    for (x, label) in self.file.tip.iter_mut().zip(["X", "Y", "Z"]) {
                        ui.add(egui::DragValue::new(x).speed(0.001).range(-0.25..=0.25).prefix(label).suffix(" m"));
                    }
                });
            });
        });
    }
    fn can_edit(&self) -> bool {
        self.file.current().portals.get(self.selected).is_some_and(|p| !p.locked)
    }
    fn create(&mut self) {
        let Some(head) = self.tracking.head else { return };
        if self.base().is_none() {
            if self.file.current().desk.is_some() {
                // Keep stale positions for a user-confirmed preview. Never
                // reinterpret old equipment coordinates in a new space.
                self.resume = true;
                self.begin(Tool::Align);
                return;
            }
            let forward = (head.rotation * Vec3::NEG_Z).with_y(0.).try_normalize().unwrap_or(Vec3::NEG_Z);
            let right = forward.cross(Vec3::Y);
            let origin = head.position + forward * 0.45 - Vec3::Y * 0.32;
            let Some(mut frame) = calibrate([origin, origin + right, origin + forward], self.tracking.stage) else {
                return;
            };
            frame.room_only = true;
            self.draft_room = Some(frame);
            self.local_ok = true;
        }
        self.begin(Tool::Draw)
    }
    fn portals(&mut self, ui: &mut egui::Ui) {
        let count = self.file.current().portals.len();
        if count == 0 {
            return;
        }
        let pose = self.base();
        let valid = pose.is_some();
        let mut edit = false;
        let can_edit = valid && self.tracked[self.file.hand];
        let profile = self.file.active();
        let portals = &mut profile.portals;
        self.selected = self.selected.min(count - 1);
        let mut duplicate = None;
        let mut edit_points = false;
        let p = &portals[self.selected];
        ui.horizontal_wrapped(|ui| {
            ui.strong(&p.name);
            if ui.add_enabled(can_edit && !p.locked, egui::Button::new(tr!("lx-edit"))).clicked() {
                edit_points = true;
            }
            if ui.button(tr!("lx-copy")).clicked() {
                duplicate = Some(self.selected);
            }
            if ui.add_enabled(!p.locked, egui::Button::new(tr!("lx-remove"))).clicked() {
                self.delete = true;
            }
        });
        if edit_points {
            self.file.enabled = true;
            self.begin(Tool::Points);
            return;
        }
        if let Some(i) = duplicate {
            let mut other = portals[i].clone();
            other.family = None;
            other.shared = false;
            other.uid = uuid::Uuid::new_v4();
            other.name.push_str(" +");
            other.plane.0[0] += 0.05;
            portals.push(other);
            self.selected = count;
            self.delete = false;
        }
        if self.delete {
            ui.horizontal_wrapped(|ui| {
                ui.label(&portals[self.selected].name);
                if ui.button(tr!("lx-confirm")).clicked() {
                    self.library.deleted = Some((self.selected, portals.remove(self.selected)));
                    self.selected = 0;
                    self.delete = false;
                }
                if ui.button(tr!("common-cancel")).clicked() {
                    self.delete = false;
                }
            });
            return;
        }
        ui.separator();
        let p = &mut portals[self.selected];
        library::diagram(ui, p);
        if let Some(base) = pose
            && let Some(head) = self.tracking.head
        {
            let plane = base.compose(p.plane.pose());
            let distance = p.distance(plane.rotation.inverse() * (head.position - plane.position));
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{}  {distance:.2} m", tr!("lx-head-distance")));
                if profile.prefs.feet {
                    ui.label(format!("{:.2} ft", distance * 3.28084));
                }
                if p.nearby && !p.locked && ui.button(tr!("lx-set-distance")).clicked() {
                    p.range = distance.clamp(0.1, 10.);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut p.locked, tr!("lx-secure"));
            ui.checkbox(&mut p.border, tr!("lx-line"));
        });
        if p.locked {
            return;
        }
        ui.add(egui::TextEdit::singleline(&mut p.name).char_limit(64));
        ui.checkbox(&mut p.nearby, tr!("lx-nearby"));
        if p.nearby {
            ui.add(egui::Slider::new(&mut p.range, 0.1..=10.).suffix(" m"));
            ui.checkbox(&mut p.fade, tr!("lx-fade"));
            ui.checkbox(&mut profile.prefs.feet, tr!("lx-feet"));
            if profile.prefs.feet {
                ui.label(format!("{:.2} ft", p.range * 3.28084));
            }
        }
        ui.add(egui::Slider::new(&mut p.inset, 0.0..=0.015).text(tr!("lx-inset")));
        ui.small(tr!("lx-hard"));
        if p.primitive.is_some() {
            ui.checkbox(&mut self.convert, tr!("lx-convert"));
            if self.convert && ui.button(tr!("lx-confirm")).clicked() {
                p.primitive = None;
                self.convert = false;
            }
        }
        ui.add(egui::Slider::new(&mut p.feather, 0.0..=0.025).text(tr!("lx-soft")));
        ui.label(tr!("lx-adjust-help"));
        ui.small(tr!("lx-portal-grip"));
        ui.horizontal_wrapped(|ui| {
            edit = ui.add_enabled(can_edit, egui::Button::new(tr!("lx-adjust"))).clicked();
            if ui.button("−").clicked() {
                p.scale(0.94)
            }
            if ui.button("+").clicked() {
                p.scale(1.06)
            }
            for sign in [-1., 1.] {
                if ui.button(if sign < 0. { "↶" } else { "↷" }).clicked() {
                    let mut pose = p.plane.pose();
                    pose.rotation *= Quat::from_rotation_z(sign * 0.08726646);
                    p.plane = pose.into()
                }
            }
        });
        ui.collapsing(tr!("xr108-advanced"), |ui| {
            ui.collapsing(tr!("lx-precise"), |ui| {
                for (v, l) in p.plane.0.iter_mut().zip(["X", "Y", "Z"]) {
                    ui.add(egui::DragValue::new(v).range(-5.0..=5.).prefix(l).suffix(" m").speed(0.002));
                }
            });
            ui.collapsing(tr!("lx-vertices"), |ui| {
                for (i, xy) in p.points.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label((i + 1).to_string());
                        for v in xy {
                            ui.add(egui::DragValue::new(v).speed(0.001).range(-4.0..=4.).suffix(" m"));
                        }
                    });
                }
                if triangles(&p.points.iter().copied().map(Vec2::from).collect::<Vec<_>>()).is_empty() {
                    ui.label(tr!("lx-invalid"));
                }
            });
        });
        if edit {
            self.file.enabled = true;
            self.begin(Tool::Adjust)
        }
    }
}

impl State {
    pub(in crate::app) fn editing_physical(&self) -> bool {
        self.physical.tool != Tool::Idle
    }
    pub(in crate::app) fn portal_key(&mut self, key: &winit::event::KeyEvent) -> bool {
        use winit::keyboard::{KeyCode::*, PhysicalKey};
        if !self.modifiers.ctrl || !self.modifiers.alt || !self.modifiers.shift || self.external_input() || self.editing_physical() {
            return false;
        }
        let Some(i) = [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9]
            .iter()
            .position(|&k| key.physical_key == PhysicalKey::Code(k))
        else {
            return false;
        };
        let Some(p) = self.physical.file.active().portals.get_mut(i) else {
            return false;
        };
        if key.state.is_pressed() && !key.repeat {
            p.visible = !p.visible;
            self.physical.changed()
        }
        true
    }
    pub(in crate::app) fn cancel_physical(&mut self) -> bool {
        if !self.editing_physical() && self.physical.preview.is_none() {
            return false;
        }
        self.physical.abort();
        self.physical.preview = None;
        self.physical.resume = false;
        self.physical.clear();
        self.spatial.disconnect();
        true
    }
    pub(super) fn suspended(&mut self) {
        if self.editing_physical() {
            self.cancel_physical();
        }
        self.physical.resume = false;
        self.physical.tracked = [false; 2];
        self.physical.written.clear();
        self.physical.tracking.head = None;
        self.physical.preview = None;
        self.physical.patch = false;
        self.physical.clear();
        self.physical.flush(true);
    }
    pub(super) fn physical_input(&mut self, w: &Window, f: &SpatialFrame) -> bool {
        let editing = self.editing_physical();
        self.physical.track(f);

        if editing {
            self.release(w);
            if self.editing_physical() {
                self.physical.sample(f, &self.spatial.config)
            }
            if !self.editing_physical() {
                self.spatial.disconnect();
            }
        }
        editing
    }
    pub(super) fn finish_physical(&mut self, w: &Window, editing_before: bool) {
        if self.physical.recover {
            self.physical.recover = false;
            self.recover_inputs(w);
        }
        if !editing_before && self.editing_physical() {
            self.release(w);
            self.spatial.disconnect();
        }
    }
    fn show_physical(&mut self, w: &Window) {
        self.ensure_surface(w, super::PHYSICAL);
        self.spatial.hidden = false;
        if self.window_in_view(super::PHYSICAL) {
            self.raise(super::PHYSICAL);
            return;
        }
        self.bring_here(super::PHYSICAL);
        if let Some(s) = self.surfaces.get_mut(&super::PHYSICAL) {
            s.temporary = None;
            spatial::toggle_pin(s, self.spatial.head);
        }
    }
    pub(super) fn physical_page(&mut self, ctx: &egui::Context, w: &Window) {
        let id = super::toolbar_preferences_id().with("physical");
        if ctx.data_mut(|d| d.remove_temp::<bool>(id.with("open"))) == Some(true) {
            self.show_physical(w);
        }
        if let Some(mut page) = ctx.data_mut(|d| d.remove_temp::<Physical>(id.with("apply"))) {
            if page.recover {
                page.recover = false;
                self.recover_inputs(w);
            }
            if page.tool != Tool::Idle && self.physical.tool == Tool::Idle {
                #[cfg(windows)]
                self.apps.return_control();
                self.release(w);
                self.spatial.disconnect();
            }
            self.physical = page;
        }
        if self.physical.tool == Tool::Idle {
            self.physical.flush(false);
        }
    }
    fn recover_inputs(&mut self, w: &Window) {
        #[cfg(windows)]
        self.apps.return_control();
        self.release(w);
        self.spatial.disconnect();
        self.modifiers = Default::default();
        self.dragging = None;
        self.status.resize = None;
        for surface in self.surfaces.values_mut() {
            let raw = surface.input.egui_input_mut();
            raw.events.clear();
            raw.events.push(egui::Event::PointerGone);
            raw.events.push(egui::Event::ModifiersChanged(egui::Modifiers::default()));
            surface.context.input_mut(|i| {
                i.pointer = Default::default();
                i.smooth_scroll_delta = egui::Vec2::ZERO;
            });
            surface.menu = Default::default();
            surface.next = None;
        }
        self.recovery_note = Some((tr!("lx-input-ok"), std::time::Instant::now() + std::time::Duration::from_secs(4)));
        self.status.entry = Default::default();
        log::info!("XR manual controller rearm requested")
    }
    pub(super) fn physical_command(&mut self, w: &Window, command: &str) -> bool {
        match command {
            "xr_inputs" => self.recover_inputs(w),
            "xr_mask" => {
                self.physical.file.enabled = !self.physical.file.enabled;
                self.physical.patch = false;
                self.physical.preview = None;
                self.physical.changed();
            }
            "xr_lock" => {
                if let Some(ws) = &mut self.workspace {
                    ws.toolbar.controller.comfort.lock();
                    if ws.write(&Self::workspace_path()).is_err() {
                        log::warn!("XR preferences save failed")
                    }
                }
            }
            "xr_physical" | "xr_draw" | "xr_points" | "xr_align" => {
                let tracked = self.physical.tracked[self.physical.file.hand] && self.physical.tracking.head.is_some();
                self.show_physical(w);
                if tracked {
                    let p = &mut self.physical;
                    match command {
                        "xr_draw" => p.create(),
                        "xr_align" if p.file.current().desk.is_some() => p.begin(Tool::Align),
                        "xr_points" if p.can_edit() && p.base().is_some() => p.begin(Tool::Points),
                        "xr_points" => {
                            self.recovery_note =
                                Some((tr!("lx-points-none"), std::time::Instant::now() + std::time::Duration::from_secs(4)))
                        }
                        _ => {}
                    }
                    if self.editing_physical() {
                        self.spatial.disconnect();
                    }
                }
            }
            _ => return false,
        }
        true
    }
    pub(super) fn set_desk(&mut self, id: VrWindowId, bound: bool) {
        let p = &mut self.physical;
        if bound {
            let Some(desk) = p.room_desk() else { return };
            let Some(s) = self.surfaces.get_mut(&id) else { return };
            let pose = if let Some((position, rotation)) = s.mailbox.view_pose() {
                self.spatial.head.compose(Pose { position, rotation })
            } else if s.layout.placement.pinned {
                spatial::as_pose(&s.layout)
            } else {
                self.spatial.head.compose(spatial::as_pose(&s.layout))
            };
            if id == MANAGER
                && let Some(ws) = &mut self.workspace
            {
                ws.toolbar.wrist.anchor = super::wrist::Anchor::Room
            }
            if id == super::KEYBOARD {
                self.keyboard.manual = true;
            }
            s.temporary = None;
            s.layout.world = None;
            s.previous_pose = None;
            p.file.active().windows.insert(id.0, desk.inverse().compose(pose).into());
        } else {
            p.file.active().windows.remove(&id.0);
        }
        p.written.remove(&id.0);
        p.changed();
        p.flush(true)
    }
    pub(super) fn desk_frame(&mut self) {
        let p = &mut self.physical;
        if p.preview.is_some() {
            p.linked = p
                .file
                .current()
                .windows
                .iter()
                .filter_map(|(key, offset)| Some((offset.pose(), self.surfaces.get(&VrWindowId(*key))?.layout.geometry.metres)))
                .collect();
        }
        p.render();
        if p.preview.is_some() || p.tool != Tool::Idle {
            p.written.clear();
            return;
        }
        let Some(desk) = p.room_desk() else { return };
        let mut changed = false;
        let mut remove = vec![];
        for (&key, relative) in &mut p.file.active().windows {
            let id = VrWindowId(key);
            let Some(s) = self.surfaces.get_mut(&id) else {
                p.written.remove(&key);
                continue;
            };
            if s.temporary.is_some() {
                p.written.remove(&key);
                continue;
            }
            if s.layout.world.is_some() {
                remove.push(key);
                continue;
            }
            let actual = spatial::as_pose(&s.layout);
            if let Some(last) = p.written.get(&key).copied() {
                if !s.layout.placement.pinned {
                    remove.push(key);
                    continue;
                }
                if last != actual.into() {
                    *relative = desk.inverse().compose(actual).into();
                    p.written.insert(key, actual.into());
                    changed = true;
                }
            } else {
                let target = desk.compose(relative.pose());
                if !target.position.is_finite() || !target.rotation.is_finite() {
                    continue;
                }
                s.layout.placement.pinned = true;
                spatial::assign(&mut s.layout, target);
                s.arriving = false;
                self.recover.retain(|&v| v != id);
                spatial::apply(s);
                p.written.insert(key, spatial::as_pose(&s.layout).into());
            }
        }
        for key in remove {
            p.file.active().windows.remove(&key);
            p.written.remove(&key);
            changed = true;
        }
        p.save |= changed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame() -> SpatialFrame {
        SpatialFrame {
            tracking: Tracking {
                stage: true,
                epoch: 1,
                head: Some(Pose::default()),
                ..Default::default()
            },
            world_from_head: glam::Mat4::IDENTITY,
            origin: None,
            revision: 0,
            hands: Default::default(),
            joints: Default::default(),
            head: Default::default(),
            sampled: std::time::Instant::now(),
            rebased: false,
        }
    }
    fn corners() -> [Vec3; 3] {
        [Vec3::ZERO, Vec3::X, Vec3::NEG_Z * 0.6]
    }
    #[test]
    fn vr_desk_measurement_rejects_invalid_or_unstable() {
        for bad in [
            [Vec3::ZERO; 3],
            [Vec3::ZERO, Vec3::X, Vec3::Z],
            [Vec3::ZERO, Vec3::Y, Vec3::Z],
            [Vec3::ZERO, Vec3::X, Vec3::X * 2.],
            [Vec3::ZERO, Vec3::NAN, Vec3::Z],
        ] {
            assert!(calibrate(bad, true).is_none())
        }
        assert!(stable(&[Vec3::X; 7]).is_none());
        let mut v = [Vec3::X; 9];
        assert_eq!(stable(&v), Some(Vec3::X));
        v[2].y = 0.03;
        assert!(stable(&v).is_none());
        let d = calibrate(corners(), true).unwrap();
        assert!((d.base.pose().rotation * Vec3::Z).distance(Vec3::Y) < 1e-5);
    }
    #[test]
    fn vr108_physical_strip_rays_do_not_mark_the_canvas() {
        let mut p = Physical::default();
        p.track(&frame());
        p.create();
        for i in 0..3 {
            let pose = Pose {
                position: Vec3::new(0., 0.30, -1.1),
                rotation: Quat::from_rotation_x(0.265),
            };
            let aim = Pose {
                position: pose.position + pose.rotation * Vec3::new((i as f32 - 1.) * 0.28, -0.03, 0.5),
                rotation: pose.rotation,
            };
            assert_eq!(Physical::strip_hit(aim), Some(i));
        }
        p.points.push(Vec3::ZERO);
        p.strip_action(0);
        assert!(p.points.is_empty());
        p.strip_action(1);
        assert!(p.tool == Tool::Idle && p.file.current().desk.is_none());
        p.create();
        p.points.extend([Vec3::ZERO, Vec3::new(0.35, 0.23, 0.)]);
        p.strip_action(2);
        assert_eq!(p.file.current().portals.len(), 1);
        assert!(p.file.current().desk.as_ref().unwrap().room_only && !p.can_bind());
    }
    #[test]
    fn vr108_room_drawing_without_a_desk_is_provisional_until_saved() {
        let mut p = Physical::default();
        let mut f = frame();
        p.track(&f);
        p.create();
        assert!(p.tool == Tool::Draw && p.base().is_some() && !p.can_bind());
        assert!(p.file.current().desk.is_none());
        p.abort();
        assert!(p.file.current().desk.is_none() && p.base().is_none());
        p.create();
        p.file.active().desk = p.draft_room.take();
        p.abort();
        let saved = p.file.clone();
        f.tracking.head = None;
        p.track(&f);
        assert!(p.base().is_none());
        f.tracking.head = Some(Pose::default());
        p.track(&f);
        assert!(p.base().is_some() && !p.can_bind() && p.file == saved);
        f.tracking.revision += 1;
        f.tracking.lost += 1;
        p.track(&f);
        p.create();
        assert!(p.tool == Tool::Align && p.base().is_none());
        assert_eq!(
            p.file.current().desk.as_ref().unwrap().base,
            saved.current().desk.as_ref().unwrap().base
        );
    }
    #[test]
    fn vr_stage_is_independent_of_local_yaw_and_stale_sessions() {
        let mut p = Physical::default();
        let mut f = frame();
        p.track(&f);
        p.file.active().desk = calibrate(corners(), true);
        let original = p.file.clone();
        for angle in [45.0_f32, 90., 180.] {
            f.head.rotation = Quat::from_rotation_y(angle.to_radians());
            f.rebased = true;
            p.track(&f);
            assert!(p.file == original);
            let mut stale = frame();
            stale.tracking.epoch = 0;
            stale.tracking.revision = 2;
            stale.tracking.lost = 1;
            p.track(&stale);
            assert!(p.file == original);
            f.tracking.head = None;
            p.track(&f);
            f.tracking.head = Some(Pose::default());
            p.track(&f);
            assert!(p.file == original);
            assert!(p.base().is_some());
        }
    }
    #[test]
    fn vr_desk_origin_changes_apply_once_and_preserve_relative_pose() {
        let mut p = Physical::default();
        let mut f = frame();
        p.track(&f);
        let d = calibrate(corners(), true).unwrap();
        let pose = Pose {
            position: Vec3::new(0.6, 0.3, -0.5),
            rotation: Quat::from_rotation_x(0.6),
        };
        let rel = d.base.pose().inverse().compose(pose);
        p.file.active().desk = Some(d);
        p.file.active().windows.insert(44, rel.into());
        let delta = Pose {
            position: Vec3::X,
            rotation: Quat::from_rotation_y(0.83),
        };
        f.tracking.correction = delta;
        f.tracking.revision = 1;
        p.track(&f);
        p.track(&f);
        let restored = p.base().unwrap().compose(rel);
        assert!(restored.position.distance(delta.compose(pose).position) < 0.0001);
        assert!(restored.rotation.angle_between(delta.compose(pose).rotation) < 0.001);
        f.tracking.revision = 2;
        f.tracking.lost = 1;
        p.track(&f);
        assert!(p.base().is_none());
        let mut points = corners();
        for pt in &mut points {
            *pt += Vec3::Z;
        }
        p.file.active().desk = calibrate(points, true);
        assert!((p.base().unwrap().compose(rel).position - pose.position).distance(Vec3::Z) < 1e-5);
        assert_eq!(p.file.current().windows[&44], rel.into());
    }
    #[test]
    fn vr_desk_restart_profiles_do_not_use_head_heading() {
        let mut p = Physical::default();
        p.file.active().desk = calibrate(corners(), true);
        p.file.active().name = "A".into();
        p.file.save_as("B").unwrap();
        let mut f = frame();
        p.track(&f);
        let initial = p.base().unwrap();
        let bytes = serde_json::to_vec(&p.file).unwrap();
        let mut r = Physical {
            file: serde_json::from_slice(&bytes).unwrap(),
            ..Default::default()
        };
        assert_eq!(r.file.presets[0].name, "B");
        assert_eq!(r.file.current().name, "A");
        f.tracking.head.as_mut().unwrap().rotation = Quat::from_rotation_y(2.);
        f.tracking.epoch += 1;
        r.track(&f);
        assert_eq!(r.base(), Some(initial));
        f.tracking.head = None;
        r.track(&f);
        assert!(r.base().is_none());
        assert!(r.file == p.file);
    }
    #[test]
    fn vr_desk_draw_masks_and_laser_plane() {
        let mut p = Physical::default();
        p.file.active().desk = calibrate(corners(), true);
        let mut f = frame();
        p.track(&f);
        let plane = p.base().unwrap();
        let ray = Pose {
            position: Vec3::Y,
            rotation: Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
        };
        assert!(intersect(plane, ray).unwrap().length() < 0.0001);
        for shape in 0..3 {
            let path = outline(shape, &[Vec3::ZERO, Vec3::new(0.6, 0.2, 0.)]);
            assert_eq!(triangles(&path).len(), path.len() - 2)
        }
        assert!(triangles(&[Vec2::ZERO, Vec2::ONE, Vec2::X, Vec2::Y]).is_empty());
        assert_eq!(triangles(&[Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::new(0.5, 0.4), Vec2::Y]).len(), 3);
        p.begin(Tool::Draw);
        f.hands[1].grip = Some(Pose::default());
        for (x, t) in [(0., 1.), (0., 0.), (0., 1.), (0., 0.), (0.3, 1.)] {
            f.hands[1].trigger = t;
            f.hands[1].grip.as_mut().unwrap().position = Vec3::new(x, 0., -x);
            p.sample(&f, &spatial::Config::default());
        }
        assert!(p.tool == Tool::Idle && p.file.enabled);
        assert_eq!(p.file.current().portals.len(), 1);
        let original = p.file.clone();
        p.begin(Tool::Adjust);
        p.file.active().portals[0].scale(1.5);
        p.abort();
        assert!(p.file == original);
    }
    fn fixture() -> (Physical, SpatialFrame) {
        let mut p = Physical::default();
        p.file.active().desk = calibrate(corners(), true);
        let mut f = frame();
        f.hands[1].grip = Some(Pose::default());
        p.track(&f);
        p.begin(Tool::Draw);
        for (x, t) in [(0., 0.), (0., 1.), (0., 0.), (0.4, 1.)] {
            f.hands[1].trigger = t;
            f.hands[1].grip.as_mut().unwrap().position = Vec3::new(x, 0., -x);
            p.sample(&f, &spatial::Config::default());
        }
        assert_eq!(p.file.current().portals.len(), 1);
        (p, f)
    }
    impl Physical {
        pub(in crate::app::vr_chat) fn example(preview: bool) -> Self {
            let (mut p, _) = fixture();
            p.file.active().portals[0].name = "Keyboard".to_owned();
            for (i, name) in ["Music stand", "Mixer", "Pedals"].into_iter().enumerate() {
                let mut next = p.file.current().portals[0].clone();
                next.name = name.to_owned();
                next.uid = uuid::Uuid::new_v4();
                next.visible = i != 1;
                next.gaze = i == 2;
                p.file.active().portals.push(next);
            }
            p.file.save_as("Rehearsal").unwrap();
            if preview {
                p.begin(Tool::Align);
                p.abort();
            }
            p
        }
    }
    #[test]
    fn vr_shared_desk_focus_return_and_stage_changes_are_distinct() {
        let (mut p, mut f) = fixture();
        let before = p.file.clone();
        f.tracking.head = None;
        p.track(&f);
        f.tracking.head = Some(Pose::default());
        p.track(&f);
        assert!(p.file == before && p.base().is_some());
        p.begin(Tool::Align);
        for revision in 1..=3 {
            f.tracking.revision = revision;
            f.tracking.lost = revision;
            p.track(&f);
            assert!(p.base().is_none() && p.preview.is_none() && p.tool == Tool::Idle);
            assert!(p.file.current().portals == before.current().portals);
        }
        // Confirming one anchor recovers every child. A repeated frame must
        // never apply an already-consumed origin change a second time.
        p.rejected = true;
        p.begin(Tool::Align);
        p.strip_action(2);
        p.track(&f);
        assert!(p.base().is_some() && p.file.current().desk == before.current().desk);
    }
    #[test]
    fn vr_shared_desk_confirmation_is_visible_beside_alignment_at_both_scales() {
        for scale in [1., 1.35] {
            let (mut p, _) = fixture();
            p.begin(Tool::Align);
            p.abort();
            let ctx = egui::Context::default();
            let frame = crate::ui::login::test_output(ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(650. / scale, 390. / scale))),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.spacing_mut().interact_size.y = 48.;
                        p.workspace_ui(ui, &crate::theme::Theme::default().palette(), true);
                    });
                },
            ));
            let label = |text: &str| {
                frame
                    .shapes
                    .iter()
                    .find_map(|clipped| {
                        if let egui::Shape::Text(t) = &clipped.shape
                            && t.galley.text() == text
                        {
                            return Some(t.pos);
                        }
                        None
                    })
                    .unwrap_or_else(|| panic!("missing label {text}"))
            };
            let align = label(tr!("desk-align"));
            assert!(label(tr!("lx-calibrate")).y < 130.);
            let confirm = label(tr!("lx-confirm"));
            assert!(confirm.x > align.x && (confirm.y - align.y).abs() < 4. && confirm.y < 70.);
        }
    }
    #[test]
    fn vr_shared_desk_grip_preview_cancel_confirm_and_individual_move() {
        let (mut p, mut f) = fixture();
        let mut other = p.file.current().portals[0].clone();
        other.uid = uuid::Uuid::new_v4();
        other.visible = false;
        other.plane.0[0] += 0.45;
        p.file.active().portals.push(other);
        let old = p.file.clone();
        let initial = p.base().unwrap();
        let start = Pose::default();
        let hand = Pose {
            position: Vec3::new(0.27, 0.12, -0.29),
            rotation: Quat::from_rotation_y(0.3),
        };
        for commit in [false, true] {
            p.begin(Tool::Align);
            for grip in [start, hand] {
                p.move_desk(grip, [false, false, false, true], [false; 4], Vec2::ZERO, 0.01);
            }
            assert!(p.file == old);
            if !commit {
                p.strip_action(1);
                assert!(p.preview.is_none() && p.file == old);
                continue;
            }
            p.move_desk(hand, [false; 4], [false; 4], Vec2::ZERO, 0.01);
            assert!(p.preview.is_some() && p.tool == Tool::Idle);
            // Exercise confirmation without writing a viewer profile.
            p.rejected = true;
            p.accept();
            p.rejected = false;
        }
        let base = p.base().unwrap();
        for o in &p.file.current().portals {
            let expected = hand.compose(initial.compose(o.plane.pose()));
            assert!(base.compose(o.plane.pose()).position.distance(expected.position) < 1e-5);
        }
        assert!(p.file.current().portals == old.current().portals);
        p.selected = 0;
        p.begin(Tool::Adjust);
        f.hands[1].trigger = 0.;
        f.hands[1].squeeze = 0.;
        p.sample(&f, &spatial::Config::default());
        for grip in [start, hand] {
            f.hands[1].grip = Some(grip);
            f.hands[1].squeeze = 1.;
            p.sample(&f, &spatial::Config::default());
        }
        f.hands[1].trigger = 1.;
        p.sample(&f, &spatial::Config::default());
        assert!(p.tool == Tool::Idle);
        assert!(p.file.current().portals[0] != old.current().portals[0]);
        assert!(p.file.current().portals[1] == old.current().portals[1]);
        assert!(p.base().unwrap().position.distance(base.position) < 1e-6);
        p.restore();
        assert!(p.base().unwrap().position.distance(initial.position) < 1e-6);
    }
    #[test]
    fn vr_106_layout_reuses_calibration_and_restores_portals_and_desk_offsets() {
        let (mut p, _) = fixture();
        p.changed();
        p.file.active().windows.insert(21, Pose::default().into());
        let desk = p.file.current().desk.clone();
        p.file.active().portals[0].nearby = true;
        let b = p.binding().unwrap();
        let saved = serde_json::to_vec(&b).unwrap();
        p.file.active().windows.clear();
        p.file.active().portals[0].nearby = false;
        p.file.active().name = "Renamed".into();
        p.local_ok = true;
        p.restore_binding(Some(&serde_json::from_slice(&saved).unwrap()));
        assert!(p.file.current().desk == desk && p.local_ok && p.binding() == Some(b));
    }

    #[test]
    fn vr_portal_grip_turns_around_edited_center_and_cancel_restores() {
        let (mut p, mut f) = fixture();
        let local = Vec3::new(0.06, -0.13, 0.);
        let item = &mut p.file.active().portals[0];
        for v in &mut item.points {
            *v = (Vec2::from(*v) + local.truncate()).to_array();
        }
        let initial = item.clone();
        let prior = initial.plane.pose();
        let center = prior.position + prior.rotation * local;
        let controls = spatial::Config::default();
        p.begin(Tool::Adjust);
        f.hands[1].trigger = 0.;
        p.sample(&f, &controls);
        f.hands[1].squeeze = 1.;
        f.hands[1].stick = Vec2::X;
        for _ in 0..25 {
            f.sampled += std::time::Duration::from_millis(40);
            p.sample(&f, &controls);
        }
        let after = p.file.current().portals[0].plane.pose();
        assert!((after.position + after.rotation * local).distance(center) < 1e-5);
        assert!(
            after
                .rotation
                .dot(prior.rotation * Quat::from_rotation_y(60_f32.to_radians()))
                .abs()
                > 0.999999
        );
        assert_eq!(p.file.current().portals[0].points, initial.points);
        p.abort();
        assert!(p.file.current().portals[0] == initial);
    }
    #[test]
    fn vr_saved_sleep_recenter_invalid_and_rigid_group_undo() {
        let (mut p, mut f) = fixture();
        let offset = Pose {
            position: Vec3::new(0.25, 0.17, 0.40),
            rotation: Quat::from_rotation_x(0.2),
        };
        p.file.active().windows.insert(7, offset.into());
        let mut furniture = p.file.current().portals[0].clone();
        furniture.locked = true;
        furniture.visible = false;
        p.file.active().portals.push(furniture.clone());
        let before = p.file.clone();
        f.tracking.head = None;
        p.track(&f);
        assert!(p.base().is_none() && before == p.file);
        f.tracking.head = Some(Pose {
            rotation: Quat::from_rotation_y(1.7),
            ..Default::default()
        });
        p.track(&f);
        let base = p.base().unwrap();
        f.tracking.revision += 1;
        f.tracking.lost += 1;
        p.track(&f);
        assert!(p.base().is_none());
        assert!(p.file.current().portals == before.current().portals);
        let mut candidate = p.file.current().desk.clone().unwrap();
        candidate.uncertain = false;
        let delta = Pose {
            position: Vec3::new(0.6, 0.12, 0.23),
            rotation: Quat::from_rotation_y(0.83),
        };
        candidate.rebase(delta);
        p.file.active().replace_anchor(candidate);
        let moved = p.base().unwrap();
        let win = moved.compose(p.file.current().windows[&7].pose());
        assert!(win.position.distance(delta.compose(base.compose(offset)).position) < 0.0001);
        let attached = moved.compose(p.file.current().portals[1].plane.pose());
        assert!(
            attached
                .position
                .distance(delta.compose(base.compose(furniture.plane.pose())).position)
                < 0.0001
        );
        assert!(p.file.current().portals[0] == before.current().portals[0]);
        let bytes = serde_json::to_vec(&p.file).unwrap();
        let mut restarted = Physical {
            file: serde_json::from_slice(&bytes).unwrap(),
            ..Default::default()
        };
        f.tracking.epoch += 1;
        f.tracking.revision = 0;
        f.tracking.lost = 0;
        restarted.track(&f);
        assert!(restarted.base().unwrap().position.distance(moved.position) < 0.0001);
        restarted.restore();
        assert!(
            restarted
                .file
                .current()
                .desk
                .as_ref()
                .unwrap()
                .base
                .pose()
                .position
                .distance(base.position)
                < 0.0001
        );
        assert!(restarted.file.current().portals[1].locked && !restarted.file.current().portals[1].visible);
    }
    #[test]
    fn vr_portal_proximity_edges_and_corners_and_editor_cancel() {
        let (mut p, _) = fixture();
        let portal = &p.file.current().portals[0];
        assert!((portal.distance(Vec3::Z) - 1.).abs() < 0.001);
        assert!((portal.distance(Vec3::new(0.5, 0.6, 0.)) - 0.5).abs() < 0.001);
        let before = p.file.clone();
        p.begin(Tool::Points);
        p.file.active().portals[0].points.clear();
        p.abort();
        assert!(before == p.file);
        p.begin(Tool::Align);
        p.move_desk(Pose::default(), [false; 4], [false, true, false, false], Vec2::ZERO, 0.02);
        assert!(before == p.file && p.preview.is_none());
        p.anchors = 1;
        p.points = vec![Vec3::Y];
        let one = p.realign().unwrap();
        assert_eq!(one.base.pose().position, Vec3::Y);
        p.anchors = 2;
        p.points.push(Vec3::Y - Vec3::Z);
        let two = p.realign().unwrap();
        assert!(Vec3::from(two.points[1]).distance(Vec3::Y - Vec3::Z) < 0.0001);
    }
    #[test]
    fn vr_depth_laser_requires_neutral_and_warns_before_projection() {
        let (mut p, mut f) = fixture();
        p.depth_laser = true;
        p.laser_m = 0.5;
        p.begin(Tool::Draw);
        f.hands[1].aim = Some(Pose::default());
        f.hands[1].stick.y = 1.;
        p.sample(&f, &spatial::Config::default());
        assert!(p.points.is_empty());
        f.hands[1].trigger = 0.;
        p.sample(&f, &spatial::Config::default());
        f.sampled += std::time::Duration::from_millis(40);
        f.hands[1].trigger = 1.;
        p.sample(&f, &spatial::Config::default());
        assert!(p.laser_m > 0.5 && p.points.len() == 1);
        f.hands[1].trigger = 0.;
        p.sample(&f, &spatial::Config::default());
        f.hands[1].aim.as_mut().unwrap().position = Vec3::new(0.3, 0.2, -0.4);
        f.hands[1].trigger = 1.;
        p.sample(&f, &spatial::Config::default());
        assert!(p.warning && p.points.len() == 1);
        p.abort();
        assert_eq!(p.file.current().portals.len(), 1);
    }
}

// Layouts carry visibility rules and window offsets, never the physical anchor.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Binding {
    profile: uuid::Uuid,
    #[serde(default)]
    preset: Option<uuid::Uuid>,
    windows: BTreeMap<u64, Transform>,
    enabled: bool,
    openings: BTreeMap<uuid::Uuid, Opening>,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Opening {
    visible: bool,
    gaze: bool,
    nearby: bool,
    range: f32,
    fade: bool,
}
impl Physical {
    pub(super) fn binding(&self) -> Option<Binding> {
        let p = self.file.current();
        if self.rejected || p.uid.is_nil() {
            return None;
        }
        Some(Binding {
            profile: p.uid,
            preset: self.file.active_preset,
            windows: p.windows.clone(),
            enabled: self.file.enabled,
            openings: self.file.openings(),
        })
    }
    pub(super) fn compatible(&self, b: Option<&Binding>) -> bool {
        self.tool == Tool::Idle && self.preview.is_none() && b.is_none_or(|b| !self.rejected && self.file.knows(b.profile))
    }
    pub(super) fn switch_layout(&mut self, b: Option<&Binding>) {
        self.restore_binding(b);
        self.flush(true);
    }
    fn restore_binding(&mut self, b: Option<&Binding>) {
        if !self.compatible(b) {
            return;
        }
        let Some(b) = b else { return };
        self.file.enabled = b.enabled;
        self.file.active().windows.clone_from(&b.windows);
        self.file.apply(&b.openings);
        self.file.active_preset = b
            .preset
            .or(Some(b.profile))
            .filter(|id| self.file.presets.iter().any(|preset| preset.uid == *id));
        self.gaze.clear();
        self.inside.clear();
        self.written.clear();
        self.changed();
    }
}

impl Physical {
    pub(super) fn shown(&self) -> bool {
        self.file.enabled && self.gaze.iter().any(|b| *b)
    }
    pub(super) fn occludes(&self, point: egui::Pos2, g: &aurora_render::VrPanelGeometry, center: Vec3, q: Quat) -> bool {
        let (Some(head), Some(base)) = (self.tracking.head, self.base()) else {
            return false;
        };
        let rect = g.rect();
        // Controller rays originate at the hand. Test the visible line from
        // the headset to the hit on the quad, not the ray from the hand.
        let view = center
            + q * Vec3::new(
                (point.x / rect.width() - 0.5) * g.metres[0],
                (0.5 - point.y / rect.height()) * g.metres[1],
                0.,
            );
        self.file.current().portals.iter().enumerate().any(|(k, p)| {
            if self.gaze.get(k) != Some(&true) || self.coverage.get(k) == Some(&0) {
                return false;
            }
            let local = base.compose(p.plane.pose()).inverse().compose(head);
            let dir = local.rotation * view;
            if dir.z.abs() < 1e-6 {
                return false;
            }
            let t = -local.position.z / dir.z;
            if t <= 0. {
                return false;
            }
            let at = (local.position + t * dir).truncate().extend(0.);
            if p.inset <= 0. {
                return p.distance(at) < 0.0001;
            }
            let mut inset = p.clone();
            let mid = p.points.iter().copied().map(Vec2::from).sum::<Vec2>() / p.points.len().max(1) as f32;
            for q in &mut inset.points {
                let v = Vec2::from(*q);
                *q = (v + (mid - v).normalize_or_zero() * p.inset).into();
            }
            inset.distance(at) < 0.0001
        })
    }
}

#[path = "vr_library.rs"]
mod library;
