//! Reimport pipeline for external source files (ADR-0041).
//!
//! Implements the 7-step reimport flow:
//! 1. Read source bytes from OPFS
//! 2. Compute `sha256(source_bytes)` fingerprint
//! 3. Load existing sidecar `.meta.json` provenance
//! 4. Re-parse via the registered importer
//! 5. Compute `ProvenanceDiff`
//! 6. Apply ownership-aware merge strategy
//! 7. Submit `ChangeSet<AssetCommand>` to the ChangeWorkbench
//!
//! ## Fingerprint behavior
//!
//! If the new fingerprint equals the sidecar's stored fingerprint,
//! `reimport` returns `Ok(NoOp)` and skips parsing entirely.
//!
//! ## Conflict routing
//!
//! - `modified_editor` or `ownership_conflicts` → queued for human review
//! - no conflicts → also queued for human review
//!
//! `reimport` never applies or persists anything itself: it parses the new
//! source bytes, builds the importer's *real* asset-command ops (the same
//! `build_change_set` the import route runs), and queues them as a pending
//! `ChangeSet`. There is no auto-applied status — a reimport only takes
//! effect when the queued ChangeSet is approved and dispatched, at which
//! point the caller commits the stashed sidecar (see
//! [`commit_pending_sidecar`]). Until that real commit, the stored sidecar
//! keeps describing the last applied import, so a conflicting reimport
//! leaves prior editing untouched.

use editor_model::PendingChangeSet;
use editor_model::external_source::{
    ConflictPolicy, ExternalSource, ExternalSourceKind, ProvenanceDiff,
};
use editor_model::importer::{ImporterError, ImporterInput};
use editor_model::ports::{ImporterRegistryPort, ProjectStore};
use editor_model::time::Timestamp;
use std::sync::{Arc, Mutex};

/// Result of a reimport operation.
#[derive(Debug, Clone)]
pub enum ReimportResult {
    /// The source fingerprint is unchanged — no reimport needed.
    NoOp,
    /// The source changed; its real ops were queued for human review.
    ///
    /// Nothing has been applied or persisted yet: the queued ChangeSet
    /// carries the importer's actual operations, and the new sidecar is
    /// stashed in the pending-sidecars map until approval commits it.
    QueuedForReview {
        /// ID of the queued ChangeSet.
        change_set_id: String,
        /// The computed provenance diff.
        diff: ProvenanceDiff,
    },
}

/// A reimport sidecar awaiting the real commit of its queued ChangeSet.
///
/// `reimport` computes the new `ExternalSource` (new fingerprint, mappings)
/// but must not overwrite the stored sidecar before the queued ops are
/// actually approved and dispatched. The caller keeps one of these per
/// queued reimport ChangeSet (keyed by change-set ID) and persists it via
/// [`commit_pending_sidecar`] only when the approval fully applies.
#[derive(Debug, Clone)]
pub struct PendingReimportSidecar {
    /// Resource ref whose `.meta.json` sidecar this replaces on commit.
    pub resource_ref: String,
    /// The new provenance record parsed from the changed source bytes.
    pub sidecar: ExternalSource,
}

/// Computes the SHA-256 fingerprint of the given bytes.
///
/// Returns a lowercase hex string.
pub fn compute_fingerprint(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let result = hasher.finalize();
    hex::encode(result)
}

/// Load an existing `ExternalSource` from a sidecar `.meta.json` file.
///
/// Returns `None` if the sidecar does not exist.
pub fn load_sidecar(
    store: &dyn ProjectStore,
    resource_ref: &str,
) -> Result<Option<ExternalSource>, ReimportError> {
    let sidecar_path = format!("{}.meta.json", resource_ref);
    match store.read(&sidecar_path) {
        Ok(bytes) => {
            let text = String::from_utf8(bytes)
                .map_err(|e| ReimportError::Store(format!("UTF-8 error reading sidecar: {}", e)))?;
            let external_source: ExternalSource = serde_json::from_str(&text).map_err(|e| {
                ReimportError::ParseSidecar(format!("Failed to parse sidecar JSON: {}", e))
            })?;
            Ok(Some(external_source))
        }
        Err(editor_model::ports::StoreError::NotFound(_)) => Ok(None),
        Err(e) => Err(ReimportError::Store(format!(
            "Failed to read sidecar: {}",
            e
        ))),
    }
}

/// Save an `ExternalSource` to its sidecar `.meta.json` file.
pub fn save_sidecar(
    store: &dyn ProjectStore,
    resource_ref: &str,
    external_source: &ExternalSource,
) -> Result<(), ReimportError> {
    let sidecar_path = format!("{}.meta.json", resource_ref);
    let text = serde_json::to_string_pretty(external_source)
        .map_err(|e| ReimportError::Store(format!("Failed to serialize sidecar: {}", e)))?;
    store
        .write(&sidecar_path, text.as_bytes(), true)
        .map_err(|e| ReimportError::Store(format!("Failed to write sidecar: {}", e)))?;
    Ok(())
}

/// Compute a `ProvenanceDiff` between the old and new `ExternalSource`.
///
/// The diff compares `mappings` lists by `source_object_id`.
pub fn compute_provenance_diff(old: &ExternalSource, new: &ExternalSource) -> ProvenanceDiff {
    let old_by_source: std::collections::HashMap<_, _> = old
        .mappings
        .iter()
        .map(|m| (m.source_object_id.clone(), m))
        .collect();
    let new_by_source: std::collections::HashMap<_, _> = new
        .mappings
        .iter()
        .map(|m| (m.source_object_id.clone(), m))
        .collect();

    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut modified_source = Vec::new();
    let mut modified_editor = Vec::new();
    let mut ownership_conflicts = Vec::new();

    // Added: in new but not in old
    for (id, mapping) in &new_by_source {
        if !old_by_source.contains_key(id) {
            added.push((*mapping).clone());
        }
    }

    // Removed: in old but not in new
    for (id, mapping) in &old_by_source {
        if !new_by_source.contains_key(id) {
            removed.push((*mapping).clone());
        }
    }

    // Modified: in both — check for source vs editor changes
    for (id, old_mapping) in &old_by_source {
        if let Some(new_mapping) = new_by_source.get(id) {
            // If the target_resource_ref changed, that's a source modification
            if old_mapping.target_resource_ref != new_mapping.target_resource_ref {
                modified_source.push((*new_mapping).clone());
            } else if old_mapping.ownership != new_mapping.ownership {
                // Ownership changed
                match (&old_mapping.ownership, &new_mapping.ownership) {
                    // Source-owned changed to editor-owned → editor wins, conflict
                    (
                        editor_model::external_source::OwnershipRule::SourceOwned,
                        editor_model::external_source::OwnershipRule::EditorOwned,
                    ) => {
                        ownership_conflicts.push((*new_mapping).clone());
                    }
                    // Editor-owned changed to source-owned → conflict
                    (
                        editor_model::external_source::OwnershipRule::EditorOwned,
                        editor_model::external_source::OwnershipRule::SourceOwned,
                    ) => {
                        ownership_conflicts.push((*new_mapping).clone());
                    }
                    // Editor-owned changed to something else
                    (editor_model::external_source::OwnershipRule::EditorOwned, _) => {
                        modified_editor.push((*new_mapping).clone());
                    }
                    // Something changed but not editor-owned
                    _ => {
                        modified_source.push((*new_mapping).clone());
                    }
                }
            }
            // Note: a true "modified_editor" would require comparing the actual field values,
            // which would need the scene snapshot. For the ProvenanceDiff at the mapping level,
            // we track whether the editor explicitly changed ownership via the ownership field.
            // Full field-level diff is done by the ChangeSet builder.
        }
    }

    ProvenanceDiff {
        added,
        removed,
        modified_source,
        modified_editor,
        ownership_conflicts,
    }
}

