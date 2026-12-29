//! TASK-251 (PG05) acceptance tests: remix as independent copy
//! vs linked variant over the existing registries (scene asset
//! catalog, rig definition/instance registries, C02 recipe
//! registry with TASK-240 facets/overrides), anchored in the
//! character blueprint generator state.
//!
//! Run: `bld rust cargo test -p editor-model --test remix`

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use editor_model::atlas::{
    register_atlas_derivative_chain, update_atlas_sources, AtlasRecipeExecutor, AtlasSource,
    ClipGeometryExecutor, PackOptions, RigGeometryExecutor, CLIP_DERIVATIVE_ID, RIG_DERIVATIVE_ID,
    RIG_GEOMETRY_RECIPE_ID,
};
use editor_model::character_blueprint::{
    generate_character_blueprint, CharacterBlueprintParams, ACCESSORY_RASTER_ATTACHMENT_ID,
    ACCESSORY_SLOT_ID, BLUEPRINT_SKIN_B_ID,
};
use editor_model::composition::{Pivot, Size};
use editor_model::document::Vec2;
use editor_model::ids::SceneAssetLocalId;
use editor_model::ids::{AssetId, StableId};
use editor_model::principal::Principal;
use editor_model::recipes::{
    DerivativeId, OverrideCompatibility, RecipeContext, RecipeExecutor, RecipeRegistry,
};
use editor_model::remix::{
    assess_remix_impact, declared_license_of, remix_character, remix_provenance_of,
    remix_scene_asset, resolve_remix_override_conflict, set_declared_license,
    AppearanceSubstitution, CharacterRemixSpec, OverrideResolution, RemixError, RemixKind,
    SceneRemixSpec,
};
use editor_model::rig::evaluate_fk;
use editor_model::rig_studio::RigStudioState;
use editor_model::scene_asset::{
    AssetReference, LevelLayer, SceneAssetDocument, SceneAssetEntity, SceneAssetMetadata,
    SceneAssetRole, SceneInstanceLayer, SceneInstanceLayerKind,
};
use editor_model::scene_asset_catalog::{SceneAssetCatalog, SceneAssetCatalogEntry};
use editor_model::scene_instance::{ComponentOverride, ComponentOverrideStatus, SceneInstance};
use editor_model::schema::ComponentTypeId;
use editor_model::time::Timestamp;

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

/// A generated biped blueprint state (the TASK-241 anchor),
/// normalized to v2 registries with one selected instance.
fn blueprint_state(seed: u64) -> RigStudioState {
    generate_character_blueprint(&CharacterBlueprintParams::biped(seed))
        .unwrap()
        .state
}

fn selected(state: &RigStudioState) -> (StableId, StableId) {
    let inst = state.selected_instance.clone().expect("selected instance");
    let def = state.instance(&inst).unwrap().definition_id.clone();
    (def, inst)
}

/// FK world affines of one instance under its own pose.
fn instance_fk(
    state: &RigStudioState,
    instance_id: &StableId,
) -> BTreeMap<StableId, editor_model::geometry::Affine2D> {
    let (def, inst) = state.resolve_instance(instance_id).unwrap();
    evaluate_fk(&def.skeleton, Some(&inst.pose)).unwrap()
}

/// Rest FK of one instance's definition.
fn rest_fk(
    state: &RigStudioState,
    instance_id: &StableId,
) -> BTreeMap<StableId, editor_model::geometry::Affine2D> {
    let (def, _) = state.resolve_instance(instance_id).unwrap();
    evaluate_fk(&def.skeleton, None).unwrap()
}

fn character_spec(kind: RemixKind) -> CharacterRemixSpec {
    CharacterRemixSpec {
        source_instance: StableId::new("unset"),
        new_instance_id: sid("hero_remix"),
        new_definition_id: None,
        kind,
        skin: None,
        appearance: None,
        license: Some("CC-BY-4.0".to_string()),
        author: Principal::User,
        at: Timestamp(5_000),
        reason: "remix test".to_string(),
    }
}

