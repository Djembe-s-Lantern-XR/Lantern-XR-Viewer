//! One optional action set per XR session. All poses use the projection's predicted time.
use super::{GraphicsApi, xr};
use crate::{SpatialPose, VrHand};
use glam::{Quat, Vec2, Vec3};

pub(super) struct Actions {
    set: xr::ActionSet,
    paths: [xr::Path; 2],
    aim: xr::Action<xr::Posef>,
    grip: xr::Action<xr::Posef>,
    spaces: [[xr::Space; 2]; 2],
    trigger: xr::Action<f32>,
    select: xr::Action<bool>,
    squeeze: xr::Action<f32>,
    stick: xr::Action<xr::Vector2f>,
    thumb: xr::Action<bool>,
    primary: xr::Action<bool>,
    secondary: xr::Action<bool>,
    buzz: xr::Action<xr::Haptic>,
    menu: xr::Action<bool>,
}
pub(super) fn transform(p: xr::Posef) -> SpatialPose {
    let q = p.orientation;
    SpatialPose {
        position: Vec3::new(p.position.x, p.position.y, p.position.z),
        rotation: Quat::from_xyzw(q.x, q.y, q.z, q.w).normalize(),
    }
}

impl Actions {
    pub(super) fn optional(instance: &xr::Instance, session: &xr::Session<GraphicsApi>) -> Option<Self> {
        if !crate::VrFeature::Controllers.enabled() {
            return None;
        }
        match Self::new(instance, session) {
            Ok(actions) => {
                log::info!("XR controller action set attached");
                Some(actions)
            }
            Err(error) => {
                log::warn!("XR actions unavailable, retaining physical input: {error}");
                None
            }
        }
    }
    fn new(instance: &xr::Instance, session: &xr::Session<GraphicsApi>) -> super::Result<Self> {
        let path = |s: &str| instance.string_to_path(s);
        let paths = [path("/user/hand/left")?, path("/user/hand/right")?];
        let set = instance.create_action_set("aurora_windows", "Aurora VR", 0)?;
        let aim = set.create_action::<xr::Posef>("aim", "Point", &paths)?;
        let grip = set.create_action::<xr::Posef>("grip", "Hand pose", &paths)?;
        let trigger = set.create_action::<f32>("trigger", "Trigger", &paths)?;
        let select = set.create_action::<bool>("select", "Select", &paths)?;
        let squeeze = set.create_action::<f32>("squeeze", "Hold window", &paths)?;
        let stick = set.create_action::<xr::Vector2f>("stick", "Move and turn", &paths)?;
        let thumb = set.create_action::<bool>("thumb", "Stick click", &paths)?;
        let primary = set.create_action::<bool>("primary", "Primary button", &paths)?;
        let secondary = set.create_action::<bool>("secondary", "Secondary button", &paths)?;
        let menu = set.create_action::<bool>("menu", "Menu", &paths)?;
        let buzz = set.create_action::<xr::Haptic>("confirm", "Contact feedback", &paths)?;
        let mut touch = Vec::new();
        let mut simple = Vec::new();
        for (side, a, b) in [("left", "x", "y"), ("right", "a", "b")] {
            let input = |suffix: &str| path(&format!("/user/hand/{side}/input/{suffix}"));
            for bindings in [&mut touch, &mut simple] {
                bindings.push(xr::Binding::new(&aim, input("aim/pose")?));
                bindings.push(xr::Binding::new(&grip, input("grip/pose")?));
            }
            simple.push(xr::Binding::new(&select, input("select/click")?));
            simple.push(xr::Binding::new(&menu, input("menu/click")?));
            touch.extend([
                xr::Binding::new(&buzz, path(&format!("/user/hand/{side}/output/haptic"))?),
                xr::Binding::new(&trigger, input("trigger/value")?),
                xr::Binding::new(&squeeze, input("squeeze/value")?),
                xr::Binding::new(&stick, input("thumbstick")?),
                xr::Binding::new(&thumb, input("thumbstick/click")?),
                xr::Binding::new(&primary, input(&format!("{a}/click"))?),
                xr::Binding::new(&secondary, input(&format!("{b}/click"))?),
            ]);
        }
        touch.push(xr::Binding::new(&menu, path("/user/hand/left/input/menu/click")?));
        let profile = path("/interaction_profiles/oculus/touch_controller")?;
        let touch_result = instance.suggest_interaction_profile_bindings(profile, &touch).or_else(|_| {
            touch.pop();
            instance.suggest_interaction_profile_bindings(profile, &touch)
        });
        let fallback = instance.suggest_interaction_profile_bindings(path("/interaction_profiles/khr/simple_controller")?, &simple);
        if let Err(error) = touch_result {
            log::warn!("Touch bindings unavailable: {error}");
            fallback?;
        }
        let pair = |hand| -> super::Result<_> {
            Ok([
                aim.create_space(session, hand, xr::Posef::IDENTITY)?,
                grip.create_space(session, hand, xr::Posef::IDENTITY)?,
            ])
        };
        let spaces = [pair(paths[0])?, pair(paths[1])?];
        session.attach_action_sets(&[&set])?;
        Ok(Self {
            set,
            paths,
            aim,
            grip,
            spaces,
            trigger,
            select,
            squeeze,
            stick,
            thumb,
            primary,
            secondary,
            menu,
            buzz,
        })
    }

