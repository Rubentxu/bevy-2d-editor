//! Command System types for the Bevy 2D Editor.
//!
//! Defines the typed Command enum, metadata, envelope, result, and error types
//! that form the editor's mutation surface. Per Hito 0 §6.4, commands are
//! semantic (not raw diffs), fully reversible, and carry authorship metadata
//! for future agent auditing.
//!
//! H2.3: moved from `editor_bevy::command` so `OperationLog` (which depends on
//! `Command`/`CommandEnvelope`/`CommandError`) can live in `editor_model::operation_log`
//! as part of `SceneSessionState` on `EditorSession`. Existing field-level docs
//! are preserved in `editor-bevy::command` history; new fields added in editor-model
//! MUST add a `///` line.
#![allow(missing_docs)]

use crate::component::ComponentInstance;
use crate::ids::{SceneAssetLocalId, StableId};
use crate::principal::Principal;
use crate::scene_asset::AssetReference;
use crate::scene_instance::SceneInstance;
use crate::schema::{ComponentSchema, ComponentTypeId, FieldDef};
use crate::world::EntranceRef;
use crate::world_command::WorldCommand;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Typed command enum covering the 8 semantic operations from Hito 0 §6.4
/// plus a `Batch` wrapper for gesture grouping.
///
/// Uses `#[serde(tag = "type")]` so each variant serializes as
/// `{"type": "CreateEntity", ...}` — self-describing and extensible.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "PascalCase")]
pub enum Command {
    /// Add a new entity to the document.
    CreateEntity {
        id: StableId,
        name: String,
        #[serde(default)]
        components: Vec<ComponentInstance>,
    },
    /// No-op marker. Used internally by Wave D3 callers that route
    /// through `apply_envelope_internal` and need a non-Option
    /// `inverse` placeholder for the `CommandResult` schema. The
    /// processor treats Noop as a no-op: applying it mutates nothing
    /// and the inverse is itself. Frontend code MUST NOT emit
    /// `Noop`; the editor UI never serialises it.
    Noop {},
    /// Remove an entity from the document. Children are reparented to root.
    DeleteEntity { id: StableId },
    /// TASK-491: internal exact-restore inverse of
    /// [`DeleteEntity`](Command::DeleteEntity). Restores the captured
    /// entity verbatim — `id`, `local_id`, `parent`, components
    /// (order and values, duplicates included) and `extension_data` —
    /// at its captured index, and re-parents the children the delete
    /// had moved to root back under it. Unlike the public
    /// `CreateEntity` path it does not materialize schema defaults and
    /// is not rejected by the singleton policy: it only recreates data
    /// that already existed in the document (possibly legacy).
    /// Processor-generated for undo; not a public creation surface.
    RestoreEntity {
        /// The exact entity to re-insert.
        entity: Box<crate::document::Entity>,
        /// Index the entity occupied before deletion (clamped to the
        /// current length at apply time).
        #[serde(default)]
        index: usize,
        /// Children whose `parent` the delete reset to root and this
        /// restore must point back at the entity.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        reparented_children: Vec<StableId>,
    },
    /// TASK-491: internal exact-restore inverse of
    /// [`RemoveComponent`](Command::RemoveComponent). Re-inserts the
    /// captured instance — exact `values`, no materialized schema
    /// defaults — at its captured index. Unlike the public
    /// `AddComponent` path it is not rejected when the entity still
    /// carries another copy of `type_id` (legacy reconciliation undo).
    /// Processor-generated for undo; not a public creation surface.
    RestoreComponent {
        entity_id: StableId,
        type_id: ComponentTypeId,
        #[serde(default)]
        values: serde_json::Value,
        /// Index the instance occupied before removal (clamped at apply).
        #[serde(default)]
        index: usize,
    },
    /// TASK-491: internal exact inverse of
    /// [`RestoreComponent`](Command::RestoreComponent): removes the
    /// instance at `index` (not the first copy of a type), so
    /// inverse-of-inverse chains stay exact on legacy documents with
    /// duplicates. Processor-generated; not a public surface.
    RemoveComponentAt {
        entity_id: StableId,
        #[serde(default)]
        index: usize,
    },
    /// Attach a new component instance to an existing entity.
    AddComponent {
        entity_id: StableId,
        type_id: ComponentTypeId,
        #[serde(default)]
        values: serde_json::Value,
    },
    /// Remove a component instance from an entity.
    RemoveComponent {
        entity_id: StableId,
        type_id: ComponentTypeId,
    },
    /// Update one field of a component instance.
    /// `field_path` is dotted, e.g. `"translation.x"` or `"color.r"`.
    SetComponentField {
        entity_id: StableId,
        type_id: ComponentTypeId,
        field_path: String,
        value: serde_json::Value,
    },
    /// Update the same field on the same component on multiple entities at
    /// once (v0.82 P2, ADR-0025). Inverse is generated by reusing the
    /// existing `Batch`-of-`SetComponentField` apply path; each entity's
    /// pre-state is captured independently so undo restores divergent
    /// values correctly. Empty `entity_ids` is a validation failure; the
    /// frontend filters out entities that do not own `type_id`, so an
    /// inner sub-command failure here is treated as a programming bug
    /// rather than expected runtime input.
    ///
    /// TASK-506: the destination contract is the shared cardinality
    /// policy ([`unique_component_index`]): every destination must
    /// own exactly one copy of `type_id` carrying `field_path`, or
    /// the whole operation rejects at that destination's index with
    /// no partial write. Callers that want owner pre-filtering (the
    /// GUI frontend; the native authoring service's documented
    /// public contract) apply it explicitly before dispatch instead
    /// of relying on per-surface leniency.
    SetComponentFieldOnMultiple {
        /// Sorted, de-duplicated target entities.
        entity_ids: Vec<StableId>,
        type_id: ComponentTypeId,
        field_path: String,
        value: serde_json::Value,
    },
    /// Move an entity under a new parent. `old_parent` is captured pre-state
    /// for inverse generation; the caller may leave it as `None` and the
    /// processor will populate it during apply.
    ReparentEntity {
        entity_id: StableId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        old_parent: Option<StableId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_parent: Option<StableId>,
    },
    /// Change an entity's human-readable name. The `id` MUST NOT change.
    RenameEntity {
        entity_id: StableId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        old_name: Option<String>,
        new_name: String,
    },
    /// Group multiple commands into a single atomic history entry.
    /// On failure, all previously applied commands in the batch are rolled back.
    Batch {
        label: String,
        commands: Vec<Command>,
    },
    /// Place a Scene Asset as a new Scene Instance in the document.
    /// ADR-0007 §Command surface: instances share the scene OperationLog.
    PlaceInstance {
        instance_id: StableId,
        asset_ref: AssetReference,
        asset_version: u32,
        id_map: BTreeMap<SceneAssetLocalId, StableId>,
        /// Components owned by the placed occurrence (placement-time).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        instance_components: Vec<ComponentInstance>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        component_overrides: Vec<crate::scene_instance::ComponentOverride>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        orphaned_component_overrides: Vec<crate::scene_instance::ComponentOverride>,
    },
    /// Remove a Scene Instance from the document.
    /// Inverse is PlaceInstance restoring the full captured pre-state.
    RemoveInstance { instance_id: StableId },
    /// Replace the asset_ref of an existing Scene Instance.
    /// Runs resync to reclassify overrides; captures pre-state for inverse.
    ReplaceInstanceAsset {
        instance_id: StableId,
        new_asset_ref: AssetReference,
        new_asset_version: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        captured_old: Option<SceneInstance>,
    },
    /// Insert or replace a component override on a Scene Instance.
    /// Inverse: RevertOverride if no prior override existed; UpsertOverride{old_patch} otherwise.
    UpsertOverride {
        instance_id: StableId,
        target_local_id: SceneAssetLocalId,
        component_type_id: ComponentTypeId,
        field_path: Vec<String>,
        value: serde_json::Value,
    },
    /// Remove a component override from a Scene Instance.
    /// Idempotent no-op when absent; inverse re-inserts the captured patch.
    RevertOverride {
        instance_id: StableId,
        target_local_id: SceneAssetLocalId,
        component_type_id: ComponentTypeId,
        field_path: Vec<String>,
    },
    // ─────────────────────────────────────────────────────────────────────────
    // Hito 4 Order 7 — SceneComponent authoring commands
    // ─────────────────────────────────────────────────────────────────────────
    /// Create a new SceneComponent schema (Bevy 0.19 `#[derive(SceneComponent)]`).
    /// The schema's `kind` is implicitly `SchemaKind::SceneComponent`. Inverse
    /// removes the schema (which cascades to any entity referencing it).
    CreateSceneComponent {
        /// Full schema JSON (type_id, display_name, fields, kind, binding,
        /// auto_spawn, source_location, exports_to_bevy).
        schema: ComponentSchema,
    },
    /// Update an existing SceneComponent schema's fields. Inverse restores
    /// the captured pre-state schema.
    UpdateSceneComponentFields {
        type_id: ComponentTypeId,
        /// Replacement field list. The whole `fields: Vec<FieldDef>` is
        /// replaced atomically; partial updates use the underlying
        /// `SetComponentField` command instead.
        fields: Vec<FieldDef>,
    },
    /// Bind a schema (typically `Simple` or `SceneComponent`) to a scene
    /// asset. When the schema is `Simple`, the bind upgrades it to
    /// `SceneComponent` and sets `bound_scene_asset_ref`. When the schema
    /// is `SceneComponent`, only the binding is updated. Passing
    /// `scene_asset_id = None` clears the binding (downgrades
    /// `SceneComponent` to `Simple`).
    BindSceneToSchema {
        type_id: ComponentTypeId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scene_asset_id: Option<String>,
    },
    // ─────────────────────────────────────────────────────────────────────────
    // ADR-0037 — World Workspace commands
    // ─────────────────────────────────────────────────────────────────────────
    /// World workspace commands (topology + navigation).
    World(crate::world_command::WorldCommand),
    /// Replace the whole persisted Rig Studio state (TASK-218, C12).
    /// Inverse captures the previous state (`None` removes the key),
    /// so undo/redo ride the document operation log. The processor
    /// validates the incoming state before committing; a rejected
    /// state leaves the document untouched.
    SetRigStudioState {
        /// New studio state, or `None` to clear it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<crate::rig_studio::RigStudioState>,
    },
    /// Replace the whole persisted Atlas Studio state (TASK-220, C14).
    /// Inverse captures the previous state (`None` removes the key),
    /// so repack undo/redo ride the document operation log. The
    /// processor validates the incoming state before committing; a
    /// rejected state leaves the document untouched.
    SetAtlasStudioState {
        /// New studio state, or `None` to clear it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<crate::atlas::AtlasStudioState>,
    },
    /// Replace the whole persisted Physics Studio state (TASK-223, C17).
    /// Inverse captures the previous state (`None` removes the key),
    /// so collider authoring/rebake undo/redo ride the document
    /// operation log. The processor validates the incoming state
    /// before committing; a rejected state leaves the document untouched.
    SetPhysicsStudioState {
        /// New studio state, or `None` to clear it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<crate::physics::PhysicsStudioState>,
    },
    /// Replace the whole persisted Sprite Studio state (TASK-222, C16).
    /// Inverse captures the previous state (`None` removes the key),
    /// so sprite edits undo/redo ride the document operation log. The
    /// processor validates the incoming state before committing; a
    /// rejected state leaves the document untouched.
    SetSpriteStudioState {
        /// New studio state, or `None` to clear it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<crate::sprite::SpriteStudioState>,
    },
    /// Replace the whole persisted World Studio state (TASK-225, C19).
    /// Inverse captures the previous state (`None` removes the key),
    /// so generation parameters, cell overrides and portals undo/redo
    /// ride the document operation log. The processor validates the
    /// incoming state before committing; a rejected state leaves the
    /// document untouched.
    SetWorldStudioState {
        /// New studio state, or `None` to clear it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<crate::world_studio::WorldStudioState>,
    },
    // ─────────────────────────────────────────────────────────────────────────
    // TASK-375 — Gallery scene-file instantiation (ChangeSet op)
    // ─────────────────────────────────────────────────────────────────────────
    /// Create one new scene file in the project store from a gallery
    /// example-scene entry (TASK-375; gallery.composition-lab class).
    ///
    /// This is the *only* gallery class represented as a document
    /// ChangeSet op, because its whole effect is one store file: the
    /// canonical bytes of `document` at `target_path`. The processor
    /// (editor-bevy, store-backed context) refuses when the target
    /// already exists with different bytes (collision), accepts the
    /// same bytes idempotently, and returns
    /// [`RemoveGallerySceneFile`](Command::RemoveGallerySceneFile) as
    /// its inverse — deleting the created file restores the prior
    /// state exactly. Kit/generator gallery entries are deliberately
    /// NOT represented: installing them mutates the C09 extension and
    /// generator registries (session state, permissions, conflict
    /// detection), which a document ChangeSet cannot invert safely;
    /// those stay on the native `gallery-instantiate` paths.
    ///
    /// The op does not mutate the *current* document; it rides the
    /// ChangeSet machinery (typed parse, base-revision CAS, Workbench
    /// approval, operation-log undo/redo) like every other op. A
    /// store-less processor context fails typed instead of silently
    /// no-opping, so the op can never pretend to have created a file.
    CreateGallerySceneFile {
        /// Gallery entry id the scene came from
        /// (`gallery.composition-lab`).
        entry_id: String,
        /// Store-relative destination path
        /// (`scenes/composition-lab.scene.json`).
        target_path: String,
        /// The exact scene document to materialize; canonical bytes
        /// are derived from it at apply time (the same derivation the
        /// native gallery instantiate uses), never carried as opaque
        /// pre-rendered bytes that could drift from the document.
        document: crate::document::SceneDocument,
    },
    /// Remove a scene file previously created by
    /// [`CreateGallerySceneFile`](Command::CreateGallerySceneFile);
    /// the inverse of a gallery instantiation (undo), and carrying
    /// the captured `document` so redo recreates the exact bytes.
    ///
    /// Safety guard: removal only deletes the target when its current
    /// bytes still equal the canonical bytes of `document`. A file
    /// the user edited since instantiation fails typed instead of
    /// being deleted — undo never destroys foreign edits. An absent
    /// target is an idempotent no-op (trial applications during
    /// undo/redo verification may already have removed it).
    RemoveGallerySceneFile {
        /// Gallery entry id the scene came from.
        entry_id: String,
        /// Store-relative destination path.
        target_path: String,
        /// The document whose canonical bytes guard the deletion and
        /// whose recreation is the inverse (redo).
        document: crate::document::SceneDocument,
    },
}