/// Errors that can occur during reimport.
#[derive(Debug, thiserror::Error)]
pub enum ReimportError {
    /// The source file could not be read.
    #[error("store error: {0}")]
    Store(String),
    /// The sidecar JSON could not be parsed.
    #[error("parse error: {0}")]
    ParseSidecar(String),
    /// No importer is registered for this kind.
    #[error("no importer for kind: {0}")]
    NoImporter(String),
    /// The importer returned an error.
    #[error("importer error: {0}")]
    Importer(#[from] ImporterError),
    /// The source URI has no associated sidecar.
    #[error("no sidecar found for source: {0}")]
    NoSidecar(String),
    /// No mapping was found for the given source URI.
    #[error("no mapping found for source URI: {0}")]
    NoMapping(String),
    /// The recorded importer cannot honestly reimport this source (no real
    /// implementation attached, or it produced no resources for it).
    /// Rejected explicitly instead of queueing an empty ChangeSet.
    #[error("unsupported: {0}")]
    Unsupported(String),
}

/// Persist a stashed reimport sidecar — the real-commit half of a queued
/// reimport. Callers invoke this only after the queued ChangeSet's ops have
/// been fully approved and dispatched; never at queue time.
pub fn commit_pending_sidecar(
    store: &dyn ProjectStore,
    pending: &PendingReimportSidecar,
) -> Result<(), ReimportError> {
    save_sidecar(store, &pending.resource_ref, &pending.sidecar)
}

/// The main reimport function.
///
/// Reads `source_uri` from the store, computes the fingerprint, and either:
/// - Returns `Ok(ReimportResult::NoOp)` if the fingerprint is unchanged
/// - Parses the new bytes with the importer recorded in the sidecar, builds
///   that importer's real ops, and queues them for human review
///   (`ReimportResult::QueuedForReview`) — with or without conflicts.
///
/// Nothing is applied or persisted here: the stored sidecar is left intact
/// and the new one is stashed in `pending_sidecars` (keyed by change-set ID)
/// for [`commit_pending_sidecar`] once the queued ops are really approved.
/// If the recorded importer has no real implementation attached, or yields
/// no resources/ops for the new bytes, the reimport is rejected explicitly
/// (`ReimportError::Unsupported` / `Importer`) and nothing is queued.
///
/// The `pending_change_sets` map is the same `BTreeMap<String, PendingChangeSet>` that
/// lives inside `EditorSession` behind `PendingChangeSetsSessionPort::pending_change_sets_mut`
/// (TASK-401).
pub fn reimport(
    source_uri: &str,
    store: &dyn ProjectStore,
    importer_registry: &Arc<Mutex<dyn ImporterRegistryPort>>,
    pending_change_sets: &mut std::collections::BTreeMap<String, PendingChangeSet>,
    pending_sidecars: &mut std::collections::BTreeMap<String, PendingReimportSidecar>,
    now_fn: impl Fn() -> Timestamp,
) -> Result<ReimportResult, ReimportError> {
    // Step 1: Read source bytes from OPFS
    let source_bytes = store
        .read(source_uri)
        .map_err(|e| ReimportError::Store(format!("Failed to read source file: {}", e)))?;

    // Step 2: Compute fingerprint
    let new_fingerprint = compute_fingerprint(&source_bytes);

    // Find the resource ref from the sidecar (we need to know which resource this maps to)
    // We look for any sidecar that references this source_uri
    let (resource_ref, old_sidecar) = find_sidecar_by_source_uri(store, source_uri)
        .ok_or_else(|| ReimportError::NoSidecar(source_uri.to_string()))?;

    // Step 2b: Check if fingerprint is unchanged — skip if so
    if old_sidecar.fingerprint == new_fingerprint {
        return Ok(ReimportResult::NoOp);
    }

    // Step 4: Re-parse via the importer recorded in the sidecar. The Arc is
    // cloned out of the registry lock (same pattern as the WASM import
    // route): parsing and building run without holding the lock, and the
    // *recorded* importer — not whatever happens to handle the kind first —
    // must produce the ops, or the reimport is Unsupported.
    let importer = {
        let reg_guard = importer_registry
            .lock()
            .map_err(|e| ReimportError::Store(format!("Importer registry lock poisoned: {}", e)))?;
        reg_guard.get(&old_sidecar.importer_id).ok_or_else(|| {
            ReimportError::Unsupported(format!(
                "importer '{}' (recorded for '{}', kind {:?}) has no real implementation attached",
                old_sidecar.importer_id, source_uri, old_sidecar.kind
            ))
        })?
    };

    let parse_output = importer
        .parse(ImporterInput {
            bytes: &source_bytes,
            source_uri,
            fingerprint_hint: Some(new_fingerprint.clone()),
        })
        .map_err(|e| {
            if e.is_unsupported_kind() || e.is_unsupported_version() {
                ReimportError::Unsupported(format!(
                    "importer '{}' for '{}': {}",
                    old_sidecar.importer_id, source_uri, e
                ))
            } else {
                ReimportError::Importer(e)
            }
        })?;
    if parse_output.is_empty() {
        return Err(ReimportError::Unsupported(format!(
            "importer '{}' (kind {:?}) produced no resources for '{}'",
            old_sidecar.importer_id, old_sidecar.kind, source_uri
        )));
    }

    // Step 4b: Build the importer's real ops from the new parse output —
    // the same fail-closed builder the import route uses. An importer that
    // yields no ops rejects the reimport instead of queueing an empty
    // ChangeSet; nothing is queued and the sidecar stays intact.
    let ops = crate::importer_registry::build_ops_from_parse_output(
        &*importer,
        parse_output.clone(),
        source_uri,
    )
    .map_err(|e| {
        if e.is_unsupported_kind() || e.is_unsupported_version() {
            ReimportError::Unsupported(format!(
                "importer '{}' for '{}': {}",
                old_sidecar.importer_id, source_uri, e
            ))
        } else {
            ReimportError::Importer(e)
        }
    })?;

    // Step 5: Build new ExternalSource from parse output
    let new_sidecar = build_new_sidecar(
        &old_sidecar.kind,
        source_uri,
        &new_fingerprint,
        &old_sidecar.importer_id,
        old_sidecar.importer_version,
        &now_fn,
        &parse_output,
        old_sidecar.conflict_policy,
    );

    // Step 6: Compute ProvenanceDiff
    let diff = compute_provenance_diff(&old_sidecar, &new_sidecar);

    // Step 7: Build ChangeSet and route to ChangeWorkbench
    let change_set_id = format!("importer:{}", uuid::Uuid::new_v4());

    // Determine conflict state
    let modified_editor_empty = diff.modified_editor.is_empty();
    let ownership_conflicts_empty = diff.ownership_conflicts.is_empty();

    // Determine approval policy using ConflictPolicy from sidecar (default: AutoApply)
    let policy = old_sidecar.conflict_policy.unwrap_or_default();
    let requires_review = policy.requires_review(modified_editor_empty, ownership_conflicts_empty);

    // SkipOnConflict: if any conflict and policy says skip, return NoOp
    if matches!(policy, ConflictPolicy::SkipOnConflict) && requires_review {
        return Ok(ReimportResult::NoOp);
    }

    let change_set = build_change_set_from_diff(
        &change_set_id,
        &diff,
        ops,
        &old_sidecar.importer_id,
        source_uri,
        now_fn,
    );

    // Queue for review — always. `reimport` has no kernel to dispatch to and
    // persists nothing itself, so there is no honest auto-apply outcome: the
    // real ops wait in the ChangeWorkbench, and the new sidecar is stashed
    // (not written) until approval commits it. Prior assets and the stored
    // sidecar stay untouched, conflicts or not.
    pending_change_sets.insert(change_set_id.clone(), change_set);
    pending_sidecars.insert(
        change_set_id.clone(),
        PendingReimportSidecar {
            resource_ref,
            sidecar: new_sidecar,
        },
    );
    Ok(ReimportResult::QueuedForReview {
        change_set_id,
        diff,
    })
}

/// Find a sidecar that references the given source_uri.
///
/// Searches all `.meta.json` files in the project store and returns the first one
/// whose `source_uri` matches.
fn find_sidecar_by_source_uri(
    store: &dyn ProjectStore,
    source_uri: &str,
) -> Option<(String, ExternalSource)> {
    let entries = store.list("").ok()?;
    for entry in entries {
        if !entry.path.ends_with(".meta.json") {
            continue;
        }
        let resource_ref = entry.path.trim_end_matches(".meta.json");
        if let Ok(bytes) = store.read(&entry.path) {
            if let Ok(text) = String::from_utf8(bytes) {
                if let Ok(es) = serde_json::from_str::<ExternalSource>(&text) {
                    if es.source_uri == source_uri {
                        return Some((resource_ref.to_string(), es));
                    }
                }
            }
        }
    }
    None
}

/// Build a new `ExternalSource` from a parse output.
fn build_new_sidecar(
    kind: &ExternalSourceKind,
    source_uri: &str,
    fingerprint: &str,
    importer_id: &str,
    importer_version: editor_model::importer::ImporterVersion,
    now_fn: &dyn Fn() -> Timestamp,
    parse_output: &editor_model::importer::ParseOutput,
    conflict_policy: Option<editor_model::external_source::ConflictPolicy>,
) -> ExternalSource {
    ExternalSource {
        kind: kind.clone(),
        source_uri: source_uri.to_string(),
        fingerprint: fingerprint.to_string(),
        importer_id: importer_id.to_string(),
        importer_version,
        last_import_time: now_fn(),
        mappings: parse_output.mappings.clone(),
        ownership_rules: parse_output.ownership_rules.clone(),
        schema_version: 1,
        conflict_policy,
    }
}

/// Build a `PendingChangeSet` from a `ProvenanceDiff`.
///
/// `now_fn` is the wall-clock injection point — the caller must thread a
/// production clock (e.g. `editor_bevy::time::JsSysClock`) from outside this
/// crate, because `editor-application` is wasm-allowed but `editor-model` is
/// pure (archcheck B8 / ADR-0030). Tests can pass `|| Timestamp(0)`.
fn build_change_set_from_diff(
    change_set_id: &str,
    diff: &ProvenanceDiff,
    ops: Vec<serde_json::Value>,
    importer_id: &str,
    source_uri: &str,
    now_fn: impl Fn() -> Timestamp,
) -> PendingChangeSet {
    use editor_model::PendingChangeSet;

    // Build ops from the diff
    // For now, we represent each diff bucket as an op annotation in the rationale
    let mut rationale_parts = Vec::new();
    if !diff.added.is_empty() {
        rationale_parts.push(format!("+{} added", diff.added.len()));
    }
    if !diff.removed.is_empty() {
        rationale_parts.push(format!("-{} removed", diff.removed.len()));
    }
    if !diff.modified_source.is_empty() {
        rationale_parts.push(format!("~{} source-modified", diff.modified_source.len()));
    }
    if !diff.modified_editor.is_empty() {
        rationale_parts.push(format!(
            "!{} editor-modified (CONFLICT)",
            diff.modified_editor.len()
        ));
    }
    if !diff.ownership_conflicts.is_empty() {
        rationale_parts.push(format!(
            "⚠ {} ownership-conflicts",
            diff.ownership_conflicts.len()
        ));
    }

    let rationale = if rationale_parts.is_empty() {
        format!("Reimport from {}", source_uri)
    } else {
        format!(
            "Reimport from {} [{}]",
            source_uri,
            rationale_parts.join(", ")
        )
    };

    let _has_conflicts = !diff.modified_editor.is_empty() || !diff.ownership_conflicts.is_empty();

    PendingChangeSet {
        id: change_set_id.to_string(),
        origin: editor_model::transaction::ChangeOrigin::Importer,
        actor: editor_model::Principal::parse_or_unknown(&format!("importer:{}", importer_id)),
        rationale,
        ops, // the importer's real ops for the new source bytes (fail-closed upstream)
        submitted_at_ms: now_fn().into_u64(),
        base_revision: None,
        selection: None,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-815 (Studio B05): asset identity — usage tracing, rename/move,
// guarded deletion, checked reimport commit + undo, guarded repack.
//
// Identity model (the distinction the ACs hinge on):
// - **persistent ID**: the catalog `asset_id` (and atlas `StableId`);
//   references stored by identity survive rename/move/reimport;
// - **logical path**: mutable label, resolved to the ID through the
//   catalog; path-stored references (e.g. `editor.TextureRef.path`)
//   are rewritten to the new path in the same operation;
// - **managed source**: the store file at the sidecar `source_uri`;
//   it is the provenance origin, never renamed by a resource rename;
// - **derivatives**: recomputed only when their input fingerprint
//   changed ([`stale_derivative_ids`]); unchanged mappings stay valid;
// - **temporary handle**: a Bevy `Handle` is runtime-only and never
//   persisted here — nothing in this module mints or stores one.
//
// Every operation is fail-closed and names the affected resource:
// prevalidation runs before any mutation, planning (`plan_*`, find)
// never writes, and a refused commit leaves the last valid sidecar
// byte-identical (AC2/AC3). GUI wiring in the native window is out
// of this reserve: these are the dispatch-level operations the
// window surfaces call (UI-S12/INT-B05 live-gesture leg: NOT_RUN).
// ─────────────────────────────────────────────────────────────────────────────

/// One traced use of an asset: where a document references it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetUse {
    /// Scene that contains the use (`SceneDocument::scene_id`).
    pub scene_id: String,
    /// Entity (or scene instance) carrying the reference.
    pub entity_id: String,
    /// Entity display name, when the carrier is an entity.
    pub entity_name: String,
    /// Component type carrying the reference (or `editor.SceneInstance`).
    pub component_type_id: String,
    /// JSON field path inside the component values.
    pub field_path: String,
    /// Exact string that matched (asset ID or logical path).
    pub matched_value: String,
}

/// Failures of the B05 asset-identity operations. Every variant names
/// the affected resource so surfaces can show it (AC3).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssetIdentityError {
    /// No catalog entry carries this persistent ID.
    #[error("unknown asset id '{asset_id}': no catalog entry names the affected resource")]
    UnknownAsset {
        /// Persistent ID that was not found.
        asset_id: String,
    },
    /// The target logical path already belongs to another entry.
    #[error("logical path '{path}' is already taken by asset '{owner_asset_id}'")]
    PathTaken {
        /// Colliding logical path.
        path: String,
        /// Persistent ID that owns the path.
        owner_asset_id: String,
    },
    /// Invalid logical path supplied to a rename.
    #[error("invalid logical path for asset '{asset_id}': {reason}")]
    InvalidPath {
        /// Persistent ID being renamed.
        asset_id: String,
        /// Why the path is invalid.
        reason: String,
    },
    /// Store failure while moving/committing the affected resource.
    #[error("store error for resource '{resource_ref}': {reason}")]
    Store {
        /// Resource whose store operation failed.
        resource_ref: String,
        /// Underlying store reason.
        reason: String,
    },
    /// The stored sidecar revision moved under a checked commit:
    /// concurrent revision — nothing was published (AC3).
    #[error(
        "concurrent revision for resource '{resource_ref}': expected fingerprint {expected:?}, actual {actual:?}; last valid version kept"
    )]
    ConcurrentRevision {
        /// Resource whose commit was refused.
        resource_ref: String,
        /// Fingerprint the caller expected to still be stored.
        expected: Option<String>,
        /// Fingerprint actually stored now.
        actual: Option<String>,
    },
    /// Deletion refused because uses remain; enumerated in `uses`.
    #[error(
        "asset '{asset_id}' ({logical_path}) still has {count} use(s); deletion refused, nothing removed"
    )]
    UsesRemain {
        /// Persistent ID targeted for deletion.
        asset_id: String,
        /// Its logical path (the affected resource).
        logical_path: String,
        /// How many uses block the deletion.
        count: usize,
        /// The enumerated uses that would break.
        uses: Vec<AssetUse>,
    },
    /// Guarded repack stopped: two correspondences are ambiguous.
    #[error(
        "ambiguous repack correspondence for content '{content_hash}': old {old_ids:?} vs new {new_ids:?}; operation stopped, previous plan kept"
    )]
    AmbiguousCorrespondence {
        /// Content hash that matched more than one source per side.
        content_hash: String,
        /// Old source IDs competing for the match.
        old_ids: Vec<String>,
        /// New source IDs competing for the match.
        new_ids: Vec<String>,
    },
    /// Duplicate source ID in a repack input.
    #[error("duplicate atlas source id '{0}' in repack input")]
    DuplicateSourceId(String),
    /// Atlas repack/validation failure; previous plan kept.
    #[error("atlas repack failed for resource '{resource_ref}': {reason}")]
    Atlas {
        /// Atlas resource reference (studio key).
        resource_ref: String,
        /// Underlying atlas reason.
        reason: String,
    },
    /// A use references a path no catalog entry owns (UI-S12
    /// negative): regeneration refuses before writing anything.
    #[error(
        "dangling reference from entity '{entity_id}': '{asset_path}' is not in the catalog; nothing regenerated"
    )]
    DanglingReference {
        /// Entity carrying the dangling reference.
        entity_id: String,
        /// Referenced path missing from the catalog.
        asset_path: String,
    },
    /// The pending sidecar targets a different resource than the
    /// one the use opened: refused before writing anything.
    #[error(
        "pending sidecar targets '{pending_ref}' but the use opened '{opened_path}'; nothing regenerated"
    )]
    ResourceMismatch {
        /// Resource the use opened.
        opened_path: String,
        /// Resource the pending sidecar targets.
        pending_ref: String,
    },
}

/// Where a use search is anchored: one document/entity/component
/// (or extension-data) location plus the needle being traced.
struct UseSearchContext<'a> {
    needle: &'a str,
    scene_id: &'a str,
    entity_id: &'a str,
    entity_name: &'a str,
    component_type_id: &'a str,
}

fn collect_uses_in_value(
    value: &serde_json::Value,
    ctx: &UseSearchContext<'_>,
    field_path: &str,
    out: &mut Vec<AssetUse>,
) {
    match value {
        serde_json::Value::String(s) if s == ctx.needle => out.push(AssetUse {
            scene_id: ctx.scene_id.to_string(),
            entity_id: ctx.entity_id.to_string(),
            entity_name: ctx.entity_name.to_string(),
            component_type_id: ctx.component_type_id.to_string(),
            field_path: field_path.to_string(),
            matched_value: s.clone(),
        }),
        serde_json::Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                let path = format!("{field_path}[{i}]");
                collect_uses_in_value(item, ctx, &path, out);
            }
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                let path = if field_path.is_empty() {
                    key.clone()
                } else {
                    format!("{field_path}.{key}")
                };
                collect_uses_in_value(item, ctx, &path, out);
            }
        }
        _ => {}
    }
}

/// Trace every use of `needle` (a persistent asset ID or a logical
/// path) across `documents`: component values, placed scene
/// instances (`asset_ref`) and document extension data (which is
/// where atlas-studio provenance references live). Pure read:
/// planning a rename/deletion with this never writes anything.
pub fn find_asset_uses(documents: &[editor_model::SceneDocument], needle: &str) -> Vec<AssetUse> {
    let mut out = Vec::new();
    for doc in documents {
        for entity in &doc.entities {
            for component in &entity.components {
                let ctx = UseSearchContext {
                    needle,
                    scene_id: &doc.scene_id,
                    entity_id: entity.id.as_str(),
                    entity_name: &entity.name,
                    component_type_id: &component.type_id.0,
                };
                collect_uses_in_value(&component.values, &ctx, "", &mut out);
            }
        }
        for instance in doc.instances.values() {
            if instance.asset_ref.as_str() == needle {
                out.push(AssetUse {
                    scene_id: doc.scene_id.clone(),
                    entity_id: instance.instance_id.as_str().to_string(),
                    entity_name: String::new(),
                    component_type_id: "editor.SceneInstance".to_string(),
                    field_path: "asset_ref".to_string(),
                    matched_value: needle.to_string(),
                });
            }
        }
        for (key, value) in &doc.extension_data {
            let ctx = UseSearchContext {
                needle,
                scene_id: &doc.scene_id,
                entity_id: "",
                entity_name: "",
                component_type_id: "extension_data",
            };
            collect_uses_in_value(value, &ctx, key, &mut out);
        }
    }
    out
}

/// Old/new paths plus the document/entity/component location a
/// path rewrite is anchored at (reported in each rewritten use).
struct PathRewriteContext<'a> {
    old_path: &'a str,
    new_path: &'a str,
    scene_id: &'a str,
    entity_id: &'a str,
    entity_name: &'a str,
    component_type_id: &'a str,
}

fn rewrite_path_in_value(
    value: &mut serde_json::Value,
    ctx: &PathRewriteContext<'_>,
    field_path: &str,
    out: &mut Vec<AssetUse>,
) {
    match value {
        serde_json::Value::String(s) if s == ctx.old_path => {
            *s = ctx.new_path.to_string();
            out.push(AssetUse {
                scene_id: ctx.scene_id.to_string(),
                entity_id: ctx.entity_id.to_string(),
                entity_name: ctx.entity_name.to_string(),
                component_type_id: ctx.component_type_id.to_string(),
                field_path: field_path.to_string(),
                matched_value: ctx.old_path.to_string(),
            });
        }
        serde_json::Value::Array(items) => {
            for (i, item) in items.iter_mut().enumerate() {
                let path = format!("{field_path}[{i}]");
                rewrite_path_in_value(item, ctx, &path, out);
            }
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                let path = if field_path.is_empty() {
                    key.clone()
                } else {
                    format!("{field_path}.{key}")
                };
                rewrite_path_in_value(item, ctx, &path, out);
            }
        }
        _ => {}
    }
}