/// AC: a linked character variant shares the one definition,
/// shows a different skin (compatible appearance change), keeps
/// FK byte-identical, and preserves provenance + license —
/// without registering any second definition.
#[test]
fn linked_character_variant_shares_definition_fk_and_license() {
    let mut state = blueprint_state(42);
    let (def_id, source_id) = selected(&state);
    let source_before = state.instance(&source_id).unwrap().clone();
    let fk_before = instance_fk(&state, &source_id);
    let rest_before = rest_fk(&state, &source_id);
    let bones_before: Vec<_> = state
        .definition(&def_id)
        .unwrap()
        .skeleton
        .bones
        .iter()
        .map(|b| b.id.clone())
        .collect();

    let mut spec = character_spec(RemixKind::LinkedVariant);
    spec.source_instance = source_id.clone();
    spec.skin = Some(sid(BLUEPRINT_SKIN_B_ID));
    let outcome = remix_character(&mut state, &spec).unwrap();

    assert!(outcome.definition_shared);
    assert_eq!(outcome.definition_id, def_id);
    assert_eq!(outcome.kind, RemixKind::LinkedVariant);
    assert_eq!(outcome.provenance.license.as_deref(), Some("CC-BY-4.0"));
    assert_eq!(outcome.provenance.kind, RemixKind::LinkedVariant);
    assert_eq!(state.definitions.len(), 1, "no skeleton copy registered");

    let remix = state.instance(&sid("hero_remix")).unwrap();
    assert_eq!(remix.definition_id, def_id, "same definition, FK intact");
    assert_eq!(remix.active_skin, sid(BLUEPRINT_SKIN_B_ID));
    assert_eq!(
        remix.pose, source_before.pose,
        "per-instance state carried over"
    );
    assert_eq!(remix.clips, source_before.clips, "clips carried over");
    let stamped = remix.remix_provenance.clone().expect("provenance stamped");
    assert_eq!(stamped, outcome.provenance);
    assert_eq!(stamped.license.as_deref(), Some("CC-BY-4.0"));

    assert_eq!(
        instance_fk(&state, &sid("hero_remix")),
        fk_before,
        "instance FK unchanged"
    );
    assert_eq!(
        rest_fk(&state, &sid("hero_remix")),
        rest_before,
        "rest FK unchanged"
    );
    assert_eq!(
        state
            .definition(&def_id)
            .unwrap()
            .skeleton
            .bones
            .iter()
            .map(|b| b.id.clone())
            .collect::<Vec<_>>(),
        bones_before,
        "bone ids untouched"
    );
    // Source instance itself untouched by the remix.
    assert_eq!(state.instance(&source_id).unwrap(), &source_before);
    state.validate().unwrap();
}

/// AC: a compatible appearance substitution on the remix never
/// rebuilds the rig — same definition, same skeleton, same FK.
#[test]
fn appearance_substitution_on_remix_keeps_rig_and_fk() {
    let mut state = blueprint_state(7);
    let (def_id, source_id) = selected(&state);
    let rest_before = rest_fk(&state, &source_id);
    let skeleton_before = state.definition(&def_id).unwrap().skeleton.clone();

    let mut spec = character_spec(RemixKind::IndependentCopy);
    spec.source_instance = source_id.clone();
    spec.new_definition_id = Some(sid("hero_remix_definition"));
    spec.appearance = Some(AppearanceSubstitution {
        slot: sid(ACCESSORY_SLOT_ID),
        attachment: Some(sid(ACCESSORY_RASTER_ATTACHMENT_ID)),
    });
    let outcome = remix_character(&mut state, &spec).unwrap();

    assert!(!outcome.definition_shared);
    assert_eq!(outcome.definition_id, sid("hero_remix_definition"));
    assert_eq!(state.definitions.len(), 2);
    // The copy's skeleton is the source skeleton verbatim (only
    // the definition id changed): FK starts intact.
    assert_eq!(
        state
            .definition(&sid("hero_remix_definition"))
            .unwrap()
            .skeleton,
        skeleton_before
    );
    assert_eq!(rest_fk(&state, &sid("hero_remix")), rest_before);
    // Substitution landed on the copy's active skin.
    let (def, inst) = state.resolve_instance(&sid("hero_remix")).unwrap();
    let entry = def
        .slot_rig
        .skin(&inst.active_skin)
        .unwrap()
        .entry(&sid(ACCESSORY_SLOT_ID))
        .expect("accessory entry");
    assert_eq!(entry.attachment, Some(sid(ACCESSORY_RASTER_ATTACHMENT_ID)));
    state.validate().unwrap();
}

