//! Runtime Preview Inspector data model.
//!
//! Surfaces metrics and provenance of the Bevy preview world to the JS-side
//! inspector without leaking Bevy Entity IDs into the editor-owned model.
//! Per ADR-0006 §Capability 6 question "What runtime data can be exposed
//! without leaking Bevy Entity IDs into the editor model?", this module is
//! editor-owned: payloads reference `StableId`, `LocalId`, and `AssetReference`
//! only.

use editor_model::RuntimeSessionPort;
use std::cell::RefCell;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::document::StableId;
use crate::scene_asset::{AssetReference, LocalId};

/// Live preview metrics: frames per second, last frame time in milliseconds,
/// number of times the preview world has been rebuilt, and runtime-facing
/// warnings (TASK-124).
///
/// Contract with the frontend (`PreviewMetrics` in `services/scene-assets.ts`,
/// rendered by `RuntimePreviewInspector` as `.rpi-warnings`): `warnings` is a
/// list of human-readable strings, one per active runtime warning. The
/// producer populates it at rebuild time from the Sprite2D image-resolution
/// diagnostics (`preview_runtime::SpriteDiagnostics::warnings`, TASK-411):
/// a Sprite2D
/// whose referenced image asset is missing/undecodable yields one warning
/// naming the asset. `#[serde(default)]` keeps previously stored session
/// JSON (without the field) deserializable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreviewMetrics {
    pub fps: f32,
    pub frame_time_ms: f32,
    pub rebuild_count: u32,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// TASK-571: shared-runtime match outcome wire name
    /// (`playing`/`win`/`lose_hazard`/`lose_enemy`, same strings
    /// `play-scene` prints), published by the preview Play systems
    /// from `gameplay_runtime::MatchState`. Defaults to `playing`
    /// for metrics stored before this field existed.
    #[serde(default = "default_match_outcome")]
    pub match_outcome: String,
    /// TASK-571: pickups collected in the current Play session.
    #[serde(default)]
    pub match_score: u32,
    /// TASK-571: pickups captured by the Play-enter match reset.
    #[serde(default)]
    pub match_total_pickups: u32,
    /// TASK-614: match tick at which `match_outcome` latched
    /// terminal (`MatchState::outcome_tick`), published with the
    /// outcome so the Inspector and the agentic RESULT line
    /// (play-scene `ticks=`) name the same motive and tick.
    /// `None` while playing / before any terminal outcome.
    #[serde(default)]
    pub match_outcome_tick: Option<u64>,
}

fn default_match_outcome() -> String {
    "playing".to_string()
}

impl Default for PreviewMetrics {
    fn default() -> Self {
        Self {
            fps: 0.0,
            frame_time_ms: 0.0,
            rebuild_count: 0,
            warnings: Vec::new(),
            match_outcome: default_match_outcome(),
            match_score: 0,
            match_total_pickups: 0,
            match_outcome_tick: None,
        }
    }
}

/// One entry in the preview entity mapping list.
///
/// The payload is `StableId`-only on the editor side. No Bevy Entity ID is
/// exposed. The Bevy world maps these `StableId`s to its own Entity at
/// projection time, but that mapping is internal to the runtime and is not
/// surfaced to JS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreviewMappingEntry {
    pub stable_id: StableId,
    pub local_id: LocalId,
    pub asset_ref: AssetReference,
    pub component_count: usize,
}

/// Per-instance provenance detail returned by `get_preview_provenance_wasm`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreviewProvenance {
    pub stable_id: StableId,
    pub local_id: LocalId,
    pub asset_ref: AssetReference,
    pub components: Vec<crate::schema::ComponentTypeId>,
    pub is_from_instance: bool,
    /// §6: Causality edges — typed provenance links to other editor entities.
    pub causality_edges: Vec<crate::CausalityEdge>,
}

