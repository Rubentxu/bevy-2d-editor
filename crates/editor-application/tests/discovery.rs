//! TASK-249 (AC1): contextual discovery + composition
//! plans across surfaces.
//!
//! - A paginated discovery query over a stored scene
//!   returns references that resolve for real (every
//!   semantic ref re-resolves against the parsed document)
//!   and the capabilities available for the context.
//! - A plan needing an absent capability reports the block
//!   naming that capability (SDK and CLI agree); validation
//!   writes nothing to the project.
//! - A stale selection fails discovery with the typed
//!   `revision_conflict` on the CLI (exit 4).
//! - The MCP stdio binary serves `discovery.query` /
//!   `discovery.plan` through the same dispatch as the CLI:
//!   payloads are equal for the same query/plan.
//!
//! Declared NOT_RUN: GUI/WebMCP surfaces (no browser bridge
//! handler wired — passports declare Cli/Sdk/Mcp/CodeMode),
//! plan execution (validation only), real browser GUI.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use editor_application::discovery::{CompositionPlan, DiscoveryQuery, PlanStep, StepStatus};
use editor_application::scene_cli::{ExecResult, execute};
use editor_application::scene_service::SceneService;
use editor_bevy::operation_log::ProcessorApply;
use editor_model::ComponentInstance;
use editor_model::SceneDocument;
use editor_model::document::Entity;
use editor_model::ids::{LocalId, StableId};
use editor_model::semantic_selection::{ResolutionContext, Selection, SemanticRef, resolve_ref};
use editor_protocol::CapabilitySurface;
use editor_protocol::lenses::LensKind;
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
            "bevy2d-discovery-{tag}-{}-{n}-{nanos}",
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

fn sprite_entity(id: &str, name: &str) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: name.to_string(),
        parent: None,
        components: vec![ComponentInstance {
            type_id: editor_model::schema::ComponentTypeId::new("editor.Sprite2D"),
            values: json!({ "clip": "walk" }),
        }],
        extension_data: BTreeMap::new(),
    }
}

/// Stored scene with a hero and an npc sprite entity.
/// Returns (service, parsed doc as stored).
fn project_with_scene(dir: &Path) -> (SceneService, SceneDocument) {
    let service = SceneService::open_project(dir).expect("open project");
    let info = service.create(SCENE, "main", None).expect("create scene");
    let mut doc = SceneDocument::default();
    doc.scene_id = "main".to_string();
    doc.name = "main".to_string();
    doc.entities.push(sprite_entity("hero", "Hero"));
    doc.entities.push(sprite_entity("npc", "Npc"));
    service
        .save(SCENE, &doc, Some(&info.revision))
        .expect("save scene");
    let (_, parsed) = service.open(SCENE).expect("reopen scene");
    (service, parsed)
}

fn hero_query(doc: &SceneDocument) -> DiscoveryQuery {
    DiscoveryQuery {
        selection: Some(Selection::single(SemanticRef::for_entity(
            doc,
            StableId::new("hero"),
        ))),
        scene_lenses: vec![LensKind::Visual, LensKind::Testing],
        design_lenses: vec!["assets".to_string()],
        surface: Some(CapabilitySurface::Mcp),
        limit: 100,
        ..DiscoveryQuery::default()
    }
}

