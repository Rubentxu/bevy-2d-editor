//! TASK-236 (R03) AC1: the native rigging service drives the
//! whole lifecycle — create rig, edit bone, IK, weights, skin,
//! clip, instances — and a revision conflict mutates nothing.
//!
//! Every outcome is applied through the production processor
//! (`editor_bevy::processor::apply`, the same applier the GUI
//! session wraps), so the envelope the service builds is proven
//! against the real command path, inverse included.

use editor_application::RigService;
use editor_model::Principal;
use editor_model::SceneDocument;
use editor_model::ids::StableId;
use editor_model::rig::Pose;
use editor_model::rig_contract::{RigContractError, RigOp, RigOutcome, current_rig_revision};
use editor_model::rig_studio::{RigInstance, RigStudioError, RigStudioState};
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};

fn empty_doc() -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.scene_id = "rig-service-ac1".to_string();
    doc.name = "Rig Service AC1".to_string();
    doc
}

/// Apply an outcome through the production processor.
fn commit(doc: &mut SceneDocument, outcome: RigOutcome) -> RigOutcome {
    let inverse = editor_bevy::processor::apply(doc, &outcome.envelope.command)
        .expect("service envelope applies through the processor");
    // The inverse must restore the pre-op rig (undo rides the log).
    assert!(matches!(
        inverse,
        editor_model::command::Command::SetRigStudioState { .. }
    ));
    outcome
}

fn current_rev(doc: &SceneDocument) -> String {
    current_rig_revision(doc).expect("rig present")
}

