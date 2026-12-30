//! Physical editor transactions. Draft geometry never goes to disk until accepted.
use super::*;
impl Portal {
    pub(super) fn distance(&self, head: Vec3) -> f32 {
        let q = head.truncate();
        let mut squared = f32::INFINITY;
        let mut inside = false;
        for (a, b) in self.points.iter().zip(self.points.iter().cycle().skip(1)) {
            let (a, b) = (Vec2::from(*a), Vec2::from(*b));
            let ab = b - a;
            let t = ((q - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0., 1.);
            squared = squared.min(q.distance_squared(a + ab * t));
            if (a.y > q.y) != (b.y > q.y) && q.x < a.x + ab.x * (q.y - a.y) / ab.y {
                inside = !inside;
            }
        }
        if inside { head.z.abs() } else { (squared + head.z * head.z).sqrt() }
    }
    pub(super) fn handles(&self) -> Vec<Vec2> {
        if self.primitive.is_none() {
            return self.points.iter().copied().map(Vec2::from).collect();
        }
        let mut lo = Vec2::splat(f32::INFINITY);
        let mut hi = -lo;
        for p in &self.points {
            lo = lo.min((*p).into());
            hi = hi.max((*p).into());
        }
        vec![lo, hi]
    }
}
impl Profile {
    pub(super) fn replace_anchor(&mut self, next: Desk) {
        if let Some(d) = &self.desk
            && d.room_only != next.room_only
            && d.stage == next.stage
        {
            // First measurement (or its undo) changes coordinate conventions.
            // Convert existing provisional room drawings without moving them.
            let keep = next.base.pose().inverse().compose(d.base.pose());
            for p in &mut self.portals {
                p.plane = keep.compose(p.plane.pose()).into();
            }
        }
        self.previous = self.desk.replace(next);
    }
}
impl Physical {
    pub(super) fn remember(&mut self) {
        let d = &mut self.file.active().prefs;
        d.shape = self.shape;
        d.mode = if self.depth_laser {
            2
        } else if self.laser {
            1
        } else {
            0
        };
        d.tilt = self.tilt;
        d.height = self.height;
        d.depth = self.plane_depth;
        d.laser_m = self.laser_m;
    }
    pub(super) fn realign(&self) -> Option<Desk> {
        let mut desk = self.file.current().desk.clone()?;
        let origin = Vec3::from(desk.points[0]);
        let rotation = if self.anchors == 2 {
            let a = (Vec3::from(desk.points[1]) - origin).with_y(0.).try_normalize()?;
            let b = (self.points[1] - self.points[0]).with_y(0.);
            if b.length() < 0.1 {
                return None;
            }
            Quat::from_rotation_y(a.cross(b).y.atan2(a.dot(b)))
        } else {
            Quat::IDENTITY
        };
        desk.rebase(Pose {
            position: self.points[0] - rotation * origin,
            rotation,
        });
        Some(desk)
    }
    pub(super) fn accept(&mut self) {
        let Some(mut d) = self.preview.take() else { return };
        d.uncertain = false;
        d.stage = self.tracking.stage;
        self.file.active().replace_anchor(d);
        self.local_ok = true;
        self.written.clear();
        self.refresh = true;
        self.changed();
        self.flush(true);
        if std::mem::take(&mut self.resume) && self.tracked[self.file.hand] {
            self.begin(Tool::Draw)
        }
    }
    pub(super) fn restore(&mut self) {
        let p = self.file.active();
        if let Some(d) = p.previous.take() {
            p.replace_anchor(d);
        }
        self.reset();
        self.changed();
    }
    pub(super) fn move_desk(&mut self, hand: Pose, now: [bool; 4], edge: [bool; 4], stick: Vec2, dt: f32) {
        if edge[1] {
            self.preview = None;
            self.abort();
            return;
        }
        // Leave the canvas as soon as the grip is released. Keep the
        // preview pending until the adjacent Confirm button is pressed.
        if edge[0] || edge[2] || (!now[3] && self.aligning.is_some()) {
            self.abort();
            return;
        }
        let Some(preview) = &mut self.preview else { return };
        if now[3] {
            let (start, old) = self.aligning.get_or_insert_with(|| (hand, preview.clone()));
            let mut rotation = hand.rotation * start.rotation.inverse();
            if !self.full_tilt {
                rotation = Quat::from_rotation_y(rotation.to_euler(glam::EulerRot::YXZ).0);
            }
            *preview = old.clone();
            preview.rebase(Pose {
                rotation,
                position: hand.position - rotation * start.position,
            });
        } else {
            self.aligning = None;
            if stick.length() > 0.22 {
                preview.rebase(Pose {
                    rotation: Quat::IDENTITY,
                    position: Vec3::new(stick.x, stick.y, 0.) * 0.045 * dt,
                });
            }
        }
        self.refresh = true;
    }
    pub(super) fn edit_marker(&mut self, hand: Pose, h: aurora_render::VrHand, now: [bool; 4], edge: [bool; 4]) {
        let Some(base) = self.base() else { return };
        let p = &self.file.current().portals[self.selected];
        if p.locked {
            self.abort();
            return;
        }
        if edge[2] {
            if !triangles(&p.points.iter().copied().map(Vec2::from).collect::<Vec<_>>()).is_empty() {
                self.commit_portal();
                self.abort();
                self.changed()
            } else {
                self.invalid = true
            }
            return;
        }
        let plane = base.compose(p.plane.pose());
        let point = if self.laser || self.depth_laser {
            let Some(hit) = h.aim.and_then(|a| intersect(plane, self.tracking.head?.compose(a))) else {
                self.target = None;
                return;
            };
            hit
        } else {
            hand.position + hand.rotation * Vec3::from(self.file.tip)
        };
        let at = (plane.rotation.inverse() * (point - plane.position)).truncate();
        let handles = p.handles();
        let mut best = 0.05;
        self.target = None;
        for (i, &a) in handles.iter().enumerate() {
            let b = handles[(i + 1) % handles.len()];
            for (q, insert) in [(a, false), ((a + b) * 0.5, true)] {
                if (!insert || p.primitive.is_none()) && q.distance(at) < best {
                    best = q.distance(at);
                    self.target = Some((i, insert));
                }
            }
        }
        let p = &mut self.file.active().portals[self.selected];
        if edge[1] || edge[3] {
            self.moving = None;
            if edge[1]
                && let Some((i, false)) = self.target
                && p.primitive.is_none()
                && p.points.len() > 3
            {
                self.undo.push(p.clone());
                self.redo.clear();
                p.points.remove(i);
                self.target = None;
            } else {
                let (from, to) = if edge[1] {
                    (&mut self.undo, &mut self.redo)
                } else {
                    (&mut self.redo, &mut self.undo)
                };
                if let Some(prev) = from.pop() {
                    to.push(std::mem::replace(p, prev));
                }
            }
            return;
        }
        if edge[0]
            && let Some((i, insert)) = self.target
        {
            if insert && p.points.len() >= 160 {
                return;
            }
            self.undo.push(p.clone());
            self.redo.clear();
            if insert {
                p.points.insert(i + 1, at.to_array())
            }
            self.moving = Some(i + usize::from(insert));
        }
        if !now[0] {
            self.moving = None;
        }
        if let Some(i) = self.moving
            && at.length() < 5.
        {
            if let Some(shape) = p.primitive {
                let other = handles[1 - i];
                let pts = outline(shape, &[at.extend(0.), other.extend(0.)]);
                if !pts.is_empty() {
                    p.points = pts.into_iter().map(|p| p.to_array()).collect();
                }
            } else {
                p.points[i] = at.to_array();
            }
        }
    }
    fn strip_pose() -> Pose {
        Pose {
            position: Vec3::new(0., 0.30, -1.1),
            rotation: Quat::from_rotation_x(0.265),
        }
    }
    fn strip_button(i: usize) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(76. + i as f32 * 380., 112.), egui::vec2(368., 104.))
    }
    pub(super) fn strip_hit(aim: Pose) -> Option<usize> {
        let pose = Self::strip_pose();
        let hit = intersect(pose, aim)?;
        let q = pose.rotation.inverse() * (hit - pose.position);
        let px = egui::pos2(640. + q.x * 1280. / 0.94, 120. - q.y * 1280. / 0.94);
        (0..3).find(|&i| Self::strip_button(i).contains(px))
    }
    pub(super) fn strip_action(&mut self, i: usize) {
        match i {
            0 => {
                match self.tool {
                    Tool::Align => {
                        self.preview = self.file.current().desk.clone();
                        self.aligning = None;
                    }
                    Tool::Points | Tool::Adjust => {
                        self.moving = None;
                        self.drag = None;
                        if let Some(p) = self.undo.pop().or_else(|| self.original.clone()) {
                            self.redo.push(std::mem::replace(&mut self.file.active().portals[self.selected], p));
                        }
                    }
                    _ => {
                        self.points.pop();
                        self.heights.pop();
                        self.samples.clear();
                    }
                }
                self.warning = false;
                self.invalid = false;
                self.refresh = true;
            }
            1 => {
                self.preview = None;
                self.abort();
            }
            2 => match self.tool {
                Tool::Align => {
                    if self.preview.is_some() {
                        self.abort();
                        self.accept();
                    }
                }
                Tool::Adjust | Tool::Points => {
                    let p = &self.file.current().portals[self.selected];
                    if triangles(&p.points.iter().copied().map(Vec2::from).collect::<Vec<_>>()).is_empty() {
                        self.invalid = true;
                        return;
                    }
                    self.commit_portal();
                    self.abort();
                    self.changed();
                }
                Tool::Draw => self.finish_outline(),
                Tool::Calibrate => self.invalid = true,
                Tool::Idle => {}
            },
            _ => {}
        }
    }
    pub(in crate::app::vr_chat) fn guide(&mut self, panels: &mut super::super::Panels) {
        use aurora_render::{VrPanelFrame, VrPanelGeometry, VrPanelMailbox};
        let tip = match self.tool {
            Tool::Calibrate => match self.points.len() {
                0 => tr!("lx-c1"),
                1 => tr!("lx-c2"),
                _ => tr!("lx-c3"),
            },
            Tool::Align => tr!("desk-grip"),
            Tool::Points => tr!("lx-points-help"),
            Tool::Adjust => tr!("lx-portal-grip"),
            _ if self.warning => tr!("lx-flatten"),
            _ if self.invalid => tr!("lx-invalid"),
            _ if self.shape == 4 => tr!("lx-free-help"),
            _ if self.shape == 3 => tr!("lx-poly-help"),
            _ if self.points.is_empty() => tr!("lx-first"),
            _ => tr!("lx-second"),
        };
        let text = if self.depth_laser && self.tool == Tool::Draw {
            format!("{tip} · {:.2} m", self.laser_m)
        } else {
            tip.to_owned()
        };
        let key = format!("{text}/{:?}", self.guide_hover);
        if self.guide.as_ref().is_none_or(|(old, _)| *old != key) {
            let mailbox = self.guide.as_ref().map(|(_, m)| m.clone()).unwrap_or_else(|| {
                std::sync::Arc::new(VrPanelMailbox::with_geometry(VrPanelGeometry {
                    pixels: [1280, 240],
                    metres: [0.94, 0.17625],
                    distance: 1.,
                    drop: 0.,
                    text_scale: 1.,
                }))
            });
            let ctx = egui::Context::default();
            crate::ui::fonts::apply(&ctx, "Inter");
            let out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 240.))),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.put(
                            egui::Rect::from_min_size(egui::pos2(18., 5.), egui::vec2(1244., 100.)),
                            egui::Label::new(egui::RichText::new(&text).size(27.).color(egui::Color32::WHITE)).wrap(),
                        );
                        for (i, label) in [tr!("inventory-undo"), tr!("common-cancel"), tr!("lx-confirm")]
                            .into_iter()
                            .enumerate()
                        {
                            let color = if self.guide_hover == Some(i) {
                                egui::Color32::from_rgb(26, 128, 175)
                            } else {
                                egui::Color32::from_rgb(45, 64, 83)
                            };
                            ui.put(
                                Self::strip_button(i),
                                egui::Button::new(egui::RichText::new(label).size(32.).strong().color(egui::Color32::WHITE)).fill(color),
                            );
                        }
                    });
                },
            );
            mailbox.publish_complete(VrPanelFrame::new(&ctx, out));
            self.guide = Some((key, mailbox));
        }
        if let Some((_, m)) = &self.guide {
            m.set_pointer(Self::strip_pose());
            panels.push((VrWindowId(1006), m.clone()))
        }
    }
}
