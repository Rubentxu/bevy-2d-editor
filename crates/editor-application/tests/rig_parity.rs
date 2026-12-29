//! TASK-238 (R05) AC1: differential parity — one rigging scenario
//! executed through every applicable adapter produces equivalent
//! state (per-step rig revisions, which hash the whole rig state)
//! and equivalent errors (byte-equal error objects).
//!
//! Adapters exercised for real, in-process or over the wire:
//! - A: `RigService` direct, committed through the production
//!   processor (`editor_bevy::processor::apply`, undo inverse
//!   included) — the reference path.
//! - B: the same service through the `RigServicePort` trait
//!   object (the WASM bridge's route, TASK-236) — final state
//!   must equal A's exactly.
//! - C: the native CLI dispatch (`scene_cli::execute`, what both
//!   the `editor-scene-cli` binary and the SDK persistent server's
//!   `args` transport run) on a temp project store.
//! - D: the real `editor-mcp-server` binary over stdio
//!   (catalog-derived `rig.*` tools, dispatched into the same CLI
//!   core) on its own temp project store.
//!
//! TASK-794 adds the WebMCP surface for exactly three rig ops
//! (`rig.get`, `rig.edit_clip_rotation_key`,
//! `rig.set_instance_bone_rotation`). Their derivation from the
//! Rust passport inventory is asserted here; real-browser execution
//! (adapter registered by the app, CDP `WebMCP.invokeTool`) lives
//! in `frontend/tests/webmcp-real-session.spec.ts` and is NOT_RUN
//! in this headless Rust gate. That browser lane executes the same
//! TASK-794 scenario (two instances + a `chest` clip key) and
//! compares its revisions and typed errors with the committed golden
//! `tests/fixtures/rig-webmcp-golden.json`, which this file proves
//! equal to the service, CLI and real MCP outputs — so GUI, WebMCP
//! and MCP are confronted from the same initial input. The other ten
//! rig ops still carry no `WebMcp` surface (declared exception).
//!
//! Declared NOT_RUN here (never PASS by inventory): Code Mode
//! *execution* (allowlist derivation is asserted; running a rig
//! program needs a reachable OpenSandbox provider and fails
//! closed with `provider_unavailable` without one — see
//! `code_mode.rs`) and typed TS SDK methods (the SDK
//! persistent/`args` transport is path C's dispatch; no TS rig
//! methods exist yet). GUI execution is the WASM bridge over
//! path B's port (browser-only; not run headless here); the
//! browser WebMCP lane is exercised by the frontend spec named above.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use editor_application::RigService;
use editor_application::scene_cli::execute;
use editor_bevy::operation_log::ProcessorApply;
use editor_model::Principal;
use editor_model::SceneDocument;
use editor_model::ids::StableId;
use editor_model::ports::RigServicePort;
use editor_model::rig_contract::{RigOp, RigOutcome, current_rig_revision};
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
            "bevy2d-rigparity-{tag}-{}-{n}-{nanos}",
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

/// Deterministic scenario facts read off one template build (the
/// same inputs every adapter receives, so any divergence is the
/// adapter's, not the scenario's).
struct Facts {
    ik_x: f32,
    ik_y: f32,
    dominant_bone: StableId,
    skin_target: StableId,
    definition_id: StableId,
    first_instance: StableId,
    track_bone: StableId,
    track_value: f32,
}

fn template_facts() -> Facts {
    let service = RigService::new(Principal::Agent("test-facts".to_string()));
    let doc = SceneDocument::default();
    let created = service
        .apply_op(
            &doc,
            Some(""),
            &RigOp::CreateFromTemplateSlug {
                slug: "biped".to_string(),
                size: 180.0,
                seed: 42,
            },
        )
        .expect("facts rig");
    let state = &created.state;
    let hand = state
        .world_positions(None)
        .unwrap()
        .get(&StableId::new("hand_left"))
        .copied()
        .expect("hand_left");
    let dominant = state.skinned_mesh.as_ref().unwrap().weights[0]
        .influences
        .iter()
        .max_by(|a, b| a.weight.total_cmp(&b.weight))
        .unwrap()
        .bone
        .clone();
    let skin_target = state
        .slot_rig
        .skins
        .get(1)
        .unwrap_or(&state.slot_rig.skins[0])
        .id
        .clone();
    let walked = service
        .apply_op(
            &doc_with(&created),
            None,
            &RigOp::GenerateWalkClip {
                clip_name: "walk".to_string(),
            },
        )
        .expect("facts walk");
    let clip = walked
        .state
        .clips
        .iter()
        .find(|c| c.name == "walk")
        .unwrap();
    let track = clip
        .tracks
        .iter()
        .find(|t| !t.rotation.is_empty())
        .expect("rotation track");
    Facts {
        ik_x: hand.x + 20.0,
        ik_y: hand.y - 15.0,
        dominant_bone: dominant,
        skin_target,
        definition_id: state.definitions[0].id.clone(),
        first_instance: state.instances[0].id.clone(),
        track_bone: track.bone.clone(),
        track_value: track.rotation[0].rotation_rad,
    }
}

fn doc_with(outcome: &RigOutcome) -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.set_rig_studio(Some(outcome.state.clone()));
    doc
}

/// The 12 mutating scenario steps as service ops (create through
/// select-instance), in order. Revisions thread between steps.
fn scenario_ops(facts: &Facts) -> Vec<RigOp> {
    vec![
        RigOp::CreateFromTemplateSlug {
            slug: "biped".to_string(),
            size: 180.0,
            seed: 42,
        },
        RigOp::SetBoneRotation {
            bone: StableId::new("forearm_left"),
            rotation_rad: 0.3,
            snap_rad: 0.0,
        },
        RigOp::SetBoneTranslation {
            bone: StableId::new("forearm_left"),
            x: 0.5,
            y: -0.5,
            snap_units: 0.0,
        },
        RigOp::SetIkTarget {
            x: facts.ik_x,
            y: facts.ik_y,
        },
        RigOp::SetVertexWeight {
            vertex: 0,
            bone: facts.dominant_bone.clone(),
            weight: 3.0,
        },
        RigOp::SetActiveSkin {
            skin: facts.skin_target.clone(),
        },
        RigOp::GenerateWalkClip {
            clip_name: "walk".to_string(),
        },
        RigOp::EditClipRotationKey {
            clip_name: "walk".to_string(),
            bone: facts.track_bone.clone(),
            key_index: 0,
            rotation_rad: facts.track_value + 0.25,
        },
        RigOp::SetActiveClip { clip_name: None },
        RigOp::AddInstance {
            definition_id: facts.definition_id.clone(),
            instance_id: StableId::new("hero_b"),
        },
        RigOp::SetInstanceBoneRotation {
            instance_id: StableId::new("hero_b"),
            bone: StableId::new("forearm_left"),
            rotation_rad: 0.9,
            snap_rad: 0.0,
        },
        RigOp::SelectInstance {
            instance_id: facts.first_instance.clone(),
        },
    ]
}

fn empty_doc() -> SceneDocument {
    SceneDocument {
        scene_id: "rig-parity".to_string(),
        name: "Rig Parity".to_string(),
        ..Default::default()
    }
}

fn commit(doc: &mut SceneDocument, outcome: RigOutcome) {
    editor_bevy::processor::apply(doc, &outcome.envelope.command)
        .expect("outcome envelope applies through the processor");
}