// ─────────────────────────────────────────────────────────────────────────────
// Thread-locals (fallback for tests without an EditorSession)
// ─────────────────────────────────────────────────────────────────────────────
//
// H2.5 Block E: these thread_locals are now the FALLBACK path for the
// session-owned `EditorSession.preview_inspector.{metrics, mapping,
// provenance}` fields. The canonical owner is the session (per
// ADR-0052). Production callers go through the session first; this
// thread_local only serves legacy tests that don't install a session.
//
// Pattern precedent: Block A2 ActuatorBus, v0.90 PR2
// `record_rebuild_cause` / `stamp_provenance`. See
// `docs/architecture/state-ownership-matrix.md` § H2.5 for the
// migration ledger.

thread_local! {
    /// Live preview metrics fallback. Updated by `emit_events` (FPS) and
    /// `rebuild_preview_world` (rebuild_count) when no session is
    /// installed. Production path is `EditorSession.preview_inspector.metrics`.
    static PREVIEW_METRICS_FALLBACK: RefCell<PreviewMetrics> =
        const { RefCell::new(PreviewMetrics {
            fps: 0.0,
            frame_time_ms: 0.0,
            rebuild_count: 0,
            warnings: Vec::new(),
            match_outcome: String::new(),
            match_score: 0,
            match_total_pickups: 0,
            match_outcome_tick: None,
        }) };

    /// Per-instance preview mapping list fallback. Replaced atomically on
    /// each `rebuild_preview_world` call when no session is installed.
    /// Production path is `EditorSession.preview_inspector.mapping`.
    static PREVIEW_MAPPING_FALLBACK: RefCell<Vec<PreviewMappingEntry>> = const { RefCell::new(Vec::new()) };

    /// Per-instance provenance details fallback. Replaced atomically on
    /// each `rebuild_preview_world` call when no session is installed.
    /// Production path is `EditorSession.preview_inspector.provenance`.
    static PREVIEW_PROVENANCE_FALLBACK: RefCell<BTreeMap<StableId, PreviewProvenance>> =
        const { RefCell::new(BTreeMap::new()) };

    /// TASK-788 fallback for the per-tick Play inspection snapshot
    /// (bare test apps without an installed session). Production
    /// path is `EditorSession.preview_inspector.play_tick_inspection`.
    static PLAY_TICK_INSPECTION_FALLBACK: RefCell<serde_json::Value> =
        const { RefCell::new(serde_json::Value::Null) };

    // v0.90 PR2: `LAST_REBUILD_CAUSE` and `PENDING_CAUSALITY_EDGES` thread_locals
    // are removed. Both now live canonically in `EditorSession` (via the
    // `EditorSessionPort` trait), reached from `editor-bevy` Bevy systems
    // through `crate::ports_bridge::with_runtime_mut`. ADR-0052 ratifies this
    // transition; the dual-write stance from v0.89 (thread_local + session
    // field) is collapsed to a single owner.
}

/// Replace the live preview metrics. Called by `emit_events` and on rebuild.
///
/// H2.5 Block E: writes through `crate::ports_bridge::with_runtime_mut`
/// to `EditorSession::preview_inspector.metrics`. Falls back to
/// `PREVIEW_METRICS_FALLBACK` when no session is installed (legacy
/// tests). Returns silently if both paths are unavailable.
pub fn set_metrics(metrics: PreviewMetrics) {
    let payload =
        serde_json::to_value(&metrics).expect("PreviewMetrics serializes (round-trip tested)");
    let written = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.preview_inspector_mut().metrics = payload;
    })
    .is_some();
    if !written {
        PREVIEW_METRICS_FALLBACK.with(|m| *m.borrow_mut() = metrics);
    }
}

