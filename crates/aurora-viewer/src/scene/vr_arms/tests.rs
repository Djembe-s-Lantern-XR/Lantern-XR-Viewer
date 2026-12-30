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

fn drive(mode: VrView, sample: &mut SpatialFrame) -> Tracker {
    let mut tracker = Tracker::default();
    for _ in 0..12 {
        sample.sampled += Duration::from_millis(14);
        tracker.update(Some(sample), Some(mode), Some(7), 3, 100, sample.sampled);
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
        t.update(Some(&f), Some(VrView::Avatar), Some(7), 3, 100, f.sampled);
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
    t.update(Some(&f), Some(VrView::Avatar), Some(7), 3, 100, f.sampled);
    t.update(None, Some(VrView::Avatar), Some(7), 3, 100, f.sampled + Duration::from_millis(201));
    assert!(t.targets(Mat4::IDENTITY).is_none());
}

#[test]
fn no_stale_pose_on_disable_exit_focus_loss_flycam_or_origin_change() {
    let first = Some(VrView::FirstPerson);
    for (mode, origin, revision, strength, rebased) in [
        (first, Some(7), 3, 0, false),
        (None, Some(7), 3, 100, false),
        (Some(VrView::Flycam), Some(7), 3, 100, false),
        (first, Some(8), 3, 100, false),
        (first, Some(7), 4, 100, false),
        (first, Some(7), 3, 100, true),
    ] {
        let mut f = frame(Instant::now());
        let mut t = drive(VrView::FirstPerson, &mut f);
        assert!(t.targets(Mat4::IDENTITY).is_some());
        f.rebased = rebased;
        t.update(Some(&f), mode, origin, revision, strength, f.sampled);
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
        100,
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