/// Path A (reference) and path B (port trait object): run the
/// scenario in memory, returning per-step revisions plus the
/// final document. B must land byte-identical state to A.
fn run_in_memory_via_port(use_port: bool, facts: &Facts) -> (Vec<String>, SceneDocument) {
    let ops = scenario_ops(facts);
    let service = RigService::new(Principal::Agent("rig-parity".to_string()));
    let port: Option<Box<dyn RigServicePort>> = if use_port {
        Some(Box::new(service.clone()))
    } else {
        None
    };
    let mut doc = empty_doc();
    let mut revisions = Vec::new();
    let mut expected: Option<String> = Some(String::new());
    for op in &ops {
        let outcome = match &port {
            Some(port) => port
                .apply_rig_op(
                    &doc,
                    &Principal::Agent("rig-parity".to_string()),
                    expected.as_deref(),
                    op,
                )
                .expect("port op"),
            None => service
                .apply_op(&doc, expected.as_deref(), op)
                .expect("service op"),
        };
        let after = outcome
            .delta
            .after_revision
            .clone()
            .expect("after revision");
        commit(&mut doc, outcome);
        assert_eq!(current_rig_revision(&doc).as_deref(), Some(after.as_str()));
        expected = Some(after.clone());
        revisions.push(after);
    }
    (revisions, doc)
}

const SCENE: &str = "scenes/main.scene.json";

fn cli_ok(args: &[String]) -> Value {
    let out = execute(args.to_vec(), ProcessorApply);
    assert_eq!(out.exit_code, 0, "CLI {args:?} failed: {}", out.stderr);
    serde_json::from_str(&out.stdout).expect("stdout is JSON")
}

fn cli_err(args: &[String]) -> (i32, Value) {
    let out = execute(args.to_vec(), ProcessorApply);
    assert_ne!(out.exit_code, 0, "CLI {args:?} must fail");
    let envelope: Value = serde_json::from_str(&out.stderr).expect("stderr is JSON");
    (out.exit_code, envelope["error"].clone())
}

fn sargs(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

/// Path C: the same scenario through the CLI dispatch on a temp
/// project. Returns per-step revisions; the caller compares them
/// against path A step by step.
fn run_via_cli(facts: &Facts, expected: &[String], dir: &TempDir) {
    let pd = dir.path().to_str().unwrap();
    cli_ok(&sargs(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--scene-id",
        "rig-parity",
        "--name",
        "Rig Parity",
    ]));
    let base = |sub: &str| sargs(&[sub, "--project-dir", pd, "--path", SCENE]);
    let step = |args: Vec<String>, index: usize| -> String {
        let out = cli_ok(&args);
        let rev = out["rig_revision"]
            .as_str()
            .expect("rig_revision")
            .to_string();
        assert_eq!(
            rev, expected[index],
            "CLI step {index} revision diverges from the service path"
        );
        rev
    };
    let rev = step(
        {
            let mut a = base("rig-create");
            a.extend(sargs(&[
                "--slug",
                "biped",
                "--size",
                "180",
                "--expected-revision",
                "",
            ]));
            a
        },
        0,
    );
    let with_rev = |sub: &str, extra: &[&str], rev: &str| {
        let mut a = base(sub);
        a.extend(extra.iter().map(|s| s.to_string()));
        a.extend(sargs(&["--expected-revision", rev]));
        a
    };
    let rev = step(
        with_rev(
            "rig-set-bone-rotation",
            &["--bone", "forearm_left", "--rotation-rad", "0.3"],
            &rev,
        ),
        1,
    );
    let rev = step(
        with_rev(
            "rig-set-bone-translation",
            &["--bone", "forearm_left", "--x", "0.5", "--y", "-0.5"],
            &rev,
        ),
        2,
    );
    let rev = step(
        with_rev(
            "rig-set-ik-target",
            &[
                "--x",
                &facts.ik_x.to_string(),
                "--y",
                &facts.ik_y.to_string(),
            ],
            &rev,
        ),
        3,
    );
    let rev = step(
        with_rev(
            "rig-set-vertex-weight",
            &[
                "--vertex",
                "0",
                "--bone",
                facts.dominant_bone.as_str(),
                "--weight",
                "3.0",
            ],
            &rev,
        ),
        4,
    );
    let rev = step(
        with_rev(
            "rig-set-active-skin",
            &["--skin", facts.skin_target.as_str()],
            &rev,
        ),
        5,
    );
    let rev = step(
        with_rev("rig-generate-walk-clip", &["--clip-name", "walk"], &rev),
        6,
    );
    let rev = step(
        with_rev(
            "rig-edit-clip-rotation-key",
            &[
                "--clip-name",
                "walk",
                "--bone",
                facts.track_bone.as_str(),
                "--key-index",
                "0",
                "--rotation-rad",
                &(facts.track_value + 0.25).to_string(),
            ],
            &rev,
        ),
        7,
    );
    let rev = step(with_rev("rig-set-active-clip", &[], &rev), 8);
    let rev = step(
        with_rev(
            "rig-add-instance",
            &[
                "--definition-id",
                facts.definition_id.as_str(),
                "--instance-id",
                "hero_b",
            ],
            &rev,
        ),
        9,
    );
    let rev = step(
        with_rev(
            "rig-set-instance-bone-rotation",
            &[
                "--instance-id",
                "hero_b",
                "--bone",
                "forearm_left",
                "--rotation-rad",
                "0.9",
            ],
            &rev,
        ),
        10,
    );
    let _ = step(
        with_rev(
            "rig-select-instance",
            &["--instance-id", facts.first_instance.as_str()],
            &rev,
        ),
        11,
    );

    // Stored state: reopening the scene yields the reference
    // final rig revision.
    let opened = cli_ok(&sargs(&["open", "--project-dir", pd, "--path", SCENE]));
    let doc: SceneDocument = serde_json::from_value(opened["scene"].clone()).unwrap();
    assert_eq!(
        current_rig_revision(&doc).as_deref(),
        Some(expected[11].as_str()),
        "CLI-stored rig must equal the service final state"
    );
}

// ── Path D: real editor-mcp-server binary over stdio ─────────────

fn mcp_binary() -> PathBuf {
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
        Self::spawn_with_args(project_dir, &[])
    }

    fn spawn_with_args(project_dir: &Path, extra_args: &[&str]) -> Self {
        let mut command = Command::new(mcp_binary());
        command
            .arg("--project-dir")
            .arg(project_dir)
            .args(extra_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = command.spawn().expect("spawn editor-mcp-server");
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
        Self {
            _child: ServerChild(child),
            stdin: Some(stdin),
            lines: rx,
            next_id: 0,
        }
    }

    fn send(&mut self, value: &Value) {
        let mut line = serde_json::to_string(value).unwrap();
        line.push('\n');
        self.stdin
            .as_mut()
            .expect("stdin open")
            .write_all(line.as_bytes())
            .expect("write to server stdin");
        self.stdin.as_mut().unwrap().flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let deadline = Duration::from_secs(30);
        loop {
            let line = match self.lines.recv_timeout(deadline) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => panic!("timeout waiting for {method}"),
                Err(RecvTimeoutError::Disconnected) => panic!("server closed stdout"),
            };
            let msg: Value = serde_json::from_str(&line).expect("server line is JSON");
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                assert!(msg.get("error").is_none(), "wire error for {method}: {msg}");
                return msg.get("result").cloned().expect("result present");
            }
        }
    }

    fn handshake(&mut self) {
        let init = self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "task238-parity-test", "version": "0.1.0" }
            }),
        );
        assert_eq!(init["serverInfo"]["name"], "editor-mcp-server");
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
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

    fn call_error(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert_eq!(
            result["isError"],
            Value::Bool(true),
            "{name} must fail: {result}"
        );
        result["structuredContent"]["error"].clone()
    }

    fn shutdown(mut self) {
        drop(self.stdin.take());
        let _ = self._child.0.wait();
    }
}

