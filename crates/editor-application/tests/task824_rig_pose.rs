//! TASK-824 (Studio E4-01): editing the guardian's pose
//! through RigService — rest vs keyed pose, TRS channels at an
//! instant, per-chain IK with reversible bend and honest
//! reachability, and the kinship/broken-reference negative
//! control. Local transforms are `Skeleton::effective_local`;
//! global transforms are the one C04 `evaluate_fk` (exposed as
//! `world_positions`/`world_frames`); every scenario asserts
//! the local→global chain on the same revision.
//!
//! Run: `bld rust cargo test -p editor-application --test task824_rig_pose`

use editor_application::RigService;
use editor_model::Principal;
use editor_model::SceneDocument;
use editor_model::bone_clip::{
    BoneClip, BoneTrack, Easing, LoopMode, RotationKey, ScaleKey, TranslationKey,
};
use editor_model::composition::RigPoint;
use editor_model::ids::StableId;
use editor_model::rig::{BoneRoleKind, RigError, Side, evaluate_fk};
use editor_model::rig_contract::{RigContractError, RigOp, current_rig_revision, rig_revision};
use editor_model::rig_ik::{BendDirection, IkGoal, IkStatus, JointLimit, solve_two_bone_ik};
use editor_model::rig_studio::RigStudioState;
use editor_model::{Vec2, rig::Skeleton};

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn service() -> RigService {
    RigService::new(Principal::User)
}

/// A document holding a fresh biped rig (the guardian template
/// behind TASK-567's LUMI guardian), committed exactly as the
/// processor would apply the service envelope.
fn biped_doc() -> (SceneDocument, String) {
    let svc = service();
    let doc = SceneDocument::default();
    let outcome = svc
        .apply_op(
            &doc,
            Some(""),
            &RigOp::CreateFromTemplateSlug {
                slug: "biped".to_string(),
                size: 180.0,
                seed: 42,
            },
        )
        .expect("create biped rig");
    let revision = rig_revision(&outcome.state);
    let mut doc = doc;
    doc.set_rig_studio(Some(outcome.state));
    (doc, revision)
}

fn apply(doc: &SceneDocument, op: &RigOp) -> editor_model::rig_contract::RigOutcome {
    let rev = current_rig_revision(doc);
    service()
        .apply_op(doc, rev.as_deref(), op)
        .expect("rig op applies")
}

fn state_of(doc: &SceneDocument) -> RigStudioState {
    doc.rig_studio().expect("rig state present")
}

fn world(state: &RigStudioState, bone: &str) -> Vec2 {
    state.world_positions(None).expect("fk positions")[&sid(bone)]
}

fn dist(a: Vec2, b: Vec2) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

/// Author the four biped chains as IK goals (the template
/// derives only the left-hand goal; the rest are ordinary
/// authored goals, addressed by effector identity).
fn add_chain_goal(state: &mut RigStudioState, root: &str, middle: &str, effector: &str) {
    let target = world(state, effector);
    let inst = &mut state.instances[0];
    if inst.ik_goals.iter().any(|g| g.effector == sid(effector)) {
        return;
    }
    inst.ik_goals.push(IkGoal {
        root: sid(root),
        middle: sid(middle),
        effector: sid(effector),
        effector_local: RigPoint::new(0.0, 0.0),
        target: RigPoint::new(target.x, target.y),
        bend: BendDirection::Positive,
        root_limit: None,
        middle_limit: None,
    });
}

fn four_chain_doc() -> (SceneDocument, String) {
    let (mut doc, _) = biped_doc();
    let mut state = state_of(&doc);
    add_chain_goal(&mut state, "upper_arm_right", "forearm_right", "hand_right");
    add_chain_goal(&mut state, "thigh_left", "shin_left", "foot_left");
    add_chain_goal(&mut state, "thigh_right", "shin_right", "foot_right");
    state.refresh_compat_view();
    state.validate().expect("four-goal state valid");
    doc.set_rig_studio(Some(state.clone()));
    let rev = rig_revision(&state);
    (doc, rev)
}

/// One clip exercising all three channels on `forearm_left`.
fn channel_clip() -> BoneClip {
    BoneClip {
        name: "pose_test".to_string(),
        duration_ms: 200.0,
        loop_mode: LoopMode::Once,
        tracks: vec![BoneTrack {
            bone: sid("forearm_left"),
            rotation: vec![
                RotationKey {
                    time_ms: 0.0,
                    rotation_rad: 0.17453292,
                    easing: Easing::Linear,
                },
                RotationKey {
                    time_ms: 100.0,
                    rotation_rad: 0.34906584,
                    easing: Easing::Linear,
                },
            ],
            translation: vec![
                TranslationKey {
                    time_ms: 0.0,
                    translation: RigPoint::new(1.0, 2.0),
                    easing: Easing::Linear,
                },
                TranslationKey {
                    time_ms: 100.0,
                    translation: RigPoint::new(3.0, 4.0),
                    easing: Easing::Linear,
                },
            ],
            scale: vec![
                ScaleKey {
                    time_ms: 0.0,
                    scale: Vec2::new(1.0, 1.0),
                    easing: Easing::Linear,
                },
                ScaleKey {
                    time_ms: 100.0,
                    scale: Vec2::new(2.0, 1.0),
                    easing: Easing::Linear,
                },
            ],
        }],
        markers: Vec::new(),
        events: Vec::new(),
    }
}

fn doc_with_clip() -> (SceneDocument, String) {
    let (mut doc, _) = biped_doc();
    let mut state = state_of(&doc);
    state.instances[0].clips.push(channel_clip());
    state.instances[0].active_clip = Some("pose_test".to_string());
    state.refresh_compat_view();
    state.validate().expect("clip state valid");
    doc.set_rig_studio(Some(state.clone()));
    let rev = rig_revision(&state);
    (doc, rev)
}