#[test]
fn ac1_service_drives_create_bone_ik_weights_skin_clip_and_instances() {
    let service = RigService::new(Principal::Agent("rig-ac1".to_string()));
    let mut doc = empty_doc();

    // Create.
    let created = service
        .apply_op(
            &doc,
            Some(""),
            &RigOp::CreateFromTemplateSlug {
                slug: "biped".to_string(),
                size: 180.0,
                seed: 42,
            },
        )
        .expect("create from slug");
    assert_eq!(created.delta.before_revision, None);
    assert_eq!(created.delta.changed, vec!["rig_studio".to_string()]);
    assert!(created.state.skeleton.bones.len() > 10);
    assert_eq!(
        created.envelope.metadata.authorship.to_wire(),
        "agent:rig-ac1",
        "service authorship stamps the envelope"
    );
    let created = commit(&mut doc, created);
    let rev = current_rev(&doc);
    assert_eq!(rev, created.delta.after_revision.clone().unwrap());

    // Edit bone (rotation, snapped in the model).
    let forearm = StableId::new("forearm_left");
    let edited = service
        .apply_op(
            &doc,
            Some(&rev),
            &RigOp::SetBoneRotation {
                bone: forearm.clone(),
                rotation_rad: 0.3,
                snap_rad: 0.0,
            },
        )
        .expect("bone rotation");
    assert!(edited.delta.changed.contains(&"pose".to_string()));
    assert_ne!(edited.delta.after_revision, edited.delta.before_revision);
    commit(&mut doc, edited);
    let state = doc.rig_studio().expect("rig after bone edit");
    let applied = state.pose.overrides[&forearm].rotation_rad.unwrap();
    assert!((applied - 0.3).abs() < 1e-6, "rotation applied: {applied}");

    // Re-setting the same value is a detected no-op: equal
    // revisions, empty delta.
    let noop = service
        .apply_op(
            &doc,
            Some(&current_rev(&doc)),
            &RigOp::SetBoneRotation {
                bone: forearm.clone(),
                rotation_rad: 0.3,
                snap_rad: 0.0,
            },
        )
        .expect("idempotent rotation");
    assert!(
        noop.delta.changed.is_empty(),
        "no-op delta must be empty, got {:?}",
        noop.delta.changed
    );
    assert_eq!(noop.delta.before_revision, noop.delta.after_revision);

    // IK re-solve.
    let rev = current_rev(&doc);
    let hand_before = state
        .world_positions(None)
        .unwrap()
        .get(&StableId::new("hand_left"))
        .copied()
        .expect("hand_left");
    let ik = service
        .apply_op(
            &doc,
            Some(&rev),
            &RigOp::SetIkTarget {
                x: hand_before.x + 20.0,
                y: hand_before.y - 15.0,
            },
        )
        .expect("ik target");
    let report = ik.ik_report.as_ref().expect("ik report rides the outcome");
    assert!(report.error < 30.0, "ik error {}", report.error);
    assert!(ik.delta.changed.contains(&"ik_goals".to_string()));
    commit(&mut doc, ik);

    // Weights (renormalised to sum 1).
    let state = doc.rig_studio().unwrap();
    let dominant = state.skinned_mesh.as_ref().unwrap().weights[0]
        .influences
        .iter()
        .max_by(|a, b| a.weight.total_cmp(&b.weight))
        .unwrap()
        .bone
        .clone();
    let weighted = service
        .apply_op(
            &doc,
            Some(&current_rev(&doc)),
            &RigOp::SetVertexWeight {
                vertex: 0,
                bone: dominant.clone(),
                weight: 3.0,
            },
        )
        .expect("vertex weight");
    assert!(weighted.delta.changed.contains(&"skinned_mesh".to_string()));
    commit(&mut doc, weighted);
    let state = doc.rig_studio().unwrap();
    let sum: f32 = state.skinned_mesh.as_ref().unwrap().weights[0]
        .influences
        .iter()
        .map(|i| i.weight)
        .sum();
    assert!((sum - 1.0).abs() < 1e-4, "weights renormalised: {sum}");

    // Skin selection.
    let skins = &state.slot_rig.skins;
    let target_skin = skins.get(1).unwrap_or(&skins[0]).id.clone();
    let skinned = service
        .apply_op(
            &doc,
            Some(&current_rev(&doc)),
            &RigOp::SetActiveSkin {
                skin: target_skin.clone(),
            },
        )
        .expect("active skin");
    commit(&mut doc, skinned);
    assert_eq!(doc.rig_studio().unwrap().active_skin, target_skin);

    // Clip: bake walk, edit a key, clear active.
    let walked = service
        .apply_op(
            &doc,
            Some(&current_rev(&doc)),
            &RigOp::GenerateWalkClip {
                clip_name: "walk".to_string(),
            },
        )
        .expect("walk bake");
    assert!(walked.delta.changed.contains(&"clips".to_string()));
    commit(&mut doc, walked);
    let state = doc.rig_studio().unwrap();
    assert!(state.clips.iter().any(|c| c.name == "walk"));
    assert_eq!(state.active_clip.as_deref(), Some("walk"));
    let (track_bone, before) = {
        let clip = state.clips.iter().find(|c| c.name == "walk").unwrap();
        let track = clip
            .tracks
            .iter()
            .find(|t| !t.rotation.is_empty())
            .expect("rotation track");
        (track.bone.clone(), track.rotation[0].rotation_rad)
    };
    let keyed = service
        .apply_op(
            &doc,
            Some(&current_rev(&doc)),
            &RigOp::EditClipRotationKey {
                clip_name: "walk".to_string(),
                bone: track_bone.clone(),
                key_index: 0,
                rotation_rad: before + 0.25,
            },
        )
        .expect("key edit");
    commit(&mut doc, keyed);
    let state = doc.rig_studio().unwrap();
    let edited_val = state
        .clips
        .iter()
        .find(|c| c.name == "walk")
        .unwrap()
        .tracks
        .iter()
        .find(|t| t.bone == track_bone)
        .unwrap()
        .rotation[0]
        .rotation_rad;
    assert!((edited_val - (before + 0.25)).abs() < 1e-6);
    let cleared = service
        .apply_op(
            &doc,
            Some(&current_rev(&doc)),
            &RigOp::SetActiveClip { clip_name: None },
        )
        .expect("clear active clip");
    commit(&mut doc, cleared);
    assert_eq!(doc.rig_studio().unwrap().active_clip, None);

    // Instances (TASK-235 surface through the service).
    let state = doc.rig_studio().unwrap();
    let def_id = state.definitions[0].id.clone();
    let first_id = state.instances[0].id.clone();
    let hero_b = StableId::new("hero_b");
    let added = service
        .apply_op(
            &doc,
            Some(&current_rev(&doc)),
            &RigOp::AddInstance {
                definition_id: def_id.clone(),
                instance_id: hero_b.clone(),
            },
        )
        .expect("add instance");
    commit(&mut doc, added);
    let posed = service
        .apply_op(
            &doc,
            Some(&current_rev(&doc)),
            &RigOp::SetInstanceBoneRotation {
                instance_id: hero_b.clone(),
                bone: forearm.clone(),
                rotation_rad: 0.9,
                snap_rad: 0.0,
            },
        )
        .expect("pose instance B forearm");
    commit(&mut doc, posed);
    let selected = service
        .apply_op(
            &doc,
            Some(&current_rev(&doc)),
            &RigOp::SelectInstance {
                instance_id: first_id.clone(),
            },
        )
        .expect("select first instance");
    commit(&mut doc, selected);
    let mut state = doc.rig_studio().unwrap();
    let fk_a = state.instance_world_positions(&first_id).unwrap();
    let fk_b = state.instance_world_positions(&hero_b).unwrap();
    assert_ne!(
        fk_a[&StableId::new("hand_left")],
        fk_b[&StableId::new("hand_left")],
        "B's forearm pose must move only B's hand"
    );
}