/// Path D: the same scenario through MCP rig tools on its own
/// temp project; per-step `rig_revision` must equal path A's.
fn run_via_mcp(facts: &Facts, expected: &[String], dir: &TempDir) -> McpClient {
    let mut client = McpClient::spawn(dir.path());
    client.handshake();
    client.call(
        "scene.create",
        json!({ "path": SCENE, "scene_id": "rig-parity", "name": "Rig Parity" }),
    );
    let step = |client: &mut McpClient, name: &str, args: Value, index: usize| -> String {
        let out = client.call(name, args);
        let rev = out["rig_revision"]
            .as_str()
            .expect("rig_revision")
            .to_string();
        assert_eq!(
            rev, expected[index],
            "MCP {name} step {index} revision diverges from the service path"
        );
        rev
    };
    let rev = step(
        &mut client,
        "rig.create",
        json!({ "path": SCENE, "slug": "biped", "size": 180.0, "expected_revision": "" }),
        0,
    );
    let with = |mut args: serde_json::Map<String, Value>, rev: &str| {
        args.insert("path".to_string(), json!(SCENE));
        args.insert("expected_revision".to_string(), json!(rev));
        Value::Object(args)
    };
    let rev = step(
        &mut client,
        "rig.set_bone_rotation",
        with(
            json!({ "bone": "forearm_left", "rotation_rad": 0.3 })
                .as_object()
                .unwrap()
                .clone(),
            &rev,
        ),
        1,
    );
    let rev = step(
        &mut client,
        "rig.set_bone_translation",
        with(
            json!({ "bone": "forearm_left", "x": 0.5, "y": -0.5 })
                .as_object()
                .unwrap()
                .clone(),
            &rev,
        ),
        2,
    );
    let rev = step(
        &mut client,
        "rig.set_ik_target",
        with(
            json!({ "x": facts.ik_x, "y": facts.ik_y })
                .as_object()
                .unwrap()
                .clone(),
            &rev,
        ),
        3,
    );
    let rev = step(
        &mut client,
        "rig.set_vertex_weight",
        with(
            json!({ "vertex": 0, "bone": facts.dominant_bone.as_str(), "weight": 3.0 })
                .as_object()
                .unwrap()
                .clone(),
            &rev,
        ),
        4,
    );
    let rev = step(
        &mut client,
        "rig.set_active_skin",
        with(
            json!({ "skin": facts.skin_target.as_str() })
                .as_object()
                .unwrap()
                .clone(),
            &rev,
        ),
        5,
    );
    let rev = step(
        &mut client,
        "rig.generate_walk_clip",
        with(
            json!({ "clip_name": "walk" }).as_object().unwrap().clone(),
            &rev,
        ),
        6,
    );
    let rev = step(
        &mut client,
        "rig.edit_clip_rotation_key",
        with(
            json!({
                "clip_name": "walk",
                "bone": facts.track_bone.as_str(),
                "key_index": 0,
                "rotation_rad": facts.track_value + 0.25,
            })
            .as_object()
            .unwrap()
            .clone(),
            &rev,
        ),
        7,
    );
    let rev = step(
        &mut client,
        "rig.set_active_clip",
        with(serde_json::Map::new(), &rev),
        8,
    );
    let rev = step(
        &mut client,
        "rig.add_instance",
        with(
            json!({
                "definition_id": facts.definition_id.as_str(),
                "instance_id": "hero_b",
            })
            .as_object()
            .unwrap()
            .clone(),
            &rev,
        ),
        9,
    );
    let rev = step(
        &mut client,
        "rig.set_instance_bone_rotation",
        with(
            json!({
                "instance_id": "hero_b",
                "bone": "forearm_left",
                "rotation_rad": 0.9,
            })
            .as_object()
            .unwrap()
            .clone(),
            &rev,
        ),
        10,
    );
    let _ = step(
        &mut client,
        "rig.select_instance",
        with(
            json!({ "instance_id": facts.first_instance.as_str() })
                .as_object()
                .unwrap()
                .clone(),
            &rev,
        ),
        11,
    );
    let got = client.call("rig.get", json!({ "path": SCENE }));
    assert_eq!(
        got["rig"]["rig_revision"],
        json!(expected[11]),
        "MCP-stored rig must equal the service final state"
    );
    client
}

const RIG_TOOL_NAMES: [&str; 13] = [
    "rig.get",
    "rig.create",
    "rig.set_bone_rotation",
    "rig.set_bone_translation",
    "rig.set_ik_target",
    "rig.set_vertex_weight",
    "rig.set_active_skin",
    "rig.generate_walk_clip",
    "rig.set_active_clip",
    "rig.edit_clip_rotation_key",
    "rig.add_instance",
    "rig.select_instance",
    "rig.set_instance_bone_rotation",
];

