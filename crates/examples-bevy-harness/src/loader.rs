//! Translation layer: `editor_model::SceneAssetDocument` → Bevy `World`.
//!
//! Reads the editor's authoring JSON and spawns Bevy entities with
//! the harness's component shells. Translation rules live here so
//! the harness's public API stays small (`spawn_scene_asset`,
//! `spawn_main_scene`).

use bevy::prelude::*;
use editor_model::scene_asset::SceneAssetDocument;
use serde_json::Value;

use crate::components::{
    EditorSpriteAsset, EnemyDirection, EnemyOrigin, EnemyPatrol, Goal, Hazard, Pickup,
    PlayerController, Visible,
};
use gameplay_runtime::components::{
    PlatformBody, PlatformCollider, PlatformProfile, is_enemy_entity_name, is_goal_entity_name,
    is_hazard_entity_name, is_pickup_entity_name, parse_enemy_patrol, parse_platform_collider,
    parse_platform_profile, parse_player_controller,
};

/// Origin identity of a spawned entity: the document `local_id` it
/// was projected from (TASK-814, Studio B04). Every productive route
/// carries the same value — this component in the harness/headless/
/// player construction, `SceneStableId` (editor-bevy) in the Play
/// window projection — so identity can be compared by origin instead
/// of by name/position, which coincide for homonym children under
/// different roots.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct OriginId(pub String);

/// Result of translating one scene asset into a Bevy world.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SpawnReport {
    /// Number of entities spawned from `doc.entities`.
    pub entity_count: usize,
    /// Number of components skipped because no harness translation
    /// exists for the `type_id`. Useful for the integration test.
    pub skipped_component_count: usize,
    /// The `type_id` of every skipped component, in encounter order
    /// (TASK-64 AC3 instantiation-side diagnostic: unsupported shapes
    /// are reported explicitly instead of failing silently, without
    /// requiring the whole domain to migrate to the supported subset).
    pub skipped_type_ids: Vec<editor_model::schema::ComponentTypeId>,
    /// `Child` relationships applied as Bevy hierarchy links
    /// (`ChildOf`/`Children`) between the spawned parents/children
    /// (TASK-814). Keyed by `local_id`, never by name, so homonym
    /// children under distinct roots stay distinct.
    pub child_relationship_count: usize,
    /// `Custom` relationships present in the document. The flat
    /// loader has no Bevy equivalent for them; they are counted and
    /// classified by [`audit_scene_asset_losses`] instead of being
    /// dropped silently.
    pub custom_relationship_count: usize,
    /// `Child` relationships whose parent or child `local_id` does
    /// not exist in the document (dangling link). A non-zero count
    /// means links were lost; it never counts as a clean spawn.
    pub dangling_relationship_count: usize,
    /// Entities authored `editor.Visible = false` and spawned with
    /// Bevy `Visibility::Hidden`, so a hidden element stays hidden
    /// in every loader route (TASK-814).
    pub hidden_entity_count: usize,
}

/// Spawn every entity from `doc` into `world` and return a spawn report.
///
/// Translation rules (per `ComponentInstance.type_id`):
/// - `editor.Name` → Bevy `Name` component.
/// - `editor.Transform2D` → Bevy `Transform` component.
/// - `editor.Sprite2D` → Bevy `Sprite` component + `EditorSpriteAsset`
///   for the image path (the harness does not load image data) +
///   `Anchor` from the authored `anchor` string (TASK-198: mirrors the
///   preview/BSN mapping so loader, preview and export construction
///   place the quad identically; unknown/absent stays the default
///   center anchor).
/// - `editor.Visible` → harness `Visible(bool)` mirror plus, when
///   authored `false`, Bevy `Visibility::Hidden` so the element stays
///   hidden in Play, harness and player alike (TASK-814; before this
///   the mirror alone left hidden elements rendering).
/// - Every spawned entity also carries [`OriginId`] (its document
///   `local_id`) and `Child` relationships become Bevy hierarchy
///   links keyed by `local_id` (TASK-814). Authored `Transform`
///   values are carried verbatim, exactly as the BSN emitter writes
///   them for `Children`, so loader and BSN routes agree on the
///   spawned values; pixel-level rendering is out of scope here
///   (a spawn/`Ready` signal never certifies render).
/// - `game.PlayerController` → harness `PlayerController`.
/// - `game.EnemyPatrol` → harness `EnemyPatrol`.
/// - `game.PlatformProfile` → shared `PlatformProfile` +
///   `PlatformBody` (TASK-578 optative gravity/landing profile).
/// - `game.PlatformCollider` → shared `PlatformCollider`
///   (explicit world-unit half extents + anchor offset).
/// - Name-implied runtime markers (TASK-203): `"Pickup"` → `Pickup`,
///   `"Hazard*"` → `Hazard`, `"Goal"` → `Goal`, `"Enemy"` →
///   `EnemyDirection` + `EnemyOrigin(spawn_x)` for the
///   spawn-relative patrol bounds.
/// - Anything else → skipped, counted in `skipped_component_count`
///   and listed in `skipped_type_ids` (explicit diagnostic).
///
/// Note: `Child` relationships become Bevy hierarchy links here
/// (TASK-814); the generated-BSN route (`bsn_generated`) emits the
/// same links as `Children`, with the same authored values.
pub fn spawn_scene_asset(world: &mut World, doc: &SceneAssetDocument) -> SpawnReport {
    spawn_scene_asset_observed(world, doc, |_| {})
}