/// AC: an independent character copy diverges from the source —
/// edits to the copy's definition (its own skin entry) never
/// reach the source, and the source's pose edits never reach the
/// copy. Provenance + license preserved on the copy.
#[test]
fn independent_character_copy_diverges_and_preserves_license() {
    let mut state = blueprint_state(11);
    let (def_id, source_id) = selected(&state);
    let source_skin = state.instance(&source_id).unwrap().active_skin.clone();

    let mut spec = character_spec(RemixKind::IndependentCopy);
    spec.source_instance = source_id.clone();
    spec.new_definition_id = Some(sid("hero_copy_definition"));
    spec.new_instance_id = sid("hero_copy");
    let outcome = remix_character(&mut state, &spec).unwrap();
    assert_eq!(outcome.provenance.license.as_deref(), Some("CC-BY-4.0"));
    assert_eq!(
        state.instance(&sid("hero_copy")).unwrap().definition_id,
        sid("hero_copy_definition")
    );

    // Mutate the copy's definition skin entry (hide accessory):
    // the source definition/skin must not move.
    let copy_def_before = state.definition(&def_id).unwrap().slot_rig.clone();
    {
        let def = state.definition_mut(&sid("hero_copy_definition")).unwrap();
        let skin = def.slot_rig.skin_mut(&source_skin).unwrap();
        let mut entry = skin
            .entry(&sid(ACCESSORY_SLOT_ID))
            .cloned()
            .unwrap_or_default();
        entry.attachment = None;
        skin.set_entry(sid(ACCESSORY_SLOT_ID), entry);
    }
    assert_eq!(
        state.definition(&def_id).unwrap().slot_rig,
        copy_def_before,
        "source definition untouched by copy edit"
    );

    // Posing the source instance does not move the copy.
    let copy_pose_before = state.instance(&sid("hero_copy")).unwrap().pose.clone();
    let any_bone = state
        .definition(&def_id)
        .unwrap()
        .skeleton
        .bones
        .first()
        .unwrap()
        .id
        .clone();
    state.select_instance(&source_id).unwrap();
    state.set_bone_rotation(&any_bone, 0.25, 0.0).unwrap();
    assert_eq!(
        state.instance(&sid("hero_copy")).unwrap().pose,
        copy_pose_before
    );
    state.validate().unwrap();
}

// ─────────────────────────────────────────────────────────────────────────
// Scene asset fixtures and remixes
// ─────────────────────────────────────────────────────────────────────────

const SOURCE_ASSET_ID: &str = "id_hero_source";
const SOURCE_PATH: &str = "actors/hero";

fn hero_scene_document() -> SceneAssetDocument {
    let mut doc = SceneAssetDocument {
        asset_id: SOURCE_ASSET_ID.to_string(),
        logical_path: SOURCE_PATH.to_string(),
        role: SceneAssetRole::Actor,
        version: 3,
        entities: vec![
            SceneAssetEntity {
                local_id: SceneAssetLocalId::new("root"),
                local_path: "root".to_string(),
                name: "HeroRoot".to_string(),
                components: vec![],
                extension_data: BTreeMap::new(),
            },
            SceneAssetEntity {
                local_id: SceneAssetLocalId::new("door"),
                local_path: "root/door".to_string(),
                name: "Door".to_string(),
                components: vec![],
                extension_data: BTreeMap::new(),
            },
        ],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: SceneAssetMetadata {
            tags: Some("hero, player".to_string()),
            created_at: Some("2026-01-01T00:00:00Z".to_string()),
            updated_at: None,
            notes: None,
        },
        layers: vec![LevelLayer::SceneInstance(SceneInstanceLayer {
            id: editor_model::ids::LayerId::new("layer_props"),
            name: "Props".to_string(),
            kind: SceneInstanceLayerKind::Props,
            order: 0,
            instances: vec![SceneInstance {
                instance_id: sid("placed_tree"),
                asset_ref: AssetReference::new("props/tree"),
                asset_version_seen: 1,
                id_map: BTreeMap::new(),
                instance_components: vec![],
                component_overrides: vec![],
                orphaned_component_overrides: vec![],
            }],
        })],
        extension_data: BTreeMap::new(),
    };
    set_declared_license(&mut doc, Some("CC-BY-4.0"));
    doc
}