#[test]
fn sdk_and_cli_discovery_agree_and_refs_really_resolve() {
    let dir = TempDir::new("agree");
    let (service, doc) = project_with_scene(dir.path());
    let query = hero_query(&doc);

    // SDK route.
    let sdk = service.discover_at(SCENE, &query).expect("sdk discovers");
    assert_eq!(sdk.context_target_kinds, vec!["entity"]);
    assert!(
        sdk.refs.iter().all(|r| r.resolves),
        "every ref verified: {:?}",
        sdk.refs
    );
    for r in &sdk.refs {
        if let Some(semantic_ref) = &r.semantic_ref {
            resolve_ref(&doc, &ResolutionContext::default(), semantic_ref)
                .expect("returned ref really resolves against stored doc");
        }
    }
    assert!(
        sdk.refs.iter().any(|r| r.ref_path == "entities/hero"),
        "context ref present: {:?}",
        sdk.refs.iter().map(|r| &r.ref_path).collect::<Vec<_>>()
    );
    assert!(
        !sdk.refs.iter().any(|r| r.ref_path == "entities/npc"),
        "unselected entity scoped out"
    );
    let self_hit = sdk
        .capabilities
        .iter()
        .find(|hit| hit.id == "discovery.query")
        .expect("discovery.query lists itself as available for MCP");
    assert!(self_hit.implemented && self_hit.authorized && self_hit.verified);

    // CLI route: identical result payload.
    let query_json = serde_json::to_string(&query).expect("query serializes");
    let envelope = ok(&[
        "discovery-query",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--query",
        &query_json,
    ]);
    assert_eq!(envelope["command"], "discovery-query");
    assert_eq!(
        envelope["result"],
        serde_json::to_value(&sdk).expect("sdk result serializes"),
        "SDK and CLI discovery results must be identical"
    );
}

fn blocked_plan(doc: &SceneDocument) -> CompositionPlan {
    CompositionPlan {
        id: "hero-plan".to_string(),
        intent: None,
        steps: vec![
            PlanStep {
                id: "resolve-it".to_string(),
                capability: "bogus.capability".to_string(),
                depends_on: Vec::new(),
                target: Some(SemanticRef::for_entity(doc, StableId::new("hero"))),
                note: String::new(),
            },
            PlanStep {
                id: "use-it".to_string(),
                capability: "selection.resolve".to_string(),
                depends_on: vec!["resolve-it".to_string()],
                target: None,
                note: String::new(),
            },
        ],
        gaps: vec!["cape physics deferred".to_string()],
    }
}

#[test]
fn plan_blocked_by_name_via_sdk_and_cli_and_project_untouched() {
    let dir = TempDir::new("plan");
    let (service, doc) = project_with_scene(dir.path());
    let plan = blocked_plan(&doc);
    let scene_file = dir.path().join(SCENE);
    let bytes_before = std::fs::read(&scene_file).expect("scene bytes before");

    // SDK route: blocked naming the absent capability.
    let report = service.plan_at(SCENE, &plan).expect("sdk validates plan");
    assert!(!report.ready);
    assert_eq!(report.declared_gaps, vec!["cape physics deferred"]);
    match &report.steps[0].status {
        StepStatus::BlockedUnknownCapability { capability } => {
            assert_eq!(capability, "bogus.capability");
        }
        other => panic!("expected unknown-capability block, got {other:?}"),
    }
    match &report.steps[1].status {
        StepStatus::BlockedDependency { blocked_step } => {
            assert_eq!(blocked_step, "resolve-it");
        }
        other => panic!("expected dependency block, got {other:?}"),
    }

    // CLI route: same report; a blocked plan is a successful
    // computation (exit 0), and the project bytes do not move.
    let plan_json = serde_json::to_string(&plan).expect("plan serializes");
    let envelope = ok(&[
        "discovery-plan",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--plan",
        &plan_json,
    ]);
    assert_eq!(envelope["command"], "discovery-plan");
    assert_eq!(
        envelope["report"],
        serde_json::to_value(&report).expect("sdk report serializes"),
        "SDK and CLI plan reports must be identical"
    );
    assert_eq!(envelope["report"]["ready"], json!(false));
    assert_eq!(
        envelope["report"]["steps"][0]["capability"],
        json!("bogus.capability")
    );
    assert_eq!(
        std::fs::read(&scene_file).expect("scene bytes after"),
        bytes_before,
        "plan validation must not modify the project"
    );
}