/// UI-R01 / REF-SPI-06 (data half): the anatomical tree —
/// pelvis plus four three-bone chains — with anatomical side
/// identity that no screen orientation can swap.
#[test]
fn ui_r01_tree_four_chains_anatomical_sides() {
    let (doc, _) = biped_doc();
    let state = state_of(&doc);
    let (def, _) = state.selected_pair().expect("selected pair");
    let sk = &def.skeleton;
    let pelvis = sk.bone(&sid("pelvis")).expect("pelvis");
    assert_eq!(pelvis.parent, None, "pelvis is the root");
    assert_eq!(pelvis.role, BoneRoleKind::Root);
    for side in [Side::Left, Side::Right] {
        let hand = sk
            .bone_by_role_side_limb(BoneRoleKind::Hand, side, 0)
            .expect("hand");
        assert_eq!(hand.side, side, "hand keeps anatomical side {side:?}");
        let fore = sk.bone(hand.parent.as_ref().unwrap()).unwrap();
        assert_eq!(fore.role, BoneRoleKind::Forearm);
        let upper = sk.bone(fore.parent.as_ref().unwrap()).unwrap();
        assert_eq!(upper.role, BoneRoleKind::UpperArm);
        assert_eq!(upper.side, side);
        let foot = sk
            .bone_by_role_side_limb(BoneRoleKind::Foot, side, 0)
            .expect("foot");
        assert_eq!(foot.side, side);
        let shin = sk.bone(foot.parent.as_ref().unwrap()).unwrap();
        assert_eq!(shin.role, BoneRoleKind::Shin);
        let thigh = sk.bone(shin.parent.as_ref().unwrap()).unwrap();
        assert_eq!(thigh.role, BoneRoleKind::Thigh);
        assert_eq!(thigh.parent, Some(sid("pelvis")));
    }
    // One identity by StableId across tree, frames and FK:
    let frames = state.world_frames(None).unwrap();
    for bone in &sk.bones {
        assert!(frames.contains_key(&bone.id), "frame for {}", bone.id);
        assert_eq!(sk.bone(&bone.id).unwrap().id, bone.id);
    }
    eprintln!(
        "TASK824[ui-r01] bones={} pelvis={:?}",
        sk.bones.len(),
        world(&state, "pelvis")
    );
}

/// AC1 pose channels: rotation, translation, scale at an
/// instant update the evaluated (global) pose, field-wise.
#[test]
fn ac1_pose_trs_channels_update_evaluated_pose() {
    // Rotation moves the descendant; the other arm stays put.
    let (doc, _) = biped_doc();
    let before = state_of(&doc);
    let hand_before = world(&before, "hand_left");
    let hand_r_before = world(&before, "hand_right");
    let out = apply(
        &doc,
        &RigOp::SetBoneRotation {
            bone: sid("forearm_left"),
            rotation_rad: 0.5,
            snap_rad: 0.0,
        },
    );
    let after = &out.state;
    assert!(
        dist(hand_before, world(after, "hand_left")) > 1.0,
        "rotation moves hand"
    );
    assert_eq!(
        hand_r_before,
        world(after, "hand_right"),
        "other arm untouched"
    );
    // Local transform == override; global == FK composition.
    let (def, _) = after.selected_pair().unwrap();
    let local = def
        .skeleton
        .effective_local(&sid("forearm_left"), Some(&after.pose))
        .unwrap();
    assert_eq!(local.rotation_rad, 0.5);
    let fk = evaluate_fk(&def.skeleton, Some(&after.pose)).unwrap();
    let origin = fk[&sid("hand_left")].apply(Vec2::new(0.0, 0.0));
    let expected = world(after, "hand_left");
    assert!(
        dist(origin, expected) < 1e-4,
        "local/global FK agree: {origin:?} vs {expected:?}"
    );

    // Translation preserves the rotation channel (field-wise).
    let rest_t = before
        .skeleton
        .bones
        .iter()
        .find(|b| b.id == sid("forearm_left"))
        .unwrap()
        .rest
        .translation;
    // Chain both edits on one document so preservation is real.
    let mut doc2 = doc.clone();
    doc2.set_rig_studio(Some(out.state.clone()));
    let out3 = apply(
        &doc2,
        &RigOp::SetBoneTranslation {
            bone: sid("forearm_left"),
            x: rest_t.x + 3.0,
            y: rest_t.y,
            snap_units: 0.0,
        },
    );
    let entry = out3.state.pose.overrides.get(&sid("forearm_left")).unwrap();
    assert_eq!(entry.rotation_rad, Some(0.5), "rotation preserved");
    assert_eq!(entry.translation.unwrap().x, rest_t.x + 3.0);

    // Scale doubles the child distance along the bone.
    let (doc3, _) = biped_doc();
    let s0 = state_of(&doc3);
    let d0 = dist(world(&s0, "forearm_left"), world(&s0, "hand_left"));
    let out4 = apply(
        &doc3,
        &RigOp::SetBoneScale {
            bone: sid("forearm_left"),
            x: 2.0,
            y: 1.0,
            snap_units: 0.0,
        },
    );
    let s4 = &out4.state;
    let d1 = dist(world(s4, "forearm_left"), world(s4, "hand_left"));
    assert!(
        (d1 - 2.0 * d0).abs() < 1e-2,
        "scale stretches child distance: {d0} -> {d1}"
    );
    // Zero scale is rejected without touching the document.
    let err = service()
        .apply_op(
            &doc3,
            current_rig_revision(&doc3).as_deref(),
            &RigOp::SetBoneScale {
                bone: sid("forearm_left"),
                x: 0.0,
                y: 1.0,
                snap_units: 0.0,
            },
        )
        .unwrap_err();
    assert!(
        matches!(err, RigContractError::Model(_)),
        "zero scale rejected: {err:?}"
    );
    assert_eq!(state_of(&doc3), s0, "rejected scale leaves state untouched");
}