/// Rewrite path-stored references from `old_path` to `new_path` in
/// `documents`, returning the rewritten uses. Identity-stored
/// references (catalog IDs, instance `asset_ref`s) are untouched:
/// they keep resolving because the catalog ID does not change.
pub fn rewrite_path_references(
    documents: &mut [editor_model::SceneDocument],
    old_path: &str,
    new_path: &str,
) -> Vec<AssetUse> {
    let mut out = Vec::new();
    for doc in documents.iter_mut() {
        let scene_id = doc.scene_id.clone();
        for entity in &mut doc.entities {
            let entity_id = entity.id.as_str().to_string();
            let entity_name = entity.name.clone();
            for component in &mut entity.components {
                let type_id = component.type_id.0.clone();
                let ctx = PathRewriteContext {
                    old_path,
                    new_path,
                    scene_id: &scene_id,
                    entity_id: &entity_id,
                    entity_name: &entity_name,
                    component_type_id: &type_id,
                };
                rewrite_path_in_value(&mut component.values, &ctx, "", &mut out);
            }
        }
        for (key, value) in doc.extension_data.iter_mut() {
            let ctx = PathRewriteContext {
                old_path,
                new_path,
                scene_id: &scene_id,
                entity_id: "",
                entity_name: "",
                component_type_id: "extension_data",
            };
            rewrite_path_in_value(value, &ctx, key, &mut out);
        }
    }
    out
}

/// Derivative source-object IDs whose inputs changed between two
/// provenance records: added, removed, source-modified, editor-
/// modified and ownership-conflicted mappings. Unchanged mappings
/// are absent — their derivatives are not invalidated (AC1/AC4).
pub fn stale_derivative_ids(old: &ExternalSource, new: &ExternalSource) -> Vec<String> {
    let diff = compute_provenance_diff(old, new);
    let mut stale: Vec<String> = Vec::new();
    for mapping in diff
        .added
        .iter()
        .chain(&diff.removed)
        .chain(&diff.modified_source)
        .chain(&diff.modified_editor)
        .chain(&diff.ownership_conflicts)
    {
        if !stale.contains(&mapping.source_object_id) {
            stale.push(mapping.source_object_id.clone());
        }
    }
    stale.sort();
    stale
}

/// Outcome of [`rename_managed_resource`]: identity preserved, only
/// the logical path (and path-stored references) moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameOutcome {
    /// Persistent catalog ID — unchanged by the rename.
    pub asset_id: String,
    /// Previous normalized logical path.
    pub old_logical_path: String,
    /// New normalized logical path.
    pub new_logical_path: String,
    /// Path-stored references rewritten to the new path.
    pub rewritten_uses: Vec<AssetUse>,
    /// Sidecar fingerprint, when the resource has a sidecar.
    pub fingerprint: Option<String>,
}

/// Rename/move the resource named by persistent `asset_id` to
/// `new_logical_path` (AC1): the catalog ID and version stay, the
/// sidecar moves to the new path with mapping targets updated (its
/// `source_uri` — the managed external source — is provenance and
/// is **not** renamed), and path-stored document references are
/// rewritten. All prevalidation (unknown ID, invalid/taken path,
/// sidecar parse) runs before any mutation; on failure the catalog,
/// documents and store are untouched.
///
/// Note: identity-stored references (scene instances by asset ID)
/// need no rewrite — they resolve through the unchanged ID.
pub fn rename_managed_resource(
    catalog: &mut editor_model::scene_asset_catalog::SceneAssetCatalog,
    documents: &mut [editor_model::SceneDocument],
    store: &dyn ProjectStore,
    asset_id: &str,
    new_logical_path: &str,
) -> Result<RenameOutcome, AssetIdentityError> {
    use editor_model::scene_asset_catalog::{normalize_logical_path, validate_logical_path};
    let entry = catalog
        .get(asset_id)
        .cloned()
        .ok_or_else(|| AssetIdentityError::UnknownAsset {
            asset_id: asset_id.to_string(),
        })?;
    validate_logical_path(new_logical_path).map_err(|e| AssetIdentityError::InvalidPath {
        asset_id: asset_id.to_string(),
        reason: e.to_string(),
    })?;
    let new_normalized = normalize_logical_path(new_logical_path);
    let old_path = entry.logical_path.clone();
    if new_normalized != old_path
        && let Some(owner) = catalog.resolve_path(&new_normalized)
    {
        return Err(AssetIdentityError::PathTaken {
            path: new_normalized.clone(),
            owner_asset_id: owner.to_string(),
        });
    }
    // Pre-read the sidecar (parse failures abort before mutation).
    let sidecar = load_sidecar(store, &old_path).map_err(|e| AssetIdentityError::Store {
        resource_ref: old_path.clone(),
        reason: e.to_string(),
    })?;
    let fingerprint = sidecar.as_ref().map(|s| s.fingerprint.clone());
    if new_normalized == old_path {
        return Ok(RenameOutcome {
            asset_id: asset_id.to_string(),
            old_logical_path: old_path,
            new_logical_path: new_normalized,
            rewritten_uses: Vec::new(),
            fingerprint,
        });
    }
    // Store first: move the sidecar, updating mapping targets to the
    // new resource path while keeping source_uri provenance intact.
    if let Some(mut sidecar) = sidecar {
        for mapping in &mut sidecar.mappings {
            if mapping.target_resource_ref == old_path {
                mapping.target_resource_ref = new_normalized.clone();
            }
        }
        save_sidecar(store, &new_normalized, &sidecar).map_err(|e| AssetIdentityError::Store {
            resource_ref: old_path.clone(),
            reason: e.to_string(),
        })?;
        store
            .delete(&format!("{old_path}.meta.json"))
            .map_err(|e| AssetIdentityError::Store {
                resource_ref: old_path.clone(),
                reason: e.to_string(),
            })?;
    }
    catalog
        .rename_logical_path(asset_id, &new_normalized)
        .map_err(|e| AssetIdentityError::Store {
            resource_ref: old_path.clone(),
            reason: e.to_string(),
        })?;
    let rewritten_uses = rewrite_path_references(documents, &old_path, &new_normalized);
    Ok(RenameOutcome {
        asset_id: asset_id.to_string(),
        old_logical_path: old_path,
        new_logical_path: new_normalized,
        rewritten_uses,
        fingerprint,
    })
}

/// Read-only deletion plan (AC2): every use of the asset (by ID and
/// by logical path) and therefore every break deletion would cause.
/// Building the plan writes nothing — cancelling is dropping it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetDeletionPlan {
    /// Persistent ID targeted for deletion.
    pub asset_id: String,
    /// Logical path of the affected resource.
    pub logical_path: String,
    /// Enumerated uses that deletion would break.
    pub uses: Vec<AssetUse>,
}

/// Enumerate uses/breaks before deleting `asset_id` (AC2). Pure:
/// catalog, documents and store are borrowed, never written, so
/// cancelling (dropping the plan) cannot change the disk.
pub fn plan_asset_deletion(
    catalog: &editor_model::scene_asset_catalog::SceneAssetCatalog,
    documents: &[editor_model::SceneDocument],
    asset_id: &str,
) -> Result<AssetDeletionPlan, AssetIdentityError> {
    let entry = catalog
        .get(asset_id)
        .ok_or_else(|| AssetIdentityError::UnknownAsset {
            asset_id: asset_id.to_string(),
        })?;
    let logical_path = entry.logical_path.clone();
    let mut uses = find_asset_uses(documents, asset_id);
    for use_ in find_asset_uses(documents, &logical_path) {
        if !uses.iter().any(|u| {
            u.scene_id == use_.scene_id
                && u.entity_id == use_.entity_id
                && u.component_type_id == use_.component_type_id
                && u.field_path == use_.field_path
        }) {
            uses.push(use_);
        }
    }
    Ok(AssetDeletionPlan {
        asset_id: asset_id.to_string(),
        logical_path,
        uses,
    })
}

/// Execute a confirmed deletion plan (AC2). Refuses while any use
/// remains — enumerating them in the error — and removes nothing;
/// with no uses it unregisters the catalog entry (the ID and path
/// stop resolving, so reopened documents report the break).
pub fn execute_asset_deletion(
    catalog: &mut editor_model::scene_asset_catalog::SceneAssetCatalog,
    plan: &AssetDeletionPlan,
) -> Result<editor_model::scene_asset_catalog::SceneAssetCatalogEntry, AssetIdentityError> {
    if !plan.uses.is_empty() {
        return Err(AssetIdentityError::UsesRemain {
            asset_id: plan.asset_id.clone(),
            logical_path: plan.logical_path.clone(),
            count: plan.uses.len(),
            uses: plan.uses.clone(),
        });
    }
    catalog
        .unregister(&plan.asset_id)
        .map_err(|_| AssetIdentityError::UnknownAsset {
            asset_id: plan.asset_id.clone(),
        })
}

/// Authoring space a use reference opens (UI-S12): both map to
/// the window's single Sprite/Atlas space; the distinction
/// selects the resource pane inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceSpace {
    /// A single sprite/texture source (`Sprite2D.asset`,
    /// `TextureRef.path`).
    Sprite,
    /// An atlas source (`AtlasRef`, an `atlas` field, a clip's
    /// atlas).
    Atlas,
}

/// What "open the source from a use" resolves to (UI-S12 domain
/// leg): the asset path/identity behind one entity's reference,
/// plus a position snapshot proving the use is untouched. Opening
/// is a pure read — switching view creates no persistent
/// dependency and writes nothing to the document.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenedSourceFromUse {
    /// Scene containing the use.
    pub scene_id: String,
    /// Entity carrying the reference.
    pub entity_id: String,
    /// Entity display name.
    pub entity_name: String,
    /// Asset path stored by the use (e.g. the atlas PNG).
    pub asset_path: String,
    /// Catalog ID the path resolves to, when registered.
    pub catalog_asset_id: Option<String>,
    /// `editor.Transform2D` translation snapshot, when present.
    pub position: Option<(f64, f64)>,
    /// Component carrying the winning reference
    /// (e.g. `editor.Sprite2D`).
    pub component_type_id: String,
    /// Field inside that component holding the reference
    /// (`asset`, `path`, …).
    pub field_path: String,
    /// Which authoring space the reference opens.
    pub space: SourceSpace,
    /// True when no catalog entry owns `asset_path`: the use
    /// dangles and must not be regenerated (UI-S12 negative).
    pub dangling: bool,
    /// Clip bound on the sprite (`editor.Sprite2D.clip`), when
    /// linked.
    pub clip_name: Option<String>,
    /// Atlas the bound clip reads (the example atlas), when
    /// linked.
    pub atlas_path: Option<String>,
    /// Catalog ID the atlas path resolves to, when registered.
    pub atlas_catalog_asset_id: Option<String>,
}

/// Open the source behind `entity_id`'s asset reference in its
/// scene (UI-S12): ranks every path-like reference by component
/// and field — `Sprite2D.asset` first, then atlas references,
/// then `TextureRef` — so a decoy path in an unrelated component
/// never wins by declaration order alone. When the sprite binds
/// a clip (`editor.Sprite2D.clip`), the clip's atlas follows it
/// (`atlas_path`): Stanley's reference leads to the example
/// atlas `movimiento.png`. The document is borrowed immutably;
/// returning is re-reading the same entity, byte-identical, and
/// opening never infers a persistent dependency.
pub fn open_source_from_use(
    document: &editor_model::SceneDocument,
    entity_id: &str,
    catalog: &editor_model::scene_asset_catalog::SceneAssetCatalog,
) -> Result<OpenedSourceFromUse, AssetIdentityError> {
    let entity = document
        .entities
        .iter()
        .find(|e| e.id.as_str() == entity_id)
        .ok_or_else(|| AssetIdentityError::UnknownAsset {
            asset_id: entity_id.to_string(),
        })?;
    fn entity_position(entity: &editor_model::Entity) -> Option<(f64, f64)> {
        let transform = entity
            .components
            .iter()
            .find(|c| c.type_id.0.as_str() == "editor.Transform2D")?;
        let t = transform.values.get("translation")?;
        let x = t.get("x").and_then(|v| v.as_f64());
        let y = t.get("y").and_then(|v| v.as_f64());
        match (x, y) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => None,
        }
    }
    fn gather_refs(value: &serde_json::Value, field_path: &str, out: &mut Vec<(String, String)>) {
        match value {
            serde_json::Value::String(s) => {
                out.push((field_path.to_string(), s.clone()));
            }
            serde_json::Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    gather_refs(item, &format!("{field_path}[{index}]"), out);
                }
            }
            serde_json::Value::Object(map) => {
                for (key, item) in map {
                    let path = if field_path.is_empty() {
                        key.clone()
                    } else {
                        format!("{field_path}.{key}")
                    };
                    gather_refs(item, &path, out);
                }
            }
            _ => {}
        }
    }
    let position = entity_position(entity);
    let mut clip_name: Option<String> = None;
    struct Candidate {
        rank: u8,
        order: usize,
        component_type_id: String,
        field_path: String,
        value: String,
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut order = 0usize;
    for component in &entity.components {
        let type_id = component.type_id.0.as_str();
        if type_id == "editor.Transform2D" {
            continue;
        }
        if type_id == "editor.Sprite2D" && clip_name.is_none() {
            let clip = component
                .values
                .get("clip")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty());
            if let Some(clip) = clip {
                clip_name = Some(clip.to_string());
            }
        }
        let mut refs: Vec<(String, String)> = Vec::new();
        gather_refs(&component.values, "", &mut refs);
        for (field_path, value) in refs {
            let path_like =
                value.contains('/') || value.ends_with(".png") || value.ends_with(".json");
            if !path_like {
                continue;
            }
            let rank = match (type_id, field_path.as_str()) {
                ("editor.Sprite2D", "asset") => 0,
                ("editor.AtlasRef", _) => 1,
                ("editor.TextureRef", "path" | "asset") => 2,
                ("editor.Sprite2D", _) => 3,
                ("editor.AnimationPlayer", _) => 4,
                ("editor.TextureRef", _) => 5,
                _ => 6,
            };
            candidates.push(Candidate {
                rank,
                order,
                component_type_id: type_id.to_string(),
                field_path,
                value,
            });
            order += 1;
        }
    }
    candidates.sort_by_key(|candidate| (candidate.rank, candidate.order));
    let winner = candidates
        .into_iter()
        .next()
        .ok_or_else(|| AssetIdentityError::UnknownAsset {
            asset_id: entity_id.to_string(),
        })?;
    let is_atlas = winner.component_type_id == "editor.AtlasRef" || winner.field_path == "atlas";
    let space = if is_atlas {
        SourceSpace::Atlas
    } else {
        SourceSpace::Sprite
    };
    let catalog_asset_id = catalog.resolve_path(&winner.value).map(str::to_string);
    let dangling = catalog_asset_id.is_none();
    let (atlas_path, atlas_catalog_asset_id) = match &clip_name {
        Some(name) => match document.animation_clip(name) {
            Some(clip) if !clip.atlas.is_empty() => {
                let resolved = catalog.resolve_path(&clip.atlas).map(str::to_string);
                (Some(clip.atlas), resolved)
            }
            _ => (None, None),
        },
        None => (None, None),
    };
    Ok(OpenedSourceFromUse {
        scene_id: document.scene_id.clone(),
        entity_id: entity.id.as_str().to_string(),
        entity_name: entity.name.clone(),
        asset_path: winner.value,
        catalog_asset_id,
        position,
        component_type_id: winner.component_type_id,
        field_path: winner.field_path,
        space,
        dangling,
        clip_name,
        atlas_path,
        atlas_catalog_asset_id,
    })
}