#[test]
fn stale_selection_discovery_is_typed_conflict_on_cli() {
    let dir = TempDir::new("stale");
    let (service, doc) = project_with_scene(dir.path());
    let query = hero_query(&doc);
    let query_json = serde_json::to_string(&query).expect("query serializes");

    // Another writer moves the scene: observed revision stale.
    let (_, mut moved) = service.open(SCENE).expect("reopen");
    moved.entities[0].name = "HeroMoved".to_string();
    let before = service.get(SCENE).expect("info before move");
    service
        .save(SCENE, &moved, Some(&before.revision))
        .expect("save move");

    let out = run(&[
        "discovery-query",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--query",
        &query_json,
    ]);
    assert_eq!(out.exit_code, 4, "stderr: {}", out.stderr);
    assert!(out.stdout.is_empty(), "failure writes nothing to stdout");
    let envelope: Value = serde_json::from_str(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["command"], "discovery-query");
    assert_eq!(envelope["error"]["code"], "revision_conflict");
    assert_eq!(envelope["error"]["target_kind"], "entity");
}

// ── Minimal MCP stdio client (pattern from `mcp_stdio.rs`) ──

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
                "clientInfo": { "name": "task249-test", "version": "0.1.0" }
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
        let deadline = Duration::from_secs(30);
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

    fn shutdown(mut self) {
        drop(self.stdin.take());
        let _ = self._child.0.wait();
    }
}

#[test]
fn mcp_discovery_query_and_plan_match_cli_envelopes() {
    let dir = TempDir::new("mcp");
    let (_service, doc) = project_with_scene(dir.path());
    let query = hero_query(&doc);
    let plan = blocked_plan(&doc);
    let query_value = serde_json::to_value(&query).expect("query value");
    let plan_value = serde_json::to_value(&plan).expect("plan value");

    // CLI reference envelopes (same dispatch MCP funnels through).
    let cli_query = ok(&[
        "discovery-query",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--query",
        &serde_json::to_string(&query).unwrap(),
    ]);
    let cli_plan = ok(&[
        "discovery-plan",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--plan",
        &serde_json::to_string(&plan).unwrap(),
    ]);

    let mut client = McpClient::spawn(dir.path());
    let listed = client.request("tools/list", json!({}));
    let names: Vec<&str> = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in ["discovery.query", "discovery.plan"] {
        assert!(
            names.contains(&expected),
            "tools/list missing {expected}: {names:?}"
        );
    }

    let mcp_query = client.call(
        "discovery.query",
        json!({ "path": SCENE, "query": query_value }),
    );
    assert_eq!(mcp_query["tool"], json!("discovery.query"));
    assert_eq!(
        mcp_query["result"], cli_query["result"],
        "MCP and CLI discovery results must be equivalent"
    );
    assert_eq!(mcp_query["command"], cli_query["command"]);

    let mcp_plan = client.call(
        "discovery.plan",
        json!({ "path": SCENE, "plan": plan_value }),
    );
    assert_eq!(mcp_plan["tool"], json!("discovery.plan"));
    assert_eq!(
        mcp_plan["report"], cli_plan["report"],
        "MCP and CLI plan reports must be equivalent"
    );
    assert_eq!(mcp_plan["report"]["ready"], json!(false));
    client.shutdown();
}