/// Increment the rebuild counter and return the new value.
///
/// H2.5 Block E: reads+mutates `EditorSession::preview_inspector.metrics`
/// via the session; falls back to `PREVIEW_METRICS_FALLBACK` when no
/// session is installed.
pub fn increment_rebuild_count() -> u32 {
    let via_session = crate::ports_bridge::with_runtime_mut(|sess| {
        let pi = sess.preview_inspector_mut();
        let mut m: PreviewMetrics = serde_json::from_value(pi.metrics.clone()).unwrap_or_default();
        m.rebuild_count = m.rebuild_count.saturating_add(1);
        pi.metrics =
            serde_json::to_value(&m).expect("PreviewMetrics serializes (round-trip tested)");
        m.rebuild_count
    });
    if let Some(n) = via_session {
        return n;
    }
    PREVIEW_METRICS_FALLBACK.with(|m| {
        let mut m = m.borrow_mut();
        m.rebuild_count = m.rebuild_count.saturating_add(1);
        m.rebuild_count
    })
}

/// Replace the runtime-facing warnings on the live preview metrics,
/// preserving fps/frame_time/rebuild_count (TASK-124).
///
/// Mirrors [`increment_rebuild_count`]: read+mutate
/// `EditorSession::preview_inspector.metrics` via the session; fall back to
/// `PREVIEW_METRICS_FALLBACK` when no session is installed. Called by
/// `push_preview_inspector_state` at the end of every preview rebuild with
/// the warnings derived from the current Sprite2D image diagnostics.
pub fn set_warnings(warnings: Vec<String>) {
    let via_session = crate::ports_bridge::with_runtime_mut(|sess| {
        let pi = sess.preview_inspector_mut();
        let mut m: PreviewMetrics = serde_json::from_value(pi.metrics.clone()).unwrap_or_default();
        // Clone: the owned Vec is still needed by the fallback path below
        // when no session is installed (the closure is not called then).
        m.warnings = warnings.clone();
        pi.metrics =
            serde_json::to_value(&m).expect("PreviewMetrics serializes (round-trip tested)");
    });
    if via_session.is_some() {
        return;
    }
    PREVIEW_METRICS_FALLBACK.with(|m| {
        m.borrow_mut().warnings = warnings;
    });
}

/// Publish the shared-runtime match state (TASK-571) onto the live
/// preview metrics, preserving fps/frame_time/rebuild_count/warnings.
/// Called by the preview Play systems when the published tuple
/// changes (Play-enter reset and each outcome/score transition).
pub fn set_match_state(outcome: &str, score: u32, total_pickups: u32) {
    publish_match_state(outcome, score, total_pickups, None, false);
}

/// Publish the match tuple with its terminal tick (TASK-614):
/// the Inspector motive + tick pair is the same pair the agentic
/// RESULT line prints from `MatchState` (`outcome` +
/// `outcome_tick`), so both observers name one defeat.
pub fn set_match_state_with_tick(
    outcome: &str,
    score: u32,
    total_pickups: u32,
    outcome_tick: Option<u64>,
) {
    publish_match_state(outcome, score, total_pickups, outcome_tick, true);
}

fn publish_match_state(
    outcome: &str,
    score: u32,
    total_pickups: u32,
    outcome_tick: Option<u64>,
    stamp_tick: bool,
) {
    let via_session = crate::ports_bridge::with_runtime_mut(|sess| {
        let pi = sess.preview_inspector_mut();
        let mut m: PreviewMetrics = serde_json::from_value(pi.metrics.clone()).unwrap_or_default();
        m.match_outcome = outcome.to_string();
        m.match_score = score;
        m.match_total_pickups = total_pickups;
        if stamp_tick {
            m.match_outcome_tick = outcome_tick;
        }
        pi.metrics =
            serde_json::to_value(&m).expect("PreviewMetrics serializes (round-trip tested)");
    });
    if via_session.is_some() {
        return;
    }
    PREVIEW_METRICS_FALLBACK.with(|m| {
        let mut m = m.borrow_mut();
        m.match_outcome = outcome.to_string();
        m.match_score = score;
        m.match_total_pickups = total_pickups;
        if stamp_tick {
            m.match_outcome_tick = outcome_tick;
        }
    });
}

