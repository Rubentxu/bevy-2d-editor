//! TASK-816 (Studio B06) — first effect of the LUMI logic graph.
//!
//! The TASK-807 case on a complete copy of
//! `examples/lumi/sdk/project`: scene `scenes/el-despertar.scene.json`
//! (committed bytes sha256 `f6fb7f778879…`), the movement rule
//! `logic/movimiento807` (`sensor_right` =
//! `sensor.key_pressed{key:ArrowRight}` → `act_right` =
//! `actuator.set_velocity{direction:right, speed:220}`), bound to
//! the `guardian` actor. TASK-807 proved the effect in the isolated
//! evaluator but declared the headless replay limit: playback never
//! registered user graphs, so no trace diverged. This test registers
//! the stored graph in the shared document-playback load
//! (`build_document_app_with_project_graphs`) and drives one fixed
//! tape with and without the rule, naming the first divergent tick
//! and value — plus the AC3 negative control (graph on disk and
//! isolated evaluator deciding 220, playback without registration
//! shows no divergence, so the assay itself must fail there).
//!
//! Destinations: headless document playback (this tape) and the
//! isolated SDK evaluator. The live Wayland window keyboard is
//! NOT_RUN (dispatch by `ButtonInput` resource is what the tape
//! drives; the windowed FixedUpdate chain is covered by the
//! `play-window` binary tape tests, TASK-612).
//!
//! Run: `bld rust cargo test -p editor-bevy --test task816_lumi_first_effect -- --nocapture`

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use editor_bevy::adapter_impls::playtest_app::{
    build_document_app, build_document_app_with_project_graphs, register_project_logic_graphs,
};
use editor_bevy::logic_evaluator::{
    PortValue, evaluate_logic_binding_headless, reset_headless_logic_state,
};
use editor_bevy::logic_graph::LogicGraphAsset;
use editor_model::SceneDocument;
use editor_model::logic_operation_log::{LogicCommand, apply};
use gameplay_runtime::TickInput;
use gameplay_runtime::components::PlatformBody;
use serde_json::{Value, json};

const GRAPH_ASSET_ID: &str = "task816/movimiento816";
const GRAPH_LOGICAL_PATH: &str = "logic/movimiento807";
const ACTOR_ID: &str = "guardian";
const RULE_SPEED: f32 = 220.0;

/// Minimal session for this tape (pattern: `MinimalSession` in
/// `actuator_bus.rs` test helpers): the playback evaluator delivers
/// actuator outputs through the session bus, so the bus and the
/// logic-activation ring are real and every other port method is
/// `unimplemented!`. Including `support/mod.rs` instead would
/// re-count its clippy warnings against the ratchet for this
/// extra test target.
struct PlaybackSession {
    bus: editor_model::runtime::ActuatorBus,
    logic_activation_ring: std::collections::VecDeque<editor_model::LogicActivationEvent>,
}

impl PlaybackSession {
    fn new() -> Self {
        Self {
            bus: editor_model::runtime::ActuatorBus::new(),
            logic_activation_ring: std::collections::VecDeque::new(),
        }
    }
}