/// Metadata attached to each command for future agent auditing (Hito 0 §6.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandMetadata {
    /// Who issued the command, as a typed [`Principal`] (TASK-338).
    /// Serializes as the historical wire string (`"user"`, `"agent:<id>"`,
    /// `"system"`, …); unrecognized legacy wires load as
    /// [`Principal::Unknown`] with the raw preserved.
    pub authorship: Principal,
    /// Unix milliseconds when the command was issued.
    pub timestamp: u64,
    /// Optional human/agent explanation of why the command was issued.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
}

impl CommandMetadata {
    /// Convenience constructor with current epoch millis.
    pub fn now(authorship: Principal) -> Self {
        Self {
            authorship,
            timestamp: current_timestamp_ms(),
            rationale: None,
        }
    }

    pub fn with_rationale(mut self, rationale: impl Into<String>) -> Self {
        self.rationale = Some(rationale.into());
        self
    }
}

/// Envelope wrapping a command with its metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandEnvelope {
    pub command: Command,
    pub metadata: CommandMetadata,
}

/// Result of applying a command: the inverse command (for undo) and the
/// post-apply document snapshot (for state confirmation / future logging).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandResult {
    pub inverse: Command,
    pub snapshot: crate::document::SceneDocument,
}

/// Typed errors returned by command validation and application.
#[derive(Debug, Error)]
pub enum CommandError {
    #[error("Entity not found: {0}")]
    EntityNotFound(StableId),

