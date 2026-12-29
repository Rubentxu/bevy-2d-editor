//! Command processor for the Bevy 2D Editor.
//!
//! Provides `validate(doc, cmd)` and `apply(doc, cmd) -> Result<Command, CommandError>`.
//! Each command captures pre-state explicitly so inverse generation is mechanical.
//! Validation runs before mutation; failed commands leave the document unchanged.
//!
//! Batches apply atomically: on any failure inside a batch, the document is
//! restored from a pre-batch snapshot (CRIT-2 fix).
//!
//! ## Batch boundary (TASK-479)
//!
//! A `Command::Batch` is a document-only transaction: its snapshot can
//! restore the in-memory document but never a project-store write, so
//! store-effect commands have no transactional guarantee inside a
//! batch and are rejected early (see `validate`):
//!
//! - Gallery scene-file ops (`Create/RemoveGallerySceneFile`) are
//!   **not valid inside a Batch** (at any nesting depth): `validate`
//!   rejects them with `BatchFailed { index, Unsupported(..) }`
//!   before anything is applied, and the apply path rejects the
//!   child at its position before applying it (children run
//!   store-stripped and the snapshot restores the document), so a
//!   simulation (`validate`) and a rejected batch both produce
//!   zero external writes. Issue a gallery op
//!   as a single operation instead (single processor apply, a
//!   single-op kernel `ChangeSet`, or the changeset-service journal
//!   lane that materializes after its guarded save).
//! - `ReplaceInstanceAsset` is valid inside a batch. Resolved asset
//!   bodies (read-only input) propagate from `apply_with_context` to
//!   batch children keyed by `(asset_ref, version)` (TASK-698), so
//!   each batched replace resyncs against its own target body exactly
//!   like the single apply; without a matching body it keeps the
//!   legacy no-resync path.
//! - The project store **never propagates** into batch children
//!   (see `apply_batch_commands`), so no batch application can write
//!   externally even if a future caller constructs one.
//! - Local document edits (including `SetComponentFieldOnMultiple`)
//!   are valid singly and grouped, with the same result and a
//!   restoring inverse batch.
//!
//! ## History authority boundary (TASK-507)
//!
//! The exact-restore variants (`RestoreEntity`, `RestoreComponent`,
//! `RemoveComponentAt`, TASK-491) are history-internal mementos, as
//! is a `ReplaceInstanceAsset` carrying `captured_old` (TASK-698): this
//! processor generates them as inverses and the history machinery
//! (operation-log undo/redo via `ProcessorApply`, kernel rollback)
//! consumes them. They are not public editing orders — a client that
//! emits one directly could restore without a prior operation,
//! fabricate an inverse for the log, or bypass the singleton policy
//! on still-existing data. Origin gating lives at the public
//! frontiers, not in the primitives:
//!
//! - [`validate_public`] / [`apply_public`] /
//!   [`apply_public_with_context`] reject history-internal variants
//!   typed ([`CommandError::HistoryInternalCommand`], through batch
//!   nesting) before any mutation; public SDK/direct callers use
//!   these.
//! - The WASM dispatch frontier (`dispatch_command_via_kernel`) and
//!   the transaction kernel's forward entries gate intake the same
//!   way (see `transaction_bridge::SceneCommandApplier`).
//! - Permission derivation and the changeset proposal service fail
//!   closed on history-internal ops (editor-application).
//!
//! Plain [`validate`] / [`apply`] / [`apply_with_context`] remain the
//! internal primitives the history lane itself drives, unchanged:
//! undo/redo/rollback replay captured inverses through them. Serde
//! is likewise unchanged — persisted histories carrying restore
//! mementos still load and replay through the internal lane; only
//! fresh public intake is rejected.
//!
//! HD-1 context: Some commands need access to external state (asset catalog,
//! asset body cache) for resync. This is provided via `ProcessorContext`.
//!
//! Context is always constructed explicitly by the caller via
//! [`ProcessorContext::with_asset_body`] or [`ProcessorContext::empty`]
//! (the former `from_globals()` constructor was removed in v0.90; see
//! [`ProcessorContext`]).

use crate::document::{ComponentInstance, Entity, LocalId, SceneDocument, StableId};
use crate::scene_asset::{AssetReference, SceneAssetDocument};
use crate::scene_instance::SceneInstance;
use crate::scene_instance_overrides::{remove_override, resync, upsert_override};
use editor_model::command::{
    Command, CommandError, ensure_singleton_for_add, ensure_singleton_for_new_entity,
    unique_component_index,
};
use editor_model::hierarchy::{ReparentError, check_reparent};

/// Context passed to commands that need to resolve external resources
/// (HD-1 cleanup).
///
/// ## v0.90 PR5 (T-05-11)
///
/// `ProcessorContext::from_globals` was REMOVED in v0.90. The function was
/// deprecated in v0.89 (T-02-03) and the migration window has now closed.
/// Callers at the WASM boundary must use
/// [`ProcessorContext::with_asset_body`] (passing the asset body explicitly
/// from `EditorSession`) or [`ProcessorContext::empty`] (for commands that
/// don't need external resources). The thread-local lookups that
/// `from_globals` used (`SCENE_ASSET_CATALOG`, the active-path asset body cache) are slated
/// for v0.91 migration.
///
/// All fields are optional: when `None`, commands that need the resource
/// silently no-op the resync step (preserving legacy behavior).
#[derive(Default, Clone)]
pub struct ProcessorContext {
    /// Resolved asset body for the current ReplaceInstanceAsset target,
    /// or None if not applicable / not pre-fetched. Legacy single-body
    /// slot: it is only used when its `logical_path`/`version` match the
    /// replace intent (TASK-698) — a mismatched body is never resynced
    /// against.
    pub asset_body: Option<SceneAssetDocument>,
    /// Resolved asset bodies keyed by `(asset_ref, version)`
    /// (`logical_path` string + `version`): the resolution table for
    /// `ReplaceInstanceAsset` (TASK-698). Batch children inherit the
    /// whole table, so a batch replacing instances onto different
    /// refs/revisions resyncs each against its own body.
    pub asset_bodies: std::collections::BTreeMap<(String, u32), SceneAssetDocument>,
    /// Project store for ops whose effect is a store file rather than
    /// a current-document mutation (TASK-375 gallery scene-file ops).
    /// `None` fails those ops typed at apply — never a silent no-op.
    /// Real apply paths wire it from the composition root
    /// (`ports_bridge::with_project_store`); preview/trial paths pass
    /// a store-less context so a discarded preview writes nothing.
    pub project_store: Option<std::sync::Arc<dyn editor_model::ports::ProjectStore>>,
}

impl std::fmt::Debug for ProcessorContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcessorContext")
            .field("asset_body", &self.asset_body)
            .field("asset_bodies", &self.asset_bodies.keys().collect::<Vec<_>>())
            .field(
                "project_store",
                &self.project_store.as_ref().map(|_| "<project store>"),
            )
            .finish()
    }
}

impl ProcessorContext {
    /// Construct an empty context for commands that don't need external resources.
    pub fn empty() -> Self {
        ProcessorContext::default()
    }

    /// Construct a context with an explicitly resolved asset body.
    ///
    /// Use this when the asset body is already available from EditorSession
    /// state (e.g., when routing through the kernel at the WASM boundary).
    pub fn with_asset_body(asset_body: Option<SceneAssetDocument>) -> Self {
        let mut asset_bodies = std::collections::BTreeMap::new();
        if let Some(body) = &asset_body {
            asset_bodies.insert((body.logical_path.clone(), body.version), body.clone());
        }
        ProcessorContext {
            asset_body,
            asset_bodies,
            project_store: None,
        }
    }

    /// Register resolved asset bodies for `ReplaceInstanceAsset`
    /// resync (TASK-698), keyed by `(logical_path, version)` — the
    /// same identity a replace intent carries as
    /// `(new_asset_ref, new_asset_version)`.
    pub fn with_asset_bodies(
        mut self,
        bodies: impl IntoIterator<Item = SceneAssetDocument>,
    ) -> Self {
        for body in bodies {
            self.asset_bodies
                .insert((body.logical_path.clone(), body.version), body);
        }
        self
    }

    /// Resolve the body a `ReplaceInstanceAsset` intent must resync
    /// against (TASK-698): the registered body for exactly
    /// `(new_asset_ref, new_asset_version)`, else the legacy single
    /// body when it matches that identity exactly. A body for any
    /// other ref/revision never resolves — the caller keeps the
    /// legacy no-resync path instead of corrupting overrides against
    /// the wrong asset.
    pub(crate) fn resolve_asset_body(
        &self,
        new_asset_ref: &AssetReference,
        new_asset_version: u32,
    ) -> Option<&SceneAssetDocument> {
        if let Some(body) = self
            .asset_bodies
            .get(&(new_asset_ref.as_str().to_string(), new_asset_version))
        {
            return Some(body);
        }
        self.asset_body.as_ref().filter(|body| {
            body.logical_path == new_asset_ref.as_str() && body.version == new_asset_version
        })
    }

    /// Attach the project store (TASK-375): gallery scene-file ops
    /// apply against it; every other op ignores it.
    pub fn with_project_store(
        mut self,
        project_store: Option<std::sync::Arc<dyn editor_model::ports::ProjectStore>>,
    ) -> Self {
        self.project_store = project_store;
        self
    }
}

/// Find an entity by id and return a mutable reference.
fn find_entity_mut<'a>(
    doc: &'a mut SceneDocument,
    id: &StableId,
) -> Result<&'a mut Entity, CommandError> {
    doc.entities
        .iter_mut()
        .find(|e| &e.id == id)
        .ok_or_else(|| CommandError::EntityNotFound(id.clone()))
}

/// Find an entity by id and return an immutable reference.
fn find_entity<'a>(doc: &'a SceneDocument, id: &StableId) -> Result<&'a Entity, CommandError> {
    doc.entities
        .iter()
        .find(|e| &e.id == id)
        .ok_or_else(|| CommandError::EntityNotFound(id.clone()))
}

/// TASK-486/TASK-506 — component cardinality: singleton per
/// `type_id` on each entity. The rule itself is the shared pure
/// policy in `editor_model::command` (`ensure_singleton_for_add`,
/// `ensure_singleton_for_new_entity`, `unique_component_index`),
/// used identically by this processor, the native authoring
/// service, and the scene-asset operation log; this module keeps
/// only its command-shaped wiring (validate/apply agreement,
/// `BatchFailed` indices). Legacy documents may still carry
/// duplicates (loaded data is never rewritten silently):
/// operations addressing a duplicated type fail typed with
/// [`CommandError::DuplicateComponent`] — except `RemoveComponent`,
/// which removes the first remaining copy per explicit command so
/// reconciliation is possible copy by copy.

/// Set a field at a dotted path within a JSON object. Returns the old value.
///
/// Path navigation: split on '.', navigate to parent, set leaf.
/// For `"translation.x"` on `{"translation": {"x": 0, "y": 0}}`,
/// the result is `{"translation": {"x": <new>, "y": 0}}`.
///
/// NOTE: This is the same pattern as `asset_command::set_field_path_vec`
/// but accepts a dotted `&str` instead of `Vec<String>`. Per ADR-0007, the
/// two command surfaces stay independent — no logic unification.
fn set_field_path(
    value: &mut serde_json::Value,
    path: &str,
    new: serde_json::Value,
) -> Result<serde_json::Value, CommandError> {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() || (parts.len() == 1 && parts[0].is_empty()) {
        return Err(CommandError::FieldNotFound(path.to_string()));
    }
    let mut current = value;
    for part in &parts[..parts.len() - 1] {
        current = current
            .as_object_mut()
            .ok_or_else(|| CommandError::FieldNotFound(path.to_string()))?
            .get_mut(*part)
            .ok_or_else(|| CommandError::FieldNotFound(path.to_string()))?;
    }
    let leaf = parts.last().unwrap();
    let obj = current
        .as_object_mut()
        .ok_or_else(|| CommandError::FieldNotFound(path.to_string()))?;
    let old = obj
        .get(*leaf)
        .ok_or_else(|| CommandError::FieldNotFound(path.to_string()))?
        .clone();
    obj.insert(leaf.to_string(), new);
    Ok(old)
}

