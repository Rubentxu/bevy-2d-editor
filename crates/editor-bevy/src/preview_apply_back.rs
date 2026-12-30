//! Runtime baseline/delta reading and apply-back eligibility for
//! Preview (TASK-743, R26-b28).
//!
//! Extracted from `preview_runtime` (R26-b28): capturing the
//! PlayModeEnter baselines, computing the observed runtime deltas
//! on PlayModeExit and deriving each delta's apply-back eligibility
//! had a different owner than spawning/executing the world
//! (`preview_rebuild`, TASK-742) and the attempt lifecycle
//! (`preview_attempt_session`, TASK-658) that drive them.
//!
//! This private submodule — registered by `preview_runtime` via
//! `#[path]` so the crate root stays untouched — owns that
//! reading/comparison seam:
//!
//! - baseline reading: `capture_baselines_from_scene_doc`
//!   (synchronous, document-projected, for the WASM enter path)
//!   and `capture_tunable_baselines_internal` (ECS query at load
//!   completion, written to the session);
//! - delta computation: `compute_runtime_deltas_internal` plus
//!   the recursive field-level `diff_recursive`;
//! - eligibility policy: `is_eligible_for_apply_back`, derived
//!   from the schema registry's `ApplyBackPolicy` (ADR-0050 /
//!   ADR-0042; `Never` records an ineligible delta as diagnostic,
//!   unknown types fall back to eligible).
//!
//! Authority is deliberately NOT duplicated here (TASK-743 AC1):
//! baselines and the delta buffer stay owned solely by
//! `EditorSession` (`tunable_baselines` / `runtime_delta_buffer`,
//! reached through `crate::ports_bridge::with_session_mut` / the
//! composition root); the authored document is only read
//! (`snapshot_active_doc` + `project_instances`), never mutated;
//! and no ChangeSet is built here — the eligible-delta ->
//! `UpdateComponent` op recorrido stays in
//! `editor-wasm::create_apply_back_change_set_wasm` on top of the
//! session-owned pending-change-set authority. `EditorComponent`
//! (the ECS carrier read here) stays in `preview_runtime`, where
//! spawn/rebuild inserts it. `preview_runtime` re-exports the
//! public names, so `preview_runtime::` paths, WASM contracts and
//! Enter/Exit ordering (deltas computed before transform restore
//! in `preview_attempt_session`) are unchanged.

use bevy::prelude::*;

use crate::SceneInstanceChild;

use super::EditorComponent;

// ─────────────────────────────────────────────────────────────────────────────
// Baseline capture + delta computation + eligibility (TASK-743)
// ─────────────────────────────────────────────────────────────────────────────

/// Discard every pending runtime delta without applying any of
/// them (TASK-788 AC3: cancelling the apply-back preserves the
/// authored document). The document is only ever read by this
/// seam, so dropping the session-owned buffer is the whole
/// cancel: no ChangeSet is built and nothing is mutated.
/// Returns how many deltas were dropped.
pub fn discard_runtime_deltas() -> usize {
    crate::ports_bridge::with_session_mut(|sess| {
        let buffer = sess.runtime_delta_buffer_mut();
        let dropped = buffer.len();
        buffer.clear();
        dropped
    })
    .unwrap_or(0)
}