    #[error("Duplicate entity id: {0}")]
    DuplicateId(StableId),

    /// TASK-486: components are singleton per `type_id` on an entity
    /// (Bevy ECS uniqueness). Adding a second instance of a type an
    /// entity already owns, or addressing a field on a legacy document
    /// that still carries duplicates, fails with this typed cause
    /// instead of silently editing/removing the first instance.
    #[error(
        "Duplicate component '{type_id}' on entity {entity_id}: components are singleton per type; remove the extra copies explicitly to reconcile"
    )]
    DuplicateComponent {
        entity_id: StableId,
        type_id: crate::schema::ComponentTypeId,
    },

    #[error("Unknown schema: {0}")]
    UnknownSchema(crate::schema::ComponentTypeId),

    #[error("Field not found: {0}")]
    FieldNotFound(String),

    /// Hito 4 Order 7: command must be applied through a specialized handler
    /// (e.g. `command_scene_component::apply_create`).
    #[error("Command not supported in this processor: {0}")]
    Unsupported(String),

    #[error("Reparent would create cycle through {0}")]
    WouldCreateCycle(StableId),

    #[error("Batch failed at command {index}: {source}")]
    BatchFailed {
        index: usize,
        #[source]
        source: Box<CommandError>,
    },

    #[error("JSON serialization error: {0}")]
    JsonError(String),

    /// Asset has more than one root entity; single-root gate failed.
    #[error("Multiple roots: asset has {0} root entities, expected 1")]
    MultipleRoots(usize),

    /// Asset has no entities; cannot place an empty instance.
    #[error("Empty asset: cannot place instance with zero entities")]
    EmptyAsset,

    /// Instance not found in SceneDocument.instances.
    #[error("Instance not found: {0}")]
    InstanceNotFound(StableId),

    /// Generic error for tile operations and other cases.
    #[error("{0}")]
    Other(String),

    /// Invalid argument supplied to a command — e.g. empty entity_ids,
    /// duplicate ids in a multi-entity payload (v0.82 P2, ADR-0025).
    #[error("Invalid argument: {0}")]
    InvalidArgument(String),

    /// TASK-507: a history-internal exact-restore variant
    /// (`RestoreEntity`, `RestoreComponent`, `RemoveComponentAt`)
    /// arrived through a public editing surface. Those variants are
    /// mementos only the history machinery (undo/redo/rollback)
    /// generates and consumes; a public client emitting one would
    /// restore without a prior operation or fabricate an inverse
    /// for the log. Public frontiers reject it typed with this
    /// cause, before any mutation (see
    /// [`Command::ensure_admissible_as_public`]).
    #[error(
        "history-internal command '{kind}' is reserved for undo/redo/rollback and cannot be issued as a public edit"
    )]
    HistoryInternalCommand {
        /// Serde tag of the offending history-internal variant.
        kind: &'static str,
    },
}

