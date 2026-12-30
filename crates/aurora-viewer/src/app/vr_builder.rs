//! Adapter for Aurora's native BuildTool. One owner from press to release.
//! The drag camera stays fixed while the actual ray origin can translate.
use super::*;
use crate::build::{
    EditMode, Tool,
    geom::{Cam, ray_plane},
};

const CENTER: (f32, f32) = (800., 800.);
#[derive(Clone, Copy)]
pub(super) struct Edit {
    pub(super) source: EditSource,
    cam: Cam,
    point: Vec3,
    origin: Option<u64>,
    revision: u64,
    pub(super) finished: bool,
    pub(super) cancel: bool,
}
fn camera((o, d): Ray) -> Option<Cam> {
    let d = d.try_normalize()?;
    if !o.is_finite() || !d.is_finite() {
        return None;
    }
    let up = if d.z.abs() > 0.98 { Vec3::Y } else { Vec3::Z };
    let fov = 1.35;
    Some(Cam::for_world(
        o,
        o + d,
        glam::camera::rh::view::look_at_mat4(o, o + d, up),
        glam::camera::rh::proj::directx::perspective_infinite_reverse(fov, 1., 0.01),
        fov,
        [1600.; 2],
        1.,
    ))
}
fn cursor(cam: Cam, point: Vec3, (o, d): Ray) -> Option<(f32, f32)> {
    if d.dot(cam.at) < 0.18 {
        return None;
    }
    let hit = ray_plane(o, d, point, cam.at)?;
    let (x, y) = cam.project_px(hit)?;
    (x.is_finite() && y.is_finite()).then_some((x, y))
}
impl State {
    pub(in crate::app) fn handle_camera(&self) -> Option<Cam> {
        self.spatial.scene.camera
    }
    pub(in crate::app) fn edit_active(&self) -> bool {
        self.spatial.scene.engaged()
    }
}
impl App {
    pub(super) fn xr_edit_hover(&mut self, frame: SpatialFrame) {
        let vr = &self.vr_chat;
        let hand = vr.spatial.scene.trigger.or(vr.spatial.hand).unwrap_or(1);
        let local = if vr.mode() == super::super::Mode::Interface && vr.spatial.hand.is_none() {
            vr.current_ray()
        } else {
            vr.spatial.hands[hand]
                .aim
                .or(vr.spatial.hands[1 - hand].aim)
                .map_or((Vec3::ZERO, -Vec3::Z), ray)
        };
        let cam = transform(frame, local, self.world.main_region, self.vr_revision).and_then(camera);
        self.vr_chat.spatial.scene.camera = cam;
    }
    pub(super) fn xr_edit_press(&mut self, local: Ray, frame: SpatialFrame) {
        if !matches!(self.build.tool, Tool::Edit | Tool::Create) || self.vr_chat.owns_popup() || !self.world.rlva_can_build() {
            return;
        }
        let Some(r) = transform(frame, local, self.world.main_region, self.vr_revision) else {
            return;
        };
        let Some(cam) = camera(r) else { return };
        let mods = self.build_mouse_mods();
        let pick = self.xr_pick(local, frame, true);
        if pick
            .as_ref()
            .is_some_and(|p| p.hud || !self.world.rlva_can_designate(p.index, Some(p.point)))
        {
            return;
        }
        let mut target = pick.as_ref().map(|p| p.index);
        let mut hit = pick.as_ref().map(|p| p.point);
        if self.build.tool == Tool::Create {
            let Some((p, i)) = self.scene.inventory_surface(
                &self.world,
                r,
                self.vr_chat.spatial.config.reach.min(self.settings.draw_distance),
                &mut Vec::new(),
            ) else {
                return;
            };
            if i.is_some_and(|i| !self.world.rlva_can_designate(i, Some(p))) {
                return;
            }
            hit = Some(p);
            target = i;
            self.build.creation_hit = Some(crate::build::place::creation_hit(
                &self.world,
                &self.scene,
                &self.settings.build,
                r,
                p,
                i,
            ));
        }
        let surface = target.and_then(|i| {
            if self.build.edit_mode == EditMode::Face {
                self.scene.edit_touch_surface(&self.world, i, r)
            } else {
                self.scene.left_touch_surface(&self.world, i, r)
            }
        });
        if self.build.tool == Tool::Edit && self.build.edit_mode == EditMode::Face && surface.is_none() {
            return;
        }
        self.build.cam = cam;
        self.build.double_press = false;
        self.vr_chat.spatial.scene.camera = Some(cam);
        let handled = self
            .build
            .mouse_down(&mut self.world, &mut self.settings.build, hit, target, surface, CENTER, mods);
        if !handled {
            return;
        }
        if let Some(d) = &mut self.build.manip.drag {
            if !d.pivot.is_finite() || d.pivot.distance(r.0) > self.vr_chat.spatial.config.reach.min(self.settings.draw_distance) {
                self.build.manip.cancel();
                return;
            }
            d.xr = Some(r);
            let owner = self.vr_chat.spatial.scene.trigger.take();
            self.vr_chat.spatial.scene.editing = Some(Edit {
                source: owner.map_or(EditSource::Mouse, EditSource::Trigger),
                cam,
                point: d.pivot,
                origin: frame.origin,
                revision: frame.revision,
                finished: false,
                cancel: false,
            });
            self.vr_chat.spatial.hand = owner;
            self.vr_chat.spatial.turn = 0.;
            self.down.clear();
        } else {
            self.build
                .mouse_up(&mut self.world, &self.settings.build, Some(&self.scene), CENTER, mods);
        }
    }
    pub(super) fn xr_edit_grip(&mut self, i: usize, frame: SpatialFrame) -> bool {
        let input = &self.vr_chat.spatial;
        if !self.build.open
            || self.build.tool != Tool::Edit
            || self.build.selection.is_empty()
            || self.vr_chat.owns_popup()
            || input.busy()
            || !input.buttons[i].squeeze
            || input.buttons.iter().any(|h| h.trigger)
            || !self.world.rlva_can_build()
            || self.build.place.active
            || self.build.select_type(&self.world) != crate::build::SelectType::World
            || crate::ui::inventory::drag::give_count(&self.egui_ctx).is_some()
        {
            return false;
        }
        let (Some(aim), Some(grip)) = (input.hands[i].aim, input.hands[i].grip) else {
            return false;
        };
        let local = ray(aim);
        if self.vr_chat.hit(local.0, local.1).is_some() {
            return false;
        }
        let Some(r) = transform(frame, local, self.world.main_region, self.vr_revision) else {
            return false;
        };
        let Some(cam) = camera(r) else {
            return false;
        };
        let selection = &self.build.selection;
        let linked = self.build.selection_linked;
        let mode = self.build.effective_mode(self.build_mouse_mods());
        let picked = self.xr_pick(local, frame, true);
        if picked
            .as_ref()
            .is_some_and(|p| p.hud || !self.world.rlva_can_designate(p.index, Some(p.point)))
        {
            return false;
        }
        let body = self.settings.build.xr_center_carry
            && mode == EditMode::Move
            && picked.is_some_and(|pick| {
                let selected = if linked {
                    pick.index
                } else {
                    crate::build::root_of(&self.world, pick.index)
                };
                selection.iter().any(|key| self.world.objects.index_of(key) == Some(selected))
            });
        if !mode.is_manip()
            || selection.iter().any(|key| {
                self.world.objects.index_of(key).is_none_or(|idx| {
                    !crate::build::passes_select_filters(&self.world, &self.settings.build, idx)
                        || !self.world.rlva_can_designate(idx, None)
                })
            })
        {
            return false;
        }
        let start = frame.world_from_head.transform_point3(grip.position);
        let from_room = frame.world_from_head * glam::Mat4::from_rotation_translation(frame.head.rotation, frame.head.position).inverse();
        if !start.is_finite()
            || !from_room.is_finite()
            || !self.build.manip.begin_grab(
                &mut self.world,
                &self.settings.build,
                &cam,
                selection,
                linked,
                mode,
                CENTER,
                frame.sampled,
                Some(body),
            )
        {
            return false;
        }
        let Some(d) = &mut self.build.manip.drag else {
            return false;
        };
        let point = d.pivot;
        if point.distance(r.0) > input.config.reach.min(self.settings.draw_distance) || !point.is_finite() {
            self.build.manip.cancel();
            return true;
        }
        d.carry(start, from_room, r, frame.sampled, self.build.manip.lock_height);
        self.build.manip.cancel_xr = false;
        self.build.cam = cam;
        let input = &mut self.vr_chat.spatial;
        input.scene.pending = None;
        input.scene.camera = Some(cam);
        input.scene.editing = Some(Edit {
            source: EditSource::Grip(i),
            cam,
            point,
            origin: frame.origin,
            revision: frame.revision,
            finished: false,
            cancel: false,
        });
        input.hand = Some(i);
        input.turn = 0.;
        input.wait_right = true;
        true
    }

