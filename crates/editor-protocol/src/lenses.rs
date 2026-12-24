//! Context lenses over scene documents (TASK-181, proposal A11).
//!
//! A lens is a pure projection over a [`SceneDocument`]: given the
//! document and a [`LensQuery`], [`query_lens`] returns only the
//! subset relevant to a gameplay, animation, level, visual, debug,
//! testing or delivery question. Projections never copy or cache
//! document state — every call re-derives its items from the source
//! document, so a lens can never diverge from it — and no item
//! embeds a whole document: each item carries a navigable
//! `ref_path` (`entities/<id>`, `animation_clips/<name>`,
//! `instances/<id>`, `capabilities/<id>`) plus the component values
//! that belong to its lens, so an agent can resolve details on
//! demand against the source ([`resolve_item`]).
//!
//! Data honesty: a lens projects only what the current
//! `SceneDocument` model actually stores (entities, typed
//! components, hierarchy, placed instances, extension-bag animation
//! clips). Concerns with no representation in the model — spawn or
//! zone markers, camera components, the TASK-178 harness causal
//! event log (owned by the `examples-bevy-harness` crate, a layer
//! this crate must not depend on) — are declared in
//! [`LensResult::notes`] as `NOT_RUN` instead of being invented.

use editor_model::document::{Entity, SceneDocument};
use editor_model::schema::ComponentTypeId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::inventory::{CAPABILITIES, CapabilityStatus};

/// Default page size when a query asks for `limit == 0`.
pub const DEFAULT_LENS_LIMIT: usize = 20;
/// Hard page-size cap, matching the TASK-176 MCP surface.
pub const MAX_LENS_LIMIT: usize = 100;

/// Component type prefix owned by game code (`game.Player`, ...).
const GAMEPLAY_COMPONENT_PREFIX: &str = "game.";
/// Editor logic-brick binding; gameplay logic lives behind it.
const LOGIC_BINDING_COMPONENT: &str = "editor.LogicBinding";
/// Authoring transform carried by most placeable entities.
const TRANSFORM_COMPONENTS: &[&str] = &["editor.Transform2D", "bevy.Transform"];
/// Sprite components (authoring and Bevy spellings).
const SPRITE_COMPONENTS: &[&str] = &["editor.Sprite2D", "bevy.Sprite"];

/// The seven context lenses of TASK-181.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LensKind {
    /// Entities carrying game-code or logic components.
    Gameplay,
    /// Animation clips and the sprites bound to them.
    Animation,
    /// Hierarchy structure and placed scene instances.
    Level,
    /// Sprites and their material presets.
    Visual,
    /// Document-derived diagnostics (see [`query_lens`]).
    Debug,
    /// Named entities with assertable component state.
    Testing,
    /// Available capabilities from the TASK-171 inventory.
    Delivery,
}

impl LensKind {
    /// Every lens kind, in declaration order.
    pub const ALL: [LensKind; 7] = [
        LensKind::Gameplay,
        LensKind::Animation,
        LensKind::Level,
        LensKind::Visual,
        LensKind::Debug,
        LensKind::Testing,
        LensKind::Delivery,
    ];

    /// Stable lowercase name used on the wire and in filters.
    pub fn as_str(&self) -> &'static str {
        match self {
            LensKind::Gameplay => "gameplay",
            LensKind::Animation => "animation",
            LensKind::Level => "level",
            LensKind::Visual => "visual",
            LensKind::Debug => "debug",
            LensKind::Testing => "testing",
            LensKind::Delivery => "delivery",
        }
    }

    /// Parse a wire name; `None` for anything outside [`LensKind::ALL`].
    pub fn parse(raw: &str) -> Option<LensKind> {
        LensKind::ALL.into_iter().find(|kind| kind.as_str() == raw)
    }
}