fn hero_catalog() -> SceneAssetCatalog {
    let mut catalog = SceneAssetCatalog::new();
    catalog
        .register(SceneAssetCatalogEntry {
            asset_id: SOURCE_ASSET_ID.to_string(),
            logical_path: SOURCE_PATH.to_string(),
            role: SceneAssetRole::Actor,
            current_version: 3,
            tags: vec!["hero".to_string()],
            created_at: 100,
            updated_at: 200,
            preview_resource: None,
        })
        .unwrap();
    catalog
}

fn scene_spec(kind: RemixKind) -> SceneRemixSpec {
    SceneRemixSpec {
        target_id: "id_hero_remix".to_string(),
        new_logical_path: Some("actors/hero_remix".to_string()),
        kind,
        author: Principal::User,
        at: Timestamp(6_000),
        reason: "scene remix".to_string(),
        overrides: vec![],
    }
}

/// AC: an independent scene copy registers in the existing
/// catalog, preserves entities and the asset references it
/// already pointed at, and carries provenance + declared license
/// on the document itself.
#[test]
fn independent_scene_copy_registers_and_preserves_references_and_license() {
    let source = hero_scene_document();
    let mut catalog = hero_catalog();
    assert_eq!(declared_license_of(&source).as_deref(), Some("CC-BY-4.0"));

    let outcome = remix_scene_asset(
        &mut catalog,
        &source,
        &scene_spec(RemixKind::IndependentCopy),
    )
    .unwrap();
    assert_eq!(outcome.kind, RemixKind::IndependentCopy);
    assert_eq!(outcome.provenance.license.as_deref(), Some("CC-BY-4.0"));
    assert_eq!(outcome.provenance.source_asset_id, SOURCE_ASSET_ID);
    assert_eq!(outcome.provenance.source_version, 3);
    assert_eq!(
        outcome.preserved_references,
        vec!["props/tree".to_string()],
        "pre-existing asset references preserved verbatim"
    );

    let document = outcome.document.clone().expect("copy document");
    assert_eq!(document.asset_id, "id_hero_remix");
    assert_eq!(document.logical_path, "actors/hero_remix");
    assert_eq!(document.version, 1);
    assert_eq!(document.entities, source.entities);
    assert_eq!(
        document.layers, source.layers,
        "references untouched by the copy"
    );
    assert_eq!(declared_license_of(&document).as_deref(), Some("CC-BY-4.0"));
    let stamped = remix_provenance_of(&document).expect("provenance on document");
    assert_eq!(stamped, outcome.provenance);

    let entry = catalog
        .get("id_hero_remix")
        .expect("registered in existing catalog");
    assert_eq!(entry.logical_path, "actors/hero_remix");
    assert_eq!(entry.role, SceneAssetRole::Actor);
    assert_eq!(entry.tags, vec!["hero".to_string(), "player".to_string()]);
    assert_eq!(
        catalog.resolve_path("actors/hero_remix"),
        Some("id_hero_remix")
    );
    // Source registration untouched.
    assert_eq!(catalog.get(SOURCE_ASSET_ID).unwrap().current_version, 3);
}