impl editor_model::SceneSessionPort for PlaybackSession {
    fn scene_state_mut(
        &mut self,
        _: &editor_model::ids::DocumentPath,
    ) -> &mut editor_model::SceneSessionState {
        unimplemented!("PlaybackSession: scene_state_mut not supported")
    }
    fn scene_state(
        &self,
        _: &editor_model::ids::DocumentPath,
    ) -> Option<&editor_model::SceneSessionState> {
        unimplemented!("PlaybackSession: scene_state not supported")
    }
    fn focused_scene_path(&self) -> Option<editor_model::ids::DocumentPath> {
        unimplemented!("PlaybackSession: focused_scene_path not supported")
    }
    fn focus_scene_at(&mut self, _: &editor_model::ids::DocumentPath, _: editor_model::SceneFocus) {
        unimplemented!("PlaybackSession: focus_scene_at not supported")
    }
    fn unfocus_scene(&mut self) {
        unimplemented!("PlaybackSession: unfocus_scene not supported")
    }
    fn recent_change_sets_for(
        &self,
        _: &editor_model::ids::DocumentPath,
    ) -> Vec<editor_model::ChangeSetSummary> {
        unimplemented!("PlaybackSession: recent_change_sets_for not supported")
    }
    fn all_recent_change_sets(&self) -> Vec<editor_model::ChangeSetSummary> {
        unimplemented!("PlaybackSession: all_recent_change_sets not supported")
    }
    fn active_document_path(&self) -> Option<&editor_model::ids::DocumentPath> {
        unimplemented!("PlaybackSession: active_document_path not supported")
    }
    fn push_recent_change_set(
        &mut self,
        _: &editor_model::ids::DocumentPath,
        _: editor_model::ChangeSetSummary,
    ) {
        unimplemented!("PlaybackSession: push_recent_change_set not supported")
    }
    fn world_state_mut(
        &mut self,
        _: &editor_model::ids::DocumentPath,
    ) -> &mut editor_model::WorldSessionState {
        unimplemented!("PlaybackSession: world_state_mut not supported")
    }
    fn world_state(
        &self,
        _: &editor_model::ids::DocumentPath,
    ) -> Option<&editor_model::WorldSessionState> {
        unimplemented!("PlaybackSession: world_state not supported")
    }
}

impl editor_model::AssetSessionPort for PlaybackSession {
    fn asset_state_mut(
        &mut self,
        _: &editor_model::ids::DocumentPath,
    ) -> &mut editor_model::AssetSessionState {
        unimplemented!("PlaybackSession: asset_state_mut not supported")
    }
    fn asset_state(
        &self,
        _: &editor_model::ids::DocumentPath,
    ) -> Option<&editor_model::AssetSessionState> {
        unimplemented!("PlaybackSession: asset_state not supported")
    }
    fn focused_asset_path(&self) -> Option<editor_model::ids::DocumentPath> {
        unimplemented!("PlaybackSession: focused_asset_path not supported")
    }
    fn focus_asset_at(&mut self, _: &editor_model::ids::DocumentPath, _: editor_model::AssetFocus) {
        unimplemented!("PlaybackSession: focus_asset_at not supported")
    }
    fn unfocus_asset(&mut self) -> Option<editor_model::AssetFocus> {
        unimplemented!("PlaybackSession: unfocus_asset not supported")
    }
}

impl editor_model::LogicSessionPort for PlaybackSession {
    fn logic_state_mut(
        &mut self,
        _: &editor_model::ids::DocumentPath,
    ) -> &mut editor_model::LogicSessionState {
        unimplemented!("PlaybackSession: logic_state_mut not supported")
    }
    fn logic_state(
        &self,
        _: &editor_model::ids::DocumentPath,
    ) -> Option<&editor_model::LogicSessionState> {
        unimplemented!("PlaybackSession: logic_state not supported")
    }
    fn logic_activation_ring_mut(
        &mut self,
    ) -> &mut std::collections::VecDeque<editor_model::LogicActivationEvent> {
        &mut self.logic_activation_ring
    }
    fn logic_activation_ring(
        &self,
    ) -> &std::collections::VecDeque<editor_model::LogicActivationEvent> {
        &self.logic_activation_ring
    }
}