#[test]
fn rig_scenario_is_equivalent_across_service_port_cli_and_mcp() {
    let facts = template_facts();

    // Catalog derivation (asserted, not executed): every rig op is
    // a derived MCP tool and a derived Code Mode allowlist entry.
    // Code Mode *execution* stays NOT_RUN (provider-gated, see the
    // module doc); the allowlist parity gate lives in code_mode.rs.
    let mcp_tools: Vec<String> = editor_protocol::derived_mcp_tools()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let codemode_tools: Vec<String> = editor_protocol::derived_codemode_tools()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    const RIG_WEBMCP_TOOL_NAMES: [&str; 3] = [
        "rig.get",
        "rig.edit_clip_rotation_key",
        "rig.set_instance_bone_rotation",
    ];
    let webmcp_tools: Vec<String> = editor_protocol::derived_webmcp_tools()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    for name in RIG_TOOL_NAMES {
        assert!(
            mcp_tools.iter().any(|t| t == name),
            "MCP tool {name} derived"
        );
        assert!(
            codemode_tools.iter().any(|t| t == name),
            "Code Mode allowlist {name} derived"
        );
        let has_webmcp = webmcp_tools.iter().any(|t| t == name);
        if RIG_WEBMCP_TOOL_NAMES.contains(&name) {
            assert!(has_webmcp, "WebMCP tool {name} derived (TASK-794)");
        } else {
            assert!(
                !has_webmcp,
                "{name} must not derive a WebMCP tool (TASK-794 scope: only three rig ops)"
            );
        }
    }

    // A: reference service path. B: port trait-object path.
    let (revisions_a, doc_a) = run_in_memory_via_port(false, &facts);
    let (revisions_b, doc_b) = run_in_memory_via_port(true, &facts);
    assert_eq!(revisions_a.len(), 12);
    assert_eq!(
        revisions_b, revisions_a,
        "port path revisions must equal service path"
    );
    assert_eq!(
        doc_b.rig_studio(),
        doc_a.rig_studio(),
        "port path final state must equal service path"
    );
    let final_rev = revisions_a[11].clone();
    let stale_rev = revisions_a[1].clone();

    // C: CLI dispatch on a temp project (asserts per-step).
    let cli_dir = TempDir::new("cli");
    run_via_cli(&facts, &revisions_a, &cli_dir);

    // D: real MCP server binary on its own temp project.
    let mcp_dir = TempDir::new("mcp");
    let mut client = run_via_mcp(&facts, &revisions_a, &mcp_dir);

    // ── Error equivalence: same rejection, byte-equal error
    // objects on the service, CLI and MCP paths; nothing mutates.
    let service = RigService::new(Principal::Agent("rig-parity".to_string()));

    // Stale rig revision (winner already moved to the final state).
    let err_a = service
        .apply_op(
            &doc_a,
            Some(&stale_rev),
            &RigOp::SetBoneRotation {
                bone: StableId::new("forearm_left"),
                rotation_rad: 0.9,
                snap_rad: 0.0,
            },
        )
        .expect_err("stale service op")
        .error_object();
    let pd = cli_dir.path().to_str().unwrap();
    let (exit, err_c) = cli_err(&sargs(&[
        "rig-set-bone-rotation",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--bone",
        "forearm_left",
        "--rotation-rad",
        "0.9",
        "--expected-revision",
        &stale_rev,
    ]));
    assert_eq!(exit, 4);
    let err_d = client.call_error(
        "rig.set_bone_rotation",
        json!({
            "path": SCENE,
            "bone": "forearm_left",
            "rotation_rad": 0.9,
            "expected_revision": stale_rev,
        }),
    );
    assert_eq!(
        err_c, err_a,
        "CLI stale-revision error must equal the service error"
    );
    assert_eq!(
        err_d, err_a,
        "MCP stale-revision error must equal the service error"
    );
    assert_eq!(err_a["code"], "revision_conflict");
    assert_eq!(err_a["expected_revision"], json!(stale_rev));
    assert_eq!(err_a["actual_revision"], json!(final_rev));

    // Unknown instance (FK): typed `instance` field on every path.
    let err_a = service
        .apply_op(
            &doc_a,
            Some(&final_rev),
            &RigOp::SelectInstance {
                instance_id: StableId::new("no-such-inst"),
            },
        )
        .expect_err("unknown instance")
        .error_object();
    let (exit, err_c) = cli_err(&sargs(&[
        "rig-select-instance",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--instance-id",
        "no-such-inst",
        "--expected-revision",
        &final_rev,
    ]));
    assert_eq!(exit, 3);
    let err_d = client.call_error(
        "rig.select_instance",
        json!({
            "path": SCENE,
            "instance_id": "no-such-inst",
            "expected_revision": final_rev,
        }),
    );
    assert_eq!(
        err_c, err_a,
        "CLI unknown-instance error must equal the service error"
    );
    assert_eq!(
        err_d, err_a,
        "MCP unknown-instance error must equal the service error"
    );
    assert_eq!(err_a["code"], "unknown_instance");
    assert_eq!(err_a["instance"], "no-such-inst");

    // Unknown bone (model invalid_input) on every path.
    let err_a = service
        .apply_op(
            &doc_a,
            Some(&final_rev),
            &RigOp::SetBoneRotation {
                bone: StableId::new("no-such-bone"),
                rotation_rad: 0.1,
                snap_rad: 0.0,
            },
        )
        .expect_err("unknown bone")
        .error_object();
    let (exit, err_c) = cli_err(&sargs(&[
        "rig-set-bone-rotation",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--bone",
        "no-such-bone",
        "--rotation-rad",
        "0.1",
        "--expected-revision",
        &final_rev,
    ]));
    assert_eq!(exit, 5);
    let err_d = client.call_error(
        "rig.set_bone_rotation",
        json!({
            "path": SCENE,
            "bone": "no-such-bone",
            "rotation_rad": 0.1,
            "expected_revision": final_rev,
        }),
    );
    assert_eq!(
        err_c, err_a,
        "CLI unknown-bone error must equal the service error"
    );
    assert_eq!(
        err_d, err_a,
        "MCP unknown-bone error must equal the service error"
    );
    assert_eq!(err_a["code"], "invalid_input");

    // No rejection above mutated anything, on any path.
    assert_eq!(
        current_rig_revision(&doc_a).as_deref(),
        Some(final_rev.as_str())
    );
    let got = cli_ok(&sargs(&["rig-get", "--project-dir", pd, "--path", SCENE]));
    assert_eq!(got["rig"]["rig_revision"], json!(final_rev));
    let got = client.call("rig.get", json!({ "path": SCENE }));
    assert_eq!(got["rig"]["rig_revision"], json!(final_rev));

    client.shutdown();
}

// ── TASK-794: WebMCP rig lane shared golden ──────────────────────

const GOLDEN_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/rig-webmcp-golden.json"
);
const WEBMCP_SCENE_ID: &str = "webmcp-rig";
const WEBMCP_SCENE_NAME: &str = "WebMCP Rig";

fn webmcp_empty_doc() -> SceneDocument {
    SceneDocument {
        scene_id: WEBMCP_SCENE_ID.to_string(),
        name: WEBMCP_SCENE_NAME.to_string(),
        ..Default::default()
    }
}

/// The five-mutation TASK-794 WebMCP lane scenario, in order: two
/// instances (`hero_b` selected) and a walk clip with a `chest`
/// rotation key, edited through the same rig service every surface
/// shares.
fn webmcp_ops(facts: &Facts) -> Vec<(&'static str, RigOp)> {
    vec![
        (
            "rig.create",
            RigOp::CreateFromTemplateSlug {
                slug: "biped".to_string(),
                size: 180.0,
                seed: 42,
            },
        ),
        (
            "rig.add_instance",
            RigOp::AddInstance {
                definition_id: facts.definition_id.clone(),
                instance_id: StableId::new("hero_b"),
            },
        ),
        (
            "rig.generate_walk_clip",
            RigOp::GenerateWalkClip {
                clip_name: "walk".to_string(),
            },
        ),
        (
            "rig.edit_clip_rotation_key",
            RigOp::EditClipRotationKey {
                clip_name: "walk".to_string(),
                bone: StableId::new("chest"),
                key_index: 0,
                rotation_rad: 0.5,
            },
        ),
        (
            "rig.set_instance_bone_rotation",
            RigOp::SetInstanceBoneRotation {
                instance_id: StableId::new("hero_b"),
                bone: StableId::new("chest"),
                rotation_rad: 0.75,
                snap_rad: 0.0,
            },
        ),
    ]
}

