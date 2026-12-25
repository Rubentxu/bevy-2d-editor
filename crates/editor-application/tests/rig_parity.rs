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
//! Declared NOT_RUN here (never PASS by inventory): Code Mode
//! *execution* (allowlist derivation is asserted; running a rig
//! program needs a reachable OpenSandbox provider and fails
//! closed with `provider_unavailable` without one — see
//! `code_mode.rs`), the browser WebMCP surface (rig ops carry no
//! `WebMcp` passport surface) and typed TS SDK methods (the SDK
//! persistent/`args` transport is path C's dispatch; no TS rig
//! methods exist yet). GUI execution is the WASM bridge over
//! path B's port (browser-only; not run headless here).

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
    let mut doc = SceneDocument::default();
    doc.scene_id = "rig-parity".to_string();
    doc.name = "Rig Parity".to_string();
    doc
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
        let mut child = Command::new(mcp_binary())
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
    for name in RIG_TOOL_NAMES {
        assert!(
            mcp_tools.iter().any(|t| t == name),
            "MCP tool {name} derived"
        );
        assert!(
            codemode_tools.iter().any(|t| t == name),
            "Code Mode allowlist {name} derived"
        );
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
