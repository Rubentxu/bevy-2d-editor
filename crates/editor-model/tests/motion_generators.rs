//! TASK-217 (C11) focal tests: procedural motion generators and
//! secondary dynamics over the C10 template bundles.
//!
//! Covers the task AC mechanically: reproducible cycles
//! (`sample(t) == sample(t + period)`), stance contacts against
//! the declared terrain via pure FK, full-cycle joint-limit
//! scans, reach/look-at with known values, the throw release
//! event firing exactly once, spring-damper stability and
//! determinism, and bake ≡ runtime at the C08 `1000/fps` step.
//! Simulated-input integration (gameplay-runtime) lives in
//! `editor-bevy --test motion_gameplay`; Bevy preview seam in
//! `editor-bevy --test motion_preview`.
//!
//! Run: `bld rust cargo test -p editor-model --test motion_generators`

use std::collections::BTreeMap;
use std::f32::consts::{PI, TAU};

use editor_model::bone_clip::LoopMode;
use editor_model::composition::RigPoint;
use editor_model::document::Vec2;
use editor_model::geometry::Path2D;
use editor_model::ids::StableId;
use editor_model::rig::{BoneRoleKind, Pose, Side, Skeleton, evaluate_fk};
use editor_model::rig_ik::{BendDirection, IkStatus};
use editor_model::rig_motion::{
    ClimbParams, CrouchParams, FlyParams, GaitParams, IdleParams, JumpParams, MotionError,
    MotionGenerator, SecondaryParams, SecondarySim, SwimParams, SlitherParams, Terrain,
    ThrowParams, THROW_RELEASE_FRACTION, foot_contacts, look_at_pose, pose_limit_violations,
    reach_pose,
};
use editor_model::rig_templates::{RigTemplateBundle, RigTemplateKind, generate_rig_template};

const SEED: u64 = 7;
/// Declared stance-contact tolerance (rig units) for flat
/// terrain: IK reaches targets to ~1e-3, so 0.25 is two orders
/// of margin over solver precision and ~300× below leg length.
const CONTACT_TOL: f32 = 0.25;

fn bundle(kind: RigTemplateKind) -> RigTemplateBundle {
    generate_rig_template(kind, &kind.default_params(), SEED).unwrap()
}

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn origins(skeleton: &Skeleton, pose: Option<&Pose>) -> BTreeMap<StableId, Vec2> {
    let world = evaluate_fk(skeleton, pose).unwrap();
    world
        .iter()
        .map(|(id, a)| (id.clone(), a.apply(Vec2::new(0.0, 0.0))))
        .collect()
}

/// Test-only convenience: bone ids in fixtures are known strings
/// (generators themselves never look bones up by name).
fn origin_at(skeleton: &Skeleton, pose: Option<&Pose>, id: &str) -> Vec2 {
    origins(skeleton, pose)[&sid(id)]
}

fn flat_terrain_at(skeleton: &Skeleton, foot_id: &str) -> Terrain {
    Terrain::flat(origin_at(skeleton, None, foot_id).y)
}

fn assert_no_violations(bundle: &RigTemplateBundle, pose: &Pose, ctx: &str) {
    let violations =
        pose_limit_violations(&bundle.skeleton, pose, &bundle.joint_limits).unwrap();
    assert!(
        violations.is_empty(),
        "{ctx}: joint-limit violations {violations:?}"
    );
}

fn rotation_of(skeleton: &Skeleton, pose: &Pose, id: &StableId) -> f32 {
    pose.overrides
        .get(id)
        .and_then(|o| o.rotation_rad)
        .unwrap_or_else(|| skeleton.bone(id).unwrap().rest.rotation_rad)
}

fn wrap_diff(a: f32, b: f32) -> f32 {
    let d = (a - b + PI).rem_euclid(TAU) - PI;
    d.abs()
}