/// Observe actual ECS identities in document order, without guessing by
/// name and position (both can coincide for multiple sprites).
pub fn spawn_scene_asset_observed(
    world: &mut World,
    doc: &SceneAssetDocument,
    mut spawned: impl FnMut(Entity),
) -> SpawnReport {
    use editor_model::scene_asset::RelationshipKind;

    let mut report = SpawnReport::default();
    // Origin identity map (TASK-814): relationships resolve by
    // `local_id`, never by name — two roots may each own a child
    // with the same name. Duplicate `local_id`s keep the first
    // spawned entity as the link target and are flagged by
    // [`audit_scene_asset_losses`]; the spawn itself stays total.
    let mut by_local_id: std::collections::BTreeMap<String, Entity> =
        std::collections::BTreeMap::new();
    for entity in &doc.entities {
        let mut bundle = SpawnFromDoc::default();
        for comp in &entity.components {
            match comp.type_id.as_str() {
                "editor.Name" => bundle.name = parse_name(&comp.values),
                "editor.Transform2D" => bundle.transform = parse_transform(&comp.values),
                "editor.Sprite2D" => {
                    bundle.sprite = parse_sprite(&comp.values);
                    bundle.anchor = parse_anchor(&comp.values);
                    if let Some(path) = comp.values.get("asset").and_then(Value::as_str) {
                        bundle.asset = Some(EditorSpriteAsset(path.to_string()));
                    }
                }
                "editor.Visible" => {
                    if let Some(v) = comp.values.get("visible").and_then(Value::as_bool) {
                        bundle.visible = Some(Visible(v));
                    }
                }
                // Field extraction + schema defaults come from the
                // shared runtime (TASK-190): the preview spawners and
                // the export profile parse the same fields the same
                // way, so there is one definition of the translation.
                "game.PlayerController" => {
                    bundle.player = Some(parse_player_controller(&comp.values));
                }
                "game.EnemyPatrol" => {
                    bundle.enemy = Some(parse_enemy_patrol(&comp.values));
                }
                // TASK-578: optative platformer profile — presence
                // opts the actor into the shared gravity/landing
                // integrator; legacy scenes never author these and
                // keep the legacy impulse profile unchanged.
                "game.PlatformProfile" => {
                    bundle.platform_profile = Some(parse_platform_profile(&comp.values));
                }
                "game.PlatformCollider" => {
                    bundle.platform_collider = Some(parse_platform_collider(&comp.values));
                }
                _ => {
                    report.skipped_component_count += 1;
                    report.skipped_type_ids.push(comp.type_id.clone());
                }
            }
        }
        let was_hidden = bundle.was_hidden();
        let spawned_entity = bundle.spawn_into(world, &entity.name, entity.local_id.as_str());
        if was_hidden {
            report.hidden_entity_count += 1;
        }
        by_local_id
            .entry(entity.local_id.as_str().to_string())
            .or_insert(spawned_entity);
        spawned(spawned_entity);
        report.entity_count += 1;
    }
    // Hierarchy (TASK-814): apply `Child` links over the observed
    // identities. Dangling endpoints and `Custom` relationships are
    // counted in the report, never silently dropped; a self-link
    // would make Bevy panic, so it counts as dangling instead.
    for relationship in &doc.relationships {
        match &relationship.kind {
            RelationshipKind::Child => {
                let from = by_local_id.get(relationship.from_local_id.as_str());
                let to = by_local_id.get(relationship.to_local_id.as_str());
                match (from, to) {
                    (Some(&parent), Some(&child)) if parent != child => {
                        world.entity_mut(parent).add_child(child);
                        report.child_relationship_count += 1;
                    }
                    _ => report.dangling_relationship_count += 1,
                }
            }
            RelationshipKind::Custom(_) => report.custom_relationship_count += 1,
        }
    }
    report
}

/// Convert a committed *editor scene* JSON document
/// (`{ "scene_id": ..., "name": ..., "entities": [{ "id", "name",
/// "components": [...] }] }`, the shape `editor-scene-cli` /
/// `build_game.py` write) into the [`SceneAssetDocument`] the loader
/// spawns (TASK-203). This is the flat conversion the SDK server's
/// `runtime.launch` and the `play-scene` binary perform. Typed
/// `parent`/`relationships`/`layers`/`exposed_properties` payloads
/// and every unknown top-level or entity key are preserved into the
/// document (TASK-814); what the flat spawn still cannot carry into
/// the World (tile layers, placed instances, rig deformation, …) is
/// classified per field by [`audit_editor_scene_json_losses`]
/// before conversion drops nothing silently. Panics on malformed
/// input, like the test-side conversion it replaces as the product
/// path.
pub fn scene_asset_from_editor_scene_json(doc: &Value, logical_path: &str) -> SceneAssetDocument {
    use editor_model::scene_asset::{
        RelationshipKind, SceneAssetEntity, SceneAssetRelationship, SceneAssetRole,
    };
    let mut relationships: Vec<SceneAssetRelationship> = Vec::new();
    let entities = doc["entities"]
        .as_array()
        .expect("scene entities array")
        .iter()
        .map(|e| {
            let components = e["components"]
                .as_array()
                .expect("entity components array")
                .iter()
                .map(|c| {
                    serde_json::from_value::<editor_model::component::ComponentInstance>(c.clone())
                        .expect("component instance parses")
                })
                .collect();
            let entity_id = e["id"].as_str().expect("entity id").to_string();
            // TASK-814: entity `parent` links become typed `Child`
            // relationships (keyed by origin id, never by name) so
            // the flat conversion no longer empties the links the
            // spawn then turns into Bevy hierarchy.
            if let Some(parent) = e
                .get("parent")
                .and_then(Value::as_str)
                .filter(|p| !p.is_empty())
            {
                relationships.push(SceneAssetRelationship {
                    from_local_id: editor_model::ids::SceneAssetLocalId::new(parent.to_string()),
                    to_local_id: editor_model::ids::SceneAssetLocalId::new(entity_id.clone()),
                    kind: RelationshipKind::Child,
                    field_path: None,
                });
            }
            // Unknown entity fields survive verbatim (ADR-0046 rule
            // 2): they are not spawn input, but discarding them at
            // conversion would lose authoring data irrecoverably.
            let mut extension_data = std::collections::BTreeMap::new();
            if let Some(obj) = e.as_object() {
                for (key, value) in obj {
                    if !matches!(
                        key.as_str(),
                        "id" | "local_id" | "name" | "components" | "parent"
                    ) {
                        extension_data.insert(key.clone(), value.clone());
                    }
                }
            }
            SceneAssetEntity {
                local_id: editor_model::ids::SceneAssetLocalId::new(entity_id.clone()),
                local_path: entity_id,
                name: e["name"].as_str().expect("entity name").to_string(),
                components,
                extension_data,
            }
        })
        .collect();
    // Typed `relationships`/`layers`/`exposed_properties`/`metadata`
    // payloads, when the editor JSON carries them, parse into their
    // document fields instead of being dropped (TASK-814).
    if let Some(rels) = doc.get("relationships").and_then(Value::as_array) {
        for rel in rels {
            relationships.push(
                serde_json::from_value::<SceneAssetRelationship>(rel.clone())
                    .expect("relationship parses"),
            );
        }
    }
    let layers = doc
        .get("layers")
        .map(|value| {
            serde_json::from_value::<Vec<editor_model::scene_asset::LevelLayer>>(value.clone())
                .expect("layers parse")
        })
        .unwrap_or_default();
    let exposed_properties = doc
        .get("exposed_properties")
        .map(|value| {
            serde_json::from_value::<Vec<editor_model::scene_asset::ExposedProperty>>(value.clone())
                .expect("exposed properties parse")
        })
        .unwrap_or_default();
    let metadata = doc
        .get("metadata")
        .and_then(|value| {
            serde_json::from_value::<editor_model::scene_asset::SceneAssetMetadata>(value.clone())
                .ok()
        })
        .unwrap_or_default();
    // Every remaining top-level key is authoring data the typed
    // fields do not own — `rig_studio`, `animation_clips`,
    // `simulation_rules_version`, future extensions — and survives
    // verbatim in `extension_data` (TASK-814; before this only
    // `animation_clips` was carried and the rest was discarded).
    // Keys owned by typed fields are excluded so the flattened map
    // cannot collide with them on serialization.
    const TYPED_KEYS: &[&str] = &[
        "scene_id",
        "name",
        "version",
        "entities",
        "instances",
        "layers",
        "relationships",
        "exposed_properties",
        "metadata",
        "asset_id",
        "logical_path",
        "role",
    ];
    let mut extension_data = std::collections::BTreeMap::new();
    if let Some(obj) = doc.as_object() {
        for (key, value) in obj {
            if !TYPED_KEYS.contains(&key.as_str()) {
                extension_data.insert(key.clone(), value.clone());
            }
        }
    }
    // Placed scene instances have no typed home in a
    // `SceneAssetDocument`; the raw payload is preserved verbatim
    // (never discarded) and classified by
    // [`audit_scene_asset_losses`] / `game_plan` instead of being
    // composed by the flat loader (TASK-814).
    if let Some(instances) = doc.get("instances") {
        extension_data.insert("instances".to_string(), instances.clone());
    }
    SceneAssetDocument {
        asset_id: doc["scene_id"].as_str().expect("scene id").to_string(),
        logical_path: logical_path.to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities,
        relationships,
        exposed_properties,
        metadata,
        layers,
        extension_data,
    }
}