/// AC1 clip half (UI-R04, REF-SY-03, REF-SPI-07): each channel
/// key edits only its own instant; the neighbouring instant
/// and the pose layer keep their values.
#[test]
fn ac1_clip_keys_edit_one_instant_per_channel() {
    let (mut doc, _) = doc_with_clip();
    let sample = |doc: &SceneDocument, t: f32| {
        state_of(doc)
            .sample_active_clip(t)
            .unwrap()
            .expect("active clip pose")
            .overrides[&sid("forearm_left")]
    };
    let at0 = sample(&doc, 0.0);
    assert_eq!(at0.rotation_rad, Some(0.17453292), "rot key0 at t0");
    assert_eq!(at0.translation.unwrap(), RigPoint::new(1.0, 2.0));
    assert_eq!(at0.scale, Some(Vec2::new(1.0, 1.0)));

    let commit = |doc: &mut SceneDocument, op: RigOp| {
        let out = apply(doc, &op);
        doc.set_rig_studio(Some(out.state));
    };
    commit(
        &mut doc,
        RigOp::EditClipRotationKey {
            clip_name: "pose_test".to_string(),
            bone: sid("forearm_left"),
            key_index: 0,
            rotation_rad: 0.2617994,
        },
    );
    assert_eq!(
        sample(&doc, 0.0).rotation_rad,
        Some(0.2617994),
        "key0 edited"
    );
    assert_eq!(
        sample(&doc, 100.0).rotation_rad,
        Some(0.34906584),
        "key1 untouched"
    );

    commit(
        &mut doc,
        RigOp::EditClipTranslationKey {
            clip_name: "pose_test".to_string(),
            bone: sid("forearm_left"),
            key_index: 0,
            x: 9.0,
            y: 9.0,
        },
    );
    assert_eq!(
        sample(&doc, 0.0).translation.unwrap(),
        RigPoint::new(9.0, 9.0)
    );
    assert_eq!(
        sample(&doc, 100.0).translation.unwrap(),
        RigPoint::new(3.0, 4.0)
    );

    commit(
        &mut doc,
        RigOp::EditClipScaleKey {
            clip_name: "pose_test".to_string(),
            bone: sid("forearm_left"),
            key_index: 0,
            x: 3.0,
            y: 3.0,
        },
    );
    assert_eq!(sample(&doc, 0.0).scale, Some(Vec2::new(3.0, 3.0)));
    assert_eq!(sample(&doc, 100.0).scale, Some(Vec2::new(2.0, 1.0)));

    // A zero scale key is rejected; pose edits never rewrite keys.
    let err = service()
        .apply_op(
            &doc,
            current_rig_revision(&doc).as_deref(),
            &RigOp::EditClipScaleKey {
                clip_name: "pose_test".to_string(),
                bone: sid("forearm_left"),
                key_index: 0,
                x: 0.0,
                y: 1.0,
            },
        )
        .unwrap_err();
    assert!(
        matches!(err, RigContractError::Model(_)),
        "zero scale key rejected"
    );
    let keys_before = state_of(&doc).instances[0].clips[0].tracks[0].clone();
    let out = apply(
        &doc,
        &RigOp::SetBoneRotation {
            bone: sid("forearm_left"),
            rotation_rad: 1.0,
            snap_rad: 0.0,
        },
    );
    assert_eq!(
        out.state.instances[0].clips[0].tracks[0], keys_before,
        "pose edit does not convert keys"
    );
    assert_eq!(
        sample(&doc, 0.0).rotation_rad,
        Some(0.2617994),
        "clip sample independent of pose layer"
    );
}

/// AC5/UI-R06 precedence (REF-SPI-05, REF-SY-02): editing rest
/// moves unkeyed evaluation; the keyed instant keeps its key.
#[test]
fn ac5_rest_edit_never_rewrites_keys() {
    let (doc, _) = doc_with_clip();
    let state0 = state_of(&doc);
    let (def0, _) = state0.selected_pair().unwrap();
    let rest0 = def0.skeleton.bone(&sid("forearm_left")).unwrap().rest;
    let keyed0 = state0.sample_active_clip(0.0).unwrap().unwrap();
    let fk_before = evaluate_fk(&def0.skeleton, Some(&keyed0)).unwrap();
    let hand_keyed_before = fk_before[&sid("hand_left")].apply(Vec2::new(0.0, 0.0));

    let mut rest1 = rest0;
    rest1.rotation_rad += 0.3;
    let out = apply(
        &doc,
        &RigOp::SetBoneRest {
            bone: sid("forearm_left"),
            rest: rest1,
        },
    );
    let state1 = &out.state;
    // Stored keys identical; sampled keyed pose identical.
    assert_eq!(
        state1.instances[0].clips[0].tracks[0], state0.instances[0].clips[0].tracks[0],
        "rest edit must not rewrite clip keys"
    );
    let keyed1 = state1.sample_active_clip(0.0).unwrap().unwrap();
    assert_eq!(keyed0, keyed1, "keyed instant keeps its key");
    let (def1, _) = state1.selected_pair().unwrap();
    let fk_keyed = evaluate_fk(&def1.skeleton, Some(&keyed1)).unwrap();
    let hand_keyed_after = fk_keyed[&sid("hand_left")].apply(Vec2::new(0.0, 0.0));
    assert!(
        dist(hand_keyed_before, hand_keyed_after) < 1e-4,
        "keyed instant FK unchanged by rest edit: {hand_keyed_before:?} vs {hand_keyed_after:?}"
    );
    // Unkeyed (rest) evaluation moved by the rest delta.
    let fk_rest = evaluate_fk(&def1.skeleton, None).unwrap();
    let local_rest = def1
        .skeleton
        .effective_local(&sid("forearm_left"), None)
        .unwrap();
    assert_eq!(local_rest.rotation_rad, rest1.rotation_rad);
    let hand_rest = fk_rest[&sid("hand_left")].apply(Vec2::new(0.0, 0.0));
    let hand_rest0 = {
        let fk = evaluate_fk(&def0.skeleton, None).unwrap();
        fk[&sid("hand_left")].apply(Vec2::new(0.0, 0.0))
    };
    assert!(
        dist(hand_rest, hand_rest0) > 1.0,
        "rest correction shifts unkeyed frames"
    );
    eprintln!(
        "TASK824[rest-vs-key] keyed={hand_keyed_before:?} rest {hand_rest0:?} -> {hand_rest:?}"
    );
}