fn assert_poses_close(
    skeleton: &Skeleton,
    a: &Pose,
    b: &Pose,
    rot_tol: f32,
    trans_tol: f32,
    ctx: &str,
) {
    let mut bones: Vec<StableId> = a.overrides.keys().cloned().collect();
    for id in b.overrides.keys() {
        if !bones.contains(id) {
            bones.push(id.clone());
        }
    }
    for id in &bones {
        let bone = skeleton.bone(id).unwrap();
        let (ra, rb) = (rotation_of(skeleton, a, id), rotation_of(skeleton, b, id));
        assert!(
            wrap_diff(ra, rb) <= rot_tol,
            "{ctx}: bone {id} rotation {ra} vs {rb} (tol {rot_tol})"
        );
        let ta = a
            .overrides
            .get(id)
            .and_then(|o| o.translation)
            .unwrap_or(bone.rest.translation);
        let tb = b
            .overrides
            .get(id)
            .and_then(|o| o.translation)
            .unwrap_or(bone.rest.translation);
        let dt = ((ta.x - tb.x).powi(2) + (ta.y - tb.y).powi(2)).sqrt();
        assert!(dt <= trans_tol, "{ctx}: bone {id} translation diff {dt}");
        let sa = a
            .overrides
            .get(id)
            .and_then(|o| o.scale)
            .unwrap_or(bone.rest.scale);
        let sb = b
            .overrides
            .get(id)
            .and_then(|o| o.scale)
            .unwrap_or(bone.rest.scale);
        assert!(
            (sa.x - sb.x).abs() <= 1e-3 && (sa.y - sb.y).abs() <= 1e-3,
            "{ctx}: bone {id} scale {sa:?} vs {sb:?}"
        );
    }
}

fn assert_stance_contacts(
    generator: &MotionGenerator,
    bundle: &RigTemplateBundle,
    terrain: &Terrain,
    t_ms: f32,
    tol: f32,
    ctx: &str,
) -> Pose {
    let pose = generator.sample(t_ms).unwrap();
    assert_no_violations(bundle, &pose, ctx);
    let contacts = foot_contacts(&bundle.skeleton, &pose, terrain, tol).unwrap();
    for foot_id in generator.support_effectors_at(t_ms) {
        let contact = contacts
            .iter()
            .find(|c| c.foot == foot_id)
            .unwrap_or_else(|| panic!("{ctx}: support foot {foot_id} missing from contacts"));
        assert!(
            contact.error.abs() <= tol,
            "{ctx} t={t_ms}: stance foot {foot_id} at y={} terrain={} err={} tol={tol}",
            contact.position.y,
            contact.terrain_height,
            contact.error
        );
    }
    pose
}

fn biped_walk(speed: f32) -> (RigTemplateBundle, MotionGenerator, Terrain) {
    let bundle = bundle(RigTemplateKind::Biped);
    let terrain = flat_terrain_at(&bundle.skeleton, "foot_left");
    let generator = MotionGenerator::walk(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        GaitParams {
            speed,
            ..GaitParams::default()
        },
        terrain.clone(),
    )
    .unwrap();
    (bundle, generator, terrain)
}

#[test]
fn idle_breathing_is_periodic_and_within_limits() {
    let bundle = bundle(RigTemplateKind::Biped);
    let generator = MotionGenerator::idle(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        IdleParams::default(),
    )
    .unwrap();
    let period = generator.duration_ms();
    assert_eq!(period, 4000.0);
    let p0 = generator.sample(0.0).unwrap();
    let p1 = generator.sample(period).unwrap();
    assert_poses_close(&bundle.skeleton, &p0, &p1, 1e-4, 1e-3, "idle period wrap");
    // Breathing peaks at period/4: chest scale-y must move.
    let peak = generator.sample(period / 4.0).unwrap();
    let chest = sid("chest");
    let sy = |p: &Pose| {
        p.overrides[&chest]
            .scale
            .expect("chest breath scale")
            .y
    };
    assert!(
        (sy(&peak) - sy(&p0)).abs() > 0.015,
        "chest breath scale-y {} -> {}",
        sy(&p0),
        sy(&peak)
    );
    for k in 0..16 {
        let pose = generator.sample(period * k as f32 / 16.0).unwrap();
        assert_no_violations(&bundle, &pose, "idle scan");
    }
}

#[test]
fn walk_biped_cycle_contacts_limits_and_reproducibility() {
    let (bundle, generator, terrain) = biped_walk(180.0);
    let period = generator.duration_ms();
    assert!(period > 300.0 && period < 900.0, "walk period {period} ms");
    for k in 0..32 {
        let t = period * k as f32 / 32.0;
        assert!(
            !generator.support_effectors_at(t).is_empty(),
            "walk t={t}: at least one stance foot expected"
        );
        assert_stance_contacts(&generator, &bundle, &terrain, t, CONTACT_TOL, "walk biped");
    }
    let a = generator.sample(137.0).unwrap();
    let b = generator.sample(137.0 + period).unwrap();
    assert_poses_close(&bundle.skeleton, &a, &b, 1e-3, 1e-2, "walk reproducibility");
}