/// AC: a linked scene variant is a placed instance of the
/// original — same catalog path resolves, version seen pinned,
/// id map covers every entity, overrides attached, no new
/// catalog entry (no parallel copy), license preserved.
#[test]
fn linked_scene_variant_references_original_without_catalog_copy() {
    let source = hero_scene_document();
    let mut catalog = hero_catalog();
    let before = catalog.list_all().len();

    let mut spec = scene_spec(RemixKind::LinkedVariant);
    spec.overrides = vec![ComponentOverride {
        target_local_id: SceneAssetLocalId::new("door"),
        component_type_id: ComponentTypeId::new("editor.Transform2D"),
        field_path: vec!["position".to_string(), "x".to_string()],
        value: serde_json::json!(12.5),
        status: ComponentOverrideStatus::Active,
    }];
    let outcome = remix_scene_asset(&mut catalog, &source, &spec).unwrap();

    assert_eq!(outcome.kind, RemixKind::LinkedVariant);
    assert_eq!(outcome.provenance.license.as_deref(), Some("CC-BY-4.0"));
    assert!(outcome.document.is_none());
    let instance = outcome.instance.clone().expect("linked instance");
    assert_eq!(
        instance.asset_ref.as_str(),
        SOURCE_PATH,
        "still points at the original"
    );
    assert_eq!(
        catalog.resolve_path(instance.asset_ref.as_str()),
        Some(SOURCE_ASSET_ID),
        "reference resolves to the original registration"
    );
    assert_eq!(instance.asset_version_seen, 3);
    assert_eq!(instance.id_map.len(), source.entities.len());
    for entity in &source.entities {
        assert_eq!(
            instance.id_map.get(&entity.local_id),
            Some(&sid(&format!("id_hero_remix::{}", entity.local_id.0)))
        );
    }
    assert_eq!(instance.component_overrides, spec.overrides);
    assert_eq!(
        catalog.list_all().len(),
        before,
        "linked variant creates no catalog copy"
    );
    assert_eq!(outcome.preserved_references, vec!["props/tree".to_string()]);
}

/// A scene asset without a declared license remixes with
/// `license: None` on both modes — provenance never invents one.
#[test]
fn undeclared_license_stays_undeclared() {
    let mut source = hero_scene_document();
    set_declared_license(&mut source, None);
    let mut catalog = hero_catalog();

    let copy = remix_scene_asset(
        &mut catalog,
        &source,
        &scene_spec(RemixKind::IndependentCopy),
    )
    .unwrap();
    assert_eq!(copy.provenance.license, None);
    assert_eq!(declared_license_of(copy.document.as_ref().unwrap()), None);

    let linked =
        remix_scene_asset(&mut catalog, &source, &scene_spec(RemixKind::LinkedVariant)).unwrap();
    assert_eq!(linked.provenance.license, None);
}

// ─────────────────────────────────────────────────────────────────────────
// Facet impact and override conflicts over the C02 registry
// ─────────────────────────────────────────────────────────────────────────

/// Counting dispatch executor over the three real facet
/// executors (same shape as the TASK-240 suite).
struct ChainExecutor {
    calls: RefCell<BTreeMap<DerivativeId, u32>>,
}

impl ChainExecutor {
    fn new() -> Self {
        Self {
            calls: RefCell::new(BTreeMap::new()),
        }
    }
    fn calls(&self, id: &DerivativeId) -> u32 {
        self.calls.borrow().get(id).copied().unwrap_or(0)
    }
}

impl RecipeExecutor for ChainExecutor {
    fn generate(&self, ctx: &RecipeContext) -> Result<Vec<u8>, String> {
        *self
            .calls
            .borrow_mut()
            .entry(ctx.derivative_id.clone())
            .or_default() += 1;
        match ctx.kind.as_str() {
            "atlas.pack" => AtlasRecipeExecutor.generate(ctx),
            RIG_GEOMETRY_RECIPE_ID => RigGeometryExecutor.generate(ctx),
            editor_model::atlas::CLIP_GEOMETRY_RECIPE_ID => ClipGeometryExecutor.generate(ctx),
            other => Err(format!("unknown recipe kind {other}")),
        }
    }
}