/// Replace the live preview mapping list.
///
/// H2.5 Block E: writes through `crate::ports_bridge::with_runtime_mut`
/// to `EditorSession::preview_inspector.mapping`. Falls back to
/// `PREVIEW_MAPPING_FALLBACK` when no session is installed.
pub fn set_mapping(entries: Vec<PreviewMappingEntry>) {
    let payload: Vec<serde_json::Value> = entries
        .iter()
        .map(|e| serde_json::to_value(e).expect("PreviewMappingEntry serializes"))
        .collect();
    let written = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.preview_inspector_mut().mapping = payload;
    })
    .is_some();
    if !written {
        PREVIEW_MAPPING_FALLBACK.with(|m| *m.borrow_mut() = entries);
    }
}

/// Replace the live preview provenance map.
///
/// H2.5 Block E: writes through `crate::ports_bridge::with_runtime_mut`
/// to `EditorSession::preview_inspector.provenance`. Falls back to
/// `PREVIEW_PROVENANCE_FALLBACK` when no session is installed.
pub fn set_provenance(entries: BTreeMap<StableId, PreviewProvenance>) {
    let payload: std::collections::BTreeMap<String, serde_json::Value> = entries
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().to_string(),
                serde_json::to_value(v).expect("PreviewProvenance serializes"),
            )
        })
        .collect();
    let written = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.preview_inspector_mut().provenance = payload;
    })
    .is_some();
    if !written {
        PREVIEW_PROVENANCE_FALLBACK.with(|p| *p.borrow_mut() = entries);
    }
}

/// Read the live preview metrics (cloned).
///
/// H2.5 Block E: reads from `EditorSession::preview_inspector.metrics`
/// when a session is installed; falls back to
/// `PREVIEW_METRICS_FALLBACK` otherwise. Returns `Default::default()`
/// if the session metric cannot be deserialized (treat as empty).
pub fn get_metrics() -> PreviewMetrics {
    if let Some(v) =
        crate::ports_bridge::with_runtime_mut(|sess| sess.preview_inspector_mut().metrics.clone())
    {
        return serde_json::from_value(v).unwrap_or_default();
    }
    PREVIEW_METRICS_FALLBACK.with(|m| m.borrow().clone())
}

/// Read the live preview mapping (cloned).
///
/// H2.5 Block E: reads from `EditorSession::preview_inspector.mapping`
/// when a session is installed; falls back to
/// `PREVIEW_MAPPING_FALLBACK` otherwise. Entries that fail
/// deserialization are skipped (preserves the others).
pub fn get_mapping() -> Vec<PreviewMappingEntry> {
    if let Some(arr) =
        crate::ports_bridge::with_runtime_mut(|sess| sess.preview_inspector_mut().mapping.clone())
    {
        return arr
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();
    }
    PREVIEW_MAPPING_FALLBACK.with(|m| m.borrow().clone())
}

/// Read the live preview provenance for a single `StableId`. Returns `None` if
/// no entry is found.
///
/// H2.5 Block E: reads from
/// `EditorSession::preview_inspector.provenance[stable_id]` when a
/// session is installed; falls back to `PREVIEW_PROVENANCE_FALLBACK`
/// otherwise. The session map is keyed by the inner `String` of
/// `StableId` (ADR-0049 Phase 1); the conversion is safe because both
/// `editor_model::StableId` and `editor_bevy::StableId` wrap the same
/// `String`.
pub fn get_provenance(stable_id: &str) -> Option<PreviewProvenance> {
    let sid_str = stable_id.to_string();
    if let Some(map) = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.preview_inspector_mut().provenance.clone()
    }) {
        return map
            .get(&sid_str)
            .and_then(|v| serde_json::from_value(v.clone()).ok());
    }
    PREVIEW_PROVENANCE_FALLBACK.with(|p| p.borrow().get(&StableId::new(stable_id)).cloned())
}