impl editor_model::RuntimeSessionPort for PlaybackSession {
    fn tunable_baselines_mut(
        &mut self,
    ) -> &mut std::collections::BTreeMap<String, serde_json::Value> {
        unimplemented!("PlaybackSession: tunable_baselines_mut not supported")
    }
    fn tunable_baselines(&self) -> &std::collections::BTreeMap<String, serde_json::Value> {
        unimplemented!("PlaybackSession: tunable_baselines not supported")
    }
    fn last_rebuild_cause_mut(&mut self) -> &mut Option<editor_model::RebuildCause> {
        unimplemented!("PlaybackSession: last_rebuild_cause_mut not supported")
    }
    fn last_rebuild_cause(&self) -> Option<&editor_model::RebuildCause> {
        unimplemented!("PlaybackSession: last_rebuild_cause not supported")
    }
    fn pending_causality_edges_mut(
        &mut self,
    ) -> &mut std::collections::BTreeMap<editor_model::StableId, Vec<editor_model::CausalityEdge>>
    {
        unimplemented!("PlaybackSession: pending_causality_edges_mut not supported")
    }
    fn runtime_delta_buffer_mut(
        &mut self,
    ) -> &mut std::collections::VecDeque<editor_model::RuntimeDelta> {
        unimplemented!("PlaybackSession: runtime_delta_buffer_mut not supported")
    }
    fn runtime_delta_buffer(&self) -> &std::collections::VecDeque<editor_model::RuntimeDelta> {
        unimplemented!("PlaybackSession: runtime_delta_buffer not supported")
    }
    fn preview_inspector_mut(&mut self) -> &mut editor_model::PreviewInspectorState {
        unimplemented!("PlaybackSession: preview_inspector_mut not supported")
    }
    fn preview_inspector(&self) -> &editor_model::PreviewInspectorState {
        unimplemented!("PlaybackSession: preview_inspector not supported")
    }
    fn source_files_mut(&mut self) -> &mut editor_model::SourceFilesCache {
        unimplemented!("PlaybackSession: source_files_mut not supported")
    }
    fn source_files(&self) -> &editor_model::SourceFilesCache {
        unimplemented!("PlaybackSession: source_files not supported")
    }
    fn runtime_command_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        unimplemented!("PlaybackSession: runtime_command_bus_mut not supported")
    }
    fn runtime_event_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        unimplemented!("PlaybackSession: runtime_event_bus_mut not supported")
    }
    fn runtime_actuator_outputs_mut(&mut self) -> &mut editor_model::runtime::ActuatorBus {
        &mut self.bus
    }
    fn runtime_hot_reload_requests_mut(
        &mut self,
    ) -> &mut Vec<editor_model::runtime::HotReloadRequest> {
        unimplemented!("PlaybackSession: runtime_hot_reload_requests_mut not supported")
    }
    fn runtime_play_mode_request_mut(
        &mut self,
    ) -> &mut Option<editor_model::runtime::PlayModeRequest> {
        unimplemented!("PlaybackSession: runtime_play_mode_request_mut not supported")
    }
    fn runtime_play_mode_request(&self) -> Option<&editor_model::runtime::PlayModeRequest> {
        unimplemented!("PlaybackSession: runtime_play_mode_request not supported")
    }
}

fn fresh_session() {
    editor_bevy::ports_bridge::clear_actuator_delivery_port();
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(PlaybackSession::new()));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(session),
    );
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn copy_project(dst: &Path) {
    fn copy_dir(src: &Path, dst: &Path) {
        std::fs::create_dir_all(dst).expect("staging dir");
        for entry in std::fs::read_dir(src).expect("project dir readable") {
            let entry = entry.expect("dir entry");
            let (from, to) = (entry.path(), dst.join(entry.file_name()));
            if from.is_dir() {
                copy_dir(&from, &to);
            } else {
                std::fs::copy(&from, &to).expect("staging copy");
            }
        }
    }
    copy_dir(&repo_root().join("examples/lumi/sdk/project"), dst);
}

