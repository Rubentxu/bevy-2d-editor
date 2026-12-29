//! Semantic authoring operations for the native service (TASK-192).
//!
//! Typed entity/component/instance operations over a stored scene and
//! Scene Asset operations (create, binary import, add entity, tile
//! paint/erase) over stored asset documents. Clients (CLI, TS SDK)
//! send one operation — never the whole document — and the service
//! read-modify-writes the stored bytes itself under the optimistic
//! revision guard of [`SceneService::save`].
//!
//! Semantics mirror the GUI dispatcher (`editor-bevy` `processor.rs`
//! for scene commands, `editor_model::asset_operation_log::apply` for
//! asset commands) operation by operation: identical document results
//! (schema-default materialization, `editor.Sprite2D` material keys,
//! delete reparents children to root, remove-component no-op when
//! absent, single-root placement gate, `inst_<id>_<local>` id map).
//! The processor itself lives in `editor-bevy` (Bevy-linked), which
//! this crate must not depend on (H1.4), so the scene-command arms are
//! re-expressed here over `editor-model` types; the asset-command arm
//! calls the model's own `apply` directly.
//!
//! Concurrency: every mutation reads the current bytes, applies the
//! operation to the parsed document, then writes with
//! `replace_if_revision` guarded by the revision read at operation
//! start — or by the caller's `expected_revision` when supplied. A
//! document changed by anyone else between read and write therefore
//! fails with `revision_conflict`; there is no silent overwrite.
//!
//! Error mapping onto the shared [`SemanticError`] codes:
//! missing entity/instance/asset/layer/tile → `not_found`;
//! duplicate entity/instance/asset path → `already_exists`;
//! unknown schema, missing field, reparent cycle, empty/multi-root
//! placement, asset-command validation → `invalid_input` (the GUI
//! surfaces the same rejections as command-error strings).
//!
//! Component cardinality (TASK-506): the singleton-per-`type_id`
//! rule is the shared pure policy in `editor_model::command`,
//! identical to the GUI processor's. A duplicate high or an
//! ambiguous legacy destination rejects with that policy's typed
//! cause carried verbatim as the `invalid_input` message, and the
//! stored document and revision stay untouched. The one
//! deliberate application-layer difference is multi-edit owner
//! pre-filtering (see `set_component_field_on_multiple`).

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use editor_model::asset_operation_log::{AssetCommand, AssetCommandError};
use editor_model::component::ComponentInstance;
use editor_model::document::{Entity, SceneDocument};
use editor_model::entity_template::{
    EntityTemplate, EntityTemplateError, entity_templates, resolve_entity_template,
};
use editor_model::graph_kernel::{Graph, SceneAssetDialect, roots};
use editor_model::hierarchy::{ReparentError, check_reparent};
use editor_model::ids::{LayerId, LocalId, StableId};
use editor_model::ports::{ProjectStore as _, ReconcileBase};
use editor_model::project_metadata::ProjectMetadata;
use editor_model::scene_asset::{
    AssetReference, SceneAssetDocument, SceneAssetEntity, SceneAssetRole,
};
use editor_model::scene_asset_catalog::{
    SceneAssetCatalogEntry, mint_asset_id, normalize_logical_path, random_hex_8,
    validate_logical_path,
};
use editor_model::scene_instance::SceneInstance;
use editor_model::schema::{ComponentSchema, ComponentTypeId};
use editor_model::sprite_material::{SPRITE2D_TYPE_ID, ensure_sprite_material_fields};
use serde::Serialize;
use serde_json::{Value, json};

use crate::adapters::filesystem::{ReplaceOutcome, SystemClock};
use crate::ports::project_store::StoreEntry;
use crate::scene_service::{SceneInfo, SceneService, SemanticError, canonical_scene_bytes};

/// MIME allowlist for binary asset import, mirroring the GUI bridge
/// (`editor-bevy` `asset_files::SUPPORTED_MIMES`): texture images only.
const SUPPORTED_MIMES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/svg+xml",
];

/// Directory holding imported binary assets (mirrors `RESOURCE_DIR`).
const RESOURCE_DIR: &str = "resources";
/// Directory holding Scene Asset bodies (mirrors `ASSETS_DIR`, ADR-0008).
const ASSETS_DIR: &str = "assets";
/// Directory holding user component schemas (mirrors `SCHEMAS_DIR`).
const SCHEMAS_DIR: &str = "schemas";
/// Project metadata file holding the Scene Asset catalog (ADR-0008).
pub(crate) const PROJECT_FILE: &str = "project.json";

/// Result of a binary asset import: mirrors the GUI `AssetFile`
/// (`{id, path, name, kind, mime_type, size_bytes}` the bridge returns).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssetFileInfo {
    /// Opaque stable identifier (equals the in-resources path).
    pub id: String,
    /// Path relative to `resources/` (equals `id`).
    pub path: String,
    /// Human-facing file name (the import `name` argument).
    pub name: String,
    /// Asset kind; binary imports are textures today.
    pub kind: &'static str,
    /// Declared MIME type, as accepted.
    pub mime_type: String,
    /// Stored byte length.
    pub size_bytes: u64,
}

/// Identity summary of one stored Scene Asset body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SceneAssetInfo {
    /// Stable asset identifier minted/stored in the body and catalog.
    pub asset_id: String,
    /// Normalized logical project path.
    pub logical_path: String,
    /// Store path of the body (`assets/<logical>.asset.json`).
    pub path: String,
    /// SHA-256 hex digest of the stored body bytes.
    pub revision: String,
    /// Role discriminator (snake_case wire form).
    pub role: &'static str,
    /// Body version.
    pub version: u32,
    /// Number of entities defined in the body.
    pub entity_count: usize,
    /// Stored byte length.
    pub size_bytes: usize,
}

/// One catalog row derived from a stored Scene Asset body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SceneAssetCatalogRow {
    /// Stable asset identifier from the body.
    pub asset_id: String,
    /// Normalized logical project path from the body.
    pub logical_path: String,
    /// Role discriminator (snake_case wire form).
    pub role: &'static str,
    /// Current body version.
    pub current_version: u32,
}