    pub(super) fn sync(&self, session: &xr::Session<GraphicsApi>) -> bool {
        // Keep the positive SESSION_NOT_FOCUSED result that the Result<()> wrapper discards.
        let sets = [xr::ActiveActionSet::new(&self.set)];
        let info = xr::sys::ActionsSyncInfo {
            ty: xr::sys::ActionsSyncInfo::TYPE,
            next: std::ptr::null(),
            count_active_action_sets: 1,
            active_action_sets: sets.as_ptr().cast(),
        };
        // SAFETY: one attached set, transparent ActiveActionSet storage lives across the call.
        let result = unsafe { (session.instance().fp().sync_actions)(session.as_raw(), &info) };
        use std::sync::atomic::Ordering::Relaxed;
        crate::XR_SYNC.store(result.into_raw(), Relaxed);
        if result != xr::sys::Result::SUCCESS {
            crate::XR_ACTIVE.store(0, Relaxed);
            return false;
        }
        true
    }

    pub(super) fn sample(
        &self,
        session: &xr::Session<GraphicsApi>,
        base: &xr::Space,
        time: xr::Time,
        permissions: [super::hands::Permission; 2],
    ) -> [VrHand; 2] {
        use std::sync::atomic::Ordering::Relaxed;
        let mut mask = 0;
        let haptic = crate::vr_portal::HAPTIC.swap(0, Relaxed);
        if let Some(&hand) = self.paths.get(haptic.wrapping_sub(1))
            && permissions[haptic - 1].0
        {
            let _ = self.buzz.apply_feedback(
                session,
                hand,
                &xr::HapticVibration::new()
                    .amplitude(0.45)
                    .frequency(0.)
                    .duration(xr::Duration::from_nanos(45000000)),
            );
        }
        let hands = std::array::from_fn(|i| {
            permissions[i].sample(|| {
                let hand = self.paths[i];
                let pose = |action: &xr::Action<xr::Posef>, space: &xr::Space| {
                    if !action.is_active(session, hand).ok()? {
                        return None;
                    }
                    let loc = space.locate(base, time).ok()?;
                    if !loc
                        .location_flags
                        .contains(xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID)
                    {
                        return None;
                    }
                    if !loc
                        .location_flags
                        .contains(xr::SpaceLocationFlags::POSITION_TRACKED | xr::SpaceLocationFlags::ORIENTATION_TRACKED)
                    {
                        return None;
                    }
                    let p = transform(loc.pose);
                    (p.position.is_finite() && p.rotation.is_finite()).then_some(p)
                };
                let pressed = |a: &xr::Action<bool>| a.state(session, hand).is_ok_and(|v| v.is_active && v.current_state);
                let value = |a: &xr::Action<f32>| a.state(session, hand).ok().filter(|v| v.is_active).map_or(0., |v| v.current_state);
                let stick = self
                    .stick
                    .state(session, hand)
                    .ok()
                    .filter(|s| s.is_active)
                    .map(|s| Vec2::new(s.current_state.x, s.current_state.y))
                    .filter(|v| v.is_finite())
                    .unwrap_or_default();
                // An inactive action is a loss of input, not a button-up.
                // A stale aim must not commit a pending inventory drop.
                let select = self.select.state(session, hand).ok().filter(|v| v.is_active);
                let trigger = self
                    .trigger
                    .state(session, hand)
                    .ok()
                    .filter(|v| v.is_active && v.current_state.is_finite());
                if select.is_some() || trigger.is_some() {
                    mask |= 1 << i;
                }
                if self.aim.is_active(session, hand).unwrap_or(false) {
                    mask |= 4 << i;
                }
                let aim = if select.is_some() || trigger.is_some() {
                    pose(&self.aim, &self.spaces[i][0])
                } else {
                    None
                };
                let grip = pose(&self.grip, &self.spaces[i][1]);
                if aim.is_some() {
                    mask |= 16 << i;
                }
                if grip.is_some() {
                    mask |= 64 << i;
                }
                VrHand {
                    aim,
                    grip,
                    trigger: if select.is_some_and(|s| s.current_state) {
                        1.
                    } else {
                        trigger.map_or(0., |t| t.current_state)
                    },
                    squeeze: value(&self.squeeze),
                    stick,
                    thumb: pressed(&self.thumb),
                    primary: pressed(&self.primary),
                    secondary: pressed(&self.secondary),
                    menu: pressed(&self.menu),
                }
            })
        });
        crate::XR_ACTIVE.store(mask, Relaxed);
        hands
    }
}