#[test]
fn run_biped_cycle_contacts_and_reproducibility() {
    let bundle = bundle(RigTemplateKind::Biped);
    let terrain = flat_terrain_at(&bundle.skeleton, "foot_left");
    let generator = MotionGenerator::run(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        GaitParams {
            speed: 320.0,
            ..GaitParams::default()
        },
        terrain.clone(),
    )
    .unwrap();
    let period = generator.duration_ms();
    assert!(period < 600.0, "run period {period} ms (fast cadence)");
    for k in 0..32 {
        let t = period * k as f32 / 32.0;
        assert_stance_contacts(&generator, &bundle, &terrain, t, CONTACT_TOL, "run biped");
    }
    let a = generator.sample(91.0).unwrap();
    let b = generator.sample(91.0 + period).unwrap();
    assert_poses_close(&bundle.skeleton, &a, &b, 1e-3, 1e-2, "run reproducibility");
}

#[test]
fn walk_quadruped_diagonal_pairs_plant_all_paws() {
    let bundle = bundle(RigTemplateKind::Quadruped);
    let terrain = flat_terrain_at(&bundle.skeleton, "paw_hind_left");
    let generator = MotionGenerator::walk(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        GaitParams {
            speed: 150.0,
            ..GaitParams::default()
        },
        terrain.clone(),
    )
    .unwrap();
    // Walk = diagonal pairs: at t=0 hind-left + front-right plant.
    let support0 = generator.support_effectors_at(0.0);
    assert!(
        support0.contains(&sid("paw_hind_left")) && support0.contains(&sid("paw_front_right")),
        "diagonal pair at t=0: {support0:?}"
    );
    let period = generator.duration_ms();
    for k in 0..32 {
        let t = period * k as f32 / 32.0;
        assert_stance_contacts(
            &generator,
            &bundle,
            &terrain,
            t,
            CONTACT_TOL,
            "walk quadruped",
        );
    }
}

#[test]
fn walk_on_gentle_heightfield_keeps_stance_contact() {
    let bundle = bundle(RigTemplateKind::Biped);
    let base_y = origin_at(&bundle.skeleton, None, "foot_left").y;
    let terrain = Terrain::from_height_samples(&[(-300.0, base_y), (300.0, base_y + 18.0)])
        .unwrap();
    let generator = MotionGenerator::walk(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        GaitParams {
            speed: 180.0,
            ..GaitParams::default()
        },
        terrain.clone(),
    )
    .unwrap();
    let period = generator.duration_ms();
    for k in 0..32 {
        let t = period * k as f32 / 32.0;
        // Slope widens the reach envelope; declared looser tol.
        assert_stance_contacts(&generator, &bundle, &terrain, t, 0.75, "walk slope");
    }
}

#[test]
fn jump_arc_airborne_then_landing_contact() {
    let bundle = bundle(RigTemplateKind::Biped);
    let terrain = flat_terrain_at(&bundle.skeleton, "foot_left");
    let generator = MotionGenerator::jump(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        JumpParams::default(),
        terrain.clone(),
    )
    .unwrap();
    let dur = generator.duration_ms();
    assert_eq!(dur, 1000.0);
    // Apex (u=0.5): both feet well clear of the terrain, pelvis up.
    let apex = generator.sample(dur * 0.5).unwrap();
    assert_no_violations(&bundle, &apex, "jump apex");
    let contacts = foot_contacts(&bundle.skeleton, &apex, &terrain, CONTACT_TOL).unwrap();
    for c in &contacts {
        assert!(
            c.error > 15.0,
            "airborne foot {} clearance {} (want > 15)",
            c.foot,
            c.error
        );
    }
    let rest_pelvis_y = origin_at(&bundle.skeleton, None, "pelvis").y;
    let apex_pelvis_y = origin_at(&bundle.skeleton, Some(&apex), "pelvis").y;
    assert!(
        apex_pelvis_y > rest_pelvis_y + 15.0,
        "pelvis arc {rest_pelvis_y} -> {apex_pelvis_y}"
    );
    // Start and landing end: planted contact.
    for t in [0.0, dur] {
        let pose = generator.sample(t).unwrap();
        let contacts = foot_contacts(&bundle.skeleton, &pose, &terrain, CONTACT_TOL).unwrap();
        for c in &contacts {
            assert!(
                c.error.abs() <= CONTACT_TOL,
                "jump t={t} foot {} err={}",
                c.foot,
                c.error
            );
        }
    }
    for k in 0..=25 {
        let pose = generator.sample(dur * k as f32 / 25.0).unwrap();
        assert_no_violations(&bundle, &pose, "jump scan");
    }
}