/// Lightweight per-entity summary for `list_entities`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntitySummary {
    /// Stable entity identifier.
    pub entity_id: String,
    /// Human-readable entity name.
    pub name: String,
    /// Parent entity id, when nested.
    pub parent: Option<String>,
    /// Component type ids attached, in document order.
    pub component_type_ids: Vec<ComponentTypeId>,
}

fn role_wire(role: SceneAssetRole) -> &'static str {
    match role {
        SceneAssetRole::Actor => "actor",
        SceneAssetRole::Fragment => "fragment",
        SceneAssetRole::Screen => "screen",
        SceneAssetRole::Level => "level",
        SceneAssetRole::Ui => "ui",
        SceneAssetRole::Effect => "effect",
        SceneAssetRole::Logic => "logic",
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Canonical stored form of a Scene Asset body: pretty JSON plus a
/// final newline, the native counterpart of the canonical scene bytes.
pub fn canonical_asset_bytes(doc: &SceneAssetDocument) -> Vec<u8> {
    let mut text =
        serde_json::to_string_pretty(doc).expect("a SceneAssetDocument always serializes");
    text.push('\n');
    text.into_bytes()
}

fn asset_store_path(logical_path: &str) -> String {
    format!("{ASSETS_DIR}/{logical_path}.asset.json")
}

fn not_found(id: &str) -> SemanticError {
    SemanticError::NotFound(id.to_string())
}

fn invalid(message: String) -> SemanticError {
    SemanticError::InvalidInput(message)
}

/// TASK-506: map the shared cardinality policy's typed rejection
/// (`editor_model::command`, the GUI processor's
/// `DuplicateComponent` cause) onto the native vocabulary. The
/// wire code is `invalid_input` and the message is the domain
/// cause verbatim, so CLI/MCP/SDK callers see the same cause the
/// GUI surfaces. Callers invoke this only for the policy entry
/// points, whose sole rejection is `DuplicateComponent`.
fn cardinality_rejection(error: editor_model::command::CommandError) -> SemanticError {
    invalid(error.to_string())
}

/// TASK-810: map template resolution failures onto the native
/// vocabulary. An unknown template id is caller input
/// (`invalid_input`); a template component whose schema is missing
/// is a broken installation (`service_unavailable`).
fn template_rejection(error: EntityTemplateError) -> SemanticError {
    let message = error.to_string();
    match error {
        EntityTemplateError::UnknownTemplate(_) => invalid(message),
        EntityTemplateError::MissingSchema(_) => SemanticError::InitializationFailed(message),
    }
}

/// Set a field at a dotted path inside a JSON object; returns the old
/// value. Mirrors `editor-bevy` `processor::set_field_path`.
fn set_field_path(value: &mut Value, path: &str, new: Value) -> Result<Value, SemanticError> {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() || (parts.len() == 1 && parts[0].is_empty()) {
        return Err(invalid(format!("Field not found: {path}")));
    }
    let mut current = value;
    for part in &parts[..parts.len() - 1] {
        current = current
            .as_object_mut()
            .ok_or_else(|| invalid(format!("Field not found: {path}")))?
            .get_mut(*part)
            .ok_or_else(|| invalid(format!("Field not found: {path}")))?;
    }
    let leaf = parts[parts.len() - 1];
    let obj = current
        .as_object_mut()
        .ok_or_else(|| invalid(format!("Field not found: {path}")))?;
    let old = obj
        .get(leaf)
        .ok_or_else(|| invalid(format!("Field not found: {path}")))?
        .clone();
    obj.insert(leaf.to_string(), new);
    Ok(old)
}

/// Read the value at a dotted path inside a JSON object, if present
/// (the existence probe `set_component_field` runs before the
/// TASK-572 type policy, so a missing field keeps its existing
/// `Field not found` cause ahead of any type rejection).
fn field_value_at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for part in path.split('.') {
        current = current.as_object()?.get(part)?;
    }
    Some(current)
}

impl SceneService {
    /// Resolve a component schema: built-ins first, then the project
    /// schema file `schemas/<type_id>.schema.json` (the GUI persistence
    /// layout), mirroring the session registry the GUI consults.
    pub(crate) fn schema_for(&self, type_id: &str) -> Option<ComponentSchema> {
        if let Some(schema) = self.builtin_schemas.iter().find(|s| s.type_id == type_id) {
            return Some(schema.clone());
        }
        let path = format!("{SCHEMAS_DIR}/{type_id}.schema.json");
        let bytes = self.store().read(&path).ok()?;
        serde_json::from_slice::<ComponentSchema>(&bytes).ok()
    }

    /// Materialize schema-declared non-null defaults into `values`
    /// (absent keys only) plus the `editor.Sprite2D` material-preset
    /// keys — the exact post-processing the GUI processor applies on
    /// `CreateEntity`/`AddComponent`. Unknown types leave values alone.
    fn materialize_component_defaults(&self, values: &mut Value, type_id: &str) {
        if let Some(schema) = self.schema_for(type_id) {
            if values.is_null() && schema.fields.iter().any(|f| !f.default.is_null()) {
                *values = Value::Object(serde_json::Map::new());
            }
            if let Some(obj) = values.as_object_mut() {
                for field in &schema.fields {
                    if !field.default.is_null() {
                        obj.entry(field.name.clone())
                            .or_insert_with(|| field.default.clone());
                    }
                }
            }
        }
        if type_id == SPRITE2D_TYPE_ID {
            ensure_sprite_material_fields(values);
        }
    }

    /// Read-modify-write one scene under the optimistic revision
    /// guard: the write uses `expected_revision` when supplied, else
    /// the revision read at operation start, so a concurrent change
    /// surfaces as `revision_conflict` instead of a silent overwrite.
    pub(crate) fn mutate_scene<T>(
        &self,
        path: &str,
        expected_revision: Option<&str>,
        apply: impl FnOnce(&mut SceneDocument) -> Result<T, SemanticError>,
    ) -> Result<(SceneInfo, T), SemanticError> {
        let (bytes, mut doc) = self.read_scene(path)?;
        let read_revision = crate::adapters::filesystem::content_revision(&bytes);
        let expected = expected_revision
            .map(str::to_string)
            .unwrap_or_else(|| read_revision.clone());
        let result = apply(&mut doc)?;
        let new_bytes = canonical_scene_bytes(&doc);
        // TASK-426: reconcile an uncertain commit by re-reading
        // stored state before any retry/revision bookkeeping.
        match self.reconcile_replace(
            path,
            &new_bytes,
            ReconcileBase::Guarded(Some(&expected)),
            self.store()
                .replace_if_revision(path, Some(&expected), &new_bytes),
        )? {
            ReplaceOutcome::Written => Ok((Self::summary(path, &new_bytes, &doc), result)),
            ReplaceOutcome::RevisionConflict { actual } => Err(SemanticError::RevisionConflict {
                path: path.to_string(),
                expected,
                actual,
            }),
        }
    }