    pub(super) fn xr_edit_held(&mut self, frame: SpatialFrame) -> bool {
        let Some(mut e) = self.vr_chat.spatial.scene.editing.take() else {
            return false;
        };
        self.vr_chat.spatial.scene.pending = None;
        let input = &self.vr_chat.spatial;
        let local = match e.source.hand() {
            Some(i) => input.hands[i].aim.map(ray),
            None => {
                e.finished = !self.vr_chat.router.left_captured();
                Some(self.vr_chat.current_ray())
            }
        };
        let mode = self.build.effective_mode(self.build_mouse_mods());
        let mut valid = !e.cancel
            && !std::mem::take(&mut self.build.manip.cancel_xr)
            && self.build.open
            && self.build.tool == Tool::Edit
            && self.world.rlva_can_build()
            && e.origin == frame.origin
            && e.revision == frame.revision
            && self.build.manip.drag.as_ref().is_some_and(|d| d.xr.is_some());
        if valid && e.source.hand().is_some() {
            valid = self
                .build
                .manip
                .drag
                .as_ref()
                .is_some_and(|d| d.accepts(&self.world, &self.build.selection, self.build.selection_linked, mode));
        }
        if valid && let EditSource::Grip(i) = e.source {
            let Some(d) = &mut self.build.manip.drag else {
                return true;
            };
            if let (Some(aim), Some(grip)) = (input.hands[i].aim, input.hands[i].grip) {
                let room = frame.head.compose(aim);
                let sample = crate::build::manip::grip::Sample {
                    live: frame.world_from_head.transform_point3(grip.position),
                    room: frame.head.compose(grip).position,
                    other: input.hands[1 - i].grip.map(|p| frame.head.compose(p).position),
                    second_down: input.buttons[1 - i].squeeze,
                    ray_room: ray(room),
                    rate: input.config.edit_rate(input.hands[1].stick),
                    time: frame.sampled,
                };
                // Release commits the last rendered preview, never an unseen extra stick step.
                valid = if e.finished {
                    d.release_safe(&sample)
                } else {
                    d.advance(sample, &self.settings.build)
                };
            } else {
                valid = false;
            }
        }
        let live = local
            .filter(|_| valid)
            .and_then(|l| transform(frame, l, self.world.main_region, self.vr_revision).map(|r| (l, r)));
        if let Some((local, r)) = live
            && let Some(pos) = self.build.manip.drag.as_ref().and_then(|d| {
                if d.direct_grip() {
                    Some(CENTER)
                } else {
                    cursor(e.cam, e.point, if matches!(e.source, EditSource::Grip(_)) { d.xr? } else { r })
                }
            })
        {
            let mods = self.build_mouse_mods();
            if e.finished {
                self.build
                    .mouse_up(&mut self.world, &self.settings.build, Some(&self.scene), pos, mods);
                self.vr_chat.spatial.hand = None;
                if matches!(e.source, EditSource::Grip(_)) {
                    self.vr_chat.spatial.wait_right = true;
                } else {
                    self.vr_chat.spatial.require_neutral = true;
                }
            } else {
                self.vr_chat.spatial.scene.editing = Some(e);
                if let Some(d) = &mut self.build.manip.drag
                    && (!matches!(e.source, EditSource::Grip(_)) || d.direct_grip())
                {
                    d.xr = Some(r);
                }
                if let Some(i) = e.source.hand() {
                    self.vr_chat.spatial.scene.depth[i] = Some(r.0.distance(e.point));
                } else {
                    self.vr_chat.spatial.scene.mouse_depth = Some(r.0.distance(e.point) / local.1.length());
                }
            }
        } else {
            self.vr_chat.spatial.hand = None;
            self.build.manip.abort_spatial(&mut self.world);
            self.vr_chat.spatial.require_neutral = true;
        }
        true
    }
    pub(in crate::app) fn xr_build_frame(&mut self, engaged: bool) -> Option<(Cam, (f32, f32), bool)> {
        self.build.manip.xr_visible = engaged;
        let vr = &mut self.vr_chat;
        if !engaged
            || !self.vr_focused
            || !self.build.open
            || vr
                .spatial
                .scene
                .sample
                .is_none_or(|f| f.sampled.elapsed() > Duration::from_millis(200))
        {
            vr.spatial.scene.cancel_edit();
            vr.spatial.scene.camera = None;
        }
        if let Some(e) = vr.spatial.scene.editing
            && let Some(d) = self.build.manip.drag.as_ref()
            && let Some(r) = d.xr
            && let Some(pos) = if d.direct_grip() { Some(CENTER) } else { cursor(e.cam, e.point, r) }
        {
            return Some((e.cam, pos, false));
        }
        self.build.manip.abort_spatial(&mut self.world);
        vr.spatial
            .scene
            .camera
            .map(|cam| (cam, CENTER, vr.spatial.busy() || vr.hover().is_some()))
    }
}
#[test]
fn vr107_controller_rays_both_hands_and_invalid_poses() {
    for x in [-0.32, 0.32] {
        let o = Vec3::new(x, 0.12, 1.2);
        for at in [Vec3::X, -Vec3::Y, Vec3::Z, Vec3::new(1., 2., -0.4).normalize()] {
            let cam = camera((o, at)).unwrap();
            let p = o + at * 3.;
            assert!(cam.ray(CENTER.0, CENTER.1).1.dot(at) > 0.99999);
            let (u, v) = cursor(cam, p, (o, at)).unwrap();
            assert!((u - 800.).abs() + (v - 800.).abs() < 0.01);
            assert!(cursor(cam, p, (o, cam.left)).is_none());
            assert!(cursor(cam, p, (o, -at)).is_none());
        }
    }
    assert!(camera((Vec3::ZERO, Vec3::NAN)).is_none());
}