fn hero_sources() -> Vec<AtlasSource> {
    vec![
        AtlasSource {
            id: sid("hero_body"),
            source_size: Size::new(64.0, 32.0),
            trim_offset: Vec2::new(0.0, 0.0),
            trim_size: Size::new(64.0, 32.0),
            pivot: Pivot::new(0.5, 1.0),
            content_hash: "body-pixels-v1".to_string(),
            provenance: None,
        },
        AtlasSource {
            id: sid("hero_arm"),
            source_size: Size::new(32.0, 32.0),
            trim_offset: Vec2::new(4.0, 2.0),
            trim_size: Size::new(24.0, 28.0),
            pivot: Pivot::new(0.25, 0.75),
            content_hash: "arm-pixels-v1".to_string(),
            provenance: None,
        },
    ]
}

fn plan_id() -> DerivativeId {
    DerivativeId::new(editor_model::atlas::ATLAS_PLAN_DERIVATIVE_ID)
}

fn rig_deriv_id() -> DerivativeId {
    DerivativeId::new(RIG_DERIVATIVE_ID)
}

fn facet_setup() -> (RecipeRegistry, ChainExecutor) {
    let mut reg = RecipeRegistry::new();
    register_atlas_derivative_chain(&mut reg, &hero_sources(), &PackOptions::default()).unwrap();
    let exec = ChainExecutor::new();
    let report = reg.regenerate_stale(&exec, Timestamp(100));
    assert!(
        report.failures.is_empty(),
        "setup publish failed: {:?}",
        report.failures
    );
    (reg, exec)
}

/// AC: appearance-only impact touches only the atlas plan —
/// rig/clip derivatives stay fresh (no rig rebuild) — and a
/// compatible override resolves with no mutation.
#[test]
fn appearance_impact_excludes_rig_and_compatible_override_is_untouched() {
    let (mut reg, exec) = facet_setup();
    reg.apply_human_override(
        &rig_deriv_id(),
        b"hand-tuned-bind".to_vec(),
        Principal::User,
        Timestamp(1_000),
        "hand-tuned bind",
    )
    .unwrap();

    let mut edited = hero_sources();
    edited[0].content_hash = "body-pixels-v2".to_string();
    let facets = update_atlas_sources(&mut reg, &edited).unwrap();
    assert!(!facets.geometry_changed);
    let impact = assess_remix_impact(
        &reg,
        &[AssetId::new(editor_model::atlas::ATLAS_SOURCES_ASSET_ID)],
    );
    assert_eq!(
        impact.affected_derivatives,
        vec![plan_id()],
        "appearance affects the plan only"
    );
    assert!(impact.conflicting_overrides.is_empty());
    assert!(
        !reg.is_stale(&rig_deriv_id()),
        "rig stays fresh: no rebuild"
    );
    assert!(!reg.is_stale(&DerivativeId::new(CLIP_DERIVATIVE_ID)));

    let revision_before = reg.revision();
    let resolution =
        resolve_remix_override_conflict(&mut reg, &rig_deriv_id(), Timestamp(1_100)).unwrap();
    assert!(
        matches!(resolution, OverrideResolution::Compatible { .. }),
        "{resolution:?}"
    );
    assert_eq!(
        reg.revision(),
        revision_before,
        "compatible resolution mutates nothing"
    );
    assert_eq!(
        reg.effective(&rig_deriv_id()).unwrap().content,
        b"hand-tuned-bind"
    );
    assert_eq!(exec.calls(&rig_deriv_id()), 1, "rig recipe never re-ran");
}