/// One traced use enriched for the return trip (UI-S12): where
/// the reference lives, the carrier's position snapshot and the
/// catalog identity the matched value resolves to.
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceUse {
    /// Scene that contains the use (`SceneDocument::scene_id`).
    pub scene_id: String,
    /// Entity (or scene instance) carrying the reference.
    pub entity_id: String,
    /// Entity display name, when the carrier is an entity.
    pub entity_name: String,
    /// Component type carrying the reference.
    pub component_type_id: String,
    /// JSON field path inside the component values.
    pub field_path: String,
    /// Exact string that matched (asset ID or logical path).
    pub matched_value: String,
    /// Carrier `editor.Transform2D` translation, when present.
    pub position: Option<(f64, f64)>,
    /// Catalog ID `matched_value` resolves to (as ID or as
    /// path), when registered; `None` marks a dangling use.
    pub catalog_asset_id: Option<String>,
}

/// Trace every use of `needle` (a persistent asset ID or a
/// logical path) across `documents`, enriched with position and
/// catalog identity and sorted by scene/entity/field (UI-S12
/// return leg: from the opened resource back to its uses). Pure
/// read — tracing writes nothing.
pub fn trace_resource_uses(
    documents: &[editor_model::SceneDocument],
    needle: &str,
    catalog: &editor_model::scene_asset_catalog::SceneAssetCatalog,
) -> Vec<ResourceUse> {
    fn position_of(
        documents: &[editor_model::SceneDocument],
        scene_id: &str,
        entity_id: &str,
    ) -> Option<(f64, f64)> {
        let document = documents.iter().find(|d| d.scene_id == scene_id)?;
        let entity = document
            .entities
            .iter()
            .find(|e| e.id.as_str() == entity_id)?;
        let transform = entity
            .components
            .iter()
            .find(|c| c.type_id.0.as_str() == "editor.Transform2D")?;
        let t = transform.values.get("translation")?;
        let x = t.get("x").and_then(|v| v.as_f64());
        let y = t.get("y").and_then(|v| v.as_f64());
        match (x, y) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => None,
        }
    }
    let mut out: Vec<ResourceUse> = find_asset_uses(documents, needle)
        .into_iter()
        .map(|use_| {
            let position = position_of(documents, &use_.scene_id, &use_.entity_id);
            let catalog_asset_id = catalog
                .get(&use_.matched_value)
                .map(|entry| entry.asset_id.clone())
                .or_else(|| {
                    catalog
                        .resolve_path(&use_.matched_value)
                        .map(str::to_string)
                });
            ResourceUse {
                scene_id: use_.scene_id,
                entity_id: use_.entity_id,
                entity_name: use_.entity_name,
                component_type_id: use_.component_type_id,
                field_path: use_.field_path,
                matched_value: use_.matched_value,
                position,
                catalog_asset_id,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        a.scene_id
            .cmp(&b.scene_id)
            .then_with(|| a.entity_id.cmp(&b.entity_id))
            .then_with(|| a.component_type_id.cmp(&b.component_type_id))
            .then_with(|| a.field_path.cmp(&b.field_path))
    });
    out
}

/// Outcome of regenerating the resource behind one use (UI-S12):
/// the opened resolution before/after (identity must match), the
/// derivatives invalidated by the regeneration and the undo
/// record restoring the previous sidecar.
#[derive(Debug, Clone)]
pub struct RegenerationFromUse {
    /// Resolution of the use before regeneration.
    pub opened: OpenedSourceFromUse,
    /// Resolution of the same use after regeneration.
    pub reopened: OpenedSourceFromUse,
    /// Derivative IDs invalidated by the regeneration.
    pub stale_derivative_ids: Vec<String>,
    /// Undo record for the committed sidecar.
    pub undo: ReimportUndo,
}

/// Regenerate the resource behind one use without changing its
/// identity (UI-S12): resolves the use, refuses dangling
/// references and sidecars targeting another resource before
/// writing anything, then commits the pending sidecar under the
/// checked-revision rule. The catalog ID and the use's stored
/// path are untouched by construction — only the sidecar
/// (source fingerprint/mappings) moves, invalidating exactly the
/// derivatives whose mappings changed.
pub fn regenerate_from_use(
    store: &dyn ProjectStore,
    document: &editor_model::SceneDocument,
    entity_id: &str,
    catalog: &editor_model::scene_asset_catalog::SceneAssetCatalog,
    pending: &PendingReimportSidecar,
    expected_current_fingerprint: Option<&str>,
) -> Result<RegenerationFromUse, AssetIdentityError> {
    let opened = open_source_from_use(document, entity_id, catalog)?;
    if opened.dangling {
        return Err(AssetIdentityError::DanglingReference {
            entity_id: entity_id.to_string(),
            asset_path: opened.asset_path.clone(),
        });
    }
    if pending.resource_ref != opened.asset_path {
        return Err(AssetIdentityError::ResourceMismatch {
            opened_path: opened.asset_path.clone(),
            pending_ref: pending.resource_ref.clone(),
        });
    }
    let undo = commit_pending_sidecar_checked(store, pending, expected_current_fingerprint)?;
    let stale_derivative_ids = match &undo.previous_sidecar {
        Some(previous) => stale_derivative_ids(previous, &undo.committed_sidecar),
        None => {
            let mut ids: Vec<String> = undo
                .committed_sidecar
                .mappings
                .iter()
                .map(|mapping| mapping.source_object_id.clone())
                .collect();
            ids.sort();
            ids.dedup();
            ids
        }
    };
    let reopened = open_source_from_use(document, entity_id, catalog)?;
    Ok(RegenerationFromUse {
        opened,
        reopened,
        stale_derivative_ids,
        undo,
    })
}

/// Undo record for one committed reimport (AC2): everything needed
/// to restore the managed source settings coherently — the previous
/// sidecar (fingerprint, mappings, ownership) and the committed one.
#[derive(Debug, Clone)]
pub struct ReimportUndo {
    /// Resource whose sidecar was committed.
    pub resource_ref: String,
    /// Stored sidecar before commit (`None` = no sidecar existed).
    pub previous_sidecar: Option<ExternalSource>,
    /// Sidecar that was committed.
    pub committed_sidecar: ExternalSource,
}

/// Checked real-commit of a pending sidecar (AC3): the stored
/// fingerprint must still equal `expected_current_fingerprint`
/// (`None` = no sidecar stored). A concurrent revision refuses the
/// commit, writes nothing, and names the affected resource; the
/// last valid sidecar stays byte-identical. On success returns the
/// [`ReimportUndo`] captured from the pre-commit state.
pub fn commit_pending_sidecar_checked(
    store: &dyn ProjectStore,
    pending: &PendingReimportSidecar,
    expected_current_fingerprint: Option<&str>,
) -> Result<ReimportUndo, AssetIdentityError> {
    let previous =
        load_sidecar(store, &pending.resource_ref).map_err(|e| AssetIdentityError::Store {
            resource_ref: pending.resource_ref.clone(),
            reason: e.to_string(),
        })?;
    let actual = previous.as_ref().map(|s| s.fingerprint.clone());
    if actual.as_deref() != expected_current_fingerprint {
        return Err(AssetIdentityError::ConcurrentRevision {
            resource_ref: pending.resource_ref.clone(),
            expected: expected_current_fingerprint.map(str::to_string),
            actual,
        });
    }
    save_sidecar(store, &pending.resource_ref, &pending.sidecar).map_err(|e| {
        AssetIdentityError::Store {
            resource_ref: pending.resource_ref.clone(),
            reason: e.to_string(),
        }
    })?;
    Ok(ReimportUndo {
        resource_ref: pending.resource_ref.clone(),
        previous_sidecar: previous,
        committed_sidecar: pending.sidecar.clone(),
    })
}

/// Undo one committed reimport (AC2): restores the previous stored
/// sidecar (managed source fingerprint, mappings and settings), or
/// removes the sidecar when none existed before. Returns the
/// derivative IDs that went stale by rolling committed → previous,
/// i.e. exactly the derivatives to regenerate coherently; mappings
/// unchanged between the two records stay valid and are absent.
pub fn undo_reimport(
    store: &dyn ProjectStore,
    undo: &ReimportUndo,
) -> Result<Vec<String>, AssetIdentityError> {
    let stale = match &undo.previous_sidecar {
        Some(previous) => stale_derivative_ids(&undo.committed_sidecar, previous),
        None => {
            let mut ids: Vec<String> = undo
                .committed_sidecar
                .mappings
                .iter()
                .map(|m| m.source_object_id.clone())
                .collect();
            ids.sort();
            ids.dedup();
            ids
        }
    };
    match &undo.previous_sidecar {
        Some(previous) => {
            save_sidecar(store, &undo.resource_ref, previous).map_err(|e| {
                AssetIdentityError::Store {
                    resource_ref: undo.resource_ref.clone(),
                    reason: e.to_string(),
                }
            })?;
        }
        None => {
            let path = format!("{}.meta.json", undo.resource_ref);
            match store.delete(&path) {
                Ok(()) => {}
                Err(editor_model::ports::StoreError::NotFound(_)) => {}
                Err(e) => {
                    return Err(AssetIdentityError::Store {
                        resource_ref: undo.resource_ref.clone(),
                        reason: e.to_string(),
                    });
                }
            }
        }
    }
    Ok(stale)
}

/// How one atlas source correspondence was resolved during a
/// guarded repack (AC4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorrespondenceKind {
    /// Same `StableId` and same content — link untouched.
    PreservedIdentity,
    /// ID changed (e.g. sprite frame index shifted by an inserted
    /// cell) but content matched uniquely — link follows content.
    RemappedByContent,
    /// Present only in the new source list.
    Added,
    /// Present only in the old source list.
    Removed,
}

/// One old → new atlas source correspondence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepackCorrespondence {
    /// Old source ID, when the correspondence has an old side.
    pub old_source_id: Option<editor_model::ids::StableId>,
    /// New source ID, when the correspondence has a new side.
    pub new_source_id: Option<editor_model::ids::StableId>,
    /// Resolution kind.
    pub kind: CorrespondenceKind,
}

fn check_unique_source_ids(
    sources: &[editor_model::atlas::AtlasSource],
) -> Result<(), AssetIdentityError> {
    let mut seen = std::collections::BTreeSet::new();
    for source in sources {
        if !seen.insert(source.id.as_str().to_string()) {
            return Err(AssetIdentityError::DuplicateSourceId(source.id.to_string()));
        }
    }
    Ok(())
}

/// Plan old → new atlas correspondences for a repack (AC4):
/// identity+content matches first, then unique content matches for
/// the remainder (the inserted-cell index shift). When a content
/// hash matches more than one source on either side, the operation
/// stops with [`AssetIdentityError::AmbiguousCorrespondence`]
/// naming both competing correspondences instead of guessing.
/// Sources with an empty content hash only match by identity.
pub fn plan_repack_correspondences(
    old_sources: &[editor_model::atlas::AtlasSource],
    new_sources: &[editor_model::atlas::AtlasSource],
) -> Result<Vec<RepackCorrespondence>, AssetIdentityError> {
    check_unique_source_ids(old_sources)?;
    check_unique_source_ids(new_sources)?;
    let mut correspondences: Vec<RepackCorrespondence> = Vec::new();
    let mut old_matched = vec![false; old_sources.len()];
    let mut new_matched = vec![false; new_sources.len()];

    // Group both sides by content hash (empty hash = identity-only,
    // handled in phase 3 leftovers via exact ID+hash matches below).
    let mut old_by_hash: std::collections::BTreeMap<String, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (oi, old) in old_sources.iter().enumerate() {
        if !old.content_hash.is_empty() {
            old_by_hash
                .entry(old.content_hash.clone())
                .or_default()
                .push(oi);
        }
    }
    let mut new_by_hash: std::collections::BTreeMap<String, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (ni, new) in new_sources.iter().enumerate() {
        if !new.content_hash.is_empty() {
            new_by_hash
                .entry(new.content_hash.clone())
                .or_default()
                .push(ni);
        }
    }
    for (hash, old_idxs) in &old_by_hash {
        let Some(new_idxs) = new_by_hash.get(hash) else {
            continue;
        };
        let old_ids: Vec<String> = old_idxs
            .iter()
            .map(|&i| old_sources[i].id.to_string())
            .collect();
        let new_ids: Vec<String> = new_idxs
            .iter()
            .map(|&i| new_sources[i].id.to_string())
            .collect();
        let mut sorted_old = old_ids.clone();
        let mut sorted_new = new_ids.clone();
        sorted_old.sort();
        sorted_new.sort();
        let same_id_set = sorted_old == sorted_new;
        if old_idxs.len() == 1 && new_idxs.len() == 1 {
            // Unique on both sides: the correspondence is forced.
            let (oi, ni) = (old_idxs[0], new_idxs[0]);
            let kind = if old_sources[oi].id == new_sources[ni].id {
                CorrespondenceKind::PreservedIdentity
            } else {
                CorrespondenceKind::RemappedByContent
            };
            correspondences.push(RepackCorrespondence {
                old_source_id: Some(old_sources[oi].id.clone()),
                new_source_id: Some(new_sources[ni].id.clone()),
                kind,
            });
            old_matched[oi] = true;
            new_matched[ni] = true;
        } else if same_id_set {
            // Same ID set carrying the same repeated content on both
            // sides: identity matching is the unique perfect matching.
            for &oi in old_idxs.iter() {
                let ni = new_idxs
                    .iter()
                    .copied()
                    .find(|&ni| new_sources[ni].id == old_sources[oi].id)
                    .expect("same ID set: counterpart exists");
                correspondences.push(RepackCorrespondence {
                    old_source_id: Some(old_sources[oi].id.clone()),
                    new_source_id: Some(new_sources[ni].id.clone()),
                    kind: CorrespondenceKind::PreservedIdentity,
                });
                old_matched[oi] = true;
                new_matched[ni] = true;
            }
        } else {
            // Repeated content with a changed ID set (e.g. a cell
            // inserted at the beginning shifted every index): at
            // least two global matchings fit the content, so any
            // guess could silently rebind a clip. Stop, naming both
            // competing correspondences (AC4).
            return Err(AssetIdentityError::AmbiguousCorrespondence {
                content_hash: hash.clone(),
                old_ids,
                new_ids,
            });
        }
    }

    // Identity-only matches for empty-hash sources (and same-ID
    // sources whose content changed carry no hash group match).
    for (ni, new) in new_sources.iter().enumerate() {
        if new_matched[ni] || !new.content_hash.is_empty() {
            continue;
        }
        if let Some((oi, old)) = old_sources
            .iter()
            .enumerate()
            .find(|(_, o)| o.id == new.id && o.content_hash.is_empty())
        {
            correspondences.push(RepackCorrespondence {
                old_source_id: Some(old.id.clone()),
                new_source_id: Some(new.id.clone()),
                kind: CorrespondenceKind::PreservedIdentity,
            });
            old_matched[oi] = true;
            new_matched[ni] = true;
        }
    }

    // 3) Leftovers: added on the new side, removed on the old side.
    for (ni, new) in new_sources.iter().enumerate() {
        if !new_matched[ni] {
            correspondences.push(RepackCorrespondence {
                old_source_id: None,
                new_source_id: Some(new.id.clone()),
                kind: CorrespondenceKind::Added,
            });
        }
    }
    for (oi, old) in old_sources.iter().enumerate() {
        if !old_matched[oi] {
            correspondences.push(RepackCorrespondence {
                old_source_id: Some(old.id.clone()),
                new_source_id: None,
                kind: CorrespondenceKind::Removed,
            });
        }
    }
    Ok(correspondences)
}

