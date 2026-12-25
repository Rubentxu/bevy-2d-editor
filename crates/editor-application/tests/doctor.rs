//! TASK-230 (C24) integration tests for the Asset Doctor &
//! Motion Doctor.
//!
//! Every category gets a synthetic defect injected into an
//! otherwise-valid fixture and asserted WITH its measured value;
//! the clean fixtures are real artifacts from earlier slices
//! (C13 blueprint state, a C08-style seamless clip, a C14 pack)
//! and must yield ZERO Measured findings. Corrections are tested
//! unauthorized (no mutation) and authorized (applied, undoable,
//! revalidated clean, focal tests listed).
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test doctor`

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::doctor::{
    ArtifactKind, ArtifactRef, CorrectionAuthorization, CorrectionKind, DoctorCategory,
    DoctorConfig, DoctorMethod, DoctorQuery, DoctorReport, DoctorSnapshot, FindingClass,
    FindingSeverity, apply_corrections, apply_doctor_command, diagnose, diagnose_document,
    impact_of,
};
use editor_application::doctor_cli::execute as doctor_execute;
use editor_application::extension::asset_factory::{
    CandidateRecord, CandidateState, ProvenanceRecord, ProviderClass,
};
use editor_model::atlas::{AtlasSource, PackOptions, pack_atlas};
use editor_model::bone_clip::{
    BoneClip, BoneTrack, ClipEvent, Easing, LoopMode, RotationKey, TranslationKey,
};
use editor_model::composition::{Pivot, RigPoint};
use editor_model::document::{Entity, SceneDocument, Vec2};
use editor_model::ids::LocalId;
use editor_model::ids::StableId;
use editor_model::physics::{
    AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter, PhysicsMaterial,
    PhysicsStudioState,
};
use editor_model::principal::Principal;
use editor_model::recipes::{DerivativeBinding, RecipeDefinition, RecipeId, RecipeRegistry};
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};
use editor_model::skinning::{BoneWeight, VertexWeights};
use editor_model::time::Timestamp;

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn biped_state() -> RigStudioState {
    RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateParams {
            size: 180.0,
            segments: 2,
            limb_pairs: 0,
            limb_segments: 0,
        },
        42,
    )
    .expect("biped template rig")
}

fn doc_with_rig(state: RigStudioState) -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.scene_id = "doctor-test".to_string();
    doc.set_rig_studio(Some(state));
    doc
}

/// TASK-258: defects are forged on the canonical registries
/// (the authority the doctor now reads), not on the derived
/// flat compatibility view.
fn def_mut(state: &mut RigStudioState) -> &mut editor_model::rig_studio::RigDefinition {
    let def_id = state.definitions[0].id.clone();
    state.definition_mut(&def_id).unwrap()
}

fn inst_mut(state: &mut RigStudioState) -> &mut editor_model::rig_studio::RigInstance {
    let inst_id = state.instances[0].id.clone();
    state.instance_mut(&inst_id).unwrap()
}

fn categories(
    report: &editor_application::DoctorReport,
    cat: DoctorCategory,
) -> Vec<&editor_application::Finding> {
    report
        .measured
        .iter()
        .filter(|f| f.category == cat)
        .collect()
}

fn rotation_clip(name: &str, bone: &str, keys: &[(f32, f32)], loop_mode: LoopMode) -> BoneClip {
    let mut clip = BoneClip::new(name, 1000.0);
    clip.loop_mode = loop_mode;
    clip.tracks = vec![BoneTrack {
        bone: sid(bone),
        rotation: keys
            .iter()
            .map(|(t, v)| RotationKey {
                time_ms: *t,
                rotation_rad: *v,
                easing: Easing::Linear,
            })
            .collect(),
        translation: Vec::new(),
        scale: Vec::new(),
    }];
    clip
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-doctor-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ─────────────────────────────────────────────────────────────────────
// Clean fixtures: zero Measured (no false positives on verified work)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn clean_c08_seamless_loop_clip_has_zero_measured() {
    let state = biped_state();
    let clip = rotation_clip(
        "wave_idle",
        "forearm_left",
        &[(0.0, 0.0), (500.0, 0.3), (1000.0, 0.0)],
        LoopMode::Loop,
    );
    let mut measured = Vec::new();
    let mut judgment = Vec::new();
    editor_application::doctor::motion::check_clip(
        &state.skeleton,
        &state.joint_limits,
        &clip,
        &DoctorConfig::default(),
        &mut measured,
        &mut judgment,
    );
    assert!(measured.is_empty(), "clean C08 clip flagged: {measured:?}");
}

#[test]
fn clean_c14_atlas_pack_has_zero_measured() {
    let sources = vec![
        AtlasSource::new(sid("frame_a"), 32, 32),
        AtlasSource::new(sid("frame_b"), 16, 48),
        AtlasSource::new(sid("frame_c"), 24, 24),
    ];
    let plan = pack_atlas(&sources, &PackOptions::default()).expect("pack");
    plan.validate().expect("packer plan valid");
    let snapshot = DoctorSnapshot {
        atlas_plan: Some(plan),
        ..DoctorSnapshot::default()
    };
    let report = diagnose(&snapshot, &DoctorConfig::default()).expect("diagnose");
    assert!(
        report.measured.is_empty(),
        "clean C14 plan flagged: {:?}",
        report.measured
    );
}

#[test]
fn clean_c13_blueprint_document_has_zero_measured() {
    use editor_model::character_blueprint::{
        CharacterBlueprintParams, apply_blueprint_to_document, generate_character_blueprint,
    };
    let params = CharacterBlueprintParams {
        seed: Some(7),
        ..CharacterBlueprintParams::default()
    };
    let outcome = generate_character_blueprint(&params).expect("blueprint");
    let mut doc = SceneDocument::default();
    apply_blueprint_to_document(&mut doc, &outcome);
    let report = diagnose_document(&doc);
    assert!(
        report.measured.is_empty(),
        "clean C13 blueprint flagged with Measured findings: {:?}",
        report
            .measured
            .iter()
            .map(|f| (f.category, f.artifact.describe(), f.message.clone()))
            .collect::<Vec<_>>()
    );
}

// ─────────────────────────────────────────────────────────────────────
// Synthetic defects, one per category, asserted with values
// ─────────────────────────────────────────────────────────────────────

#[test]
fn dangling_parent_reference_detected_with_measurement() {
    let mut doc = SceneDocument::default();
    doc.entities = vec![Entity {
        id: sid("hero"),
        local_id: LocalId::new("hero"),
        name: "Hero".to_string(),
        parent: Some(sid("ghost_parent")),
        components: Vec::new(),
        extension_data: BTreeMap::new(),
    }];
    let report = diagnose_document(&doc);
    let found = categories(&report, DoctorCategory::DanglingReference);
    assert_eq!(found.len(), 1, "findings: {:?}", report.measured);
    assert_eq!(found[0].artifact.id, "hero");
    assert_eq!(found[0].measurement.as_ref().unwrap().value, 1.0);
    assert!(found[0].evidence.contains("ghost_parent"));
}

fn candidate_record(
    id: &str,
    license: &str,
    approved: bool,
    class: ProviderClass,
) -> CandidateRecord {
    CandidateRecord {
        id: id.to_string(),
        kind: editor_application::extension::asset_factory::AssetKind::Image,
        derivative_id: "deriv1".to_string(),
        sha256_hex: "ab12".to_string(),
        size_bytes: 4,
        provenance: ProvenanceRecord {
            provider_id: "test.provider".to_string(),
            provider_class: class,
            model_version: None,
            prompt: None,
            seed: 1,
            parameters: serde_json::Value::Null,
            parameter_sources: Default::default(),
            profile_name: None,
            profile_version: None,
            license: license.to_string(),
            author: Principal::parse("user").expect("principal"),
            created_at: Timestamp::from(1000_u64),
            fallback_used: false,
            fallback_reason: None,
            source_name: None,
        },
        state: if approved {
            CandidateState::Approved {
                reviewer: Principal::parse("user").expect("principal"),
                at: Timestamp::from(2000_u64),
                derivative_id: "deriv1".to_string(),
                fingerprint: "ff00".to_string(),
            }
        } else {
            CandidateState::Pending
        },
    }
}

#[test]
fn missing_license_on_published_candidate_is_measured_pending_is_advisory() {
    let snapshot = DoctorSnapshot {
        candidates: vec![
            candidate_record("cand-pub", "undeclared", true, ProviderClass::Procedural),
            candidate_record("cand-pend", "", false, ProviderClass::Procedural),
            candidate_record("cand-ok", "CC0-1.0", true, ProviderClass::Procedural),
        ],
        ..DoctorSnapshot::default()
    };
    let report = diagnose(&snapshot, &DoctorConfig::default()).expect("diagnose");
    let measured = categories(&report, DoctorCategory::License);
    assert_eq!(measured.len(), 1, "measured licenses: {measured:?}");
    assert_eq!(measured[0].artifact.id, "cand-pub");
    assert_eq!(
        measured[0].measurement.as_ref().unwrap().threshold,
        Some(1.0)
    );
    // Pending candidate: Judgment only, never blocks cleanliness.
    assert_eq!(report.judgment_count(), 1);
    assert_eq!(report.judgment[0].artifact.id, "cand-pend");
    assert_eq!(
        report.judgment[0].class,
        editor_application::FindingClass::Judgment
    );
}

fn circle_collider(id: &str, radius: f32) -> AuthoredCollider {
    AuthoredCollider::bake(
        sid(id),
        None,
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::default(),
        ColliderSource::Circle {
            center: Vec2::new(0.0, 0.0),
            radius,
            segments: 12,
        },
        BakeOptions::default(),
    )
    .expect("bake circle")
}

fn doc_with_colliders(colliders: Vec<AuthoredCollider>) -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.set_physics_studio(Some(PhysicsStudioState {
        version: editor_model::physics::PHYSICS_STUDIO_FORMAT_VERSION,
        colliders,
    }));
    doc
}

#[test]
fn stale_collider_detected_with_polygon_counts() {
    let mut collider = circle_collider("col_stale", 5.0);
    // Edit the source without rebaking (the C17 independence contract).
    collider.source = ColliderSource::Circle {
        center: Vec2::new(0.0, 0.0),
        radius: 9.0,
        segments: 12,
    };
    assert!(collider.is_stale());
    let report = diagnose_document(&doc_with_colliders(vec![collider]));
    let found = categories(&report, DoctorCategory::GeometryStale);
    assert_eq!(found.len(), 1, "findings: {:?}", report.measured);
    assert_eq!(found[0].artifact.id, "col_stale");
    assert!(found[0].evidence.contains("12 points") || found[0].evidence.contains("points"));
    assert_eq!(
        found[0].severity,
        editor_application::FindingSeverity::Error
    );
}

#[test]
fn unbakedable_collider_source_detected_at_bake() {
    // Bowtie (self-intersecting) polygon: only surfaces at bake.
    let mut collider = circle_collider("col_pinch", 5.0);
    collider.source = ColliderSource::Polygon(editor_model::geometry::ColliderPolygon {
        points: vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(4.0, 4.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(0.0, 4.0),
        ],
    });
    let report = diagnose_document(&doc_with_colliders(vec![collider]));
    let found = categories(&report, DoctorCategory::GeometryBake);
    assert_eq!(found.len(), 1, "findings: {:?}", report.measured);
    assert_eq!(found[0].artifact.id, "col_pinch");
}

#[test]
fn tampered_bake_hash_detected_as_invalid() {
    let mut collider = circle_collider("col_hash", 5.0);
    collider.bake_hash = "deadbeef".to_string();
    let report = diagnose_document(&doc_with_colliders(vec![collider]));
    let found = categories(&report, DoctorCategory::GeometryInvalid);
    assert_eq!(found.len(), 1, "findings: {:?}", report.measured);
    assert!(found[0].evidence.contains("deadbeef"));
}

#[test]
fn out_of_range_pivot_detected_with_values() {
    let mut source = AtlasSource::new(sid("frame_bad_pivot"), 32, 32);
    source.pivot = Pivot::new(1.5, 0.5);
    let mut doc = SceneDocument::default();
    let mut atlas = editor_model::atlas::AtlasStudioState::default();
    atlas.sources = vec![source];
    doc.set_atlas_studio(Some(atlas));
    let report = diagnose_document(&doc);
    let found = categories(&report, DoctorCategory::Pivot);
    assert_eq!(found.len(), 1, "findings: {:?}", report.measured);
    assert_eq!(found[0].artifact.id, "frame_bad_pivot");
    assert_eq!(found[0].measurement.as_ref().unwrap().value, 1.5);
}

#[test]
fn overlapping_atlas_frames_detected_with_area() {
    let sources = vec![
        AtlasSource::new(sid("frame_a"), 32, 32),
        AtlasSource::new(sid("frame_b"), 32, 32),
    ];
    let mut plan = pack_atlas(&sources, &PackOptions::default()).expect("pack");
    let first_rect = plan.frames[0].atlas_rect;
    plan.frames[1].atlas_rect = first_rect;
    let snapshot = DoctorSnapshot {
        atlas_plan: Some(plan),
        ..DoctorSnapshot::default()
    };
    let report = diagnose(&snapshot, &DoctorConfig::default()).expect("diagnose");
    let found = categories(&report, DoctorCategory::Atlas);
    assert_eq!(found.len(), 1, "findings: {:?}", report.measured);
    assert_eq!(
        found[0].measurement.as_ref().unwrap().value,
        32.0 * 32.0,
        "overlap area must be the full shared rect"
    );
    assert_eq!(found[0].measurement.as_ref().unwrap().unit, "overlap_px");
}

fn diagnose_clip_in_state(
    state: &RigStudioState,
    clip: BoneClip,
) -> editor_application::DoctorReport {
    let mut rig = state.clone();
    inst_mut(&mut rig).clips = vec![clip];
    diagnose_document(&doc_with_rig(rig))
}

#[test]
fn broken_loop_seam_detected_but_once_clip_exempt() {
    let state = biped_state();
    let broken = rotation_clip(
        "seam_bad",
        "forearm_left",
        &[(0.0, 0.0), (1000.0, 1.0)],
        LoopMode::Loop,
    );
    let report = diagnose_clip_in_state(&state, broken);
    let found = categories(&report, DoctorCategory::LoopSeam);
    assert_eq!(found.len(), 1, "findings: {:?}", report.measured);
    let seam_value = found[0].measurement.as_ref().unwrap().value;
    assert!(
        (seam_value - 1.0).abs() < 1e-3,
        "seam delta ~1 rad, got {seam_value}"
    );
    assert_eq!(found[0].measurement.as_ref().unwrap().unit, "rad");

    // Same keys declared Once: measured discontinuity is authored
    // content, not a defect.
    let once = rotation_clip(
        "seam_bad",
        "forearm_left",
        &[(0.0, 0.0), (1000.0, 1.0)],
        LoopMode::Once,
    );
    let report = diagnose_clip_in_state(&state, once);
    assert!(
        categories(&report, DoctorCategory::LoopSeam).is_empty(),
        "Once clip must not raise a seam finding: {:?}",
        report.measured
    );
}

#[test]
fn duplicate_out_of_range_and_unordered_events_detected() {
    let state = biped_state();
    let mut clip = rotation_clip(
        "events_bad",
        "forearm_left",
        &[(0.0, 0.0), (1000.0, 0.0)],
        LoopMode::Once,
    );
    clip.events = vec![
        ClipEvent::new("step", 500.0),
        ClipEvent::new("step", 600.0),
        ClipEvent::new("late", 1500.0),
        ClipEvent::new("early", 100.0),
    ];
    let report = diagnose_clip_in_state(&state, clip);
    let found = categories(&report, DoctorCategory::ClipEvents);
    assert_eq!(found.len(), 3, "findings: {:?}", report.measured);
    // Duplicate 'step' (count 2), out-of-range 'late' (1500 > 1000),
    // unordered 'early' (100 follows 1500).
    assert!(found.iter().any(|f| f.subkey == "duplicate:step"));
    assert!(found.iter().any(|f| f.subkey.contains("late")));
    assert!(found.iter().any(|f| f.subkey.contains("early")));
    let late = found.iter().find(|f| f.subkey.contains("late")).unwrap();
    assert_eq!(late.measurement.as_ref().unwrap().value, 1500.0);
}

#[test]
fn joint_limit_violation_in_sampled_clip_detected() {
    let state = biped_state();
    // forearm_left limit: [-0.2, 2.4] rad (C10). Key at 3.0 exceeds it.
    let clip = rotation_clip(
        "elbow_break",
        "forearm_left",
        &[(0.0, 0.0), (1000.0, 3.0)],
        LoopMode::Once,
    );
    let report = diagnose_clip_in_state(&state, clip);
    let found = categories(&report, DoctorCategory::JointLimitViolation);
    assert!(!found.is_empty(), "findings: {:?}", report.measured);
    let value = found[0].measurement.as_ref().unwrap().value;
    assert!(
        value > 0.5,
        "excess beyond limit should be ~0.6+, got {value}"
    );
}

fn root_translation_clip(state: &RigStudioState, name: &str, to: (f32, f32)) -> BoneClip {
    let root_bone = state
        .skeleton
        .bones
        .iter()
        .find(|b| b.parent.is_none())
        .expect("template root bone");
    let root = root_bone.id.clone();
    let rest = root_bone.rest.translation;
    let mut clip = BoneClip::new(name, 1000.0);
    clip.tracks = vec![BoneTrack {
        bone: root,
        rotation: Vec::new(),
        translation: vec![
            TranslationKey {
                time_ms: 0.0,
                translation: RigPoint::new(rest.x, rest.y),
                easing: Easing::Linear,
            },
            TranslationKey {
                time_ms: 1000.0,
                translation: RigPoint::new(rest.x + to.0, rest.y + to.1),
                easing: Easing::Linear,
            },
        ],
        scale: Vec::new(),
    }];
    clip
}

#[test]
fn sliding_foot_detected_with_speed() {
    let state = biped_state();
    // Root drags 60 units in 1 s with legs rigid: planted feet move
    // at ~60 units/s in world space while in support.
    let clip = root_translation_clip(&state, "drag_walk", (60.0, 0.0));
    let report = diagnose_clip_in_state(&state, clip);
    let found = categories(&report, DoctorCategory::ContactSliding);
    assert!(!found.is_empty(), "findings: {:?}", report.measured);
    let speed = found[0].measurement.as_ref().unwrap().value;
    assert!(
        speed > 50.0,
        "measured drag speed should be ~60, got {speed}"
    );
    assert_eq!(found[0].measurement.as_ref().unwrap().threshold, Some(2.0));
}

#[test]
fn penetrating_foot_detected_with_depth() {
    let state = biped_state();
    // Root sinks 30 units: both feet end 30 units below terrain.
    let clip = root_translation_clip(&state, "sink", (0.0, -30.0));
    let report = diagnose_clip_in_state(&state, clip);
    let found = categories(&report, DoctorCategory::ContactPenetration);
    assert!(!found.is_empty(), "findings: {:?}", report.measured);
    let depth = found[0].measurement.as_ref().unwrap().value;
    assert!(
        depth < -25.0,
        "measured penetration should be ~-30, got {depth}"
    );
}

#[test]
fn denormalized_weights_and_duplicate_draw_orders_detected() {
    let mut state = biped_state();
    let bone = state.skeleton.bones[0].id.clone();
    def_mut(&mut state).skinned_mesh.as_mut().unwrap().weights[0] = VertexWeights {
        influences: vec![BoneWeight::new(bone, 1.6)],
    };
    let first_order = state.slot_rig.slots[0].draw_order;
    def_mut(&mut state).slot_rig.slots[1].draw_order = first_order;
    let report = diagnose_document(&doc_with_rig(state));
    let weights = categories(&report, DoctorCategory::SkinWeights);
    assert_eq!(weights.len(), 1, "findings: {:?}", report.measured);
    assert!((weights[0].measurement.as_ref().unwrap().value - 1.6).abs() < 1e-6);
    let orders = categories(&report, DoctorCategory::DrawOrder);
    assert_eq!(orders.len(), 1, "findings: {:?}", report.measured);
}

#[test]
fn judgment_findings_are_separated_and_never_block() {
    // Only Judgment material: a badly-named generic bone with no
    // joint limit, inside an otherwise clean measured document.
    let mut state = biped_state();
    let child = state
        .skeleton
        .bones
        .iter()
        .position(|b| b.parent.is_some())
        .expect("non-root bone");
    let child_id = state.skeleton.bones[child].id.clone();
    let def = def_mut(&mut state);
    def.skeleton.bones[child].name = "Bad Name!".to_string();
    def.skeleton.bones[child].role = editor_model::rig::BoneRoleKind::Generic;
    def.skeleton.bones[child].side = editor_model::rig::Side::Center;
    def.joint_limits.remove(&child_id);
    let report = diagnose_document(&doc_with_rig(state));
    assert!(
        report.is_clean_measured(),
        "Judgment-only document must stay Measured-clean: {:?}",
        report.measured
    );
    assert!(
        report.judgment.iter().any(
            |f| f.category == DoctorCategory::NamingStyle && f.artifact.id == child_id.as_str()
        ),
        "judgment: {:?}",
        report.judgment
    );
    assert!(
        report
            .judgment
            .iter()
            .any(|f| f.category == DoctorCategory::JointLimitMissing
                && f.artifact.id == child_id.as_str()),
        "judgment: {:?}",
        report.judgment
    );
    assert!(
        report
            .judgment
            .iter()
            .all(|f| f.severity == editor_application::FindingSeverity::Advisory)
    );
}

#[test]
fn report_is_deterministic_for_same_input() {
    let mut state = biped_state();
    let bone = state.skeleton.bones[0].id.clone();
    def_mut(&mut state).skinned_mesh.as_mut().unwrap().weights[0] = VertexWeights {
        influences: vec![BoneWeight::new(bone.clone(), 0.4)],
    };
    let doc = doc_with_rig(state);
    let a = diagnose_document(&doc);
    let b = diagnose_document(&doc);
    assert_eq!(a, b);
    assert_eq!(
        serde_json::to_string(&a).unwrap(),
        serde_json::to_string(&b).unwrap()
    );
}

// ─────────────────────────────────────────────────────────────────────
// Corrections: unauthorized = read-only; authorized = applied,
// undoable, revalidated, focal tests listed
// ─────────────────────────────────────────────────────────────────────

#[test]
fn weights_correction_unauthorized_mutates_nothing() {
    let mut state = biped_state();
    let bone = state.skeleton.bones[0].id.clone();
    def_mut(&mut state).skinned_mesh.as_mut().unwrap().weights[0] = VertexWeights {
        influences: vec![BoneWeight::new(bone, 1.6)],
    };
    let mut doc = doc_with_rig(state);
    let before = doc.clone();
    let report = diagnose_document(&doc);
    let outcome = apply_corrections(&mut doc, &report, None, &DoctorConfig::default())
        .expect("unauthorized run is a no-op, not an error");
    assert!(!outcome.authorized);
    assert!(outcome.applied.is_empty());
    assert_eq!(outcome.proposed, vec![CorrectionKind::RenormalizeWeights]);
    assert_eq!(doc, before, "unauthorized diagnosis must not mutate");
}

#[test]
fn weights_correction_authorized_renormalizes_and_revalidates_clean() {
    let mut state = biped_state();
    let bone = state.skeleton.bones[0].id.clone();
    def_mut(&mut state).skinned_mesh.as_mut().unwrap().weights[0] = VertexWeights {
        influences: vec![BoneWeight::new(bone, 1.6)],
    };
    let mut doc = doc_with_rig(state);
    let original = doc.clone();
    let report = diagnose_document(&doc);
    let auth = CorrectionAuthorization::of([CorrectionKind::RenormalizeWeights]);
    let outcome = apply_corrections(&mut doc, &report, Some(&auth), &DoctorConfig::default())
        .expect("authorized correction");
    assert!(outcome.authorized);
    assert_eq!(outcome.applied.len(), 1);
    assert_eq!(outcome.applied[0].kind, CorrectionKind::RenormalizeWeights);
    assert!(!outcome.affected_tests.is_empty());
    assert!(!outcome.executed_checks.is_empty());
    let revalidation = outcome.revalidation.expect("re-diagnosis ran");
    assert!(
        categories(&revalidation, DoctorCategory::SkinWeights).is_empty(),
        "revalidation: {:?}",
        revalidation.measured
    );
    // Undo: inverses in reverse restore the original document.
    for inverse in outcome.inverses.iter().rev() {
        apply_doctor_command(&mut doc, inverse).expect("undo applies");
    }
    assert_eq!(doc, original);
}

#[test]
fn collider_rebake_correction_authorized_revalidates_clean() {
    let mut collider = circle_collider("col_fix", 5.0);
    collider.source = ColliderSource::Circle {
        center: Vec2::new(0.0, 0.0),
        radius: 9.0,
        segments: 12,
    };
    let mut doc = doc_with_colliders(vec![collider]);
    let report = diagnose_document(&doc);
    assert_eq!(categories(&report, DoctorCategory::GeometryStale).len(), 1);
    // Unauthorized first: nothing changes.
    let before = doc.clone();
    let denied =
        apply_corrections(&mut doc, &report, None, &DoctorConfig::default()).expect("unauthorized");
    assert!(denied.applied.is_empty());
    assert_eq!(doc, before);
    // Authorized: rebake applies and revalidates clean.
    let auth = CorrectionAuthorization::of([CorrectionKind::RebakeColliders]);
    let outcome = apply_corrections(&mut doc, &report, Some(&auth), &DoctorConfig::default())
        .expect("authorized rebake");
    assert_eq!(outcome.applied.len(), 1);
    assert!(
        outcome
            .affected_tests
            .iter()
            .any(|t| t.contains("physics_authoring"))
    );
    let revalidation = outcome.revalidation.expect("re-diagnosis ran");
    assert!(
        revalidation.measured.is_empty(),
        "rebaked document must revalidate clean: {:?}",
        revalidation.measured
    );
    for inverse in outcome.inverses.iter().rev() {
        apply_doctor_command(&mut doc, inverse).expect("undo applies");
    }
    assert_eq!(doc, before);
}

#[test]
fn draw_order_correction_authorized_renumbers_and_revalidates_clean() {
    let mut state = biped_state();
    let first_order = state.slot_rig.slots[0].draw_order;
    def_mut(&mut state).slot_rig.slots[1].draw_order = first_order;
    let mut doc = doc_with_rig(state.clone());
    let report = diagnose_document(&doc);
    assert_eq!(categories(&report, DoctorCategory::DrawOrder).len(), 1);
    let auth = CorrectionAuthorization::of([CorrectionKind::RenumberDrawOrders]);
    let outcome = apply_corrections(&mut doc, &report, Some(&auth), &DoctorConfig::default())
        .expect("authorized renumber");
    assert_eq!(outcome.applied.len(), 1);
    let revalidation = outcome.revalidation.expect("re-diagnosis ran");
    assert!(
        categories(&revalidation, DoctorCategory::DrawOrder).is_empty(),
        "revalidation: {:?}",
        revalidation.measured
    );
    // Orders are now unique 0..n.
    let fixed = doc.rig_studio().expect("rig present");
    let mut orders: Vec<i32> = fixed.slot_rig.slots.iter().map(|s| s.draw_order).collect();
    orders.sort_unstable();
    assert_eq!(orders, (0..orders.len() as i32).collect::<Vec<_>>());
}

// ─────────────────────────────────────────────────────────────────────
// Impact analysis on an exact fixture graph
// ─────────────────────────────────────────────────────────────────────

fn impact_fixture() -> DoctorSnapshot {
    let mut registry = RecipeRegistry::new();
    registry.set_source(editor_model::ids::AssetId::new("in1"), vec![1, 2, 3]);
    registry
        .register_recipe(RecipeDefinition {
            id: RecipeId::new("recipe1"),
            kind: "test.kind".to_string(),
            algorithm_version: 1,
            params: serde_json::Value::Null,
        })
        .expect("recipe");
    registry
        .register_derivative(DerivativeBinding {
            id: editor_model::recipes::DerivativeId::new("deriv1"),
            recipe_id: RecipeId::new("recipe1"),
            input_asset_ids: vec![editor_model::ids::AssetId::new("in1")],
            params: serde_json::Value::Null,
        })
        .expect("derivative");
    // Minimal rig: hips -> hand, one slot on hand, one skin entry,
    // one clip tracking hand.
    let hips = sid("hips");
    let hand = sid("hand");
    let skeleton = editor_model::rig::Skeleton {
        format_version: editor_model::rig::SKELETON_FORMAT_VERSION,
        name: "fixture_rig".to_string(),
        bones: vec![
            editor_model::rig::Bone::root(
                hips.clone(),
                "hips",
                editor_model::rig::BoneLocalTransform::default(),
            ),
            editor_model::rig::Bone::new(
                hand.clone(),
                "hand",
                Some(hips.clone()),
                editor_model::rig::BoneLocalTransform::default(),
            ),
        ],
    };
    let slot = editor_model::slots::Slot::new(
        sid("tool"),
        "tool",
        hand.clone(),
        0,
        editor_model::document::Color::new(1.0, 1.0, 1.0, 1.0),
    );
    let attachment = editor_model::slots::Attachment {
        id: sid("tool_piece"),
        name: "tool_piece".to_string(),
        kind: editor_model::slots::AttachmentKind::Point {
            position: Vec2::new(0.0, 0.0),
        },
        placement: editor_model::composition::RigAttachment::default(),
    };
    let mut skin = editor_model::slots::Skin::new(sid("default"), "default");
    skin.entries.insert(
        sid("tool"),
        editor_model::slots::SkinEntry::showing(sid("tool_piece")),
    );
    let slot_rig = editor_model::slots::SlotRig {
        format_version: editor_model::slots::SLOT_SKIN_FORMAT_VERSION,
        name: "fixture_slots".to_string(),
        slots: vec![slot],
        attachments: vec![attachment],
        skins: vec![skin],
    };
    let clip = rotation_clip("wave", "hand", &[(0.0, 0.0)], LoopMode::Once);
    let rig = RigStudioState {
        format_version: editor_model::rig_studio::RIG_STUDIO_FORMAT_VERSION,
        skeleton,
        slot_rig,
        active_skin: sid("default"),
        pose: editor_model::rig::Pose::new("studio_pose"),
        ik_goals: Vec::new(),
        joint_limits: BTreeMap::new(),
        skinned_mesh: None,
        clips: vec![clip],
        active_clip: None,
        definitions: Vec::new(),
        instances: Vec::new(),
        selected_instance: None,
    };
    let mut doc = SceneDocument::default();
    doc.set_rig_studio(Some(rig));
    DoctorSnapshot {
        document: Some(doc),
        recipes: Some(registry),
        candidates: vec![candidate_record(
            "cand1",
            "CC0-1.0",
            true,
            ProviderClass::Procedural,
        )],
        atlas_plan: None,
        texture_sets: Vec::new(),
    }
}

#[test]
fn impact_lists_exact_transitive_dependents() {
    let snapshot = impact_fixture();
    let bone = ArtifactRef::new(ArtifactKind::Bone, "hand");
    let impact = impact_of(&snapshot, &bone);
    assert_eq!(
        impact.dependents,
        vec![
            ArtifactRef::new(ArtifactKind::Slot, "tool"),
            ArtifactRef::new(ArtifactKind::Skin, "default"),
            ArtifactRef::new(ArtifactKind::Clip, "wave"),
        ],
        "bone impact must be exactly slot (direct), skin (transitive via slot), clip (direct), in ArtifactKind sort order"
    );
    let recipe = ArtifactRef::new(ArtifactKind::Recipe, "recipe1");
    let impact = impact_of(&snapshot, &recipe);
    assert_eq!(
        impact.dependents,
        vec![ArtifactRef::new(ArtifactKind::Derivative, "deriv1")]
    );
    let input = ArtifactRef::new(ArtifactKind::AssetInput, "in1");
    let impact = impact_of(&snapshot, &input);
    assert_eq!(
        impact.dependents,
        vec![ArtifactRef::new(ArtifactKind::Derivative, "deriv1")]
    );
    let candidate = ArtifactRef::new(ArtifactKind::Candidate, "cand1");
    let impact = impact_of(&snapshot, &candidate);
    assert_eq!(
        impact.dependents,
        vec![ArtifactRef::new(ArtifactKind::Derivative, "deriv1")]
    );
    let skeleton = ArtifactRef::new(ArtifactKind::Skeleton, "fixture_rig");
    let impact = impact_of(&snapshot, &skeleton);
    assert_eq!(
        impact.dependents,
        vec![
            ArtifactRef::new(ArtifactKind::Slot, "tool"),
            ArtifactRef::new(ArtifactKind::Skin, "default"),
            ArtifactRef::new(ArtifactKind::Clip, "wave"),
        ]
    );
}

// ─────────────────────────────────────────────────────────────────────
// CLI batch surface over temp files
// ─────────────────────────────────────────────────────────────────────

fn write_json(path: &Path, value: &serde_json::Value) {
    std::fs::write(path, serde_json::to_string_pretty(value).unwrap()).unwrap();
}

#[test]
fn cli_check_reports_dirty_then_clean_documents() {
    let dir = TempDir::new("cli-check");
    let dirty = dir.path().join("dirty.json");
    let mut doc = SceneDocument::default();
    doc.entities = vec![Entity {
        id: sid("hero"),
        local_id: LocalId::new("hero"),
        name: "Hero".to_string(),
        parent: Some(sid("ghost")),
        components: Vec::new(),
        extension_data: BTreeMap::new(),
    }];
    write_json(&dirty, &serde_json::to_value(&doc).unwrap());
    let result = doctor_execute(vec![
        "check".to_string(),
        "--document".to_string(),
        dirty.to_string_lossy().into_owned(),
    ]);
    assert_eq!(result.exit_code, 1, "stderr: {}", result.stderr);
    let payload: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(payload["measured_count"], 1);
    assert_eq!(
        payload["report"]["measured"][0]["category"],
        "dangling_reference"
    );

    let clean = dir.path().join("clean.json");
    write_json(
        &clean,
        &serde_json::to_value(&SceneDocument::default()).unwrap(),
    );
    let result = doctor_execute(vec![
        "check".to_string(),
        "--document".to_string(),
        clean.to_string_lossy().into_owned(),
    ]);
    assert_eq!(
        result.exit_code, 0,
        "stdout: {} stderr: {}",
        result.stdout, result.stderr
    );
}

#[test]
fn cli_correct_requires_authorization_and_revalidates() {
    let dir = TempDir::new("cli-correct");
    let mut state = biped_state();
    let bone = state.skeleton.bones[0].id.clone();
    def_mut(&mut state).skinned_mesh.as_mut().unwrap().weights[0] = VertexWeights {
        influences: vec![BoneWeight::new(bone, 1.6)],
    };
    let input = dir.path().join("in.json");
    write_json(&input, &serde_json::to_value(&doc_with_rig(state)).unwrap());
    // Without --authorize: output identical, nothing applied.
    let out_denied = dir.path().join("denied.json");
    let result = doctor_execute(vec![
        "correct".to_string(),
        "--document".to_string(),
        input.to_string_lossy().into_owned(),
        "--out".to_string(),
        out_denied.to_string_lossy().into_owned(),
    ]);
    assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
    let payload: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(payload["applied"], 0);
    assert_eq!(payload["authorized"], false);
    let denied_doc: SceneDocument =
        serde_json::from_str(&std::fs::read_to_string(&out_denied).unwrap()).unwrap();
    let input_doc: SceneDocument =
        serde_json::from_str(&std::fs::read_to_string(&input).unwrap()).unwrap();
    assert_eq!(denied_doc, input_doc);
    // With --authorize: applied and the output document checks clean.
    let out_ok = dir.path().join("ok.json");
    let result = doctor_execute(vec![
        "correct".to_string(),
        "--document".to_string(),
        input.to_string_lossy().into_owned(),
        "--authorize".to_string(),
        "renormalize_weights".to_string(),
        "--out".to_string(),
        out_ok.to_string_lossy().into_owned(),
    ]);
    assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
    let payload: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(payload["applied"], 1);
    assert_eq!(payload["revalidation_measured_count"], 0);
    let check = doctor_execute(vec![
        "check".to_string(),
        "--document".to_string(),
        out_ok.to_string_lossy().into_owned(),
    ]);
    assert_eq!(
        check.exit_code, 0,
        "corrected doc must check clean: {}",
        check.stdout
    );
}

#[test]
fn cli_impact_lists_dependents() {
    let dir = TempDir::new("cli-impact");
    let snapshot = impact_fixture();
    let doc_path = dir.path().join("doc.json");
    write_json(
        &doc_path,
        &serde_json::to_value(snapshot.document.as_ref().unwrap()).unwrap(),
    );
    let result = doctor_execute(vec![
        "impact".to_string(),
        "--document".to_string(),
        doc_path.to_string_lossy().into_owned(),
        "--kind".to_string(),
        "bone".to_string(),
        "--id".to_string(),
        "hand".to_string(),
    ]);
    assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
    let payload: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(
        payload["dependents"],
        serde_json::json!(["slot:tool", "skin:default", "clip:wave"])
    );
}

// ─────────────────────────────────────────────────────────────────────
// TASK-242: typed method + cross-references, structural
// Measured/Judgment separation, selective queries (SDK + CLI)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn task242_seeded_rig_weights_and_reference_defects_detected_typed() {
    let mut state = biped_state();
    // Rig defect: a bone parented to a bone that does not exist.
    let child = state
        .skeleton
        .bones
        .iter()
        .position(|b| b.parent.is_some())
        .expect("non-root bone");
    def_mut(&mut state).skeleton.bones[child].parent = Some(sid("ghost_parent"));
    // Weights defect: influence naming an unknown bone, sum != 1.
    def_mut(&mut state).skinned_mesh.as_mut().unwrap().weights[0] = VertexWeights {
        influences: vec![BoneWeight::new(sid("ghost_bone"), 0.4)],
    };
    // Reference defects: clip track and slot naming the same
    // unknown bone.
    inst_mut(&mut state).clips.push(rotation_clip(
        "ghost_clip",
        "ghost_bone",
        &[(0.0, 0.0), (1000.0, 0.1)],
        LoopMode::Once,
    ));
    def_mut(&mut state).slot_rig.slots[0].bone = sid("ghost_bone");

    let report = diagnose_document(&doc_with_rig(state));

    let skeleton = categories(&report, DoctorCategory::SkeletonInvalid);
    assert_eq!(skeleton.len(), 1, "findings: {:?}", report.measured);
    assert_eq!(skeleton[0].method, DoctorMethod::DomainValidate);
    assert_eq!(skeleton[0].artifact.kind, ArtifactKind::Skeleton);
    assert_eq!(skeleton[0].severity, FindingSeverity::Error);
    assert!(
        skeleton[0].evidence.contains("ghost_parent")
            || skeleton[0].evidence.contains("UnknownParent")
            || skeleton[0].evidence.contains("unknown")
            || skeleton[0].evidence.contains("Skeleton::validate"),
        "evidence must name the validator cause: {}",
        skeleton[0].evidence
    );

    let dangling = categories(&report, DoctorCategory::DanglingReference);
    assert!(
        dangling
            .iter()
            .any(|f| f.related == vec![ArtifactRef::new(ArtifactKind::Bone, "ghost_bone")]),
        "dangling findings must cross-reference the missing bone: {:?}",
        report.measured
    );
    assert!(
        dangling
            .iter()
            .all(|f| f.method == DoctorMethod::ReferenceScan)
    );

    let weights = categories(&report, DoctorCategory::SkinWeights);
    assert_eq!(weights.len(), 1, "findings: {:?}", report.measured);
    assert_eq!(weights[0].method, DoctorMethod::DomainValidate);
    assert_eq!(
        weights[0].related,
        vec![ArtifactRef::new(ArtifactKind::Bone, "ghost_bone")]
    );
    assert!(
        report
            .measured
            .iter()
            .all(|f| f.severity == FindingSeverity::Error && f.class == FindingClass::Measured)
    );
}

#[test]
fn task242_judgment_never_presented_as_guarantee() {
    // Artistic-only defects: bad bone name, no joint limit.
    let mut state = biped_state();
    let child = state
        .skeleton
        .bones
        .iter()
        .position(|b| b.parent.is_some())
        .expect("non-root bone");
    let child_id = state.skeleton.bones[child].id.clone();
    let def = def_mut(&mut state);
    def.skeleton.bones[child].name = "Bad Name!".to_string();
    def.skeleton.bones[child].role = editor_model::rig::BoneRoleKind::Generic;
    def.skeleton.bones[child].side = editor_model::rig::Side::Center;
    def.joint_limits.remove(&child_id);
    let report = diagnose_document(&doc_with_rig(state));

    assert!(
        report.is_clean_measured(),
        "measured: {:?}",
        report.measured
    );
    assert!(!report.judgment.is_empty());
    assert!(
        report
            .judgment
            .iter()
            .all(|f| f.severity == FindingSeverity::Advisory && f.class == FindingClass::Judgment)
    );

    // A Measured-class query over a judgment-only document is
    // empty in BOTH sections: advisories are not guarantees.
    let measured_only = report.query(&DoctorQuery {
        class: Some(FindingClass::Measured),
        ..DoctorQuery::default()
    });
    assert!(measured_only.measured.is_empty());
    assert!(measured_only.judgment.is_empty());

    // Structural separation: even handing the judgment findings
    // to the measured input vec cannot promote them.
    let rerouted = DoctorReport::new(report.judgment.clone(), Vec::new());
    assert!(rerouted.measured.is_empty());
    assert_eq!(rerouted.judgment.len(), report.judgment.len());

    // Serde round-trip preserves method + related + sections.
    let text = serde_json::to_string(&report).unwrap();
    let back: DoctorReport = serde_json::from_str(&text).unwrap();
    assert_eq!(back, report);
}

#[test]
fn task242_selective_query_filters_and_intersects() {
    let mut state = biped_state();
    let bone = state.skeleton.bones[0].id.clone();
    def_mut(&mut state).skinned_mesh.as_mut().unwrap().weights[0] = VertexWeights {
        influences: vec![BoneWeight::new(bone, 1.6)],
    };
    let first_slot = state.slot_rig.slots[0].id.clone();
    let first_order = state.slot_rig.slots[0].draw_order;
    def_mut(&mut state).slot_rig.slots[1].draw_order = first_order;
    let report = diagnose_document(&doc_with_rig(state));

    // Identity query.
    assert_eq!(report.query(&DoctorQuery::default()), report);

    // By category.
    let by_category = report.query(&DoctorQuery {
        categories: Some([DoctorCategory::SkinWeights].into_iter().collect()),
        ..DoctorQuery::default()
    });
    assert_eq!(by_category.measured.len(), 1);
    assert_eq!(
        by_category.measured[0].category,
        DoctorCategory::SkinWeights
    );

    // By exact primary artifact.
    let artifact = by_category.measured[0].artifact.clone();
    let by_artifact = report.query(&DoctorQuery {
        artifact: Some(artifact),
        ..DoctorQuery::default()
    });
    assert_eq!(by_artifact.measured, by_category.measured);

    // By method seam.
    let by_method = report.query(&DoctorQuery {
        method: Some(DoctorMethod::DomainValidate),
        ..DoctorQuery::default()
    });
    assert!(
        by_method
            .measured
            .iter()
            .all(|f| f.method == DoctorMethod::DomainValidate)
    );
    assert!(
        by_method
            .measured
            .iter()
            .any(|f| f.category == DoctorCategory::SkinWeights)
    );

    // By cross-reference: the draw-order finding names the first
    // slot as related.
    let by_related = report.query(&DoctorQuery {
        related_to: Some(ArtifactRef::new(ArtifactKind::Slot, first_slot.as_str())),
        ..DoctorQuery::default()
    });
    assert!(
        by_related
            .measured
            .iter()
            .any(|f| f.category == DoctorCategory::DrawOrder),
        "related_to must surface the draw-order finding: {:?}",
        by_related.measured
    );

    // Intersection of disjoint filters is empty (not an error).
    let disjoint = report.query(&DoctorQuery {
        categories: Some([DoctorCategory::Pivot].into_iter().collect()),
        artifact_kind: Some(ArtifactKind::SkinnedMesh),
        ..DoctorQuery::default()
    });
    assert!(disjoint.measured.is_empty() && disjoint.judgment.is_empty());
}

#[test]
fn task242_cli_check_selective_filters_and_exit_codes() {
    let dir = TempDir::new("cli-selective");
    let mut state = biped_state();
    let bone = state.skeleton.bones[0].id.clone();
    def_mut(&mut state).skinned_mesh.as_mut().unwrap().weights[0] = VertexWeights {
        influences: vec![BoneWeight::new(bone, 1.6)],
    };
    let doc_path = dir.path().join("dirty.json");
    write_json(
        &doc_path,
        &serde_json::to_value(&doc_with_rig(state)).unwrap(),
    );
    let run = |extra: &[&str]| {
        let mut args = vec![
            "check".to_string(),
            "--document".to_string(),
            doc_path.to_string_lossy().into_owned(),
        ];
        args.extend(extra.iter().map(|s| s.to_string()));
        doctor_execute(args)
    };

    // Filter matching nothing: exit 0, filtered=true, count 0.
    let absent = run(&["--category", "pivot"]);
    assert_eq!(absent.exit_code, 0, "stderr: {}", absent.stderr);
    let payload: serde_json::Value = serde_json::from_str(&absent.stdout).unwrap();
    assert_eq!(payload["filtered"], true);
    assert_eq!(payload["measured_count"], 0);

    // Filter matching the seeded defect: exit 1.
    let present = run(&["--category", "skin_weights"]);
    assert_eq!(present.exit_code, 1, "stderr: {}", present.stderr);
    let payload: serde_json::Value = serde_json::from_str(&present.stdout).unwrap();
    assert_eq!(payload["measured_count"], 1);
    assert_eq!(
        payload["report"]["measured"][0]["method"],
        "domain_validate"
    );

    // Judgment-only selection never fails the check.
    let judgment = run(&["--class", "judgment"]);
    assert_eq!(judgment.exit_code, 0, "stderr: {}", judgment.stderr);

    // Unknown filter tokens are usage errors, never silent.
    let bogus = run(&["--category", "bogus_cat"]);
    assert_eq!(bogus.exit_code, 2, "stdout: {}", bogus.stdout);
    let lone_id = run(&["--id", "hero"]);
    assert_eq!(lone_id.exit_code, 2, "stdout: {}", lone_id.stdout);
}