/// Capture tunable baselines synchronously from `SCENE_DOC`.
///
/// This function reads the current scene document and uses `project_instances`
/// to derive baseline values WITHOUT needing a Bevy world / query. It can be
/// called from `enter_play_mode` in `wasm.rs` before setting the
/// `PlayModeRequest`, ensuring baselines are available immediately.
///
/// Returns a JSON string: `BTreeMap<String, serde_json::Value>` keyed by
/// `stable_id`.
pub fn capture_baselines_from_scene_doc() -> String {
    use crate::instance_projection::project_instances;
    use crate::state::with_asset_body_cache;
    use std::collections::BTreeMap;

    let doc = crate::scene_session::snapshot_active_doc();
    let doc = match doc {
        Some(d) => d,
        None => return String::new(),
    };

    let resolver = |asset_ref: &crate::scene_asset::AssetReference| -> Option<crate::scene_asset::SceneAssetDocument> {
        with_asset_body_cache(|cache| cache.get(asset_ref.as_str()).cloned())
    };

    let projected = project_instances(&doc, &resolver);
    let mut baselines: BTreeMap<String, serde_json::Value> = BTreeMap::new();

    for preview in projected {
        let mut merged = serde_json::Map::new();
        for comp in &preview.component_values {
            if let Some(obj) = comp.values.as_object() {
                let nested: serde_json::Map<String, serde_json::Value> =
                    obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                merged.insert(
                    comp.type_id.as_str().to_string(),
                    serde_json::Value::Object(nested),
                );
            }
        }
        baselines.insert(
            preview.stable_id.as_str().to_string(),
            serde_json::Value::Object(merged),
        );
    }

    serde_json::to_string(&baselines).unwrap_or_default()
}

/// Internal helper — captures baselines from the given query (avoid generic in Bevy system).
///
/// v0.90 PR1: writes to `EditorSession.tunable_baselines` (canonical owner) via
/// the `EditorSessionPort` trait. The session is the single source of truth
/// for the apply-back pipeline. The `TUNABLE BASELINES (legacy)` thread_local is also
/// updated as a secondary read cache (kept for backward compat with the
/// `get_tunable_baselines_wasm` export; can be removed in v0.91).
pub(crate) fn capture_tunable_baselines_internal(
    editor_components: &Query<(&EditorComponent, &SceneInstanceChild)>,
    root: Option<&editor_model::ports::CompositionRoot>,
) {
    use std::collections::BTreeMap;

    let mut baselines: BTreeMap<String, serde_json::Value> = BTreeMap::new();

    for (editor_comp, instance_child) in editor_components.iter() {
        let key = instance_child.instance_id.as_str().to_string();
        baselines.insert(key, editor_comp.0.values.clone());
    }

    // v0.90 PR3: write ONLY to the session (single source of truth).
    // The TUNABLE BASELINES (legacy) thread_local has been removed; the
    // session is the canonical owner (per ADR-0031).
    let _ = root
        .and_then(|r| r.with_session_mut(|sess| *sess.tunable_baselines_mut() = baselines.clone()))
        .or_else(|| {
            crate::ports_bridge::with_session_mut(|sess| {
                *sess.tunable_baselines_mut() = baselines;
            })
        });
}

/// v0.91 PR1: derive `apply_back_eligible` from the schema's `ApplyBackPolicy`
/// (ADR-0050 / ADR-0042). A delta is eligible only when the schema's policy
/// is NOT `Never`. Schemas with `ExplicitOnly` or `Tunable` produce eligible
/// deltas; schemas with `Never` produce deltas that the ApplyBackPanel will
/// filter out (the "Never policy records no delta" scenario in spec §3).
///
/// Falls back to `true` (eligible) if the schema is not registered —
/// conservative default to avoid silently dropping deltas for unknown
/// component types.
fn is_eligible_for_apply_back(component_type_id: &str) -> bool {
    use crate::ApplyBackPolicy;
    crate::schema::get_schema(component_type_id)
        .map(|schema| !matches!(schema.apply_back, ApplyBackPolicy::Never))
        .unwrap_or(true)
}