/// Component `type_id`s the flat loader translates into Bevy
/// components (TASK-814). [`audit_scene_asset_losses`] reports every
/// other authored type as a mandatory-behaviour loss, and the spawn
/// tests pin this list against the actual skipped set so the two
/// cannot drift apart silently.
pub const LOADER_SUPPORTED_TYPE_IDS: &[&str] = &[
    "editor.Name",
    "editor.Transform2D",
    "editor.Sprite2D",
    "editor.Visible",
    "game.PlayerController",
    "game.EnemyPatrol",
    "game.PlatformProfile",
    "game.PlatformCollider",
];

/// How a document field that the flat loader cannot carry into the
/// World loses meaning (TASK-814). The distribution report mirrors
/// this vocabulary per destination in `game_plan`; the two enums
/// are deliberately separate (runtime audit vs plan report) and a
/// parity test pins their spellings together by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LossImpact {
    /// Authoring-only data with no runtime effect anywhere.
    EditorialMetadata,
    /// The game still runs; visuals differ (missing art deformation,
    /// tile rendering, clip playback) on the routes that omit it.
    VisualDegradation,
    /// Behaviour or structure the document declares does not exist
    /// in the spawned World; delivery of that content is incomplete.
    MandatoryBehavior,
}

impl LossImpact {
    /// Stable snake_case spelling shared with the plan report.
    pub fn as_str(&self) -> &'static str {
        match self {
            LossImpact::EditorialMetadata => "editorial_metadata",
            LossImpact::VisualDegradation => "visual_degradation",
            LossImpact::MandatoryBehavior => "mandatory_behavior",
        }
    }
}

/// One per-field loss identified *before* conversion/spawn
/// (TASK-814 AC4): `field` is the document route (`layers[tile]`,
/// `relationships.custom`, `instances[<id>]`, …), `detail` names
/// the concrete content, `impact` classifies what the flat loader
/// makes of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldLoss {
    /// Document field route that does not survive into the World.
    pub field: String,
    /// Concrete content detail (names, counts, endpoints).
    pub detail: String,
    /// Classified impact of the loss.
    pub impact: LossImpact,
}