#[test]
fn crouch_plants_feet_and_drops_root() {
    let bundle = bundle(RigTemplateKind::Biped);
    let terrain = flat_terrain_at(&bundle.skeleton, "foot_left");
    let generator = MotionGenerator::crouch(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        CrouchParams {
            amount: 0.85,
            ..CrouchParams::default()
        },
        terrain.clone(),
    )
    .unwrap();
    let mid = generator.sample(generator.duration_ms() / 2.0).unwrap();
    assert_no_violations(&bundle, &mid, "crouch mid");
    for c in foot_contacts(&bundle.skeleton, &mid, &terrain, CONTACT_TOL).unwrap() {
        assert!(c.error.abs() <= CONTACT_TOL, "crouch foot {} err={}", c.foot, c.error);
    }
    let rest_y = origin_at(&bundle.skeleton, None, "pelvis").y;
    let mid_y = origin_at(&bundle.skeleton, Some(&mid), "pelvis").y;
    assert!(mid_y < rest_y - 10.0, "pelvis drop {rest_y} -> {mid_y}");
}

#[test]
fn throw_release_event_fires_exactly_once() {
    let bundle = bundle(RigTemplateKind::Biped);
    let generator = MotionGenerator::throw(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        ThrowParams::default(),
    )
    .unwrap();
    let dur = generator.duration_ms();
    let release = THROW_RELEASE_FRACTION * dur;
    let clip = generator.bake("throw_baked", 60.0).unwrap();
    assert_eq!(clip.events.len(), 1);
    assert_eq!(clip.events[0].name, "release");
    let count = |from: f32, to: f32| {
        clip.events_between(from, to)
            .iter()
            .filter(|e| e.name == "release")
            .count()
    };
    assert_eq!(count(0.0, dur), 1, "exactly one release over the clip");
    assert_eq!(count(0.0, release - 1.0), 0, "no release before the crossing");
    assert_eq!(count(release - 1.0, release), 1, "fires at the crossing tick");
    assert_eq!(count(release, dur), 0, "half-open: does not refire after");
    // Windup vs release arm pose actually differ.
    let windup = generator.sample(dur * 0.35).unwrap();
    let rel = generator.sample(release).unwrap();
    let arm = sid("upper_arm_right");
    let diff = wrap_diff(
        rotation_of(&bundle.skeleton, &windup, &arm),
        rotation_of(&bundle.skeleton, &rel, &arm),
    );
    assert!(diff > 1.0, "throw arm windup->release sweep {diff} rad");
    for k in 0..=24 {
        let pose = generator.sample(dur * k as f32 / 24.0).unwrap();
        assert_no_violations(&bundle, &pose, "throw scan");
    }
}

#[test]
fn swim_wave_reproducible_and_travelling() {
    let bundle = bundle(RigTemplateKind::Aquatic);
    let generator = MotionGenerator::swim(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        SwimParams::default(),
    )
    .unwrap();
    let period = generator.duration_ms();
    let a = generator.sample(230.0).unwrap();
    let b = generator.sample(230.0 + period).unwrap();
    assert_poses_close(&bundle.skeleton, &a, &b, 1e-3, 1e-2, "swim reproducibility");
    // Travelling wave: vertebra offsets at one instant differ.
    let pose = generator.sample(0.0).unwrap();
    let offs: Vec<f32> = (1..=10)
        .map(|i| {
            let id = sid(&format!("vertebra_{i}"));
            rotation_of(&bundle.skeleton, &pose, &id)
                - bundle.skeleton.bone(&id).unwrap().rest.rotation_rad
        })
        .collect();
    let spread = offs.iter().cloned().fold(f32::MIN, f32::max)
        - offs.iter().cloned().fold(f32::MAX, f32::min);
    assert!(spread > 0.05, "vertebra wave spread {spread} (offs {offs:?})");
    for k in 0..16 {
        let pose = generator.sample(period * k as f32 / 16.0).unwrap();
        assert_no_violations(&bundle, &pose, "swim scan");
    }
}