/// Recursive field-level diff. Emits one `RuntimeDelta` per leaf key whose
/// value differs from the current (or that is missing in current).
fn diff_recursive(
    instance_id: &str,
    component_type_id: &str,
    field_path: &str,
    baseline: &serde_json::Value,
    current: Option<&serde_json::Value>,
    now_ms: u64,
    out: &mut Vec<editor_model::RuntimeDelta>,
) {
    match (baseline, current) {
        // Both are objects → recurse into the keys.
        (serde_json::Value::Object(b), Some(serde_json::Value::Object(c))) => {
            for (k, v) in b {
                let nested_path = format!("{field_path}.{k}");
                let cur = c.get(k);
                diff_recursive(
                    instance_id,
                    component_type_id,
                    &nested_path,
                    v,
                    cur,
                    now_ms,
                    out,
                );
            }
            // Keys present in current but not in baseline → runtime-only changes,
            // not part of the apply-back delta stream (we report baseline→current
            // only). The user can still edit them in the editor.
        }
        // Baseline is an object, current is not (e.g. was removed) → one delta
        // for the whole path.
        (serde_json::Value::Object(_), Some(other)) => {
            out.push(editor_model::RuntimeDelta {
                instance_id: instance_id.to_string(),
                target_local_id: String::new(),
                component_type_id: crate::schema::ComponentTypeId::new(component_type_id),
                field_path: field_path.to_string(),
                baseline_value: baseline.clone(),
                runtime_value: other.clone(),
                captured_at_ms: now_ms,
                apply_back_eligible: is_eligible_for_apply_back(component_type_id),
            });
        }
        // Leaf values: compare and emit delta on difference.
        _ => {
            if Some(baseline) != current {
                out.push(editor_model::RuntimeDelta {
                    instance_id: instance_id.to_string(),
                    target_local_id: String::new(),
                    component_type_id: crate::schema::ComponentTypeId::new(component_type_id),
                    field_path: field_path.to_string(),
                    baseline_value: baseline.clone(),
                    runtime_value: current.cloned().unwrap_or(serde_json::Value::Null),
                    captured_at_ms: now_ms,
                    apply_back_eligible: is_eligible_for_apply_back(component_type_id),
                });
            }
        }
    }
}