    fn entity_mut<'a>(
        doc: &'a mut SceneDocument,
        id: &str,
    ) -> Result<&'a mut Entity, SemanticError> {
        let stable = StableId::new(id);
        doc.entities
            .iter_mut()
            .find(|e| e.id == stable)
            .ok_or_else(|| not_found(id))
    }

    /// Entity creation templates with their initial components
    /// resolved against this service's schema view (TASK-810): the
    /// single Rust source every surface consults instead of copying
    /// defaults into TypeScript.
    pub fn entity_templates(&self) -> Result<Vec<EntityTemplate>, SemanticError> {
        entity_templates(|type_id| self.schema_for(type_id)).map_err(template_rejection)
    }

    /// Resolve one entity creation template id into its concrete
    /// components; unknown ids are `invalid_input`.
    pub fn resolve_entity_template(
        &self,
        template_id: &str,
    ) -> Result<EntityTemplate, SemanticError> {
        resolve_entity_template(template_id, |type_id| self.schema_for(type_id))
            .map_err(template_rejection)
    }

    /// Create an entity (GUI `CreateEntity`): duplicate id is
    /// `already_exists`; component values gain schema defaults and
    /// Sprite2D material keys exactly as the GUI processor writes.
    /// A component type with no known schema is `invalid_input`
    /// before anything is written (TASK-810: no partial write).
    pub fn create_entity(
        &self,
        path: &str,
        id: &str,
        name: &str,
        components: Vec<ComponentInstance>,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, Entity), SemanticError> {
        let mut components = components;
        for component in &mut components {
            if self.schema_for(&component.type_id).is_none() {
                return Err(invalid(format!("Unknown schema: {}", component.type_id)));
            }
            self.materialize_component_defaults(&mut component.values, &component.type_id);
        }
        self.mutate_scene(path, expected_revision, |doc| {
            let stable = StableId::new(id);
            if doc.entities.iter().any(|e| e.id == stable) {
                return Err(SemanticError::AlreadyExists(id.to_string()));
            }
            // TASK-506: singleton cardinality bounds creation —
            // an entity cannot be born with two copies of a type
            // (shared policy; checked before anything is pushed,
            // so a rejection writes nothing).
            editor_model::command::ensure_singleton_for_new_entity(&stable, &components)
                .map_err(cardinality_rejection)?;
            let entity = Entity {
                id: stable.clone(),
                local_id: LocalId::new(id),
                name: name.to_string(),
                parent: None,
                components,
                extension_data: BTreeMap::new(),
            };
            doc.entities.push(entity.clone());
            Ok(entity)
        })
    }

    /// Rename an entity (GUI `RenameEntity`); the id never changes.
    pub fn rename_entity(
        &self,
        path: &str,
        id: &str,
        new_name: &str,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, Entity), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            let entity = Self::entity_mut(doc, id)?;
            entity.name = new_name.to_string();
            Ok(entity.clone())
        })
    }

    /// Delete an entity (GUI `DeleteEntity`): children of the removed
    /// entity are reparented to the scene root.
    pub fn delete_entity(
        &self,
        path: &str,
        id: &str,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, Entity), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            let stable = StableId::new(id);
            let pos = doc
                .entities
                .iter()
                .position(|e| e.id == stable)
                .ok_or_else(|| not_found(id))?;
            let removed = doc.entities.remove(pos);
            for entity in doc.entities.iter_mut() {
                if entity.parent.as_ref() == Some(&stable) {
                    entity.parent = None;
                }
            }
            Ok(removed)
        })
    }

    /// Read one entity by id (`not_found` when absent).
    pub fn get_entity(&self, path: &str, id: &str) -> Result<Entity, SemanticError> {
        let (_, doc) = self.read_scene(path)?;
        let stable = StableId::new(id);
        doc.entities
            .into_iter()
            .find(|e| e.id == stable)
            .ok_or_else(|| not_found(id))
    }

    /// List entity summaries (id, name, parent, component type ids).
    pub fn list_entities(&self, path: &str) -> Result<Vec<EntitySummary>, SemanticError> {
        let (_, doc) = self.read_scene(path)?;
        Ok(doc
            .entities
            .iter()
            .map(|e| EntitySummary {
                entity_id: e.id.as_str().to_string(),
                name: e.name.clone(),
                parent: e.parent.as_ref().map(|p| p.as_str().to_string()),
                component_type_ids: e.components.iter().map(|c| c.type_id.clone()).collect(),
            })
            .collect())
    }

    /// Move an entity under `new_parent` (`None` = scene root), GUI
    /// `ReparentEntity`: unknown ids are `not_found`, cycles are
    /// `invalid_input`.
    pub fn reparent_entity(
        &self,
        path: &str,
        id: &str,
        new_parent: Option<&str>,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, Entity), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            let stable = StableId::new(id);
            let new_parent_id = new_parent.map(StableId::new);
            if !doc.entities.iter().any(|e| &e.id == &stable) {
                return Err(not_found(id));
            }
            if let Some(parent) = &new_parent_id {
                // TASK-683: shared hierarchy verdict (`editor_model::hierarchy`),
                // replacing the former local linear walk. Diagnostic mapping:
                // a missing parent id (the proposed parent, or a dangling
                // ancestor the former walk conflated with a valid tree) stays
                // `not_found` naming the missing id; a cycle this move itself
                // closes keeps the historical `invalid_input` message; a cycle
                // already present in the stored document (the former walk
                // looped forever) rejects as `invalid_input` with its own
                // message instead of creating or hiding a cycle.
                match check_reparent(doc, &stable, parent) {
                    Ok(()) => {}
                    Err(ReparentError::IntroducedCycle) => {
                        return Err(invalid(format!("Reparent would create cycle through {id}")));
                    }
                    Err(ReparentError::MissingParent(missing)) => {
                        return Err(not_found(missing.as_str()));
                    }
                    Err(ReparentError::PreExistingCycle(repeated)) => {
                        return Err(invalid(format!(
                            "Reparent blocked: existing hierarchy cycle at {repeated}"
                        )));
                    }
                }
            }
            let entity = Self::entity_mut(doc, id)?;
            entity.parent = new_parent_id;
            Ok(entity.clone())
        })
    }

    /// Rename the scene document itself (GUI scene registry rename
    /// covers the display name; the store path is unchanged here).
    pub fn rename_scene(
        &self,
        path: &str,
        new_name: &str,
        expected_revision: Option<&str>,
    ) -> Result<SceneInfo, SemanticError> {
        if new_name.trim().is_empty() {
            return Err(invalid("scene name must not be empty".to_string()));
        }
        let (info, _) = self.mutate_scene(path, expected_revision, |doc| {
            doc.name = new_name.to_string();
            Ok(())
        })?;
        Ok(info)
    }

    /// Attach a component (GUI `AddComponent`): unknown entity is
    /// `not_found`, unknown component schema is `invalid_input`
    /// ("Unknown schema"), mirroring processor validation. Values
    /// gain schema defaults and Sprite2D material keys.
    pub fn add_component(
        &self,
        path: &str,
        entity_id: &str,
        type_id: &ComponentTypeId,
        values: Value,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, ComponentInstance), SemanticError> {
        if self.schema_for(type_id).is_none() {
            // Entity existence still wins over schema validity in the
            // GUI (`find_entity` runs first); check it before failing.
            let (_, doc) = self.read_scene(path)?;
            let stable = StableId::new(entity_id);
            if !doc.entities.iter().any(|e| e.id == stable) {
                return Err(not_found(entity_id));
            }
            return Err(invalid(format!("Unknown schema: {type_id}")));
        }
        let mut values = values;
        self.materialize_component_defaults(&mut values, type_id);
        let stored = ComponentInstance {
            type_id: type_id.clone(),
            values,
        };
        self.mutate_scene(path, expected_revision, |doc| {
            let entity = Self::entity_mut(doc, entity_id)?;
            // TASK-506: a duplicate high rejects with the shared
            // policy's typed cause before anything is pushed (the
            // guarded write below never happens on rejection).
            editor_model::command::ensure_singleton_for_add(
                &StableId::new(entity_id),
                &entity.components,
                type_id,
            )
            .map_err(cardinality_rejection)?;
            entity.components.push(stored.clone());
            Ok(stored)
        })
    }

    /// Remove a component (GUI `RemoveComponent`), returning whether
    /// one was present. Absent component is a successful no-op,
    /// exactly as the GUI processor treats it.
    pub fn remove_component(
        &self,
        path: &str,
        entity_id: &str,
        type_id: &ComponentTypeId,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, bool), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            let entity = Self::entity_mut(doc, entity_id)?;
            match entity.components.iter().position(|c| c.type_id == type_id) {
                Some(pos) => {
                    entity.components.remove(pos);
                    Ok(true)
                }
                None => Ok(false),
            }
        })
    }

    /// Edit one component field by dotted path (GUI
    /// `SetComponentField`, e.g. `translation.x` or a Sprite2D material
    /// key). The field must already exist (GUI materializes defaults
    /// on add, so authored fields are editable). Returns the old value.
    /// TASK-572: when the type's schema resolves, the value is first
    /// judged against the schema-declared field type (shared policy
    /// in `editor_model::schema::validate_field_value`, also consumed
    /// by the GUI processor); a mistyped value rejects typed with
    /// nothing written.
    pub fn set_component_field(
        &self,
        path: &str,
        entity_id: &str,
        type_id: &ComponentTypeId,
        field_path: &str,
        value: Value,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, Value), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            let entity = Self::entity_mut(doc, entity_id)?;
            // TASK-506: resolve through the shared policy — a
            // legacy document carrying duplicates rejects typed
            // instead of editing the first copy; an absent type
            // keeps this surface's existing Unknown-schema cause.
            let index = editor_model::command::unique_component_index(
                &StableId::new(entity_id),
                &entity.components,
                type_id,
            )
            .map_err(cardinality_rejection)?
            .ok_or_else(|| invalid(format!("Unknown schema: {type_id}")))?;
            // TASK-572: judge the value against the schema-declared
            // field type before any write, so a non-numeric write to
            // a numeric field (or a malformed bool/enum) rejects
            // typed and leaves the stored document untouched — the
            // same discipline as cardinality (TASK-506). Existence
            // is probed first so a missing field keeps its existing
            // `Field not found` cause; an absent schema (legacy
            // document without a resolvable schema) keeps the
            // pre-policy behaviour and is not policed.
            let values = &entity.components[index].values;
            if field_value_at(values, field_path).is_some() {
                if let Some(schema) = self.schema_for(type_id.as_str()) {
                    editor_model::schema::validate_field_value(&schema, field_path, &value)
                        .map_err(invalid)?;
                }
            }
            set_field_path(&mut entity.components[index].values, field_path, value)
        })
    }

    /// Edit the same field on many entities (GUI
    /// `SetComponentFieldOnMultiple`): every entity must exist;
    /// non-owners are skipped; an owner missing the field fails the
    /// whole operation with `invalid_input` and writes nothing.
    /// Returns how many entities were updated.
    ///
    /// TASK-506 — the pre-filter is deliberate and explicit at this
    /// application layer (the processor instead rejects a
    /// non-owner destination, because its GUI caller pre-filters).
    /// What is shared with the processor is the domain rule for
    /// the destinations that remain: an owner carrying duplicate
    /// copies (legacy document) rejects the whole operation with
    /// the policy's typed cause, and resolution of every target
    /// (unique copy + field present) completes before any write,
    /// so a rejection never leaves a partial multi-edit behind.
    pub fn set_component_field_on_multiple(
        &self,
        path: &str,
        entity_ids: &[String],
        type_id: &ComponentTypeId,
        field_path: &str,
        value: Value,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, usize), SemanticError> {
        if entity_ids.is_empty() {
            return Err(invalid(
                "SetComponentFieldOnMultiple: empty entity_ids".to_string(),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for id in entity_ids {
            if !seen.insert(id.as_str()) {
                return Err(invalid(format!(
                    "SetComponentFieldOnMultiple: duplicate entity_id {id}"
                )));
            }
        }
        self.mutate_scene(path, expected_revision, |doc| {
            for id in entity_ids {
                let stable = StableId::new(id.as_str());
                if !doc.entities.iter().any(|e| &e.id == &stable) {
                    return Err(not_found(id));
                }
            }
            // Phase 1 — deliberate owner pre-filter (see the method
            // docs): resolve every destination through the shared
            // policy before any write. Non-owners (zero copies) are
            // excluded here, explicitly; an ambiguous owner
            // (legacy duplicates) rejects the whole operation.
            let mut targets: Vec<(String, usize, usize)> = Vec::new();
            for id in entity_ids {
                let stable = StableId::new(id.as_str());
                let entity_idx = doc
                    .entities
                    .iter()
                    .position(|e| e.id == stable)
                    .expect("existence checked above");
                let entity = &doc.entities[entity_idx];
                match editor_model::command::unique_component_index(
                    &stable,
                    &entity.components,
                    type_id,
                )
                .map_err(cardinality_rejection)?
                {
                    Some(component_idx) => targets.push((id.clone(), entity_idx, component_idx)),
                    None => {}
                }
            }
            // Phase 2 — every remaining target must carry the
            // field, checked before anything is written.
            let parts: Vec<&str> = field_path.split('.').collect();
            for (id, entity_idx, component_idx) in &targets {
                let mut current = &doc.entities[*entity_idx].components[*component_idx].values;
                for part in &parts {
                    current = current
                        .as_object()
                        .and_then(|o| o.get(*part))
                        .ok_or_else(|| {
                            invalid(format!("Field not found: {field_path} (entity {id})"))
                        })?;
                }
            }
            // TASK-572: the single shared value is judged against
            // the schema-declared field type once, after every
            // destination resolved (Phase 2) and before the first
            // write (Phase 3) — a mistyped multi-edit writes
            // nothing on any entity.
            if !targets.is_empty() {
                if let Some(schema) = self.schema_for(type_id.as_str()) {
                    editor_model::schema::validate_field_value(&schema, field_path, &value)
                        .map_err(invalid)?;
                }
            }
            // Phase 3 — write the pre-filtered, fully resolved
            // targets in request order.
            let mut updated = 0usize;
            for (_, entity_idx, component_idx) in &targets {
                let values = &mut doc.entities[*entity_idx].components[*component_idx].values;
                set_field_path(values, field_path, value.clone()).map_err(|_| {
                    invalid("field vanished between resolution and write".to_string())
                })?;
                updated += 1;
            }
            Ok(updated)
        })
    }

    /// All component schemas this service can attach: built-ins plus
    /// project user schemas under `schemas/`, sorted by type id.
    pub fn list_component_schemas(&self) -> Result<Vec<ComponentSchema>, SemanticError> {
        let mut schemas = self.builtin_schemas.clone();
        let entries: Vec<StoreEntry> = self
            .store()
            .list(SCHEMAS_DIR)
            .map_err(SemanticError::from_store)?;
        for entry in entries {
            if !entry.path.ends_with(".schema.json") {
                continue;
            }
            let bytes = self
                .store()
                .read(&entry.path)
                .map_err(SemanticError::from_store)?;
            let schema: ComponentSchema = serde_json::from_slice(&bytes).map_err(|e| {
                invalid(format!(
                    "schema {} is not valid editor JSON: {e}",
                    entry.path
                ))
            })?;
            if !schemas.iter().any(|s| s.type_id == schema.type_id) {
                schemas.push(schema);
            }
        }
        schemas.sort_by(|a, b| a.type_id.cmp(&b.type_id));
        Ok(schemas)
    }

    /// Place a Scene Asset as a new Scene Instance (GUI
    /// `place_scene_instance`): resolves the asset body by logical
    /// path (`assets/<logical>.asset.json`), enforces the single-root
    /// gate, mints `inst_<hex>` + `{instance}_{local}` id map, and —
    /// when `translation` is given — attaches one placement-time
    /// `editor.Transform2D` instance component. Missing asset body is
    /// `not_found`; empty/multi-root assets are `invalid_input` with
    /// the GUI's own messages.
    pub fn place_instance(
        &self,
        path: &str,
        asset_ref: &str,
        translation: Option<Value>,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, SceneInstance), SemanticError> {
        if let Some(t) = &translation {
            if !t.is_object() {
                return Err(invalid(
                    "Invalid translation JSON: expected an object with `translation` or full Transform2D fields"
                        .to_string(),
                ));
            }
        }
        let logical = normalize_logical_path(asset_ref);
        let (_, asset) = self.read_asset_document(&logical)?;
        // TASK-782: same domain role gate as the GUI `place_scene_instance`:
        // a non-composable role (logic) is refused with the shared reason.
        if !asset.role.is_instance_composable() {
            return Err(invalid(asset.role.incompatible_instance_reason()));
        }
        let dialect = SceneAssetDialect::new(&asset);
        let root_count = roots(&dialect)
            .into_iter()
            .filter(|idx| dialect.node(*idx).is_some())
            .count();
        if root_count == 0 {
            return Err(invalid(
                "Empty asset: cannot place instance with zero entities".to_string(),
            ));
        }
        if root_count > 1 {
            return Err(invalid(format!(
                "Multiple roots: asset has {root_count} root entities, expected 1"
            )));
        }
        let instance_id = StableId::new(format!(
            "inst_{}",
            &uuid::Uuid::new_v4().simple().to_string()[..16]
        ));
        let asset_version = asset.version;
        let stored_ref = asset.logical_path.clone();
        let id_map: BTreeMap<editor_model::ids::SceneAssetLocalId, StableId> = asset
            .entities
            .iter()
            .map(|e| {
                (
                    e.local_id.clone(),
                    StableId::new(format!("{}_{}", instance_id.as_str(), e.local_id.as_str())),
                )
            })
            .collect();
        let instance_components = match translation {
            Some(t) => vec![ComponentInstance {
                type_id: ComponentTypeId::new("editor.Transform2D"),
                values: json!({ "translation": t }),
            }],
            None => Vec::new(),
        };
        let instance = SceneInstance {
            instance_id: instance_id.clone(),
            asset_ref: AssetReference::new(stored_ref),
            asset_version_seen: asset_version,
            id_map,
            instance_components,
            component_overrides: Vec::new(),
            orphaned_component_overrides: Vec::new(),
        };
        self.mutate_scene(path, expected_revision, |doc| {
            if doc.instances.contains_key(&instance_id) {
                return Err(SemanticError::AlreadyExists(
                    instance_id.as_str().to_string(),
                ));
            }
            doc.instances.insert(instance_id.clone(), instance.clone());
            Ok(instance)
        })
    }

    /// Remove a placed Scene Instance (GUI `remove_scene_instance`);
    /// unknown instance ids are `not_found`.
    pub fn remove_instance(
        &self,
        path: &str,
        instance_id: &str,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, SceneInstance), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            let stable = StableId::new(instance_id);
            doc.instances
                .remove(&stable)
                .ok_or_else(|| not_found(instance_id))
        })
    }

    // ── Scene Asset documents ──────────────────────────────────────────

    pub(crate) fn read_asset_document(
        &self,
        logical_path: &str,
    ) -> Result<(Vec<u8>, SceneAssetDocument), SemanticError> {
        let store_path = asset_store_path(logical_path);
        let bytes = self
            .store()
            .read(&store_path)
            .map_err(SemanticError::from_store)?;
        let doc = serde_json::from_slice(&bytes).map_err(|e| {
            invalid(format!(
                "scene asset {logical_path} is not valid editor JSON: {e}"
            ))
        })?;
        Ok((bytes, doc))
    }

    fn asset_info(logical_path: &str, bytes: &[u8], doc: &SceneAssetDocument) -> SceneAssetInfo {
        SceneAssetInfo {
            asset_id: doc.asset_id.clone(),
            logical_path: logical_path.to_string(),
            path: asset_store_path(logical_path),
            revision: crate::adapters::filesystem::content_revision(bytes),
            role: role_wire(doc.role),
            version: doc.version,
            entity_count: doc.entities.len(),
            size_bytes: bytes.len(),
        }
    }

    /// Read-modify-write one Scene Asset body under the same
    /// optimistic revision guard as scenes (optional caller guard,
    /// else the revision read at operation start).
    fn mutate_asset<T>(
        &self,
        logical_path: &str,
        expected_revision: Option<&str>,
        apply: impl FnOnce(&mut SceneAssetDocument) -> Result<T, SemanticError>,
    ) -> Result<(SceneAssetInfo, T), SemanticError> {
        let logical = normalize_logical_path(logical_path);
        let (bytes, mut doc) = self.read_asset_document(&logical)?;
        let read_revision = crate::adapters::filesystem::content_revision(&bytes);
        let expected = expected_revision
            .map(str::to_string)
            .unwrap_or_else(|| read_revision.clone());
        let result = apply(&mut doc)?;
        let new_bytes = canonical_asset_bytes(&doc);
        let store_path = asset_store_path(&logical);
        match self.reconcile_replace(
            &store_path,
            &new_bytes,
            ReconcileBase::Guarded(Some(&expected)),
            self.store()
                .replace_if_revision(&store_path, Some(&expected), &new_bytes),
        )? {
            ReplaceOutcome::Written => Ok((Self::asset_info(&logical, &new_bytes, &doc), result)),
            ReplaceOutcome::RevisionConflict { actual } => Err(SemanticError::RevisionConflict {
                path: store_path,
                expected,
                actual,
            }),
        }
    }

    /// Reopen a Scene Asset body: identity summary plus the document.
    pub fn open_scene_asset(
        &self,
        logical_path: &str,
    ) -> Result<(SceneAssetInfo, SceneAssetDocument), SemanticError> {
        let logical = normalize_logical_path(logical_path);
        let (bytes, doc) = self.read_asset_document(&logical)?;
        let info = Self::asset_info(&logical, &bytes, &doc);
        Ok((info, doc))
    }

    /// Create an empty Scene Asset (GUI `create_scene_asset`): body
    /// file first (`assets/<logical>.asset.json`), then the
    /// `project.json` catalog entry (created when absent). Duplicate
    /// logical path is `already_exists`. Roles mirror the GUI bridge
    /// (`actor|fragment|screen|level|ui|effect`); anything else —
    /// including `logic`, which the GUI create path also rejects —
    /// is `invalid_input`.
    pub fn create_scene_asset(
        &self,
        logical_path: &str,
        role: &str,
    ) -> Result<SceneAssetInfo, SemanticError> {
        let parsed_role = match role {
            "actor" => SceneAssetRole::Actor,
            "fragment" => SceneAssetRole::Fragment,
            "screen" => SceneAssetRole::Screen,
            "level" => SceneAssetRole::Level,
            "ui" => SceneAssetRole::Ui,
            "effect" => SceneAssetRole::Effect,
            other => return Err(invalid(format!("Unknown role: {other}"))),
        };
        let logical = normalize_logical_path(logical_path);
        validate_logical_path(&logical).map_err(|e| invalid(e.to_string()))?;
        let store_path = asset_store_path(&logical);
        if self
            .store()
            .exists(&store_path)
            .map_err(SemanticError::from_store)?
        {
            return Err(SemanticError::AlreadyExists(logical.clone()));
        }
        let now = now_millis();
        let asset_id = mint_asset_id(&SystemClock, &random_hex_8(&SystemClock));
        let doc = SceneAssetDocument {
            asset_id: asset_id.clone(),
            logical_path: logical.clone(),
            role: parsed_role,
            version: 1,
            entities: Vec::new(),
            relationships: Vec::new(),
            exposed_properties: Vec::new(),
            metadata: Default::default(),
            layers: Vec::new(),
            extension_data: BTreeMap::new(),
        };
        let bytes = canonical_asset_bytes(&doc);
        match self
            .store()
            .create_new(&store_path, &bytes)
            .map_err(SemanticError::from_store)?
        {
            crate::adapters::filesystem::CreateOutcome::Created => {}
            crate::adapters::filesystem::CreateOutcome::AlreadyExists => {
                return Err(SemanticError::AlreadyExists(logical.clone()));
            }
        }
        // Catalog registration in project.json (GUI ADR-0008 rule 2).
        // A project.json created by native tooling alone gets the
        // default metadata plus this entry.
        let entry = SceneAssetCatalogEntry {
            asset_id: asset_id.clone(),
            logical_path: logical.clone(),
            role: parsed_role,
            current_version: 1,
            tags: Vec::new(),
            created_at: now,
            updated_at: now,
            preview_resource: None,
        };
        let (meta_bytes, mut metadata, existed) = match self.store().read(PROJECT_FILE) {
            Ok(bytes) => {
                let meta: ProjectMetadata = serde_json::from_slice(&bytes)
                    .map_err(|e| invalid(format!("project.json is not valid editor JSON: {e}")))?;
                (bytes, meta, true)
            }
            Err(crate::ports::project_store::StoreError::NotFound(_)) => {
                (Vec::new(), ProjectMetadata::default(), false)
            }
            Err(e) => return Err(SemanticError::from_store(e)),
        };
        if metadata
            .scene_assets
            .iter()
            .any(|e| e.logical_path == logical)
        {
            return Err(SemanticError::AlreadyExists(logical.clone()));
        }
        metadata.scene_assets.push(entry);
        let mut text =
            serde_json::to_string_pretty(&metadata).expect("ProjectMetadata always serializes");
        text.push('\n');
        if existed {
            let expected = crate::adapters::filesystem::content_revision(&meta_bytes);
            match self.reconcile_replace(
                PROJECT_FILE,
                text.as_bytes(),
                ReconcileBase::Guarded(Some(&expected)),
                self.store()
                    .replace_if_revision(PROJECT_FILE, Some(&expected), text.as_bytes()),
            )? {
                ReplaceOutcome::Written => {}
                ReplaceOutcome::RevisionConflict { actual } => {
                    return Err(SemanticError::RevisionConflict {
                        path: PROJECT_FILE.to_string(),
                        expected,
                        actual,
                    });
                }
            }
        } else {
            match self.reconcile_create(
                PROJECT_FILE,
                text.as_bytes(),
                self.store().create_new(PROJECT_FILE, text.as_bytes()),
            )? {
                crate::adapters::filesystem::CreateOutcome::Created => {}
                crate::adapters::filesystem::CreateOutcome::AlreadyExists => {
                    return Err(SemanticError::AlreadyExists(PROJECT_FILE.to_string()));
                }
            }
        }
        Ok(Self::asset_info(&logical, &bytes, &doc))
    }

    /// Catalog rows derived from the stored Scene Asset bodies under
    /// `assets/` (the native catalog source; bodies carry
    /// id/path/role/version), sorted by logical path.
    pub fn list_scene_assets(&self) -> Result<Vec<SceneAssetCatalogRow>, SemanticError> {
        let entries = self
            .store()
            .list(ASSETS_DIR)
            .map_err(SemanticError::from_store)?;
        let mut rows = Vec::new();
        for entry in entries {
            if !entry.path.ends_with(".asset.json") {
                continue;
            }
            let bytes = self
                .store()
                .read(&entry.path)
                .map_err(SemanticError::from_store)?;
            let doc: SceneAssetDocument = serde_json::from_slice(&bytes).map_err(|e| {
                invalid(format!(
                    "scene asset {} is not valid editor JSON: {e}",
                    entry.path
                ))
            })?;
            rows.push(SceneAssetCatalogRow {
                asset_id: doc.asset_id.clone(),
                logical_path: doc.logical_path.clone(),
                role: role_wire(doc.role),
                current_version: doc.version,
            });
        }
        rows.sort_by(|a, b| a.logical_path.cmp(&b.logical_path));
        Ok(rows)
    }

    /// Map a model `AssetCommandError` onto the shared codes.
    fn from_asset_error(error: AssetCommandError) -> SemanticError {
        match &error {
            AssetCommandError::EntityNotFound(id) => not_found(id),
            AssetCommandError::DuplicateLocalId(id) | AssetCommandError::DuplicateLayerId(id) => {
                SemanticError::AlreadyExists(id.clone())
            }
            // TASK-506: shared cardinality rejection, carried with
            // the domain cause message verbatim (see module docs).
            AssetCommandError::DuplicateComponent { .. } => invalid(error.to_string()),
            AssetCommandError::LayerNotFound(id) | AssetCommandError::SourceLayerNotFound(id) => {
                not_found(id)
            }
            AssetCommandError::TileNotFound { layer_id, .. } => not_found(layer_id),
            _ => invalid(error.to_string()),
        }
    }

    /// Add an entity to a Scene Asset via the model's own
    /// `AssetCommand::AddEntity` apply (the GUI asset-editor surface).
    /// Component values are pre-materialized with this service's
    /// schema resolution (the model apply's port-cell registry is a
    /// GUI-session concern and is unset natively).
    #[allow(clippy::too_many_arguments)]
    pub fn add_scene_asset_entity(
        &self,
        logical_path: &str,
        local_id: &str,
        name: &str,
        local_path: Option<&str>,
        mut components: Vec<ComponentInstance>,
        expected_revision: Option<&str>,
    ) -> Result<(SceneAssetInfo, SceneAssetEntity), SemanticError> {
        for component in &mut components {
            self.materialize_component_defaults(&mut component.values, &component.type_id);
        }
        let command = AssetCommand::AddEntity {
            local_id: local_id.to_string(),
            name: name.to_string(),
            local_path: local_path.unwrap_or(local_id).to_string(),
            components,
        };
        self.mutate_asset(logical_path, expected_revision, |doc| {
            editor_model::asset_operation_log::apply(doc, &command)
                .map_err(Self::from_asset_error)?;
            doc.entities
                .iter()
                .find(|e| e.local_id.as_str() == local_id)
                .cloned()
                .ok_or_else(|| not_found(local_id))
        })
    }

    /// Create an empty TileLayer on a Scene Asset (TASK-564):
    /// the public native route closed over the former GUI-only
    /// creation flow. The layer is born empty (generation 0) with
    /// the next free `order` across every layer kind; a duplicate
    /// `layer_id` is `already_exists` and writes nothing. Grid
    /// dimensions default to the model defaults (50×50).
    #[allow(clippy::too_many_arguments)]
    pub fn create_tile_layer(
        &self,
        logical_path: &str,
        layer_id: &str,
        name: &str,
        tileset_id: &str,
        grid_width: Option<u32>,
        grid_height: Option<u32>,
        expected_revision: Option<&str>,
    ) -> Result<SceneAssetInfo, SemanticError> {
        if layer_id.trim().is_empty() {
            return Err(invalid("layer_id must not be empty".to_string()));
        }
        if tileset_id.trim().is_empty() {
            return Err(invalid("tileset_id must not be empty".to_string()));
        }
        let (info, _) = self.mutate_asset(logical_path, expected_revision, |doc| {
            use editor_model::scene_asset::LevelLayer;
            let next_order = doc
                .layers
                .iter()
                .map(|l| match l {
                    LevelLayer::SceneInstance(s) => s.order,
                    LevelLayer::Tile(t) => t.order,
                    LevelLayer::Auto(a) => a.order,
                    LevelLayer::IntGrid(i) => i.order,
                })
                .max()
                .map(|o| o + 1)
                .unwrap_or(0);
            let mut layer = editor_model::tile_layer::TileLayer::with_dimensions(
                LayerId::new(layer_id),
                name.to_string(),
                editor_model::tileset::TilesetId::new(tileset_id),
                grid_width.unwrap_or(50),
                grid_height.unwrap_or(50),
            );
            layer.order = next_order;
            let command = AssetCommand::CreateTileLayer { layer };
            editor_model::asset_operation_log::apply(doc, &command)
                .map_err(Self::from_asset_error)?;
            Ok(())
        })?;
        Ok(info)
    }

    /// Paint one tile on a TileLayer of a Scene Asset (GUI tile
    /// painting through `AssetCommand::PaintTile`): unknown layer is
    /// `not_found`.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_tile(
        &self,
        logical_path: &str,
        layer_id: &str,
        x: i32,
        y: i32,
        tileset_id: &str,
        local_index: u32,
        expected_revision: Option<&str>,
    ) -> Result<SceneAssetInfo, SemanticError> {
        let command = AssetCommand::PaintTile {
            layer_id: LayerId::new(layer_id),
            x,
            y,
            old_tile: None,
            tileset_id: tileset_id.to_string(),
            local_index,
        };
        let (info, _) = self.mutate_asset(logical_path, expected_revision, |doc| {
            editor_model::asset_operation_log::apply(doc, &command)
                .map_err(Self::from_asset_error)?;
            Ok(())
        })?;
        Ok(info)
    }

    /// Erase one tile from a TileLayer (GUI `AssetCommand::EraseTile`):
    /// unknown layer or empty cell is `not_found`.
    pub fn erase_tile(
        &self,
        logical_path: &str,
        layer_id: &str,
        x: i32,
        y: i32,
        expected_revision: Option<&str>,
    ) -> Result<SceneAssetInfo, SemanticError> {
        let command = AssetCommand::EraseTile {
            layer_id: LayerId::new(layer_id),
            x,
            y,
            erased_tile: None,
        };
        let (info, _) = self.mutate_asset(logical_path, expected_revision, |doc| {
            editor_model::asset_operation_log::apply(doc, &command)
                .map_err(Self::from_asset_error)?;
            Ok(())
        })?;
        Ok(info)
    }

    /// Import a binary texture file into the project store (GUI
    /// `import_asset_file`): bytes land at `resources/<name>` with a
    /// `<name>.meta.json` sidecar (`mime_type`, `size_bytes`, and the
    /// preserved `texture_profile` across re-imports). Unsupported
    /// MIME types are `invalid_input` and write nothing. Re-importing
    /// the same name overwrites file + sidecar, as the bridge does.
    /// (The browser-only image-decode validation stays a GUI-layer
    /// concern; no native decoder is claimed here.)
    pub fn import_asset_file(
        &self,
        name: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<AssetFileInfo, SemanticError> {
        if name.trim().is_empty()
            || std::path::Path::new(name).is_absolute()
            || name.split('/').any(|seg| seg == ".." || seg == ".")
        {
            return Err(invalid(format!("Invalid asset file name: {name}")));
        }
        if !SUPPORTED_MIMES.contains(&mime_type) {
            return Err(invalid(format!("Unsupported MIME type: {mime_type}")));
        }
        let file_path = format!("{RESOURCE_DIR}/{name}");
        let meta_path = format!("{RESOURCE_DIR}/{name}.meta.json");
        // Preserve any recorded texture profile across a re-import
        // (TASK-63 bridge semantics): the previous sidecar's
        // `texture_profile` value travels verbatim.
        let preserved_profile: Option<Value> = self
            .store()
            .read(&meta_path)
            .ok()
            .and_then(|existing| serde_json::from_slice::<Value>(&existing).ok())
            .and_then(|v| v.get("texture_profile").cloned())
            .filter(|v| !v.is_null());
        // TASK-426: reconcile an uncertain binary commit by
        // re-reading before writing the sidecar — a landed binary
        // must not be orphaned by a trailing-step failure.
        self.reconcile_replace(
            &file_path,
            bytes,
            ReconcileBase::Unguarded,
            self.store().replace_if_revision(&file_path, None, bytes),
        )?;
        let mut sidecar = json!({
            "mime_type": mime_type,
            "size_bytes": bytes.len() as u64,
        });
        if let Some(profile) = preserved_profile {
            sidecar["texture_profile"] = profile;
        }
        let mut sidecar_text =
            serde_json::to_string_pretty(&sidecar).expect("sidecar always serializes");
        sidecar_text.push('\n');
        if let Err(error) = self.reconcile_replace(
            &meta_path,
            sidecar_text.as_bytes(),
            ReconcileBase::Unguarded,
            self.store()
                .replace_if_revision(&meta_path, None, sidecar_text.as_bytes()),
        ) {
            // Rollback like the bridge: do not leave a phantom binary
            // whose sidecar failed to write.
            let _ = self.store().delete(&file_path);
            return Err(error);
        }
        Ok(AssetFileInfo {
            id: name.to_string(),
            path: name.to_string(),
            name: name.to_string(),
            kind: "Texture",
            mime_type: mime_type.to_string(),
            size_bytes: bytes.len() as u64,
        })
    }
}