/// Outcome of [`apply_guarded_repack`].
#[derive(Debug, Clone, PartialEq)]
pub struct GuardedRepackOutcome {
    /// Every old → new correspondence, by identity or content.
    pub correspondences: Vec<RepackCorrespondence>,
    /// New-side IDs whose placements were invalidated (added,
    /// remapped, or content-changed under the same ID). Preserved
    /// identities are absent — only affected derivatives move.
    pub invalidated_new_ids: Vec<editor_model::ids::StableId>,
    /// Fingerprint of the freshly packed plan.
    pub plan_fingerprint: String,
}

/// Guarded repack of `state` onto `new_sources` (AC4): plans
/// correspondences first; on ambiguity (or duplicate IDs, or a
/// pack failure) `state` — sources and previously published plan —
/// is untouched. On success the trial repack is published as one
/// unit and only non-preserved placements are reported invalidated.
pub fn apply_guarded_repack(
    state: &mut editor_model::atlas::AtlasStudioState,
    new_sources: Vec<editor_model::atlas::AtlasSource>,
) -> Result<GuardedRepackOutcome, AssetIdentityError> {
    let correspondences = plan_repack_correspondences(&state.sources, &new_sources)?;
    // Same ID with changed content is not a preserved link: its
    // placement derivative is affected even though identity held.
    let old_by_id: std::collections::BTreeMap<_, _> = state
        .sources
        .iter()
        .map(|s| (s.id.as_str().to_string(), s.content_hash.clone()))
        .collect();
    let mut invalidated_new_ids: Vec<editor_model::ids::StableId> = Vec::new();
    for corr in &correspondences {
        match corr.kind {
            CorrespondenceKind::PreservedIdentity => {}
            CorrespondenceKind::Added | CorrespondenceKind::RemappedByContent => {
                if let Some(id) = &corr.new_source_id {
                    invalidated_new_ids.push(id.clone());
                }
            }
            CorrespondenceKind::Removed => {}
        }
    }
    for new in &new_sources {
        if let Some(old_hash) = old_by_id.get(new.id.as_str())
            && *old_hash != new.content_hash
            && !invalidated_new_ids.contains(&new.id)
        {
            invalidated_new_ids.push(new.id.clone());
        }
    }
    let mut trial = state.clone();
    trial.sources = new_sources;
    trial.plan = None;
    let plan = trial
        .repack()
        .map_err(|e| AssetIdentityError::Atlas {
            resource_ref: editor_model::atlas::ATLAS_STUDIO_KEY.to_string(),
            reason: e.to_string(),
        })?
        .clone();
    let plan_fingerprint = plan.fingerprint.clone();
    *state = trial;
    Ok(GuardedRepackOutcome {
        correspondences,
        invalidated_new_ids,
        plan_fingerprint,
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use editor_model::external_source::{OwnershipRule, SourceMapping};

    #[test]
    fn test_compute_fingerprint() {
        let bytes = b"hello world";
        let fp = compute_fingerprint(bytes);
        // SHA-256 of "hello world" in hex
        assert_eq!(
            fp,
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
    }

    #[test]
    fn test_compute_provenance_diff_added() {
        let old = ExternalSource {
            kind: ExternalSourceKind::Ldtk,
            source_uri: "test.ldtk".to_string(),
            fingerprint: "abc".to_string(),
            importer_id: "builtin.ldtk".to_string(),
            importer_version: editor_model::importer::ImporterVersion::new(1, 0, 0),
            last_import_time: Timestamp(0),
            mappings: vec![],
            ownership_rules: vec![],
            schema_version: 1,
            conflict_policy: None,
        };
        let new = ExternalSource {
            mappings: vec![SourceMapping::new(
                "entity:1",
                "scene.json",
                OwnershipRule::SourceOwned,
            )],
            ..old.clone()
        };
        let diff = compute_provenance_diff(&old, &new);
        assert_eq!(diff.added.len(), 1);
        assert!(diff.removed.is_empty());
        assert!(diff.modified_source.is_empty());
    }

    #[test]
    fn test_compute_provenance_diff_removed() {
        let old = ExternalSource {
            kind: ExternalSourceKind::Ldtk,
            source_uri: "test.ldtk".to_string(),
            fingerprint: "abc".to_string(),
            importer_id: "builtin.ldtk".to_string(),
            importer_version: editor_model::importer::ImporterVersion::new(1, 0, 0),
            last_import_time: Timestamp(0),
            mappings: vec![SourceMapping::new(
                "entity:1",
                "scene.json",
                OwnershipRule::SourceOwned,
            )],
            ownership_rules: vec![],
            schema_version: 1,
            conflict_policy: None,
        };
        let new = ExternalSource {
            mappings: vec![],
            ..old.clone()
        };
        let diff = compute_provenance_diff(&old, &new);
        assert!(diff.added.is_empty());
        assert_eq!(diff.removed.len(), 1);
    }

    #[test]
    fn test_fingerprint_no_op() {
        // Two identical fingerprints should produce NoOp signal
        let fp1 = compute_fingerprint(b"test");
        let fp2 = compute_fingerprint(b"test");
        assert_eq!(fp1, fp2);

        let fp3 = compute_fingerprint(b"different");
        assert_ne!(fp1, fp3);
    }

    #[test]
    fn test_provenance_diff_empty_when_identical() {
        let es = ExternalSource {
            kind: ExternalSourceKind::Aseprite,
            source_uri: "test.json".to_string(),
            fingerprint: "abc".to_string(),
            importer_id: "builtin.aseprite".to_string(),
            importer_version: editor_model::importer::ImporterVersion::new(1, 0, 0),
            last_import_time: Timestamp(0),
            mappings: vec![
                SourceMapping::new("frame:0", "scene.json", OwnershipRule::SourceOwned),
                SourceMapping::new("frame:1", "scene.json", OwnershipRule::SourceOwned),
            ],
            ownership_rules: vec![],
            schema_version: 1,
            conflict_policy: None,
        };
        let diff = compute_provenance_diff(&es, &es);
        assert!(diff.is_empty());
    }

    /// Test-only stub importer: always parses to one SourceOwned mapping.
    struct SourceOwnedStub;

    impl editor_model::importer::Importer for SourceOwnedStub {
        fn descriptor(&self) -> editor_model::importer::ImporterDescriptor {
            editor_model::importer::ImporterDescriptor::new(
                "builtin.ldtk",
                ExternalSourceKind::Ldtk,
                editor_model::importer::ImporterVersionRange::new(
                    editor_model::importer::ImporterVersion::new(1, 0, 0),
                    editor_model::importer::ImporterVersion::new(1, 5, 0),
                ),
                "LDtk",
            )
        }

        fn parse(
            &self,
            _source: ImporterInput<'_>,
        ) -> Result<editor_model::importer::ParseOutput, ImporterError> {
            Ok(editor_model::importer::ParseOutput {
                resource_drafts: vec![editor_model::importer::ResourceDraft::Level {
                    logical_path: "levels/a.json".to_string(),
                    display_name: None,
                }],
                mappings: vec![SourceMapping::new(
                    "obj:1",
                    "levels/a.json",
                    OwnershipRule::SourceOwned,
                )],
                ..Default::default()
            })
        }

        fn build_change_set(
            &self,
            _draft: editor_model::importer::ParseOutput,
            _snapshot: editor_model::session::EditorSnapshot,
        ) -> Result<editor_model::importer::BuildChangeSetOutput, ImporterError> {
            // One real, inspectable op — the shape the LDtk importer emits.
            Ok(editor_model::importer::BuildChangeSetOutput {
                provenance_diff: None,
                change_set_json: serde_json::json!([{
                    "type_id": "editor.LevelDocument",
                    "local_id": "lvl_levels_a_json_root",
                    "values": {
                        "logical_path": "levels/a.json",
                        "document": "{\"asset_id\":\"lvl_levels_a.json\"}"
                    }
                }])
                .to_string(),
            })
        }
    }

    /// Stub whose builder yields no ops: reimport must reject, never queue empty.
    struct EmptyOpsStub;

    impl editor_model::importer::Importer for EmptyOpsStub {
        fn descriptor(&self) -> editor_model::importer::ImporterDescriptor {
            use editor_model::importer::Importer as _;
            SourceOwnedStub.descriptor()
        }

        fn parse(
            &self,
            source: ImporterInput<'_>,
        ) -> Result<editor_model::importer::ParseOutput, ImporterError> {
            use editor_model::importer::Importer as _;
            SourceOwnedStub.parse(source)
        }

        fn build_change_set(
            &self,
            _draft: editor_model::importer::ParseOutput,
            _snapshot: editor_model::session::EditorSnapshot,
        ) -> Result<editor_model::importer::BuildChangeSetOutput, ImporterError> {
            Ok(editor_model::importer::BuildChangeSetOutput {
                provenance_diff: None,
                change_set_json: "[]".to_string(),
            })
        }
    }

    fn registry_with(
        importer: Arc<dyn editor_model::importer::Importer>,
    ) -> Arc<Mutex<dyn ImporterRegistryPort>> {
        use editor_model::importer::Importer as _;
        let desc = importer.descriptor();
        let mut registry = crate::importer_registry::ImporterRegistry::empty();
        registry.register(desc, importer).unwrap();
        Arc::new(Mutex::new(registry))
    }

    /// Store holding `src/test.ldtk` at `stored_bytes` plus a sidecar for
    /// `levels/a.json` recording `stored_bytes` under `ownership`.
    fn store_with_sidecar(
        stored_bytes: &[u8],
        ownership: OwnershipRule,
    ) -> (crate::adapters::InMemoryProjectStore, ExternalSource) {
        let store = crate::adapters::InMemoryProjectStore::new();
        store.write("src/test.ldtk", stored_bytes, true).unwrap();
        let old = ExternalSource {
            kind: ExternalSourceKind::Ldtk,
            source_uri: "src/test.ldtk".to_string(),
            fingerprint: compute_fingerprint(stored_bytes),
            importer_id: "builtin.ldtk".to_string(),
            importer_version: editor_model::importer::ImporterVersion::new(1, 0, 0),
            last_import_time: Timestamp(0),
            mappings: vec![SourceMapping::new("obj:1", "levels/a.json", ownership)],
            ownership_rules: vec![],
            schema_version: 1,
            conflict_policy: None,
        };
        save_sidecar(&store, "levels/a.json", &old).unwrap();
        (store, old)
    }

    #[test]
    fn reimport_conflict_queues_for_review_and_preserves_sidecar() {
        use crate::adapters::InMemoryProjectStore;
        use crate::importer_registry::ImporterRegistry;
        use editor_model::importer::{Importer as _, ImporterDescriptor};
        use editor_model::ports::ImporterRegistryPort as _;
        use std::sync::Arc;

        let store = InMemoryProjectStore::new();
        store.write("src/test.ldtk", b"v2-bytes", true).unwrap();

        // Prior import: the editor claimed ownership of obj:1 (prior editing).
        let old = ExternalSource {
            kind: ExternalSourceKind::Ldtk,
            source_uri: "src/test.ldtk".to_string(),
            fingerprint: compute_fingerprint(b"v1-bytes"),
            importer_id: "builtin.ldtk".to_string(),
            importer_version: editor_model::importer::ImporterVersion::new(1, 0, 0),
            last_import_time: Timestamp(0),
            mappings: vec![SourceMapping::new(
                "obj:1",
                "levels/a.json",
                OwnershipRule::EditorOwned,
            )],
            ownership_rules: vec![],
            schema_version: 1,
            conflict_policy: None,
        };
        save_sidecar(&store, "levels/a.json", &old).unwrap();
        let sidecar_before = store.read("levels/a.json.meta.json").unwrap();

        let desc = SourceOwnedStub.descriptor();
        let mut registry = ImporterRegistry::empty();
        registry.register(
            desc.clone(),
            Arc::new(SourceOwnedStub) as Arc<dyn editor_model::importer::Importer>,
        );
        let registry_arc: Arc<Mutex<dyn ImporterRegistryPort>> = Arc::new(Mutex::new(registry));

        let mut pending: std::collections::BTreeMap<String, PendingChangeSet> =
            std::collections::BTreeMap::new();
        let mut pending_sidecars: std::collections::BTreeMap<String, PendingReimportSidecar> =
            std::collections::BTreeMap::new();
        let result = reimport(
            "src/test.ldtk",
            &store,
            &registry_arc,
            &mut pending,
            &mut pending_sidecars,
            || Timestamp(1),
        )
        .expect("reimport with changed fingerprint must run");

        match result {
            ReimportResult::QueuedForReview {
                change_set_id,
                diff,
            } => {
                assert_eq!(diff.ownership_conflicts.len(), 1);
                let queued = pending
                    .get(&change_set_id)
                    .expect("conflicting reimport must queue a pending ChangeSet");
                assert_eq!(
                    queued.origin,
                    editor_model::transaction::ChangeOrigin::Importer
                );
                assert_eq!(queued.actor.to_wire(), format!("importer:{}", desc.id));
                assert_eq!(queued.actor.to_wire(), "importer:builtin.ldtk");
                // The queued ChangeSet carries the importer's real ops for
                // review — inspectable, never an empty shell.
                assert_eq!(queued.ops.len(), 1, "conflict queue must carry real ops");
                assert_eq!(queued.ops[0]["type_id"], "editor.LevelDocument");
                // The new sidecar is stashed for the real commit, not written.
                let stash = pending_sidecars
                    .get(&change_set_id)
                    .expect("conflicting reimport must stash its sidecar");
                assert_eq!(stash.resource_ref, "levels/a.json");
                assert_eq!(
                    stash.sidecar.fingerprint,
                    compute_fingerprint(b"v2-bytes"),
                    "stashed sidecar describes the new source bytes"
                );
            }
            ReimportResult::NoOp => panic!("changed fingerprint must not be a NoOp"),
        }

        // Prior editing preserved: nothing applied, sidecar untouched.
        let sidecar_after = store.read("levels/a.json.meta.json").unwrap();
        assert_eq!(
            sidecar_before, sidecar_after,
            "reimport must not overwrite the prior sidecar before human review"
        );
        let preserved: ExternalSource =
            serde_json::from_slice(&sidecar_after).expect("sidecar stays valid");
        assert_eq!(preserved.mappings[0].ownership, OwnershipRule::EditorOwned);
    }

    #[test]
    fn reimport_real_change_queues_real_ops_and_defers_sidecar_to_commit() {
        // Prior import at v1, source-owned (no conflict). The stub parses v2
        // to the same mapping, so the mapping-level diff is empty — but the
        // fingerprint changed, so the importer's real ops must be queued.
        let (store, _old) = store_with_sidecar(b"v1-bytes", OwnershipRule::SourceOwned);
        store.write("src/test.ldtk", b"v2-bytes", true).unwrap();
        let sidecar_before = store.read("levels/a.json.meta.json").unwrap();

        let registry_arc = registry_with(Arc::new(SourceOwnedStub));
        let mut pending: std::collections::BTreeMap<String, PendingChangeSet> =
            std::collections::BTreeMap::new();
        let mut pending_sidecars: std::collections::BTreeMap<String, PendingReimportSidecar> =
            std::collections::BTreeMap::new();
        let result = reimport(
            "src/test.ldtk",
            &store,
            &registry_arc,
            &mut pending,
            &mut pending_sidecars,
            || Timestamp(1),
        )
        .expect("changed source must reimport");

        // No auto-applied outcome exists: a real change queues for review.
        let change_set_id = match result {
            ReimportResult::QueuedForReview { change_set_id, .. } => change_set_id,
            ReimportResult::NoOp => panic!("changed fingerprint must not be a NoOp"),
        };
        let queued = pending
            .get(&change_set_id)
            .expect("real change must queue a pending ChangeSet");
        assert_eq!(queued.ops.len(), 1, "queued reimport must carry real ops");
        assert_eq!(queued.ops[0]["type_id"], "editor.LevelDocument");
        assert_eq!(queued.ops[0]["local_id"], "lvl_levels_a_json_root");
        assert_eq!(
            queued.ops[0]["values"]["logical_path"], "levels/a.json",
            "op must be inspectable/editable in the workbench"
        );

        // Queueing persists nothing: the stored sidecar still describes v1.
        assert_eq!(
            store.read("levels/a.json.meta.json").unwrap(),
            sidecar_before,
            "sidecar must not update at queue time"
        );

        // The real commit (approval applied the ops) persists the stash.
        let stash = pending_sidecars
            .remove(&change_set_id)
            .expect("queued reimport must stash its sidecar");
        commit_pending_sidecar(&store, &stash).expect("sidecar commit must persist");
        let committed: ExternalSource =
            serde_json::from_slice(&store.read("levels/a.json.meta.json").unwrap())
                .expect("committed sidecar stays valid");
        assert_eq!(committed.fingerprint, compute_fingerprint(b"v2-bytes"));
    }

    #[test]
    fn reimport_unchanged_fingerprint_is_noop_and_queues_nothing() {
        let (store, _old) = store_with_sidecar(b"same-bytes", OwnershipRule::SourceOwned);
        let registry_arc = registry_with(Arc::new(SourceOwnedStub));
        let mut pending: std::collections::BTreeMap<String, PendingChangeSet> =
            std::collections::BTreeMap::new();
        let mut pending_sidecars: std::collections::BTreeMap<String, PendingReimportSidecar> =
            std::collections::BTreeMap::new();
        let result = reimport(
            "src/test.ldtk",
            &store,
            &registry_arc,
            &mut pending,
            &mut pending_sidecars,
            || Timestamp(1),
        )
        .expect("unchanged fingerprint must run");
        assert!(matches!(result, ReimportResult::NoOp));
        assert!(pending.is_empty(), "NoOp must queue no ChangeSet");
        assert!(pending_sidecars.is_empty(), "NoOp must stash no sidecar");
    }

    #[test]
    fn reimport_without_attached_importer_is_unsupported_and_queues_nothing() {
        let (store, _old) = store_with_sidecar(b"v1-bytes", OwnershipRule::SourceOwned);
        store.write("src/test.ldtk", b"v2-bytes", true).unwrap();
        let sidecar_before = store.read("levels/a.json.meta.json").unwrap();

        // Descriptor-only registry (the `with_builtins` seeding): the sidecar
        // names builtin.ldtk but no implementation is attached.
        let registry_arc: Arc<Mutex<dyn ImporterRegistryPort>> = Arc::new(Mutex::new(
            crate::importer_registry::ImporterRegistry::with_builtins(),
        ));
        let mut pending: std::collections::BTreeMap<String, PendingChangeSet> =
            std::collections::BTreeMap::new();
        let mut pending_sidecars: std::collections::BTreeMap<String, PendingReimportSidecar> =
            std::collections::BTreeMap::new();
        let err = reimport(
            "src/test.ldtk",
            &store,
            &registry_arc,
            &mut pending,
            &mut pending_sidecars,
            || Timestamp(1),
        )
        .expect_err("unattached importer must reject the reimport");
        assert!(
            matches!(&err, ReimportError::Unsupported(m) if m.contains("builtin.ldtk")),
            "expected explicit Unsupported naming the importer, got: {err:?}"
        );
        assert!(pending.is_empty(), "Unsupported must queue nothing");
        assert!(
            pending_sidecars.is_empty(),
            "Unsupported must stash nothing"
        );
        assert_eq!(
            store.read("levels/a.json.meta.json").unwrap(),
            sidecar_before,
            "Unsupported must leave the sidecar intact"
        );
    }

    #[test]
    fn reimport_with_empty_builder_ops_is_rejected_and_queues_nothing() {
        let (store, _old) = store_with_sidecar(b"v1-bytes", OwnershipRule::SourceOwned);
        store.write("src/test.ldtk", b"v2-bytes", true).unwrap();
        let sidecar_before = store.read("levels/a.json.meta.json").unwrap();

        let registry_arc = registry_with(Arc::new(EmptyOpsStub));
        let mut pending: std::collections::BTreeMap<String, PendingChangeSet> =
            std::collections::BTreeMap::new();
        let mut pending_sidecars: std::collections::BTreeMap<String, PendingReimportSidecar> =
            std::collections::BTreeMap::new();
        let err = reimport(
            "src/test.ldtk",
            &store,
            &registry_arc,
            &mut pending,
            &mut pending_sidecars,
            || Timestamp(1),
        )
        .expect_err("empty-op builder must reject the reimport");
        assert!(
            matches!(&err, ReimportError::Importer(editor_model::importer::ImporterError::ParseError(m)) if m.contains("empty change set")),
            "expected empty-change-set rejection, got: {err:?}"
        );
        assert!(pending.is_empty(), "rejected reimport must queue nothing");
        assert!(pending_sidecars.is_empty());
        assert_eq!(
            store.read("levels/a.json.meta.json").unwrap(),
            sidecar_before,
            "rejected reimport must leave the sidecar intact"
        );
    }

    // ── TASK-815 (B05) fixtures ──────────────────────────────────────

    fn b05_scene(
        scene_id: &str,
        entity_name: &str,
        texture_path: &str,
    ) -> editor_model::SceneDocument {
        use editor_model::ids::{LocalId, StableId};
        use editor_model::schema::ComponentTypeId;
        let entity_id = format!("{entity_name}_id");
        editor_model::SceneDocument {
            version: "0.1".to_string(),
            scene_id: scene_id.to_string(),
            name: scene_id.to_string(),
            entities: vec![editor_model::Entity {
                id: StableId::new(entity_id.clone()),
                local_id: LocalId::new(entity_id),
                name: entity_name.to_string(),
                parent: None,
                components: vec![
                    editor_model::ComponentInstance {
                        type_id: ComponentTypeId("editor.Transform2D".to_string()),
                        values: serde_json::json!({
                            "translation": {"x": -270.0, "y": -116.0},
                            "scale": {"x": 1.0, "y": 1.0}
                        }),
                    },
                    editor_model::ComponentInstance {
                        type_id: ComponentTypeId("editor.TextureRef".to_string()),
                        values: serde_json::json!({"path": texture_path}),
                    },
                ],
                extension_data: Default::default(),
            }],
            instances: Default::default(),
            extension_data: Default::default(),
        }
    }

    fn b05_catalog() -> editor_model::scene_asset_catalog::SceneAssetCatalog {
        use editor_model::scene_asset::SceneAssetRole;
        use editor_model::scene_asset_catalog::SceneAssetCatalogEntry;
        let mut catalog = editor_model::scene_asset_catalog::SceneAssetCatalog::new();
        catalog
            .register(SceneAssetCatalogEntry {
                asset_id: "id_png_1".to_string(),
                logical_path: "textures/player.png".to_string(),
                role: SceneAssetRole::Actor,
                current_version: 3,
                tags: vec!["hero".to_string()],
                created_at: 1000,
                updated_at: 1000,
                preview_resource: None,
            })
            .unwrap();
        catalog
    }

    fn b05_png_sidecar(fingerprint: &str, frame0_target: &str) -> ExternalSource {
        ExternalSource {
            kind: ExternalSourceKind::Aseprite,
            source_uri: "imports/player.png".to_string(),
            fingerprint: fingerprint.to_string(),
            importer_id: "builtin.png815".to_string(),
            importer_version: editor_model::importer::ImporterVersion::new(1, 0, 0),
            last_import_time: Timestamp(0),
            mappings: vec![
                SourceMapping::new("frame:0", frame0_target, OwnershipRule::SourceOwned),
                SourceMapping::new("frame:1", "textures/hero.png", OwnershipRule::SourceOwned),
            ],
            ownership_rules: vec![],
            schema_version: 1,
            conflict_policy: None,
        }
    }

    fn b05_store() -> crate::adapters::InMemoryProjectStore {
        let store = crate::adapters::InMemoryProjectStore::new();
        store.write("imports/player.png", b"png-v1", true).unwrap();
        save_sidecar(
            &store,
            "textures/player.png",
            &b05_png_sidecar(&compute_fingerprint(b"png-v1"), "textures/player.png"),
        )
        .unwrap();
        store
    }

    /// PNG-ish stub: frame:0 moves to `frame0_target`, frame:1 stays.
    struct Png815Stub {
        frame0_target: String,
    }

    impl editor_model::importer::Importer for Png815Stub {
        fn descriptor(&self) -> editor_model::importer::ImporterDescriptor {
            editor_model::importer::ImporterDescriptor::new(
                "builtin.png815",
                ExternalSourceKind::Aseprite,
                editor_model::importer::ImporterVersionRange::new(
                    editor_model::importer::ImporterVersion::new(1, 0, 0),
                    editor_model::importer::ImporterVersion::new(1, 5, 0),
                ),
                "PNG815",
            )
        }

        fn parse(
            &self,
            _source: ImporterInput<'_>,
        ) -> Result<editor_model::importer::ParseOutput, ImporterError> {
            Ok(editor_model::importer::ParseOutput {
                resource_drafts: vec![editor_model::importer::ResourceDraft::Level {
                    logical_path: self.frame0_target.clone(),
                    display_name: None,
                }],
                mappings: vec![
                    SourceMapping::new(
                        "frame:0",
                        self.frame0_target.clone(),
                        OwnershipRule::SourceOwned,
                    ),
                    SourceMapping::new("frame:1", "textures/hero.png", OwnershipRule::SourceOwned),
                ],
                ..Default::default()
            })
        }

        fn build_change_set(
            &self,
            draft: editor_model::importer::ParseOutput,
            _snapshot: editor_model::session::EditorSnapshot,
        ) -> Result<editor_model::importer::BuildChangeSetOutput, ImporterError> {
            let logical_path = match &draft.resource_drafts[0] {
                editor_model::importer::ResourceDraft::Level { logical_path, .. } => {
                    logical_path.clone()
                }
                _ => self.frame0_target.clone(),
            };
            Ok(editor_model::importer::BuildChangeSetOutput {
                provenance_diff: None,
                change_set_json: serde_json::json!([{
                    "type_id": "editor.LevelDocument",
                    "local_id": "lvl_png815_root",
                    "values": {"logical_path": logical_path, "document": "{}"}
                }])
                .to_string(),
            })
        }
    }

    /// Illegible-source stub: every parse fails loudly (AC3).
    struct IllegibleStub;

    impl editor_model::importer::Importer for IllegibleStub {
        fn descriptor(&self) -> editor_model::importer::ImporterDescriptor {
            Png815Stub {
                frame0_target: "textures/hero.png".to_string(),
            }
            .descriptor()
        }

        fn parse(
            &self,
            source: ImporterInput<'_>,
        ) -> Result<editor_model::importer::ParseOutput, ImporterError> {
            Err(ImporterError::ParseError(format!(
                "illegible source '{}': bad PNG magic",
                source.source_uri
            )))
        }

        fn build_change_set(
            &self,
            _draft: editor_model::importer::ParseOutput,
            _snapshot: editor_model::session::EditorSnapshot,
        ) -> Result<editor_model::importer::BuildChangeSetOutput, ImporterError> {
            unreachable!("parse always fails first")
        }
    }

    #[test]
    fn b05_ac1_rename_preserves_id_and_two_scene_references_on_reopen() {
        let store = b05_store();
        let mut catalog = b05_catalog();
        let mut docs = vec![
            b05_scene("muelle", "player", "textures/player.png"),
            b05_scene("sala", "player", "textures/player.png"),
        ];
        assert_eq!(find_asset_uses(&docs, "textures/player.png").len(), 2);

        let outcome = rename_managed_resource(
            &mut catalog,
            &mut docs,
            &store,
            "id_png_1",
            "textures/hero.png",
        )
        .expect("rename must succeed");
        assert_eq!(outcome.asset_id, "id_png_1");
        assert_eq!(outcome.old_logical_path, "textures/player.png");
        assert_eq!(outcome.new_logical_path, "textures/hero.png");
        assert_eq!(outcome.rewritten_uses.len(), 2);
        assert_eq!(outcome.fingerprint, Some(compute_fingerprint(b"png-v1")));

        // Persistent ID preserved; only the label moved.
        let entry = catalog.get("id_png_1").expect("same ID after rename");
        assert_eq!(entry.logical_path, "textures/hero.png");
        assert_eq!(entry.current_version, 3);
        assert_eq!(catalog.resolve_path("textures/hero.png"), Some("id_png_1"));
        assert_eq!(catalog.resolve_path("textures/player.png"), None);
        assert!(catalog.broken_references(["id_png_1"]).is_empty());

        // Sidecar moved with mappings updated; managed source provenance kept.
        let moved = load_sidecar(&store, "textures/hero.png")
            .unwrap()
            .expect("sidecar at new path");
        assert_eq!(moved.source_uri, "imports/player.png");
        assert_eq!(moved.mappings[0].target_resource_ref, "textures/hero.png");
        assert_eq!(moved.fingerprint, compute_fingerprint(b"png-v1"));
        assert!(
            load_sidecar(&store, "textures/player.png")
                .unwrap()
                .is_none()
        );

        // Reopen: serialize → deserialize both catalog and documents.
        let catalog_json = serde_json::to_string(&catalog).unwrap();
        let reopened_catalog: editor_model::scene_asset_catalog::SceneAssetCatalog =
            serde_json::from_str(&catalog_json).unwrap();
        assert_eq!(
            reopened_catalog.resolve_path("textures/hero.png"),
            Some("id_png_1")
        );
        let reopened_docs: Vec<editor_model::SceneDocument> = docs
            .iter()
            .map(|d| serde_json::from_slice(&d.canonical_bytes()).unwrap())
            .collect();
        assert_eq!(
            find_asset_uses(&reopened_docs, "textures/hero.png").len(),
            2
        );
        assert_eq!(
            find_asset_uses(&reopened_docs, "textures/player.png").len(),
            0
        );
    }

    #[test]
    fn b05_ac1_rename_onto_taken_path_refuses_without_mutation() {
        use editor_model::scene_asset::SceneAssetRole;
        use editor_model::scene_asset_catalog::SceneAssetCatalogEntry;
        let store = b05_store();
        let mut catalog = b05_catalog();
        catalog
            .register(SceneAssetCatalogEntry {
                asset_id: "id_other".to_string(),
                logical_path: "textures/other.png".to_string(),
                role: SceneAssetRole::Actor,
                current_version: 1,
                tags: vec![],
                created_at: 1000,
                updated_at: 1000,
                preview_resource: None,
            })
            .unwrap();
        let mut docs = vec![b05_scene("muelle", "player", "textures/player.png")];
        let catalog_before = serde_json::to_string(&catalog).unwrap();
        let doc_before = docs[0].canonical_bytes();
        let err = rename_managed_resource(
            &mut catalog,
            &mut docs,
            &store,
            "id_png_1",
            "textures/other.png",
        )
        .expect_err("taken path must refuse");
        assert!(
            matches!(&err, AssetIdentityError::PathTaken { owner_asset_id, .. } if owner_asset_id == "id_other"),
            "got: {err:?}"
        );
        assert_eq!(serde_json::to_string(&catalog).unwrap(), catalog_before);
        assert_eq!(docs[0].canonical_bytes(), doc_before);
    }

    #[test]
    fn b05_ac1_reimport_after_rename_keeps_resource_ref_stale_only_changed_frame() {
        let store = b05_store();
        let mut catalog = b05_catalog();
        let mut docs = vec![
            b05_scene("muelle", "player", "textures/player.png"),
            b05_scene("sala", "player", "textures/player.png"),
        ];
        rename_managed_resource(
            &mut catalog,
            &mut docs,
            &store,
            "id_png_1",
            "textures/hero.png",
        )
        .unwrap();
        let stored_sidecar = load_sidecar(&store, "textures/hero.png").unwrap().unwrap();

        // Managed source changes; frame:0 retargets, frame:1 identical.
        store.write("imports/player.png", b"png-v2", true).unwrap();
        let registry_arc = registry_with(Arc::new(Png815Stub {
            frame0_target: "textures/other.png".to_string(),
        }));
        let mut pending: std::collections::BTreeMap<String, PendingChangeSet> =
            std::collections::BTreeMap::new();
        let mut pending_sidecars: std::collections::BTreeMap<String, PendingReimportSidecar> =
            std::collections::BTreeMap::new();
        let result = reimport(
            "imports/player.png",
            &store,
            &registry_arc,
            &mut pending,
            &mut pending_sidecars,
            || Timestamp(1),
        )
        .expect("reimport runs");
        let (change_set_id, diff) = match result {
            ReimportResult::QueuedForReview {
                change_set_id,
                diff,
            } => (change_set_id, diff),
            ReimportResult::NoOp => panic!("changed fingerprint must not be NoOp"),
        };
        let stash = pending_sidecars
            .get(&change_set_id)
            .expect("reimport stashes its sidecar");
        // Resource identity (sidecar path) unchanged by reimport.
        assert_eq!(stash.resource_ref, "textures/hero.png");
        assert_eq!(diff.modified_source.len(), 1);
        assert_eq!(diff.modified_source[0].source_object_id, "frame:0");
        // Only the changed frame's derivative is stale.
        assert_eq!(
            stale_derivative_ids(&stored_sidecar, &stash.sidecar),
            vec!["frame:0".to_string()]
        );
        // Catalog identity untouched by reimport queueing.
        assert_eq!(catalog.resolve_path("textures/hero.png"), Some("id_png_1"));
    }

    #[test]
    fn b05_ac2_delete_plan_enumerates_uses_cancel_writes_nothing_execute_refuses() {
        let store = b05_store();
        let catalog = b05_catalog();
        let docs = vec![
            b05_scene("muelle", "player", "textures/player.png"),
            b05_scene("sala", "player", "textures/player.png"),
        ];
        let catalog_before = serde_json::to_string(&catalog).unwrap();
        let sidecar_before = store.read("textures/player.png.meta.json").unwrap();
        let source_before = store.read("imports/player.png").unwrap();

        let plan = plan_asset_deletion(&catalog, &docs, "id_png_1").expect("plan");
        assert_eq!(plan.uses.len(), 2, "both scene uses enumerated");
        assert!(plan.uses.iter().all(|u| u.field_path == "path"));
        // Cancel = drop the plan: planning wrote nothing at all.
        drop(plan);
        assert_eq!(serde_json::to_string(&catalog).unwrap(), catalog_before);
        assert_eq!(
            store.read("textures/player.png.meta.json").unwrap(),
            sidecar_before
        );
        assert_eq!(store.read("imports/player.png").unwrap(), source_before);
        assert_eq!(
            catalog.resolve_path("textures/player.png"),
            Some("id_png_1")
        );

        // Confirmed execution still refuses while uses remain.
        let mut catalog = b05_catalog();
        let plan = plan_asset_deletion(&catalog, &docs, "id_png_1").unwrap();
        let err =
            execute_asset_deletion(&mut catalog, &plan).expect_err("uses remain: must refuse");
        assert!(
            matches!(&err, AssetIdentityError::UsesRemain { count: 2, .. }),
            "got: {err:?}"
        );
        assert!(err.to_string().contains("id_png_1"));
        assert!(err.to_string().contains("textures/player.png"));
        assert_eq!(
            catalog.resolve_path("textures/player.png"),
            Some("id_png_1")
        );

        // With uses gone, execution unregisters cleanly.
        let empty_docs = vec![editor_model::SceneDocument {
            version: "0.1".to_string(),
            scene_id: "muelle".to_string(),
            name: "muelle".to_string(),
            entities: vec![],
            instances: Default::default(),
            extension_data: Default::default(),
        }];
        let plan = plan_asset_deletion(&catalog, &empty_docs, "id_png_1").unwrap();
        assert!(plan.uses.is_empty());
        let removed = execute_asset_deletion(&mut catalog, &plan).expect("unused: deletes");
        assert_eq!(removed.asset_id, "id_png_1");
        assert_eq!(catalog.resolve_path("textures/player.png"), None);
    }

    #[test]
    fn b05_ac2_ac3_checked_commit_concurrent_refusal_and_undo_restores() {
        let store = b05_store();
        let sidecar_before = store.read("textures/player.png.meta.json").unwrap();
        let fp_v1 = compute_fingerprint(b"png-v1");
        let committed = b05_png_sidecar(&compute_fingerprint(b"png-v2"), "textures/other.png");
        let pending = PendingReimportSidecar {
            resource_ref: "textures/player.png".to_string(),
            sidecar: committed,
        };

        // Concurrent revision: expected fingerprint no longer stored.
        let err = commit_pending_sidecar_checked(&store, &pending, Some("stale-fp"))
            .expect_err("concurrent revision must refuse");
        assert!(
            matches!(&err, AssetIdentityError::ConcurrentRevision { resource_ref, .. } if resource_ref == "textures/player.png"),
            "got: {err:?}"
        );
        assert!(err.to_string().contains("textures/player.png"));
        assert_eq!(
            store.read("textures/player.png.meta.json").unwrap(),
            sidecar_before,
            "refused commit keeps last valid sidecar byte-identical"
        );

        // Checked commit succeeds and captures the undo record.
        let undo = commit_pending_sidecar_checked(&store, &pending, Some(&fp_v1))
            .expect("matching revision commits");
        assert_eq!(
            load_sidecar(&store, "textures/player.png")
                .unwrap()
                .unwrap()
                .fingerprint,
            compute_fingerprint(b"png-v2")
        );

        // Undo restores managed source settings; only frame:0 derivative stale.
        let stale = undo_reimport(&store, &undo).expect("undo");
        assert_eq!(stale, vec!["frame:0".to_string()]);
        assert_eq!(
            store.read("textures/player.png.meta.json").unwrap(),
            sidecar_before,
            "undo restores the previous sidecar byte-identical"
        );
    }

    #[test]
    fn b05_ac3_illegible_and_missing_source_queue_nothing_keep_last_valid() {
        let store = b05_store();
        store
            .write("imports/player.png", b"garbage-bytes", true)
            .unwrap();
        let sidecar_before = store.read("textures/player.png.meta.json").unwrap();
        let registry_arc = registry_with(Arc::new(IllegibleStub));
        let mut pending: std::collections::BTreeMap<String, PendingChangeSet> =
            std::collections::BTreeMap::new();
        let mut pending_sidecars: std::collections::BTreeMap<String, PendingReimportSidecar> =
            std::collections::BTreeMap::new();
        let err = reimport(
            "imports/player.png",
            &store,
            &registry_arc,
            &mut pending,
            &mut pending_sidecars,
            || Timestamp(1),
        )
        .expect_err("illegible source must refuse");
        assert!(
            matches!(&err, ReimportError::Importer(editor_model::importer::ImporterError::ParseError(m)) if m.contains("illegible") && m.contains("imports/player.png")),
            "affected resource must appear, got: {err:?}"
        );
        assert!(pending.is_empty() && pending_sidecars.is_empty());
        assert_eq!(
            store.read("textures/player.png.meta.json").unwrap(),
            sidecar_before
        );

        // Missing source file: store error, still nothing queued/published.
        let err = reimport(
            "imports/absent.png",
            &store,
            &registry_arc,
            &mut pending,
            &mut pending_sidecars,
            || Timestamp(1),
        )
        .expect_err("missing source must refuse");
        assert!(
            matches!(&err, ReimportError::Store(m) if m.contains("Failed to read source file")),
            "got: {err:?}"
        );
        assert!(pending.is_empty() && pending_sidecars.is_empty());
    }

    #[test]
    fn b05_ui_s12_open_source_from_use_recovers_player_and_writes_nothing() {
        let store = b05_store();
        let mut catalog = b05_catalog();
        let mut docs = vec![b05_scene("muelle", "player", "textures/player.png")];
        rename_managed_resource(
            &mut catalog,
            &mut docs,
            &store,
            "id_png_1",
            "textures/hero.png",
        )
        .unwrap();
        let doc = &docs[0];
        let bytes_before = doc.canonical_bytes();

        let opened =
            open_source_from_use(doc, "player_id", &catalog).expect("use resolves to its source");
        assert_eq!(opened.scene_id, "muelle");
        assert_eq!(opened.entity_name, "player");
        assert_eq!(opened.asset_path, "textures/hero.png");
        assert_eq!(opened.catalog_asset_id.as_deref(), Some("id_png_1"));
        assert_eq!(opened.position, Some((-270.0, -116.0)));

        // Returning (re-reading the same entity) recovers it exactly;
        // switching view inferred no dependency and wrote nothing.
        assert_eq!(doc.canonical_bytes(), bytes_before);
        let reopened = open_source_from_use(doc, "player_id", &catalog).unwrap();
        assert_eq!(reopened, opened);
    }

    fn b05_stanley_catalog() -> editor_model::scene_asset_catalog::SceneAssetCatalog {
        use editor_model::scene_asset::SceneAssetRole;
        use editor_model::scene_asset_catalog::SceneAssetCatalogEntry;
        let mut catalog = editor_model::scene_asset_catalog::SceneAssetCatalog::new();
        for (asset_id, logical_path) in [
            ("id_stanley", "stanley.png"),
            ("id_atlas", "movimiento.png"),
        ] {
            catalog
                .register(SceneAssetCatalogEntry {
                    asset_id: asset_id.to_string(),
                    logical_path: logical_path.to_string(),
                    role: SceneAssetRole::Actor,
                    current_version: 1,
                    tags: vec![],
                    created_at: 1000,
                    updated_at: 1000,
                    preview_resource: None,
                })
                .unwrap();
        }
        catalog
    }

    /// Starter-room Stanley (muelle shape): a decoy script path is
    /// declared FIRST, then the sprite. The scene defines the
    /// Correr clip over the example atlas; `linked` decides
    /// whether the sprite binds it.
    fn b05_stanley_doc(linked: bool) -> editor_model::SceneDocument {
        let mut sprite = serde_json::json!({"asset": "stanley.png", "anchor": "Center"});
        if linked {
            sprite["clip"] = serde_json::json!("Correr");
        }
        let value = serde_json::json!({
            "version": "0.1", "scene_id": "muelle", "name": "El muelle",
            "entities": [{ "id": "player", "name": "Stanley", "components": [
                {"type_id": "editor.ScriptRef", "values": {"path": "scripts/ai.json"}},
                {"type_id": "editor.Transform2D", "values": {"translation": {"x": -270.0, "y": -116.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                {"type_id": "editor.Sprite2D", "values": sprite},
                {"type_id": "editor.Visible", "values": {"visible": true}}
            ]}]
        });
        let mut doc: editor_model::SceneDocument =
            serde_json::from_value(value).expect("stanley fixture parses");
        doc.set_animation_clips(vec![editor_model::animation_clip::AnimationClip {
            name: "Correr".to_string(),
            atlas: "movimiento.png".to_string(),
            frames: vec![editor_model::animation_clip::AtlasRect {
                x: 0,
                y: 384,
                w: 160,
                h: 128,
            }],
            frame_duration_ms: 50,
            loop_: true,
            markers: vec![editor_model::animation_clip::AnimationMarker {
                name: "paso".to_string(),
                elapsed_ms: 0,
            }],
            frame_durations_ms: Vec::new(),
        }]);
        doc
    }

    #[test]
    fn b05_ui_s12_stanley_sprite_and_example_atlas_open_and_return() {
        let catalog = b05_stanley_catalog();
        let doc = b05_stanley_doc(true);
        let bytes_before = doc.canonical_bytes();

        let opened = open_source_from_use(&doc, "player", &catalog)
            .expect("Stanley use resolves to its sprite source");
        // The decoy script path loses to Sprite2D.asset despite
        // being declared first.
        assert_eq!(opened.asset_path, "stanley.png");
        assert_eq!(opened.component_type_id, "editor.Sprite2D");
        assert_eq!(opened.field_path, "asset");
        assert_eq!(opened.space, SourceSpace::Sprite);
        assert_eq!(opened.catalog_asset_id.as_deref(), Some("id_stanley"));
        assert!(!opened.dangling);
        assert_eq!(opened.entity_name, "Stanley");
        assert_eq!(opened.position, Some((-270.0, -116.0)));
        // The bound clip leads the reference to the example atlas.
        assert_eq!(opened.clip_name.as_deref(), Some("Correr"));
        assert_eq!(opened.atlas_path.as_deref(), Some("movimiento.png"));
        assert_eq!(opened.atlas_catalog_asset_id.as_deref(), Some("id_atlas"));

        // Returning recovers player and position exactly; opening
        // inferred no dependency and wrote nothing.
        assert_eq!(doc.canonical_bytes(), bytes_before);
        let reopened = open_source_from_use(&doc, "player", &catalog).unwrap();
        assert_eq!(reopened, opened);

        // Unlinked sprite: same sprite resolution, no atlas follow.
        let unlinked = b05_stanley_doc(false);
        let opened_unlinked = open_source_from_use(&unlinked, "player", &catalog).unwrap();
        assert_eq!(opened_unlinked.asset_path, "stanley.png");
        assert_eq!(opened_unlinked.clip_name, None);
        assert_eq!(opened_unlinked.atlas_path, None);
        assert_eq!(opened_unlinked.atlas_catalog_asset_id, None);
    }

    #[test]
    fn b05_ui_s12_atlas_only_reference_opens_atlas_space() {
        let catalog = b05_stanley_catalog();
        let value = serde_json::json!({
            "version": "0.1", "scene_id": "muelle", "name": "El muelle",
            "entities": [{ "id": "player", "name": "Stanley", "components": [
                {"type_id": "editor.Transform2D", "values": {"translation": {"x": -270.0, "y": -116.0}}},
                {"type_id": "editor.AtlasRef", "values": {"path": "movimiento.png"}}
            ]}]
        });
        let doc: editor_model::SceneDocument =
            serde_json::from_value(value).expect("atlas fixture parses");
        let opened = open_source_from_use(&doc, "player", &catalog).unwrap();
        assert_eq!(opened.asset_path, "movimiento.png");
        assert_eq!(opened.component_type_id, "editor.AtlasRef");
        assert_eq!(opened.space, SourceSpace::Atlas);
        assert_eq!(opened.catalog_asset_id.as_deref(), Some("id_atlas"));
        assert!(!opened.dangling);
        assert_eq!(opened.position, Some((-270.0, -116.0)));
    }

    #[test]
    fn b05_ui_s12_regeneration_from_use_preserves_identity_and_traces_uses() {
        let store = b05_store();
        let catalog = b05_catalog();
        let docs = vec![
            b05_scene("muelle", "player", "textures/player.png"),
            b05_scene("sala", "player", "textures/player.png"),
        ];
        let bytes_before: Vec<_> = docs.iter().map(|d| d.canonical_bytes()).collect();
        let fp_v1 = compute_fingerprint(b"png-v1");
        let pending = PendingReimportSidecar {
            resource_ref: "textures/player.png".to_string(),
            sidecar: b05_png_sidecar(&compute_fingerprint(b"png-v2"), "textures/other.png"),
        };

        let regen = regenerate_from_use(
            &store,
            &docs[0],
            "player_id",
            &catalog,
            &pending,
            Some(&fp_v1),
        )
        .expect("regeneration from use commits");
        // Identity intact: same catalog ID and stored path before
        // and after; only frame:0 derivative went stale.
        assert_eq!(regen.opened.catalog_asset_id.as_deref(), Some("id_png_1"));
        assert_eq!(regen.reopened, regen.opened);
        assert_eq!(regen.stale_derivative_ids, vec!["frame:0".to_string()]);
        assert_eq!(
            load_sidecar(&store, "textures/player.png")
                .unwrap()
                .unwrap()
                .fingerprint,
            compute_fingerprint(b"png-v2")
        );
        // Documents untouched by opening/regenerating.
        let bytes_after: Vec<_> = docs.iter().map(|d| d.canonical_bytes()).collect();
        assert_eq!(bytes_after, bytes_before);

        // Return leg: the resource traces back to both uses with
        // player positions and the unchanged catalog identity.
        let uses = trace_resource_uses(&docs, "textures/player.png", &catalog);
        assert_eq!(uses.len(), 2);
        assert_eq!(uses[0].scene_id, "muelle");
        assert_eq!(uses[1].scene_id, "sala");
        for use_ in &uses {
            assert_eq!(use_.entity_id, "player_id");
            assert_eq!(use_.entity_name, "player");
            assert_eq!(use_.position, Some((-270.0, -116.0)));
            assert_eq!(use_.catalog_asset_id.as_deref(), Some("id_png_1"));
        }
    }

    #[test]
    fn b05_ui_s12_dangling_reference_named_regeneration_refuses() {
        let store = b05_store();
        let catalog = b05_catalog();
        let sidecar_before = store.read("textures/player.png.meta.json").unwrap();
        let doc = b05_scene("muelle", "player", "textures/ghost.png");
        let bytes_before = doc.canonical_bytes();

        // Dangling resolves as dangling (never as a valid source).
        let opened = open_source_from_use(&doc, "player_id", &catalog).unwrap();
        assert_eq!(opened.asset_path, "textures/ghost.png");
        assert!(opened.dangling);
        assert_eq!(opened.catalog_asset_id, None);
        let uses = trace_resource_uses(std::slice::from_ref(&doc), "textures/ghost.png", &catalog);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].catalog_asset_id, None);
        assert_eq!(uses[0].position, Some((-270.0, -116.0)));

        // Regeneration refuses naming the dangling reference and
        // writes nothing.
        let pending = PendingReimportSidecar {
            resource_ref: "textures/ghost.png".to_string(),
            sidecar: b05_png_sidecar(&compute_fingerprint(b"png-v2"), "textures/ghost.png"),
        };
        let err = regenerate_from_use(&store, &doc, "player_id", &catalog, &pending, None)
            .expect_err("dangling use must refuse regeneration");
        assert!(
            matches!(&err, AssetIdentityError::DanglingReference { entity_id, asset_path } if entity_id == "player_id" && asset_path == "textures/ghost.png"),
            "got: {err:?}"
        );
        assert!(err.to_string().contains("textures/ghost.png"));
        assert_eq!(
            store.read("textures/player.png.meta.json").unwrap(),
            sidecar_before
        );
        assert_eq!(doc.canonical_bytes(), bytes_before);

        // Sidecar targeting another resource than the opened one
        // also refuses before writing.
        let valid_doc = b05_scene("muelle", "player", "textures/player.png");
        let wrong = PendingReimportSidecar {
            resource_ref: "textures/other.png".to_string(),
            sidecar: b05_png_sidecar(&compute_fingerprint(b"png-v2"), "textures/other.png"),
        };
        let err = regenerate_from_use(&store, &valid_doc, "player_id", &catalog, &wrong, None)
            .expect_err("mismatched pending sidecar must refuse");
        assert!(
            matches!(&err, AssetIdentityError::ResourceMismatch { opened_path, pending_ref } if opened_path == "textures/player.png" && pending_ref == "textures/other.png"),
            "got: {err:?}"
        );
        assert_eq!(
            store.read("textures/player.png.meta.json").unwrap(),
            sidecar_before
        );

        // Unknown entity and reference-less entity stay refused.
        let err = open_source_from_use(&doc, "nope", &catalog).expect_err("unknown entity");
        assert!(
            matches!(&err, AssetIdentityError::UnknownAsset { asset_id } if asset_id == "nope"),
            "got: {err:?}"
        );
        let bare = serde_json::json!({
            "version": "0.1", "scene_id": "muelle", "name": "El muelle",
            "entities": [{ "id": "bare", "name": "Bare", "components": [
                {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}}}
            ]}]
        });
        let bare_doc: editor_model::SceneDocument =
            serde_json::from_value(bare).expect("bare fixture parses");
        let err = open_source_from_use(&bare_doc, "bare", &catalog)
            .expect_err("reference-less entity must refuse");
        assert!(
            matches!(&err, AssetIdentityError::UnknownAsset { asset_id } if asset_id == "bare"),
            "got: {err:?}"
        );
    }

    fn b05_atlas_source(id: &str, hash: &str) -> editor_model::atlas::AtlasSource {
        let mut source =
            editor_model::atlas::AtlasSource::new(editor_model::ids::StableId::new(id), 16, 16);
        source.content_hash = hash.to_string();
        source
    }

    #[test]
    fn b05_ac4_repack_after_insert_at_beginning_remaps_by_content() {
        let mut state = editor_model::atlas::AtlasStudioState::new();
        state
            .add_source(b05_atlas_source("sprite_studio#frame-0", "hash-a"))
            .unwrap();
        state
            .add_source(b05_atlas_source("sprite_studio#frame-1", "hash-b"))
            .unwrap();
        state.repack().unwrap();

        // Sprite gained a cell at the beginning: index-derived IDs shift.
        let new_sources = vec![
            b05_atlas_source("sprite_studio#frame-0", "hash-x"),
            b05_atlas_source("sprite_studio#frame-1", "hash-a"),
            b05_atlas_source("sprite_studio#frame-2", "hash-b"),
        ];
        let outcome = apply_guarded_repack(&mut state, new_sources).expect("repack");
        let remapped: Vec<(String, String)> = outcome
            .correspondences
            .iter()
            .filter(|c| c.kind == CorrespondenceKind::RemappedByContent)
            .map(|c| {
                (
                    c.old_source_id.as_ref().unwrap().to_string(),
                    c.new_source_id.as_ref().unwrap().to_string(),
                )
            })
            .collect();
        assert_eq!(
            remapped,
            vec![
                (
                    "sprite_studio#frame-0".to_string(),
                    "sprite_studio#frame-1".to_string()
                ),
                (
                    "sprite_studio#frame-1".to_string(),
                    "sprite_studio#frame-2".to_string()
                ),
            ]
        );
        assert!(outcome.correspondences.iter().any(|c| {
            c.kind == CorrespondenceKind::Added
                && c.new_source_id.as_ref().unwrap().as_str() == "sprite_studio#frame-0"
        }));
        let plan = state.plan.as_ref().expect("plan published");
        assert_eq!(plan.fingerprint, outcome.plan_fingerprint);
        let mut plan_ids: Vec<String> = plan.frames.iter().map(|f| f.id.to_string()).collect();
        plan_ids.sort();
        assert_eq!(plan_ids.len(), 3);
        // Every non-preserved placement was reported invalidated.
        assert_eq!(outcome.invalidated_new_ids.len(), 3);
    }

    #[test]
    fn b05_ac4_ambiguous_identical_drawings_stop_repack_and_keep_plan() {
        let mut state = editor_model::atlas::AtlasStudioState::new();
        state
            .add_source(b05_atlas_source("sprite_studio#frame-0", "hash-same"))
            .unwrap();
        state
            .add_source(b05_atlas_source("sprite_studio#frame-1", "hash-same"))
            .unwrap();
        state.repack().unwrap();
        let plan_before = state.plan.clone().expect("plan");
        let sources_before = state.sources.clone();

        let new_sources = vec![
            b05_atlas_source("sprite_studio#frame-0", "hash-x"),
            b05_atlas_source("sprite_studio#frame-1", "hash-same"),
            b05_atlas_source("sprite_studio#frame-2", "hash-same"),
        ];
        let err = apply_guarded_repack(&mut state, new_sources)
            .expect_err("two identical drawings: correspondence is ambiguous");
        assert!(
            matches!(&err, AssetIdentityError::AmbiguousCorrespondence { content_hash, old_ids, new_ids }
                if content_hash == "hash-same"
                    && old_ids == &vec!["sprite_studio#frame-0".to_string(), "sprite_studio#frame-1".to_string()]
                    && new_ids == &vec!["sprite_studio#frame-1".to_string(), "sprite_studio#frame-2".to_string()]),
            "both ambiguous correspondences named, got: {err:?}"
        );
        assert!(err.to_string().contains("sprite_studio#frame-0"));
        assert!(err.to_string().contains("sprite_studio#frame-2"));
        // Operation stopped: sources and published plan untouched.
        assert_eq!(state.sources, sources_before);
        assert_eq!(
            state.plan.as_ref().unwrap().fingerprint,
            plan_before.fingerprint
        );
    }
}