/// TASK-271 (AC2): a discovery query must not offer capabilities
/// on a surface where they are not implemented. The regression
/// this pins: `selection.*`/`change_set.*` passports previously
/// claimed the MCP/CodeMode surfaces although `editor-mcp-server`
/// wires no handler for them, so an MCP-scoped query offered
/// dead tools. Every hit must carry the queried surface, the
/// named absences must stay absent, and the surfaces with real
/// paths must keep offering their PG ops.
#[test]
fn discovery_offers_only_capabilities_implemented_on_the_queried_surface() {
    let dir = TempDir::new("surface-scope");
    let (service, doc) = project_with_scene(dir.path());

    fn capability_ids(
        service: &SceneService,
        doc: &SceneDocument,
        surface: CapabilitySurface,
    ) -> Vec<String> {
        let mut ids = Vec::new();
        let mut offset = 0usize;
        loop {
            let query = DiscoveryQuery {
                selection: Some(Selection::single(SemanticRef::for_entity(
                    doc,
                    StableId::new("hero"),
                ))),
                surface: Some(surface),
                limit: 100,
                offset,
                ..DiscoveryQuery::default()
            };
            let page = service
                .discover_at(SCENE, &query)
                .expect("surface-scoped discovery runs");
            ids.extend(page.capabilities.iter().map(|hit| hit.id.clone()));
            for hit in &page.capabilities {
                assert!(
                    hit.surfaces.contains(&surface),
                    "hit {} offered for {surface:?} without that surface: {:?}",
                    hit.id,
                    hit.surfaces
                );
                assert!(hit.implemented && hit.authorized);
            }
            match page.capabilities_next_offset {
                Some(next) => offset = next,
                None => break,
            }
        }
        ids
    }

    // MCP: discovery itself is served; selection/change_set are
    // NOT (no handler wired — TASK-271 passport correction).
    let mcp = capability_ids(&service, &doc, CapabilitySurface::Mcp);
    assert!(mcp.iter().any(|id| id == "discovery.query"), "{mcp:?}");
    assert!(mcp.iter().any(|id| id == "discovery.plan"), "{mcp:?}");
    assert!(mcp.iter().any(|id| id == "gallery.list"), "{mcp:?}");
    assert!(
        mcp.iter().any(|id| id == "editor-playtest.verify"),
        "{mcp:?}"
    );
    assert!(mcp.iter().any(|id| id == "playground.run"), "{mcp:?}");
    for absent in [
        "selection.resolve",
        "selection.annotate",
        "change_set.preview",
        "change_set.apply",
        "change_set.reject",
    ] {
        assert!(
            !mcp.iter().any(|id| id == absent),
            "MCP discovery must not offer {absent} (no MCP handler): {mcp:?}"
        );
    }

    // GUI: playground runs over the graphic lane and the
    // TASK-369 replay bridge serves playtest verify/inspect;
    // the remaining native PG ops have no browser bridge and
    // must not be offered.
    let gui = capability_ids(&service, &doc, CapabilitySurface::Gui);
    assert!(gui.iter().any(|id| id == "playground.run"), "{gui:?}");
    assert!(gui.iter().any(|id| id == "playground.snapshot"), "{gui:?}");
    assert!(
        gui.iter().any(|id| id == "editor-playtest.verify"),
        "{gui:?}"
    );
    assert!(
        gui.iter().any(|id| id == "editor-playtest.inspect"),
        "{gui:?}"
    );
    for absent in [
        "selection.resolve",
        "change_set.apply",
        "discovery.query",
        "gallery.list",
        "editor-playtest.propose_correction",
    ] {
        assert!(
            !gui.iter().any(|id| id == absent),
            "GUI discovery must not offer {absent}: {gui:?}"
        );
    }

    // WebMCP: only the graphic-session playground tools ride it.
    let webmcp = capability_ids(&service, &doc, CapabilitySurface::WebMcp);
    assert!(
        webmcp.iter().any(|id| id == "playground.snapshot"),
        "{webmcp:?}"
    );
    for absent in ["discovery.query", "gallery.list", "editor-playtest.verify"] {
        assert!(
            !webmcp.iter().any(|id| id == absent),
            "WebMCP discovery must not offer {absent}: {webmcp:?}"
        );
    }

    // CLI/SDK/CodeMode keep the full native PG set.
    for surface in [
        CapabilitySurface::Cli,
        CapabilitySurface::Sdk,
        CapabilitySurface::CodeMode,
    ] {
        let ids = capability_ids(&service, &doc, surface);
        for present in ["discovery.query", "gallery.list", "playground.run"] {
            assert!(
                ids.iter().any(|id| id == present),
                "{surface:?} discovery must offer {present}: {ids:?}"
            );
        }
    }
    let cli = capability_ids(&service, &doc, CapabilitySurface::Cli);
    assert!(cli.iter().any(|id| id == "selection.resolve"), "{cli:?}");
    assert!(cli.iter().any(|id| id == "change_set.preview"), "{cli:?}");
}
