//! TASK-256 (PG10): playground workspace, human + agentic.
//!
//! AC1, exercised end to end over one stored scene:
//! - From an empty project/scene, one composed flow discovers
//!   context, generates three reproducible variants, publishes
//!   the compared winner into the ChangeSet book, previews it,
//!   applies it (the approval lane), annotates a resulting
//!   entity, playtests a recorded replay and snapshots the
//!   workspace — every step delegating to its existing core.
//! - The identical flow JSON then runs through the scene-CLI
//!   dispatch (the surface SDK/MCP/Code Mode share) on a second
//!   empty project: the stored scene bytes are byte-identical,
//!   and both projects reopen and rename identically through
//!   the CLI — same project, both ways, no browser.
//! - The MCP stdio server lists `playground.run` /
//!   `playground.snapshot` and its snapshot matches the CLI's.
//! - A flow naming an unknown variant stops typed
//!   (`unknown_variant`, CLI exit 5 with the full report in the
//!   error object), writes nothing, stages nothing; a
//!   publish+reject flow leaves the stored scene byte-identical.
//!
//! Declared NOT_RUN: the optional assistant provider
//! (passports declare `[Gui, Cli, Sdk, Mcp, WebMcp, CodeMode]`
//! since TASK-269; see `playground.rs` module docs),
//! real-provider OpenSandbox execution (TASK-189 `#[ignore]`
//! lane); browser/Playwright smoke lives in
//! `frontend/tests/task269-playground.spec.ts` (the headless
//! core is proven here
//! in full).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use editor_application::InMemoryProjectStore;
use editor_application::experiments::{
    ExperimentBudget, ExperimentService, ExperimentSpec, GeneratorStepSpec, VariantSpec,
};
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    CancellationToken, GeneratorRegistry, PermissionGrants, install_generator_from_dir,
};
use editor_application::extension::kit::install_kit;
use editor_application::playground::{PlaygroundFlow, PlaygroundSession, PlaygroundStep};
use editor_application::scene_cli::{ExecResult, execute};
use editor_bevy::operation_log::ProcessorApply;
use editor_application::scene_service::SceneService;
use editor_model::SceneDocument;
use editor_model::command::Command as ModelCommand;
use editor_model::document::Entity;
use editor_model::ids::LocalId;
use gameplay_runtime::{
    REFERENCE_LAB_FINGERPRINT, ReplayRecorder, TickInput, build_reference_lab_app,
    reference_tick_dt,
};
use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-playground-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const SCENE: &str = "scenes/main.scene.json";
const EXPERIMENT: &str = "pg-exp";
const CHANGE_ID: &str = "exp:pg-exp:v43";

fn run(args: &[&str]) -> ExecResult {
    execute(args.iter().map(|s| s.to_string()).collect(), ProcessorApply)
}

fn ok(args: &[&str]) -> Value {
    let out = run(args);
    assert_eq!(
        out.exit_code, 0,
        "expected success for {args:?}, stderr: {}",
        out.stderr
    );
    serde_json::from_str(&out.stdout).expect("stdout is JSON")
}

fn repo_dir(parts: &[&str]) -> PathBuf {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    for part in parts {
        path.push(part);
    }
    path
}

/// Empty filesystem project with the platformer kit and its
/// native generator installed in the store (the same install
/// the CLI generator-install lane performs).
fn empty_project(dir: &Path) -> SceneService {
    let service = SceneService::open_project(dir).expect("open empty project");
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        service.store().as_ref(),
        &mut extensions,
        &std::fs::read(repo_dir(&["kits", "platformer", "kit.json"])).unwrap(),
    )
    .expect("install platformer kit");
    let mut registry = GeneratorRegistry::with_builtins();
    install_generator_from_dir(
        service.store().as_ref(),
        &mut extensions,
        &mut registry,
        &repo_dir(&["kits", "generators", "platformer-native"]),
        PermissionGrants::default(),
    )
    .expect("install platformer generator");
    service
}

/// Test-only applier for the create/delete subset (same pattern
/// as tests/experiments.rs), used to learn the deterministic
/// variant entity ids from a throwaway preview.
struct StubApply;