/// AC: a geometric change makes the override conflict explicit
/// (impact names it, the hand edit stays effective — never
/// silently dropped) and the existing rebase resolves it,
/// content preserved verbatim.
#[test]
fn geometric_conflict_is_explicit_and_rebase_resolves_it() {
    let (mut reg, exec) = facet_setup();
    reg.apply_human_override(
        &rig_deriv_id(),
        b"hand-tuned-bind".to_vec(),
        Principal::User,
        Timestamp(2_000),
        "hand-tuned bind",
    )
    .unwrap();

    let mut edited = hero_sources();
    edited[0].trim_size = Size::new(48.0, 32.0);
    update_atlas_sources(&mut reg, &edited).unwrap();
    reg.regenerate(&rig_deriv_id(), &exec, None, Timestamp(2_100))
        .unwrap();

    let impact = assess_remix_impact(
        &reg,
        &[AssetId::new(editor_model::atlas::ATLAS_GEOMETRY_ASSET_ID)],
    );
    let affected: BTreeSet<_> = impact.affected_derivatives.iter().cloned().collect();
    assert_eq!(
        affected,
        BTreeSet::from([rig_deriv_id(), DerivativeId::new(CLIP_DERIVATIVE_ID)]),
        "geometry change affects rig + clip derivatives"
    );
    assert_eq!(impact.conflicting_overrides, vec![rig_deriv_id()]);
    assert!(matches!(
        reg.override_compatibility(&rig_deriv_id()).unwrap(),
        OverrideCompatibility::Conflict { .. }
    ));
    assert_eq!(
        reg.effective(&rig_deriv_id()).unwrap().content,
        b"hand-tuned-bind",
        "conflicting override surfaced, never silently dropped"
    );

    let resolution =
        resolve_remix_override_conflict(&mut reg, &rig_deriv_id(), Timestamp(2_200)).unwrap();
    match &resolution {
        OverrideResolution::Rebased {
            new_base_fingerprint,
        } => {
            assert_eq!(
                new_base_fingerprint,
                &reg.current_fingerprint(&rig_deriv_id()).unwrap()
            );
        }
        other => panic!("expected Rebased resolution, got {other:?}"),
    }
    assert!(matches!(
        reg.override_compatibility(&rig_deriv_id()).unwrap(),
        OverrideCompatibility::Compatible { .. }
    ));
    assert_eq!(
        reg.effective(&rig_deriv_id()).unwrap().content,
        b"hand-tuned-bind"
    );
    assert!(assess_remix_impact(
        &reg,
        &[AssetId::new(editor_model::atlas::ATLAS_GEOMETRY_ASSET_ID)]
    )
    .conflicting_overrides
    .is_empty());
}

// ─────────────────────────────────────────────────────────────────────────
// Export/import roundtrips and typed errors
// ─────────────────────────────────────────────────────────────────────────

/// AC: export/import roundtrip — every remix outcome and the
/// artifacts it carries survive serde_json export → import
/// value-identical, provenance and license included.
#[test]
fn export_import_roundtrip_preserves_remix_results() {
    // Character: both modes through a full RigStudioState cycle.
    let mut state = blueprint_state(42);
    let (_, source_id) = selected(&state);
    let mut linked_spec = character_spec(RemixKind::LinkedVariant);
    linked_spec.source_instance = source_id.clone();
    let linked = remix_character(&mut state, &linked_spec).unwrap();
    let mut copy_spec = character_spec(RemixKind::IndependentCopy);
    copy_spec.source_instance = source_id.clone();
    copy_spec.new_definition_id = Some(sid("hero_copy_definition"));
    copy_spec.new_instance_id = sid("hero_copy");
    let copy = remix_character(&mut state, &copy_spec).unwrap();

    for outcome in [&linked, &copy] {
        let json = serde_json::to_string(outcome).unwrap();
        let parsed: editor_model::remix::CharacterRemixOutcome =
            serde_json::from_str(&json).unwrap();
        assert_eq!(&parsed, outcome, "character outcome roundtrips");
        assert_eq!(parsed.provenance.license.as_deref(), Some("CC-BY-4.0"));
    }
    let state_json = serde_json::to_string(&state).unwrap();
    let parsed_state: RigStudioState = serde_json::from_str(&state_json).unwrap();
    assert_eq!(
        parsed_state, state,
        "rig state roundtrips with remixes stamped"
    );
    for instance_id in [sid("hero_remix"), sid("hero_copy")] {
        let stamped = parsed_state
            .instance(&instance_id)
            .unwrap()
            .remix_provenance
            .clone()
            .expect("provenance survives export/import");
        assert_eq!(stamped.license.as_deref(), Some("CC-BY-4.0"));
    }

    // Scene: independent document + catalog, linked outcome.
    let source = hero_scene_document();
    let mut catalog = hero_catalog();
    let copy_outcome = remix_scene_asset(
        &mut catalog,
        &source,
        &scene_spec(RemixKind::IndependentCopy),
    )
    .unwrap();
    let linked_outcome =
        remix_scene_asset(&mut catalog, &source, &scene_spec(RemixKind::LinkedVariant)).unwrap();
    for outcome in [&copy_outcome, &linked_outcome] {
        let json = serde_json::to_string(outcome).unwrap();
        let parsed: editor_model::remix::SceneRemixOutcome = serde_json::from_str(&json).unwrap();
        assert_eq!(&parsed, outcome, "scene outcome roundtrips");
    }
    let catalog_json = serde_json::to_string(&catalog).unwrap();
    let parsed_catalog: SceneAssetCatalog = serde_json::from_str(&catalog_json).unwrap();
    assert_eq!(
        parsed_catalog.get("id_hero_remix"),
        catalog.get("id_hero_remix")
    );
    assert_eq!(
        parsed_catalog.resolve_path("actors/hero_remix"),
        Some("id_hero_remix")
    );
}