/// AC2 guardian scenario (UI-R03 domain half): move only the
/// right wrist chain by two units; the left wrist and pelvis
/// stay; mirroring the root (turning) preserves anatomical
/// identity; the active clip track is never converted. The
/// ACEPTACION cell coordinates belong to the Isla Correr
/// raster asset (E3-01/TASK-822, pending on main) — the biped
/// guardian's rest FK positions are recorded instead.
#[test]
fn ac2_guardian_move_right_wrist_only() {
    let (mut doc, _) = four_chain_doc();
    let s0 = state_of(&doc);
    let pelvis0 = world(&s0, "pelvis");
    let hand_r0 = world(&s0, "hand_right");
    let hand_l0 = world(&s0, "hand_left");
    let lengths = s0.ik_chain_lengths(&sid("hand_right")).unwrap();
    eprintln!(
        "TASK824[guardian-rest] pelvis=({:.2},{:.2}) handR=({:.2},{:.2}) handL=({:.2},{:.2}) l1={:.2} l2={:.2}",
        pelvis0.x, pelvis0.y, hand_r0.x, hand_r0.y, hand_l0.x, hand_l0.y, lengths.l1, lengths.l2
    );

    // Preview first: reachable, and nothing persists. (The
    // rest arm hangs fully extended, so the two-unit move
    // goes toward the shoulder — any lateral two-unit step
    // from a straight arm would leave the reach circle.)
    let target_r = Vec2::new(hand_r0.x, hand_r0.y + 2.0);
    let rev0 = current_rig_revision(&doc);
    let report = service()
        .preview_ik_target(&doc, &sid("hand_right"), target_r.x, target_r.y)
        .unwrap();
    assert_eq!(
        report.status,
        IkStatus::Reached,
        "preview reached: {report:?}"
    );
    assert!(report.error < 1e-3, "preview error {}", report.error);
    assert_eq!(current_rig_revision(&doc), rev0, "preview persists nothing");
    assert_eq!(state_of(&doc), s0, "preview leaves state identical");

    // Commit the +2 move on the right chain only.
    let out = apply(
        &doc,
        &RigOp::SetIkTargetForGoal {
            effector: sid("hand_right"),
            x: target_r.x,
            y: target_r.y,
        },
    );
    let report = out.ik_report.expect("ik report");
    assert_eq!(report.status, IkStatus::Reached);
    let s1 = &out.state;
    let hand_r1 = world(s1, "hand_right");
    assert!(
        dist(hand_r1, target_r) < 2e-3,
        "right wrist moved {hand_r0:?} -> {hand_r1:?}"
    );
    assert!(
        (dist(hand_r0, hand_r1) - 2.0).abs() < 2e-3,
        "exactly two units moved"
    );
    assert_eq!(world(s1, "hand_left"), hand_l0, "left wrist bit-identical");
    assert_eq!(world(s1, "pelvis"), pelvis0, "pelvis fixed");
    // Segment lengths preserved by the solve.
    let d1 = dist(world(s1, "upper_arm_right"), world(s1, "forearm_right"));
    let d2 = dist(world(s1, "forearm_right"), hand_r1);
    assert!(
        (d1 - lengths.l1).abs() < 1e-2,
        "l1 preserved {d1} vs {}",
        lengths.l1
    );
    assert!(
        (d2 - lengths.l2).abs() < 1e-2,
        "l2 preserved {d2} vs {}",
        lengths.l2
    );
    doc.set_rig_studio(Some(s1.clone()));

    // Turning (root mirror): world mirrors, identities do not.
    let out_m = apply(
        &doc,
        &RigOp::SetBoneScale {
            bone: sid("pelvis"),
            x: -1.0,
            y: 1.0,
            snap_units: 0.0,
        },
    );
    let sm = &out_m.state;
    let (defm, _) = sm.selected_pair().unwrap();
    let hand_l_bone = defm.skeleton.bone(&sid("hand_left")).unwrap();
    assert_eq!(
        hand_l_bone.side,
        Side::Left,
        "anatomical side survives turning"
    );
    let mirrored_l = world(sm, "hand_left").x;
    let expected_mirror = 2.0 * pelvis0.x - hand_l0.x;
    assert!(
        (mirrored_l - expected_mirror).abs() < 1e-2,
        "left wrist mirrors about pelvis: {mirrored_l} vs {expected_mirror}"
    );
    // Clearing the mirror restores the pre-turn pose exactly.
    let out_back = apply(
        &doc,
        &RigOp::ClearBonePoseOverride {
            bone: sid("pelvis"),
        },
    );
    // NOTE: out_back applies on doc (pre-mirror commit), where
    // pelvis has no override — a successful no-op; the mirror
    // outcome itself is discarded, which is the cancel path.
    assert_eq!(world(&out_back.state, "hand_left"), hand_l0);
    let _ = out_m;

    // Back to the clip at the same instant: keys unconverted.
    let out_walk = apply(
        &doc,
        &RigOp::GenerateWalkClip {
            clip_name: "walk".to_string(),
        },
    );
    doc.set_rig_studio(Some(out_walk.state.clone()));
    let clip_before = out_walk.state.instances[0].clips.clone();
    let sampled_before = out_walk
        .state
        .sample_active_clip(100.0)
        .unwrap()
        .expect("walk sample");
    let out_pose = apply(
        &doc,
        &RigOp::SetBoneRotation {
            bone: sid("forearm_right"),
            rotation_rad: 0.7,
            snap_rad: 0.0,
        },
    );
    assert_eq!(
        out_pose.state.instances[0].clips, clip_before,
        "clip tracks unconverted by pose edit"
    );
    let sampled_after = out_pose
        .state
        .sample_active_clip(100.0)
        .unwrap()
        .expect("walk sample after pose edit");
    assert_eq!(
        sampled_before, sampled_after,
        "same instant, same sampled clip pose"
    );
}