#[test]
fn slither_wave_grows_toward_tail() {
    let bundle = bundle(RigTemplateKind::Serpentine);
    let generator = MotionGenerator::slither(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        SlitherParams::default(),
    )
    .unwrap();
    let period = generator.duration_ms();
    let max_off = |id: &str| {
        let sid_id = sid(id);
        let rest = bundle.skeleton.bone(&sid_id).unwrap().rest.rotation_rad;
        (0..24)
            .map(|k| generator.sample(period * k as f32 / 24.0).unwrap())
            .map(|p| (rotation_of(&bundle.skeleton, &p, &sid_id) - rest).abs())
            .fold(0.0_f32, f32::max)
    };
    let head_seg = max_off("vertebra_1");
    let tail = max_off("tail_tip");
    assert!(
        tail > head_seg + 0.05,
        "tail amplitude {tail} vs first vertebra {head_seg}"
    );
    let a = generator.sample(311.0).unwrap();
    let b = generator.sample(311.0 + period).unwrap();
    assert_poses_close(&bundle.skeleton, &a, &b, 1e-3, 1e-2, "slither reproducibility");
    for k in 0..16 {
        let pose = generator.sample(period * k as f32 / 16.0).unwrap();
        assert_no_violations(&bundle, &pose, "slither scan");
    }
}

#[test]
fn fly_flap_mirrored_wings_and_limits() {
    let bundle = bundle(RigTemplateKind::Avian);
    let generator = MotionGenerator::fly(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        FlyParams::default(),
    )
    .unwrap();
    let period = generator.duration_ms();
    // Quarter period: sin = 1 — wings at opposite offsets.
    let pose = generator.sample(period / 4.0).unwrap();
    let off = |id: &str| {
        let i = sid(id);
        rotation_of(&bundle.skeleton, &pose, &i)
            - bundle.skeleton.bone(&i).unwrap().rest.rotation_rad
    };
    let (l, r) = (off("wing_left_0"), off("wing_right_0"));
    assert!(
        l < -0.5 && r > 0.5,
        "mirrored flap offsets left={l} right={r}"
    );
    // Wing tip world height genuinely travels over the cycle.
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for k in 0..24 {
        let p = generator.sample(period * k as f32 / 24.0).unwrap();
        let y = origin_at(&bundle.skeleton, Some(&p), "wing_right_2").y;
        lo = lo.min(y);
        hi = hi.max(y);
        assert_no_violations(&bundle, &p, "fly scan");
    }
    assert!(hi - lo > 6.0, "wing tip travel {} (lo {lo} hi {hi})", hi - lo);
}

#[test]
fn climb_plants_on_declared_wall_plane() {
    let bundle = bundle(RigTemplateKind::Biped);
    let generator = MotionGenerator::climb(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        ClimbParams::default(),
    )
    .unwrap();
    let wall_x = generator.wall_x().expect("climb wall");
    let period = generator.duration_ms();
    // Declared scope (module docs): feet plant on the wall plane
    // (asserted exactly here); hands are an overhead-reach pose
    // without a plant guarantee — four-limb planting on one
    // plane exceeds the C10 joint limits on front-view templates.
    let mut seen_feet = false;
    for k in 0..24 {
        let t = period * k as f32 / 24.0;
        let pose = generator.sample(t).unwrap();
        assert_no_violations(&bundle, &pose, "climb scan");
        let org = origins(&bundle.skeleton, Some(&pose));
        for eff in generator.support_effectors_at(t) {
            let p = org[&eff];
            assert!(
                (p.x - wall_x).abs() <= CONTACT_TOL,
                "climb t={t} effector {eff} x={} wall={wall_x}",
                p.x
            );
            if eff.as_str().starts_with("foot") {
                seen_feet = true;
            }
        }
    }
    assert!(seen_feet, "feet plant on the wall across the cycle");
}