/// Back-compat: pre-remix JSON without the provenance field
/// still loads (RigInstance and scene document extension bag).
#[test]
fn pre_remix_json_without_provenance_still_loads() {
    let instance: editor_model::rig_studio::RigInstance =
        serde_json::from_str(r#"{"id":"i1","definition_id":"d1","active_skin":"s1"}"#).unwrap();
    assert_eq!(instance.remix_provenance, None);

    let source = hero_scene_document();
    let json = serde_json::to_string(&source).unwrap();
    let parsed: SceneAssetDocument = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, source);
    assert_eq!(
        remix_provenance_of(&parsed),
        None,
        "source carries no remix stamp"
    );
}

/// Typed errors leave inputs untouched: unknown source instance
/// (state snapshot-identical), independent copy without a new
/// definition id, unregistered scene source, duplicate scene
/// target, and a linked override against a missing entity.
#[test]
fn remix_errors_are_typed_and_leave_inputs_untouched() {
    let mut state = blueprint_state(3);
    let before = state.clone();
    let mut spec = character_spec(RemixKind::LinkedVariant);
    spec.source_instance = sid("no_such_instance");
    let err = remix_character(&mut state, &spec).unwrap_err();
    assert!(matches!(err, RemixError::Rig(_)), "{err:?}");
    assert_eq!(state, before, "failed remix leaves the state untouched");

    let (_, source_id) = selected(&state);
    let mut copy_spec = character_spec(RemixKind::IndependentCopy);
    copy_spec.source_instance = source_id.clone();
    let err = remix_character(&mut state, &copy_spec).unwrap_err();
    assert!(matches!(err, RemixError::Invalid(_)), "{err:?}");
    assert_eq!(state, before);

    let source = hero_scene_document();
    let mut empty_catalog = SceneAssetCatalog::new();
    let err = remix_scene_asset(
        &mut empty_catalog,
        &source,
        &scene_spec(RemixKind::IndependentCopy),
    )
    .unwrap_err();
    assert!(matches!(err, RemixError::SourceNotFound(_)), "{err:?}");

    let mut catalog = hero_catalog();
    let mut dup = scene_spec(RemixKind::IndependentCopy);
    dup.target_id = SOURCE_ASSET_ID.to_string();
    let err = remix_scene_asset(&mut catalog, &source, &dup).unwrap_err();
    assert!(matches!(err, RemixError::DuplicateTarget(_)), "{err:?}");
    assert_eq!(
        catalog.list_all().len(),
        1,
        "failed copy registered nothing"
    );

    let mut bad_link = scene_spec(RemixKind::LinkedVariant);
    bad_link.overrides = vec![ComponentOverride {
        target_local_id: SceneAssetLocalId::new("missing_entity"),
        component_type_id: ComponentTypeId::new("editor.Transform2D"),
        field_path: vec!["position".to_string()],
        value: serde_json::json!(1),
        status: ComponentOverrideStatus::Active,
    }];
    let err = remix_scene_asset(&mut catalog, &source, &bad_link).unwrap_err();
    assert!(matches!(err, RemixError::Invalid(_)), "{err:?}");
}
