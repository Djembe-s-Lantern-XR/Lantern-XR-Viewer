use super::*;

fn rig() -> Rig {
    let xml = include_bytes!("../../../assets/character/avatar_skeleton.xml");
    Rig::new(&aurora_assets::Skeleton::parse(xml).expect("skeleton"))
}

fn frame(now: Instant) -> SpatialFrame {
    let mut sample = SpatialFrame {
        tracking: Default::default(),
        world_from_head: Mat4::from_cols(
            Vec3::NEG_Y.extend(0.),
            Vec3::Z.extend(0.),
            Vec3::NEG_X.extend(0.),
            Vec3::ZERO.extend(1.),
        ),
        origin: Some(7),
        revision: 3,
        hands: Default::default(),
        joints: Default::default(),
        head: Default::default(),
        sampled: now,
        rebased: false,
    };
    for (hand, x) in sample.hands.iter_mut().zip([-0.2, 0.2]) {
        hand.grip = Some(SpatialPose {
            position: Vec3::new(x, -0.24, -0.29),
            rotation: Quat::IDENTITY,
        });
    }
    sample
}

fn original_alignment() -> ArmSettings {
    ArmSettings {
        enabled: true,
        wrist_pitch_deg: 0,
        ..Default::default()
    }
}

fn drive(mode: VrView, sample: &mut SpatialFrame) -> Tracker {
    let mut tracker = Tracker::default();
    for _ in 0..12 {
        sample.sampled += Duration::from_millis(14);
        tracker.update(Some(sample), Some(mode), Some(7), 3, original_alignment(), sample.sampled);
    }
    tracker
}

fn solve(t: &Tracker, model: Mat4, rig: &Rig) -> Option<Vec<Quat>> {
    t.targets(model)?.solve(rig, &rig.local_rot, Vec3::ZERO, &rig.local_pos, &rig.scale)
}

#[test]
fn both_palms_follow_grips_on_the_real_rig_without_a_button_press() {
    let rig = rig();
    let base = rig.world_with(&rig.local_rot, Vec3::ZERO, &rig.local_pos, &rig.scale);
    let eye = |name: &str| base[rig.names[name]].w_axis.truncate();
    let center = (eye("mEyeLeft") + eye("mEyeRight")) * 0.5;
    let model = Mat4::from_rotation_translation(Quat::from_rotation_z(0.86), Vec3::new(128., 37., 24.));
    let mut f = frame(Instant::now());
    f.world_from_head = model * Mat4::from_translation(center) * f.world_from_head;
    f.hands[1].grip.as_mut().unwrap().rotation = Quat::from_rotation_x(0.35);
    let t = drive(VrView::FirstPerson, &mut f);
    let rotations = solve(&t, model, &rig).unwrap();
    let world = rig.world_with(&rotations, Vec3::ZERO, &rig.local_pos, &rig.scale);
    for (i, side) in [1., -1.].into_iter().enumerate() {
        let grip = f.hands[i].grip.unwrap();
        let wrist = model * world[rig.names[BONES[i][2]]];
        let actual = wrist.transform_point3(Vec3::Y * side * 0.065);
        let expected = f.world_from_head.transform_point3(grip.position);
        assert!(actual.distance(expected) < 0.0001, "{actual:?} expected {expected:?}");
        let fingers = wrist.transform_vector3(Vec3::Y * side).normalize();
        assert!(fingers.dot(f.world_from_head.transform_vector3(grip.rotation * Vec3::NEG_Z)) > 0.999);
    }
    for (j, name) in rig.canonical_names.iter().enumerate() {
        if !BONES.iter().flatten().any(|&n| n == name) {
            assert_eq!(rotations[j], rig.local_rot[j]);
        }
    }
    f.world_from_head.w_axis += Vec3::new(5., -8., 2.).extend(0.);
    let orbit = solve(&drive(VrView::Avatar, &mut f), model, &rig).unwrap();
    assert!(rotations.iter().zip(orbit).all(|(a, b)| a.dot(b).abs() > 0.9999));
}