#[test]
fn ac1_stale_revision_conflict_mutates_nothing() {
    let service = RigService::new(Principal::Agent("rig-conflict".to_string()));
    let mut doc = empty_doc();
    let created = service
        .apply_op(
            &doc,
            Some(""),
            &RigOp::CreateFromTemplateSlug {
                slug: "biped".to_string(),
                size: 180.0,
                seed: 42,
            },
        )
        .expect("create");
    commit(&mut doc, created);
    let rev1 = current_rev(&doc);

    // Winner moves first.
    let forearm = StableId::new("forearm_left");
    let winner = service
        .apply_op(
            &doc,
            Some(&rev1),
            &RigOp::SetBoneRotation {
                bone: forearm.clone(),
                rotation_rad: 0.3,
                snap_rad: 0.0,
            },
        )
        .expect("winner edit");
    commit(&mut doc, winner);
    let rev2 = current_rev(&doc);
    assert_ne!(rev1, rev2);
    let snapshot = doc.rig_studio().expect("rig after winner");

    // Loser replays with the stale revision: explicit conflict,
    // and the document state is byte-for-byte the winner's.
    let err = service
        .apply_op(
            &doc,
            Some(&rev1),
            &RigOp::SetBoneRotation {
                bone: forearm.clone(),
                rotation_rad: 0.9,
                snap_rad: 0.0,
            },
        )
        .expect_err("stale writer must conflict");
    assert_eq!(err.code().as_str(), "revision_conflict");
    let obj = err.error_object();
    assert_eq!(obj["expected_revision"], rev1);
    assert_eq!(obj["actual_revision"], rev2);
    assert!(matches!(err, RigContractError::RevisionConflict { .. }));
    assert_eq!(
        doc.rig_studio(),
        Some(snapshot.clone()),
        "conflict must not mutate the document"
    );

    // Create-over-existing guarded by expect-absent conflicts too.
    let err = service
        .apply_op(
            &doc,
            Some(""),
            &RigOp::CreateFromTemplateSlug {
                slug: "biped".to_string(),
                size: 180.0,
                seed: 42,
            },
        )
        .expect_err("create over existing rig must conflict");
    assert_eq!(err.code().as_str(), "revision_conflict");
    assert_eq!(doc.rig_studio(), Some(snapshot));
}

