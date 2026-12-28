//! TASK-632 (SES-03): transitions + hooks over the graph editor.
//!
//! AC1 lifecycle chain with typed conditions, errors naming origin
//! and destination; AC2 edit/undo/reopen preserves flow + legacy
//! behavior graphs; AC3 patrol/jump actor states independent and
//! stale hooks never refire after exit/release.

use editor_model::logic_graph::{
    LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
};
use editor_model::transition_hooks::{
    CampaignRule, CompareOp, EvalContext, HookBinding, HookRuntime, LifecyclePoint, ParamValue,
    ScreenNode, ScreenTopology, TransitionDocument, TransitionEdge, TransitionEditor,
    TransitionError, TransitionPoint, TypedCondition,
};
use std::collections::BTreeMap;

fn behavior_graph() -> LogicGraphAsset {
    let node = |id: &str, role: LogicNodeRole, ty: &str| LogicNode {
        node_id: NodeId::new(id),
        role,
        node_type_id: NodeTypeId::new(ty),
        field_values: serde_json::json!({}),
        controller_id: None,
    };
    LogicGraphAsset {
        asset_id: "pairs".to_string(),
        logical_path: "logic/pairs".to_string(),
        version: 1,
        nodes: vec![
            node(
                "patrol-node",
                LogicNodeRole::Controller,
                "controller.patrol",
            ),
            node("jump-node", LogicNodeRole::Actuator, "actuator.jump"),
            node("ready-hook", LogicNodeRole::Sensor, "sensor.ready"),
        ],
        edges: vec![LogicEdge {
            from_node: NodeId::new("ready-hook"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("patrol-node"),
            to_port: PortId::new("in"),
        }],
        ..Default::default()
    }
}

fn demo_document() -> TransitionDocument {
    let lifecycle = |from: LifecyclePoint, to: LifecyclePoint, id: &str| TransitionEdge {
        id: id.to_string(),
        from: TransitionPoint::Lifecycle(from),
        to: TransitionPoint::Lifecycle(to),
        condition: TypedCondition::Always,
        campaign_rule: None,
    };
    TransitionDocument {
        topology: ScreenTopology {
            root: "playing".to_string(),
            screens: vec![
                ScreenNode {
                    id: "playing".to_string(),
                    phase: "Playing".to_string(),
                },
                ScreenNode {
                    id: "pause".to_string(),
                    phase: "Paused".to_string(),
                },
            ],
        },
        campaign_rules: vec![CampaignRule {
            id: "level-unlocked".to_string(),
            label: "Level unlocked".to_string(),
            condition: TypedCondition::ParamCompare {
                key: "progress".to_string(),
                op: CompareOp::Ge,
                value: 1.0,
            },
        }],
        transitions: vec![
            lifecycle(LifecyclePoint::Entry, LifecyclePoint::Loading, "enter-load"),
            lifecycle(LifecyclePoint::Loading, LifecyclePoint::Ready, "load-ready"),
            lifecycle(LifecyclePoint::Ready, LifecyclePoint::Exit, "ready-exit"),
            lifecycle(
                LifecyclePoint::Exit,
                LifecyclePoint::Release,
                "exit-release",
            ),
            TransitionEdge {
                id: "ready-pause".to_string(),
                from: TransitionPoint::Lifecycle(LifecyclePoint::Ready),
                to: TransitionPoint::Screen("pause".to_string()),
                condition: TypedCondition::Screen {
                    id: "playing".to_string(),
                },
                campaign_rule: Some("level-unlocked".to_string()),
            },
        ],
        hooks: vec![
            HookBinding {
                id: "patrol-hook".to_string(),
                at: LifecyclePoint::Ready,
                graph_asset_id: "pairs".to_string(),
                behavior_node_id: "patrol-node".to_string(),
                condition: TypedCondition::Always,
                campaign_rule: None,
            },
            HookBinding {
                id: "jump-hook".to_string(),
                at: LifecyclePoint::Ready,
                graph_asset_id: "pairs".to_string(),
                behavior_node_id: "jump-node".to_string(),
                condition: TypedCondition::ParamBool {
                    key: "grounded".to_string(),
                    value: true,
                },
                campaign_rule: None,
            },
        ],
        legacy_behavior_graphs: vec![behavior_graph()],
    }
}

fn ctx(attempt: u64, at: LifecyclePoint) -> EvalContext {
    let mut params = BTreeMap::new();
    params.insert("progress".to_string(), ParamValue::Float(2.0));
    params.insert("grounded".to_string(), ParamValue::Bool(true));
    EvalContext {
        lifecycle: Some(at),
        screen_id: Some("playing".to_string()),
        attempt,
        params,
    }
}

#[test]
fn ac1_lifecycle_chain_validates_and_typed_conditions_evaluate() {
    let doc = demo_document();
    doc.validate().expect("demo lifecycle chain validates");
    let mut editor = TransitionEditor::new(doc);
    let ready = editor
        .connect(TransitionEdge {
            id: "pause-ready".to_string(),
            from: TransitionPoint::Screen("pause".to_string()),
            to: TransitionPoint::Lifecycle(LifecyclePoint::Ready),
            condition: TypedCondition::Always,
            campaign_rule: None,
        })
        .expect("screen -> lifecycle connection validates");
    assert_eq!(ready.from.label(), "screen:pause");
    assert_eq!(ready.to.label(), "lifecycle:ready");
    let effective = editor
        .effective_condition("ready-pause")
        .expect("edge exists");
    assert!(effective.evaluate(&demo_ctx_with_progress(2.0)));
    assert!(!effective.evaluate(&demo_ctx_with_progress(0.0)));
}

fn demo_ctx_with_progress(progress: f64) -> EvalContext {
    let mut c = ctx(1, LifecyclePoint::Ready);
    c.params
        .insert("progress".to_string(), ParamValue::Float(progress));
    c
}

#[test]
fn ac1_invalid_connection_error_names_origin_and_destination() {
    let mut editor = TransitionEditor::new(demo_document());
    let err = editor
        .connect(TransitionEdge {
            id: "bad".to_string(),
            from: TransitionPoint::Lifecycle(LifecyclePoint::Release),
            to: TransitionPoint::Lifecycle(LifecyclePoint::Entry),
            condition: TypedCondition::Always,
            campaign_rule: None,
        })
        .expect_err("backwards lifecycle edge rejected");
    let text = err.to_string();
    assert!(matches!(err, TransitionError::InvalidConnection { .. }));
    assert!(text.contains("lifecycle:release"), "origin named: {text}");
    assert!(
        text.contains("lifecycle:entry"),
        "destination named: {text}"
    );

    let err = editor
        .connect(TransitionEdge {
            id: "bad-screen".to_string(),
            from: TransitionPoint::Screen("missing".to_string()),
            to: TransitionPoint::Lifecycle(LifecyclePoint::Ready),
            condition: TypedCondition::Always,
            campaign_rule: Some("no-such-rule".to_string()),
        })
        .expect_err("unknown screen rejected");
    let text = err.to_string();
    assert!(text.contains("screen:missing"), "origin named: {text}");
    assert!(
        text.contains("lifecycle:ready"),
        "destination named: {text}"
    );

    let err = editor
        .connect(TransitionEdge {
            id: "bad-rule".to_string(),
            from: TransitionPoint::Screen("pause".to_string()),
            to: TransitionPoint::Lifecycle(LifecyclePoint::Ready),
            condition: TypedCondition::Always,
            campaign_rule: Some("no-such-rule".to_string()),
        })
        .expect_err("unknown campaign rule rejected");
    let text = err.to_string();
    assert!(text.contains("screen:pause"), "origin named: {text}");
    assert!(
        text.contains("lifecycle:ready"),
        "destination named: {text}"
    );
    assert!(text.contains("no-such-rule"), "rule named: {text}");
}

#[test]
fn ac1_hook_to_unknown_behavior_node_error_names_hook_and_node() {
    let mut editor = TransitionEditor::new(demo_document());
    let err = editor
        .link_hook(HookBinding {
            id: "ghost-hook".to_string(),
            at: LifecyclePoint::Ready,
            graph_asset_id: "pairs".to_string(),
            behavior_node_id: "nope".to_string(),
            condition: TypedCondition::Always,
            campaign_rule: None,
        })
        .expect_err("hook to missing behavior node rejected");
    let text = err.to_string();
    assert!(text.contains("ghost-hook"), "hook named: {text}");
    assert!(text.contains("nope"), "missing node named: {text}");
    assert!(text.contains("pairs"), "graph named: {text}");
}

#[test]
fn ac2_undo_redo_and_reopen_preserve_flow_and_legacy_graphs() {
    let original = demo_document();
    let legacy_json = serde_json::to_string(&original.legacy_behavior_graphs[0]).unwrap();
    let mut editor = TransitionEditor::new(original);
    editor
        .connect(TransitionEdge {
            id: "pause-exit".to_string(),
            from: TransitionPoint::Screen("pause".to_string()),
            to: TransitionPoint::Lifecycle(LifecyclePoint::Exit),
            condition: TypedCondition::Always,
            campaign_rule: None,
        })
        .expect("connect ok");
    assert!(
        editor
            .document()
            .transitions
            .iter()
            .any(|t| t.id == "pause-exit")
    );
    assert!(editor.undo().expect("undo ok"));
    assert!(
        !editor
            .document()
            .transitions
            .iter()
            .any(|t| t.id == "pause-exit")
    );
    assert!(editor.redo().expect("redo ok"));
    assert!(
        editor
            .document()
            .transitions
            .iter()
            .any(|t| t.id == "pause-exit")
    );

    let reopened = TransitionEditor::from_json(&editor.to_json().unwrap()).expect("reopen");
    assert_eq!(reopened.document(), editor.document());
    assert_eq!(
        serde_json::to_string(&reopened.document().legacy_behavior_graphs[0]).unwrap(),
        legacy_json,
        "legacy behavior graph preserved byte-equivalent across edit/undo/reopen"
    );
    // Legacy JSON without the new fields still reopens (forward compat).
    let legacy_only =
        r#"{"topology":{"root":"playing","screens":[{"id":"playing","phase":"Playing"}]}}"#;
    let doc: TransitionDocument = serde_json::from_str(legacy_only).expect("legacy doc parses");
    assert!(doc.transitions.is_empty() && doc.hooks.is_empty());
}

#[test]
fn ac3_actor_states_independent_and_stale_hooks_do_not_refire() {
    let doc = demo_document();
    let mut runtime = HookRuntime::new();
    runtime.enter_attempt(7);
    runtime.set_lifecycle(LifecyclePoint::Ready);
    runtime
        .fire_hook(&doc, "patrol-hook", &ctx(7, LifecyclePoint::Ready))
        .expect("patrol hook fires in its attempt");
    runtime
        .fire_hook(&doc, "jump-hook", &ctx(7, LifecyclePoint::Ready))
        .expect("jump hook fires in its attempt");
    runtime.set_actor_state("enemy", "patrol-node", "patrolling:right");
    runtime.set_actor_state("player", "jump-node", "airborne");
    assert_eq!(
        runtime
            .actor_state("enemy", "patrol-node")
            .map(|s| s.state.as_str()),
        Some("patrolling:right")
    );
    assert_eq!(
        runtime
            .actor_state("player", "jump-node")
            .map(|s| s.state.as_str()),
        Some("airborne"),
        "jump state independent from patrol state"
    );

    runtime.exit_attempt();
    runtime.release();
    assert!(runtime.actor_state("enemy", "patrol-node").is_none());
    assert!(runtime.actor_state("player", "jump-node").is_none());

    runtime.enter_attempt(8);
    runtime.set_lifecycle(LifecyclePoint::Ready);
    let stale = runtime.fire_hook(&doc, "patrol-hook", &ctx(7, LifecyclePoint::Ready));
    assert!(
        stale.is_err(),
        "hook fired with the old attempt must be rejected"
    );
    assert!(
        runtime.actor_state("enemy", "patrol-node").is_none(),
        "stale hook reactivates nothing"
    );
    runtime
        .fire_hook(&doc, "patrol-hook", &ctx(8, LifecyclePoint::Ready))
        .expect("current attempt hook fires");
    assert_eq!(runtime.fired_hooks().len(), 1);
}