#[test]
fn out_of_reach_does_not_stretch_and_release_is_independent() {
    let rig = rig();
    let mut f = frame(Instant::now());
    f.hands[0].grip.as_mut().unwrap().position.z = -2.5;
    let mut t = drive(VrView::Avatar, &mut f);
    let rotations = solve(&t, Mat4::IDENTITY, &rig).unwrap();
    let world = rig.world_with(&rotations, Vec3::ZERO, &rig.local_pos, &rig.scale);
    let [a, b, w] = BONES[0].map(|name| world[rig.names[name]].w_axis.truncate());
    assert!((a.distance(b) - 0.248).abs() < 0.002);
    assert!((b.distance(w) - 0.205).abs() < 0.002);
    assert!(a.distance(w) > 0.45);
    f.hands[0].grip = None;
    for i in 0..12 {
        f.sampled += Duration::from_millis(14);
        t.update(Some(&f), Some(VrView::Avatar), Some(7), 3, original_alignment(), f.sampled);
        if i == 0 {
            assert!(t.hands[0].blend > 0.0 && t.hands[0].blend < 1.0);
        }
    }
    let released = solve(&t, Mat4::IDENTITY, &rig).unwrap();
    for name in BONES[0] {
        assert_eq!(released[rig.names[name]], rig.local_rot[rig.names[name]]);
    }
    assert_ne!(released[rig.names["mWristRight"]], rig.local_rot[rig.names["mWristRight"]]);
    f.hands[1].grip = None;
    t.update(Some(&f), Some(VrView::Avatar), Some(7), 3, original_alignment(), f.sampled);
    t.update(
        None,
        Some(VrView::Avatar),
        Some(7),
        3,
        original_alignment(),
        f.sampled + Duration::from_millis(201),
    );
    assert!(t.targets(Mat4::IDENTITY).is_none());
}

#[test]
fn no_stale_pose_on_disable_exit_focus_loss_flycam_or_origin_change() {
    let first = Some(VrView::FirstPerson);
    for (mode, origin, revision, enabled, rebased) in [
        (first, Some(7), 3, false, false),
        (None, Some(7), 3, true, false),
        (Some(VrView::Flycam), Some(7), 3, true, false),
        (first, Some(8), 3, true, false),
        (first, Some(7), 4, true, false),
        (first, Some(7), 3, true, true),
    ] {
        let mut f = frame(Instant::now());
        let mut t = drive(VrView::FirstPerson, &mut f);
        assert!(t.targets(Mat4::IDENTITY).is_some());
        f.rebased = rebased;
        t.update(
            Some(&f),
            mode,
            origin,
            revision,
            ArmSettings {
                enabled,
                ..original_alignment()
            },
            f.sampled,
        );
        assert!(t.targets(Mat4::IDENTITY).is_none());
    }
}

#[test]
fn invalid_samples_or_incomplete_rig_fall_back_to_animation() {
    let mut f = frame(Instant::now());
    f.hands[0].grip.as_mut().unwrap().position.x = f32::NAN;
    f.hands[1].grip.as_mut().unwrap().rotation = Quat::NAN;
    assert!(drive(VrView::Avatar, &mut f).targets(Mat4::IDENTITY).is_none());
    let mut f = frame(Instant::now());
    let mut t = drive(VrView::Avatar, &mut f);
    let mut rig = rig();
    rig.names.remove("mWristLeft");
    rig.names.remove("mShoulderRight");
    assert!(solve(&t, Mat4::IDENTITY, &rig).is_none());
    assert!(t.targets(Mat4::ZERO).is_none());
    t.update(
        Some(&f),
        Some(VrView::Avatar),
        Some(7),
        3,
        original_alignment(),
        f.sampled + Duration::from_millis(205),
    );
    assert!(t.targets(Mat4::IDENTITY).is_none());
}

#[test]
fn displayed_pose_reverts_without_overwriting_the_animation() {
    let rig = rig();
    let mut f = frame(Instant::now());
    let t = drive(VrView::Avatar, &mut f);
    let mut controller = super::super::anim::Controller::default();
    let mut palette = vec![[[0.; 4]; 4]; rig.len()];
    controller.evaluate(&rig, f.sampled, None, &mut palette);
    let wrist = rig.names["mWristLeft"];
    let original = palette[wrist];
    controller.vr_arms = t.targets(Mat4::IDENTITY);
    controller.evaluate(&rig, f.sampled, None, &mut palette);
    assert_ne!(original, palette[wrist]);
    controller.vr_arms = None;
    controller.evaluate(&rig, f.sampled, None, &mut palette);
    assert_eq!(original, palette[wrist]);
}