#[test]
fn vr107_edit_owns_mouse_or_one_hand_during_flycam_and_tracking_loss() {
    use super::super::Input;
    let mut input = Input {
        flycam: true,
        move_armed: true,
        last: Some(std::time::Instant::now()),
        ..Default::default()
    };
    input.config.speed = 1.;
    input.hands[0].stick = glam::Vec2::Y;
    input.hands[1].stick = glam::Vec2::X;
    input.hands[1].primary = true;
    let start = Edit {
        source: EditSource::Mouse,
        cam: camera((Vec3::ZERO, Vec3::X)).unwrap(),
        point: Vec3::X,
        origin: None,
        revision: 1,
        finished: false,
        cancel: false,
    };
    for owner in [None, Some(0), Some(1)] {
        input.scene.editing = Some(Edit {
            source: owner.map_or(EditSource::Mouse, EditSource::Grip),
            ..start
        });
        assert!(input.busy());
        assert_eq!(input.scene.mouse_edit(), owner.is_none());
        input.move_armed = true;
        if let Some(i) = owner {
            input.hands[i].aim = Some(Default::default());
            input.hands[i].grip = Some(Default::default());
            input.buttons[i].squeeze = true;
            input.buttons[1 - i].squeeze = true;
            input.scene.observe(input.hands, input.buttons);
            assert!(!input.scene.editing.unwrap().cancel && !input.scene.editing.unwrap().finished);
            input.flycam = false;
            input.hands[0].thumb = true;
            input.hands[0].grip = Some(Default::default());
            input.config.comfort.run = 0;
            assert!(input.run_intent(true));
            input.hands[0].thumb = false;
            assert!(!input.run_intent(true));
            input.flycam = true;
            let (walk, turn, _) = input.camera_motion(0.01, true);
            assert_eq!((walk, turn), (glam::Vec2::Y, 0.));
            input.buttons[i].squeeze = false;
            input.scene.observe(input.hands, input.buttons);
            assert!(input.scene.editing.unwrap().finished);
            input.buttons[i].squeeze = true;
            input.scene.editing = Some(Edit {
                source: owner.map_or(EditSource::Mouse, EditSource::Grip),
                ..start
            });
            input.hands[i].aim = None;
            input.scene.observe(input.hands, input.buttons);
            assert!(input.scene.editing.unwrap().cancel);
            input.scene.editing = Some(Edit {
                source: owner.map_or(EditSource::Mouse, EditSource::Grip),
                ..start
            });
            input.hands[i].aim = Some(Default::default());
            input.buttons[i].trigger = true;
            input.scene.observe(input.hands, input.buttons);
            assert!(input.scene.editing.unwrap().cancel);
            input.buttons = Default::default();
            let trigger = Edit {
                source: EditSource::Trigger(i),
                ..start
            };
            input.scene.editing = Some(trigger);
            input.hands[i].grip = None;
            input.buttons[i].trigger = true;
            input.scene.observe(input.hands, input.buttons);
            assert!(input.busy() && !input.scene.carrying() && !input.scene.mouse_edit());
            assert!(!input.scene.editing.unwrap().cancel && !input.scene.editing.unwrap().finished);
            input.buttons[i].trigger = false;
            input.scene.observe(input.hands, input.buttons);
            assert!(input.scene.editing.unwrap().finished && !input.scene.editing.unwrap().cancel);
            input.scene.editing = Some(trigger);
            input.buttons[1 - i].squeeze = true;
            input.scene.observe(input.hands, input.buttons);
            assert!(input.scene.editing.unwrap().cancel);
            input.buttons = Default::default();
            input.scene.editing = Some(trigger);
            input.hands[i].aim = None;
            input.scene.observe(input.hands, input.buttons);
            assert!(input.scene.editing.unwrap().cancel);
        } else {
            assert_eq!(input.camera_motion(0.01, true), (glam::Vec2::ZERO, 0., 0.));
        }
        input.scene.cancel_edit();
        assert!(!input.busy());
    }
}