#[test]
fn reach_known_values_and_unreachable_diagnostic() {
    let bundle = bundle(RigTemplateKind::Biped);
    let sk = &bundle.skeleton;
    let shoulder = origin_at(sk, None, "upper_arm_left");
    let hand_rest = origin_at(sk, None, "hand_left");
    let arm_len = ((hand_rest.x - shoulder.x).powi(2) + (hand_rest.y - shoulder.y).powi(2)).sqrt();
    // Reachable: hand rest shifted up-forward, well inside reach.
    let target = RigPoint::new(hand_rest.x + 20.0, hand_rest.y + 14.0);
    // Negative bend: elbow out to the left. (Positive bend would
    // fold the left forearm past its −0.2 rad bundle limit and
    // the honest C05 status for that goal is Limited — the bend
    // side is part of the goal, exercised explicitly here.)
    let res = reach_pose(
        sk,
        Some(&bundle.joint_limits),
        None,
        BoneRoleKind::Hand,
        Side::Left,
        0,
        target,
        BendDirection::Negative,
        0.05,
    )
    .unwrap();
    assert_eq!(res.status, IkStatus::Reached, "reach status {:?}", res.status);
    assert!(res.error < 0.05, "reach error {}", res.error);
    assert_no_violations(&bundle, &res.pose, "reach pose");
    // Unreachable: 3× arm length away — stretched pose, honest error.
    let far = RigPoint::new(shoulder.x + 3.0 * arm_len, shoulder.y);
    let res_far = reach_pose(
        sk,
        Some(&bundle.joint_limits),
        None,
        BoneRoleKind::Hand,
        Side::Left,
        0,
        far,
        BendDirection::Positive,
        0.05,
    )
    .unwrap();
    assert_eq!(res_far.status, IkStatus::UnreachableTooFar);
    let achieved_dist = ((res_far.achieved.x - shoulder.x).powi(2)
        + (res_far.achieved.y - shoulder.y).powi(2))
    .sqrt();
    assert!(
        (achieved_dist - arm_len).abs() < 0.5,
        "stretched to full reach {achieved_dist} vs {arm_len}"
    );
    assert!(
        (res_far.error - 2.0 * arm_len).abs() < 1.0,
        "unreachable error {} vs expected ~{}",
        res_far.error,
        2.0 * arm_len
    );
    // Missing effector role on this rig is loud.
    let missing = reach_pose(
        sk,
        Some(&bundle.joint_limits),
        None,
        BoneRoleKind::Paw,
        Side::Left,
        0,
        target,
        BendDirection::Positive,
        0.05,
    );
    assert!(matches!(missing, Err(MotionError::MissingRole(_))));
}

#[test]
fn look_at_known_angle_and_limit_clamp() {
    let bundle = bundle(RigTemplateKind::Biped);
    let sk = &bundle.skeleton;
    let head = origin_at(sk, None, "head");
    let target = RigPoint::new(head.x + 100.0 * 0.5f32.cos(), head.y + 100.0 * 0.5f32.sin());
    let res = look_at_pose(sk, Some(&bundle.joint_limits), None, target, 0.02).unwrap();
    assert!(res.reached, "look-at 0.5 rad reached (err {})", res.error_rad);
    assert!(res.error_rad < 0.02, "look-at error {}", res.error_rad);
    assert!((res.desired_angle_rad - 0.5).abs() < 1e-4);
    assert_no_violations(&bundle, &res.pose, "look-at pose");
    // Behind: saturates neck+head limits (0.55 + 0.45 = 1.0 rad).
    let behind = RigPoint::new(head.x - 100.0, head.y);
    let res_b = look_at_pose(sk, Some(&bundle.joint_limits), None, behind, 0.02).unwrap();
    assert!(!res_b.reached);
    assert!(res_b.neck_clamped && res_b.head_clamped, "both shares clamped");
    assert!(
        (res_b.achieved_angle_rad.abs() - 1.0).abs() < 0.05,
        "saturated at limit sum, achieved {}",
        res_b.achieved_angle_rad
    );
    assert!(res_b.error_rad > 2.0, "behind error {}", res_b.error_rad);
    // Degenerate / invalid inputs are loud.
    assert!(look_at_pose(sk, None, None, RigPoint::new(head.x, head.y), 0.02).is_err());
    assert!(look_at_pose(sk, None, None, RigPoint::new(f32::NAN, 0.0), 0.02).is_err());
}