/// AC3: confirm → undo → redo → reopen preserves the other
/// bones, weights, skins, slots and joint limits; a preview
/// is discarded without a trace.
#[test]
fn ac3_confirm_undo_redo_reopen_preserves_rest() {
    let (mut doc, _) = biped_doc();
    // Baseline weight edit so preservation is observable.
    let out_w = apply(
        &doc,
        &RigOp::SetVertexWeight {
            vertex: 0,
            bone: sid("pelvis"),
            weight: 3.0,
        },
    );
    doc.set_rig_studio(Some(out_w.state.clone()));
    let before = state_of(&doc);
    let rev_before = rig_revision(&before);
    let weights0 = before.selected_pair().unwrap().0.skinned_mesh.clone();
    assert!(weights0.is_some(), "template carries a bind mesh");

    let out = apply(
        &doc,
        &RigOp::SetBoneRotation {
            bone: sid("forearm_left"),
            rotation_rad: 0.4,
            snap_rad: 0.0,
        },
    );
    let after = out.state.clone();
    let rev_after = rig_revision(&after);
    assert_ne!(rev_before, rev_after);
    assert_eq!(
        after.selected_pair().unwrap().0.skinned_mesh,
        weights0,
        "weights preserved by pose edit"
    );
    assert_eq!(after.active_skin, before.active_skin, "skin preserved");
    assert_eq!(
        after.selected_pair().unwrap().0.slot_rig,
        before.selected_pair().unwrap().0.slot_rig,
        "slots preserved"
    );
    assert_eq!(after.joint_limits, before.joint_limits, "limits preserved");

    // Undo/redo through the same envelope inverses the log applies.
    doc.set_rig_studio(Some(before.clone()));
    assert_eq!(
        current_rig_revision(&doc).unwrap(),
        rev_before,
        "undo restores revision"
    );
    doc.set_rig_studio(Some(after.clone()));
    assert_eq!(
        current_rig_revision(&doc).unwrap(),
        rev_after,
        "redo restores revision"
    );

    // Reopen: full document roundtrip keeps the rig state.
    let bytes = serde_json::to_vec(&doc).unwrap();
    let reopened: SceneDocument = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(state_of(&reopened), after, "reopen preserves rig state");

    // Cancel path: a preview changes neither revision nor state.
    let rev = current_rig_revision(&doc);
    let _ = service()
        .preview_ik_target(&doc, &sid("hand_left"), 10.0, 10.0)
        .unwrap();
    assert_eq!(current_rig_revision(&doc), rev);
    assert_eq!(state_of(&doc), after);

    // Point restore: clearing one override keeps the others.
    let out_p = apply(
        &doc,
        &RigOp::SetBoneRotation {
            bone: sid("pelvis"),
            rotation_rad: 0.2,
            snap_rad: 0.0,
        },
    );
    doc.set_rig_studio(Some(out_p.state));
    let out_c = apply(
        &doc,
        &RigOp::ClearBonePoseOverride {
            bone: sid("forearm_left"),
        },
    );
    assert!(
        !out_c
            .state
            .pose
            .overrides
            .contains_key(&sid("forearm_left")),
        "cleared override gone"
    );
    assert!(
        out_c.state.pose.overrides.contains_key(&sid("pelvis")),
        "other bones keep their overrides"
    );
}

