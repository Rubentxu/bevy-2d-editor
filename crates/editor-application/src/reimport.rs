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
}