#[test]
fn secondary_spring_decays_is_deterministic_and_bounded() {
    let bundle = bundle(RigTemplateKind::Quadruped);
    let sk = &bundle.skeleton;
    let mut sim = SecondarySim::new(sk, Some(&bundle.joint_limits), SecondaryParams::default())
        .unwrap();
    assert_eq!(sim.chains().len(), 1);
    assert_eq!(sim.chains()[0], vec![sid("tail_0"), sid("tail_tip")]);
    // Decay: perturb and watch amplitude collapse without NaN.
    sim.perturb(&sid("tail_0"), 0.8).unwrap();
    for step in 0..600 {
        sim.step(0.0).unwrap();
        let m = sim.max_abs_offset();
        assert!(m.is_finite() && m <= 0.85, "step {step} bound {m}");
    }
    assert!(
        sim.max_abs_offset() < 0.05,
        "settled after 5 s: {}",
        sim.max_abs_offset()
    );
    assert!((sim.simulated_time_ms() - 5000.0).abs() < 1.0);
    // Determinism: identical drive sequence → identical offsets.
    let run = || {
        let mut s =
            SecondarySim::new(sk, Some(&bundle.joint_limits), SecondaryParams::default()).unwrap();
        s.perturb(&sid("tail_tip"), -0.6).unwrap();
        for k in 0..300 {
            s.step(1.8 * (k as f32 * 0.11).sin()).unwrap();
        }
        s.offsets()
    };
    assert_eq!(run(), run(), "fixed-dt replay is bit-identical");
    // Driven: bounded, finite, and limit-clamped once applied.
    let mut driven =
        SecondarySim::new(sk, Some(&bundle.joint_limits), SecondaryParams::default()).unwrap();
    let mut peak = 0.0_f32;
    for k in 0..600 {
        driven.step(2.0 * (k as f32 * 2.0 * PI * 0.5 / 120.0).sin()).unwrap();
        assert!(driven.max_abs_offset().is_finite());
        peak = peak.max(driven.max_abs_offset());
    }
    assert!(peak < 3.0, "driven peak offset {peak}");
    let applied = driven.apply_to_pose(sk, &Pose::new("probe"));
    assert_no_violations(&bundle, &applied, "secondary applied");
    // Unknown bone perturb is loud.
    assert!(driven.perturb(&sid("head"), 0.1).is_err());
}

#[test]
fn secondary_chains_cover_antenna_and_leaf_roles() {
    let arth = bundle(RigTemplateKind::Arthropod);
    let sim = SecondarySim::new(
        &arth.skeleton,
        Some(&arth.joint_limits),
        SecondaryParams::default(),
    )
    .unwrap();
    assert!(
        sim.chains().len() >= 2 && sim.chains().iter().all(|c| !c.is_empty()),
        "arthropod antenna chains: {:?}",
        sim.chains()
    );
    let veg = bundle(RigTemplateKind::Vegetation);
    let sim_v = SecondarySim::new(
        &veg.skeleton,
        Some(&veg.joint_limits),
        SecondaryParams::default(),
    )
    .unwrap();
    assert!(
        !sim_v.chains().is_empty(),
        "vegetation leaf chains exist: {:?}",
        sim_v.chains()
    );
    // Biped has no secondary roles: valid inert sim.
    let bip = bundle(RigTemplateKind::Biped);
    let sim_b = SecondarySim::new(
        &bip.skeleton,
        Some(&bip.joint_limits),
        SecondaryParams::default(),
    )
    .unwrap();
    assert!(sim_b.chains().is_empty());
    sim_b.clone().step(1.0).unwrap();
}