impl editor_model::operation_log::ApplyCommandFn for StubApply {
    fn apply(
        &self,
        doc: &mut SceneDocument,
        cmd: &ModelCommand,
    ) -> Result<ModelCommand, editor_model::command::CommandError> {
        use editor_model::command::CommandError;
        match cmd {
            ModelCommand::CreateEntity {
                id,
                name,
                components,
            } => {
                doc.entities.push(Entity {
                    id: id.clone(),
                    local_id: LocalId::new(id.as_str()),
                    name: name.clone(),
                    parent: None,
                    components: components.clone(),
                    extension_data: BTreeMap::new(),
                });
                Ok(ModelCommand::DeleteEntity { id: id.clone() })
            }
            ModelCommand::DeleteEntity { id } => {
                let pos = doc
                    .entities
                    .iter()
                    .position(|e| &e.id == id)
                    .ok_or_else(|| CommandError::EntityNotFound(id.clone()))?;
                let removed = doc.entities.remove(pos);
                Ok(ModelCommand::CreateEntity {
                    id: id.clone(),
                    name: removed.name,
                    components: removed.components,
                })
            }
            _ => Ok(ModelCommand::Noop {}),
        }
    }
}

fn step(seed: u64) -> GeneratorStepSpec {
    GeneratorStepSpec {
        generator_id: "gen.platformer.fragment".to_string(),
        seed,
        parameters: json!({}),
        step_id: String::new(),
        inputs: Vec::new(),
    }
}

fn experiment_spec() -> ExperimentSpec {
    ExperimentSpec {
        experiment_id: EXPERIMENT.to_string(),
        budget: ExperimentBudget::default(),
        variants: vec![
            VariantSpec {
                variant_id: "v42".to_string(),
                steps: vec![step(42)],
            },
            VariantSpec {
                variant_id: "v43".to_string(),
                steps: vec![step(43)],
            },
            VariantSpec {
                variant_id: "v44".to_string(),
                steps: vec![step(44)],
            },
        ],
    }
}

/// Entity ids the v43 variant creates on the empty base,
/// learned from a throwaway publish+preview (deterministic
/// generator: the flow's own run produces the same ids).
fn variant_entity_ids(service: &SceneService) -> Vec<String> {
    let (_, doc) = service.open(SCENE).expect("open empty scene");
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        &store,
        &mut extensions,
        &std::fs::read(repo_dir(&["kits", "platformer", "kit.json"])).unwrap(),
    )
    .unwrap();
    let mut registry = GeneratorRegistry::with_builtins();
    install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_dir(&["kits", "generators", "platformer-native"]),
        PermissionGrants::default(),
    )
    .unwrap();
    let experiments = ExperimentService::new();
    let token = CancellationToken::with_timeout(Duration::from_secs(60));
    experiments
        .run_experiment(&registry, &doc, &experiment_spec(), &token)
        .expect("throwaway experiment run");
    experiments
        .publish_variant(
            &doc,
            None,
            EXPERIMENT,
            "v43",
            "Agent",
            "agent:playground-test",
            1,
        )
        .expect("throwaway publish");
    let preview = experiments
        .change_sets()
        .preview(&doc, None, CHANGE_ID, &StubApply)
        .expect("throwaway preview");
    preview
        .preview
        .entities
        .iter()
        .map(|e| e.id.as_str().to_string())
        .collect()
}

/// A real 6-tick recording over the canonical reference world,
/// as replay JSON text (same pattern as tests/playtest.rs).
fn recorded_replay_text() -> String {
    let mut app = build_reference_lab_app();
    let mut recorder = ReplayRecorder::new(REFERENCE_LAB_FINGERPRINT, reference_tick_dt());
    for input in [
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput::NONE,
    ] {
        recorder.record_tick(&mut app, input);
    }
    let replay = recorder
        .finish_with_app(&app)
        .expect("no shots pending after the last tick");
    serde_json::to_string(&replay).expect("replay serializes")
}

/// The one composed flow both surfaces run: discover, generate
/// and compare three variants, publish v43, preview, apply
/// (approve), annotate the first created entity, playtest the
/// recording, snapshot the workspace.
fn full_flow(annotate_entity: &str, replay_text: &str) -> PlaygroundFlow {
    PlaygroundFlow {
        flow_id: "pg-flow-1".to_string(),
        steps: vec![
            PlaygroundStep::Discover {
                query: Default::default(),
            },
            PlaygroundStep::RunExperiment {
                spec: experiment_spec(),
            },
            PlaygroundStep::PublishVariant {
                experiment_id: EXPERIMENT.to_string(),
                variant_id: "v43".to_string(),
                origin: "Agent".to_string(),
                actor: "agent:playground-test".to_string(),
                submitted_at_ms: 1000,
            },
            PlaygroundStep::PreviewChange {
                change_id: CHANGE_ID.to_string(),
            },
            PlaygroundStep::ApplyChange {
                change_id: CHANGE_ID.to_string(),
            },
            PlaygroundStep::AnnotateEntity {
                entity_id: annotate_entity.to_string(),
                annotation_id: "note-1".to_string(),
                author: "agent:playground-test".to_string(),
                body: "variant v43 applied from the playground flow".to_string(),
                created_at_ms: 1001,
            },
            PlaygroundStep::Playtest {
                replay: replay_text.to_string(),
                window_radius: None,
                propose_correction: true,
                now_ms: 1002,
            },
            PlaygroundStep::Snapshot,
        ],
    }
}