/// Compute runtime deltas (v0.90 PR1) — pure function for testability.
///
/// Compares the baselines captured at `PlayModeEnter` (in
/// `EditorSession.tunable_baselines`) against the current `EditorComponent`
/// values from the Bevy query, and appends a `RuntimeDelta` to
/// `EditorSession.runtime_delta_buffer` for every instance whose values
/// changed.
///
/// The runtime getter `current_values` is a closure that maps an instance id
/// to its current `ComponentInstance` (typically queried from Bevy ECS). The
/// function does NOT depend on Bevy ECS directly — only the closure does —
/// which makes it testable from `crates/editor-application/tests/` without
/// spinning up a Bevy App.
///
/// The `apply_back_eligible` field on each delta is set to `true` for any
/// field whose baseline differs from the current value. (Field-level
/// diff granularity is a v0.91 follow-up; v0.90 PR1 emits one delta per
/// instance with `field_path = "*"`.)
///
/// Returns the number of deltas appended.
pub fn compute_runtime_deltas_internal<F>(current_values: F, now_ms: u64) -> usize
where
    F: Fn(&str) -> Option<crate::document::ComponentInstance>,
{
    use crate::document::ComponentInstance;

    // Snapshot the baselines out of the session (release the lock before
    // taking the runtime values).
    let baselines: std::collections::BTreeMap<String, serde_json::Value> =
        match crate::ports_bridge::with_session_mut(|sess| sess.tunable_baselines_mut().clone()) {
            Some(b) => b,
            None => return 0,
        };

    let mut deltas: Vec<editor_model::RuntimeDelta> = Vec::new();

    for (instance_id, baseline_value) in &baselines {
        let current = current_values(instance_id);
        let (current_obj, baseline_obj) = match (current, baseline_value.as_object()) {
            (Some(c), Some(b)) => (c.values, b.clone()),
            _ => continue,
        };

        // Field-level diff (recursive). Each component at the top level is
        // keyed by component_type_id. Nested fields are walked recursively:
        // e.g. {"editor.Transform2D": {"translation": {"x": 10.0, "y": 5.0}}}
        // emits one delta per leaf key (e.g. "translation.x", "translation.y")
        // when the value differs from the current.
        for (component_type_id, baseline_comp_value) in &baseline_obj {
            let baseline_comp = match baseline_comp_value.as_object() {
                Some(o) => o,
                None => continue,
            };
            let current_comp = current_obj
                .get(component_type_id)
                .and_then(|v| v.as_object());

            let mut leaf_deltas: Vec<editor_model::RuntimeDelta> = Vec::new();
            for (field_name, baseline_field_value) in baseline_comp {
                let current_field_value = current_comp.and_then(|c| c.get(field_name));
                diff_recursive(
                    instance_id,
                    component_type_id,
                    field_name,
                    baseline_field_value,
                    current_field_value,
                    now_ms,
                    &mut leaf_deltas,
                );
            }
            // If the component was present in baseline but missing in current,
            // emit one delta per top-level field with runtime_value = Null.
            if current_comp.is_none() {
                for (field_name, baseline_field_value) in baseline_comp {
                    leaf_deltas.push(editor_model::RuntimeDelta {
                        instance_id: instance_id.clone(),
                        target_local_id: String::new(),
                        component_type_id: crate::schema::ComponentTypeId::new(
                            component_type_id.as_str(),
                        ),
                        field_path: field_name.clone(),
                        baseline_value: baseline_field_value.clone(),
                        runtime_value: serde_json::Value::Null,
                        captured_at_ms: now_ms,
                        apply_back_eligible: is_eligible_for_apply_back(component_type_id),
                    });
                }
            }
            deltas.extend(leaf_deltas);
        }
        // Suppress unused-variable lint when ComponentInstance import is only
        // used in the closure signature above.
        let _ = std::marker::PhantomData::<ComponentInstance>;
    }

    let appended = deltas.len();
    if appended > 0 {
        let _ = crate::ports_bridge::with_session_mut(|sess| {
            let buffer = sess.runtime_delta_buffer_mut();
            for d in deltas {
                buffer.push_back(d);
            }
        });
    }
    appended
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(
        component_type_id: &str,
        field_path: &str,
        baseline: &serde_json::Value,
        current: Option<&serde_json::Value>,
    ) -> Vec<editor_model::RuntimeDelta> {
        // `diff_recursive` derives `apply_back_eligible` from the schema
        // registry, which panics without an installed composition root;
        // seed the test registry (built-ins) on this thread if missing.
        // (Re-seeding unconditionally would wipe schemas registered by
        // `register_policy` below on the same thread.)
        ensure_registry();
        let mut out = Vec::new();
        diff_recursive(
            "inst1",
            component_type_id,
            field_path,
            baseline,
            current,
            12345,
            &mut out,
        );
        out
    }

    #[test]
    fn diff_nested_leaf_change_emits_one_delta() {
        let baseline = serde_json::json!({"x": 10.0, "y": 5.0});
        let current = serde_json::json!({"x": 20.0, "y": 5.0});
        let deltas = diff("test743.Diff", "translation", &baseline, Some(&current));
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].instance_id, "inst1");
        assert_eq!(deltas[0].component_type_id.as_str(), "test743.Diff");
        assert_eq!(deltas[0].field_path, "translation.x");
        assert_eq!(deltas[0].baseline_value, serde_json::json!(10.0));
        assert_eq!(deltas[0].runtime_value, serde_json::json!(20.0));
        // Unregistered component type: conservative eligible default.
        assert!(deltas[0].apply_back_eligible);
        assert_eq!(deltas[0].captured_at_ms, 12345);
    }

    #[test]
    fn diff_unchanged_emits_no_delta() {
        let baseline = serde_json::json!({"x": 10.0});
        let current = serde_json::json!({"x": 10.0});
        assert!(diff("test743.Diff", "translation", &baseline, Some(&current)).is_empty());
    }

    #[test]
    fn diff_missing_current_emits_null_runtime_value() {
        let baseline = serde_json::json!(10.0);
        let deltas = diff("test743.Diff", "translation.x", &baseline, None);
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].field_path, "translation.x");
        assert_eq!(deltas[0].runtime_value, serde_json::Value::Null);
    }

    #[test]
    fn diff_object_baseline_vs_scalar_current_emits_whole_path() {
        let baseline = serde_json::json!({"x": 10.0, "y": 5.0});
        let current = serde_json::json!(42);
        let deltas = diff("test743.Diff", "translation", &baseline, Some(&current));
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].field_path, "translation");
        assert_eq!(deltas[0].baseline_value, baseline);
        assert_eq!(deltas[0].runtime_value, current);
    }

    #[test]
    fn diff_runtime_only_new_key_is_ignored() {
        // Keys only in current are runtime-only: baseline->current diff
        // reports nothing for them (preserved loop comment semantics).
        let baseline = serde_json::json!({"x": 10.0});
        let current = serde_json::json!({"x": 10.0, "z": 99.0});
        assert!(diff("test743.Diff", "translation", &baseline, Some(&current)).is_empty());
    }

    fn ensure_registry() {
        if crate::ports_bridge::with_user_schema_registry().is_none() {
            crate::schema::__test_only::register_builtins();
        }
    }

    fn register_policy(type_id: &str, apply_back: crate::ApplyBackPolicy) {
        ensure_registry();
        let schema = editor_model::schema::ComponentSchema {
            extra: Default::default(),
            type_id: crate::schema::ComponentTypeId::new(type_id),
            display_name: type_id.to_string(),
            apply_back,
            ..Default::default()
        };
        crate::schema::register_schema(schema).expect("register test schema");
    }

    #[test]
    fn eligibility_never_policy_records_ineligible_delta() {
        register_policy("test743.NeverPolicy", crate::ApplyBackPolicy::Never);
        let baseline = serde_json::json!(100);
        let current = serde_json::json!(65);
        let deltas = diff(
            "test743.NeverPolicy",
            "current_hp",
            &baseline,
            Some(&current),
        );
        assert_eq!(
            deltas.len(),
            1,
            "Never policy still records the delta (diagnostic)"
        );
        assert!(!deltas[0].apply_back_eligible);
        let _ = crate::schema::unregister_schema("test743.NeverPolicy");
    }

    #[test]
    fn eligibility_tunable_policy_records_eligible_delta() {
        register_policy("test743.TunablePolicy", crate::ApplyBackPolicy::Tunable);
        let baseline = serde_json::json!(1.0);
        let current = serde_json::json!(2.0);
        let deltas = diff("test743.TunablePolicy", "speed", &baseline, Some(&current));
        assert_eq!(deltas.len(), 1);
        assert!(deltas[0].apply_back_eligible);
        let _ = crate::schema::unregister_schema("test743.TunablePolicy");
    }

    #[test]
    fn apply_back_recorrido_maps_only_eligible_deltas_to_ops() {
        // Recorrido characterization (TASK-743 AC3): deltas produced by
        // the diff feed the apply-back changeset builder in
        // `editor-wasm::create_apply_back_change_set_wasm`, which maps
        // each delta to one `UpdateComponent` op. This test-side mapping
        // mirrors that shape (and the ApplyBackPanel's eligibility
        // filter) without duplicating the production changeset/document
        // authority: here we only prove seam output -> op shape.
        register_policy("test743.TunablePolicy", crate::ApplyBackPolicy::Tunable);
        register_policy("test743.NeverPolicy", crate::ApplyBackPolicy::Never);
        let mut deltas = diff(
            "test743.TunablePolicy",
            "speed",
            &serde_json::json!(1.0),
            Some(&serde_json::json!(2.0)),
        );
        deltas.extend(diff(
            "test743.NeverPolicy",
            "current_hp",
            &serde_json::json!(100),
            Some(&serde_json::json!(65)),
        ));
        assert_eq!(
            deltas.len(),
            2,
            "both changes recorded; ineligible stays as diagnostic"
        );

        let ops: Vec<serde_json::Value> = deltas
            .iter()
            .filter(|d| d.apply_back_eligible)
            .map(|d| {
                serde_json::json!({
                    "UpdateComponent": {
                        "instance_id": d.instance_id,
                        "component_type_id": d.component_type_id,
                        "field_path": d.field_path,
                        "value": d.runtime_value,
                    }
                })
            })
            .collect();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0]["UpdateComponent"]["instance_id"], "inst1");
        assert_eq!(ops[0]["UpdateComponent"]["field_path"], "speed");
        assert_eq!(ops[0]["UpdateComponent"]["value"], serde_json::json!(2.0));
        let _ = crate::schema::unregister_schema("test743.TunablePolicy");
        let _ = crate::schema::unregister_schema("test743.NeverPolicy");
    }
}