/// Audit a converted document for everything the flat spawn cannot
/// carry into the World, field by field, *before* spawning
/// (TASK-814 AC4). Data the conversion preserves (rig, clips,
/// instances, layers) is still reported here when the spawn cannot
/// execute it, so preservation is never mistaken for execution.
pub fn audit_scene_asset_losses(doc: &SceneAssetDocument) -> Vec<FieldLoss> {
    use editor_model::scene_asset::{LevelLayer, RelationshipKind};

    let mut losses: Vec<FieldLoss> = Vec::new();
    let push = |losses: &mut Vec<FieldLoss>, field: String, detail: String, impact: LossImpact| {
        losses.push(FieldLoss {
            field,
            detail,
            impact,
        });
    };

    // Identity: duplicate origin ids make relationship targets (and
    // every id-keyed consumer) ambiguous.
    let mut counts: std::collections::BTreeMap<&str, usize> = std::collections::BTreeMap::new();
    for entity in &doc.entities {
        *counts.entry(entity.local_id.as_str()).or_default() += 1;
    }
    for (local_id, count) in &counts {
        if *count > 1 {
            push(
                &mut losses,
                format!("identity.duplicate_local_id:{local_id}"),
                format!("local_id '{local_id}' is declared {count} times"),
                LossImpact::MandatoryBehavior,
            );
        }
    }

    // Relationships: dangling `Child` endpoints and every `Custom`
    // link have no spawned equivalent.
    let known: std::collections::BTreeSet<&str> =
        doc.entities.iter().map(|e| e.local_id.as_str()).collect();
    for relationship in &doc.relationships {
        let from = relationship.from_local_id.as_str();
        let to = relationship.to_local_id.as_str();
        match &relationship.kind {
            RelationshipKind::Child => {
                if !known.contains(from) || !known.contains(to) {
                    push(
                        &mut losses,
                        format!("relationships.child.dangling:{from}->{to}"),
                        format!(
                            "child link '{from}' -> '{to}' has a missing endpoint and cannot spawn as hierarchy"
                        ),
                        LossImpact::MandatoryBehavior,
                    );
                }
            }
            RelationshipKind::Custom(name) => {
                push(
                    &mut losses,
                    format!("relationships.custom:{from}->{to}"),
                    format!(
                        "custom relationship '{name}' from '{from}' to '{to}' has no Bevy equivalent in the flat loader"
                    ),
                    LossImpact::MandatoryBehavior,
                );
            }
        }
    }

    // Layers: tile/auto/int-grid layers render nothing through the
    // entity loader (DEFECTS.md D4: the loader spawns entities
    // only); scene-instance layers declare placed content the flat
    // loader does not compose.
    for (index, layer) in doc.layers.iter().enumerate() {
        match layer {
            LevelLayer::SceneInstance(inner) => push(
                &mut losses,
                format!("layers.scene_instance:{}", inner.name),
                format!(
                    "layer '{}' (index {index}) places {} instance(s) the flat loader does not compose",
                    inner.name,
                    inner.instances.len()
                ),
                LossImpact::MandatoryBehavior,
            ),
            LevelLayer::Tile(inner) => push(
                &mut losses,
                format!("layers.tile:{}", inner.name),
                format!(
                    "tile layer '{}' (index {index}) is preserved in the document but not spawned (entities only)",
                    inner.name
                ),
                LossImpact::VisualDegradation,
            ),
            LevelLayer::Auto(inner) => push(
                &mut losses,
                format!("layers.auto:{}", inner.name),
                format!(
                    "auto layer '{}' (index {index}) is preserved in the document but not spawned (entities only)",
                    inner.name
                ),
                LossImpact::VisualDegradation,
            ),
            LevelLayer::IntGrid(inner) => push(
                &mut losses,
                format!("layers.int_grid:{}", inner.name),
                format!(
                    "int-grid layer '{}' (index {index}) is preserved in the document but not spawned (entities only)",
                    inner.name
                ),
                LossImpact::VisualDegradation,
            ),
        }
    }

    // Document extensions the spawn carries as data but cannot
    // execute: rig deformation, clip playback and placed instances.
    if doc
        .extension_data
        .contains_key(editor_model::rig_studio::RIG_STUDIO_KEY)
    {
        push(
            &mut losses,
            "rig_studio".to_string(),
            "authored rig state is preserved in the document; the flat loader spawns no deformation (Rigging execution is a separate capability)"
                .to_string(),
            LossImpact::VisualDegradation,
        );
    }
    if doc
        .extension_data
        .contains_key(editor_model::animation_clip::ANIMATION_CLIPS_KEY)
    {
        push(
            &mut losses,
            editor_model::animation_clip::ANIMATION_CLIPS_KEY.to_string(),
            "animation clips are preserved and bound by the Play native projection; the flat loader itself starts no playback"
                .to_string(),
            LossImpact::VisualDegradation,
        );
    }
    if let Some(instances) = doc.extension_data.get("instances") {
        for (instance_id, detail) in instance_loss_details(instances) {
            push(
                &mut losses,
                format!("instances[{instance_id}]"),
                detail,
                LossImpact::MandatoryBehavior,
            );
        }
    }

    // Editorial-only document data: exposed properties only matter
    // once instances compose; metadata never reaches the World.
    if !doc.exposed_properties.is_empty() {
        push(
            &mut losses,
            "exposed_properties".to_string(),
            format!(
                "{} exposed propertie(s) preserved in the document; the flat loader has no instance composition to override through them",
                doc.exposed_properties.len()
            ),
            LossImpact::EditorialMetadata,
        );
    }
    let metadata = &doc.metadata;
    if metadata.tags.is_some()
        || metadata.created_at.is_some()
        || metadata.updated_at.is_some()
        || metadata.notes.is_some()
    {
        push(
            &mut losses,
            "metadata".to_string(),
            "asset metadata (tags/timestamps/notes) is preserved; it has no World representation"
                .to_string(),
            LossImpact::EditorialMetadata,
        );
    }

    // Components the loader does not translate, grouped by type:
    // their authored behaviour does not exist in the World even
    // though the spawn report also lists each skipped occurrence.
    let mut unsupported: std::collections::BTreeMap<&str, usize> =
        std::collections::BTreeMap::new();
    for entity in &doc.entities {
        for component in &entity.components {
            let type_id = component.type_id.as_str();
            if !LOADER_SUPPORTED_TYPE_IDS.contains(&type_id) {
                *unsupported.entry(type_id).or_default() += 1;
            }
        }
    }
    for (type_id, count) in unsupported {
        push(
            &mut losses,
            format!("components.unsupported:{type_id}"),
            format!(
                "{count} occurrence(s) of '{type_id}' have no loader translation and do not reach the World"
            ),
            LossImpact::MandatoryBehavior,
        );
    }

    losses
}

