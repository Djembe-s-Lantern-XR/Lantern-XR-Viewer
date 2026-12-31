//! User adjustments to Aurora's third-person orbit. The room transform and
//! physical head pose never enter saved camera settings.
use super::*;
use glam::Vec2;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Position {
    pub yaw: f32,
    pub distance: f32,
    pub height: f32,
    pub side: f32,
}

impl Default for Position {
    fn default() -> Self {
        Self {
            yaw: 0.,
            distance: 1.,
            height: 0.,
            side: 0.,
        }
    }
}

fn angle(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Adjustment {
    pub yaw: f32,
    pub pan: Vec2,
    pub zoom: f32, // logarithmic distance change
    pub preset: Option<f32>,
    pub distance: Option<f32>,
    pub height: Option<f32>,
}

impl Adjustment {
    pub fn drag(mode: ToolMode, delta: Vec2, width: f32, radius: f32) -> Self {
        // LLToolCamera's horizontal orbit, exponential zoom and depth-scaled
        // pan. VR raises the level boom instead of pitching the headset.
        let k = TAU / width.max(1.);
        match mode {
            ToolMode::Zoom => Self {
                yaw: -delta.x * k,
                zoom: -delta.y * 0.99f32.ln(),
                ..Self::default()
            },
            ToolMode::Orbit => Self {
                yaw: -delta.x * k,
                pan: Vec2::Y * delta.y * k * radius,
                ..Self::default()
            },
            ToolMode::Pan => Self {
                pan: delta * (3. * radius / width.max(1.)),
                ..Self::default()
            },
        }
    }

    pub fn wheel(steps: f32) -> Self {
        Self {
            zoom: -steps * std::f32::consts::LN_2 * 0.25,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Orbit {
    remaining: f32,
    // Aurora's desktop follow preset may itself face the avatar.
    base_yaw: f32,
    pan: Vec2,
    goal: Vec2,
    half_life: f32,
    // Keep the user's existing locomotion basis independent of a photo orbit.
    walk_offset: f32,
}

impl Camera {
    fn avatar_base_yaw(&self, s: &CameraSettings) -> f32 {
        let direction = self.focus_initial(s) - self.offset_initial(s) * self.zoom_fraction * self.offset_scale(s);
        direction.y.atan2(direction.x)
    }

    // Ordinary turn input still steers travel. Photo adjustments below
    // change the same native boom without steering the walking frame.
    pub(super) fn turn_avatar_boom(&mut self, radians: f32) {
        self.orbit_yaw += radians;
        if let Some(orbit) = &mut self.vr_adjusted {
            orbit.walk_offset = angle(orbit.walk_offset + radians);
        }
    }

    pub(crate) fn avatar_walk_view(&self, rig_yaw: f32) -> Mat4 {
        if let Some(orbit) = self.vr_adjusted.filter(|_| self.focus_on_avatar) {
            let forward = Quat::from_rotation_z(rig_yaw + orbit.walk_offset) * Vec3::X;
            glam::camera::rh::view::look_to_mat4(self.position, forward, Vec3::Z)
        } else {
            self.vr_view(rig_yaw)
        }
    }

    pub(crate) fn avatar_position(&self) -> Option<Position> {
        let orbit = self.vr_adjusted?;
        (self.vr_mode == Some(VrView::Avatar) && self.focus_on_avatar).then(|| Position {
            yaw: angle(self.orbit_yaw + orbit.base_yaw + orbit.remaining),
            distance: self.zoom_fraction,
            height: orbit.goal.y,
            side: orbit.goal.x,
        })
    }

    pub(crate) fn adjust_avatar(&mut self, edit: Adjustment, rig_yaw: f32, agent: &mut AgentState, s: &CameraSettings, smoothing: f32) {
        if self.vr_mode != Some(VrView::Avatar)
            || !self.focus_on_avatar
            || !self.third_person()
            || !edit.pan.is_finite()
            || !edit.yaw.is_finite()
            || !edit.zoom.is_finite()
            || [edit.preset, edit.distance, edit.height]
                .into_iter()
                .flatten()
                .any(|v| !v.is_finite())
        {
            return;
        }
        if self.vr_adjusted.is_none() {
            let forward = self.vr_view(rig_yaw).inverse().transform_vector3(Vec3::NEG_Z);
            let heading = forward.y.atan2(forward.x);
            let base_yaw = self.avatar_base_yaw(s);
            self.orbit_yaw = angle(heading - self.seat_camera_heading.unwrap_or(agent.yaw) - base_yaw);
            self.vr_adjusted = Some(Orbit {
                base_yaw,
                walk_offset: angle(heading - rig_yaw),
                ..Orbit::default()
            });
            self.vr_travel_heading = None;
            self.vr_heading_offset = 0.;
            self.vr_center_goal = None;
            self.vr_center_offset = Vec3::ZERO;
            self.vr_avatar_arrival = VrAvatarArrival::Idle;
            self.vr_frame_on_entry = false;
        }
        let orbit = self.vr_adjusted.as_mut().expect("initialized above");
        orbit.half_life = smoothing.clamp(0., 0.35);
        if let Some(yaw) = edit.preset {
            orbit.remaining = angle(yaw - self.orbit_yaw - orbit.base_yaw);
            orbit.goal.x = 0.;
        }
        orbit.remaining = angle(orbit.remaining + edit.yaw);
        orbit.goal.x = (orbit.goal.x + edit.pan.x).clamp(-4., 4.);
        orbit.goal.y = (edit.height.unwrap_or(orbit.goal.y) + edit.pan.y).clamp(-2., 4.);
        if edit.distance.is_some() || edit.zoom != 0. {
            let fraction = (edit.distance.unwrap_or(self.zoom_fraction) * edit.zoom.exp()).clamp(MIN_ZOOM_FRACTION, MAX_ZOOM_FRACTION);
            let meters = self.zoom_distance() - fraction * self.initial_distance(s);
            self.vr_request(vr::FramingInput {
                recenter: false,
                zoom: meters.signum(),
            });
            self.orbit_in_with_mouselook(meters, agent, s, false);
        }
    }

    pub(super) fn advance_avatar_orbit(&mut self, f: &FrameInput, s: &CameraSettings) -> Vec3 {
        let base_yaw = self.avatar_base_yaw(s);
        let Some(orbit) = &mut self.vr_adjusted else { return Vec3::ZERO };
        if self.vr_last_frame != Some(f.now) {
            let t = if orbit.half_life <= 0. {
                1.
            } else {
                interpolant(orbit.half_life, f.dt)
            };
            let step = orbit.remaining * t;
            self.orbit_yaw = angle(self.orbit_yaw + step + orbit.base_yaw - base_yaw);
            orbit.base_yaw = base_yaw;
            orbit.remaining -= step;
            orbit.pan += (orbit.goal - orbit.pan) * t;
        }
        Vec3::new(0., orbit.pan.x, orbit.pan.y)
    }
}