fn stored_bytes(dir: &Path) -> Vec<u8> {
    std::fs::read(dir.join(SCENE)).expect("stored scene bytes")
}

#[test]
fn sdk_flow_composes_scene_variants_annotation_approval_and_playtest() {
    let dir = TempDir::new("sdk");
    let service = empty_project(dir.path());
    service
        .create(SCENE, "main", None)
        .expect("create empty scene");
    let entity_ids = variant_entity_ids(&service);
    assert!(!entity_ids.is_empty(), "variant creates entities");
    let flow = full_flow(&entity_ids[0], &recorded_replay_text());
    let session = PlaygroundSession::new();

    let report = service
        .playground_run_at(SCENE, &flow, &session, &ProcessorApply)
        .expect("flow runs");
    assert!(report.completed, "flow must complete: {report:#?}");
    let kinds: Vec<&str> = report.steps.iter().map(|s| s.kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "discover",
            "run_experiment",
            "publish_variant",
            "preview_change",
            "apply_change",
            "annotate_entity",
            "playtest",
            "snapshot"
        ]
    );
    assert!(report.steps.iter().all(|s| s.status == "ok"));

    // Variants compared: three distinct fingerprints, v43 published.
    let experiment = &report.steps[1].detail;
    let fingerprints: Vec<&str> = experiment["variants"]
        .as_array()
        .expect("variants array")
        .iter()
        .map(|v| v["fingerprint_sha256_hex"].as_str().expect("fingerprint"))
        .collect();
    assert_eq!(fingerprints.len(), 3);
    assert_ne!(fingerprints[0], fingerprints[1]);
    assert_eq!(report.steps[2].detail["id"], CHANGE_ID);

    // Preview was discardable; apply committed the variant.
    let (_, stored) = service.open(SCENE).expect("reopen stored scene");
    assert_eq!(stored.entities.len(), entity_ids.len());
    for id in &entity_ids {
        assert!(
            stored.entities.iter().any(|e| e.id.as_str() == id),
            "variant entity {id} applied"
        );
    }
    assert!(session.change_sets().list().is_empty(), "proposal consumed");

    // Annotation lives in the session book only and resolves
    // against the applied document.
    let annotations = session.selections().annotations();
    assert_eq!(annotations.len(), 1);
    let resolved = session
        .selections()
        .resolve_selection(&stored, None, &annotations[0].selection)
        .expect("annotation selection still resolves");
    assert_eq!(resolved.len(), 1);

    // Playtest verified the recording; no correction was needed.
    let playtest = &report.steps[6].detail;
    assert_eq!(playtest["outcome"], "verified");
    assert_eq!(playtest["correction"]["status"], "not_needed");
    assert!(!playtest["determinism_limits"].is_null());
    assert_eq!(playtest["digest_algo"].as_str().is_some(), true);

    // Snapshot closes the flow: applied scene, no pending
    // proposal, held experiment, annotation, NOT_RUN declared.
    let snapshot = &report.steps[7].detail;
    assert_eq!(
        snapshot["pending_changes"].as_array().map(Vec::len),
        Some(0)
    );
    assert_eq!(snapshot["experiments"].as_array().map(Vec::len), Some(1));
    assert_eq!(snapshot["annotations"].as_array().map(Vec::len), Some(1));
    let not_run = snapshot["not_run"].as_array().expect("not_run array");
    // TASK-269: GUI/WebMCP surfaces are wired (graphic lane);
    // the native snapshot now declares only the assistant
    // provider NOT_RUN (graphic declarations live in the
    // graphic snapshot, pinned by tests/playground_graphic.rs).
    assert!(
        !not_run
            .iter()
            .any(|n| n.as_str().is_some_and(|s| s.starts_with("gui-panel"))),
        "GUI surface wired since TASK-269; must not declare gui-panel NOT_RUN, got {not_run:?}"
    );
    assert!(
        not_run
            .iter()
            .any(|n| n.as_str().is_some_and(|s| s.starts_with("assistant-provider"))),
        "assistant provider declared NOT_RUN, got {not_run:?}"
    );
}