/// Publish the per-tick Play inspection snapshot (TASK-788): the
/// frame-end snapshot of the live attempt (tick, actor, camera,
/// held input, resources). Session-first like the getters above;
/// falls back to the thread-local for bare test apps. Transient
/// runtime data only — the authored document is never written here.
pub fn set_play_tick_inspection(snapshot: serde_json::Value) {
    let written = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.preview_inspector_mut().play_tick_inspection = snapshot.clone();
    })
    .is_some();
    if !written {
        PLAY_TICK_INSPECTION_FALLBACK.with(|s| *s.borrow_mut() = snapshot);
    }
}

/// Read the last published per-tick Play inspection snapshot
/// (TASK-788), or `Value::Null` when no attempt has published one.
pub fn get_play_tick_inspection() -> serde_json::Value {
    if let Some(v) =
        crate::ports_bridge::with_runtime_mut(|sess| sess.preview_inspector_mut().play_tick_inspection.clone())
    {
        if !v.is_null() {
            return v;
        }
    }
    PLAY_TICK_INSPECTION_FALLBACK.with(|s| s.borrow().clone())
}

// ─── §6 RebuildCause (v0.90 PR2: migrated to EditorSession via EditorSessionPort) ──

/// Record a rebuild cause (§6). Called by `rebuild_preview_world` and
/// `process_commands` (legacy sprite-move) to stamp the last trigger.
///
/// v0.90 PR2: writes through `crate::ports_bridge::with_runtime_mut` to
/// `EditorSession::preview_inspector.last_rebuild_cause` (the canonical
/// owner per ADR-0052). Returns silently if the session is not yet
/// initialized (Bevy systems may run before `init_project_store` in tests).
pub fn record_rebuild_cause(cause: crate::RebuildCause) {
    let _ = crate::ports_bridge::with_runtime_mut(|sess| {
        *sess.last_rebuild_cause_mut() = Some(cause);
    });
}

/// Read the last recorded rebuild cause, if any.
///
/// v0.90 PR2: reads from the session via `EditorSessionPort`. Returns
/// `None` if the session is not yet initialized.
pub fn last_rebuild_cause() -> Option<crate::RebuildCause> {
    crate::ports_bridge::with_runtime_mut(|sess| sess.last_rebuild_cause_mut().clone()).flatten()
}

// ─── §6 CausalityEdge (v0.90 PR2: migrated to EditorSession via EditorSessionPort) ──

/// Record a [`CausalityEdge`] to be attached to a [`PreviewProvenance`] entry.
///
/// v0.90 PR2: writes through `crate::ports_bridge::with_runtime_mut` to
/// `EditorSession::pending_causality_edges`. The edges are drained and
/// applied to `PREVIEW_PROVENANCE` by `apply_pending_causality_edges` at
/// the end of a preview rebuild.
pub fn stamp_provenance(stable_id: StableId, edge: crate::CausalityEdge) {
    // Convert editor_bevy::StableId to editor_model::StableId via From impl
    // (ADR-0049 Phase 1: canonical type lives in editor_model).
    let model_sid: editor_model::StableId = stable_id.into();
    let _ = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.pending_causality_edges_mut()
            .entry(model_sid)
            .or_insert_with(Vec::new)
            .push(edge);
    });
}

/// Apply all pending causality edges to `PREVIEW_PROVENANCE`.
///
/// Called at the end of `push_preview_inspector_state` so that edges recorded
/// during logic evaluation are attached to the correct provenance entries.
///
/// v0.90 PR2: drains from `EditorSession::pending_causality_edges` instead
/// of the removed `PENDING_CAUSALITY_EDGES` thread_local. The map keys are
/// `editor_model::StableId`; the existing `PREVIEW_PROVENANCE` map keys are
/// `document::StableId` (the editor-bevy mirror). The conversion via `.0` is
/// safe because the inner `String` representation is identical.
///
/// H2.5 Block E: writes through `set_provenance` so the dual-write
/// fallback path applies (session-first, then `PREVIEW_PROVENANCE_FALLBACK`).
pub fn apply_pending_causality_edges() {
    // Drain the pending map from the session.
    let pending_map: BTreeMap<editor_model::StableId, Vec<crate::CausalityEdge>> =
        match crate::ports_bridge::with_runtime_mut(|sess| {
            std::mem::take(sess.pending_causality_edges_mut())
        }) {
            Some(m) => m,
            None => return,
        };
    // Apply edges to provenance entries, then write back via set_provenance
    // (which respects the session-first/fallback dual-write contract).
    if pending_map.is_empty() {
        return;
    }
    // Read current provenance (session-first, fallback via the getters above).
    let mut current = get_provenance_map_for_internal_write();
    for (model_sid, edges) in pending_map {
        let sid: StableId = model_sid.into();
        if let Some(entry) = current.get_mut(&sid) {
            entry.causality_edges.extend(edges);
        }
    }
    set_provenance(current);
}