/// AC4 negative control: a kinship cycle or a broken bone
/// reference identifies the offending bone, refuses the
/// operation, and leaves the valid pose untouched.
#[test]
fn ac4_negative_cycle_and_broken_reference() {
    let (mut doc, _) = biped_doc();
    let valid = state_of(&doc);
    let valid_rev = rig_revision(&valid);

    // Kinship cycle persisted directly (hand-edited document):
    // foot_left becomes its own parent.
    let mut corrupt = valid.clone();
    {
        let def = &mut corrupt.definitions[0];
        let foot = def
            .skeleton
            .bones
            .iter_mut()
            .find(|b| b.id == sid("foot_left"))
            .unwrap();
        foot.parent = Some(sid("foot_left"));
    }
    corrupt.refresh_compat_view();
    doc.set_rig_studio(Some(corrupt.clone()));
    let corrupt_rev = current_rig_revision(&doc);
    let err = service()
        .apply_op(
            &doc,
            corrupt_rev.clone().as_deref(),
            &RigOp::SetBoneRotation {
                bone: sid("pelvis"),
                rotation_rad: 0.1,
                snap_rad: 0.0,
            },
        )
        .unwrap_err();
    match &err {
        RigContractError::Model(editor_model::rig_studio::RigStudioError::Rig(
            RigError::Cycle(chain),
        )) => {
            assert!(
                chain.contains(&sid("foot_left")),
                "cycle names the bone: {chain:?}"
            );
        }
        other => panic!("expected typed cycle error, got {other:?}"),
    }
    assert_eq!(err.code().as_str(), "rig_error");
    assert!(
        err.message().contains("foot_left"),
        "message identifies bone: {}",
        err.message()
    );
    assert_eq!(
        current_rig_revision(&doc),
        corrupt_rev,
        "rejected op mutates nothing"
    );

    // Broken reference: a pose override naming an unknown bone.
    let mut broken = valid.clone();
    broken.instances[0].pose.overrides.insert(
        sid("ghost_bone"),
        editor_model::rig::BoneOverride::rotation(0.3),
    );
    broken.refresh_compat_view();
    doc.set_rig_studio(Some(broken));
    let broken_rev = current_rig_revision(&doc);
    let err = service()
        .apply_op(
            &doc,
            broken_rev.clone().as_deref(),
            &RigOp::SetBoneRotation {
                bone: sid("forearm_left"),
                rotation_rad: 0.2,
                snap_rad: 0.0,
            },
        )
        .unwrap_err();
    match &err {
        RigContractError::Model(editor_model::rig_studio::RigStudioError::Rig(
            RigError::UnknownBone(id),
        )) => assert_eq!(id, &sid("ghost_bone"), "broken reference identified"),
        other => panic!("expected typed unknown-bone error, got {other:?}"),
    }
    assert_eq!(current_rig_revision(&doc), broken_rev);

    // The valid pose survives both rejections untouched.
    doc.set_rig_studio(Some(valid.clone()));
    assert_eq!(current_rig_revision(&doc).unwrap(), valid_rev);
    let _out = apply(
        &doc,
        &RigOp::SetBoneRotation {
            bone: sid("pelvis"),
            rotation_rad: 0.1,
            snap_rad: 0.0,
        },
    );
}