/// Per-instance loss details for the raw `instances` payload
/// preserved by the conversion (object map or array shapes).
fn instance_loss_details(instances: &Value) -> Vec<(String, String)> {
    let mut details: Vec<(String, String)> = Vec::new();
    let describe = |id: &str, value: &Value| {
        let asset_ref = value
            .get("asset_ref")
            .and_then(Value::as_str)
            .unwrap_or("<unknown asset>");
        let overrides = value
            .get("component_overrides")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let orphaned = value
            .get("orphaned_component_overrides")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        (
            id.to_string(),
            format!(
                "placed instance '{id}' of '{asset_ref}' ({overrides} override(s), {orphaned} orphaned) is preserved verbatim; the flat loader does not compose it"
            ),
        )
    };
    match instances {
        Value::Object(map) => {
            for (id, value) in map {
                details.push(describe(id, value));
            }
        }
        Value::Array(items) => {
            for (index, value) in items.iter().enumerate() {
                let id = value
                    .get("instance_id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("#{index}"));
                details.push(describe(&id, value));
            }
        }
        _ => details.push((
            "<raw>".to_string(),
            "instances payload preserved verbatim in an unrecognised shape; the flat loader does not compose it"
                .to_string(),
        )),
    }
    details.sort_by(|a, b| a.0.cmp(&b.0));
    details
}

/// Audit an editor scene JSON document for per-field losses
/// *before* conversion (TASK-814 AC4: identify losses of layers,
/// relationships, identity and overrides by field before
/// converting). Runs the JSON→document conversion and the document
/// audit, plus the two JSON-only checks conversion cannot express:
/// a `metadata` payload that does not parse into the typed shape
/// (reported, then defaulted — never silently discarded) and
/// dangling entity `parent` links (also visible after conversion,
/// repeated here at their JSON route).
pub fn audit_editor_scene_json_losses(doc: &Value) -> Vec<FieldLoss> {
    let converted = scene_asset_from_editor_scene_json(doc, "<audit>");
    let mut losses = audit_scene_asset_losses(&converted);

    if let Some(metadata) = doc.get("metadata")
        && serde_json::from_value::<editor_model::scene_asset::SceneAssetMetadata>(metadata.clone())
            .is_err()
    {
        losses.push(FieldLoss {
            field: "metadata".to_string(),
            detail:
                "metadata payload does not match the typed shape; conversion keeps the typed default and reports the payload here instead of discarding it silently"
                    .to_string(),
            impact: LossImpact::EditorialMetadata,
        });
    }
    if let Some(entities) = doc.get("entities").and_then(Value::as_array) {
        let known: std::collections::BTreeSet<&str> = entities
            .iter()
            .filter_map(|e| e.get("id").and_then(Value::as_str))
            .collect();
        for entity in entities {
            let id = entity
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("<unknown>");
            if let Some(parent) = entity.get("parent").and_then(Value::as_str)
                && !parent.is_empty()
                && !known.contains(parent)
            {
                losses.push(FieldLoss {
                    field: format!("entities[{id}].parent"),
                    detail: format!(
                        "parent '{parent}' of entity '{id}' does not exist in the scene; the link cannot convert to hierarchy"
                    ),
                    impact: LossImpact::MandatoryBehavior,
                });
            }
        }
    }

    losses.sort_by(|a, b| a.field.cmp(&b.field).then_with(|| a.detail.cmp(&b.detail)));
    losses.dedup();
    losses
}

/// Helper bundle used internally to compose an entity before flushing
/// to the world. `Default::default()` initialises every field with a
/// harmless placeholder so partial JSON can still spawn an entity.
#[derive(Default)]
struct SpawnFromDoc {
    name: Option<Name>,
    transform: Option<Transform>,
    sprite: Option<Sprite>,
    anchor: Option<bevy::sprite::Anchor>,
    asset: Option<EditorSpriteAsset>,
    visible: Option<Visible>,
    player: Option<PlayerController>,
    enemy: Option<EnemyPatrol>,
    platform_profile: Option<PlatformProfile>,
    platform_collider: Option<PlatformCollider>,
}

impl SpawnFromDoc {
    /// Whether this bundle carries an authored `visible: false`.
    fn was_hidden(&self) -> bool {
        matches!(self.visible, Some(Visible(false)))
    }

    fn spawn_into(self, world: &mut World, fallback_name: &str, origin_id: &str) -> Entity {
        let hidden = self.was_hidden();
        let name = self
            .name
            .unwrap_or_else(|| Name::new(fallback_name.to_string()));
        let transform = self.transform.unwrap_or_default();
        let spawn_x = transform.translation.x;
        let mut entity = world.spawn((name.clone(), transform, OriginId(origin_id.to_string())));
        // TASK-814: hidden stays hidden. The `Visible` mirror below
        // keeps the simulation snapshot shape; `Visibility::Hidden`
        // is what every renderer (Play, harness preview, player)
        // actually honours.
        if hidden {
            entity.insert(Visibility::Hidden);
        }
        if let Some(sprite) = self.sprite {
            entity.insert(sprite);
        }
        if let Some(anchor) = self.anchor {
            entity.insert(anchor);
        }
        if let Some(asset) = self.asset {
            entity.insert(asset);
        }
        if let Some(visible) = self.visible {
            entity.insert(visible);
        }
        if let Some(player) = self.player {
            entity.insert(player);
        }
        if let Some(enemy) = self.enemy {
            entity.insert(enemy);
        }
        if let Some(profile) = self.platform_profile {
            entity.insert(profile);
            entity.insert(PlatformBody {
                grounded: true,
                ..PlatformBody::default()
            });
        }
        if let Some(collider) = self.platform_collider {
            entity.insert(collider);
        }
        // Marker name rules come from the shared runtime (TASK-190):
        // the same predicates seed the preview spawns and the export
        // profile, so every construction attaches the same markers.
        if is_pickup_entity_name(name.as_str()) {
            entity.insert(Pickup);
        }
        if is_hazard_entity_name(name.as_str()) {
            entity.insert(Hazard);
        }
        if is_goal_entity_name(name.as_str()) {
            entity.insert(Goal);
        }
        if is_enemy_entity_name(name.as_str()) {
            entity.insert(EnemyDirection::default());
            // TASK-203: patrol bounds are spawn-relative; seed the
            // origin from this entity's spawn transform.
            entity.insert(EnemyOrigin(spawn_x));
        }
        entity.id()
    }
}

fn parse_name(values: &Value) -> Option<Name> {
    values
        .get("name")
        .and_then(Value::as_str)
        .map(|s| Name::new(s.to_string()))
}

fn parse_transform(values: &Value) -> Option<Transform> {
    let translation = values
        .get("translation")
        .map(|t| {
            let x = t.get("x").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let y = t.get("y").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            Vec3::new(x, y, 0.0)
        })
        .unwrap_or(Vec3::ZERO);
    let rotation_z = values
        .get("rotation")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as f32;
    let scale = values
        .get("scale")
        .map(|s| {
            let x = s.get("x").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            let y = s.get("y").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            Vec3::new(x, y, 1.0)
        })
        .unwrap_or(Vec3::ONE);
    Some(Transform {
        translation,
        rotation: Quat::from_rotation_z(rotation_z),
        scale,
    })
}

/// Map the authored `anchor` string to Bevy's `Anchor` (TASK-198).
/// Same nine names and normalized offsets as the preview/export
/// mapping (`editor-bevy` `anchor_str_to_normalized_offset`); the
/// harness cannot depend on `editor-bevy`, so the table is mirrored
/// here. Absent/unknown returns `None` (Bevy's required `Anchor`
/// component then defaults to center, as before TASK-198).
fn parse_anchor(values: &Value) -> Option<bevy::sprite::Anchor> {
    let (x, y) = match values.get("anchor").and_then(Value::as_str)? {
        "Center" => (0.0, 0.0),
        "TopLeft" => (-0.5, 0.5),
        "TopCenter" => (0.0, 0.5),
        "TopRight" => (0.5, 0.5),
        "CenterLeft" => (-0.5, 0.0),
        "CenterRight" => (0.5, 0.0),
        "BottomLeft" => (-0.5, -0.5),
        "BottomCenter" => (0.0, -0.5),
        "BottomRight" => (0.5, -0.5),
        _ => return None,
    };
    Some(bevy::sprite::Anchor(Vec2::new(x, y)))
}

fn parse_sprite(values: &Value) -> Option<Sprite> {
    let color = values.get("color").map(|c| {
        let r = c.get("r").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let g = c.get("g").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let b = c.get("b").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let a = c.get("a").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        Color::srgba(r, g, b, a)
    })?;
    Some(Sprite {
        color,
        ..Sprite::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> &'static str {
        r#"{
            "type_id": "editor.Name",
            "values": { "name": "Test" }
        }"#
    }

    #[test]
    fn parse_name_uses_values_field() {
        let ci: editor_model::component::ComponentInstance =
            serde_json::from_str(values()).unwrap();
        let name = parse_name(&ci.values);
        assert_eq!(name.unwrap().as_str(), "Test");
    }

    #[test]
    fn parse_transform_defaults_identity() {
        let v = serde_json::json!({});
        let t = parse_transform(&v).unwrap();
        assert_eq!(t.translation, Vec3::ZERO);
        assert_eq!(t.scale, Vec3::ONE);
    }

    /// TASK-64 AC3 (instantiation side): components without harness
    /// translation are listed by `type_id` in the spawn report.
    #[test]
    fn spawn_report_lists_skipped_type_ids() {
        let doc: SceneAssetDocument = serde_json::from_str(
            r#"{
                "asset_id": "a",
                "logical_path": "x/y",
                "role": "actor",
                "version": 1,
                "metadata": {},
                "entities": [{
                    "local_id": "e1",
                    "local_path": "root",
                    "name": "E",
                    "components": [
                        {"type_id": "editor.Name", "values": {"name": "E"}},
                        {"type_id": "mystery.Bar", "values": {"baz": 1}}
                    ],
                    "extension_data": {}
                }],
                "relationships": [],
                "exposed_properties": [],
                "extension_data": {}
            }"#,
        )
        .unwrap();

        let mut world = World::new();
        let report = spawn_scene_asset(&mut world, &doc);
        assert_eq!(report.entity_count, 1);
        assert_eq!(report.skipped_component_count, 1);
        assert_eq!(
            report.skipped_type_ids,
            vec![editor_model::schema::ComponentTypeId::new("mystery.Bar")]
        );
    }

    /// TASK-198: the authored `anchor` string reaches the spawned
    /// entity as Bevy's `Anchor`, matching the preview/BSN mapping.
    #[test]
    fn spawn_translates_sprite_anchor() {
        let doc: SceneAssetDocument = serde_json::from_str(
            r#"{
                "asset_id": "a",
                "logical_path": "x/y",
                "role": "actor",
                "version": 1,
                "metadata": {},
                "entities": [{
                    "local_id": "e1",
                    "local_path": "root",
                    "name": "E",
                    "components": [
                        {"type_id": "editor.Name", "values": {"name": "E"}},
                        {"type_id": "editor.Sprite2D", "values": {
                            "asset": "",
                            "color": {"r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0},
                            "anchor": "BottomCenter"
                        }}
                    ],
                    "extension_data": {}
                }],
                "relationships": [],
                "exposed_properties": [],
                "extension_data": {}
            }"#,
        )
        .unwrap();

        let mut world = World::new();
        spawn_scene_asset(&mut world, &doc);
        let entity = world
            .iter_entities()
            .find_map(|e| {
                let e = e.id();
                (world.get::<Name>(e).map(|n| n.as_str()) == Some("E")).then_some(e)
            })
            .expect("entity spawned");
        let anchor = world
            .get::<bevy::sprite::Anchor>(entity)
            .expect("authored anchor must spawn an Anchor component");
        assert_eq!((anchor.x, anchor.y), (0.0, -0.5));
    }

    fn entity_by_origin(world: &World, origin: &str) -> Entity {
        world
            .iter_entities()
            .find_map(|e| {
                let id = e.id();
                (world.get::<OriginId>(id).map(|o| o.0.as_str()) == Some(origin)).then_some(id)
            })
            .unwrap_or_else(|| panic!("entity with OriginId '{origin}' spawned"))
    }

    fn parent_origin(world: &World, entity: Entity) -> Option<String> {
        let parent = world.get::<ChildOf>(entity)?.0;
        world.get::<OriginId>(parent).map(|o| o.0.clone())
    }

    /// TASK-814 AC1/AC4 (conversion leg): `parent` links, typed
    /// layers, unknown top-level keys (`rig_studio`) and the raw
    /// placed-instances payload all survive the editor-JSON →
    /// `SceneAssetDocument` conversion instead of being emptied.
    #[test]
    fn conversion_preserves_parents_layers_rig_and_instances() {
        let doc = serde_json::json!({
            "version": "0.1",
            "scene_id": "s1",
            "name": "S1",
            "rig_studio": {"skeleton": {}},
            "layers": [{
                "kind": "scene_instance",
                "id": "layer-actors",
                "name": "Actors",
                "layer_kind": "actors",
                "order": 1,
                "instances": [{
                    "instance_id": "inst_layer1",
                    "asset_ref": "actors/hero",
                    "asset_version_seen": 3,
                    "id_map": {"hero_root": "inst_layer1_hero_root"}
                }]
            }],
            "instances": {
                "inst_1": {
                    "instance_id": "inst_1",
                    "asset_ref": "actors/hero",
                    "asset_version_seen": 2,
                    "id_map": {},
                    "component_overrides": [{
                        "target_local_id": "hero_root",
                        "component_type_id": "editor.Transform2D",
                        "field_path": ["translation", "x"],
                        "value": 9.0,
                        "status": "active"
                    }],
                    "orphaned_component_overrides": []
                }
            },
            "entities": [
                {"id": "root_a", "local_id": "root_a", "name": "RootA", "components": []},
                {"id": "hand_a", "local_id": "hand_a", "name": "Hand", "parent": "root_a",
                 "custom_note": "keep-me", "components": []}
            ]
        });
        let converted = scene_asset_from_editor_scene_json(&doc, "scenes/s1.scene.json");

        assert_eq!(converted.relationships.len(), 1);
        let rel = &converted.relationships[0];
        assert_eq!(rel.from_local_id.as_str(), "root_a");
        assert_eq!(rel.to_local_id.as_str(), "hand_a");
        assert!(matches!(
            rel.kind,
            editor_model::scene_asset::RelationshipKind::Child
        ));

        assert_eq!(converted.layers.len(), 1);
        assert!(matches!(
            converted.layers[0],
            editor_model::scene_asset::LevelLayer::SceneInstance(_)
        ));

        assert!(converted.extension_data.contains_key("rig_studio"));
        let instances = converted
            .extension_data
            .get("instances")
            .expect("instances preserved");
        assert_eq!(
            instances["inst_1"]["asset_ref"],
            serde_json::json!("actors/hero")
        );

        let hand = converted
            .entities
            .iter()
            .find(|e| e.local_id.as_str() == "hand_a")
            .expect("hand entity");
        assert_eq!(
            hand.extension_data.get("custom_note"),
            Some(&serde_json::json!("keep-me")),
            "unknown entity fields survive conversion verbatim"
        );
    }

    /// TASK-814 AC4: two roots with homonym children stay distinct
    /// through the loader composition — links resolve by origin id,
    /// children land under their own root, names never merge them.
    #[test]
    fn spawn_links_homonym_children_under_distinct_roots() {
        let doc: SceneAssetDocument = serde_json::from_str(
            r#"{
                "asset_id": "a",
                "logical_path": "x/y",
                "role": "level",
                "version": 1,
                "metadata": {},
                "entities": [
                    {"local_id": "root_a", "local_path": "root_a", "name": "RootA", "components": [], "extension_data": {}},
                    {"local_id": "root_b", "local_path": "root_b", "name": "RootB", "components": [], "extension_data": {}},
                    {"local_id": "hand_a", "local_path": "root_a/hand", "name": "Hand", "components": [], "extension_data": {}},
                    {"local_id": "hand_b", "local_path": "root_b/hand", "name": "Hand", "components": [], "extension_data": {}}
                ],
                "relationships": [
                    {"from_local_id": "root_a", "to_local_id": "hand_a", "kind": "child"},
                    {"from_local_id": "root_b", "to_local_id": "hand_b", "kind": "child"}
                ],
                "exposed_properties": [],
                "extension_data": {}
            }"#,
        )
        .unwrap();

        let mut world = World::new();
        let report = spawn_scene_asset(&mut world, &doc);
        assert_eq!(report.entity_count, 4);
        assert_eq!(report.child_relationship_count, 2);
        assert_eq!(report.dangling_relationship_count, 0);

        let hand_a = entity_by_origin(&world, "hand_a");
        let hand_b = entity_by_origin(&world, "hand_b");
        assert_ne!(hand_a, hand_b);
        assert_eq!(parent_origin(&world, hand_a).as_deref(), Some("root_a"));
        assert_eq!(parent_origin(&world, hand_b).as_deref(), Some("root_b"));
        // Both children really are named "Hand" — identity came from
        // origin ids, not names.
        assert_eq!(world.get::<Name>(hand_a).map(|n| n.as_str()), Some("Hand"));
        assert_eq!(world.get::<Name>(hand_b).map(|n| n.as_str()), Some("Hand"));
    }

    /// TASK-814 AC1: an element authored hidden stays hidden in the
    /// spawned World (`Visibility::Hidden`), a visible one does not.
    #[test]
    fn spawn_hides_hidden_entities() {
        let doc: SceneAssetDocument = serde_json::from_str(
            r#"{
                "asset_id": "a",
                "logical_path": "x/y",
                "role": "level",
                "version": 1,
                "metadata": {},
                "entities": [
                    {"local_id": "shown", "local_path": "shown", "name": "Shown",
                     "components": [{"type_id": "editor.Visible", "values": {"visible": true}}],
                     "extension_data": {}},
                    {"local_id": "secret", "local_path": "secret", "name": "Secret",
                     "components": [{"type_id": "editor.Visible", "values": {"visible": false}}],
                     "extension_data": {}}
                ],
                "relationships": [],
                "exposed_properties": [],
                "extension_data": {}
            }"#,
        )
        .unwrap();

        let mut world = World::new();
        let report = spawn_scene_asset(&mut world, &doc);
        assert_eq!(report.hidden_entity_count, 1);

        let secret = entity_by_origin(&world, "secret");
        assert_eq!(
            world.get::<Visibility>(secret),
            Some(&Visibility::Hidden),
            "hidden element must spawn hidden"
        );
        assert_eq!(
            world.get::<Visible>(secret),
            Some(&Visible(false)),
            "simulation mirror is preserved alongside"
        );
        let shown = entity_by_origin(&world, "shown");
        assert_ne!(world.get::<Visibility>(shown), Some(&Visibility::Hidden));
    }

    /// TASK-814 AC3 (loader leg): dangling `Child` links and
    /// `Custom` relationships are counted losses — a spawn that
    /// loses links never presents as a clean success.
    #[test]
    fn spawn_counts_dangling_and_custom_relationships() {
        let doc: SceneAssetDocument = serde_json::from_str(
            r#"{
                "asset_id": "a",
                "logical_path": "x/y",
                "role": "level",
                "version": 1,
                "metadata": {},
                "entities": [
                    {"local_id": "root", "local_path": "root", "name": "Root", "components": [], "extension_data": {}}
                ],
                "relationships": [
                    {"from_local_id": "root", "to_local_id": "ghost", "kind": "child"},
                    {"from_local_id": "root", "to_local_id": "root", "kind": {"custom": "targets"}}
                ],
                "exposed_properties": [],
                "extension_data": {}
            }"#,
        )
        .unwrap();

        let mut world = World::new();
        let report = spawn_scene_asset(&mut world, &doc);
        assert_eq!(report.dangling_relationship_count, 1);
        assert_eq!(report.custom_relationship_count, 1);
        assert_eq!(report.child_relationship_count, 0);
    }

    /// TASK-814 AC4: losses are identified by field *before*
    /// conversion/spawn — layers, relationships, identity,
    /// overrides and unsupported components each with their route.
    #[test]
    fn audit_reports_field_losses_before_spawn() {
        let doc = serde_json::json!({
            "version": "0.1",
            "scene_id": "audit",
            "name": "Audit",
            "rig_studio": {"skeleton": {}},
            "instances": {
                "inst_9": {
                    "instance_id": "inst_9",
                    "asset_ref": "actors/hero",
                    "asset_version_seen": 1,
                    "id_map": {},
                    "component_overrides": [],
                    "orphaned_component_overrides": [{
                        "target_local_id": "gone",
                        "component_type_id": "editor.Name",
                        "field_path": ["name"],
                        "value": "x",
                        "status": "orphaned"
                    }]
                }
            },
            "entities": [
                {"id": "root", "local_id": "root", "name": "Root",
                 "components": [
                     {"type_id": "editor.Name", "values": {"name": "Root"}},
                     {"type_id": "mystery.Bar", "values": {}}
                 ]},
                {"id": "root", "local_id": "root", "name": "RootAgain", "components": []},
                {"id": "orphan", "local_id": "orphan", "name": "Orphan", "parent": "missing_parent", "components": []}
            ]
        });

        let losses = audit_editor_scene_json_losses(&doc);
        let by_field: std::collections::BTreeMap<String, LossImpact> =
            losses.iter().map(|l| (l.field.clone(), l.impact)).collect();

        assert_eq!(
            by_field.get("identity.duplicate_local_id:root"),
            Some(&LossImpact::MandatoryBehavior)
        );
        assert_eq!(
            by_field.get("entities[orphan].parent"),
            Some(&LossImpact::MandatoryBehavior),
            "dangling parent identified at its JSON route: {losses:?}"
        );
        assert_eq!(
            by_field.get("instances[inst_9]"),
            Some(&LossImpact::MandatoryBehavior)
        );
        let instance_loss = losses
            .iter()
            .find(|l| l.field == "instances[inst_9]")
            .expect("instance loss");
        assert!(
            instance_loss.detail.contains("1 orphaned"),
            "orphaned overrides are named in the instance loss: {}",
            instance_loss.detail
        );
        assert_eq!(
            by_field.get("rig_studio"),
            Some(&LossImpact::VisualDegradation)
        );
        assert_eq!(
            by_field.get("components.unsupported:mystery.Bar"),
            Some(&LossImpact::MandatoryBehavior)
        );
    }

    /// TASK-814 AC3 (loader leg): the supported-type list the audit
    /// uses is exactly what the spawn translates — every supported
    /// type spawns unskipped, the one unsupported type is reported
    /// by both the audit and the spawn report (an empty success
    /// from lost components never counts).
    #[test]
    fn audit_supported_list_matches_spawn_skips() {
        let doc: SceneAssetDocument = serde_json::from_str(
            r#"{
                "asset_id": "a",
                "logical_path": "x/y",
                "role": "level",
                "version": 1,
                "metadata": {},
                "entities": [{
                    "local_id": "e1",
                    "local_path": "e1",
                    "name": "E",
                    "components": [
                        {"type_id": "editor.Name", "values": {"name": "E"}},
                        {"type_id": "editor.Transform2D", "values": {}},
                        {"type_id": "editor.Sprite2D", "values": {"color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}},
                        {"type_id": "editor.Visible", "values": {"visible": true}},
                        {"type_id": "game.PlayerController", "values": {}},
                        {"type_id": "game.EnemyPatrol", "values": {}},
                        {"type_id": "game.PlatformProfile", "values": {}},
                        {"type_id": "game.PlatformCollider", "values": {}},
                        {"type_id": "mystery.Bar", "values": {}}
                    ],
                    "extension_data": {}
                }],
                "relationships": [],
                "exposed_properties": [],
                "extension_data": {}
            }"#,
        )
        .unwrap();

        for supported in LOADER_SUPPORTED_TYPE_IDS {
            assert!(
                !audit_scene_asset_losses(&doc)
                    .iter()
                    .any(|l| l.field == format!("components.unsupported:{supported}")),
                "'{supported}' must be audit-supported"
            );
        }

        let mut world = World::new();
        let report = spawn_scene_asset(&mut world, &doc);
        assert_eq!(
            report.skipped_type_ids,
            vec![editor_model::schema::ComponentTypeId::new("mystery.Bar")],
            "only the unsupported type is skipped by the spawn"
        );
        assert!(
            audit_scene_asset_losses(&doc)
                .iter()
                .any(|l| l.field == "components.unsupported:mystery.Bar"),
            "audit and spawn agree on the loss"
        );
    }
}