/// TASK-78: materialize schema-declared defaults into a component's
/// `values`, inserting only keys that are absent.
///
/// The GUI dispatches `AddComponent` with `values = {}` and
/// `SetComponentField` can only edit pre-existing keys, so without this
/// a freshly added component renders an empty card with no editable
/// fields (no sprite picker, no color, no anchor). Only fields whose
/// schema `FieldDef.default` is non-null are materialized: a null
/// default is how authored schemas declare "no default", and values
/// must never be invented outside the schema. An uninitialized
/// registry or unknown type leaves `values` untouched (validation
/// already rejects unknown schemas on the AddComponent path; the
/// CreateEntity path must stay usable in tests without a registry).
fn materialize_schema_defaults(values: &mut serde_json::Value, type_id: &str) {
    use editor_model::ports::UserSchemaRegistryPort;

    let Some(registry) = crate::ports_bridge::with_user_schema_registry() else {
        return;
    };
    let schema = {
        let Ok(guard) = registry.lock() else {
            return;
        };
        guard.get(type_id)
    };
    let Some(schema) = schema else {
        return;
    };
    if values.is_null() && schema.fields.iter().any(|field| !field.default.is_null()) {
        *values = serde_json::Value::Object(serde_json::Map::new());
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

/// TASK-572 — field-value type policy: when the registry resolves
/// the type's schema, judge a `SetComponentField` value against the
/// schema-declared field type (the shared pure policy in
/// `editor_model::schema::validate_field_value`, also consumed by
/// the native authoring service). No registry or unknown schema →
/// `None` (not policed, exactly as before this policy; tests
/// without a registry stay usable). Returns the typed rejection
/// cause with the policy message verbatim.
fn field_type_rejection(
    type_id: &editor_model::schema::ComponentTypeId,
    field_path: &str,
    value: &serde_json::Value,
) -> Option<CommandError> {
    use editor_model::ports::UserSchemaRegistryPort;

    let registry = crate::ports_bridge::with_user_schema_registry()?;
    let schema = {
        let guard = registry.lock().ok()?;
        guard.get(type_id.as_str())
    }?;
    editor_model::schema::validate_field_value(&schema, field_path, value)
        .err()
        .map(CommandError::InvalidArgument)
}

/// Validate a command against the document and schema registry, without mutating.
/// Returns `Ok(())` if the command can be applied, or `Err(CommandError)` otherwise.
/// Shared cause text for gallery scene-file ops inside a Batch
/// (TASK-479 boundary; enforced identically by `validate`'s
/// simulation and by `apply_batch_commands` at apply time).
const BATCH_GALLERY_MESSAGE: &str = "gallery scene-file ops are not valid inside a Batch: \
     a document snapshot cannot roll back a project-store \
     write; issue the gallery op as a single operation";

/// TASK-515: homogeneous field-write batch pre-check. Applies only
/// when every child is `SetComponentField` with the same `type_id`
/// and `field_path` (the shape every multi-edit inverse batch has):
/// same-path writes replace only the leaf value, so entity /
/// component / field-path validity of every child is identical
/// against the original document and against every sequential
/// intermediate state. One indexed pass then returns the same
/// first failure (`BatchFailed { index, cause }`, single-child
/// causes) as the sequential simulation, without the clone +
/// temp-apply pass. `None` = not applicable; caller simulates.
fn validate_homogeneous_set_batch(
    doc: &SceneDocument,
    commands: &[Command],
) -> Option<Result<(), CommandError>> {
    let (first_type, first_path) = match commands.first() {
        Some(Command::SetComponentField {
            type_id,
            field_path,
            ..
        }) => (type_id, field_path),
        _ => return None,
    };
    if !commands.iter().all(|c| {
        matches!(c, Command::SetComponentField { type_id, field_path, .. }
            if type_id == first_type && field_path == first_path)
    }) {
        return None;
    }
    let mut by_id: std::collections::HashMap<&str, &Entity> =
        std::collections::HashMap::with_capacity(doc.entities.len());
    for entity in &doc.entities {
        by_id.entry(entity.id.as_str()).or_insert(entity);
    }
    let parts: Vec<&str> = first_path.split('.').collect();
    for (index, c) in commands.iter().enumerate() {
        let Command::SetComponentField {
            entity_id, value, ..
        } = c
        else {
            unreachable!("homogeneity checked above")
        };
        let fail = |source: CommandError| CommandError::BatchFailed {
            index,
            source: Box::new(source),
        };
        let Some(entity) = by_id.get(entity_id.as_str()).copied() else {
            return Some(Err(fail(CommandError::EntityNotFound(entity_id.clone()))));
        };
        if let Err(dup) = unique_component_index(entity_id, &entity.components, first_type) {
            return Some(Err(fail(dup)));
        }
        let Some(component) = entity.components.iter().find(|c| &c.type_id == first_type) else {
            return Some(Err(fail(CommandError::UnknownSchema(first_type.clone()))));
        };
        let mut current = &component.values;
        for part in &parts {
            match current.as_object().and_then(|o| o.get(*part)) {
                Some(next) => current = next,
                None => return Some(Err(fail(CommandError::FieldNotFound(first_path.clone())))),
            }
        }
        // TASK-572: per-child value type, after that child's
        // existence checks — the same first-failure order the
        // sequential simulation (validate per child) produces.
        if let Some(cause) = field_type_rejection(first_type, first_path, value) {
            return Some(Err(fail(cause)));
        }
    }
    Some(Ok(()))
}

pub fn validate(doc: &SceneDocument, cmd: &Command) -> Result<(), CommandError> {
    match cmd {
        Command::Noop {} => {}
        Command::CreateEntity { id, components, .. } => {
            if doc.entities.iter().any(|e| &e.id == id) {
                return Err(CommandError::DuplicateId(id.clone()));
            }
            // TASK-486/506: singleton cardinality also bounds
            // creation — a new entity cannot be born with two
            // copies of a type (shared policy in editor-model).
            ensure_singleton_for_new_entity(id, components)?;
            // TASK-810: a component type with no registered schema is
            // rejected typed before anything is written, exactly like
            // AddComponent (no partial creation). Skipped when no
            // registry is installed so registry-less unit tests keep
            // creating entities (same rule as
            // `materialize_schema_defaults`).
            if crate::ports_bridge::with_user_schema_registry().is_some() {
                for component in components {
                    if crate::schema::get_schema(component.type_id.as_str()).is_none() {
                        return Err(CommandError::UnknownSchema(component.type_id.clone()));
                    }
                }
            }
        }
        Command::DeleteEntity { id } => {
            find_entity(doc, id)?;
        }
        // TASK-491: exact-restore inverses only recreate previously
        // existing data. RestoreEntity's sole hard precondition is that
        // the id is currently absent; index/children are clamped or
        // best-effort at apply (linear history guarantees them).
        Command::RestoreEntity { entity, .. } => {
            if doc.entities.iter().any(|e| e.id == entity.id) {
                return Err(CommandError::DuplicateId(entity.id.clone()));
            }
        }
        // TASK-491: no singleton/schema check — the instance existed
        // before removal (legacy duplicates included), so recreating
        // it must not be rejected as a duplicate public add.
        Command::RestoreComponent { entity_id, .. } => {
            find_entity(doc, entity_id)?;
        }
        Command::RemoveComponentAt { entity_id, index } => {
            let entity = find_entity(doc, entity_id)?;
            if *index >= entity.components.len() {
                return Err(CommandError::InvalidArgument(format!(
                    "RemoveComponentAt: index {index} out of range for entity {} with {} components",
                    entity_id,
                    entity.components.len()
                )));
            }
        }
        Command::AddComponent {
            entity_id, type_id, ..
        } => {
            let entity = find_entity(doc, entity_id)?;
            if crate::schema::get_schema(type_id).is_none() {
                return Err(CommandError::UnknownSchema(type_id.clone()));
            }
            // TASK-486/506: a duplicate high (second copy of a type
            // the entity already owns) is rejected typed via the
            // shared policy — never silently appended and later
            // edited/removed find-first.
            ensure_singleton_for_add(entity_id, &entity.components, type_id)?;
        }
        Command::RemoveComponent { entity_id, type_id } => {
            let entity = find_entity(doc, entity_id)?;
            if !entity.components.iter().any(|c| &c.type_id == type_id) {
                // No-op: valid but produces self-inverse
            }
            // TASK-486: on a legacy document with duplicates this stays
            // valid — apply removes the first remaining copy, so each
            // explicit command reconciles exactly one copy. Nothing is
            // removed without a command.
        }
        Command::SetComponentField {
            entity_id,
            type_id,
            field_path,
            value,
        } => {
            let entity = find_entity(doc, entity_id)?;
            // TASK-486/506: on a legacy document carrying duplicates
            // the destination is ambiguous — the shared resolution
            // rejects typed instead of editing whichever copy
            // happens to be first. Zero copies falls through to the
            // existing UnknownSchema cause below.
            unique_component_index(entity_id, &entity.components, type_id)?;
            let component = entity
                .components
                .iter()
                .find(|c| &c.type_id == type_id)
                .ok_or_else(|| CommandError::UnknownSchema(type_id.clone()))?;
            // Verify field path exists
            let parts: Vec<&str> = field_path.split('.').collect();
            let mut current = &component.values;
            for part in &parts {
                current = current
                    .as_object()
                    .and_then(|o| o.get(*part))
                    .ok_or_else(|| CommandError::FieldNotFound(field_path.clone()))?;
            }
            // TASK-572: value type against the schema, after
            // existence (a missing field keeps FieldNotFound).
            if let Some(cause) = field_type_rejection(type_id, field_path, value) {
                return Err(cause);
            }
        }
        // TASK-475: validate and apply must agree on every destination.
        // The editor-model contract pre-filters destinations (the GUI
        // only dispatches entities that own `type_id` and carry the
        // field), so a destination that would fail at apply time is
        // rejected here, before anything is written: a missing
        // component surfaces as the same public
        // `BatchFailed { index, UnknownSchema }` the inner fan-out used
        // to produce, and a missing field keeps the direct
        // `FieldNotFound("<path> (entity <id>)")` cause. Indices are
        // positions in `entity_ids` (request order), matching the
        // former inner-batch indices. TASK-486 fixes the cardinality
        // question this comment deferred: a destination whose entity
        // carries duplicate copies of `type_id` (legacy document) is
        // rejected with `BatchFailed { index, DuplicateComponent }`
        // instead of editing the first copy find-first.
        Command::SetComponentFieldOnMultiple {
            entity_ids,
            type_id,
            field_path,
            value,
        } => {
            if entity_ids.is_empty() {
                return Err(CommandError::InvalidArgument(
                    "SetComponentFieldOnMultiple: empty entity_ids".to_string(),
                ));
            }
            // De-duplication check (HashSet, one pass).
            let mut seen: std::collections::HashSet<&StableId> =
                std::collections::HashSet::with_capacity(entity_ids.len());
            for id in entity_ids {
                if !seen.insert(id) {
                    return Err(CommandError::InvalidArgument(format!(
                        "SetComponentFieldOnMultiple: duplicate entity_id {}",
                        id
                    )));
                }
            }
            // One document pass builds the id index (first entity with
            // a given id wins, as `find_entity` did); destinations are
            // then resolved in request order without per-id scans.
            let mut by_id: std::collections::HashMap<&str, &Entity> =
                std::collections::HashMap::with_capacity(doc.entities.len());
            for entity in &doc.entities {
                by_id.entry(entity.id.as_str()).or_insert(entity);
            }
            let parts: Vec<&str> = field_path.split('.').collect();
            for (index, id) in entity_ids.iter().enumerate() {
                let entity = by_id
                    .get(id.as_str())
                    .ok_or_else(|| CommandError::EntityNotFound(id.clone()))?;
                // TASK-486/506: ambiguous destination (legacy
                // duplicates) rejects at this destination's request
                // index via the shared resolution.
                if let Err(dup) = unique_component_index(id, &entity.components, type_id) {
                    return Err(CommandError::BatchFailed {
                        index,
                        source: Box::new(dup),
                    });
                }
                let component = entity
                    .components
                    .iter()
                    .find(|c| &c.type_id == type_id)
                    .ok_or_else(|| CommandError::BatchFailed {
                        index,
                        source: Box::new(CommandError::UnknownSchema(type_id.clone())),
                    })?;
                let mut current = &component.values;
                for part in &parts {
                    current = current
                        .as_object()
                        .and_then(|o| o.get(*part))
                        .ok_or_else(|| {
                            CommandError::FieldNotFound(format!("{} (entity {})", field_path, id))
                        })?;
                }
            }
            // TASK-572: the one shared value is judged against the
            // schema-declared field type after every destination
            // resolved, before anything is applied. Like the
            // empty/duplicated-ids shape failures above, this is a
            // command-level cause, not a destination-indexed one.
            if let Some(cause) = field_type_rejection(type_id, field_path, value) {
                return Err(cause);
            }
        }
        Command::ReparentEntity {
            entity_id,
            new_parent,
            ..
        } => {
            find_entity(doc, entity_id)?;
            if let Some(new_p) = new_parent {
                // TASK-683: shared hierarchy verdict (`editor_model::hierarchy`),
                // replacing the former local linear walk. Diagnostic mapping:
                // a cycle this move itself closes keeps `WouldCreateCycle`
                // unchanged; a missing parent id (the proposed parent, or a
                // dangling ancestor the former walk conflated with a valid
                // tree) keeps `EntityNotFound` naming the missing id; a cycle
                // already present in the stored document (the former walk
                // looped forever) rejects as `InvalidArgument` with its own
                // message instead of creating or hiding a cycle.
                match check_reparent(doc, entity_id, new_p) {
                    Ok(()) => {}
                    Err(ReparentError::IntroducedCycle) => {
                        return Err(CommandError::WouldCreateCycle(entity_id.clone()));
                    }
                    Err(ReparentError::MissingParent(missing)) => {
                        return Err(CommandError::EntityNotFound(missing));
                    }
                    Err(ReparentError::PreExistingCycle(repeated)) => {
                        return Err(CommandError::InvalidArgument(format!(
                            "Reparent blocked: scene hierarchy already contains a cycle at {repeated}"
                        )));
                    }
                }
            }
        }
        Command::RenameEntity { entity_id, .. } => {
            find_entity(doc, entity_id)?;
        }
        Command::CreateSceneComponent { .. } => {
            return Err(editor_model::command::CommandError::Unsupported(
                "CreateSceneComponent must be applied via command_scene_component::apply_create"
                    .to_string(),
            ));
        }
        Command::UpdateSceneComponentFields { .. } => {
            return Err(editor_model::command::CommandError::Unsupported(
                "UpdateSceneComponentFields must be applied via command_scene_component::apply_update".to_string()
            ));
        }
        Command::BindSceneToSchema { .. } => {
            return Err(editor_model::command::CommandError::Unsupported(
                "BindSceneToSchema must be applied via command_scene_component::apply_bind"
                    .to_string(),
            ));
        }
        Command::Batch { commands, .. } => {
            // Validate each command in order. Snapshot doc state in memory for
            // accurate validation (later commands see earlier ones).
            // TASK-479: gallery scene-file ops are rejected here, before
            // the simulation applies anything — a batch snapshot cannot
            // roll back a project-store write, so the combination has
            // no transactional guarantee (see module "Batch boundary").
            // The in-loop position preserves sequential precedence: an
            // earlier child's own failure still surfaces first. Nested
            // batches recurse into this arm, so depth is covered.
            // TASK-515: a homogeneous field-write batch (every
            // multi-edit inverse has this shape) validates in one
            // indexed pass with identical first-failure semantics;
            // anything else keeps the sequential simulation below.
            if let Some(result) = validate_homogeneous_set_batch(doc, commands) {
                result?;
                return Ok(());
            }
            let mut temp_doc = doc.clone();
            for (i, c) in commands.iter().enumerate() {
                if matches!(
                    c,
                    Command::CreateGallerySceneFile { .. } | Command::RemoveGallerySceneFile { .. }
                ) {
                    return Err(CommandError::BatchFailed {
                        index: i,
                        source: Box::new(CommandError::Unsupported(
                            BATCH_GALLERY_MESSAGE.to_string(),
                        )),
                    });
                }
                validate(&temp_doc, c).map_err(|e| CommandError::BatchFailed {
                    index: i,
                    source: Box::new(e),
                })?;
                // Apply to temp doc so subsequent validates see the effect
                apply(&mut temp_doc, c).map_err(|e| CommandError::BatchFailed {
                    index: i,
                    source: Box::new(e),
                })?;
            }
        }
        Command::PlaceInstance { instance_id, .. } => {
            // Instance ID must not already exist
            if doc.instances.contains_key(instance_id) {
                return Err(CommandError::DuplicateId(instance_id.clone()));
            }
        }
        Command::RemoveInstance { instance_id } => {
            // Instance must exist
            if !doc.instances.contains_key(instance_id) {
                return Err(CommandError::InstanceNotFound(instance_id.clone()));
            }
        }
        Command::ReplaceInstanceAsset { instance_id, .. } => {
            // Instance must exist
            if !doc.instances.contains_key(instance_id) {
                return Err(CommandError::InstanceNotFound(instance_id.clone()));
            }
        }
        Command::UpsertOverride { instance_id, .. } => {
            // Instance must exist
            if !doc.instances.contains_key(instance_id) {
                return Err(CommandError::InstanceNotFound(instance_id.clone()));
            }
        }
        Command::RevertOverride { instance_id, .. } => {
            // Instance must exist
            if !doc.instances.contains_key(instance_id) {
                return Err(CommandError::InstanceNotFound(instance_id.clone()));
            }
        }
        Command::World(_) => {
            return Err(editor_model::command::CommandError::Unsupported(
                "World commands must be applied via WorldDocumentApplier".to_string(),
            ));
        }
        Command::SetRigStudioState { state } => {
            if let Some(state) = state {
                state.validate().map_err(|e| {
                    CommandError::Unsupported(format!("invalid rig studio state: {e}"))
                })?;
            }
        }
        Command::SetAtlasStudioState { state } => {
            if let Some(state) = state {
                state.validate().map_err(|e| {
                    CommandError::Unsupported(format!("invalid atlas studio state: {e}"))
                })?;
            }
        }
        Command::SetPhysicsStudioState { state } => {
            if let Some(state) = state {
                state.validate().map_err(|e| {
                    CommandError::Unsupported(format!("invalid physics studio state: {e}"))
                })?;
            }
        }
        Command::SetSpriteStudioState { state } => {
            if let Some(state) = state {
                state.validate().map_err(|e| {
                    CommandError::Unsupported(format!("invalid sprite studio state: {e}"))
                })?;
            }
        }
        Command::SetWorldStudioState { state } => {
            if let Some(state) = state {
                state.validate().map_err(|e| {
                    CommandError::Unsupported(format!("invalid world studio state: {e}"))
                })?;
            }
        }
        // TASK-375: structural validation only (the store collision
        // check needs the apply context's store and runs at apply).
        Command::CreateGallerySceneFile {
            entry_id,
            target_path,
            document,
        }
        | Command::RemoveGallerySceneFile {
            entry_id,
            target_path,
            document,
        } => {
            validate_gallery_scene_file_target(entry_id, target_path, document)?;
        }
    }
    Ok(())
}

/// Public-frontier validation (TASK-507): [`validate`] plus the
/// history-authority gate — a history-internal restore variant (or a
/// batch containing one, at any nesting depth) rejects typed with
/// [`CommandError::HistoryInternalCommand`] before any document
/// check, and validates exactly like [`validate`] otherwise. The
/// kernel's scene preflight and public SDK callers use this; the
/// internal history lane uses plain [`validate`].
pub fn validate_public(doc: &SceneDocument, cmd: &Command) -> Result<(), CommandError> {
    cmd.ensure_admissible_as_public()?;
    ensure_no_replace_memento_as_public(cmd)?;
    validate(doc, cmd)
}

/// TASK-698 public authority gate for the `ReplaceInstanceAsset`
/// exact-restore memento: a replace carrying `captured_old` is a
/// history-internal restore (the processor generates it as an
/// inverse; undo/redo/rollback consume it), never a public editing
/// order — honoring it publicly would let any client fabricate
/// arbitrary instance state (id_map, overrides) in one command.
/// Walks batches recursively with `BatchFailed` indices, mirroring
/// [`Command::ensure_admissible_as_public`]. The internal history
/// lane (`apply`/`apply_with_context`, operation-log inverses,
/// kernel rollback) never consults this gate.
pub(crate) fn ensure_no_replace_memento_as_public(
    cmd: &Command,
) -> Result<(), CommandError> {
    match cmd {
        Command::ReplaceInstanceAsset {
            captured_old: Some(_),
            ..
        } => Err(CommandError::HistoryInternalCommand {
            kind: "ReplaceInstanceAsset",
        }),
        Command::Batch { commands, .. } => {
            for (index, child) in commands.iter().enumerate() {
                ensure_no_replace_memento_as_public(child).map_err(|e| {
                    CommandError::BatchFailed {
                        index,
                        source: Box::new(e),
                    }
                })?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Structural validation shared by the gallery scene-file pair
/// (TASK-375): a named entry, a store-relative target without `..`
/// escapes, and a carried document with a scene id. Pure — touches
/// no store and no document.
fn validate_gallery_scene_file_target(
    entry_id: &str,
    target_path: &str,
    document: &SceneDocument,
) -> Result<(), CommandError> {
    if entry_id.trim().is_empty() {
        return Err(CommandError::InvalidArgument(
            "gallery scene-file op: entry_id must be non-empty".to_string(),
        ));
    }
    let path = std::path::Path::new(target_path);
    let root_relative = !target_path.is_empty()
        && !path.is_absolute()
        && path.components().all(|c| {
            matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        });
    if !root_relative {
        return Err(CommandError::InvalidArgument(format!(
            "gallery scene-file op: target_path '{target_path}' must be a store-relative path without '..'"
        )));
    }
    if document.scene_id.trim().is_empty() {
        return Err(CommandError::InvalidArgument(
            "gallery scene-file op: document scene_id must be non-empty".to_string(),
        ));
    }
    Ok(())
}

/// Canonical bytes for a gallery scene file (TASK-375): exactly the
/// derivation the native gallery instantiate writes — it lives on
/// the model (`SceneDocument::canonical_bytes`, which the native
/// `canonical_scene_bytes` helper delegates to) because the
/// application helper is native-gated and this processor also
/// compiles for wasm32.
fn gallery_canonical_bytes(document: &SceneDocument) -> Vec<u8> {
    document.canonical_bytes()
}

/// Apply one gallery scene-file op against a store (TASK-375; the
/// current document is never mutated by these ops).
///
/// Create: refuse a target that exists with different bytes
/// (collision — the existing file is left untouched), accept the
/// same bytes idempotently (a preview/trial may have created it),
/// otherwise write the canonical bytes. Remove: delete only when
/// the current bytes still equal the carried document's canonical
/// bytes (a user-edited file fails typed instead of being deleted);
/// an absent target is an idempotent no-op. Inverses swap the two
/// variants carrying the same document, so undo/redo round-trip
/// byte-exactly.
fn apply_gallery_scene_file(
    cmd: &Command,
    store: &dyn editor_model::ports::ProjectStore,
) -> Result<Command, CommandError> {
    let (entry_id, target_path, document, create) = match cmd {
        Command::CreateGallerySceneFile {
            entry_id,
            target_path,
            document,
        } => (entry_id, target_path, document, true),
        Command::RemoveGallerySceneFile {
            entry_id,
            target_path,
            document,
        } => (entry_id, target_path, document, false),
        _ => unreachable!("apply_gallery_scene_file called with a non-gallery op"),
    };
    let expected = gallery_canonical_bytes(document);
    let inverse = if create {
        Command::RemoveGallerySceneFile {
            entry_id: entry_id.clone(),
            target_path: target_path.clone(),
            document: document.clone(),
        }
    } else {
        Command::CreateGallerySceneFile {
            entry_id: entry_id.clone(),
            target_path: target_path.clone(),
            document: document.clone(),
        }
    };
    let store_err = |e: editor_model::ports::StoreError| {
        CommandError::Other(format!(
            "gallery scene-file op on '{target_path}': store error: {e}"
        ))
    };
    if create {
        if store.exists(target_path).map_err(store_err)? {
            let existing = store.read(target_path).map_err(store_err)?;
            if existing != expected {
                return Err(CommandError::InvalidArgument(format!(
                    "gallery scene-file create: target '{target_path}' already exists with different content; refusing to overwrite"
                )));
            }
            // Same bytes already there (idempotent re-apply).
            return Ok(inverse);
        }
        store
            .write(target_path, &expected, false)
            .map_err(store_err)?;
        Ok(inverse)
    } else {
        if !store.exists(target_path).map_err(store_err)? {
            // Already gone (idempotent re-apply during undo trials).
            return Ok(inverse);
        }
        let existing = store.read(target_path).map_err(store_err)?;
        if existing != expected {
            return Err(CommandError::InvalidArgument(format!(
                "gallery scene-file remove: target '{target_path}' no longer matches the created bytes; refusing to delete a modified file"
            )));
        }
        store.delete(target_path).map_err(store_err)?;
        Ok(inverse)
    }
}

/// Apply a command to the document, returning the inverse command.
///
/// Validation runs first; if it fails, the document is unchanged.
///
/// NOTE (T-02-03): This function now uses [`ProcessorContext::empty()`]
/// instead of `from_globals()`. For commands that need the asset body
/// (ReplaceInstanceAsset), use [`apply_with_context`] and pass a context
/// resolved from EditorSession state at the WASM boundary.
pub fn apply(doc: &mut SceneDocument, cmd: &Command) -> Result<Command, CommandError> {
    let ctx = ProcessorContext::empty();
    apply_with_context(doc, cmd, &ctx)
}

/// Public-frontier apply (TASK-507): [`apply`] gated by
/// [`Command::ensure_admissible_as_public`] — history-internal
/// restore variants (also nested in batches) reject typed before
/// anything mutates, so a grouped public order cannot partially
/// apply its admissible prefix. Public SDK/direct callers use this;
/// undo/redo/rollback keep plain [`apply`].
pub fn apply_public(doc: &mut SceneDocument, cmd: &Command) -> Result<Command, CommandError> {
    let ctx = ProcessorContext::empty();
    apply_public_with_context(doc, cmd, &ctx)
}

/// Public-frontier [`apply_with_context`] (TASK-507): the authority
/// gate runs on the whole command (batch children included) before
/// delegating to the internal primitive.
pub fn apply_public_with_context(
    doc: &mut SceneDocument,
    cmd: &Command,
    ctx: &ProcessorContext,
) -> Result<Command, CommandError> {
    cmd.ensure_admissible_as_public()?;
    ensure_no_replace_memento_as_public(cmd)?;
    apply_with_context(doc, cmd, ctx)
}

/// Apply a batch's commands in order, returning the reversed inverse
/// batch. CRIT-2: snapshot the doc before the batch; on any command
/// failure restore the snapshot instead of applying inverses in
/// sequence (inverse-by-inverse rollback silently discards errors via
/// `let _ = apply(...)`, so a failing inverse would leave the doc
/// partially mutated). Extracted (TASK-475) so the post-write
/// restoration path can be exercised directly in unit tests.
/// TASK-497: `apply_with_context` dispatches a Batch straight here
/// (no pre-validation simulation); each child is validated by its
/// own `apply_with_context` against the sequential real state, so
/// causes/indices match the simulation exactly while the clone +
/// temp-apply pass is not repeated.
///
/// TASK-479 context rule: children run with a context derived from
/// `ctx` that keeps the resolved asset body (read-only input, so a
/// batched `ReplaceInstanceAsset` resyncs exactly like the single
/// apply) but **strips the project store** — a store write cannot be
/// rolled back by the document snapshot, so no batch child may ever
/// write externally. Gallery ops inside a batch are already rejected
/// at validate; stripping the store keeps that guarantee structural
/// even for direct callers of this helper.
fn apply_batch_commands(
    doc: &mut SceneDocument,
    commands: &[Command],
    ctx: &ProcessorContext,
) -> Result<Command, CommandError> {
    // TASK-515 fast lanes measured at 10k entities / 1000
    // destinations (task515_full_path_bench): the general path
    // below costs ~95 ms per Batch apply/undo/redo because every
    // child re-scans the document linearly (validate + find) on
    // top of a full snapshot clone, against ~3 ms for the indexed
    // Multi apply of the same destinations. Homogeneous batches
    // of single-entity component ops resolve destinations through
    // one index instead, interleaved in request order so every
    // child still validates and writes against the sequential
    // state exactly as the general path does; rollback replays
    // captured pre-values/positions in reverse instead of the
    // snapshot. Inverse shapes, `BatchFailed { index, cause }`
    // wrapping and first-failure precedence are unchanged.
    // Mixed batches (and `RestoreEntity`, whose inserts shift
    // entity indices) keep the general path.
    if !commands.is_empty()
        && commands
            .iter()
            .all(|c| matches!(c, Command::SetComponentField { .. }))
    {
        return apply_set_batch_indexed(doc, commands);
    }
    if !commands.is_empty()
        && commands
            .iter()
            .all(|c| matches!(c, Command::RestoreComponent { .. }))
    {
        return apply_restore_component_batch_indexed(doc, commands);
    }
    if !commands.is_empty()
        && commands
            .iter()
            .all(|c| matches!(c, Command::RemoveComponent { .. }))
    {
        return apply_remove_component_batch_indexed(doc, commands);
    }
    // TASK-698: children inherit every resolved body (single + table)
    // so each batched replace resolves its own ref/revision; the
    // project store stays stripped (TASK-479).
    let child_ctx = ProcessorContext {
        asset_body: ctx.asset_body.clone(),
        asset_bodies: ctx.asset_bodies.clone(),
        project_store: None,
    };
    let snapshot = doc.clone();
    let mut inverses: Vec<Command> = Vec::new();
    for (i, c) in commands.iter().enumerate() {
        // TASK-479 boundary, enforced here as well as in
        // `validate`: a gallery op at this position rejects before
        // it is applied (earlier children already applied are rolled
        // back via the snapshot; children never write externally —
        // `child_ctx` strips the store), with the same typed cause
        // and index the simulation produces.
        if matches!(
            c,
            Command::CreateGallerySceneFile { .. } | Command::RemoveGallerySceneFile { .. }
        ) {
            *doc = snapshot;
            return Err(CommandError::BatchFailed {
                index: i,
                source: Box::new(CommandError::Unsupported(BATCH_GALLERY_MESSAGE.to_string())),
            });
        }
        match apply_with_context(doc, c, &child_ctx) {
            Ok(inv) => inverses.push(inv),
            Err(e) => {
                *doc = snapshot;
                return Err(CommandError::BatchFailed {
                    index: i,
                    source: Box::new(e),
                });
            }
        }
    }
    inverses.reverse();
    Ok(Command::Batch {
        label: "inverse".to_string(),
        commands: inverses,
    })
}

/// TASK-515 indexed lane for a batch of `SetComponentField`
/// children (see `apply_batch_commands`). Destinations resolve
/// through one first-wins id index (as `find_entity` did); checks
/// and writes interleave in request order against the sequential
/// state, mirroring single-child validate causes wrapped in
/// `BatchFailed { index, .. }`. Component positions stay valid
/// because a Set batch never adds or removes components, and
/// entity indices stay valid because it never adds or removes
/// entities. On failure, applied destinations are restored from
/// captured pre-values in reverse — the exact pre-batch state,
/// with no document snapshot.
fn apply_set_batch_indexed(
    doc: &mut SceneDocument,
    commands: &[Command],
) -> Result<Command, CommandError> {
    // Owned keys: the index must outlive interleaved writes.
    let mut by_id: std::collections::HashMap<String, usize> =
        std::collections::HashMap::with_capacity(doc.entities.len());
    for (idx, entity) in doc.entities.iter().enumerate() {
        by_id.entry(entity.id.as_str().to_string()).or_insert(idx);
    }
    let mut inverses: Vec<Command> = Vec::with_capacity(commands.len());
    // (entity index, component position, field path, pre-value).
    let mut applied: Vec<(usize, usize, String, serde_json::Value)> =
        Vec::with_capacity(commands.len());
    fn rollback_set_batch(
        doc: &mut SceneDocument,
        applied: &[(usize, usize, String, serde_json::Value)],
    ) {
        for (ent_idx, comp_pos, path, old) in applied.iter().rev() {
            let comp = &mut doc.entities[*ent_idx].components[*comp_pos];
            let _ = set_field_path(&mut comp.values, path, old.clone());
        }
    }
    for (index, c) in commands.iter().enumerate() {
        let Command::SetComponentField {
            entity_id,
            type_id,
            field_path,
            value,
        } = c
        else {
            unreachable!("apply_set_batch_indexed called with a non-Set batch")
        };
        let fail = |source: CommandError| CommandError::BatchFailed {
            index,
            source: Box::new(source),
        };
        let Some(&ent_idx) = by_id.get(entity_id.as_str()) else {
            rollback_set_batch(doc, &applied);
            return Err(fail(CommandError::EntityNotFound(entity_id.clone())));
        };
        let comp_pos =
            match unique_component_index(entity_id, &doc.entities[ent_idx].components, type_id) {
                Ok(Some(pos)) => pos,
                Ok(None) => {
                    rollback_set_batch(doc, &applied);
                    return Err(fail(CommandError::UnknownSchema(type_id.clone())));
                }
                Err(dup) => {
                    rollback_set_batch(doc, &applied);
                    return Err(fail(dup));
                }
            };
        // Field-path existence against the current sequential
        // state, with the single-child validate cause.
        let mut current = &doc.entities[ent_idx].components[comp_pos].values;
        let mut field_missing = false;
        for part in field_path.split('.') {
            match current.as_object().and_then(|o| o.get(part)) {
                Some(next) => current = next,
                None => {
                    field_missing = true;
                    break;
                }
            }
        }
        if field_missing {
            rollback_set_batch(doc, &applied);
            return Err(fail(CommandError::FieldNotFound(field_path.clone())));
        }
        let write_result = {
            let comp = &mut doc.entities[ent_idx].components[comp_pos];
            set_field_path(&mut comp.values, field_path, value.clone())
        };
        match write_result {
            Ok(old_value) => {
                applied.push((ent_idx, comp_pos, field_path.clone(), old_value.clone()));
                inverses.push(Command::SetComponentField {
                    entity_id: entity_id.clone(),
                    type_id: type_id.clone(),
                    field_path: field_path.clone(),
                    value: old_value,
                });
            }
            Err(e) => {
                rollback_set_batch(doc, &applied);
                return Err(fail(e));
            }
        }
    }
    inverses.reverse();
    Ok(Command::Batch {
        label: "inverse".to_string(),
        commands: inverses,
    })
}

/// TASK-515 indexed lane for a batch of `RestoreComponent`
/// children (the TASK-491 undo lane for remove batches): exact
/// verbatim inserts at captured indices, destinations resolved
/// through one index. Entity indices stay valid (a restore batch
/// never adds or removes entities); on failure the inserted
/// components are removed in reverse order, which also unshifts
/// same-entity inserts applied later.
fn apply_restore_component_batch_indexed(
    doc: &mut SceneDocument,
    commands: &[Command],
) -> Result<Command, CommandError> {
    let mut by_id: std::collections::HashMap<String, usize> =
        std::collections::HashMap::with_capacity(doc.entities.len());
    for (idx, entity) in doc.entities.iter().enumerate() {
        by_id.entry(entity.id.as_str().to_string()).or_insert(idx);
    }
    let mut inverses: Vec<Command> = Vec::with_capacity(commands.len());
    let mut inserted: Vec<(usize, usize)> = Vec::with_capacity(commands.len());
    for (index, c) in commands.iter().enumerate() {
        let Command::RestoreComponent {
            entity_id,
            type_id,
            values,
            index: at_index,
        } = c
        else {
            unreachable!("apply_restore_component_batch_indexed called with a non-restore batch")
        };
        let Some(&ent_idx) = by_id.get(entity_id.as_str()) else {
            for (done_idx, at) in inserted.iter().rev() {
                doc.entities[*done_idx].components.remove(*at);
            }
            return Err(CommandError::BatchFailed {
                index,
                source: Box::new(CommandError::EntityNotFound(entity_id.clone())),
            });
        };
        let at = (*at_index).min(doc.entities[ent_idx].components.len());
        doc.entities[ent_idx].components.insert(
            at,
            ComponentInstance {
                type_id: type_id.clone(),
                values: values.clone(),
            },
        );
        inserted.push((ent_idx, at));
        inverses.push(Command::RemoveComponentAt {
            entity_id: entity_id.clone(),
            index: at,
        });
    }
    inverses.reverse();
    Ok(Command::Batch {
        label: "inverse".to_string(),
        commands: inverses,
    })
}

/// TASK-515 indexed lane for a batch of `RemoveComponent`
/// children: first-copy removal (or self-inverse no-op) resolved
/// through one index, interleaved with the same checks the
/// single-child apply performs. On failure, removed components
/// are reinserted at their captured positions in reverse order —
/// the exact pre-batch state.
fn apply_remove_component_batch_indexed(
    doc: &mut SceneDocument,
    commands: &[Command],
) -> Result<Command, CommandError> {
    let mut by_id: std::collections::HashMap<String, usize> =
        std::collections::HashMap::with_capacity(doc.entities.len());
    for (idx, entity) in doc.entities.iter().enumerate() {
        by_id.entry(entity.id.as_str().to_string()).or_insert(idx);
    }
    let mut inverses: Vec<Command> = Vec::with_capacity(commands.len());
    // (entity index, removed position, removed instance).
    let mut removed: Vec<(usize, usize, ComponentInstance)> = Vec::with_capacity(commands.len());
    for (index, c) in commands.iter().enumerate() {
        let Command::RemoveComponent {
            entity_id, type_id, ..
        } = c
        else {
            unreachable!("apply_remove_component_batch_indexed called with a non-remove batch")
        };
        let Some(&ent_idx) = by_id.get(entity_id.as_str()) else {
            for (done_idx, pos, instance) in removed.iter().rev() {
                doc.entities[*done_idx]
                    .components
                    .insert(*pos, instance.clone());
            }
            return Err(CommandError::BatchFailed {
                index,
                source: Box::new(CommandError::EntityNotFound(entity_id.clone())),
            });
        };
        let entity = &mut doc.entities[ent_idx];
        match entity.components.iter().position(|c| &c.type_id == type_id) {
            Some(pos) => {
                let instance = entity.components.remove(pos);
                removed.push((ent_idx, pos, instance.clone()));
                inverses.push(Command::RestoreComponent {
                    entity_id: entity_id.clone(),
                    type_id: instance.type_id,
                    values: instance.values,
                    index: pos,
                });
            }
            None => inverses.push(Command::RemoveComponent {
                entity_id: entity_id.clone(),
                type_id: type_id.clone(),
            }),
        }
    }
    inverses.reverse();
    Ok(Command::Batch {
        label: "inverse".to_string(),
        commands: inverses,
    })
}

/// Like `apply` but uses an explicit `ProcessorContext`. Tests use this to
/// inject mock asset bodies without touching the global thread-locals.
pub fn apply_with_context(
    doc: &mut SceneDocument,
    cmd: &Command,
    ctx: &ProcessorContext,
) -> Result<Command, CommandError> {
    // Validate before mutating. TASK-497: a Batch skips this
    // pre-dispatch validation — `apply_batch_commands` validates
    // each child sequentially against the real document (the same
    // sequential states the validate simulation would build on a
    // clone) and restores the snapshot on any failure, so the
    // simulation pass (a full clone plus a validate+apply per
    // child) was pure repetition on the apply path. Public
    // `validate` is unchanged: standalone simulation callers
    // (kernel preflight) still get the full check.
    if !matches!(cmd, Command::Batch { .. }) {
        validate(doc, cmd)?;
    }

    match cmd {
        Command::Noop {} => Ok(Command::Noop {}),
        Command::CreateEntity {
            id,
            name,
            components,
        } => {
            // TASK-78: materialize schema defaults (incl. Sprite2D
            // asset/color/anchor) so the Inspector has editable keys;
            // TASK-58: then the Sprite2D material-preset keys, which are
            // not part of the schema.
            let mut components = components.clone();
            for component in &mut components {
                materialize_schema_defaults(&mut component.values, &component.type_id);
                if component.type_id
                    == editor_model::sprite_material::SPRITE2D_TYPE_ID
                {
                    editor_model::sprite_material::ensure_sprite_material_fields(
                        &mut component.values,
                    );
                }
            }
            doc.entities.push(Entity {
                id: id.clone(),
                local_id: LocalId::new(id.as_str()),
                name: name.clone(),
                parent: None,
                components,
                extension_data: Default::default(),
            });
            Ok(Command::DeleteEntity { id: id.clone() })
        }
        Command::DeleteEntity { id } => {
            let pos = doc
                .entities
                .iter()
                .position(|e| &e.id == id)
                .ok_or_else(|| CommandError::EntityNotFound(id.clone()))?;
            // TASK-491: capture the children about to be reparented so
            // the inverse can point them back at the restored entity.
            let reparented_children: Vec<StableId> = doc
                .entities
                .iter()
                .filter(|e| e.parent.as_ref() == Some(id))
                .map(|e| e.id.clone())
                .collect();
            let removed = doc.entities.remove(pos);
            // Reparent children to root
            for entity in doc.entities.iter_mut() {
                if entity.parent.as_ref() == Some(id) {
                    entity.parent = None;
                }
            }
            // TASK-491: exact memento instead of a rebuilding
            // CreateEntity — the whole entity (local_id, parent,
            // extension_data, components with duplicates and absent
            // keys) plus its index and children survive undo.
            Ok(Command::RestoreEntity {
                entity: Box::new(removed),
                index: pos,
                reparented_children,
            })
        }
        Command::RestoreEntity {
            entity,
            index,
            reparented_children,
        } => {
            // TASK-491: verbatim insert — no schema-default
            // materialization, no singleton rejection (legacy data
            // being recreated, verified absent by `validate`).
            let entity_id = entity.id.clone();
            let at = (*index).min(doc.entities.len());
            doc.entities.insert(at, (**entity).clone());
            for child in doc.entities.iter_mut() {
                if child.id != entity_id && reparented_children.contains(&child.id) {
                    child.parent = Some(entity_id.clone());
                }
            }
            Ok(Command::DeleteEntity { id: entity_id })
        }
        Command::AddComponent {
            entity_id,
            type_id,
            values,
        } => {
            let entity = find_entity_mut(doc, entity_id)?;
            // TASK-78: materialize schema defaults so the new card has
            // editable fields; TASK-58: Sprite2D material-preset keys on
            // top (see the CreateEntity arm above).
            let mut values = values.clone();
            materialize_schema_defaults(&mut values, type_id);
            if type_id == editor_model::sprite_material::SPRITE2D_TYPE_ID {
                editor_model::sprite_material::ensure_sprite_material_fields(&mut values);
            }
            entity.components.push(ComponentInstance {
                type_id: type_id.clone(),
                values,
            });
            Ok(Command::RemoveComponent {
                entity_id: entity_id.clone(),
                type_id: type_id.clone(),
            })
        }
        Command::RemoveComponent {
            entity_id,
            type_id,
        } => {
            let entity = find_entity_mut(doc, entity_id)?;
            // TASK-486: removes the first remaining copy. On a legal
            // (singleton) document that is the only copy; on a legacy
            // duplicated document each explicit command reconciles one
            // copy. TASK-491: the inverse is an exact RestoreComponent
            // at the captured index — undoing a reconciliation removal
            // while duplicates remain now succeeds (it recreates
            // previously existing data) instead of failing typed with
            // DuplicateComponent, and a central removal returns to its
            // original position with its exact values (no append, no
            // materialized schema defaults).
            let pos = entity.components.iter().position(|c| &c.type_id == type_id);
            match pos {
                Some(p) => {
                    let removed = entity.components.remove(p);
                    Ok(Command::RestoreComponent {
                        entity_id: entity_id.clone(),
                        type_id: removed.type_id,
                        values: removed.values,
                        index: p,
                    })
                }
                None => {
                    // No-op: inverse is self
                    Ok(Command::RemoveComponent {
                        entity_id: entity_id.clone(),
                        type_id: type_id.clone(),
                    })
                }
            }
        }
        Command::RestoreComponent {
            entity_id,
            type_id,
            values,
            index,
        } => {
            // TASK-491: verbatim insert at the captured index — no
            // schema-default materialization, no singleton rejection.
            let entity = find_entity_mut(doc, entity_id)?;
            let at = (*index).min(entity.components.len());
            entity.components.insert(
                at,
                ComponentInstance {
                    type_id: type_id.clone(),
                    values: values.clone(),
                },
            );
            Ok(Command::RemoveComponentAt {
                entity_id: entity_id.clone(),
                index: at,
            })
        }
        Command::RemoveComponentAt { entity_id, index } => {
            // TASK-491: exact inverse of RestoreComponent. `validate`
            // already bounds-checked `index`; keep a typed guard here
            // so a direct apply can never panic on removal.
            let entity = find_entity_mut(doc, entity_id)?;
            if *index >= entity.components.len() {
                return Err(CommandError::InvalidArgument(format!(
                    "RemoveComponentAt: index {index} out of range for entity {} with {} components",
                    entity_id,
                    entity.components.len()
                )));
            }
            let removed = entity.components.remove(*index);
            Ok(Command::RestoreComponent {
                entity_id: entity_id.clone(),
                type_id: removed.type_id,
                values: removed.values,
                index: *index,
            })
        }
        Command::SetComponentField {
            entity_id,
            type_id,
            field_path,
            value,
        } => {
            let entity = find_entity_mut(doc, entity_id)?;
            let component = entity
                .components
                .iter_mut()
                .find(|c| &c.type_id == type_id)
                .ok_or_else(|| CommandError::UnknownSchema(type_id.clone()))?;
            let old_value = set_field_path(&mut component.values, field_path, value.clone())?;
            Ok(Command::SetComponentField {
                entity_id: entity_id.clone(),
                type_id: type_id.clone(),
                field_path: field_path.clone(),
                value: old_value,
            })
        }
        // TASK-475/497: multi-entity field write, applied directly
        // through one HashMap resolution shared by all destinations.
        // (The former fan-out into a generic `Command::Batch` made
        // apply re-simulate and re-scan per child — O(K*N); TASK-497
        // measured ~250 ms for 1000 destinations on a 10000-entity
        // scene against ~1 ms for the HashMap validation of the same
        // command.) Semantics preserved exactly: request order,
        // per-destination pre-state inverse (TASK-31 AC2: the inverse
        // batch must carry old values, never the new one — returning
        // the new value made OperationLog undo a no-op; redo
        // re-applies the stored forward command, unaffected), same
        // `BatchFailed { index, cause }` wrapping, and atomicity:
        // `apply_with_context` validated this command before dispatch
        // (non-empty, deduplicated, every destination owns the
        // component and the field — no second dedup sweep), and a
        // failure below restores every destination already written
        // from its captured pre-value and returns `Err`. No partial
        // inverse escapes: the caller treats the whole apply as
        // failed and the document is unchanged.
        Command::SetComponentFieldOnMultiple {
            entity_ids,
            type_id,
            field_path,
            value,
        } => {
            // Phase A (immutable): resolve every destination to an
            // entity index through one document pass — first entity
            // with a given id wins, as in validate — and mirror
            // validate's per-destination rejections before any write.
            let resolved: Vec<usize> = {
                let mut by_id: std::collections::HashMap<&str, usize> =
                    std::collections::HashMap::with_capacity(doc.entities.len());
                for (idx, entity) in doc.entities.iter().enumerate() {
                    by_id.entry(entity.id.as_str()).or_insert(idx);
                }
                let mut resolved = Vec::with_capacity(entity_ids.len());
                for (index, id) in entity_ids.iter().enumerate() {
                    let ent_idx = by_id.get(id.as_str()).copied().ok_or_else(|| {
                        CommandError::BatchFailed {
                            index,
                            source: Box::new(CommandError::EntityNotFound(id.clone())),
                        }
                    })?;
                    match unique_component_index(
                        id,
                        &doc.entities[ent_idx].components,
                        type_id,
                    ) {
                        Err(dup) => {
                            return Err(CommandError::BatchFailed {
                                index,
                                source: Box::new(dup),
                            });
                        }
                        Ok(Some(_)) => {}
                        Ok(None) => {
                            return Err(CommandError::BatchFailed {
                                index,
                                source: Box::new(CommandError::UnknownSchema(
                                    type_id.clone(),
                                )),
                            });
                        }
                    }
                    resolved.push(ent_idx);
                }
                resolved
            };
            // Phase B: write in request order, capturing each
            // destination's pre-value for the inverse batch.
            let mut inverses: Vec<Command> = Vec::with_capacity(entity_ids.len());
            let mut applied: Vec<(usize, serde_json::Value)> = Vec::new();
            for (index, (id, &ent_idx)) in
                entity_ids.iter().zip(resolved.iter()).enumerate()
            {
                let entity = &mut doc.entities[ent_idx];
                let component = entity
                    .components
                    .iter_mut()
                    .find(|c| &c.type_id == type_id)
                    .expect("phase A verified exactly one component");
                match set_field_path(&mut component.values, field_path, value.clone()) {
                    Ok(old_value) => {
                        applied.push((ent_idx, old_value.clone()));
                        inverses.push(Command::SetComponentField {
                            entity_id: id.clone(),
                            type_id: type_id.clone(),
                            field_path: field_path.clone(),
                            value: old_value,
                        });
                    }
                    Err(e) => {
                        // Roll back already-written destinations from
                        // their captured pre-values, newest first.
                        for (done_idx, old) in applied.into_iter().rev() {
                            let done = &mut doc.entities[done_idx];
                            if let Some(comp) = done
                                .components
                                .iter_mut()
                                .find(|c| &c.type_id == type_id)
                            {
                                let _ = set_field_path(&mut comp.values, field_path, old);
                            }
                        }
                        return Err(CommandError::BatchFailed {
                            index,
                            source: Box::new(e),
                        });
                    }
                }
            }
            // Same Batch shape as the former fan-out path, so the
            // OperationLog / UI see a single multi-edit entry.
            inverses.reverse();
            Ok(Command::Batch {
                label: "inverse".to_string(),
                commands: inverses,
            })
        }
        Command::ReparentEntity {
            entity_id,
            old_parent: _,
            new_parent,
        } => {
            let entity = find_entity_mut(doc, entity_id)?;
            let actual_old = entity.parent.clone();
            entity.parent = new_parent.clone();
            // Inverse: new_parent should point back to actual_old
            Ok(Command::ReparentEntity {
                entity_id: entity_id.clone(),
                old_parent: actual_old.clone(),
                new_parent: actual_old,
            })
        }
        Command::RenameEntity {
            entity_id,
            old_name: _,
            new_name,
        } => {
            let entity = find_entity_mut(doc, entity_id)?;
            let actual_old = entity.name.clone();
            entity.name = new_name.clone();
            Ok(Command::RenameEntity {
                entity_id: entity_id.clone(),
                old_name: Some(actual_old.clone()),
                new_name: actual_old,
            })
        }
        Command::CreateSceneComponent { .. } => {
            Err(editor_model::command::CommandError::Unsupported(
                "CreateSceneComponent must be applied via command_scene_component::apply_create".to_string()
            ))
        }
        Command::UpdateSceneComponentFields { .. } => {
            Err(editor_model::command::CommandError::Unsupported(
                "UpdateSceneComponentFields must be applied via command_scene_component::apply_update".to_string()
            ))
        }
        Command::BindSceneToSchema { .. } => {
            Err(editor_model::command::CommandError::Unsupported(
                "BindSceneToSchema must be applied via command_scene_component::apply_bind".to_string()
            ))
        }
        Command::Batch { commands, .. } => apply_batch_commands(doc, commands, ctx),
        Command::PlaceInstance {
            instance_id,
            asset_ref,
            asset_version,
            id_map,
            instance_components,
            component_overrides,
            orphaned_component_overrides,
        } => {
            // S15: PlaceInstance applies and inverts
            let instance = SceneInstance {
                instance_id: instance_id.clone(),
                asset_ref: asset_ref.clone(),
                asset_version_seen: *asset_version,
                id_map: id_map.clone(),
                instance_components: instance_components.clone(),
                component_overrides: component_overrides.clone(),
                orphaned_component_overrides: orphaned_component_overrides.clone(),
            };
            doc.instances.insert(instance_id.clone(), instance);
            // Inverse is RemoveInstance
            Ok(Command::RemoveInstance {
                instance_id: instance_id.clone(),
            })
        }
        Command::RemoveInstance { instance_id } => {
            // S16: RemoveInstance applies and inverts
            // Capture pre-state for inverse
            let removed = doc
                .instances
                .remove(instance_id)
                .ok_or_else(|| CommandError::InstanceNotFound(instance_id.clone()))?;
            // Inverse is PlaceInstance restoring the full captured state
            Ok(Command::PlaceInstance {
                instance_id: removed.instance_id.clone(),
                asset_ref: removed.asset_ref.clone(),
                asset_version: removed.asset_version_seen,
                id_map: removed.id_map.clone(),
                instance_components: removed.instance_components.clone(),
                component_overrides: removed.component_overrides.clone(),
                orphaned_component_overrides: removed.orphaned_component_overrides.clone(),
            })
        }
        Command::ReplaceInstanceAsset {
            instance_id,
            new_asset_ref,
            new_asset_version,
            captured_old,
        } => {
            // S17/TASK-698: ReplaceInstanceAsset applies and inverts.
            // Capture current state for the inverse BEFORE mutating:
            // the inverse carries it as `captured_old`, and applying
            // an inverse whose memento matches its intent restores
            // that exact instance (byte-equivalent undo/redo of
            // ref, version, id_map and both override lists) instead
            // of recomputing state via resync, which is lossy
            // (status flips, list moves, id_map minting) and would
            // also need the *old* asset body — which no context
            // carries on the history lane. A mismatched memento
            // never restores: the forward path below runs unchanged.
            let pre = doc
                .instances
                .get(instance_id)
                .cloned()
                .ok_or_else(|| CommandError::InstanceNotFound(instance_id.clone()))?;
            let exact_memento = captured_old.as_ref().filter(|memento| {
                memento.instance_id == *instance_id
                    && memento.asset_ref == *new_asset_ref
                    && memento.asset_version_seen == *new_asset_version
            });
            if let Some(memento) = exact_memento {
                let restored = memento.clone();
                let instance = doc
                    .instances
                    .get_mut(instance_id)
                    .ok_or_else(|| CommandError::InstanceNotFound(instance_id.clone()))?;
                *instance = restored;
            } else {
                // Update the instance, then resync against the body
                // resolved for exactly this intent (TASK-698):
                // registered `(ref, version)` table first, legacy
                // single body only on exact identity match. No
                // matching body, no resync (legacy).
                let instance = doc
                    .instances
                    .get_mut(instance_id)
                    .ok_or_else(|| CommandError::InstanceNotFound(instance_id.clone()))?;
                instance.asset_ref = new_asset_ref.clone();
                instance.asset_version_seen = *new_asset_version;
                if let Some(asset) = ctx.resolve_asset_body(new_asset_ref, *new_asset_version) {
                    let _report = resync(asset, instance, *new_asset_version);
                }
            }

            // Inverse is ReplaceInstanceAsset restoring the captured
            // pre-state above (exact memento, TASK-698).
            Ok(Command::ReplaceInstanceAsset {
                instance_id: instance_id.clone(),
                new_asset_ref: pre.asset_ref.clone(),
                new_asset_version: pre.asset_version_seen,
                captured_old: Some(pre),
            })
        }
        Command::UpsertOverride {
            instance_id,
            target_local_id,
            component_type_id,
            field_path,
            value,
        } => {
            let instance = doc
                .instances
                .get_mut(instance_id)
                .ok_or_else(|| CommandError::InstanceNotFound(instance_id.clone()))?;

            // Build the incoming patch
            let patch = crate::scene_instance::ComponentOverride {
                target_local_id: target_local_id.clone(),
                component_type_id: component_type_id.clone(),
                field_path: field_path.clone(),
                value: value.clone(),
                status: crate::scene_instance::ComponentOverrideStatus::Active,
            };

            // Check for existing override at same key to capture for inverse
            let existing = instance.component_overrides.iter().find(|p| {
                p.target_local_id == *target_local_id
                    && p.component_type_id == *component_type_id
                    && p.field_path == *field_path
            }).cloned();

            // Apply the upsert (replaces or appends)
            upsert_override(instance, patch);

            // Inverse: if there was a prior override, restore it via UpsertOverride;
            // otherwise remove it via RevertOverride
            match existing {
                Some(old_patch) => Ok(Command::UpsertOverride {
                    instance_id: instance_id.clone(),
                    target_local_id: old_patch.target_local_id,
                    component_type_id: old_patch.component_type_id,
                    field_path: old_patch.field_path,
                    value: old_patch.value,
                }),
                None => Ok(Command::RevertOverride {
                    instance_id: instance_id.clone(),
                    target_local_id: target_local_id.clone(),
                    component_type_id: component_type_id.clone(),
                    field_path: field_path.clone(),
                }),
            }
        }
        Command::RevertOverride {
            instance_id,
            target_local_id,
            component_type_id,
            field_path,
        } => {
            let instance = doc
                .instances
                .get_mut(instance_id)
                .ok_or_else(|| CommandError::InstanceNotFound(instance_id.clone()))?;

            // Idempotent remove: capture if present
            let removed = remove_override(
                instance,
                target_local_id.clone(),
                component_type_id.clone(),
                field_path.clone(),
            );

            match removed {
                Some(patch) => {
                    // Inverse: re-insert via UpsertOverride
                    Ok(Command::UpsertOverride {
                        instance_id: instance_id.clone(),
                        target_local_id: patch.target_local_id,
                        component_type_id: patch.component_type_id,
                        field_path: patch.field_path,
                        value: patch.value,
                    })
                }
                None => {
                    // No-op: inverse is self
                    Ok(Command::RevertOverride {
                        instance_id: instance_id.clone(),
                        target_local_id: target_local_id.clone(),
                        component_type_id: component_type_id.clone(),
                        field_path: field_path.clone(),
                    })
                }
            }
        }
        Command::World(_) => {
            return Err(editor_model::command::CommandError::Unsupported(
                "World commands must be applied via WorldDocumentApplier".to_string(),
            ));
        }
        Command::SetRigStudioState { state } => {
            let previous = doc.rig_studio();
            doc.set_rig_studio(state.clone());
            Ok(Command::SetRigStudioState { state: previous })
        }
        Command::SetAtlasStudioState { state } => {
            let previous = doc.atlas_studio();
            doc.set_atlas_studio(state.clone());
            Ok(Command::SetAtlasStudioState { state: previous })
        }
        Command::SetPhysicsStudioState { state } => {
            let previous = doc.physics_studio();
            doc.set_physics_studio(state.clone());
            Ok(Command::SetPhysicsStudioState { state: previous })
        }
        Command::SetSpriteStudioState { state } => {
            let previous = doc.sprite_studio();
            doc.set_sprite_studio(state.clone());
            Ok(Command::SetSpriteStudioState { state: previous })
        }
        Command::SetWorldStudioState { state } => {
            let previous = doc.world_studio();
            doc.set_world_studio(state.clone());
            Ok(Command::SetWorldStudioState { state: previous })
        }
        Command::CreateGallerySceneFile { .. } | Command::RemoveGallerySceneFile { .. } => {
            // TASK-375: the effect is a store file, not a mutation of
            // `doc`. Without a store in context this fails typed —
            // a store-less apply must never pretend the file exists.
            // Preview/trial appliers are store-less by construction
            // (see `ProcessorPreviewApply`), so discarding a preview
            // writes nothing; real apply paths wire the store.
            let store = ctx.project_store.as_ref().ok_or_else(|| {
                CommandError::Unsupported(
                    "gallery scene-file ops require a project store in the processor context"
                        .to_string(),
                )
            })?;
            apply_gallery_scene_file(cmd, store.as_ref())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::ComponentInstance;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn empty_doc() -> SceneDocument {
        SceneDocument {
            version: "0.1".to_string(),
            scene_id: "test".to_string(),
            name: "Test".to_string(),
            entities: vec![],
            instances: BTreeMap::new(),
            extension_data: Default::default(),
        }
    }

    /// H2.2: initialise the user-schema port cell with the 6 built-ins.
    /// Returns a handle so callers can add user schemas to the same registry.
    ///
    /// Used by every test that calls `crate::schema::*` (which routes
    /// through the port cell).
    fn init_user_schema_registry()
    -> std::sync::Arc<std::sync::Mutex<dyn editor_model::ports::UserSchemaRegistryPort>> {
        crate::schema::__test_only::register_builtins();
        crate::schema::__test_only::handle()
    }

    fn entity_with_components(id: &str, name: &str, components: Vec<ComponentInstance>) -> Entity {
        Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: name.to_string(),
            parent: None,
            components,
            extension_data: Default::default(),
        }
    }

    fn sprite2d(asset: &str) -> ComponentInstance {
        ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            values: json!({"asset": asset}),
        }
    }

    fn transform2d(x: f32, y: f32) -> ComponentInstance {
        ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            values: json!({
                "translation": {"x": x, "y": y},
                "rotation": 0.0,
                "scale": {"x": 1.0, "y": 1.0}
            }),
        }
    }

    // ===== CreateEntity =====

    #[test]
    fn test_create_entity_adds_fresh_entity() {
        let mut doc = empty_doc();
        let cmd = Command::CreateEntity {
            id: StableId::new("ent_new"),
            name: "Foo".to_string(),
            components: vec![],
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities.len(), 1);
        assert_eq!(doc.entities[0].id.as_str(), "ent_new");

        // Inverse should be DeleteEntity
        match inverse {
            Command::DeleteEntity { id } => assert_eq!(id.as_str(), "ent_new"),
            _ => panic!("Wrong inverse variant"),
        }
    }

    #[test]
    fn test_create_entity_rejects_duplicate_id() {
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("ent_dup", "Foo", vec![]));
        let cmd = Command::CreateEntity {
            id: StableId::new("ent_dup"),
            name: "Bar".to_string(),
            components: vec![],
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(CommandError::DuplicateId(_))));
        assert_eq!(doc.entities.len(), 1); // unchanged
    }

    // ===== DeleteEntity =====

    #[test]
    fn test_delete_entity_removes_leaf() {
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("ent_01", "Foo", vec![]));
        let cmd = Command::DeleteEntity {
            id: StableId::new("ent_01"),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities.len(), 0);
        // TASK-491: inverse is the exact RestoreEntity memento.
        match inverse {
            Command::RestoreEntity {
                entity,
                index,
                reparented_children,
            } => {
                assert_eq!(entity.id.as_str(), "ent_01");
                assert_eq!(index, 0);
                assert!(reparented_children.is_empty());
            }
            other => panic!("expected RestoreEntity inverse, got {other:?}"),
        }
    }

    #[test]
    fn test_delete_entity_reparents_children_to_root() {
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("parent", "Parent", vec![]));
        doc.entities.push(Entity {
            id: StableId::new("child"),
            local_id: LocalId::new("child"),
            name: "Child".to_string(),
            parent: Some(StableId::new("parent")),
            components: vec![],
            extension_data: Default::default(),
        });
        let cmd = Command::DeleteEntity {
            id: StableId::new("parent"),
        };
        apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities.len(), 1);
        assert_eq!(doc.entities[0].parent, None); // child reparented to root
    }

    #[test]
    fn test_delete_entity_missing_fails() {
        let mut doc = empty_doc();
        let cmd = Command::DeleteEntity {
            id: StableId::new("ent_missing"),
        };
        assert!(matches!(
            apply(&mut doc, &cmd),
            Err(CommandError::EntityNotFound(_))
        ));
    }

    // ===== AddComponent =====

    #[test]
    fn test_add_component_with_valid_schema() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("ent_01", "Foo", vec![]));
        let cmd = Command::AddComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            values: json!({"translation": {"x": 1.0, "y": 2.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}),
        };
        apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities[0].components.len(), 1);
        assert_eq!(doc.entities[0].components[0].type_id, "editor.Transform2D");
    }

    #[test]
    fn test_add_component_unknown_schema_rejected() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("ent_01", "Foo", vec![]));
        let cmd = Command::AddComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Bogus"),
            values: json!({}),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(CommandError::UnknownSchema(_))));
        assert!(doc.entities[0].components.is_empty());
    }

    #[test]
    fn test_add_component_preserves_unknown_fields() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("ent_01", "Foo", vec![]));
        let cmd = Command::AddComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            values: json!({"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}, "future_field": 42}),
        };
        apply(&mut doc, &cmd).unwrap();
        let val = &doc.entities[0].components[0].values;
        assert_eq!(val.get("future_field").unwrap(), &json!(42));
    }

    // ===== TASK-78: schema-default materialization on AddComponent =====

    #[test]
    fn test_add_component_materializes_sprite2d_schema_defaults() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("ent_01", "Foo", vec![]));
        // The GUI dispatches empty values; the card must still gain the
        // asset/color/anchor keys declared by the builtin schema.
        let cmd = Command::AddComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            values: json!({}),
        };
        apply(&mut doc, &cmd).unwrap();
        let values = &doc.entities[0].components[0].values;
        assert_eq!(values["asset"], json!(""));
        assert_eq!(
            values["color"],
            json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0})
        );
        assert_eq!(values["anchor"], json!("Center"));
        // TASK-58 material keys coexist with the schema defaults.
        assert_eq!(values["material_preset"], json!("None"));

        // The materialized keys are editable through SetComponentField
        // (which requires pre-existing keys) — the TASK-65 PNG route.
        let set = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: "asset".to_string(),
            value: json!("hero.png"),
        };
        apply(&mut doc, &set).unwrap();
        assert_eq!(
            doc.entities[0].components[0].values["asset"],
            json!("hero.png")
        );
    }

    #[test]
    fn test_add_component_materializes_custom_schema_defaults() {
        let handle = init_user_schema_registry();
        {
            use crate::schema::{ComponentSchema, FieldDef, FieldType};
            use editor_model::ports::UserSchemaRegistryPort;
            let schema = ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("game.Task78Health"),
                display_name: "Task78 Health".to_string(),
                fields: vec![
                    FieldDef {
                        extra: Default::default(),
                        name: "hp".to_string(),
                        field_type: FieldType::F32,
                        default: json!(100.0),
                        constraints: vec![],
                    },
                    FieldDef {
                        extra: Default::default(),
                        name: "label".to_string(),
                        field_type: FieldType::String,
                        default: json!("hero"),
                        constraints: vec![],
                    },
                    // A null default declares "no default": the key must
                    // NOT be materialized.
                    FieldDef {
                        extra: Default::default(),
                        name: "note".to_string(),
                        field_type: FieldType::String,
                        default: serde_json::Value::Null,
                        constraints: vec![],
                    },
                ],
                ..Default::default()
            };
            handle.lock().unwrap().register(schema).unwrap();
        }
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("ent_01", "Foo", vec![]));
        let cmd = Command::AddComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("game.Task78Health"),
            values: json!({"label": "custom"}),
        };
        apply(&mut doc, &cmd).unwrap();
        let values = &doc.entities[0].components[0].values;
        // Missing keys filled from the schema; given values preserved.
        assert_eq!(values["hp"], json!(100.0));
        assert_eq!(values["label"], json!("custom"));
        assert!(values.get("note").is_none());
    }

    #[test]
    fn test_create_entity_materializes_schema_defaults() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        let cmd = Command::CreateEntity {
            id: StableId::new("ent_new"),
            name: "Foo".to_string(),
            components: vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                values: json!({}),
            }],
        };
        apply(&mut doc, &cmd).unwrap();
        let values = &doc.entities[0].components[0].values;
        assert_eq!(values["asset"], json!(""));
        assert_eq!(values["anchor"], json!("Center"));
    }

    // ===== RemoveComponent =====

    #[test]
    fn test_remove_component_removes_existing() {
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_01",
            "Foo",
            vec![transform2d(0.0, 0.0)],
        ));
        let cmd = Command::RemoveComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
        };
        apply(&mut doc, &cmd).unwrap();
        assert!(doc.entities[0].components.is_empty());
    }

    #[test]
    fn test_remove_component_absent_is_noop() {
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("ent_01", "Foo", vec![]));
        let cmd = Command::RemoveComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        // No-op: inverse is self
        assert!(matches!(inverse, Command::RemoveComponent { .. }));
        assert!(doc.entities[0].components.is_empty());
    }

    // ===== SetComponentField =====

    #[test]
    fn test_set_component_field_simple_path() {
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_01",
            "Foo",
            vec![transform2d(0.0, 0.0)],
        ));
        let cmd = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            field_path: "translation.x".to_string(),
            value: json!(100.0),
        };
        apply(&mut doc, &cmd).unwrap();
        let val = &doc.entities[0].components[0].values;
        assert_eq!(val["translation"]["x"], json!(100.0));
        assert_eq!(val["translation"]["y"], json!(0.0));
    }

    #[test]
    fn test_set_component_field_nested_path() {
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_01",
            "Foo",
            vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                values: json!({"color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}),
            }],
        ));
        let cmd = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: "color.r".to_string(),
            value: json!(0.5),
        };
        apply(&mut doc, &cmd).unwrap();
        let val = &doc.entities[0].components[0].values;
        assert_eq!(val["color"]["r"], json!(0.5));
        assert_eq!(val["color"]["g"], json!(1.0));
    }

    #[test]
    fn test_set_component_field_missing_fails() {
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_01",
            "Foo",
            vec![transform2d(0.0, 0.0)],
        ));
        let cmd = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            field_path: "nonexistent.field".to_string(),
            value: json!(42),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(CommandError::FieldNotFound(_))));
    }

    // ===== TASK-784: reload parity (schemas ↔ set_field) + unknown-data preservation =====

    fn register_speedy_from_json() {
        let handle = init_user_schema_registry();
        let json = r#"{
            "type_id": "game.Speedy784",
            "display_name": "Speedy784",
            "exports_to_bevy": true,
            "fields": [{
                "name": "speed",
                "field_type": "F32",
                "default": 1.0,
                "constraints": [{"Min": 0.0}, {"Max": 10.0}]
            }]
        }"#;
        let schema: crate::schema::ComponentSchema = serde_json::from_str(json).unwrap();
        // The reload route must expose the Rust field type, not a
        // ComponentRef reinterpretation of the JSON string.
        assert_eq!(
            schema.fields[0].field_type,
            crate::schema::FieldType::F32,
            "reloaded field_type must stay F32"
        );
        let mut guard = handle.lock().unwrap();
        guard.register(schema).unwrap();
    }

    #[test]
    fn test_set_component_field_rejects_incompatible_after_json_reload() {
        register_speedy_from_json();
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_01",
            "Foo",
            vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("game.Speedy784"),
                values: json!({"speed": 2.0, "future_key": {"keep": true}}),
            }],
        ));
        let type_id = crate::schema::ComponentTypeId::new("game.Speedy784");

        let bad = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id: type_id.clone(),
            field_path: "speed".to_string(),
            value: json!("fast"),
        };
        let err = validate(&doc, &bad).unwrap_err();
        assert!(
            matches!(err, CommandError::InvalidArgument(ref msg) if msg.contains("expected a number")),
            "string for F32 field must reject as number-expected, got {err:?}"
        );

        let good = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id,
            field_path: "speed".to_string(),
            value: json!(5.0),
        };
        validate(&doc, &good).unwrap();
        apply(&mut doc, &good).unwrap();
        let values = &doc.entities[0].components[0].values;
        assert_eq!(values["speed"], json!(5.0));
        // AC3: unknown data keys in the component survive the write.
        assert_eq!(values["future_key"], json!({"keep": true}));
    }

    #[test]
    fn test_schema_reregister_preserves_entity_values() {
        register_speedy_from_json();
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_01",
            "Foo",
            vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("game.Speedy784"),
                values: json!({"speed": 2.0, "future_key": {"keep": true}}),
            }],
        ));

        // A newer schema revision drops `speed` entirely; re-registering
        // it must not mutate existing entity values (removed-field data
        // and unknown keys stay consultable, AC3).
        let handle = init_user_schema_registry();
        let v2 = crate::schema::ComponentSchema {
            extra: Default::default(),
            type_id: crate::schema::ComponentTypeId::new("game.Speedy784"),
            display_name: "Speedy784 v2".to_string(),
            fields: vec![],
            exports_to_bevy: true,
            source_location: None,
            kind: crate::schema::SchemaKind::Simple,
            bound_scene_asset_ref: None,
            auto_spawn: true,
            apply_back: Default::default(),
        };
        handle.lock().unwrap().register(v2).unwrap();

        assert_eq!(
            doc.entities[0].components[0].values,
            json!({"speed": 2.0, "future_key": {"keep": true}})
        );
    }

    // ===== TASK-486: singleton cardinality policy =====
    // AC1 characterization (run pre-policy, values recorded in the
    // task report): with Sprite2D("first.png") + Sprite2D("second.png")
    // a type-only SetComponentField rewrote the FIRST copy, a
    // type-only RemoveComponent deleted the FIRST copy, and undoing
    // an AddComponent deleted the pre-existing first copy instead of
    // the added one. AC2 fixes singleton-per-type: duplicate highs
    // and ambiguous edits reject typed (DuplicateComponent), legacy
    // duplicates reconcile one explicit removal at a time.

    fn doc_with_two_sprites() -> SceneDocument {
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_01",
            "Foo",
            vec![
                transform2d(1.0, 1.0),
                sprite2d("first.png"),
                sprite2d("second.png"),
            ],
        ));
        doc
    }

    fn sprite_assets(doc: &SceneDocument) -> Vec<serde_json::Value> {
        doc.entities[0]
            .components
            .iter()
            .filter(|c| c.type_id.as_str() == "editor.Sprite2D")
            .map(|c| c.values["asset"].clone())
            .collect()
    }

    #[test]
    fn task486_add_duplicate_rejected_typed_and_doc_unchanged() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_01",
            "Foo",
            vec![sprite2d("first.png")],
        ));
        let cmd = Command::AddComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            values: json!({"asset": "second.png"}),
        };
        // Both validate and apply reject with the typed cause.
        let dup = |e: &CommandError| match e {
            CommandError::DuplicateComponent { entity_id, type_id } => {
                assert_eq!(entity_id.as_str(), "ent_01");
                assert_eq!(type_id.as_str(), "editor.Sprite2D");
            }
            other => panic!("expected DuplicateComponent, got {other:?}"),
        };
        dup(&validate(&doc, &cmd).unwrap_err());
        dup(&apply(&mut doc, &cmd).unwrap_err());
        assert_eq!(sprite_assets(&doc), vec![json!("first.png")]);
    }

    #[test]
    fn task486_set_on_legacy_duplicates_rejected_and_unchanged() {
        let _ = init_user_schema_registry();
        let mut doc = doc_with_two_sprites();
        let cmd = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: "asset".to_string(),
            value: json!("edited.png"),
        };
        let err = apply(&mut doc, &cmd).unwrap_err();
        assert!(
            matches!(err, CommandError::DuplicateComponent { .. }),
            "expected DuplicateComponent, got {err:?}"
        );
        // Neither copy was edited — the ambiguous destination is
        // rejected whole, no data rewritten silently.
        assert_eq!(
            sprite_assets(&doc),
            vec![json!("first.png"), json!("second.png")]
        );

        // Multi-edit: the duplicated destination rejects at its
        // request index, wrapped like the other per-destination causes.
        let multi = Command::SetComponentFieldOnMultiple {
            entity_ids: vec![StableId::new("ent_01")],
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: "asset".to_string(),
            value: json!("edited.png"),
        };
        match validate(&doc, &multi) {
            Err(CommandError::BatchFailed { index, source }) => {
                assert_eq!(index, 0);
                assert!(matches!(
                    *source,
                    CommandError::DuplicateComponent { .. }
                ));
            }
            other => panic!("expected BatchFailed(DuplicateComponent), got {other:?}"),
        }
    }

    #[test]
    fn task486_reconcile_remove_first_copy_then_edit_targets_remaining() {
        let _ = init_user_schema_registry();
        let mut doc = doc_with_two_sprites();
        // Explicit reconciliation: one removal command deletes the
        // first remaining copy ("first.png"); nothing else changes.
        let remove = Command::RemoveComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
        };
        apply(&mut doc, &remove).unwrap();
        assert_eq!(sprite_assets(&doc), vec![json!("second.png")]);
        // Now singleton again: the edit unambiguously targets the
        // remaining copy, and its inverse restores its old value.
        let set = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: "asset".to_string(),
            value: json!("reconciled.png"),
        };
        let inverse = apply(&mut doc, &set).unwrap();
        assert_eq!(sprite_assets(&doc), vec![json!("reconciled.png")]);
        apply(&mut doc, &inverse).unwrap();
        assert_eq!(sprite_assets(&doc), vec![json!("second.png")]);
    }

    #[test]
    fn task486_create_entity_with_duplicate_types_rejected() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        let cmd = Command::CreateEntity {
            id: StableId::new("ent_new"),
            name: "Foo".to_string(),
            components: vec![sprite2d("a.png"), sprite2d("b.png")],
        };
        let err = apply(&mut doc, &cmd).unwrap_err();
        assert!(
            matches!(err, CommandError::DuplicateComponent { .. }),
            "expected DuplicateComponent, got {err:?}"
        );
        assert!(doc.entities.is_empty());
    }

    /// TASK-486 AC3 (Rust): restoration of value and order on a legal
    /// singleton document. SetComponentField undo restores the old
    /// value on the only instance; RemoveComponent undo restores the
    /// removed component with its values at its original position
    /// (TASK-491: exact RestoreComponent inverse — this case removes
    /// the last component; central and legacy cases are covered by
    /// `tests/task491_exact_restore.rs`).
    #[test]
    fn task486_undo_restores_value_and_order() {
        let _ = init_user_schema_registry();
        let visible = || ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Visible"),
            values: json!({"visible": true}),
        };
        let type_order = |doc: &SceneDocument| -> Vec<String> {
            doc.entities[0]
                .components
                .iter()
                .map(|c| c.type_id.as_str().to_string())
                .collect()
        };
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_01",
            "Foo",
            vec![transform2d(1.0, 2.0), sprite2d("a.png"), visible()],
        ));
        let original_order = type_order(&doc);

        // Value restoration: edit, then undo via the captured inverse.
        let set = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: "asset".to_string(),
            value: json!("b.png"),
        };
        let set_inverse = apply(&mut doc, &set).unwrap();
        assert_eq!(sprite_assets(&doc), vec![json!("b.png")]);
        apply(&mut doc, &set_inverse).unwrap();
        assert_eq!(sprite_assets(&doc), vec![json!("a.png")]);
        assert_eq!(type_order(&doc), original_order);

        // Order restoration: remove the LAST component and undo —
        // exact original order and values come back.
        let remove_last = Command::RemoveComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Visible"),
        };
        let remove_inverse = apply(&mut doc, &remove_last).unwrap();
        assert_eq!(type_order(&doc).len(), 2);
        apply(&mut doc, &remove_inverse).unwrap();
        assert_eq!(type_order(&doc), original_order);
        assert_eq!(
            doc.entities[0].components[2].values["visible"],
            json!(true)
        );

        // Add undo no longer deletes a pre-existing instance: the
        // duplicate Add is rejected, so the only inverse Remove path
        // left is the legal singleton add/remove pair.
        let add = Command::AddComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Visible"),
            values: json!({"visible": false}),
        };
        assert!(matches!(
            apply(&mut doc, &add),
            Err(CommandError::DuplicateComponent { .. })
        ));
        assert_eq!(type_order(&doc), original_order);
        assert_eq!(sprite_assets(&doc), vec![json!("a.png")]);
    }

    // ===== ReparentEntity =====

    #[test]
    fn test_reparent_entity_valid() {
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components("A", "A", vec![]));
        doc.entities.push(entity_with_components("B", "B", vec![]));
        let cmd = Command::ReparentEntity {
            entity_id: StableId::new("A"),
            old_parent: None,
            new_parent: Some(StableId::new("B")),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities[0].parent, Some(StableId::new("B")));

        // Inverse points back: new_parent = what old_parent was (None, was root)
        match inverse {
            Command::ReparentEntity {
                old_parent,
                new_parent,
                ..
            } => {
                assert_eq!(old_parent, None);
                assert_eq!(new_parent, None);
            }
            _ => panic!("Wrong inverse"),
        }
    }

    #[test]
    fn test_reparent_entity_cycle_rejected() {
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components("A", "A", vec![]));
        doc.entities.push(entity_with_components("B", "B", vec![]));
        doc.entities.push(Entity {
            id: StableId::new("C"),
            local_id: LocalId::new("C"),
            name: "C".to_string(),
            parent: Some(StableId::new("B")),
            components: vec![],
            extension_data: Default::default(),
        });
        // B is child of A's chain? No, B is root. C is child of B.
        // Setting A's parent to C would create cycle: A → C → B (root, stops)
        // Actually that's not a cycle. Let's create a real cycle: A under C, then C under A.
        let cmd = Command::ReparentEntity {
            entity_id: StableId::new("A"),
            old_parent: None,
            new_parent: Some(StableId::new("C")),
        };
        // A -> C is fine (C is not A's descendant). Let's test self-parenting.
        let cmd_self = Command::ReparentEntity {
            entity_id: StableId::new("A"),
            old_parent: None,
            new_parent: Some(StableId::new("A")),
        };
        let result = apply(&mut doc, &cmd_self);
        assert!(matches!(result, Err(CommandError::WouldCreateCycle(_))));

        // Real cycle: A -> C -> B and then B -> A
        let _ = apply(&mut doc, &cmd); // A's parent = C
        let cmd_cycle = Command::ReparentEntity {
            entity_id: StableId::new("B"),
            old_parent: None,
            new_parent: Some(StableId::new("A")),
        };
        let result = apply(&mut doc, &cmd_cycle);
        assert!(matches!(result, Err(CommandError::WouldCreateCycle(_))));
    }

    #[test]
    fn test_reparent_long_chain_valid_and_introduced_cycle() {
        // TASK-683: 200-deep chain judged through the shared
        // indexed walk — leaf back under the root is valid, root
        // under the leaf is an introduced cycle.
        let mut doc = empty_doc();
        for i in 0..200 {
            let id = format!("n{i}");
            doc.entities.push(entity_with_components(&id, &id, vec![]));
        }
        for i in 1..200 {
            doc.entities[i].parent = Some(StableId::new(format!("n{}", i - 1)));
        }
        let leaf_to_root = Command::ReparentEntity {
            entity_id: StableId::new("n199"),
            old_parent: Some(StableId::new("n198")),
            new_parent: Some(StableId::new("n0")),
        };
        apply(&mut doc, &leaf_to_root).unwrap();
        assert_eq!(doc.entities[199].parent, Some(StableId::new("n0")));

        let root_under_leaf = Command::ReparentEntity {
            entity_id: StableId::new("n0"),
            old_parent: None,
            new_parent: Some(StableId::new("n198")),
        };
        let result = apply(&mut doc, &root_under_leaf);
        assert!(matches!(result, Err(CommandError::WouldCreateCycle(_))));
        assert_eq!(doc.entities[0].parent, None);
    }

    #[test]
    fn test_reparent_dangling_ancestor_rejected_as_entity_not_found() {
        // TASK-683: B's parent id is absent from the document. The
        // former walk read that as "no cycle" and accepted; the
        // shared verdict names the missing ancestor instead.
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components("A", "A", vec![]));
        let mut b = entity_with_components("B", "B", vec![]);
        b.parent = Some(StableId::new("ghost"));
        doc.entities.push(b);
        let cmd = Command::ReparentEntity {
            entity_id: StableId::new("A"),
            old_parent: None,
            new_parent: Some(StableId::new("B")),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(
            &result,
            Err(CommandError::EntityNotFound(id)) if id.as_str() == "ghost"
        ));
        assert_eq!(doc.entities[0].parent, None);
    }

    #[test]
    fn test_reparent_preexisting_cycle_rejected_typed() {
        // TASK-683: X <-> Y already cycles in the stored document,
        // unrelated to the moved entity. The former walk looped
        // forever on this shape; the shared visited-set walk
        // rejects typed and leaves the document unchanged.
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components("E", "E", vec![]));
        let mut x = entity_with_components("X", "X", vec![]);
        x.parent = Some(StableId::new("Y"));
        let mut y = entity_with_components("Y", "Y", vec![]);
        y.parent = Some(StableId::new("X"));
        doc.entities.push(x);
        doc.entities.push(y);
        let cmd = Command::ReparentEntity {
            entity_id: StableId::new("E"),
            old_parent: None,
            new_parent: Some(StableId::new("X")),
        };
        let result = apply(&mut doc, &cmd);
        assert!(
            matches!(&result, Err(CommandError::InvalidArgument(msg)) if msg.contains("already contains a cycle")),
            "expected distinct pre-existing-cycle rejection, got {result:?}"
        );
        assert_eq!(doc.entities[0].parent, None);
    }

    // ===== RenameEntity =====

    #[test]
    fn test_rename_entity_updates_name_preserves_id() {
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("ent_01J", "Player", vec![]));
        let cmd = Command::RenameEntity {
            entity_id: StableId::new("ent_01J"),
            old_name: None,
            new_name: "PlayerSpawn".to_string(),
        };
        apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities[0].name, "PlayerSpawn");
        assert_eq!(doc.entities[0].id.as_str(), "ent_01J");
    }

    // ===== Batch =====

    #[test]
    fn test_batch_applies_all_commands() {
        let mut doc = empty_doc();
        let cmd = Command::Batch {
            label: "test-batch".to_string(),
            commands: vec![
                Command::CreateEntity {
                    id: StableId::new("ent_01"),
                    name: "Foo".to_string(),
                    components: vec![],
                },
                Command::CreateEntity {
                    id: StableId::new("ent_02"),
                    name: "Bar".to_string(),
                    components: vec![],
                },
            ],
        };
        apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities.len(), 2);
    }

    #[test]
    fn test_batch_atomic_rollback_on_failure() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        let cmd = Command::Batch {
            label: "test-batch".to_string(),
            commands: vec![
                Command::CreateEntity {
                    id: StableId::new("ent_01"),
                    name: "Foo".to_string(),
                    components: vec![],
                },
                Command::AddComponent {
                    entity_id: StableId::new("ent_01"),
                    type_id: crate::schema::ComponentTypeId::new("editor.Bogus"),
                    values: json!({}),
                },
            ],
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(CommandError::BatchFailed { .. })));
        // Document should be rolled back: 0 entities
        assert_eq!(doc.entities.len(), 0);
    }

    // TASK-475 AC3: post-write restoration, exercised directly on
    // `apply_batch_commands` (bypassing the validate-stage simulation
    // that normally intercepts failures first). The valid first
    // command really writes (proven by the companion call below),
    // the second fails, and the snapshot must restore the whole
    // document — not merely never write.
    #[test]
    fn test_batch_snapshot_restores_after_real_write() {
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_a",
            "A",
            vec![transform2d(1.0, 2.0)],
        ));
        doc.entities
            .push(entity_with_components("ent_b", "B", vec![]));
        let before = serde_json::to_value(&doc).unwrap();

        let write_a = Command::SetComponentField {
            entity_id: StableId::new("ent_a"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            field_path: "translation.x".to_string(),
            value: json!(99.0),
        };
        let fail_b = Command::SetComponentField {
            entity_id: StableId::new("ent_b"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            field_path: "translation.x".to_string(),
            value: json!(42.0),
        };

        // Companion proof: the first command alone really writes.
        let mut probe = doc.clone();
        apply_batch_commands(
            &mut probe,
            std::slice::from_ref(&write_a),
            &ProcessorContext::empty(),
        )
        .unwrap();
        assert_eq!(
            probe.entities[0].components[0].values["translation"]["x"],
            json!(99.0)
        );

        // With the failing second command, the index-0 write is undone
        // by snapshot restoration: whole document back to `before`.
        let result = apply_batch_commands(&mut doc, &[write_a, fail_b], &ProcessorContext::empty());
        assert!(
            matches!(
                result,
                Err(CommandError::BatchFailed { index: 1, ref source }) if matches!(source.as_ref(), CommandError::UnknownSchema(_))
            ),
            "expected BatchFailed{{index:1, UnknownSchema}}, got {:?}",
            result
        );
        assert_eq!(before, serde_json::to_value(&doc).unwrap());
    }

    // ===== TASK-485: logic-binding change as one Batch =====

    fn logic_binding(values: serde_json::Value) -> ComponentInstance {
        ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.LogicBinding"),
            values,
        }
    }

    fn set_logic_binding_field(entity_id: &str, field: &str, value: serde_json::Value) -> Command {
        Command::SetComponentField {
            entity_id: StableId::new(entity_id),
            type_id: crate::schema::ComponentTypeId::new("editor.LogicBinding"),
            field_path: field.to_string(),
            value,
        }
    }

    /// AC1/AC3 (domain half): changing asset_id and version together
    /// is ONE Batch whose single inverse restores both previous
    /// values and leaves every other component untouched.
    #[test]
    fn test_task485_logic_binding_batch_changes_both_fields_with_one_inverse() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_lb",
            "LB",
            vec![
                transform2d(1.0, 2.0),
                logic_binding(json!({"asset_id": "prev-graph", "version": 3})),
            ],
        ));
        let cmd = Command::Batch {
            label: "Set logic binding next-graph".to_string(),
            commands: vec![
                set_logic_binding_field("ent_lb", "asset_id", json!("next-graph")),
                set_logic_binding_field("ent_lb", "version", json!(1)),
            ],
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        let entity = &doc.entities[0];
        let binding = entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.LogicBinding")
            .unwrap();
        assert_eq!(
            binding.values,
            json!({"asset_id": "next-graph", "version": 1})
        );
        // No other field/component altered.
        assert_eq!(entity.components[0].values["translation"]["x"], json!(1.0));
        assert_eq!(entity.components.len(), 2);
        // One inverse Batch restores BOTH previous values.
        assert!(matches!(inverse, Command::Batch { .. }));
        apply(&mut doc, &inverse).unwrap();
        let restored = doc.entities[0]
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.LogicBinding")
            .unwrap();
        assert_eq!(
            restored.values,
            json!({"asset_id": "prev-graph", "version": 3})
        );
    }

    /// AC1 (domain half): binding from an incomplete component
    /// (keys SetComponentField requires are absent) recreates it in
    /// the same Batch, preserving unrelated keys, with exactly one
    /// LogicBinding afterwards (TASK-486 singleton).
    #[test]
    fn test_task485_logic_binding_batch_recreates_incomplete_component() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_lb",
            "LB",
            vec![logic_binding(json!({"custom": true}))],
        ));
        let cmd = Command::Batch {
            label: "Set logic binding next-graph".to_string(),
            commands: vec![
                Command::RemoveComponent {
                    entity_id: StableId::new("ent_lb"),
                    type_id: crate::schema::ComponentTypeId::new("editor.LogicBinding"),
                },
                Command::AddComponent {
                    entity_id: StableId::new("ent_lb"),
                    type_id: crate::schema::ComponentTypeId::new("editor.LogicBinding"),
                    values: json!({"custom": true, "asset_id": "next-graph", "version": 1}),
                },
            ],
        };
        apply(&mut doc, &cmd).unwrap();
        let bindings: Vec<_> = doc.entities[0]
            .components
            .iter()
            .filter(|c| c.type_id.as_str() == "editor.LogicBinding")
            .collect();
        assert_eq!(bindings.len(), 1);
        assert_eq!(
            bindings[0].values,
            json!({"custom": true, "asset_id": "next-graph", "version": 1})
        );
    }

    /// AC2 (in-domain seam): a failure AFTER the first write inside
    /// the batch — exercised directly on `apply_batch_commands`,
    /// bypassing the validate-stage simulation — restores the whole
    /// document from the pre-batch snapshot. No view compensation.
    #[test]
    fn test_task485_logic_binding_batch_failure_after_first_write_restores_document() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_lb",
            "LB",
            vec![logic_binding(
                json!({"asset_id": "prev-graph", "version": 3}),
            )],
        ));
        doc.entities
            .push(entity_with_components("ent_other", "Other", vec![]));
        let before = serde_json::to_value(&doc).unwrap();

        let write_asset = set_logic_binding_field("ent_lb", "asset_id", json!("next-graph"));
        // Second step targets an entity with no LogicBinding: fails
        // at apply time (UnknownSchema), after step one really wrote.
        let fail_version = set_logic_binding_field("ent_other", "version", json!(1));

        // Companion proof: step one alone really writes.
        let mut probe = doc.clone();
        apply_batch_commands(
            &mut probe,
            std::slice::from_ref(&write_asset),
            &ProcessorContext::empty(),
        )
        .unwrap();
        assert_eq!(
            probe.entities[0].components[0].values["asset_id"],
            json!("next-graph")
        );

        let result = apply_batch_commands(
            &mut doc,
            &[write_asset, fail_version],
            &ProcessorContext::empty(),
        );
        assert!(
            matches!(
                result,
                Err(CommandError::BatchFailed { index: 1, ref source }) if matches!(source.as_ref(), CommandError::UnknownSchema(_))
            ),
            "expected BatchFailed{{index:1, UnknownSchema}}, got {:?}",
            result
        );
        // Whole document intact: both binding values and the other
        // entity exactly as before the batch.
        assert_eq!(before, serde_json::to_value(&doc).unwrap());
    }

    /// AC2 (validate stage): the public `apply` path rejects the
    /// same batch during simulation, before anything is written.
    #[test]
    fn test_task485_logic_binding_batch_validate_rejects_before_writing() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_lb",
            "LB",
            vec![logic_binding(
                json!({"asset_id": "prev-graph", "version": 3}),
            )],
        ));
        let before = serde_json::to_value(&doc).unwrap();
        let cmd = Command::Batch {
            label: "Set logic binding next-graph".to_string(),
            commands: vec![
                set_logic_binding_field("ent_lb", "asset_id", json!("next-graph")),
                set_logic_binding_field("ent_lb", "missing_field", json!(1)),
            ],
        };
        let result = apply(&mut doc, &cmd);
        assert!(
            matches!(
                result,
                Err(CommandError::BatchFailed { index: 1, ref source }) if matches!(source.as_ref(), CommandError::FieldNotFound(_))
            ),
            "expected BatchFailed{{index:1, FieldNotFound}}, got {:?}",
            result
        );
        assert_eq!(before, serde_json::to_value(&doc).unwrap());
    }

    #[test]
    fn test_batch_inverse_reverses_order() {
        let mut doc = empty_doc();
        let cmd = Command::Batch {
            label: "test".to_string(),
            commands: vec![
                Command::CreateEntity {
                    id: StableId::new("A"),
                    name: "A".to_string(),
                    components: vec![],
                },
                Command::CreateEntity {
                    id: StableId::new("B"),
                    name: "B".to_string(),
                    components: vec![],
                },
                Command::CreateEntity {
                    id: StableId::new("C"),
                    name: "C".to_string(),
                    components: vec![],
                },
            ],
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        match inverse {
            Command::Batch { commands, .. } => {
                assert_eq!(commands.len(), 3);
                // First inverse should undo C (the last applied)
                match &commands[0] {
                    Command::DeleteEntity { id } => assert_eq!(id.as_str(), "C"),
                    _ => panic!("Wrong first inverse"),
                }
                match &commands[2] {
                    Command::DeleteEntity { id } => assert_eq!(id.as_str(), "A"),
                    _ => panic!("Wrong last inverse"),
                }
            }
            _ => panic!("Wrong inverse variant"),
        }
    }

    // ===== Roundtrip =====

    #[test]
    fn test_forward_inverse_roundtrip_create_entity() {
        let mut doc = empty_doc();
        let original_len = doc.entities.len();
        let cmd = Command::CreateEntity {
            id: StableId::new("ent_01"),
            name: "Foo".to_string(),
            components: vec![],
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities.len(), original_len + 1);
        apply(&mut doc, &inverse).unwrap();
        assert_eq!(doc.entities.len(), original_len);
        assert_eq!(doc, empty_doc());
    }

    #[test]
    fn test_forward_inverse_roundtrip_set_field() {
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components(
            "ent_01",
            "Foo",
            vec![transform2d(50.0, 50.0)],
        ));
        let cmd = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            field_path: "translation.x".to_string(),
            value: json!(999.0),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(
            doc.entities[0].components[0].values["translation"]["x"],
            json!(999.0)
        );
        apply(&mut doc, &inverse).unwrap();
        assert_eq!(
            doc.entities[0].components[0].values["translation"]["x"],
            json!(50.0)
        );
    }

    #[test]
    fn test_forward_inverse_roundtrip_reparent() {
        let mut doc = empty_doc();
        doc.entities.push(entity_with_components("A", "A", vec![]));
        doc.entities.push(entity_with_components("B", "B", vec![]));
        let cmd = Command::ReparentEntity {
            entity_id: StableId::new("A"),
            old_parent: None,
            new_parent: Some(StableId::new("B")),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities[0].parent, Some(StableId::new("B")));
        apply(&mut doc, &inverse).unwrap();
        assert_eq!(doc.entities[0].parent, None);
    }

    // ===== Validation leaves doc unchanged =====

    #[test]
    fn test_failed_validation_leaves_doc_unchanged() {
        let _ = init_user_schema_registry();
        let mut doc = empty_doc();
        doc.entities
            .push(entity_with_components("ent_01", "Foo", vec![]));
        let snapshot_before = doc.clone();
        let cmd = Command::AddComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Bogus"),
            values: json!({}),
        };
        let _ = apply(&mut doc, &cmd);
        assert_eq!(doc, snapshot_before);
    }

    #[test]
    fn test_field_path_helper_simple() {
        let mut v = json!({"a": 1});
        let old = set_field_path(&mut v, "a", json!(99)).unwrap();
        assert_eq!(old, json!(1));
        assert_eq!(v["a"], json!(99));
    }

    #[test]
    fn test_field_path_helper_nested() {
        let mut v = json!({"a": {"b": {"c": 1}}});
        let old = set_field_path(&mut v, "a.b.c", json!(42)).unwrap();
        assert_eq!(old, json!(1));
        assert_eq!(v["a"]["b"]["c"], json!(42));
    }

    #[test]
    fn test_field_path_helper_missing() {
        let mut v = json!({"a": 1});
        let result = set_field_path(&mut v, "b", json!(42));
        assert!(matches!(result, Err(CommandError::FieldNotFound(_))));
    }

    // ===== UpsertOverride =====

    fn make_instance(instance_id: &str) -> (SceneInstance, SceneDocument) {
        let inst = SceneInstance {
            instance_components: vec![],
            instance_id: StableId::new(instance_id),
            asset_ref: crate::scene_asset::AssetReference::new("assets/test"),
            asset_version_seen: 1,
            id_map: Default::default(),
            component_overrides: vec![],
            orphaned_component_overrides: vec![],
        };
        let mut doc = empty_doc();
        doc.instances
            .insert(StableId::new(instance_id), inst.clone());
        (inst, doc)
    }

    // S1 — Upsert inserts into empty overrides
    #[test]
    fn test_upsert_override_inserts_into_empty() {
        let (_, mut doc) = make_instance("inst_1");
        let cmd = Command::UpsertOverride {
            instance_id: StableId::new("inst_1"),
            target_local_id: crate::scene_asset::LocalId::new("root"),
            component_type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: vec!["asset".to_string()],
            value: serde_json::json!("cannon.png"),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(
            doc.instances
                .get(&StableId::new("inst_1"))
                .unwrap()
                .component_overrides
                .len(),
            1
        );
        // Inverse should be RevertOverride since there was no prior override
        assert!(matches!(inverse, Command::RevertOverride { .. }));
    }

    // S2 — Upsert forward/inverse roundtrip (replaces same-key override)
    #[test]
    fn test_forward_inverse_roundtrip_upsert_override() {
        let (_, mut doc) = make_instance("inst_1");
        // Pre-populate with an override
        doc.instances
            .get_mut(&StableId::new("inst_1"))
            .unwrap()
            .component_overrides
            .push(crate::scene_instance::ComponentOverride {
                target_local_id: crate::scene_asset::LocalId::new("root"),
                component_type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                field_path: vec!["asset".to_string()],
                value: serde_json::json!("cannon.png"),
                status: crate::scene_instance::ComponentOverrideStatus::Active,
            });

        let cmd = Command::UpsertOverride {
            instance_id: StableId::new("inst_1"),
            target_local_id: crate::scene_asset::LocalId::new("root"),
            component_type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: vec!["asset".to_string()],
            value: serde_json::json!("enemy.png"),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();

        // Verify new value is stored
        assert_eq!(
            doc.instances
                .get(&StableId::new("inst_1"))
                .unwrap()
                .component_overrides[0]
                .value,
            serde_json::json!("enemy.png")
        );

        // Apply inverse — should restore original value
        apply(&mut doc, &inverse).unwrap();
        assert_eq!(
            doc.instances
                .get(&StableId::new("inst_1"))
                .unwrap()
                .component_overrides[0]
                .value,
            serde_json::json!("cannon.png")
        );
    }

    // ===== RevertOverride =====

    // S3 — Revert removes the matching override
    #[test]
    fn test_revert_override_removes_matching() {
        let (_, mut doc) = make_instance("inst_1");
        doc.instances
            .get_mut(&StableId::new("inst_1"))
            .unwrap()
            .component_overrides
            .push(crate::scene_instance::ComponentOverride {
                target_local_id: crate::scene_asset::LocalId::new("root"),
                component_type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                field_path: vec!["asset".to_string()],
                value: serde_json::json!("cannon.png"),
                status: crate::scene_instance::ComponentOverrideStatus::Active,
            });

        let cmd = Command::RevertOverride {
            instance_id: StableId::new("inst_1"),
            target_local_id: crate::scene_asset::LocalId::new("root"),
            component_type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: vec!["asset".to_string()],
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert!(
            doc.instances
                .get(&StableId::new("inst_1"))
                .unwrap()
                .component_overrides
                .is_empty()
        );

        // Inverse should re-insert
        assert!(matches!(inverse, Command::UpsertOverride { .. }));
    }

    // S4 — Revert of absent override is no-op
    #[test]
    fn test_revert_override_noop() {
        let (_, mut doc) = make_instance("inst_1");
        let cmd = Command::RevertOverride {
            instance_id: StableId::new("inst_1"),
            target_local_id: crate::scene_asset::LocalId::new("root"),
            component_type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: vec!["asset".to_string()],
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        // No override was present — still no override
        assert!(
            doc.instances
                .get(&StableId::new("inst_1"))
                .unwrap()
                .component_overrides
                .is_empty()
        );
        // Inverse is self (noop)
        assert!(matches!(inverse, Command::RevertOverride { .. }));
    }

    // ===== TASK-375: gallery scene-file ops =====

    fn gallery_document() -> SceneDocument {
        let mut doc = empty_doc();
        doc.scene_id = "composition-lab".to_string();
        doc.name = "Composition Lab".to_string();
        doc
    }

    fn gallery_create_cmd(document: SceneDocument) -> Command {
        Command::CreateGallerySceneFile {
            entry_id: "gallery.composition-lab".to_string(),
            target_path: "scenes/composition-lab.scene.json".to_string(),
            document,
        }
    }

    fn gallery_store() -> std::sync::Arc<editor_application::InMemoryProjectStore> {
        std::sync::Arc::new(editor_application::InMemoryProjectStore::new())
    }

    fn store_ctx(
        store: &std::sync::Arc<editor_application::InMemoryProjectStore>,
    ) -> ProcessorContext {
        ProcessorContext::empty()
            .with_project_store(Some(store.clone() as std::sync::Arc<dyn editor_model::ports::ProjectStore>))
    }

    #[test]
    fn test_gallery_create_writes_canonical_bytes_and_undo_removes() {
        use editor_model::ports::ProjectStore as _;
        let store = gallery_store();
        let ctx = store_ctx(&store);
        let mut doc = empty_doc();
        let gallery_doc = gallery_document();
        let cmd = gallery_create_cmd(gallery_doc.clone());

        let inverse = apply_with_context(&mut doc, &cmd, &ctx)
            .expect("create applies against the store");
        // Current document untouched; artifact created with the exact
        // canonical bytes the native gallery instantiate derives.
        assert_eq!(doc.scene_id, "test");
        let bytes = store
            .read("scenes/composition-lab.scene.json")
            .expect("scene file created");
        assert_eq!(
            bytes,
            editor_application::scene_service::canonical_scene_bytes(&gallery_doc)
        );
        assert!(matches!(
            inverse,
            Command::RemoveGallerySceneFile { .. }
        ));

        // Undo (applying the inverse) removes the file with no residue.
        let redo = apply_with_context(&mut doc, &inverse, &ctx).expect("undo applies");
        assert!(
            !store
                .exists("scenes/composition-lab.scene.json")
                .unwrap()
        );
        assert!(matches!(redo, Command::CreateGallerySceneFile { .. }));

        // Redo recreates byte-identically; second undo removes again.
        apply_with_context(&mut doc, &redo, &ctx).expect("redo applies");
        assert!(store.exists("scenes/composition-lab.scene.json").unwrap());
        apply_with_context(&mut doc, &inverse, &ctx).expect("second undo applies");
        assert!(
            !store
                .exists("scenes/composition-lab.scene.json")
                .unwrap()
        );
    }

    #[test]
    fn test_gallery_create_collision_rejected_and_file_untouched() {
        use editor_model::ports::ProjectStore as _;
        let store = gallery_store();
        store
            .write("scenes/composition-lab.scene.json", b"{}\n", false)
            .unwrap();
        let ctx = store_ctx(&store);
        let mut doc = empty_doc();
        let err = apply_with_context(
            &mut doc,
            &gallery_create_cmd(gallery_document()),
            &ctx,
        )
        .expect_err("different existing bytes must collide");
        assert!(
            err.to_string().contains("already exists with different content"),
            "{err}"
        );
        assert_eq!(
            store.read("scenes/composition-lab.scene.json").unwrap(),
            b"{}\n",
            "collision leaves the existing file byte-identical"
        );
    }

    #[test]
    fn test_gallery_create_idempotent_for_same_bytes() {
        use editor_model::ports::ProjectStore as _;
        let store = gallery_store();
        let ctx = store_ctx(&store);
        let mut doc = empty_doc();
        let cmd = gallery_create_cmd(gallery_document());
        apply_with_context(&mut doc, &cmd, &ctx).unwrap();
        // Trial/preview re-application with identical bytes is fine.
        apply_with_context(&mut doc, &cmd, &ctx).expect("idempotent re-create");
        assert!(store.exists("scenes/composition-lab.scene.json").unwrap());
    }

    #[test]
    fn test_gallery_remove_refuses_modified_file() {
        use editor_model::ports::ProjectStore as _;
        let store = gallery_store();
        let ctx = store_ctx(&store);
        let mut doc = empty_doc();
        let inverse = apply_with_context(
            &mut doc,
            &gallery_create_cmd(gallery_document()),
            &ctx,
        )
        .unwrap();
        // User edits the instantiated file; undo must not delete it.
        store
            .write("scenes/composition-lab.scene.json", b"user edits\n", false)
            .unwrap();
        let err = apply_with_context(&mut doc, &inverse, &ctx)
            .expect_err("modified file must refuse removal");
        assert!(
            err.to_string().contains("refusing to delete a modified file"),
            "{err}"
        );
        assert_eq!(
            store.read("scenes/composition-lab.scene.json").unwrap(),
            b"user edits\n"
        );
    }

    #[test]
    fn test_gallery_ops_require_store_and_validate_target() {
        let mut doc = empty_doc();
        let cmd = gallery_create_cmd(gallery_document());
        // Store-less apply (preview path) fails typed, writes nothing.
        let err = apply(&mut doc, &cmd).expect_err("store-less apply must fail");
        assert!(matches!(err, CommandError::Unsupported(_)), "{err}");
        // Structural validation: escaping target rejected pure.
        let bad = Command::CreateGallerySceneFile {
            entry_id: "gallery.composition-lab".to_string(),
            target_path: "../escape.scene.json".to_string(),
            document: gallery_document(),
        };
        assert!(validate(&doc, &bad).is_err());
        let absolute = Command::RemoveGallerySceneFile {
            entry_id: "gallery.composition-lab".to_string(),
            target_path: "/abs.scene.json".to_string(),
            document: gallery_document(),
        };
        assert!(validate(&doc, &absolute).is_err());
    }

    // ===== TASK-698: ReplaceInstanceAsset exact restore + body resolution =====

    fn replace_body(
        path: &str,
        version: u32,
        entities: &[(&str, serde_json::Value)],
    ) -> SceneAssetDocument {
        SceneAssetDocument {
            layers: vec![],
            asset_id: format!("asset-{path}"),
            logical_path: path.to_string(),
            role: crate::scene_asset::SceneAssetRole::Actor,
            version,
            entities: entities
                .iter()
                .map(|(local_id, values)| crate::scene_asset::SceneAssetEntity {
                    local_id: crate::scene_asset::SceneAssetLocalId::new(*local_id),
                    local_path: (*local_id).to_string(),
                    name: (*local_id).to_string(),
                    components: vec![ComponentInstance {
                        type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                        values: values.clone(),
                    }],
                    extension_data: BTreeMap::new(),
                })
                .collect(),
            relationships: vec![],
            exposed_properties: vec![],
            metadata: Default::default(),
            extension_data: BTreeMap::new(),
        }
    }

    fn replace_override(
        target: &str,
        field: &str,
        value: serde_json::Value,
        status: crate::scene_instance::ComponentOverrideStatus,
    ) -> crate::scene_instance::ComponentOverride {
        crate::scene_instance::ComponentOverride {
            target_local_id: crate::scene_asset::SceneAssetLocalId::new(target),
            component_type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: vec![field.to_string()],
            value,
            status,
        }
    }

    /// Instance on assets/a v1: two active overrides (both valid vs body
    /// A) plus one orphaned override whose target is absent everywhere.
    fn replace_fixture_instance() -> SceneInstance {
        use crate::scene_instance::ComponentOverrideStatus as S;
        SceneInstance {
            instance_components: vec![sprite2d("mine.png")],
            instance_id: StableId::new("inst_1"),
            asset_ref: crate::scene_asset::AssetReference::new("assets/a"),
            asset_version_seen: 1,
            id_map: vec![(
                crate::scene_asset::SceneAssetLocalId::new("abc"),
                StableId::new("sid_abc"),
            )]
            .into_iter()
            .collect(),
            component_overrides: vec![
                replace_override("abc", "asset", json!("cannon.png"), S::Active),
                replace_override("abc", "hp", json!(42), S::Active),
            ],
            orphaned_component_overrides: vec![replace_override(
                "ghost",
                "asset",
                json!("g.png"),
                S::Orphaned,
            )],
        }
    }

    fn doc_json(doc: &SceneDocument) -> serde_json::Value {
        serde_json::to_value(doc).unwrap()
    }

    #[test]
    fn task698_replace_undo_redo_byte_exact() {
        use crate::scene_instance::ComponentOverrideStatus as S;
        // Body B: `hp` field gone (override o2 must go Stale) and a new
        // entity `xyz` appears (resync mints it into id_map).
        let body_b = replace_body(
            "assets/b",
            2,
            &[
                ("abc", json!({"asset": "b.png"})),
                ("xyz", json!({"asset": "x.png", "hp": 1})),
            ],
        );
        let mut doc = empty_doc();
        doc.instances
            .insert(StableId::new("inst_1"), replace_fixture_instance());
        let original = doc_json(&doc);

        let cmd = Command::ReplaceInstanceAsset {
            instance_id: StableId::new("inst_1"),
            new_asset_ref: crate::scene_asset::AssetReference::new("assets/b"),
            new_asset_version: 2,
            captured_old: None,
        };
        let ctx_b = ProcessorContext::with_asset_body(Some(body_b));
        let inverse = apply_with_context(&mut doc, &cmd, &ctx_b)
            .expect("forward replace applies");
        let post_forward = doc_json(&doc);
        {
            let inst = doc.instances.get(&StableId::new("inst_1")).unwrap();
            assert_eq!(inst.asset_ref.as_str(), "assets/b");
            assert_eq!(inst.asset_version_seen, 2);
            assert_eq!(inst.component_overrides[0].status, S::Active);
            assert_eq!(inst.component_overrides[1].status, S::Stale);
            assert!(inst.id_map.contains_key(
                &crate::scene_asset::SceneAssetLocalId::new("xyz")
            ));
        }

        // Undo through the history lane (empty context, like
        // ProcessorApply): must restore the pre-forward document
        // byte-exactly, not merely flip ref/version back.
        let redo = apply_with_context(&mut doc, &inverse, &ProcessorContext::empty())
            .expect("undo applies");
        assert_eq!(doc_json(&doc), original, "undo must be byte-exact");

        // Redo must reproduce the post-forward document byte-exactly.
        apply_with_context(&mut doc, &redo, &ProcessorContext::empty())
            .expect("redo applies");
        assert_eq!(doc_json(&doc), post_forward, "redo must be byte-exact");
    }

    #[test]
    fn task698_wrong_body_context_does_not_resync() {
        // Context carries body C (assets/c v9) but the intent is B v2:
        // resyncing against C would corrupt statuses/id_map, so the
        // forward apply must resolve NO body and only flip ref/version.
        let body_c = replace_body("assets/c", 9, &[("abc", json!({"asset": "c.png"}))]);
        let mut doc = empty_doc();
        let fixture = replace_fixture_instance();
        doc.instances.insert(StableId::new("inst_1"), fixture.clone());
        let cmd = Command::ReplaceInstanceAsset {
            instance_id: StableId::new("inst_1"),
            new_asset_ref: crate::scene_asset::AssetReference::new("assets/b"),
            new_asset_version: 2,
            captured_old: None,
        };
        let ctx_c = ProcessorContext::with_asset_body(Some(body_c));
        apply_with_context(&mut doc, &cmd, &ctx_c).expect("forward applies");
        let inst = doc.instances.get(&StableId::new("inst_1")).unwrap();
        assert_eq!(inst.asset_ref.as_str(), "assets/b");
        assert_eq!(inst.asset_version_seen, 2);
        assert_eq!(inst.component_overrides, fixture.component_overrides);
        assert_eq!(
            inst.orphaned_component_overrides,
            fixture.orphaned_component_overrides
        );
        assert_eq!(inst.id_map, fixture.id_map);
    }

    #[test]
    fn task698_captured_old_memento_rejected_as_public() {
        let mut doc = empty_doc();
        let fixture = replace_fixture_instance();
        doc.instances
            .insert(StableId::new("inst_1"), fixture.clone());
        let memento_cmd = Command::ReplaceInstanceAsset {
            instance_id: StableId::new("inst_1"),
            new_asset_ref: fixture.asset_ref.clone(),
            new_asset_version: fixture.asset_version_seen,
            captured_old: Some(fixture),
        };
        // The exact-restore memento is history-internal (TASK-507):
        // public frontiers must reject it typed, never apply it.
        let err = apply_public(&mut doc, &memento_cmd)
            .expect_err("public apply must reject a captured_old memento");
        assert!(
            matches!(
                err,
                CommandError::HistoryInternalCommand {
                    kind: "ReplaceInstanceAsset"
                }
            ),
            "{err}"
        );
        assert!(matches!(
            validate_public(&doc, &memento_cmd),
            Err(CommandError::HistoryInternalCommand {
                kind: "ReplaceInstanceAsset"
            })
        ));
        // Grouping in a batch cannot launder it either.
        let grouped = Command::Batch {
            label: "g".to_string(),
            commands: vec![memento_cmd],
        };
        assert!(matches!(
            apply_public(&mut doc, &grouped),
            Err(CommandError::BatchFailed { index: 0, .. })
        ));
    }

    #[test]
    fn task698_batch_two_refs_resolve_own_bodies_and_undo_exact() {
        use crate::scene_instance::ComponentOverrideStatus as S;
        // Body B (v2): `hp` gone -> Stale. Body C (v3): `hp` kept as a
        // number -> stays Active. One shared body would misclassify
        // exactly one of the two batched replaces.
        let body_b = replace_body("assets/b", 2, &[("abc", json!({"asset": "b.png"}))]);
        let body_c = replace_body(
            "assets/c",
            3,
            &[("abc", json!({"asset": "c.png", "hp": 7}))],
        );
        let mut doc = empty_doc();
        for id in ["inst_1", "inst_2"] {
            let mut inst = replace_fixture_instance();
            inst.instance_id = StableId::new(id);
            doc.instances.insert(StableId::new(id), inst);
        }
        let original = doc_json(&doc);
        let batch = Command::Batch {
            label: "two replaces".to_string(),
            commands: vec![
                Command::ReplaceInstanceAsset {
                    instance_id: StableId::new("inst_1"),
                    new_asset_ref: crate::scene_asset::AssetReference::new("assets/b"),
                    new_asset_version: 2,
                    captured_old: None,
                },
                Command::ReplaceInstanceAsset {
                    instance_id: StableId::new("inst_2"),
                    new_asset_ref: crate::scene_asset::AssetReference::new("assets/c"),
                    new_asset_version: 3,
                    captured_old: None,
                },
            ],
        };
        let ctx = ProcessorContext::empty().with_asset_bodies([body_b, body_c]);
        let inverse = apply_with_context(&mut doc, &batch, &ctx).expect("batch applies");
        let post_forward = doc_json(&doc);
        {
            let i1 = doc.instances.get(&StableId::new("inst_1")).unwrap();
            let i2 = doc.instances.get(&StableId::new("inst_2")).unwrap();
            assert_eq!(i1.asset_ref.as_str(), "assets/b");
            assert_eq!(i2.asset_ref.as_str(), "assets/c");
            assert_eq!(i1.component_overrides[1].status, S::Stale, "vs B: hp gone");
            assert_eq!(
                i2.component_overrides[1].status,
                S::Active,
                "vs C: hp kept"
            );
        }
        // Batch undo/redo through the body-less history lane: both
        // instances must come back byte-exactly, each from its own
        // memento (no resync recompute is possible there).
        let redo = apply_with_context(&mut doc, &inverse, &ProcessorContext::empty())
            .expect("batch undo applies");
        assert_eq!(doc_json(&doc), original, "batch undo must be byte-exact");
        apply_with_context(&mut doc, &redo, &ProcessorContext::empty())
            .expect("batch redo applies");
        assert_eq!(doc_json(&doc), post_forward, "batch redo must be byte-exact");
    }

    #[test]
    fn task698_mismatched_memento_never_restores() {
        // A captured_old whose ref/version do not match the intent is
        // not an exact restore: forward semantics run (ref flips,
        // body-matched resync), the fabricated state is ignored.
        let mut doc = empty_doc();
        let fixture = replace_fixture_instance();
        doc.instances
            .insert(StableId::new("inst_1"), fixture.clone());
        let mut fabricated = fixture.clone();
        fabricated.component_overrides.clear();
        let cmd = Command::ReplaceInstanceAsset {
            instance_id: StableId::new("inst_1"),
            new_asset_ref: crate::scene_asset::AssetReference::new("assets/b"),
            new_asset_version: 2,
            captured_old: Some(fabricated),
        };
        let body_b = replace_body("assets/b", 2, &[("abc", json!({"asset": "b.png"}))]);
        let ctx_b = ProcessorContext::with_asset_body(Some(body_b));
        apply_with_context(&mut doc, &cmd, &ctx_b).expect("forward applies");
        let inst = doc.instances.get(&StableId::new("inst_1")).unwrap();
        assert_eq!(inst.asset_ref.as_str(), "assets/b");
        assert_eq!(
            inst.component_overrides.len(),
            2,
            "mismatched memento must not clear overrides"
        );
    }
}