#[test]
fn cli_flow_repeats_sdk_result_byte_identical_and_both_reopen_and_edit() {
    // Project A: SDK session flow.
    let dir_a = TempDir::new("cli-a");
    let service_a = empty_project(dir_a.path());
    service_a.create(SCENE, "main", None).expect("create A");
    let entity_ids = variant_entity_ids(&service_a);
    let flow = full_flow(&entity_ids[0], &recorded_replay_text());
    let session_a = PlaygroundSession::new();
    let report_a = service_a
        .playground_run_at(SCENE, &flow, &session_a, &ProcessorApply)
        .expect("SDK flow runs");
    assert!(report_a.completed);

    // Project B: identical flow JSON through the CLI dispatch
    // (the surface SDK/MCP/Code Mode funnel through).
    let dir_b = TempDir::new("cli-b");
    let service_b = empty_project(dir_b.path());
    ok(&[
        "create",
        "--project-dir",
        dir_b.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--scene-id",
        "main",
    ]);
    let _ = service_b;
    let flow_json = serde_json::to_string(&flow).expect("flow serializes");
    let envelope = ok(&[
        "playground-run",
        "--project-dir",
        dir_b.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--flow",
        &flow_json,
    ]);
    assert_eq!(envelope["command"], "playground-run");
    assert_eq!(envelope["report"]["completed"], true);
    let cli_kinds: Vec<&str> = envelope["report"]["steps"]
        .as_array()
        .expect("steps")
        .iter()
        .map(|s| s["kind"].as_str().expect("kind"))
        .collect();
    assert_eq!(cli_kinds.len(), 8);

    // The resulting projects are byte-identical on disk.
    assert_eq!(
        stored_bytes(dir_a.path()),
        stored_bytes(dir_b.path()),
        "SDK and CLI runs must produce the same stored scene bytes"
    );

    // Both reopen and edit identically through the CLI.
    for dir in [dir_a.path(), dir_b.path()] {
        let renamed = ok(&[
            "entity-rename",
            "--project-dir",
            dir.to_str().unwrap(),
            "--path",
            SCENE,
            "--id",
            &entity_ids[0],
            "--new-name",
            "RenamedByCli",
        ]);
        assert_eq!(renamed["ok"], true);
        let service = SceneService::open_project(dir).expect("reopen project");
        let (_, doc) = service.open(SCENE).expect("reopen scene");
        assert!(
            doc.entities
                .iter()
                .any(|e| e.id.as_str() == entity_ids[0] && e.name == "RenamedByCli"),
            "rename visible after reopen in {}",
            dir.display()
        );
    }
    assert_eq!(stored_bytes(dir_a.path()), stored_bytes(dir_b.path()));

    // Snapshot via CLI agrees on the scene identity.
    let snapshot = ok(&[
        "playground-snapshot",
        "--project-dir",
        dir_b.path().to_str().unwrap(),
        "--path",
        SCENE,
    ]);
    assert_eq!(snapshot["command"], "playground-snapshot");
    assert_eq!(
        snapshot["snapshot"]["scene"]["entity_count"],
        entity_ids.len()
    );
}