#[test]
fn fk_errors_are_typed_and_structured() {
    let service = RigService::new(Principal::Agent("rig-fk".to_string()));
    // No rig at all: edits fail loud with no_rig_state.
    let empty = empty_doc();
    let err = service
        .apply_op(
            &empty,
            None,
            &RigOp::SetBoneRotation {
                bone: StableId::new("forearm_left"),
                rotation_rad: 0.1,
                snap_rad: 0.0,
            },
        )
        .expect_err("edit without rig");
    assert_eq!(err.code().as_str(), "no_rig_state");
    assert!(matches!(err, RigContractError::NoRigState));

    let mut doc = empty_doc();
    let created = service
        .apply_op(
            &doc,
            Some(""),
            &RigOp::CreateFromTemplateSlug {
                slug: "biped".to_string(),
                size: 180.0,
                seed: 42,
            },
        )
        .expect("create");
    commit(&mut doc, created);
    let rev = current_rev(&doc);
    let snapshot = doc.rig_studio().clone();

    // Unknown definition.
    let err = service
        .apply_op(
            &doc,
            Some(&rev),
            &RigOp::AddInstance {
                definition_id: StableId::new("no-such-def"),
                instance_id: StableId::new("x"),
            },
        )
        .expect_err("unknown definition");
    assert_eq!(err.code().as_str(), "unknown_definition");
    assert_eq!(err.error_object()["definition"], "no-such-def");
    assert!(matches!(
        err,
        RigContractError::Model(RigStudioError::UnknownDefinition(ref id)) if id.as_str() == "no-such-def"
    ));

    // Unknown instance (select + per-instance pose).
    let err = service
        .apply_op(
            &doc,
            Some(&rev),
            &RigOp::SelectInstance {
                instance_id: StableId::new("no-such-inst"),
            },
        )
        .expect_err("unknown instance select");
    assert_eq!(err.code().as_str(), "unknown_instance");
    assert_eq!(err.error_object()["instance"], "no-such-inst");
    let err = service
        .apply_op(
            &doc,
            Some(&rev),
            &RigOp::SetInstanceBoneRotation {
                instance_id: StableId::new("no-such-inst"),
                bone: StableId::new("forearm_left"),
                rotation_rad: 0.5,
                snap_rad: 0.0,
            },
        )
        .expect_err("unknown instance pose");
    assert_eq!(err.code().as_str(), "unknown_instance");

    // Unknown bone / skin / slug stay invalid_input-structured.
    let err = service
        .apply_op(
            &doc,
            Some(&rev),
            &RigOp::SetBoneRotation {
                bone: StableId::new("no-such-bone"),
                rotation_rad: 0.1,
                snap_rad: 0.0,
            },
        )
        .expect_err("unknown bone");
    assert_eq!(err.code().as_str(), "invalid_input");
    let err = service
        .apply_op(
            &doc,
            Some(&rev),
            &RigOp::SetActiveSkin {
                skin: StableId::new("no-such-skin"),
            },
        )
        .expect_err("unknown skin");
    assert_eq!(err.code().as_str(), "invalid_input");
    let err = service
        .apply_op(
            &doc,
            None,
            &RigOp::CreateFromTemplateSlug {
                slug: "no-such-template".to_string(),
                size: 100.0,
                seed: 42,
            },
        )
        .expect_err("unknown slug");
    assert_eq!(err.code().as_str(), "invalid_input");

    assert_eq!(
        doc.rig_studio(),
        snapshot,
        "every rejection left the doc untouched"
    );

    // Orphan instance: forged persisted state whose instance
    // references a missing definition. Editing it through the
    // service surfaces the typed FK error, explicitly.
    let mut forged = RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateParams {
            size: 180.0,
            segments: 2,
            limb_pairs: 0,
            limb_segments: 0,
        },
        42,
    )
    .expect("forged base");
    forged.instances.push(RigInstance {
        id: StableId::new("orphan1"),
        definition_id: StableId::new("missing-def"),
        pose: Pose::new("orphan1"),
        active_skin: forged.active_skin.clone(),
        ik_goals: Vec::new(),
        clips: Vec::new(),
        active_clip: None,
        remix_provenance: None,
        character_origin: None,
    });
    let mut orphan_doc = empty_doc();
    orphan_doc.set_rig_studio(Some(forged.clone()));
    let before = orphan_doc.rig_studio();
    let err = service
        .apply_op(
            &orphan_doc,
            None,
            &RigOp::SelectInstance {
                instance_id: StableId::new("orphan1"),
            },
        )
        .expect_err("orphan select must fail typed");
    assert_eq!(err.code().as_str(), "orphan_instance");
    let obj = err.error_object();
    assert_eq!(obj["instance"], "orphan1");
    assert_eq!(obj["definition"], "missing-def");
    assert!(matches!(
        err,
        RigContractError::Model(RigStudioError::OrphanInstance { .. })
    ));
    assert_eq!(
        orphan_doc.rig_studio(),
        before,
        "orphan rejection mutates nothing"
    );
    let _ = forged;
}