impl From<serde_json::Error> for CommandError {
    fn from(e: serde_json::Error) -> Self {
        CommandError::JsonError(e.to_string())
    }
}

/// TASK-507 — the single forward/inverse classification of the command
/// surface. The exact-restore variants ([`Command::RestoreEntity`],
/// [`Command::RestoreComponent`], [`Command::RemoveComponentAt`]) are
/// history-internal mementos: only the processor's inverse generation
/// creates them and only undo/redo/rollback consumes them. They keep
/// their serde representation (persisted histories must still load and
/// replay through the internal history lane), but they are NOT public
/// editing orders. Every public frontier — WASM/JSON dispatch, the
/// transaction kernel's forward entries, the changeset proposal
/// service, permission derivation — gates intake through
/// [`Command::ensure_admissible_as_public`]; the internal history
/// lane (processor primitives, operation-log undo/redo, kernel
/// rollback) applies them directly.
impl Command {
    /// The serde tag of the first history-internal variant this
    /// command carries — itself, or the first one nested inside a
    /// [`Command::Batch`] (depth-first, in order) — or `None` when the
    /// command is an ordinary public edit order.
    pub fn history_internal_kind(&self) -> Option<&'static str> {
        match self {
            Command::RestoreEntity { .. } => Some("RestoreEntity"),
            Command::RestoreComponent { .. } => Some("RestoreComponent"),
            Command::RemoveComponentAt { .. } => Some("RemoveComponentAt"),
            Command::Batch { commands, .. } => {
                commands.iter().find_map(|c| c.history_internal_kind())
            }
            _ => None,
        }
    }

    /// Whether this command is (or, for a batch, contains) a
    /// history-internal memento that public surfaces must reject.
    pub fn is_history_internal(&self) -> bool {
        self.history_internal_kind().is_some()
    }

    /// Reject a history-internal variant arriving as a public edit
    /// order, walking batches recursively so grouping cannot launder
    /// a restore (`BatchFailed { index, HistoryInternalCommand }` at
    /// the offending child, mirroring batch validation). Pure: never
    /// mutates. Public frontiers call this before any state is taken
    /// or applied; forward commands pass unchanged.
    pub fn ensure_admissible_as_public(&self) -> Result<(), CommandError> {
        match self {
            Command::RestoreEntity { .. } => Err(CommandError::HistoryInternalCommand {
                kind: "RestoreEntity",
            }),
            Command::RestoreComponent { .. } => Err(CommandError::HistoryInternalCommand {
                kind: "RestoreComponent",
            }),
            Command::RemoveComponentAt { .. } => Err(CommandError::HistoryInternalCommand {
                kind: "RemoveComponentAt",
            }),
            Command::Batch { commands, .. } => {
                for (index, child) in commands.iter().enumerate() {
                    child
                        .ensure_admissible_as_public()
                        .map_err(|e| CommandError::BatchFailed {
                            index,
                            source: Box::new(e),
                        })?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

/// TASK-506 — the single component-cardinality policy, pure over
/// `editor-model` types so every surface shares one rule (the GUI
/// processor in `editor-bevy`, the native authoring service in
/// `editor-application`, and the scene-asset operation log):
/// components are **singleton per `type_id` on each entity**,
/// matching Bevy ECS uniqueness. This applies to every schema,
/// builtin or user-defined. Keeping the check centralized here
/// means a future schema-declared multiple cardinality can branch
/// here — at that point the commands would also need a persistent
/// instance identity to stay unambiguous; no current schema
/// requests multiples.
///
/// - Adding a type an entity already owns, or creating an entity
///   whose component list repeats a type, rejects typed with
///   [`CommandError::DuplicateComponent`] before any mutation.
/// - Addressing one instance by type resolves only when exactly
///   one copy exists: zero copies is the caller's missing-component
///   cause, more than one is `DuplicateComponent` (a legacy
///   document carrying duplicates is never edited find-first).
/// - Removal is not gated here: every surface removes the first
///   remaining copy per explicit command, so legacy duplicates
///   reconcile copy by copy and an absent type stays a no-op.
///   Internal exact-restore inverses (`RestoreEntity`,
///   `RestoreComponent`, `RemoveComponentAt`) deliberately bypass
///   this policy — they only recreate data that already existed.
pub fn component_occurrences(components: &[ComponentInstance], type_id: &ComponentTypeId) -> usize {
    components.iter().filter(|c| &c.type_id == type_id).count()
}

fn duplicate_component_error(entity_id: &StableId, type_id: &ComponentTypeId) -> CommandError {
    CommandError::DuplicateComponent {
        entity_id: entity_id.clone(),
        type_id: type_id.clone(),
    }
}

/// Reject adding `type_id` to an entity that already owns a copy.
pub fn ensure_singleton_for_add(
    entity_id: &StableId,
    components: &[ComponentInstance],
    type_id: &ComponentTypeId,
) -> Result<(), CommandError> {
    if component_occurrences(components, type_id) >= 1 {
        return Err(duplicate_component_error(entity_id, type_id));
    }
    Ok(())
}

/// Reject a new entity whose component list repeats a `type_id`
/// (the first repeat in list order names the cause).
pub fn ensure_singleton_for_new_entity(
    entity_id: &StableId,
    components: &[ComponentInstance],
) -> Result<(), CommandError> {
    let mut seen_types: Vec<&ComponentTypeId> = Vec::with_capacity(components.len());
    for component in components {
        if seen_types.contains(&&component.type_id) {
            return Err(duplicate_component_error(entity_id, &component.type_id));
        }
        seen_types.push(&component.type_id);
    }
    Ok(())
}

/// Resolve the unique instance of `type_id`: `Ok(Some(index))` for
/// exactly one copy, `Ok(None)` when the entity owns none (the
/// caller maps its own missing-component cause), and
/// `Err(DuplicateComponent)` when legacy duplicates make the
/// destination ambiguous.
pub fn unique_component_index(
    entity_id: &StableId,
    components: &[ComponentInstance],
    type_id: &ComponentTypeId,
) -> Result<Option<usize>, CommandError> {
    let mut found: Option<usize> = None;
    for (index, component) in components.iter().enumerate() {
        if &component.type_id == type_id {
            if found.is_some() {
                return Err(duplicate_component_error(entity_id, type_id));
            }
            found = Some(index);
        }
    }
    Ok(found)
}

/// Best-effort current time in Unix milliseconds.
/// Falls back to 0 if the system clock is unavailable (rare in WASM).
fn current_timestamp_ms() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        // The WASM bridge provides a date function but we keep the
        // core lib portable. The default 0 is fine for tests; production
        // callers can set the timestamp explicitly.
        0
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::ComponentInstance;

    #[test]
    fn test_create_entity_serializes_with_type_tag() {
        let cmd = Command::CreateEntity {
            id: StableId::new("ent_01"),
            name: "Player".to_string(),
            components: vec![],
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(json.contains("\"type\":\"CreateEntity\""));
        assert!(json.contains("\"id\":\"ent_01\""));
        assert!(json.contains("\"name\":\"Player\""));
    }

    #[test]
    fn test_delete_entity_serializes_with_type_tag() {
        let cmd = Command::DeleteEntity {
            id: StableId::new("ent_01"),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(json.contains("\"type\":\"DeleteEntity\""));
        assert!(json.contains("\"id\":\"ent_01\""));
    }

    #[test]
    fn test_add_component_serializes() {
        let cmd = Command::AddComponent {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            values: serde_json::json!({"translation": {"x": 0.0, "y": 0.0}}),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(json.contains("\"type\":\"AddComponent\""));
        assert!(json.contains("\"type_id\":\"editor.Transform2D\""));
        assert!(json.contains("\"translation\""));
    }

    #[test]
    fn test_set_component_field_serializes() {
        let cmd = Command::SetComponentField {
            entity_id: StableId::new("ent_01"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            field_path: "translation.x".to_string(),
            value: serde_json::json!(100.0),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(json.contains("\"type\":\"SetComponentField\""));
        assert!(json.contains("\"field_path\":\"translation.x\""));
    }

    #[test]
    fn test_reparent_entity_serializes_with_optional_parent() {
        let cmd = Command::ReparentEntity {
            entity_id: StableId::new("ent_01"),
            old_parent: Some(StableId::new("ent_root")),
            new_parent: None,
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(json.contains("\"type\":\"ReparentEntity\""));
        // None for new_parent should be omitted (skip_serializing_if)
        assert!(!json.contains("\"new_parent\""));
        assert!(json.contains("\"old_parent\":\"ent_root\""));
    }

    #[test]
    fn test_reparent_entity_without_old_parent() {
        let cmd = Command::ReparentEntity {
            entity_id: StableId::new("ent_01"),
            old_parent: None,
            new_parent: Some(StableId::new("ent_root")),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        // Both None should be omitted
        assert!(!json.contains("old_parent"));
        assert!(json.contains("\"new_parent\":\"ent_root\""));
    }

    #[test]
    fn test_batch_serializes_with_label() {
        let cmd = Command::Batch {
            label: "drag-gesture".to_string(),
            commands: vec![
                Command::CreateEntity {
                    id: StableId::new("ent_01"),
                    name: "Foo".to_string(),
                    components: vec![],
                },
                Command::DeleteEntity {
                    id: StableId::new("ent_01"),
                },
            ],
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(json.contains("\"type\":\"Batch\""));
        assert!(json.contains("\"label\":\"drag-gesture\""));
        assert!(json.contains("CreateEntity"));
        assert!(json.contains("DeleteEntity"));
    }

    #[test]
    fn test_gallery_scene_file_ops_roundtrip() {
        // TASK-375: the gallery scene-file pair serializes with its
        // type tags and the carried document intact (the exact JSON
        // shape the frontend GalleryPanel proposes).
        let document = crate::document::SceneDocument {
            scene_id: "composition-lab".to_string(),
            name: "Composition Lab".to_string(),
            ..Default::default()
        };
        let create = Command::CreateGallerySceneFile {
            entry_id: "gallery.composition-lab".to_string(),
            target_path: "scenes/composition-lab.scene.json".to_string(),
            document: document.clone(),
        };
        let json = serde_json::to_string(&create).unwrap();
        assert!(
            json.contains("\"type\":\"CreateGallerySceneFile\""),
            "{json}"
        );
        assert!(json.contains("\"entry_id\":\"gallery.composition-lab\""));
        assert!(json.contains("\"target_path\":\"scenes/composition-lab.scene.json\""));
        assert!(json.contains("\"scene_id\":\"composition-lab\""));
        let roundtripped: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtripped, create);

        let remove = Command::RemoveGallerySceneFile {
            entry_id: "gallery.composition-lab".to_string(),
            target_path: "scenes/composition-lab.scene.json".to_string(),
            document,
        };
        let json = serde_json::to_string(&remove).unwrap();
        assert!(
            json.contains("\"type\":\"RemoveGallerySceneFile\""),
            "{json}"
        );
        let roundtripped: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtripped, remove);
    }

    #[test]
    fn test_envelope_roundtrip() {
        let env = CommandEnvelope {
            command: Command::CreateEntity {
                id: StableId::new("ent_01"),
                name: "Player".to_string(),
                components: vec![ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                    values: serde_json::json!({"name": "Player"}),
                }],
            },
            metadata: CommandMetadata::now(Principal::User),
        };
        let json = serde_json::to_string(&env).unwrap();
        let roundtripped: CommandEnvelope = serde_json::from_str(&json).unwrap();
        assert_eq!(env, roundtripped);
    }

    #[test]
    fn test_metadata_roundtrip() {
        let m = CommandMetadata {
            authorship: Principal::Agent("test".to_string()),
            timestamp: 1234567890,
            rationale: Some("Move player to spawn".to_string()),
        };
        let json = serde_json::to_string(&m).unwrap();
        let roundtripped: CommandMetadata = serde_json::from_str(&json).unwrap();
        assert_eq!(m, roundtripped);
    }

    #[test]
    fn test_metadata_with_rationale_helper() {
        let m = CommandMetadata::now(Principal::User).with_rationale("test reason");
        assert_eq!(m.authorship, Principal::User);
        assert_eq!(m.rationale, Some("test reason".to_string()));
    }

    #[test]
    fn test_command_deserialize_from_json() {
        let json = r#"{
            "type": "CreateEntity",
            "id": "ent_test",
            "name": "Spawn",
            "components": []
        }"#;
        let cmd: Command = serde_json::from_str(json).unwrap();
        match cmd {
            Command::CreateEntity {
                id,
                name,
                components,
            } => {
                assert_eq!(id.as_str(), "ent_test");
                assert_eq!(name, "Spawn");
                assert!(components.is_empty());
            }
            _ => panic!("Wrong variant"),
        }
    }

    #[test]
    fn test_command_error_display() {
        let err = CommandError::EntityNotFound(StableId::new("ent_missing"));
        let msg = err.to_string();
        assert!(msg.contains("ent_missing"));
    }

    #[test]
    fn test_upsert_override_serializes_with_type_tag() {
        let cmd = Command::UpsertOverride {
            instance_id: StableId::new("inst_1"),
            target_local_id: SceneAssetLocalId::new("root"),
            component_type_id: ComponentTypeId::new("editor.Sprite2D"),
            field_path: vec!["asset".to_string()],
            value: serde_json::json!("cannon.png"),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(json.contains("\"type\":\"UpsertOverride\""));
        assert!(json.contains("\"instance_id\":\"inst_1\""));
        assert!(json.contains("\"target_local_id\":\"root\""));
        assert!(json.contains("\"component_type_id\":\"editor.Sprite2D\""));
        assert!(json.contains("\"field_path\":[\"asset\"]"));
        assert!(json.contains("\"value\":\"cannon.png\""));
    }

    #[test]
    fn test_revert_override_serializes_with_type_tag() {
        let cmd = Command::RevertOverride {
            instance_id: StableId::new("inst_1"),
            target_local_id: SceneAssetLocalId::new("root"),
            component_type_id: ComponentTypeId::new("editor.Sprite2D"),
            field_path: vec!["asset".to_string()],
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(json.contains("\"type\":\"RevertOverride\""));
        assert!(json.contains("\"instance_id\":\"inst_1\""));
        assert!(json.contains("\"target_local_id\":\"root\""));
        assert!(json.contains("\"component_type_id\":\"editor.Sprite2D\""));
        assert!(json.contains("\"field_path\":[\"asset\"]"));
    }

    #[test]
    fn test_upsert_override_roundtrip() {
        let cmd = Command::UpsertOverride {
            instance_id: StableId::new("inst_1"),
            target_local_id: SceneAssetLocalId::new("root"),
            component_type_id: ComponentTypeId::new("editor.Sprite2D"),
            field_path: vec!["asset".to_string()],
            value: serde_json::json!("cannon.png"),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        let roundtripped: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(cmd, roundtripped);
    }

    #[test]
    fn test_revert_override_roundtrip() {
        let cmd = Command::RevertOverride {
            instance_id: StableId::new("inst_1"),
            target_local_id: SceneAssetLocalId::new("root"),
            component_type_id: ComponentTypeId::new("editor.Sprite2D"),
            field_path: vec!["asset".to_string(), "x".to_string()],
        };
        let json = serde_json::to_string(&cmd).unwrap();
        let roundtripped: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(cmd, roundtripped);
    }

    /// TASK-491 protocol: the exact-restore variants are additive
    /// (new type tags) and round-trip with captured state intact;
    /// pre-existing wire shapes for the touched operations still
    /// deserialize exactly as before (saved documents and old
    /// histories are unaffected — commands never live in documents).
    #[test]
    fn test_task491_restore_variants_roundtrip_and_legacy_shapes_parse() {
        let entity = crate::document::Entity {
            id: StableId::new("ent_mid"),
            local_id: crate::ids::LocalId::new("mid-local"),
            name: "Mid".to_string(),
            parent: Some(StableId::new("ent_root")),
            components: vec![ComponentInstance {
                type_id: ComponentTypeId::new("editor.Sprite2D"),
                values: serde_json::json!({"asset": "dup1.png"}),
            }],
            extension_data: BTreeMap::from([("note".to_string(), serde_json::json!("hijo"))]),
        };
        let restore_entity = Command::RestoreEntity {
            entity: Box::new(entity),
            index: 1,
            reparented_children: vec![StableId::new("ent_child")],
        };
        let json = serde_json::to_string(&restore_entity).unwrap();
        assert!(json.contains("\"type\":\"RestoreEntity\""), "{json}");
        assert!(json.contains("\"local_id\":\"mid-local\""), "{json}");
        assert!(
            json.contains("\"reparented_children\":[\"ent_child\"]"),
            "{json}"
        );
        let roundtripped: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtripped, restore_entity);

        let restore_component = Command::RestoreComponent {
            entity_id: StableId::new("ent_01"),
            type_id: ComponentTypeId::new("editor.Sprite2D"),
            values: serde_json::json!({"asset": "a.png"}),
            index: 1,
        };
        let json = serde_json::to_string(&restore_component).unwrap();
        assert!(json.contains("\"type\":\"RestoreComponent\""), "{json}");
        let roundtripped: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtripped, restore_component);

        let remove_at = Command::RemoveComponentAt {
            entity_id: StableId::new("ent_01"),
            index: 2,
        };
        let json = serde_json::to_string(&remove_at).unwrap();
        assert!(json.contains("\"type\":\"RemoveComponentAt\""), "{json}");
        let roundtripped: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtripped, remove_at);

        // Legacy shapes (as written before TASK-491) parse unchanged.
        let legacy: &[(&str, &str)] = &[
            (
                r#"{"type":"CreateEntity","id":"e1","name":"N","components":[]}"#,
                "CreateEntity",
            ),
            (r#"{"type":"DeleteEntity","id":"e1"}"#, "DeleteEntity"),
            (
                r#"{"type":"AddComponent","entity_id":"e1","type_id":"editor.Visible","values":{"visible":true}}"#,
                "AddComponent",
            ),
            (
                r#"{"type":"RemoveComponent","entity_id":"e1","type_id":"editor.Visible"}"#,
                "RemoveComponent",
            ),
        ];
        for (wire, tag) in legacy {
            let cmd: Command = serde_json::from_str(wire).unwrap();
            let out = serde_json::to_string(&cmd).unwrap();
            assert!(out.contains(&format!("\"type\":\"{tag}\"")), "{out}");
        }
    }

    #[test]
    fn task506_cardinality_policy_resolution() {
        let sprite = |asset: &str| ComponentInstance {
            type_id: ComponentTypeId::new("editor.Sprite2D"),
            values: serde_json::json!({"asset": asset}),
        };
        let visible = ComponentInstance {
            type_id: ComponentTypeId::new("editor.Visible"),
            values: serde_json::json!({"visible": true}),
        };
        let entity_id = StableId::new("ent_01");
        let sprite_tid = ComponentTypeId::new("editor.Sprite2D");
        let components = vec![visible.clone(), sprite("a.png"), sprite("b.png")];

        assert_eq!(component_occurrences(&components, &sprite_tid), 2);
        // Add of an owned type rejects typed; a fresh type passes.
        assert!(matches!(
            ensure_singleton_for_add(&entity_id, &components, &sprite_tid),
            Err(CommandError::DuplicateComponent { .. })
        ));
        assert!(
            ensure_singleton_for_add(
                &entity_id,
                &components,
                &ComponentTypeId::new("editor.Locked")
            )
            .is_ok()
        );
        // New-entity list repeats reject at the first repeat.
        let born = vec![sprite("a.png"), visible.clone(), sprite("b.png")];
        match ensure_singleton_for_new_entity(&entity_id, &born) {
            Err(CommandError::DuplicateComponent {
                entity_id: got,
                type_id: got_tid,
            }) => {
                assert_eq!(got, entity_id);
                assert_eq!(got_tid.as_str(), "editor.Sprite2D");
            }
            other => panic!("expected DuplicateComponent, got {other:?}"),
        }
        assert!(
            ensure_singleton_for_new_entity(&entity_id, &[sprite("a.png"), visible.clone()])
                .is_ok()
        );
        // Unique resolution: ambiguous -> Err, absent -> Ok(None),
        // singleton -> its index.
        assert!(matches!(
            unique_component_index(&entity_id, &components, &sprite_tid),
            Err(CommandError::DuplicateComponent { .. })
        ));
        assert_eq!(
            unique_component_index(
                &entity_id,
                &components,
                &ComponentTypeId::new("editor.Locked")
            )
            .unwrap(),
            None
        );
        assert_eq!(
            unique_component_index(
                &entity_id,
                &components,
                &ComponentTypeId::new("editor.Visible")
            )
            .unwrap(),
            Some(0)
        );
    }

    /// TASK-507: the forward/inverse classification is explicit and
    /// total over the restore variants, batch nesting included, and
    /// ordinary public orders (the exact TASK-491 legacy shapes) stay
    /// admissible.
    #[test]
    fn task507_history_internal_classification_and_public_admissibility() {
        let entity = crate::document::Entity {
            id: StableId::new("ent_mid"),
            local_id: crate::ids::LocalId::new("mid-local"),
            name: "Mid".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        };
        let restore_entity = Command::RestoreEntity {
            entity: Box::new(entity),
            index: 0,
            reparented_children: vec![],
        };
        let restore_component = Command::RestoreComponent {
            entity_id: StableId::new("ent_01"),
            type_id: ComponentTypeId::new("editor.Sprite2D"),
            values: serde_json::json!({"asset": "a.png"}),
            index: 0,
        };
        let remove_at = Command::RemoveComponentAt {
            entity_id: StableId::new("ent_01"),
            index: 0,
        };
        for (cmd, kind) in [
            (&restore_entity, "RestoreEntity"),
            (&restore_component, "RestoreComponent"),
            (&remove_at, "RemoveComponentAt"),
        ] {
            assert_eq!(cmd.history_internal_kind(), Some(kind));
            assert!(cmd.is_history_internal());
            assert!(
                matches!(
                    cmd.ensure_admissible_as_public(),
                    Err(CommandError::HistoryInternalCommand { kind: k }) if k == kind
                ),
                "direct {kind} must reject typed"
            );
            // Serde compatibility is untouched: a persisted history
            // entry carrying the variant still parses (the internal
            // lane replays it); only public intake rejects it.
            let wire = serde_json::to_string(cmd).unwrap();
            let parsed: Command = serde_json::from_str(&wire).unwrap();
            assert_eq!(&parsed, cmd);
            assert!(parsed.ensure_admissible_as_public().is_err());
        }

        // Grouping cannot launder a restore: the cause names the
        // batch child index, recursively for nested batches.
        let grouped = Command::Batch {
            label: "g".to_string(),
            commands: vec![
                Command::CreateEntity {
                    id: StableId::new("ent_ok"),
                    name: "Ok".to_string(),
                    components: vec![],
                },
                Command::Batch {
                    label: "inner".to_string(),
                    commands: vec![Command::DeleteEntity {
                        id: StableId::new("ent_ok"),
                    }],
                },
                restore_component.clone(),
            ],
        };
        assert_eq!(grouped.history_internal_kind(), Some("RestoreComponent"));
        match grouped.ensure_admissible_as_public() {
            Err(CommandError::BatchFailed { index, source }) => {
                assert_eq!(index, 2);
                assert!(matches!(
                    *source,
                    CommandError::HistoryInternalCommand {
                        kind: "RestoreComponent"
                    }
                ));
            }
            other => panic!("expected BatchFailed at 2, got {other:?}"),
        }
        let nested = Command::Batch {
            label: "outer".to_string(),
            commands: vec![Command::Batch {
                label: "inner".to_string(),
                commands: vec![restore_component],
            }],
        };
        match nested.ensure_admissible_as_public() {
            Err(CommandError::BatchFailed { index: 0, source }) => match *source {
                CommandError::BatchFailed {
                    index: 0,
                    source: inner,
                } => assert!(matches!(
                    *inner,
                    CommandError::HistoryInternalCommand {
                        kind: "RestoreComponent"
                    }
                )),
                other => panic!("expected inner BatchFailed, got {other:?}"),
            },
            other => panic!("expected outer BatchFailed, got {other:?}"),
        }

        // Ordinary public orders stay admissible, batches included.
        for wire in [
            r#"{"type":"CreateEntity","id":"e1","name":"N","components":[]}"#,
            r#"{"type":"DeleteEntity","id":"e1"}"#,
            r#"{"type":"AddComponent","entity_id":"e1","type_id":"editor.Visible","values":{"visible":true}}"#,
            r#"{"type":"RemoveComponent","entity_id":"e1","type_id":"editor.Visible"}"#,
            r#"{"type":"Batch","label":"b","commands":[{"type":"RenameEntity","entity_id":"e1","new_name":"X"}]}"#,
        ] {
            let cmd: Command = serde_json::from_str(wire).unwrap();
            assert_eq!(cmd.history_internal_kind(), None, "{wire}");
            assert!(!cmd.is_history_internal(), "{wire}");
            assert!(cmd.ensure_admissible_as_public().is_ok(), "{wire}");
        }
    }
}