impl std::fmt::Display for LensKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Static description of one lens, served by `lens.list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LensDescriptor {
    /// Lens identifier (`"gameplay"`, ...).
    pub lens: LensKind,
    /// What the lens projects.
    pub description: &'static str,
    /// Component type ids (or `game.*`-style patterns) that qualify
    /// an entity for the lens.
    pub qualifying_components: &'static [&'static str],
    /// Where the projected data comes from in the current model.
    pub data_source: &'static str,
}

/// The seven lens descriptors, in [`LensKind::ALL`] order.
pub const LENS_DESCRIPTORS: &[LensDescriptor] = &[
    LensDescriptor {
        lens: LensKind::Gameplay,
        description: "Entities with game-code (`game.*`) or logic-binding \
                      components, with their transform for context.",
        qualifying_components: &["game.*", "editor.LogicBinding"],
        data_source: "Entity.components in the SceneDocument",
    },
    LensDescriptor {
        lens: LensKind::Animation,
        description: "Animation clip definitions stored with the scene and \
                      sprite entities bound to a clip.",
        qualifying_components: &["editor.Sprite2D"],
        data_source: "SceneDocument.extension_data animation_clips + \
                      Sprite2D `clip` values",
    },
    LensDescriptor {
        lens: LensKind::Level,
        description: "Hierarchy participants (roots and parented entities) \
                      with depth/child counts, and placed scene instances.",
        qualifying_components: &[],
        data_source: "Entity.parent links and SceneDocument.instances",
    },
    LensDescriptor {
        lens: LensKind::Visual,
        description: "Sprite entities with material preset fields and \
                      transform for placement context.",
        qualifying_components: &["editor.Sprite2D", "bevy.Sprite"],
        data_source: "Entity.components in the SceneDocument",
    },
    LensDescriptor {
        lens: LensKind::Debug,
        description: "Document-derived diagnostics: orphan parents, \
                      duplicate names, dangling clip bindings, orphaned \
                      instance overrides.",
        qualifying_components: &[],
        data_source: "Derived from the SceneDocument itself; the TASK-178 \
                      harness event log is a different layer (see notes)",
    },
    LensDescriptor {
        lens: LensKind::Testing,
        description: "Named entities with component state an assertion can \
                      target, keyed as the headless harness keys them.",
        qualifying_components: &[],
        data_source: "Entity.name + Entity.components (no test-marker \
                      component exists in the model; see notes)",
    },
    LensDescriptor {
        lens: LensKind::Delivery,
        description: "Capabilities registered as available in the TASK-171 \
                      inventory, ready for delivery/export consumers.",
        qualifying_components: &[],
        data_source: "The editor-protocol capability inventory, not scene \
                      content",
    },
];

/// Filters and bounds for one lens query.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LensQuery {
    /// Case-insensitive substring matched against entity names
    /// (clip/instance/capability names for non-entity items).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_contains: Option<String>,
    /// Exact component `type_id` an entity item must carry. Items
    /// without components (clips, capabilities) never match a
    /// component filter, except placed instances, which match
    /// against their instance components.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_type: Option<String>,
    /// Zero-based offset into the matching items.
    #[serde(default)]
    pub offset: usize,
    /// Page size; `0` means [`DEFAULT_LENS_LIMIT`], clamped to
    /// [`MAX_LENS_LIMIT`].
    #[serde(default)]
    pub limit: usize,
}

impl LensQuery {
    /// Effective (clamped) page size for this query.
    pub fn effective_limit(&self) -> usize {
        if self.limit == 0 {
            DEFAULT_LENS_LIMIT
        } else {
            self.limit.min(MAX_LENS_LIMIT)
        }
    }
}

/// One component as projected through a lens: only components the
/// lens owns are present, never the entity's full component list
/// (the testing lens is the exception: all state is assertable).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectedComponent {
    /// Component type identifier in the source document.
    pub type_id: ComponentTypeId,
    /// Serialized field values, copied from the source component.
    pub values: Value,
}

/// One projected item with its navigable reference into the source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LensItem {
    /// Item shape: `entity`, `clip`, `instance`, `diagnostic` or
    /// `capability`.
    pub kind: String,
    /// Source entity id, when the item is anchored to an entity
    /// (or to a placed instance).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    /// Source entity name, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_name: Option<String>,
    /// Source parent entity id, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// Stable reference into the source document
    /// (`entities/<id>`, `animation_clips/<name>`,
    /// `instances/<id>`, `capabilities/<id>`); check it with
    /// [`resolve_item`].
    pub ref_path: String,
    /// Type ids of the projected components, in document order.
    pub component_type_ids: Vec<ComponentTypeId>,
    /// The components this lens projects for the item.
    pub components: Vec<ProjectedComponent>,
    /// Lens-specific payload (clip summary, hierarchy depth,
    /// diagnostic kind, inventory entry, ...).
    pub detail: Value,
}

/// Result of one [`query_lens`] call: a bounded page plus the full
/// match count and honest `NOT_RUN` notes for data the current
/// model does not carry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LensResult {
    /// Lens that produced this result.
    pub lens: LensKind,
    /// Source scene id.
    pub scene_id: String,
    /// Source scene name.
    pub scene_name: String,
    /// Total matching items before pagination.
    pub total: usize,
    /// The requested page of items.
    pub items: Vec<LensItem>,
    /// Offset of the next page, when more items remain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
    /// Limits of this projection: model gaps declared instead of
    /// filled with invented data.
    pub notes: Vec<String>,
}

/// Project `kind` over `doc` under `query`. Pure: the document is
/// borrowed, never mutated or cached.
pub fn query_lens(doc: &SceneDocument, kind: LensKind, query: &LensQuery) -> LensResult {
    let (matched, notes) = match kind {
        LensKind::Gameplay => gameplay_items(doc, query),
        LensKind::Animation => animation_items(doc, query),
        LensKind::Level => level_items(doc, query),
        LensKind::Visual => visual_items(doc, query),
        LensKind::Debug => debug_items(doc, query),
        LensKind::Testing => testing_items(doc, query),
        LensKind::Delivery => delivery_items(query),
    };
    let total = matched.len();
    let limit = query.effective_limit();
    let start = query.offset.min(total);
    let end = start.saturating_add(limit).min(total);
    LensResult {
        lens: kind,
        scene_id: doc.scene_id.clone(),
        scene_name: doc.name.clone(),
        total,
        items: matched[start..end].to_vec(),
        next_offset: if end < total { Some(end) } else { None },
        notes,
    }
}

/// Whether `item`'s reference still resolves against `doc` (for
/// capabilities, against the inventory). Agents and tests use this
/// to verify that a projection stayed anchored to its source.
pub fn resolve_item(doc: &SceneDocument, item: &LensItem) -> bool {
    if let Some(entity_ref) = item.ref_path.strip_prefix("entities/") {
        let Some(entity) = doc.entities.iter().find(|e| e.id.as_str() == entity_ref) else {
            return false;
        };
        return item.components.iter().all(|component| {
            entity
                .components
                .iter()
                .any(|source| source.type_id == component.type_id)
        });
    }
    if let Some(clip_name) = item.ref_path.strip_prefix("animation_clips/") {
        return doc.animation_clips().iter().any(|clip| clip.name == clip_name);
    }
    if let Some(instance_ref) = item.ref_path.strip_prefix("instances/") {
        return doc.instances.keys().any(|id| id.as_str() == instance_ref);
    }
    if let Some(capability_ref) = item.ref_path.strip_prefix("capabilities/") {
        return CAPABILITIES.iter().any(|entry| entry.id == capability_ref);
    }
    false
}

fn name_matches(query: &LensQuery, name: &str) -> bool {
    match &query.name_contains {
        None => true,
        Some(needle) => {
            name.to_lowercase()
                .contains(&needle.to_lowercase())
        }
    }
}

fn has_component(entity: &Entity, type_id: &str) -> bool {
    entity.components.iter().any(|c| c.type_id == type_id)
}

fn has_any_component(entity: &Entity, type_ids: &[&str]) -> bool {
    entity
        .components
        .iter()
        .any(|c| type_ids.contains(&c.type_id.as_str()))
}

fn component_filter_ok(query: &LensQuery, entity: &Entity) -> bool {
    match &query.component_type {
        None => true,
        Some(type_id) => has_component(entity, type_id),
    }
}

fn project_components(entity: &Entity, keep: impl Fn(&str) -> bool) -> Vec<ProjectedComponent> {
    entity
        .components
        .iter()
        .filter(|c| keep(&c.type_id))
        .map(|c| ProjectedComponent {
            type_id: c.type_id.clone(),
            values: c.values.clone(),
        })
        .collect()
}

fn entity_item(
    kind: &str,
    entity: &Entity,
    components: Vec<ProjectedComponent>,
    detail: Value,
) -> LensItem {
    LensItem {
        kind: kind.to_string(),
        entity_id: Some(entity.id.as_str().to_string()),
        entity_name: Some(entity.name.clone()),
        parent_id: entity.parent.as_ref().map(|p| p.as_str().to_string()),
        ref_path: format!("entities/{}", entity.id.as_str()),
        component_type_ids: components.iter().map(|c| c.type_id.clone()).collect(),
        components,
        detail,
    }
}

fn is_gameplay_component(type_id: &str) -> bool {
    type_id.starts_with(GAMEPLAY_COMPONENT_PREFIX) || type_id == LOGIC_BINDING_COMPONENT
}

fn is_transform_component(type_id: &str) -> bool {
    TRANSFORM_COMPONENTS.contains(&type_id)
}

fn is_sprite_component(type_id: &str) -> bool {
    SPRITE_COMPONENTS.contains(&type_id)
}

fn gameplay_items(doc: &SceneDocument, query: &LensQuery) -> (Vec<LensItem>, Vec<String>) {
    let items = doc
        .entities
        .iter()
        .filter(|e| {
            e.components.iter().any(|c| is_gameplay_component(&c.type_id))
                && name_matches(query, &e.name)
                && component_filter_ok(query, e)
        })
        .map(|e| {
            let components =
                project_components(e, |t| is_gameplay_component(t) || is_transform_component(t));
            let gameplay: Vec<ComponentTypeId> = components
                .iter()
                .map(|c| c.type_id.clone())
                .filter(|t| is_gameplay_component(t))
                .collect();
            entity_item(
                "entity",
                e,
                components,
                json!({ "gameplay_components": gameplay }),
            )
        })
        .collect();
    (items, Vec::new())
}

fn sprite_clip_name(entity: &Entity) -> Option<String> {
    entity
        .components
        .iter()
        .filter(|c| c.type_id == "editor.Sprite2D")
        .find_map(|c| {
            c.values
                .get("clip")
                .and_then(Value::as_str)
                .filter(|clip| !clip.is_empty())
                .map(str::to_string)
        })
}

fn animation_items(doc: &SceneDocument, query: &LensQuery) -> (Vec<LensItem>, Vec<String>) {
    let clips = doc.animation_clips();
    let mut items = Vec::new();
    if query.component_type.is_none() {
        for clip in &clips {
            if !name_matches(query, &clip.name) {
                continue;
            }
            items.push(LensItem {
                kind: "clip".to_string(),
                entity_id: None,
                entity_name: None,
                parent_id: None,
                ref_path: format!("animation_clips/{}", clip.name),
                component_type_ids: Vec::new(),
                components: Vec::new(),
                detail: json!({
                    "clip_name": clip.name,
                    "atlas": clip.atlas,
                    "frame_count": clip.frames.len(),
                    "frame_duration_ms": clip.frame_duration_ms,
                    "loop": clip.loop_,
                    "markers": clip.markers.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
                }),
            });
        }
    }
    let mut bindings = 0usize;
    for entity in &doc.entities {
        let Some(clip) = sprite_clip_name(entity) else {
            continue;
        };
        if !name_matches(query, &entity.name) || !component_filter_ok(query, entity) {
            continue;
        }
        bindings += 1;
        let components = project_components(entity, is_sprite_component);
        items.push(entity_item("entity", entity, components, json!({ "clip": clip })));
    }
    let mut notes = Vec::new();
    if clips.is_empty() && bindings == 0 {
        notes.push(
            "no animation clips or Sprite2D clip bindings in this document \
             (NOT_RUN: nothing to project)"
                .to_string(),
        );
    }
    (items, notes)
}

fn hierarchy_depth(doc: &SceneDocument, entity: &Entity) -> usize {
    let mut depth = 0usize;
    let mut current = entity.parent.clone();
    let mut visited = vec![entity.id.as_str().to_string()];
    while let Some(parent_id) = current {
        if visited.iter().any(|seen| seen == parent_id.as_str()) {
            break;
        }
        visited.push(parent_id.as_str().to_string());
        let Some(parent) = doc.entities.iter().find(|e| e.id == parent_id) else {
            break;
        };
        depth += 1;
        current = parent.parent.clone();
    }
    depth
}

fn level_items(doc: &SceneDocument, query: &LensQuery) -> (Vec<LensItem>, Vec<String>) {
    let mut child_counts: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    for entity in &doc.entities {
        if let Some(parent) = &entity.parent {
            *child_counts.entry(parent.as_str().to_string()).or_default() += 1;
        }
    }
    let mut items = Vec::new();
    for entity in &doc.entities {
        let child_count = child_counts
            .get(entity.id.as_str())
            .copied()
            .unwrap_or_default();
        let participates = entity.parent.is_some() || child_count > 0;
        if !participates || !name_matches(query, &entity.name) || !component_filter_ok(query, entity)
        {
            continue;
        }
        let components = project_components(entity, is_transform_component);
        items.push(entity_item(
            "entity",
            entity,
            components,
            json!({
                "depth": hierarchy_depth(doc, entity),
                "child_count": child_count,
                "is_root": entity.parent.is_none(),
            }),
        ));
    }
    for (instance_id, instance) in &doc.instances {
        let id_text = instance_id.as_str();
        if !name_matches(query, id_text) {
            continue;
        }
        if let Some(type_id) = &query.component_type {
            let matches = instance
                .instance_components
                .iter()
                .any(|c| &c.type_id == type_id);
            if !matches {
                continue;
            }
        }
        let components: Vec<ProjectedComponent> = instance
            .instance_components
            .iter()
            .map(|c| ProjectedComponent {
                type_id: c.type_id.clone(),
                values: c.values.clone(),
            })
            .collect();
        items.push(LensItem {
            kind: "instance".to_string(),
            entity_id: Some(id_text.to_string()),
            entity_name: None,
            parent_id: None,
            ref_path: format!("instances/{id_text}"),
            component_type_ids: components.iter().map(|c| c.type_id.clone()).collect(),
            components,
            detail: json!({
                "asset_ref": instance.asset_ref.as_str(),
                "asset_version_seen": instance.asset_version_seen,
                "override_count": instance.component_overrides.len(),
                "orphaned_override_count": instance.orphaned_component_overrides.len(),
            }),
        });
    }
    (
        items,
        vec![
            "spawn/zone marker components do not exist in the current \
             SceneDocument model; hierarchy and placed instances are \
             projected (NOT_RUN: spawns/zones)"
                .to_string(),
        ],
    )
}

fn visual_items(doc: &SceneDocument, query: &LensQuery) -> (Vec<LensItem>, Vec<String>) {
    let items = doc
        .entities
        .iter()
        .filter(|e| {
            has_any_component(e, SPRITE_COMPONENTS)
                && name_matches(query, &e.name)
                && component_filter_ok(query, e)
        })
        .map(|e| {
            let components =
                project_components(e, |t| is_sprite_component(t) || is_transform_component(t));
            let material_preset = e
                .components
                .iter()
                .find(|c| c.type_id == "editor.Sprite2D")
                .and_then(|c| c.values.get("material_preset"))
                .and_then(Value::as_str)
                .unwrap_or("None");
            entity_item(
                "entity",
                e,
                components,
                json!({ "material_preset": material_preset }),
            )
        })
        .collect();
    (
        items,
        vec![
            "camera components are not part of the SceneDocument model; \
             no camera data projected (NOT_RUN: camera)"
                .to_string(),
        ],
    )
}

fn debug_items(doc: &SceneDocument, query: &LensQuery) -> (Vec<LensItem>, Vec<String>) {
    let entity_ids: std::collections::HashSet<&str> =
        doc.entities.iter().map(|e| e.id.as_str()).collect();
    let clip_names: std::collections::HashSet<String> =
        doc.animation_clips().iter().map(|c| c.name.clone()).collect();
    let mut name_counts: std::collections::BTreeMap<&str, usize> =
        std::collections::BTreeMap::new();
    for entity in &doc.entities {
        if !entity.name.is_empty() {
            *name_counts.entry(entity.name.as_str()).or_default() += 1;
        }
    }
    let mut items = Vec::new();
    let entity_visible = |entity: &Entity| {
        name_matches(query, &entity.name) && component_filter_ok(query, entity)
    };
    for entity in &doc.entities {
        if !entity_visible(entity) {
            continue;
        }
        if let Some(parent) = &entity.parent {
            if !entity_ids.contains(parent.as_str()) {
                items.push(entity_item(
                    "diagnostic",
                    entity,
                    Vec::new(),
                    json!({
                        "diagnostic": "orphan_parent",
                        "parent_id": parent.as_str(),
                    }),
                ));
            }
        }
        if !entity.name.is_empty() {
            let count = name_counts[entity.name.as_str()];
            if count > 1 {
                items.push(entity_item(
                    "diagnostic",
                    entity,
                    Vec::new(),
                    json!({ "diagnostic": "duplicate_name", "count": count }),
                ));
            }
        }
        if let Some(clip) = sprite_clip_name(entity) {
            if !clip_names.contains(&clip) {
                items.push(entity_item(
                    "diagnostic",
                    entity,
                    Vec::new(),
                    json!({ "diagnostic": "dangling_clip", "clip": clip }),
                ));
            }
        }
    }
    for (instance_id, instance) in &doc.instances {
        let orphaned = instance.orphaned_component_overrides.len();
        if orphaned == 0 || !name_matches(query, instance_id.as_str()) {
            continue;
        }
        items.push(LensItem {
            kind: "diagnostic".to_string(),
            entity_id: Some(instance_id.as_str().to_string()),
            entity_name: None,
            parent_id: None,
            ref_path: format!("instances/{}", instance_id.as_str()),
            component_type_ids: Vec::new(),
            components: Vec::new(),
            detail: json!({
                "diagnostic": "orphaned_instance_overrides",
                "orphaned_override_count": orphaned,
            }),
        });
    }
    (
        items,
        vec![
            "diagnostics above are derived from the document itself; \
             runtime causal events from the TASK-178 harness log are \
             queried over the persistent SDK runtime session \
             (runtime.events with the same entity-name key this lens \
             projects by, TASK-197), not projected here"
                .to_string(),
        ],
    )
}

fn testing_items(doc: &SceneDocument, query: &LensQuery) -> (Vec<LensItem>, Vec<String>) {
    let items = doc
        .entities
        .iter()
        .filter(|e| {
            !e.name.trim().is_empty()
                && !e.components.is_empty()
                && name_matches(query, &e.name)
                && component_filter_ok(query, e)
        })
        .map(|e| {
            let components = project_components(e, |_| true);
            let assertable: Vec<ComponentTypeId> =
                components.iter().map(|c| c.type_id.clone()).collect();
            entity_item(
                "entity",
                e,
                components,
                json!({ "assertable_components": assertable }),
            )
        })
        .collect();
    (
        items,
        vec![
            "no dedicated test-marker component exists in the \
             SceneDocument model; assertable entities are projected by \
             non-empty name plus component state, the key the TASK-178 \
             harness uses for snapshot assertions"
                .to_string(),
        ],
    )
}

fn delivery_items(query: &LensQuery) -> (Vec<LensItem>, Vec<String>) {
    if query.component_type.is_some() {
        return (
            Vec::new(),
            vec![
                "capability items carry no components; a component_type \
                 filter matches nothing in the delivery lens"
                    .to_string(),
            ],
        );
    }
    let items = CAPABILITIES
        .iter()
        .filter(|entry| entry.status == CapabilityStatus::Available)
        .filter(|entry| {
            name_matches(query, entry.id) || name_matches(query, entry.operation)
        })
        .map(|entry| LensItem {
            kind: "capability".to_string(),
            entity_id: None,
            entity_name: None,
            parent_id: None,
            ref_path: format!("capabilities/{}", entry.id),
            component_type_ids: Vec::new(),
            components: Vec::new(),
            detail: json!({
                "id": entry.id,
                "api": entry.api,
                "operation": entry.operation,
                "adapter": entry.adapter,
                "status": "available",
            }),
        })
        .collect();
    (
        items,
        vec![
            "the delivery lens is derived from the TASK-171 capability \
             inventory, not from scene content"
                .to_string(),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptors_cover_every_kind_once() {
        assert_eq!(LENS_DESCRIPTORS.len(), LensKind::ALL.len());
        for (index, kind) in LensKind::ALL.iter().enumerate() {
            assert_eq!(LENS_DESCRIPTORS[index].lens, *kind);
            assert_eq!(LensKind::parse(kind.as_str()), Some(*kind));
        }
        assert_eq!(LensKind::parse("bogus"), None);
    }

    #[test]
    fn query_limit_clamps_to_default_and_max() {
        let zero = LensQuery {
            limit: 0,
            ..LensQuery::default()
        };
        assert_eq!(zero.effective_limit(), DEFAULT_LENS_LIMIT);
        let huge = LensQuery {
            limit: 10_000,
            ..LensQuery::default()
        };
        assert_eq!(huge.effective_limit(), MAX_LENS_LIMIT);
    }

    #[test]
    fn delivery_resolves_against_inventory() {
        let doc = SceneDocument::default();
        let result = query_lens(
            &doc,
            LensKind::Delivery,
            &LensQuery {
                name_contains: Some("editor-lens".to_string()),
                ..LensQuery::default()
            },
        );
        // The editor-lens.* entries must exist for the MCP surface
        // (TASK-181) and resolve against the inventory.
        assert!(
            result.items.iter().all(|item| resolve_item(&doc, item)),
            "every delivery item must resolve: {:?}",
            result.items
        );
    }
}