#[test]
fn bake_matches_runtime_at_instants_and_between() {
    // Cyclic walk: exact at baked instants, bounded between.
    let (bundle, generator, _terrain) = biped_walk(180.0);
    let clip = generator.bake("walk_baked", 60.0).unwrap();
    assert_eq!(clip.loop_mode, LoopMode::Loop);
    let step = 1000.0 / 60.0;
    let dur = clip.duration_ms;
    let mut k = 0;
    loop {
        let t = k as f32 * step;
        if t >= dur {
            break;
        }
        let a = generator.sample(t).unwrap();
        let b = clip.sample(t).unwrap();
        assert_poses_close(&bundle.skeleton, &a, &b, 1e-4, 1e-3, "bake instant");
        k += 1;
    }
    assert_poses_close(
        &bundle.skeleton,
        &generator.sample(0.0).unwrap(),
        &clip.sample(dur).unwrap(),
        1e-4,
        1e-3,
        "bake loop wrap",
    );
    // Between instants: measure the worst midpoint rotation gap.
    let mut worst = 0.0_f32;
    let mut t = step / 2.0;
    while t < dur {
        let a = generator.sample(t).unwrap();
        let b = clip.sample(t).unwrap();
        for id in a.overrides.keys() {
            let d = wrap_diff(
                rotation_of(&bundle.skeleton, &a, id),
                rotation_of(&bundle.skeleton, &b, id),
            );
            worst = worst.max(d);
        }
        t += step;
    }
    assert!(
        worst <= 0.08,
        "bake midpoint worst rotation gap {worst} rad (declared bound 0.08)"
    );
    // One-shot jump: Once loop mode, exact at instants incl. end.
    let terrain = flat_terrain_at(&bundle.skeleton, "foot_left");
    let jump = MotionGenerator::jump(
        &bundle.skeleton,
        Some(&bundle.joint_limits),
        JumpParams::default(),
        terrain,
    )
    .unwrap();
    let jclip = jump.bake("jump_baked", 60.0).unwrap();
    assert_eq!(jclip.loop_mode, LoopMode::Once);
    assert_eq!(jclip.markers.len(), 2);
    for t in [0.0, 250.0, 500.0, 750.0, 1000.0] {
        let a = jump.sample(t).unwrap();
        let b = jclip.sample(t).unwrap();
        assert_poses_close(&bundle.skeleton, &a, &b, 1e-3, 1e-2, "jump bake instant");
    }
}

#[test]
fn terrain_from_path_derives_heightfield() {
    let path = Path2D::from_points(
        &[Vec2::new(-100.0, 7.0), Vec2::new(0.0, 10.0), Vec2::new(100.0, 7.0)],
        false,
    );
    let terrain = Terrain::from_path(&path, 0.1).unwrap();
    assert!((terrain.height_at(0.0) - 10.0).abs() < 0.25);
    assert!((terrain.height_at(-100.0) - 7.0).abs() < 0.25);
    assert!((terrain.height_at(50.0) - 8.5).abs() < 0.25);
}

#[test]
fn constructor_and_sample_errors_are_loud() {
    let serpentine = bundle(RigTemplateKind::Serpentine);
    let terrain = Terrain::flat(0.0);
    assert!(matches!(
        MotionGenerator::walk(
            &serpentine.skeleton,
            Some(&serpentine.joint_limits),
            GaitParams::default(),
            terrain.clone()
        ),
        Err(MotionError::MissingRole(_))
    ));
    let biped = bundle(RigTemplateKind::Biped);
    assert!(matches!(
        MotionGenerator::walk(
            &biped.skeleton,
            None,
            GaitParams {
                speed: 0.0,
                ..GaitParams::default()
            },
            terrain.clone()
        ),
        Err(MotionError::InvalidParam(_))
    ));
    assert!(matches!(
        MotionGenerator::fly(&biped.skeleton, None, FlyParams::default()),
        Err(MotionError::MissingRole(_))
    ));
    assert!(matches!(
        MotionGenerator::swim(&biped.skeleton, None, SwimParams::default()),
        Err(MotionError::MissingRole(_))
    ));
    assert!(matches!(
        MotionGenerator::climb(&serpentine.skeleton, None, ClimbParams::default()),
        Err(MotionError::MissingRole(_))
    ));
    let generator = MotionGenerator::idle(&biped.skeleton, None, IdleParams::default()).unwrap();
    assert!(matches!(
        generator.sample(f32::NAN),
        Err(MotionError::InvalidTime(_))
    ));
    assert!(matches!(
        generator.bake("x", 0.0),
        Err(MotionError::InvalidParam(_))
    ));
    assert!(matches!(
        MotionGenerator::crouch(
            &biped.skeleton,
            None,
            CrouchParams {
                amount: 1.5,
                ..CrouchParams::default()
            },
            terrain
        ),
        Err(MotionError::InvalidParam(_))
    ));
}