/// The TASK-807 movement rule, reproduced through the same command
/// path the authoring route uses (TASK-780 pattern).
fn movement_graph() -> LogicGraphAsset {
    let mut doc = LogicGraphAsset {
        asset_id: GRAPH_ASSET_ID.to_string(),
        logical_path: GRAPH_LOGICAL_PATH.to_string(),
        version: 1,
        ..Default::default()
    };
    for command in [
        LogicCommand::AddNode {
            node_id: editor_bevy::logic_graph::NodeId::new("sensor_right"),
            role: editor_bevy::logic_graph::LogicNodeRole::Sensor,
            node_type_id: editor_bevy::logic_graph::NodeTypeId::new("sensor.key_pressed"),
            field_values: json!({ "key": "ArrowRight" }),
            controller_id: None,
        },
        LogicCommand::AddNode {
            node_id: editor_bevy::logic_graph::NodeId::new("actuator_move_right"),
            role: editor_bevy::logic_graph::LogicNodeRole::Actuator,
            node_type_id: editor_bevy::logic_graph::NodeTypeId::new("actuator.set_velocity"),
            field_values: json!({ "direction": "right", "speed": RULE_SPEED }),
            controller_id: None,
        },
        LogicCommand::ConnectPorts {
            from_node: editor_bevy::logic_graph::NodeId::new("sensor_right"),
            from_port: editor_bevy::logic_graph::PortId::new("pressed"),
            to_node: editor_bevy::logic_graph::NodeId::new("actuator_move_right"),
            to_port: editor_bevy::logic_graph::PortId::new("trigger"),
        },
    ] {
        apply(&mut doc, &command).expect("movement command applies");
    }
    // TASK-807 node ids: sensor_right / act_right.
    for node in &mut doc.nodes {
        if node.node_id.as_str() == "actuator_move_right" {
            node.node_id = editor_bevy::logic_graph::NodeId::new("act_right");
        }
    }
    for edge in &mut doc.edges {
        if edge.to_node.as_str() == "actuator_move_right" {
            edge.to_node = editor_bevy::logic_graph::NodeId::new("act_right");
        }
    }
    doc
}

struct Staged {
    root: PathBuf,
    with_rule_dir: PathBuf,
    baseline_dir: PathBuf,
    with_rule_doc: SceneDocument,
    baseline_doc: SceneDocument,
    guardian_name: String,
}

fn scene_value(dir: &Path) -> Value {
    let raw = std::fs::read_to_string(dir.join("scenes/el-despertar.scene.json")).expect("scene");
    serde_json::from_str(&raw).expect("scene parses")
}