#[test]
fn failed_and_rejected_flows_write_nothing() {
    let dir = TempDir::new("fail");
    let service = empty_project(dir.path());
    service.create(SCENE, "main", None).expect("create scene");
    let before = stored_bytes(dir.path());
    let session = PlaygroundSession::new();

    // Unknown variant: the flow stops typed at the publish step.
    let bad_flow = PlaygroundFlow {
        flow_id: "pg-bad".to_string(),
        steps: vec![
            PlaygroundStep::RunExperiment {
                spec: experiment_spec(),
            },
            PlaygroundStep::PublishVariant {
                experiment_id: EXPERIMENT.to_string(),
                variant_id: "v-nope".to_string(),
                origin: "Agent".to_string(),
                actor: "agent:playground-test".to_string(),
                submitted_at_ms: 1000,
            },
            PlaygroundStep::Snapshot,
        ],
    };
    let report = service
        .playground_run_at(SCENE, &bad_flow, &session, &ProcessorApply)
        .expect("flow reports instead of throwing");
    assert!(!report.completed);
    let failure = report.failure.expect("failure recorded");
    assert_eq!(failure.index, 1);
    assert_eq!(failure.kind, "publish_variant");
    assert_eq!(failure.error["code"], "unknown_variant");
    assert_eq!(report.steps.len(), 2, "later steps did not run");
    assert_eq!(stored_bytes(dir.path()), before, "nothing written");
    assert!(session.change_sets().list().is_empty(), "nothing staged");

    // The same failure through the CLI exits non-zero and
    // carries the full report in the error object.
    let out = run(&[
        "playground-run",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--flow",
        &serde_json::to_string(&bad_flow).unwrap(),
    ]);
    assert_eq!(out.exit_code, 5, "stderr: {}", out.stderr);
    let envelope: Value = serde_json::from_str(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["command"], "playground-run");
    assert_eq!(envelope["error"]["code"], "flow_incomplete");
    assert_eq!(envelope["error"]["failed_step"]["kind"], "publish_variant");
    assert_eq!(
        envelope["error"]["report"]["failure"]["error"]["code"],
        "unknown_variant"
    );
    assert_eq!(stored_bytes(dir.path()), before);

    // Publish + reject: the stored scene stays byte-identical.
    let reject_session = PlaygroundSession::new();
    let reject_flow = PlaygroundFlow {
        flow_id: "pg-reject".to_string(),
        steps: vec![
            PlaygroundStep::RunExperiment {
                spec: experiment_spec(),
            },
            PlaygroundStep::PublishVariant {
                experiment_id: EXPERIMENT.to_string(),
                variant_id: "v42".to_string(),
                origin: "Agent".to_string(),
                actor: "agent:playground-test".to_string(),
                submitted_at_ms: 1000,
            },
            PlaygroundStep::RejectChange {
                change_id: "exp:pg-exp:v42".to_string(),
            },
        ],
    };
    let report = service
        .playground_run_at(SCENE, &reject_flow, &reject_session, &ProcessorApply)
        .expect("reject flow runs");
    assert!(report.completed);
    assert_eq!(report.steps[2].detail["rejected"], true);
    assert_eq!(stored_bytes(dir.path()), before, "reject wrote nothing");
    assert!(reject_session.change_sets().list().is_empty());
}

// ── Minimal MCP stdio client (pattern from tests/discovery.rs) ──

fn server_binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-mcp-server") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    let candidate = exe
        .parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join("editor-mcp-server"))
        .expect("binary sibling of the test target dir");
    assert!(
        candidate.exists(),
        "MCP server binary at {}",
        candidate.display()
    );
    candidate
}

struct ServerChild(Child);

impl Drop for ServerChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct McpClient {
    _child: ServerChild,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl McpClient {
    fn spawn(project_dir: &Path) -> Self {
        let mut child = Command::new(server_binary())
            .arg("--project-dir")
            .arg(project_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn editor-mcp-server");
        let stdin = child.stdin.take().expect("child stdin");
        let stdout = child.stdout.take().expect("child stdout");
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            _child: ServerChild(child),
            stdin: Some(stdin),
            lines: rx,
            next_id: 0,
        };
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "task256-test", "version": "0.1.0" }
            }),
        );
        client.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        client
    }

    fn send(&mut self, value: &Value) {
        let mut line = serde_json::to_string(value).unwrap();
        line.push('\n');
        let stdin = self.stdin.as_mut().expect("stdin open");
        stdin.write_all(line.as_bytes()).expect("write to server");
        stdin.flush().expect("flush server stdin");
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let deadline = Duration::from_secs(60);
        loop {
            let line = match self.lines.recv_timeout(deadline) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => panic!("timeout waiting for {method}"),
                Err(RecvTimeoutError::Disconnected) => panic!("server closed during {method}"),
            };
            let msg: Value = serde_json::from_str(&line).expect("server line is JSON");
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                assert!(msg.get("error").is_none(), "wire error for {method}: {msg}");
                return msg.get("result").cloned().expect("result present");
            }
        }
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert_eq!(
            result["isError"],
            Value::Bool(false),
            "{name} failed: {result}"
        );
        result["structuredContent"].clone()
    }
}

#[test]
fn mcp_lists_playground_tools_and_snapshot_matches_cli() {
    let dir = TempDir::new("mcp");
    let service = empty_project(dir.path());
    service.create(SCENE, "main", None).expect("create scene");

    let cli_snapshot = ok(&[
        "playground-snapshot",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
    ]);

    let mut client = McpClient::spawn(dir.path());
    let listed = client.request("tools/list", json!({}));
    let names: Vec<&str> = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in ["playground.run", "playground.snapshot"] {
        assert!(
            names.contains(&expected),
            "tools/list missing {expected}: {names:?}"
        );
    }
    let mcp_snapshot = client.call("playground.snapshot", json!({ "path": SCENE }));
    assert_eq!(mcp_snapshot["tool"], "playground.snapshot");
    assert_eq!(
        mcp_snapshot["snapshot"], cli_snapshot["snapshot"],
        "MCP and CLI snapshots must be equivalent"
    );
}