/// Bounded `RigInfo` summary computed exactly like the WebMCP
/// adapter's `rigSummary`: ids/counts read over the normalized
/// state JSON (selected instance resolved against its
/// definition), so GUI, WebMCP, CLI, SDK and MCP compare the same
/// projection.
fn summary_from_state_json(state: &Value, rig_revision: &str) -> Value {
    let definitions = state["definitions"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let instances = state["instances"].as_array().cloned().unwrap_or_default();
    let selected_id = state["selected_instance"].as_str();
    let selected = selected_id.and_then(|id| {
        instances
            .iter()
            .find(|instance| instance["id"].as_str() == Some(id))
    });
    let definition_id = selected.and_then(|instance| instance["definition_id"].as_str());
    let definition = definition_id.and_then(|id| {
        definitions
            .iter()
            .find(|candidate| candidate["id"].as_str() == Some(id))
    });
    let skeleton = definition
        .map(|candidate| &candidate["skeleton"])
        .filter(|value| value.is_object())
        .unwrap_or(&state["skeleton"]);
    let slot_rig = definition
        .map(|candidate| &candidate["slot_rig"])
        .filter(|value| value.is_object())
        .unwrap_or(&state["slot_rig"]);
    let bone_count = skeleton["bones"].as_array().map_or(0, Vec::len);
    let skin_ids: Vec<&str> = slot_rig["skins"]
        .as_array()
        .map(|skins| {
            skins
                .iter()
                .filter_map(|skin| skin["id"].as_str())
                .collect()
        })
        .unwrap_or_default();
    let clips_value = selected
        .map(|instance| &instance["clips"])
        .unwrap_or(&state["clips"]);
    let clip_names: Vec<&str> = clips_value
        .as_array()
        .map(|clips| {
            clips
                .iter()
                .filter_map(|clip| clip["name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    let active_skin = selected
        .map(|instance| &instance["active_skin"])
        .unwrap_or(&state["active_skin"]);
    let active_clip = selected
        .map(|instance| &instance["active_clip"])
        .unwrap_or(&state["active_clip"]);
    let definition_ids: Vec<&str> = definitions
        .iter()
        .filter_map(|entry| entry["id"].as_str())
        .collect();
    let instance_ids: Vec<&str> = instances
        .iter()
        .filter_map(|entry| entry["id"].as_str())
        .collect();
    json!({
        "rig_revision": rig_revision,
        "bone_count": bone_count,
        "skin_ids": skin_ids,
        "active_skin": active_skin.as_str(),
        "clip_names": clip_names,
        "active_clip": active_clip.as_str(),
        "definition_ids": definition_ids,
        "instance_ids": instance_ids,
        "selected_instance": selected_id,
    })
}

/// Path A (reference): the TASK-794 scenario on the shared rig
/// service, then the three typed rejections on the final state.
/// Returns the per-step records, the final document and the error
/// objects the other surfaces must reproduce byte-for-byte.
fn run_webmcp_service(facts: &Facts) -> (Vec<Value>, SceneDocument, Value) {
    let service = RigService::new(Principal::Agent("rig-webmcp-golden".to_string()));
    let mut doc = webmcp_empty_doc();
    let mut expected = Some(String::new());
    let mut steps = Vec::new();
    for (tool, op) in webmcp_ops(facts) {
        let outcome = service
            .apply_op(&doc, expected.as_deref(), &op)
            .unwrap_or_else(|e| panic!("golden service op {tool}: {e}"));
        let after = outcome
            .delta
            .after_revision
            .clone()
            .expect("after revision");
        let changed = outcome.delta.changed.clone();
        commit(&mut doc, outcome);
        assert_eq!(current_rig_revision(&doc).as_deref(), Some(after.as_str()));
        expected = Some(after.clone());
        steps.push(json!({
            "tool": tool,
            "rig_revision": after,
            "changed": changed,
        }));
    }
    let revisions: Vec<String> = steps
        .iter()
        .map(|step| step["rig_revision"].as_str().unwrap().to_string())
        .collect();
    let stale = service
        .apply_op(
            &doc,
            Some(&revisions[3]),
            &RigOp::SetInstanceBoneRotation {
                instance_id: StableId::new("hero_b"),
                bone: StableId::new("chest"),
                rotation_rad: 0.9,
                snap_rad: 0.0,
            },
        )
        .expect_err("stale revision must be refused")
        .error_object();
    let unknown_instance = service
        .apply_op(
            &doc,
            Some(&revisions[4]),
            &RigOp::SetInstanceBoneRotation {
                instance_id: StableId::new("no-such-inst"),
                bone: StableId::new("chest"),
                rotation_rad: 0.1,
                snap_rad: 0.0,
            },
        )
        .expect_err("unknown instance must be refused")
        .error_object();
    let unknown_bone = service
        .apply_op(
            &doc,
            Some(&revisions[4]),
            &RigOp::SetInstanceBoneRotation {
                instance_id: StableId::new("hero_b"),
                bone: StableId::new("no-such-bone"),
                rotation_rad: 0.1,
                snap_rad: 0.0,
            },
        )
        .expect_err("unknown bone must be refused")
        .error_object();
    let errors = json!({
        "stale_revision": stale,
        "unknown_instance": unknown_instance,
        "unknown_bone": unknown_bone,
    });
    (steps, doc, errors)
}

/// Path C: the same TASK-794 scenario through the CLI dispatch on a
/// temp project; revisions, changed sections and error objects must
/// equal the reference, and `rig-get` must carry the same summary.
fn run_webmcp_via_cli(
    facts: &Facts,
    steps: &[Value],
    errors: &Value,
    summary: &Value,
    dir: &TempDir,
) {
    let pd = dir.path().to_str().unwrap();
    cli_ok(&sargs(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--scene-id",
        WEBMCP_SCENE_ID,
        "--name",
        WEBMCP_SCENE_NAME,
    ]));
    let base = |sub: &str| sargs(&[sub, "--project-dir", pd, "--path", SCENE]);
    let step = |args: Vec<String>, index: usize| -> String {
        let out = cli_ok(&args);
        let rev = out["rig_revision"]
            .as_str()
            .expect("rig_revision")
            .to_string();
        assert_eq!(
            rev, steps[index]["rig_revision"],
            "CLI step {index} revision diverges from the service path"
        );
        assert_eq!(
            out["delta"]["changed"], steps[index]["changed"],
            "CLI step {index} changed sections diverge from the service path"
        );
        rev
    };
    let with_rev = |sub: &str, extra: &[&str], rev: &str| {
        let mut a = base(sub);
        a.extend(extra.iter().map(|s| s.to_string()));
        a.extend(sargs(&["--expected-revision", rev]));
        a
    };
    let r1 = step(
        {
            let mut a = base("rig-create");
            a.extend(sargs(&[
                "--slug",
                "biped",
                "--size",
                "180",
                "--expected-revision",
                "",
            ]));
            a
        },
        0,
    );
    let r2 = step(
        with_rev(
            "rig-add-instance",
            &[
                "--definition-id",
                facts.definition_id.as_str(),
                "--instance-id",
                "hero_b",
            ],
            &r1,
        ),
        1,
    );
    let r3 = step(
        with_rev("rig-generate-walk-clip", &["--clip-name", "walk"], &r2),
        2,
    );
    let r4 = step(
        with_rev(
            "rig-edit-clip-rotation-key",
            &[
                "--clip-name",
                "walk",
                "--bone",
                "chest",
                "--key-index",
                "0",
                "--rotation-rad",
                "0.5",
            ],
            &r3,
        ),
        3,
    );
    let r5 = step(
        with_rev(
            "rig-set-instance-bone-rotation",
            &[
                "--instance-id",
                "hero_b",
                "--bone",
                "chest",
                "--rotation-rad",
                "0.75",
            ],
            &r4,
        ),
        4,
    );

    // Typed errors, byte-equal to the service error objects.
    let (exit, err) = cli_err(&with_rev(
        "rig-set-instance-bone-rotation",
        &[
            "--instance-id",
            "hero_b",
            "--bone",
            "chest",
            "--rotation-rad",
            "0.9",
        ],
        &r4,
    ));
    assert_eq!(exit, 4);
    assert_eq!(err, errors["stale_revision"], "CLI stale-revision error");
    let (exit, err) = cli_err(&with_rev(
        "rig-set-instance-bone-rotation",
        &[
            "--instance-id",
            "no-such-inst",
            "--bone",
            "chest",
            "--rotation-rad",
            "0.1",
        ],
        &r5,
    ));
    assert_eq!(exit, 3);
    assert_eq!(err, errors["unknown_instance"], "CLI unknown-instance error");
    let (exit, err) = cli_err(&with_rev(
        "rig-set-instance-bone-rotation",
        &[
            "--instance-id",
            "hero_b",
            "--bone",
            "no-such-bone",
            "--rotation-rad",
            "0.1",
        ],
        &r5,
    ));
    assert_eq!(exit, 5);
    assert_eq!(err, errors["unknown_bone"], "CLI unknown-bone error");

    // Nothing was mutated by any refusal; the RigInfo projection
    // equals the shared summary field by field (minus `path`).
    let got = cli_ok(&sargs(&["rig-get", "--project-dir", pd, "--path", SCENE]));
    assert_eq!(got["rig"]["rig_revision"], json!(r5));
    for field in [
        "rig_revision",
        "bone_count",
        "skin_ids",
        "active_skin",
        "clip_names",
        "active_clip",
        "definition_ids",
        "instance_ids",
        "selected_instance",
    ] {
        assert_eq!(
            got["rig"][field], summary[field],
            "CLI RigInfo field `{field}` diverges from the shared summary"
        );
    }
}

/// Path D: the real `editor-mcp-server` binary over stdio on its own
/// temp project; revisions, changed sections, error objects and
/// `rig.get` summary must equal the reference.
fn run_webmcp_via_mcp(
    facts: &Facts,
    steps: &[Value],
    errors: &Value,
    summary: &Value,
    dir: &TempDir,
) {
    let mut client = McpClient::spawn(dir.path());
    client.handshake();
    client.call(
        "scene.create",
        json!({ "path": SCENE, "scene_id": WEBMCP_SCENE_ID, "name": WEBMCP_SCENE_NAME }),
    );
    let step = |client: &mut McpClient, name: &str, args: Value, index: usize| -> String {
        let out = client.call(name, args);
        let rev = out["rig_revision"]
            .as_str()
            .expect("rig_revision")
            .to_string();
        assert_eq!(
            rev, steps[index]["rig_revision"],
            "MCP {name} step {index} revision diverges from the service path"
        );
        assert_eq!(
            out["delta"]["changed"], steps[index]["changed"],
            "MCP {name} step {index} changed sections diverge from the service path"
        );
        rev
    };
    let with = |mut args: serde_json::Map<String, Value>, rev: &str| {
        args.insert("path".to_string(), json!(SCENE));
        args.insert("expected_revision".to_string(), json!(rev));
        Value::Object(args)
    };
    let r1 = step(
        &mut client,
        "rig.create",
        json!({ "path": SCENE, "slug": "biped", "size": 180.0, "expected_revision": "" }),
        0,
    );
    let r2 = step(
        &mut client,
        "rig.add_instance",
        with(
            json!({ "definition_id": facts.definition_id.as_str(), "instance_id": "hero_b" })
                .as_object()
                .unwrap()
                .clone(),
            &r1,
        ),
        1,
    );
    let r3 = step(
        &mut client,
        "rig.generate_walk_clip",
        with(
            json!({ "clip_name": "walk" }).as_object().unwrap().clone(),
            &r2,
        ),
        2,
    );
    let r4 = step(
        &mut client,
        "rig.edit_clip_rotation_key",
        with(
            json!({
                "clip_name": "walk",
                "bone": "chest",
                "key_index": 0,
                "rotation_rad": 0.5,
            })
            .as_object()
            .unwrap()
            .clone(),
            &r3,
        ),
        3,
    );
    let r5 = step(
        &mut client,
        "rig.set_instance_bone_rotation",
        with(
            json!({
                "instance_id": "hero_b",
                "bone": "chest",
                "rotation_rad": 0.75,
            })
            .as_object()
            .unwrap()
            .clone(),
            &r4,
        ),
        4,
    );

    let err = client.call_error(
        "rig.set_instance_bone_rotation",
        with(
            json!({ "instance_id": "hero_b", "bone": "chest", "rotation_rad": 0.9 })
                .as_object()
                .unwrap()
                .clone(),
            &r4,
        ),
    );
    assert_eq!(err, errors["stale_revision"], "MCP stale-revision error");
    let err = client.call_error(
        "rig.set_instance_bone_rotation",
        with(
            json!({ "instance_id": "no-such-inst", "bone": "chest", "rotation_rad": 0.1 })
                .as_object()
                .unwrap()
                .clone(),
            &r5,
        ),
    );
    assert_eq!(
        err, errors["unknown_instance"],
        "MCP unknown-instance error"
    );
    let err = client.call_error(
        "rig.set_instance_bone_rotation",
        with(
            json!({ "instance_id": "hero_b", "bone": "no-such-bone", "rotation_rad": 0.1 })
                .as_object()
                .unwrap()
                .clone(),
            &r5,
        ),
    );
    assert_eq!(err, errors["unknown_bone"], "MCP unknown-bone error");

    let got = client.call("rig.get", json!({ "path": SCENE }));
    assert_eq!(got["rig"]["rig_revision"], json!(r5));
    for field in [
        "rig_revision",
        "bone_count",
        "skin_ids",
        "active_skin",
        "clip_names",
        "active_clip",
        "definition_ids",
        "instance_ids",
        "selected_instance",
    ] {
        assert_eq!(
            got["rig"][field], summary[field],
            "MCP RigInfo field `{field}` diverges from the shared summary"
        );
    }
    client.shutdown();
}

/// TASK-794: proves the committed WebMCP golden equals the real
/// service, CLI and MCP outputs from the same initial document and
/// scenario (created golden written under `RIG_WEBMCP_GOLDEN_UPDATE=1`).
/// The browser lane (`frontend/tests/webmcp-real-session.spec.ts`)
/// replays this exact scenario and confronts GUI and WebMCP against
/// the golden — never against each other alone.
#[test]
fn task794_webmcp_rig_lane_golden_matches_service_cli_and_mcp() {
    let facts = template_facts();
    let (steps, doc, errors) = run_webmcp_service(&facts);
    let revisions: Vec<String> = steps
        .iter()
        .map(|step| step["rig_revision"].as_str().expect("revision").to_string())
        .collect();
    assert_eq!(steps.len(), 5);
    assert_eq!(steps[0]["tool"], "rig.create");
    assert_eq!(steps[4]["tool"], "rig.set_instance_bone_rotation");
    assert_eq!(errors["stale_revision"]["code"], "revision_conflict");
    assert_eq!(
        errors["stale_revision"]["expected_revision"],
        json!(revisions[3])
    );
    assert_eq!(
        errors["stale_revision"]["actual_revision"],
        json!(revisions[4])
    );
    assert_eq!(errors["unknown_instance"]["code"], "unknown_instance");
    assert_eq!(errors["unknown_instance"]["instance"], "no-such-inst");
    assert_eq!(errors["unknown_bone"]["code"], "invalid_input");

    let state_value = serde_json::to_value(doc.rig_studio().expect("rig studio state")).unwrap();
    assert_eq!(
        current_rig_revision(&doc).as_deref(),
        Some(revisions[4].as_str())
    );
    let summary = summary_from_state_json(&state_value, &revisions[4]);
    assert_eq!(summary["instance_ids"].as_array().map(Vec::len), Some(2));
    assert_eq!(summary["clip_names"], json!(["walk"]));
    assert_eq!(summary["active_clip"], json!("walk"));
    assert_eq!(summary["selected_instance"], json!("hero_b"));

    // AC1: two instances; chest key 0.5 in the selected instance's
    // walk clip; chest pose rotation 0.75 only on hero_b; the other
    // (default) instance keeps its own empty pose.
    let instances = state_value["instances"].as_array().expect("instances");
    let default_instance = instances
        .iter()
        .find(|instance| instance["id"] == json!(facts.first_instance.as_str()))
        .expect("default instance");
    let hero_b = instances
        .iter()
        .find(|instance| instance["id"] == json!("hero_b"))
        .expect("hero_b instance");
    assert_eq!(
        default_instance["pose"]["overrides"],
        json!({}),
        "default instance must stay untouched"
    );
    assert_eq!(
        hero_b["pose"]["overrides"]["chest"]["rotation_rad"],
        json!(0.75)
    );
    let walk_clip = hero_b["clips"]
        .as_array()
        .expect("clips")
        .iter()
        .find(|clip| clip["name"] == json!("walk"))
        .expect("walk clip");
    let chest_track = walk_clip["tracks"]
        .as_array()
        .expect("tracks")
        .iter()
        .find(|track| track["bone"] == json!("chest"))
        .expect("chest track");
    assert_eq!(chest_track["rotation"][0]["rotation_rad"], json!(0.5));

    // C: CLI dispatch on its own temp project.
    let cli_dir = TempDir::new("webmcp-cli");
    run_webmcp_via_cli(&facts, &steps, &errors, &summary, &cli_dir);
    // D: real MCP stdio binary on its own temp project.
    let mcp_dir = TempDir::new("webmcp-mcp");
    run_webmcp_via_mcp(&facts, &steps, &errors, &summary, &mcp_dir);

    let golden = json!({
        "task": "TASK-794",
        "scene": { "scene_id": WEBMCP_SCENE_ID, "name": WEBMCP_SCENE_NAME },
        "steps": steps,
        "errors": errors,
        "final": {
            "summary": summary,
            "definition_id": facts.definition_id.as_str(),
            "default_instance": facts.first_instance.as_str(),
            "default_instance_overrides": default_instance["pose"]["overrides"],
            "hero_b_overrides": hero_b["pose"]["overrides"],
            "hero_b_chest_clip_key0": chest_track["rotation"][0]["rotation_rad"],
        },
    });
    if std::env::var("RIG_WEBMCP_GOLDEN_UPDATE").as_deref() == Ok("1") {
        let pretty = serde_json::to_string_pretty(&golden).expect("golden serializes") + "\n";
        std::fs::write(GOLDEN_PATH, pretty).expect("write golden");
    } else {
        let raw = std::fs::read_to_string(GOLDEN_PATH)
            .unwrap_or_else(|e| panic!("read {GOLDEN_PATH}: {e}"));
        let stored: Value = serde_json::from_str(&raw).expect("golden is JSON");
        assert_eq!(
            stored, golden,
            "rig-webmcp-golden.json diverges from the service/CLI/MCP run: regenerate with RIG_WEBMCP_GOLDEN_UPDATE=1 and review the diff"
        );
    }
}

/// TASK-794 AC3 (permission channel): under `--read-only` the MCP
/// server refuses the two rig mutation tools before dispatch
/// (`permission_denied` naming the required `project.external-write`
/// permission) and `rig.get` keeps working; the stored document is
/// untouched by the refusals. The refused tool is identified by
/// channel: this gate is the MCP channel's real enforcement. The
/// browser WebMCP lane has no permission tier over the local open
/// session (its catalog `required_permission` stays advisory, see
/// `docs/security-mcp-codemode-identity.md`), which the frontend
/// real-session spec asserts from `describe` metadata while the
/// session-changed/stale-refusal operations are identified by their
/// WebMCP tool names.
#[test]
fn read_only_mcp_denies_rig_mutations_without_touching_document() {
    let facts = template_facts();
    let dir = TempDir::new("rig-readonly");
    let pd = dir.path().to_str().unwrap();
    cli_ok(&sargs(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--scene-id",
        WEBMCP_SCENE_ID,
        "--name",
        WEBMCP_SCENE_NAME,
    ]));
    let base = |sub: &str| sargs(&[sub, "--project-dir", pd, "--path", SCENE]);
    let mut args = base("rig-create");
    args.extend(sargs(&[
        "--slug",
        "biped",
        "--size",
        "180",
        "--expected-revision",
        "",
    ]));
    let r1 = cli_ok(&args)["rig_revision"]
        .as_str()
        .unwrap()
        .to_string();
    let mut args = base("rig-add-instance");
    args.extend(sargs(&[
        "--definition-id",
        facts.definition_id.as_str(),
        "--instance-id",
        "hero_b",
        "--expected-revision",
        &r1,
    ]));
    let r2 = cli_ok(&args)["rig_revision"]
        .as_str()
        .unwrap()
        .to_string();
    let mut args = base("rig-generate-walk-clip");
    args.extend(sargs(&[
        "--clip-name",
        "walk",
        "--expected-revision",
        &r2,
    ]));
    let r3 = cli_ok(&args)["rig_revision"]
        .as_str()
        .unwrap()
        .to_string();

    let mut client = McpClient::spawn_with_args(dir.path(), &["--read-only"]);
    client.handshake();
    // Reads keep working under --read-only.
    let got = client.call("rig.get", json!({ "path": SCENE }));
    assert_eq!(got["rig"]["rig_revision"], json!(r3));

    let refused_set = client.call_error(
        "rig.set_instance_bone_rotation",
        json!({
            "path": SCENE,
            "instance_id": "hero_b",
            "bone": "chest",
            "rotation_rad": 0.75,
            "expected_revision": r3,
        }),
    );
    assert_eq!(
        refused_set["code"], "permission_denied",
        "{refused_set}"
    );
    let message = refused_set["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("tool `rig.set_instance_bone_rotation`"),
        "refusal must identify the operation by channel tool name: {refused_set}"
    );
    assert!(
        message.contains("requires project.external-write (effect external-write); server is --read-only"),
        "refusal must name the channel permission gate: {refused_set}"
    );
    assert!(
        refused_set["next_action"]
            .as_str()
            .unwrap_or_default()
            .contains("remove --read-only"),
        "refusal must state the channel authorization path: {refused_set}"
    );

    let refused_edit = client.call_error(
        "rig.edit_clip_rotation_key",
        json!({
            "path": SCENE,
            "clip_name": "walk",
            "bone": "chest",
            "key_index": 0,
            "rotation_rad": 0.5,
            "expected_revision": r3,
        }),
    );
    assert_eq!(
        refused_edit["code"], "permission_denied",
        "{refused_edit}"
    );
    assert!(
        refused_edit["message"]
            .as_str()
            .unwrap_or_default()
            .contains("tool `rig.edit_clip_rotation_key`"),
        "refusal must identify the operation by channel tool name: {refused_edit}"
    );
    client.shutdown();

    // Neither refusal touched the stored document.
    let after = cli_ok(&sargs(&["rig-get", "--project-dir", pd, "--path", SCENE]));
    assert_eq!(after["rig"]["rig_revision"], json!(r3));
    let opened = cli_ok(&sargs(&["open", "--project-dir", pd, "--path", SCENE]));
    let doc: SceneDocument = serde_json::from_value(opened["scene"].clone()).unwrap();
    let state = doc.rig_studio().expect("rig persisted");
    let hero_b = state
        .instances
        .iter()
        .find(|instance| instance.id.as_str() == "hero_b")
        .expect("hero_b instance");
    assert!(
        hero_b.pose.overrides.is_empty(),
        "refused rotation must not write a pose override"
    );
    let clip = hero_b
        .clips
        .iter()
        .find(|clip| clip.name == "walk")
        .expect("walk clip");
    let track = clip
        .tracks
        .iter()
        .find(|track| track.bone.as_str() == "chest")
        .expect("chest track");
    assert_ne!(
        track.rotation[0].rotation_rad, 0.5,
        "refused key edit must not write the requested value"
    );
}

// ── TASK-760: scope visibility at the service boundary ──

fn task760_service() -> RigService {
    RigService::new(Principal::Agent("task760".to_string()))
}

fn task760_apply(
    service: &RigService,
    doc: &mut SceneDocument,
    op: RigOp,
) -> editor_model::rig_contract::RigOutcome {
    let expected = current_rig_revision(doc);
    let outcome = service
        .apply_op(doc, expected.as_deref(), &op)
        .expect("task760 op applies");
    editor_bevy::processor::apply(doc, &outcome.envelope.command)
        .expect("outcome envelope applies through the processor");
    outcome
}

#[test]
fn task760_ac2_service_ops_read_back_and_invalid_weight_preserves_revision() {
    let service = task760_service();
    let mut doc = empty_doc();
    let created = task760_apply(
        &service,
        &mut doc,
        RigOp::CreateFromTemplateSlug {
            slug: "biped".to_string(),
            size: 180.0,
            seed: 42,
        },
    );
    let rev0 = current_rig_revision(&doc).expect("rig revision after create");
    assert_eq!(created.delta.after_revision.as_ref(), Some(&rev0));

    // rig.set_ik_target read back through rig.get's revision source
    // (rig_revision over the persisted state) and the stored goal.
    let hand = created
        .state
        .world_positions(None)
        .unwrap()
        .get(&StableId::new("hand_left"))
        .copied()
        .expect("hand_left");
    let (tx, ty) = (hand.x + 20.0, hand.y - 15.0);
    let ik_outcome = task760_apply(&service, &mut doc, RigOp::SetIkTarget { x: tx, y: ty });
    let rev1 = current_rig_revision(&doc).expect("rig revision after ik");
    assert_ne!(rev1, rev0);
    assert_eq!(ik_outcome.delta.after_revision.as_ref(), Some(&rev1));
    let state1 = doc.rig_studio().expect("state after ik");
    assert_eq!(state1.ik_goals.len(), 1);
    assert_eq!(state1.ik_goals[0].effector.as_str(), "hand_left");
    assert!((state1.ik_goals[0].target.x - tx).abs() < 1e-4);
    assert!((state1.ik_goals[0].target.y - ty).abs() < 1e-4);

    // rig.set_vertex_weight read back: renormalised to sum 1 with
    // the dominant bone lifted, visible in the persisted document.
    let dominant = state1.skinned_mesh.as_ref().unwrap().weights[0]
        .influences
        .iter()
        .max_by(|a, b| a.weight.total_cmp(&b.weight))
        .unwrap()
        .bone
        .clone();
    task760_apply(
        &service,
        &mut doc,
        RigOp::SetVertexWeight {
            vertex: 0,
            bone: dominant.clone(),
            weight: 3.0,
        },
    );
    let rev2 = current_rig_revision(&doc).expect("rig revision after weight");
    assert_ne!(rev2, rev1);
    let state2 = doc.rig_studio().expect("state after weight");
    let view0 = &state2.skinned_mesh.as_ref().unwrap().weights[0];
    let sum: f32 = view0.influences.iter().map(|i| i.weight).sum();
    assert!((sum - 1.0).abs() < 1e-4, "weights sum to {sum}");
    let applied = view0
        .influences
        .iter()
        .find(|i| i.bone == dominant)
        .expect("dominant influence")
        .weight;
    assert!(applied > 0.5, "dominant renormalised up: {applied}");

    // rig.set_active_skin read back (biped ships one skin; selecting
    // it is the applicable parity step on this template).
    let skin = state2.active_skin.clone();
    task760_apply(
        &service,
        &mut doc,
        RigOp::SetActiveSkin { skin: skin.clone() },
    );
    let state3 = doc.rig_studio().expect("state after skin");
    assert_eq!(state3.active_skin, skin);
    let rev3 = current_rig_revision(&doc).expect("rig revision after skin");

    // Invalid weights (negative, NaN, unknown bone) are rejected
    // and preserve the persisted revision exactly.
    for bad in [
        RigOp::SetVertexWeight {
            vertex: 0,
            bone: dominant.clone(),
            weight: -1.0,
        },
        RigOp::SetVertexWeight {
            vertex: 0,
            bone: dominant.clone(),
            weight: f32::NAN,
        },
        RigOp::SetVertexWeight {
            vertex: 0,
            bone: StableId::new("no_such_bone"),
            weight: 1.0,
        },
    ] {
        assert!(
            service.apply_op(&doc, Some(&rev3), &bad).is_err(),
            "invalid weight op must fail: {bad:?}"
        );
        assert_eq!(
            current_rig_revision(&doc).as_ref(),
            Some(&rev3),
            "invalid weight preserved the revision"
        );
    }
}

#[test]
fn task760_ac3_instance_rotation_isolates_sibling_save_reload_and_undo() {
    let service = task760_service();
    let mut doc = empty_doc();
    let created = task760_apply(
        &service,
        &mut doc,
        RigOp::CreateFromTemplateSlug {
            slug: "biped".to_string(),
            size: 180.0,
            seed: 42,
        },
    );
    let def_id = created.state.definitions[0].id.clone();
    let first = created.state.instances[0].id.clone();
    task760_apply(
        &service,
        &mut doc,
        RigOp::AddInstance {
            definition_id: def_id,
            instance_id: StableId::new("hero_b"),
        },
    );
    task760_apply(
        &service,
        &mut doc,
        RigOp::SelectInstance {
            instance_id: first.clone(),
        },
    );
    let rev_before = current_rig_revision(&doc).expect("revision before edit");
    let state_before = doc.rig_studio().expect("state before edit");
    let sibling_before = state_before
        .instances
        .iter()
        .find(|i| i.id.as_str() == "hero_b")
        .expect("hero_b")
        .clone();
    assert!(
        sibling_before.pose.overrides.is_empty(),
        "hero_b starts at rest pose"
    );

    // rig.set_instance_bone_rotation on A (selected), committed
    // through the production processor so its inverse is captured.
    let expected = current_rig_revision(&doc);
    let outcome = service
        .apply_op(
            &doc,
            expected.as_deref(),
            &RigOp::SetInstanceBoneRotation {
                instance_id: first.clone(),
                bone: StableId::new("forearm_left"),
                rotation_rad: 0.9,
                snap_rad: 0.0,
            },
        )
        .expect("instance rotation applies");
    let inverse = editor_bevy::processor::apply(&mut doc, &outcome.envelope.command)
        .expect("outcome envelope applies through the processor");
    let edited = doc.rig_studio().expect("state after edit");
    let a_rot = edited
        .instances
        .iter()
        .find(|i| i.id == first)
        .expect("instance A")
        .pose
        .overrides
        .get(&StableId::new("forearm_left"))
        .and_then(|o| o.rotation_rad)
        .expect("A forearm override");
    assert!((a_rot - 0.9).abs() < 1e-6, "A rotation {a_rot}");
    let b_after = edited
        .instances
        .iter()
        .find(|i| i.id.as_str() == "hero_b")
        .expect("hero_b after edit")
        .clone();
    assert_eq!(b_after, sibling_before, "editing A left B intact");

    // Save and reopen (document JSON roundtrip) preserves the
    // A/B separation exactly.
    let rev_edited = current_rig_revision(&doc).expect("revision after edit");
    let json = serde_json::to_string(&doc).expect("document serializes");
    let reopened: SceneDocument = serde_json::from_str(&json).expect("document reopens");
    assert_eq!(
        current_rig_revision(&reopened).as_ref(),
        Some(&rev_edited),
        "reopened document keeps the edited revision"
    );
    let reopened_state = reopened.rig_studio().expect("reopened rig state");
    assert_eq!(
        reopened_state, edited,
        "reopened rig state equals edited state"
    );

    // Undo (processor inverse) reverts only the expected edit:
    // A returns to the pre-edit pose, B stays byte-identical.
    editor_bevy::processor::apply(&mut doc, &inverse).expect("undo applies");
    let undone = doc.rig_studio().expect("state after undo");
    assert_eq!(undone, state_before, "undo restored the pre-edit state");
    assert_eq!(
        current_rig_revision(&doc).as_ref(),
        Some(&rev_before),
        "undo restored the pre-edit revision"
    );
    let b_undone = undone
        .instances
        .iter()
        .find(|i| i.id.as_str() == "hero_b")
        .expect("hero_b after undo")
        .clone();
    assert_eq!(b_undone, sibling_before, "undo left B intact");
}