#[test]
fn previous_preview_preferences_keep_strength_and_gain_the_wrist_correction() {
    let old: ArmSettings = serde_json::from_str(r#"{"enabled":true,"strength":74}"#).unwrap();
    assert!(old.enabled);
    assert_eq!(old.strength, 74);
    assert_eq!(old.wrist_pitch_deg, -90);
}

#[test]
fn upright_grips_point_fingers_forward_on_both_wrists_and_zero_restores_up() {
    let rig = rig();
    let mut f = frame(Instant::now());
    let rest = rig.world_with(&rig.local_rot, Vec3::ZERO, &rig.local_pos, &rig.scale);
    let eye = |name: &str| rest[rig.names[name]].w_axis.truncate();
    let pivot = (eye("mEyeLeft") + eye("mEyeRight")) * 0.5;
    f.world_from_head = Mat4::from_translation(pivot) * f.world_from_head;
    for hand in &mut f.hands {
        hand.grip.as_mut().unwrap().rotation = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    }
    let mut t = drive(VrView::FirstPerson, &mut f);
    for (settings, expected) in [
        (original_alignment(), Vec3::Z),
        (
            ArmSettings {
                enabled: true,
                ..Default::default()
            },
            Vec3::X,
        ),
        (
            ArmSettings {
                wrist_pitch_deg: -45,
                ..original_alignment()
            },
            (Vec3::X + Vec3::Z).normalize(),
        ),
        (original_alignment(), Vec3::Z),
    ] {
        f.sampled += Duration::from_millis(14);
        t.update(Some(&f), Some(VrView::FirstPerson), Some(7), 3, settings, f.sampled);
        let rotations = solve(&t, Mat4::IDENTITY, &rig).unwrap();
        let joints = rig.world_with(&rotations, Vec3::ZERO, &rig.local_pos, &rig.scale);
        for (i, side) in [1., -1.].into_iter().enumerate() {
            let wrist = joints[rig.names[BONES[i][2]]];
            let direction = wrist.transform_vector3(side * Vec3::Y).normalize();
            assert!(direction.dot(expected) > 0.9999, "side {i} direction {direction:?}");
            let palm = wrist.transform_point3(side * Vec3::Y * 0.065);
            assert!(palm.distance(f.world_from_head.transform_point3(f.hands[i].grip.unwrap().position)) < 0.0001);
        }
    }
}

#[test]
fn pitch_follows_controller_roll_and_does_not_change_the_ray() {
    let mut f = frame(Instant::now());
    let mut t = Tracker::default();
    for (hand, roll) in f.hands.iter_mut().zip([0.65, -0.65]) {
        let p = hand.grip.as_mut().unwrap();
        p.rotation = Quat::from_rotation_z(roll) * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        hand.aim = Some(*p);
    }
    let original = f.hands;
    t.update(
        Some(&f),
        Some(VrView::FirstPerson),
        Some(7),
        3,
        ArmSettings {
            enabled: true,
            ..Default::default()
        },
        f.sampled,
    );
    for (i, pose) in t.hands.iter().enumerate() {
        assert!((pose.pose.rotation * Vec3::NEG_Z).dot(Vec3::X) > 0.9999);
        assert_eq!(original[i].aim, f.hands[i].aim);
        assert_eq!(original[i].grip, f.hands[i].grip);
    }
}

#[test]
fn rolling_each_grip_swivels_its_elbow_around_a_stationary_palm() {
    let rig = rig();
    let solve_roll = |i: usize, angle: f32, steer: bool| {
        let mut f = frame(Instant::now());
        f.hands[i].grip.as_mut().unwrap().rotation = Quat::from_rotation_z(angle);
        let mut t = drive(VrView::Avatar, &mut f);
        t.settings.steer_elbows = steer;
        let rotations = solve(&t, Mat4::IDENTITY, &rig).unwrap();
        let world = rig.world_with(&rotations, Vec3::ZERO, &rig.local_pos, &rig.scale);
        let elbow = world[rig.names[BONES[i][1]]].w_axis.truncate();
        let wrist = world[rig.names[BONES[i][2]]];
        let palm = wrist.transform_point3(Vec3::Y * if i == 0 { 0.065 } else { -0.065 });
        (elbow, palm)
    };
    for i in 0..2 {
        let (before, contact) = solve_roll(i, -0.8, true);
        let (after, rolled) = solve_roll(i, 0.8, true);
        assert!(before.distance(after) > 0.035, "{before:?} {after:?}");
        assert!(contact.distance(rolled) < 0.0001);
        assert!(solve_roll(i, -0.8, false).0.distance(solve_roll(i, 0.8, false).0) < 0.0001);
    }
}

#[test]
fn forearm_twist_preserves_contact_and_orientation_and_has_no_sign_flip() {
    let mut q = [Quat::IDENTITY, Quat::from_rotation_z(0.7), Quat::from_rotation_y(1.2)];
    let old = q;
    distribute_twist(&mut q, Quat::IDENTITY, Vec3::Y, 65);
    assert!(q[1].dot(old[1]).abs() < 0.98);
    assert!((q[1] * q[2]).dot(old[1] * old[2]).abs() > 0.99999);
    assert!((q[1] * Vec3::Y).distance(old[1] * Vec3::Y) < 0.00001);
    let mut opposite = [old[0], old[1], -old[2]];
    distribute_twist(&mut opposite, Quat::IDENTITY, Vec3::Y, 65);
    assert!(q[1].dot(opposite[1]).abs() > 0.99999);
}

fn optical(f: &SpatialFrame) -> aurora_render::JointHand {
    aurora_render::JointHand {
        palm: SpatialPose {
            rotation: Quat::IDENTITY,
            position: f.hands[0].grip.unwrap().position + Vec3::Y * 0.04,
        },
        digits: [Some([45, 65, 40, 5]); 5],
    }
}

fn step(t: &mut Tracker, f: &mut SpatialFrame, settings: ArmSettings) {
    for _ in 0..12 {
        f.sampled += Duration::from_millis(14);
        t.update(Some(f), Some(VrView::Avatar), Some(7), 3, settings, f.sampled);
    }
}

#[test]
fn controller_priority_per_side_handoff_pitch_isolation_and_lost_tracking() {
    let mut f = frame(Instant::now());
    let mut t = Tracker::default();
    let hand = optical(&f);
    f.joints = JointFrame::Sampling([Some(hand), None]);
    let mut settings = ArmSettings {
        enabled: true,
        fingers: true,
        ..Default::default()
    };
    assert!(!settings.needs_joints());
    settings.source = [Source::Auto, Source::Animation];
    assert!(settings.needs_joints());
    step(&mut t, &mut f, settings);
    assert!(!t.hands[0].from_joints && !t.hands[0].digits[1].active());
    assert_eq!(t.hands[1].blend, 0.);
    let old = f.hands[0].grip.take();
    step(&mut t, &mut f, settings);
    assert!(t.hands[0].from_joints && t.hands[0].digits[1].active());
    assert!((t.hands[0].pose.rotation * Vec3::NEG_Z).dot(Vec3::X) > 0.999);
    assert!(
        t.hands[0]
            .pose
            .position
            .distance(f.world_from_head.transform_vector3(hand.palm.position))
            < 0.00001
    );
    f.joints = JointFrame::Unavailable;
    step(&mut t, &mut f, settings);
    assert!(t.targets(Mat4::IDENTITY).is_none());
    f.hands[0].grip = old;
    step(&mut t, &mut f, settings);
    assert!(!t.hands[0].from_joints && t.hands[0].blend > 0.);
    settings.enabled = false;
    assert!(!settings.needs_joints());
    step(&mut t, &mut f, settings);
    assert!(t.targets(Mat4::IDENTITY).is_none());
}

#[test]
fn fingers_only_bends_thirty_bento_bones_and_releases_missing_digits() {
    let mut f = frame(Instant::now());
    let mut t = Tracker::default();
    let mut hand = optical(&f);
    f.joints = JointFrame::Sampling([Some(hand); 2]);
    let settings = ArmSettings {
        enabled: true,
        follow_arms: false,
        fingers: true,
        source: [Source::Joints; 2],
        ..Default::default()
    };
    let rig = rig();
    step(&mut t, &mut f, settings);
    let rotated = solve(&t, Mat4::IDENTITY, &rig).unwrap();
    let mut count = 0;
    for (j, q) in rotated.iter().enumerate() {
        if q.dot(rig.local_rot[j]).abs() < 0.9999 {
            assert!(rig.canonical_names[j].starts_with("mHand"));
            count += 1;
        }
    }
    assert_eq!(count, 30);
    hand.digits[1] = None;
    f.joints = JointFrame::Sampling([Some(hand), None]);
    step(&mut t, &mut f, settings);
    let released = solve(&t, Mat4::IDENTITY, &rig).unwrap();
    for name in ["mHandIndex3Left", "mHandThumb1Right", "mWristLeft"] {
        assert_eq!(released[rig.names[name]], rig.local_rot[rig.names[name]]);
    }
    assert_ne!(
        released[rig.names["mHandMiddle1Left"]],
        rig.local_rot[rig.names["mHandMiddle1Left"]]
    );
}

#[test]
fn animated_wrist_keeps_the_authored_local_rotation() {
    let rig = rig();
    let mut f = frame(Instant::now());
    let mut t = Tracker::default();
    step(
        &mut t,
        &mut f,
        ArmSettings {
            wrists: false,
            ..original_alignment()
        },
    );
    let rotated = solve(&t, Mat4::IDENTITY, &rig).unwrap();
    for side in BONES {
        let w = rig.names[side[2]];
        assert!(rotated[w].dot(rig.local_rot[w]).abs() > 0.99999);
    }
}