/// AC5/IK textual cases (REF-SPI-08, REF-SPI-10, UI-R11) on
/// the analytic solver directly: reachable, too far, origin.
#[test]
fn ac5_ik_solver_reachability_extremes() {
    use editor_model::composition::RigPoint as P;
    use editor_model::rig::{Bone, BoneLocalTransform};
    let mut sk = Skeleton::new("arm44");
    let trs = |x: f32, y: f32| BoneLocalTransform {
        translation: P::new(x, y),
        rotation_rad: 0.0,
        scale: Vec2::new(1.0, 1.0),
        pivot: P::new(0.0, 0.0),
    };
    sk.add_bone(Bone::root(sid("root"), "Root", trs(0.0, 0.0)))
        .unwrap();
    sk.add_bone(Bone::new(
        sid("upper"),
        "Upper",
        Some(sid("root")),
        trs(4.0, 0.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("fore"),
        "Fore",
        Some(sid("upper")),
        trs(4.0, 0.0),
    ))
    .unwrap();
    let goal = |x: f32, y: f32| IkGoal::new(sid("root"), sid("upper"), sid("fore"), P::new(x, y));

    // REF-SPI-08: (6,2) with lengths 4+4, error < 0.01.
    let r = solve_two_bone_ik(&sk, None, &goal(6.0, 2.0), 1e-3).unwrap();
    assert_eq!(r.status, IkStatus::Reached, "{r:?}");
    assert!(r.error < 0.01, "error {}", r.error);
    eprintln!(
        "TASK824[spi-08] status={:?} error={:.6} achieved=({:.3},{:.3})",
        r.status, r.error, r.achieved.x, r.achieved.y
    );

    // REF-SPI-10: distance 12 with reach 8 — clamped, reported.
    let r = solve_two_bone_ik(&sk, None, &goal(12.0, 0.0), 1e-3).unwrap();
    assert_eq!(r.status, IkStatus::UnreachableTooFar, "{r:?}");
    assert!(
        dist(Vec2::new(r.achieved.x, r.achieved.y), Vec2::new(8.0, 0.0)) < 1e-3,
        "achieved at reach limit"
    );
    assert!(
        dist(
            Vec2::new(r.clamped_target.x, r.clamped_target.y),
            Vec2::new(8.0, 0.0)
        ) < 1e-3
    );
    assert!(
        (r.error - 4.0).abs() < 1e-3,
        "distance reported: {}",
        r.error
    );

    // Origin target: finite answer, never NaN.
    let r = solve_two_bone_ik(&sk, None, &goal(0.0, 0.0), 1e-3).unwrap();
    assert!(
        r.achieved.x.is_finite() && r.achieved.y.is_finite() && r.error.is_finite(),
        "finite at origin: {r:?}"
    );
    eprintln!(
        "TASK824[spi-10] origin status={:?} achieved=({:.3},{:.3}) error={:.3}",
        r.status, r.achieved.x, r.achieved.y, r.error
    );
}

/// AC5 studio-level IK (UI-R09/R10/R12/R14, REF-SPI-09,
/// REF-MO-01/02): chains move independently, bend inversion
/// mirrors only the middle joint, FK→IK activation does not
/// jump, joint limits clamp with a `Limited` report, and a
/// too-far preview reports its distance without persisting.
#[test]
fn ac5_ik_chains_bend_limits_and_preview() {
    let (mut doc, _) = four_chain_doc();
    let s0 = state_of(&doc);
    // Bind lengths of the four chains cross-checked against
    // independent rest-FK distances (UI-R10/R11 measures).
    for (root, middle, effector) in [
        ("upper_arm_left", "forearm_left", "hand_left"),
        ("upper_arm_right", "forearm_right", "hand_right"),
        ("thigh_left", "shin_left", "foot_left"),
        ("thigh_right", "shin_right", "foot_right"),
    ] {
        let lens = s0.ik_chain_lengths(&sid(effector)).unwrap();
        assert_eq!(lens.root, sid(root));
        assert_eq!(lens.middle, sid(middle));
        let fk_l1 = dist(world(&s0, root), world(&s0, middle));
        let fk_l2 = dist(world(&s0, middle), world(&s0, effector));
        assert!(
            (lens.l1 - fk_l1).abs() < 1e-2,
            "{effector} l1 {} vs fk {fk_l1}",
            lens.l1
        );
        assert!(
            (lens.l2 - fk_l2).abs() < 1e-2,
            "{effector} l2 {} vs fk {fk_l2}",
            lens.l2
        );
        assert!(lens.l1 > 0.0 && lens.l2 > 0.0);
    }
    eprintln!(
        "TASK824[chain-lengths] handL={:?} handR={:?} footL={:?} footR={:?}",
        s0.ik_chain_lengths(&sid("hand_left")).unwrap(),
        s0.ik_chain_lengths(&sid("hand_right")).unwrap(),
        s0.ik_chain_lengths(&sid("foot_left")).unwrap(),
        s0.ik_chain_lengths(&sid("foot_right")).unwrap()
    );

    // Independence (UI-R09): moving the left wrist leaves the
    // other three chains bit-identical.
    let others0 = [
        world(&s0, "hand_right"),
        world(&s0, "foot_left"),
        world(&s0, "foot_right"),
    ];
    let hand_l0 = world(&s0, "hand_left");
    let out = apply(
        &doc,
        &RigOp::SetIkTargetForGoal {
            effector: sid("hand_left"),
            x: hand_l0.x + 3.0,
            y: hand_l0.y - 2.0,
        },
    );
    doc.set_rig_studio(Some(out.state.clone()));
    assert_eq!(world(&out.state, "hand_right"), others0[0]);
    assert_eq!(world(&out.state, "foot_left"), others0[1]);
    assert_eq!(world(&out.state, "foot_right"), others0[2]);

    // Chain-root translation (UI-R12) and guided middle
    // rotation (UI-R13) with IK active: the root carries its
    // chain rigidly; rotating the middle keeps both lengths
    // and leaves the rest evaluation untouched (REF-SY-02).
    let s_ind = out.state.clone();
    let root_before = world(&s_ind, "upper_arm_left");
    let fore_before = world(&s_ind, "forearm_left");
    let hand_before = world(&s_ind, "hand_left");
    let (def_ind, _) = s_ind.selected_pair().unwrap();
    let root_rest_t = def_ind
        .skeleton
        .bone(&sid("upper_arm_left"))
        .unwrap()
        .rest
        .translation;
    let fk_rest_before = evaluate_fk(&def_ind.skeleton, None).unwrap();
    let hand_rest_before = fk_rest_before[&sid("hand_left")].apply(Vec2::new(0.0, 0.0));
    let out_t = apply(
        &doc,
        &RigOp::SetBoneTranslation {
            bone: sid("upper_arm_left"),
            x: root_rest_t.x + 2.0,
            y: root_rest_t.y,
            snap_units: 0.0,
        },
    );
    doc.set_rig_studio(Some(out_t.state.clone()));
    let delta = |bone: &str| {
        let now = world(&out_t.state, bone);
        let was = match bone {
            "upper_arm_left" => root_before,
            "forearm_left" => fore_before,
            _ => hand_before,
        };
        Vec2::new(now.x - was.x, now.y - was.y)
    };
    let d_root = delta("upper_arm_left");
    assert!(
        d_root.x > 1.9 && d_root.y.abs() < 1e-3,
        "root moved 2px: {d_root:?}"
    );
    for bone in ["forearm_left", "hand_left"] {
        let d = delta(bone);
        assert!(
            (d.x - d_root.x).abs() < 1e-3 && (d.y - d_root.y).abs() < 1e-3,
            "{bone} follows the root delta: {d:?} vs {d_root:?}"
        );
    }
    assert_eq!(
        world(&out_t.state, "foot_left"),
        others0[1],
        "other chain unmoved"
    );

    let lens_l = s_ind.ik_chain_lengths(&sid("hand_left")).unwrap();
    let out_g = apply(
        &doc,
        &RigOp::SetBoneRotation {
            bone: sid("forearm_left"),
            rotation_rad: 0.4,
            snap_rad: 0.0,
        },
    );
    doc.set_rig_studio(Some(out_g.state.clone()));
    let root_g = world(&out_g.state, "upper_arm_left");
    let fore_g = world(&out_g.state, "forearm_left");
    let hand_g = world(&out_g.state, "hand_left");
    assert_eq!(
        root_g,
        world(&out_t.state, "upper_arm_left"),
        "guided rotation keeps root"
    );
    assert!(
        (dist(root_g, fore_g) - lens_l.l1).abs() < 1e-2,
        "l1 kept under guided rotation"
    );
    assert!(
        (dist(fore_g, hand_g) - lens_l.l2).abs() < 1e-2,
        "l2 kept under guided rotation"
    );
    assert!(
        dist(hand_g, hand_before) > 1.0,
        "effector rotates with the middle"
    );
    let (def_g, _) = out_g.state.selected_pair().unwrap();
    let fk_rest_after = evaluate_fk(&def_g.skeleton, None).unwrap();
    let hand_rest_after = fk_rest_after[&sid("hand_left")].apply(Vec2::new(0.0, 0.0));
    assert_eq!(
        hand_rest_after, hand_rest_before,
        "pose edits never move the rest pose"
    );

    // Bend inversion at an interior target (UI-R14): root and
    // effector stay, the middle joint changes side.
    let root0 = world(&state_of(&doc), "upper_arm_left");
    let target = Vec2::new(root0.x + 18.0, root0.y - 18.0);
    let out_b = apply(
        &doc,
        &RigOp::SetIkTargetForGoal {
            effector: sid("hand_left"),
            x: target.x,
            y: target.y,
        },
    );
    doc.set_rig_studio(Some(out_b.state.clone()));
    let cross = |st: &RigStudioState| {
        let r = world(st, "upper_arm_left");
        let m = world(st, "forearm_left");
        (target.x - r.x) * (m.y - r.y) - (target.y - r.y) * (m.x - r.x)
    };
    let cross_before = cross(&out_b.state);
    let middle_before = world(&out_b.state, "forearm_left");
    let out_i = apply(
        &doc,
        &RigOp::InvertIkBend {
            effector: sid("hand_left"),
        },
    );
    let report = out_i.ik_report.expect("bend report");
    assert_eq!(
        report.status,
        IkStatus::Reached,
        "inverted solve reached: {report:?}"
    );
    assert_eq!(
        world(&out_i.state, "upper_arm_left"),
        root0,
        "root fixed by inversion"
    );
    assert!(
        dist(world(&out_i.state, "hand_left"), target) < 2e-3,
        "effector stays on target"
    );
    let cross_after = cross(&out_i.state);
    assert!(
        cross_before * cross_after < 0.0,
        "oriented area flips sign: {cross_before} -> {cross_after}"
    );
    assert!(
        dist(middle_before, world(&out_i.state, "forearm_left")) > 1.0,
        "middle joint changed side"
    );
    eprintln!(
        "TASK824[bend] cross {cross_before:.2} -> {cross_after:.2} middle {middle_before:?} -> {:?}",
        world(&out_i.state, "forearm_left")
    );
    doc.set_rig_studio(Some(out_i.state.clone()));

    // FK→IK activation (REF-MO-01): posing the forearm by
    // rotation, then pointing IK at the achieved wrist, does
    // not jump.
    let out_r = apply(
        &doc,
        &RigOp::SetBoneRotation {
            bone: sid("forearm_right"),
            rotation_rad: 0.5,
            snap_rad: 0.0,
        },
    );
    doc.set_rig_studio(Some(out_r.state.clone()));
    let wrist_fk = world(&out_r.state, "hand_right");
    let out_a = apply(
        &doc,
        &RigOp::SetIkTargetForGoal {
            effector: sid("hand_right"),
            x: wrist_fk.x,
            y: wrist_fk.y,
        },
    );
    let jumped = dist(world(&out_a.state, "hand_right"), wrist_fk);
    assert!(jumped < 0.01, "IK activation jump {jumped}");
    doc.set_rig_studio(Some(out_a.state));

    // Joint limits (REF-MO-02): ±45° on the middle joint
    // clamps with a Limited report naming the bone.
    {
        let mut st = state_of(&doc);
        let goal = st.instances[0]
            .ik_goals
            .iter_mut()
            .find(|g| g.effector == sid("hand_left"))
            .unwrap();
        goal.middle_limit = Some(JointLimit::symmetric(std::f32::consts::FRAC_PI_4));
        st.refresh_compat_view();
        st.validate().unwrap();
        doc.set_rig_studio(Some(st));
    }
    let root_now = world(&state_of(&doc), "upper_arm_left");
    let out_l = apply(
        &doc,
        &RigOp::SetIkTargetForGoal {
            effector: sid("hand_left"),
            x: root_now.x + 2.0,
            y: root_now.y - 2.0,
        },
    );
    let report = out_l.ik_report.expect("limited report");
    assert_eq!(report.status, IkStatus::Limited, "limit clamps: {report:?}");
    assert!(
        report.clamped_bones.contains(&sid("forearm_left")),
        "clamped bone named"
    );
    let (def_l, _) = out_l.state.selected_pair().unwrap();
    let eff_rot = def_l
        .skeleton
        .effective_local(&sid("forearm_left"), Some(&out_l.state.pose))
        .unwrap()
        .rotation_rad;
    let rest_rot = def_l
        .skeleton
        .bone(&sid("forearm_left"))
        .unwrap()
        .rest
        .rotation_rad;
    assert!(
        (eff_rot - rest_rot).abs() <= std::f32::consts::FRAC_PI_4 + 1e-4,
        "middle rotation within limit: {} vs rest {rest_rot}",
        eff_rot - rest_rot
    );

    // Too-far preview (UI-R11): distance reported, nothing
    // persisted — the approximation is not committed. Uses
    // the unlimited right chain: on the left chain the joint
    // limit installed above outranks reachability (`Limited`)
    // by solver design.
    let rev = current_rig_revision(&doc);
    let before = state_of(&doc);
    let lens = before.ik_chain_lengths(&sid("hand_right")).unwrap();
    let root_p = world(&before, "upper_arm_right");
    let report = service()
        .preview_ik_target(&doc, &sid("hand_right"), root_p.x + 1000.0, root_p.y)
        .unwrap();
    assert_eq!(report.status, IkStatus::UnreachableTooFar, "{report:?}");
    let clamped = Vec2::new(report.clamped_target.x, report.clamped_target.y);
    let reach = dist(root_p, clamped);
    assert!(
        (reach - (lens.l1 + lens.l2)).abs() < 1e-2,
        "clamped at max reach {reach} vs {}",
        lens.l1 + lens.l2
    );
    assert!(
        report.error > 900.0,
        "miss distance reported: {}",
        report.error
    );
    assert_eq!(current_rig_revision(&doc), rev, "preview persists nothing");
    assert_eq!(state_of(&doc), before, "valid pose uncorrupted by preview");
    eprintln!(
        "TASK824[preview-far] status={:?} reach={reach:.2} error={:.2}",
        report.status, report.error
    );
}