fn stage() -> Staged {
    let root = std::env::temp_dir().join(format!("task816-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let with_rule_dir = root.join("with-rule");
    let baseline_dir = root.join("baseline");
    copy_project(&with_rule_dir);
    copy_project(&baseline_dir);

    // Provenance: both copies start byte-identical to the committed
    // scene the versioned artifact ships.
    let committed =
        std::fs::read(repo_root().join("examples/lumi/sdk/project/scenes/el-despertar.scene.json"))
            .expect("committed scene");
    let staged_bytes =
        std::fs::read(with_rule_dir.join("scenes/el-despertar.scene.json")).expect("staged scene");
    assert_eq!(staged_bytes, committed, "staged copy is byte-identical");

    // The edited rule: graph body at the canonical TASK-807 store
    // path + `editor.LogicBinding` on guardian (and nothing else).
    let graph = movement_graph();
    let graph_path = with_rule_dir.join("logic_graphs/logic/movimiento807.logic.json");
    std::fs::create_dir_all(graph_path.parent().expect("graph parent")).expect("graph dir");
    std::fs::write(
        &graph_path,
        serde_json::to_string_pretty(&graph).expect("graph serializes"),
    )
    .expect("graph stored");

    let mut edited = scene_value(&with_rule_dir);
    let entities = edited["entities"].as_array_mut().expect("entities");
    let guardian = entities
        .iter_mut()
        .find(|e| e["id"] == ACTOR_ID)
        .expect("guardian entity");
    let guardian_name = guardian["components"]
        .as_array()
        .expect("components")
        .iter()
        .find(|c| c["type_id"] == "editor.Name")
        .and_then(|c| c["values"]["name"].as_str())
        .expect("guardian authored name")
        .to_string();
    guardian["components"]
        .as_array_mut()
        .expect("components")
        .push(json!({
            "type_id": "editor.LogicBinding",
            "values": { "asset_id": GRAPH_ASSET_ID, "version": 1 }
        }));

    let edited_raw = serde_json::to_string_pretty(&edited).expect("edited serializes");
    std::fs::write(
        with_rule_dir.join("scenes/el-despertar.scene.json"),
        &edited_raw,
    )
    .expect("edited scene stored");

    let baseline_raw = std::fs::read_to_string(baseline_dir.join("scenes/el-despertar.scene.json"))
        .expect("baseline scene");
    let with_rule_doc: SceneDocument =
        serde_json::from_str(&edited_raw).expect("edited doc parses");
    let baseline_doc: SceneDocument =
        serde_json::from_str(&baseline_raw).expect("baseline doc parses");

    Staged {
        root,
        with_rule_dir,
        baseline_dir,
        with_rule_doc,
        baseline_doc,
        guardian_name,
    }
}

/// One fixed tape: rest, rest, ArrowRight held, then released.
fn tape_inputs() -> Vec<TickInput> {
    let mut tape = vec![TickInput::NONE, TickInput::NONE];
    tape.extend(std::iter::repeat_n(TickInput::RIGHT, 6));
    tape.extend(std::iter::repeat_n(TickInput::NONE, 2));
    tape
}

fn guardian_entity(app: &App, authored_name: &str) -> Entity {
    let mut found: Vec<Entity> = app
        .world()
        .iter_entities()
        .filter_map(|e| {
            let e = e.id();
            (app.world().get::<Name>(e).map(|n| n.as_str()) == Some(authored_name)).then_some(e)
        })
        .collect();
    assert_eq!(
        found.len(),
        1,
        "exactly one spawned {authored_name}, got {found:?}"
    );
    found.pop().unwrap()
}

type TraceRow = (f32, f32, f32); // x, y, body velocity_x (0 when absent)

fn drive_tape(app: &mut App, authored_name: &str) -> Vec<TraceRow> {
    let guardian = guardian_entity(app, authored_name);
    let mut trace = Vec::new();
    for input in tape_inputs() {
        gameplay_runtime::apply_tick_input(app.world_mut(), &input);
        app.update();
        let t = app
            .world()
            .get::<Transform>(guardian)
            .expect("guardian transform")
            .translation;
        let vx = app
            .world()
            .get::<PlatformBody>(guardian)
            .map(|b| b.velocity[0])
            .unwrap_or(0.0);
        trace.push((t.x, t.y, vx));
    }
    trace
}

fn first_divergence(a: &[TraceRow], b: &[TraceRow]) -> Option<(usize, TraceRow, TraceRow)> {
    a.iter()
        .zip(b.iter())
        .enumerate()
        .find(|(_, (x, y))| x != y)
        .map(|(tick, (x, y))| (tick, *x, *y))
}

/// First tick where X alone differs (patrol position channel).
fn first_x_divergence(a: &[TraceRow], b: &[TraceRow]) -> Option<usize> {
    a.iter().zip(b.iter()).position(|(x, y)| x.0 != y.0)
}

#[test]
fn lumi_rule_first_effect_with_negative_control() {
    fresh_session();
    reset_headless_logic_state();
    let staged = stage();
    eprintln!("TASK816 stage root={}", staged.root.display());

    // Baseline: same tape over the unedited scene (no rule).
    let mut baseline_app = build_document_app(&staged.baseline_doc).expect("baseline builds");
    let baseline = drive_tape(&mut baseline_app, &staged.guardian_name);
    eprintln!("TASK816 baseline trace={baseline:?}");

    // AC3 negative control, first on this thread: the edited scene
    // with the graph ON DISK but playback built WITHOUT registration
    // (the TASK-807 headless limit). The assay must see no divergence;
    // a JSON-only change would wrongly pass a disk-diff check here.
    let mut control_app = build_document_app(&staged.with_rule_doc).expect("control builds");
    let control = drive_tape(&mut control_app, &staged.guardian_name);
    eprintln!("TASK816 control(unregistered) trace={control:?}");
    // Provenance (AC1): the edited scene differs from baseline only
    // by the guardian binding component.
    {
        let base_guardian = staged
            .baseline_doc
            .entities
            .iter()
            .find(|e| e.local_id.as_str() == ACTOR_ID)
            .expect("baseline guardian");
        let rule_guardian = staged
            .with_rule_doc
            .entities
            .iter()
            .find(|e| e.local_id.as_str() == ACTOR_ID)
            .expect("edited guardian");
        assert_eq!(
            rule_guardian.components.len(),
            base_guardian.components.len() + 1,
            "edition adds exactly the binding component"
        );
        let binding = rule_guardian.components.last().expect("binding last");
        assert_eq!(binding.type_id.as_str(), "editor.LogicBinding");
        assert_eq!(binding.values["asset_id"], GRAPH_ASSET_ID);
        assert_eq!(binding.values["version"], 1);
    }

    // The inert binding still seeds a platform body (TASK-612
    // seeding), so Y falls under gravity in both bound runs; X is
    // patrol alone in baseline and control alike. The rule effect
    // is isolated by comparing registered vs unregistered playback
    // of the SAME edited scene below.
    assert_eq!(
        first_x_divergence(&control, &baseline),
        None,
        "AC3: unregistered playback patrols X exactly like baseline (no divergence)"
    );

    let control_divergence = first_divergence(&control, &baseline);
    // Explicit failure, never silent inert success: the project-aware
    // build over a dir without the graph refuses the binding.
    let refused =
        build_document_app_with_project_graphs(&staged.with_rule_doc, &staged.baseline_dir);
    assert!(
        refused.is_err(),
        "missing graph on disk must fail the build explicitly"
    );

    // Main run: shared-load registration from the staged project dir.
    let mut app =
        build_document_app_with_project_graphs(&staged.with_rule_doc, &staged.with_rule_dir)
            .expect("with-rule builds after registration");
    let with_rule = drive_tape(&mut app, &staged.guardian_name);
    eprintln!("TASK816 with-rule trace={with_rule:?}");

    let (tick, rule_row, base_row) = first_divergence(&with_rule, &control)
        .expect("AC1/AC4: the rule must diverge from the unregistered control on the fixed tape");
    eprintln!(
        "TASK816 first-divergence tick={tick} with-rule={rule_row:?} unregistered={base_row:?} seeding-divergence-vs-baseline={control_divergence:?}"
    );
    // Tape layout: ticks 0-1 rest, tick 2 first ArrowRight. The
    // first divergent tick is exactly the first held tick, and the
    // deciding value is the rule speed on the real seeded body.
    assert_eq!(tick, 2, "first divergence at the first held tick");
    assert_eq!(rule_row.2, RULE_SPEED, "held tick submits velocity_x=220");
    assert_eq!(base_row.2, 0.0, "unregistered body stays at rest velocity");
    assert!(
        (rule_row.0 - base_row.0 - RULE_SPEED * 0.1).abs() < 0.01,
        "first divergent X carries one fixed step of the rule (220*0.1): {} vs {}",
        rule_row.0,
        base_row.0
    );
    // Rest without input (AC2): pre-input ticks equal the control
    // exactly, and after release the body velocity returns to 0
    // (patrol continues identically in every run).
    assert_eq!(with_rule[0], control[0], "rest tick 0 identical");
    assert_eq!(with_rule[1], control[1], "rest tick 1 identical");
    assert_eq!(with_rule[8].2, 0.0, "released velocity rests");
    assert_eq!(with_rule[9].2, 0.0, "released velocity stays rested");
    assert!(
        ((with_rule[8].0 - with_rule[7].0).abs() - 6.0).abs() < 0.001,
        "after release only the shared patrol step (6/tick) remains"
    );
    // Fixed-step reproducibility: a fresh registered build over the
    // same staged project reproduces the trace exactly.
    let mut app2 =
        build_document_app_with_project_graphs(&staged.with_rule_doc, &staged.with_rule_dir)
            .expect("rebuild registers again");
    let with_rule2 = drive_tape(&mut app2, &staged.guardian_name);
    assert_eq!(with_rule2, with_rule, "fresh rebuild reproduces the tape");

    // Evaluator isolation (AC3 coexistence): the same stored graph,
    // registered here, decides velocity_x=220 held and rest idle —
    // while the unregistered playback above stayed inert.
    let _ = register_project_logic_graphs(&staged.with_rule_dir);
    let held: HashSet<String> = ["ArrowRight".to_string()].into_iter().collect();
    let outputs = evaluate_logic_binding_headless(GRAPH_ASSET_ID, 1, 816_001, &held)
        .expect("isolated held evaluation");
    let held_vx = outputs.iter().find_map(|o| match (&o.field, &o.value) {
        (f, PortValue::Float(v)) if f == "velocity_x" => Some(*v),
        _ => None,
    });
    assert_eq!(held_vx, Some(RULE_SPEED), "isolated evaluator decides 220");
    let idle = evaluate_logic_binding_headless(GRAPH_ASSET_ID, 1, 816_001, &HashSet::new())
        .expect("isolated idle evaluation");
    let idle_vx = idle.iter().find_map(|o| match (&o.field, &o.value) {
        (f, PortValue::Float(v)) if f == "velocity_x" => Some(*v),
        _ => None,
    });
    assert!(
        idle_vx.is_none() || idle_vx == Some(0.0),
        "idle decides rest, got {idle_vx:?}"
    );

    eprintln!(
        "TASK816 cleanup: staged root left at {} (remove manually)",
        staged.root.display()
    );
}

/// Player construction (`HeadlessRunner`, the B04 player route):
/// the guardian spawns (structural PASS) but the headless bundle
/// has no logic executor — the held tape shows patrol only, so the
/// rule effect is NOT_RUN on this destination until an executor
/// lives in the shared bundle (declared omission, B04 game_plan:
/// harness `MandatoryBehavior` loss for `editor.LogicBinding`).
/// This pins the current honest boundary instead of faking a pass.
#[test]
fn player_construction_spawns_guardian_without_logic_executor() {
    fresh_session();
    reset_headless_logic_state();
    let staged = stage();

    let raw = std::fs::read_to_string(staged.with_rule_dir.join("scenes/el-despertar.scene.json"))
        .expect("edited scene");
    let value: Value = serde_json::from_str(&raw).expect("scene parses");
    let asset = examples_bevy_harness::scene_asset_from_editor_scene_json(
        &value,
        "scenes/el-despertar.scene.json",
    );
    let mut runner = examples_bevy_harness::HeadlessRunner::new(&std::collections::BTreeMap::from(
        [("scenes/el-despertar.scene.json".to_string(), asset)],
    ));

    let guardian_x = |runner: &examples_bevy_harness::HeadlessRunner| {
        runner
            .snapshot()
            .entities
            .get(&staged.guardian_name)
            .expect("guardian spawned in player construction")
            .translation[0]
    };
    assert_eq!(guardian_x(&runner), 240.0, "authored guardian placement");

    let mut xs = Vec::new();
    for input in tape_inputs() {
        runner.tick(input);
        xs.push(guardian_x(&runner));
    }
    eprintln!("TASK816 player-construction guardian x trace={xs:?}");
    // Patrol only (+6/tick from 240): identical to the no-rule
    // baseline channel — no executor, no rule effect here.
    assert_eq!(
        xs,
        vec![
            246.0, 252.0, 258.0, 264.0, 270.0, 276.0, 282.0, 288.0, 294.0, 300.0
        ],
        "player construction patrols without evaluating the rule (NOT_RUN effect)"
    );
}