/// Internal helper for `apply_pending_causality_edges`: read the full
/// provenance map directly (without re-serializing through JSON),
/// preferring the session when installed and falling back to
/// `PREVIEW_PROVENANCE_FALLBACK`. Mirrors `get_provenance` but returns
/// the whole map instead of a single entry.
fn get_provenance_map_for_internal_write() -> BTreeMap<StableId, PreviewProvenance> {
    if let Some(map) = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.preview_inspector_mut().provenance.clone()
    }) {
        let mut out = BTreeMap::new();
        for (k, v) in map {
            if let Ok(entry) = serde_json::from_value::<PreviewProvenance>(v) {
                out.insert(StableId::new(k), entry);
            }
        }
        return out;
    }
    PREVIEW_PROVENANCE_FALLBACK.with(|p| p.borrow().clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_entry(id: &str, local: &str) -> PreviewMappingEntry {
        PreviewMappingEntry {
            stable_id: StableId::new(id),
            local_id: LocalId::new(local),
            asset_ref: AssetReference::new("assets/test"),
            component_count: 3,
        }
    }

    #[test]
    fn metrics_round_trip() {
        let m = PreviewMetrics {
            fps: 60.0,
            frame_time_ms: 16.6,
            rebuild_count: 5,
            warnings: vec!["Sprite2D asset 'ghost.png' could not be loaded".to_string()],
            match_outcome: "win".to_string(),
            match_score: 3,
            match_total_pickups: 3,
            match_outcome_tick: Some(21),
        };
        let json = serde_json::to_string(&m).unwrap();
        let rt: PreviewMetrics = serde_json::from_str(&json).unwrap();
        assert_eq!(rt, m);
    }

    #[test]
    fn metrics_without_warnings_field_deserialize_with_default() {
        // TASK-124: session JSON stored before the warnings field existed
        // must still deserialize (warnings defaults to empty).
        let legacy = r#"{"fps":60.0,"frame_time_ms":16.6,"rebuild_count":5}"#;
        let m: PreviewMetrics = serde_json::from_str(legacy).unwrap();
        assert_eq!(m.rebuild_count, 5);
        assert!(m.warnings.is_empty());
    }

    #[test]
    fn mapping_round_trip() {
        let entries = vec![test_entry("inst_1", "root"), test_entry("inst_2", "weapon")];
        let json = serde_json::to_string(&entries).unwrap();
        let rt: Vec<PreviewMappingEntry> = serde_json::from_str(&json).unwrap();
        assert_eq!(rt, entries);
    }

    #[test]
    fn mapping_contains_no_bevy_entity_id_field() {
        // Defense-in-depth: the serialized JSON must not include any Bevy Entity
        // identifier. We assert by checking that no `bevy_entity`, `entity_id`,
        // or similar field names appear.
        let entries = vec![test_entry("inst_1", "root")];
        let value: serde_json::Value = serde_json::to_value(&entries).unwrap();
        let serialized = serde_json::to_string(&value).unwrap();
        assert!(
            !serialized.contains("bevy_entity"),
            "found Bevy Entity id leak"
        );
        assert!(!serialized.contains("entity_id"), "found entity id leak");
    }
}
