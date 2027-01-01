//! TASK-830 (A02 / INT-A02): contrast the four editions in the
//! capability matrix — one significant operation per space,
//! executed on equivalent copies through every executable
//! channel, with declared-vs-proven availability separated.
//!
//! Editions under contrast (semantic ID, per space):
//! - Escena (E1): move entity — `component.set_field`
//!   (`translation.x` -270 → 42 on `hero`, by ID).
//! - Sprite y Atlas (E2): regenerate sprite —
//!   `sprite.compose_export` (FlipH batch + flattened export);
//!   repack atlas — `atlas.pack` (batch pack of one directory).
//! - Animación (E3): edit marker — `anim.marker_add`
//!   (`paso` at 250 ms on clip `walk`, assigned to `hero`).
//! - Rigging (E4): change key by ID —
//!   `rig.edit_clip_rotation_key` (key 0 of the walk track bone
//!   named by the template facts, +0.25 rad).
//!
//! Channels executed for real here: Rust service (in-process
//! `scene_cli::execute` / service fns), CLI (`editor-scene-cli`
//! binary), SDK server (`editor-sdk-server` persistent args
//! transport, no GUI) and MCP (`editor-mcp-server` stdio
//! `tools/call`). Each effect is read back independently (CLI
//! binary or direct stored-file parse), never credited from
//! the executing channel's own response alone.
//!
//! Declared-but-not-executed here (never PASS by catalog):
//! live Bevy native window gestures (dispatch twins in
//! `play-window` own that lane; no blind Wayland injection),
//! web GUI / WebMCP browser execution (derived catalog asserted
//! in `declared_surfaces_matrix_per_edition`), Code Mode
//! sandbox execution (fail-closed allowlist lane is TASK-793's;
//! provider execution stays NOT_RUN on its own gate), and the
//! F9 exported-player leg for scene/clip/rig effects (D02,
//! TASK-828, integrating outside this base). Sprite PNG and
//! atlas sheet/plan outputs ARE this operation's own export
//! and are verified by independent decode/parse.
//!
//! Negative controls (AC3/AC4): a marker that persists on an
//! orphan clip while the assigned clip stays marker-less
//! (technical success, persisted, objective unfulfilled —
//! distinguished from a denial), a stale-revision write
//! denied with bytes unchanged, and a `--read-only` MCP server
//! denying the write with `permission_denied`.
//!
//! Measurements: every channel leg records trips (dispatches
//! over its transport), wall time and response bytes; the
//! `A02-MEASURE` lines are transcribed into the INT-A02 parity
//! evidence with the exact run commands.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_application::atlas_cli::pack_directory;
use editor_application::scene_cli::execute;
use editor_application::sprite_cli::{
    SpriteComposeExportRequest, apply_batch_op, compose_export_sprite_frame, load_sprite_sidecar,
    save_sprite_sidecar,
};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::Principal;
use editor_model::SceneDocument;
use editor_model::atlas::{AtlasPlan, PackOptions};
use editor_model::ids::StableId;
use editor_model::rig_contract::RigOp;
use editor_model::sprite::{
    BatchTransform, SpriteDocument, SpriteFrame, SpriteLayer, batch_transform_op, sprite_revision,
};
use serde_json::{Value, json};

#[path = "support/mod.rs"]
mod support;

use support::SdkClient;

static COUNTER: AtomicU64 = AtomicU64::new(0);
const SCENE: &str = "scenes/main.scene.json";
const SPRITE_REL: &str = "sprites/hero.sprite.json";
const PNG_REL: &str = "sprites/hero-frame1.png";
const HERO_TRANSFORM: &str = "[{\"type_id\":\"editor.Transform2D\",\"values\":{\"translation\":{\"x\":-270,\"y\":-116}}},\
     {\"type_id\":\"editor.Sprite2D\",\"values\":{\"asset\":\"hero.png\"}}]";

/// Unique temp directory, removed on drop (honors `$TMPDIR`).
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-a02-{tag}-{}-{n}-{nanos}",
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

/// Sibling-binary lookup (the contracts prelude builds
/// `editor-bevy` first so siblings are fresh, TASK-326).
fn sibling_binary(name: &str) -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-code-mode")
        && name == "editor-code-mode"
    {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    let candidate = exe
        .parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join(name))
        .expect("binary sibling of the test target dir");
    assert!(
        candidate.exists(),
        "{name} binary at {}",
        candidate.display()
    );
    candidate
}

// ── Measurement ───────────────────────────────────────────────────

/// One measured channel leg: transport trips, wall time and
/// response bytes. Printed as `A02-MEASURE` for transcription
/// into the parity evidence; asserted structurally (>0).
fn measure(edition: &str, channel: &str, trips: u64, started: Instant, bytes: usize) {
    let ms = started.elapsed().as_millis();
    eprintln!(
        "A02-MEASURE edition={edition} channel={channel} trips={trips} ms={ms} reply_bytes={bytes}"
    );
    assert!(bytes > 0, "{edition}/{channel} reply must be non-empty");
}

// ── CLI binary channel ────────────────────────────────────────────

fn run_cli(args: &[&str]) -> Output {
    Command::new(sibling_binary("editor-scene-cli"))
        .args(args)
        .output()
        .expect("spawn editor-scene-cli")
}

fn parse_envelope(out: &Output) -> Value {
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !stdout.trim().is_empty() {
        serde_json::from_str(&stdout).expect("stdout is JSON")
    } else {
        serde_json::from_str(String::from_utf8_lossy(&out.stderr).as_ref()).expect("stderr is JSON")
    }
}

fn cli_ok(args: &[&str]) -> Value {
    let out = run_cli(args);
    assert_eq!(
        out.status.code(),
        Some(0),
        "expected CLI success for {args:?}, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    parse_envelope(&out)
}

fn cli_err(args: &[&str]) -> (i32, Value) {
    let out = run_cli(args);
    let code = out.status.code().expect("exit code");
    assert_ne!(code, 0, "expected CLI failure for {args:?}");
    (code, parse_envelope(&out))
}

/// Measured CLI dispatch (one process spawn per op).
fn cli_op(edition: &str, channel: &str, args: &[&str]) -> Value {
    let started = Instant::now();
    let out = run_cli(args);
    let bytes = out.stdout.len().max(out.stderr.len());
    assert_eq!(
        out.status.code(),
        Some(0),
        "{edition}/{channel} {args:?} stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value = parse_envelope(&out);
    measure(edition, channel, 1, started, bytes);
    value
}

// ── Rust service channel (in-process dispatch) ────────────────────

fn svc_op(edition: &str, args: &[&str]) -> Value {
    let started = Instant::now();
    let result = execute(args.iter().map(|s| s.to_string()).collect(), ProcessorApply);
    assert_eq!(
        result.exit_code, 0,
        "{edition}/rust {args:?}: {}",
        result.stderr
    );
    let value: Value = serde_json::from_str(&result.stdout).expect("stdout is JSON");
    measure(edition, "rust", 1, started, result.stdout.len());
    value
}

fn svc_err(args: &[&str]) -> (i32, Value) {
    let result = execute(args.iter().map(|s| s.to_string()).collect(), ProcessorApply);
    assert_ne!(result.exit_code, 0, "expected failure for {args:?}");
    let envelope: Value = serde_json::from_str(&result.stderr).expect("stderr is JSON");
    (result.exit_code, envelope)
}

// ── SDK channel (persistent server, shared args dispatch) ─────────

/// Measured SDK args dispatch (one NDJSON request). `tail[0]` is
/// the subcommand; `--project-dir` is injected like the A01
/// harness does (the server itself is bound to the project).
fn sdk_op(client: &mut SdkClient, edition: &str, pd: &str, tail: &[&str]) -> Value {
    let mut args: Vec<String> = vec![
        tail[0].to_string(),
        "--project-dir".to_string(),
        pd.to_string(),
    ];
    args.extend(tail[1..].iter().map(|s| s.to_string()));
    let started = Instant::now();
    let (code, stdout, stderr) = client.args(args);
    let bytes = stdout.len().max(stderr.len());
    assert_eq!(code, 0, "{edition}/sdk exit {code}: {stderr}");
    let value: Value = serde_json::from_str(&stdout).expect("sdk stdout is JSON");
    measure(edition, "sdk", 1, started, bytes);
    value
}

// ── MCP channel (stdio tools/call) ────────────────────────────────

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
    fn spawn(project_dir: &Path, extra_args: &[&str]) -> Self {
        let mut child = Command::new(sibling_binary("editor-mcp-server"))
            .arg("--project-dir")
            .arg(project_dir)
            .args(extra_args)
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
            .expect("write to editor-mcp-server");
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let deadline = Duration::from_secs(30);
        loop {
            let line = match self.lines.recv_timeout(deadline) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => panic!("timeout waiting for {method} response"),
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("server closed stdout during {method}")
                }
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
        let structured = result["structuredContent"].clone();
        assert!(
            structured.as_object().is_some_and(|o| !o.is_empty()),
            "{name} must return a non-empty structured payload: {result}"
        );
        structured
    }

    /// Measured MCP dispatch (one tools/call trip; handshake is
    /// server setup, reported separately by the caller).
    fn call_op(&mut self, edition: &str, name: &str, arguments: Value) -> Value {
        let started = Instant::now();
        let structured = self.call(name, arguments);
        let bytes = serde_json::to_string(&structured).unwrap().len();
        measure(edition, "mcp", 1, started, bytes);
        structured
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
        result["structuredContent"].clone()
    }

    fn handshake(&mut self) {
        let init = self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "a02-four-editions", "version": "0.1.0" }
            }),
        );
        assert_eq!(init["serverInfo"]["name"], json!("editor-mcp-server"));
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    }

    fn shutdown(mut self) {
        drop(self.stdin.take());
        let _ = self._child.0.wait();
    }
}

// ── Equivalent-copy fixture ───────────────────────────────────────

/// One equivalent copy: fresh project, scene `main`, `hero` at
/// translation (-270, -116) with Transform2D + Sprite2D.
/// Returns the temp root, the project dir and the scene
/// revision after entity creation (the guard every edition
/// op consumes).
fn make_copy(tag: &str) -> (TempDir, PathBuf, String) {
    let dir = TempDir::new(tag);
    let pd = dir.path().join("project");
    std::fs::create_dir_all(&pd).unwrap();
    let pd_s = pd.to_str().unwrap().to_string();
    cli_ok(&[
        "create",
        "--project-dir",
        &pd_s,
        "--path",
        SCENE,
        "--scene-id",
        "main",
        "--name",
        "Main",
    ]);
    let created = cli_ok(&[
        "entity-create",
        "--project-dir",
        &pd_s,
        "--path",
        SCENE,
        "--id",
        "hero",
        "--name",
        "Hero",
        "--components",
        HERO_TRANSFORM,
    ]);
    let revision = created["revision"]
        .as_str()
        .expect("entity-create revision")
        .to_string();
    assert_eq!(file_hero_xy(&pd), (-270.0, -116.0), "copy fixture pose");
    (dir, pd, revision)
}

fn scene_bytes(pd: &Path) -> Vec<u8> {
    std::fs::read(pd.join(SCENE)).expect("scene bytes")
}

/// Independent read-back straight from the stored file:
/// hero translation (x, y).
fn file_hero_xy(pd: &Path) -> (f64, f64) {
    let doc: Value = serde_json::from_slice(&scene_bytes(pd)).expect("scene JSON");
    let hero = doc["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .find(|e| e["id"] == json!("hero"))
        .expect("hero entity");
    let transform = hero["components"]
        .as_array()
        .expect("components")
        .iter()
        .find(|c| c["type_id"] == json!("editor.Transform2D"))
        .expect("Transform2D component");
    (
        transform["values"]["translation"]["x"]
            .as_f64()
            .expect("translation.x"),
        transform["values"]["translation"]["y"]
            .as_f64()
            .expect("translation.y"),
    )
}

fn envelope_revision(envelope: &Value, what: &str) -> String {
    let revision = envelope["revision"]
        .as_str()
        .unwrap_or_else(|| panic!("{what} envelope revision: {envelope}"))
        .to_string();
    assert_eq!(revision.len(), 64, "{what} revision is a sha256 hex");
    revision
}

// ── AC4: declared availability axis (catalog, never execution) ───

/// Availability declared vs applicable per edition operation.
/// This pins the *declared* axis only: Gui (frontend session)
/// is declared for the scene/clip/rig ops and absent for the
/// native-file sprite/atlas ops (host delivery, no browser
/// filesystem capability); WebMcp is declared for
/// set_field/marker/rig-key and absent for sprite/atlas. No
/// execution is credited here — browser/native-window lanes
/// stay NOT_RUN in the parity evidence.
#[test]
fn declared_surfaces_matrix_per_edition() {
    use editor_protocol::{
        CapabilityEffect, CapabilitySurface, derived_codemode_tools, derived_mcp_tools,
        derived_webmcp_tools, passport_by_id, passports,
    };

    // (operation id, Gui declared, WebMcp declared)
    let ops: &[(&str, bool, bool)] = &[
        ("component.set_field", true, true),
        ("sprite.compose_export", false, false),
        ("atlas.pack", false, false),
        ("anim.marker_add", true, true),
        ("rig.edit_clip_rotation_key", true, true),
    ];
    let all = passports();
    let mcp_tools: BTreeSet<String> = derived_mcp_tools()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let codemode_tools: BTreeSet<String> = derived_codemode_tools()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let webmcp_tools: BTreeSet<String> = derived_webmcp_tools()
        .into_iter()
        .map(|(name, _)| name)
        .collect();

    for &(id, gui, webmcp) in ops {
        let passport = passport_by_id(&all, id).unwrap_or_else(|| panic!("{id} passport exists"));
        assert_eq!(
            passport.effect,
            CapabilityEffect::ExternalWrite,
            "{id} effect"
        );
        assert_eq!(
            passport.required_permission, "project.external-write",
            "{id} permission"
        );
        assert!(
            passport.declared && passport.implemented && passport.authorized,
            "{id}"
        );
        for surface in [
            CapabilitySurface::Cli,
            CapabilitySurface::Sdk,
            CapabilitySurface::Mcp,
            CapabilitySurface::CodeMode,
        ] {
            assert!(
                passport.surfaces.contains(&surface),
                "{id} must declare {surface:?}: {:?}",
                passport.surfaces
            );
        }
        assert_eq!(
            passport.surfaces.contains(&CapabilitySurface::Gui),
            gui,
            "{id} Gui declaration"
        );
        assert_eq!(
            passport.surfaces.contains(&CapabilitySurface::WebMcp),
            webmcp,
            "{id} WebMcp declaration"
        );
        assert!(mcp_tools.contains(id), "{id} in derived MCP tools");
        assert!(
            codemode_tools.contains(id),
            "{id} in derived Code Mode tools (full derivation; default allowlist filters external-write)"
        );
        assert_eq!(webmcp_tools.contains(id), webmcp, "{id} WebMCP derivation");
    }
}

// ── E1 Escena: mover entidad (`component.set_field`) ─────────────

/// AC1/AC2 (E1 leg): the same revision-guarded move
/// (`translation.x` -270 → 42, y untouched) on four equivalent
/// copies through Rust dispatch, CLI binary, SDK server and
/// MCP; every effect read back from the stored file. Export
/// of the moved scene is the D02 leg (NOT_RUN here, declared
/// in the parity evidence — the scene store persistence is
/// the first effect proven on this lane).
#[test]
fn move_entity_equivalent_across_channels() {
    // Rust service (in-process dispatch).
    let (_d1, pd1, rev1) = make_copy("move-rust");
    let p1 = pd1.to_str().unwrap().to_string();
    let set = svc_op(
        "move",
        &[
            "component-set-field",
            "--project-dir",
            &p1,
            "--path",
            SCENE,
            "--entity-id",
            "hero",
            "--type-id",
            "editor.Transform2D",
            "--field-path",
            "translation.x",
            "--value",
            "42",
            "--expected-revision",
            &rev1,
        ],
    );
    assert_eq!(set["old_value"].as_f64(), Some(-270.0));
    assert_ne!(envelope_revision(&set, "rust move"), rev1);
    assert_eq!(file_hero_xy(&pd1), (42.0, -116.0), "rust move persisted");

    // CLI binary.
    let (_d2, pd2, rev2) = make_copy("move-cli");
    let p2 = pd2.to_str().unwrap().to_string();
    let set = cli_op(
        "move",
        "cli",
        &[
            "component-set-field",
            "--project-dir",
            &p2,
            "--path",
            SCENE,
            "--entity-id",
            "hero",
            "--type-id",
            "editor.Transform2D",
            "--field-path",
            "translation.x",
            "--value",
            "42",
            "--expected-revision",
            &rev2,
        ],
    );
    assert_eq!(set["old_value"].as_f64(), Some(-270.0));
    assert_ne!(envelope_revision(&set, "cli move"), rev2);
    assert_eq!(file_hero_xy(&pd2), (42.0, -116.0), "cli move persisted");

    // SDK persistent server (no GUI anywhere).
    let (_d3, pd3, rev3) = make_copy("move-sdk");
    let p3 = pd3.to_str().unwrap().to_string();
    let mut sdk = SdkClient::spawn(&pd3);
    let set = sdk_op(
        &mut sdk,
        "move",
        &p3,
        &[
            "component-set-field",
            "--path",
            SCENE,
            "--entity-id",
            "hero",
            "--type-id",
            "editor.Transform2D",
            "--field-path",
            "translation.x",
            "--value",
            "42",
            "--expected-revision",
            &rev3,
        ],
    );
    assert_eq!(set["old_value"].as_f64(), Some(-270.0));
    assert_ne!(envelope_revision(&set, "sdk move"), rev3);
    drop(sdk);
    assert_eq!(file_hero_xy(&pd3), (42.0, -116.0), "sdk move persisted");

    // MCP stdio tools/call.
    let (_d4, pd4, rev4) = make_copy("move-mcp");
    let mut mcp = McpClient::spawn(&pd4, &[]);
    mcp.handshake();
    let result = mcp.call_op(
        "move",
        "component.set_field",
        json!({
            "path": SCENE,
            "entity_id": "hero",
            "type_id": "editor.Transform2D",
            "field_path": "translation.x",
            "value": 42,
            "expected_revision": rev4,
        }),
    );
    assert_eq!(result["old_value"].as_f64(), Some(-270.0), "{result}");
    mcp.shutdown();
    assert_eq!(file_hero_xy(&pd4), (42.0, -116.0), "mcp move persisted");
    // Independent cross-channel read: CLI entity-get sees the move.
    let got = cli_ok(&[
        "entity-get",
        "--project-dir",
        &pd4.to_str().unwrap().to_string(),
        "--path",
        SCENE,
        "--id",
        "hero",
    ]);
    let y = got["entity"]["components"][0]["values"]["translation"]["y"]
        .as_f64()
        .expect("y");
    assert_eq!(y, -116.0, "cross-read y untouched");
}

// ── E2 Sprite: regenerar (`sprite.compose_export`) ───────────────

/// Two frames with distinct durations/pixels (TASK-798 shape):
/// frame 1 stacks a translucent layer, so the flattened export
/// proves composition, not a raw copy.
fn fixture_doc() -> SpriteDocument {
    let mut doc = SpriteDocument::new(4, 2, 10);
    doc.frames[0].duration_ms = 100;
    doc.frames[0].layers[0].pixels[0] = [255, 0, 0, 255];
    doc.frames[0].layers[0].pixels[7] = [0, 0, 255, 255];
    let mut frame1 = SpriteFrame::new(250, 4, 2);
    frame1.layers[0].pixels[0] = [0, 255, 0, 255];
    frame1.layers[0].pixels[1] = [0, 0, 255, 255];
    let mut fx = SpriteLayer::new("fx", 4, 2);
    fx.pixels[1] = [255, 0, 0, 128];
    fx.pixels[6] = [255, 255, 255, 255];
    frame1.layers.push(fx);
    doc.frames.push(frame1);
    doc
}

/// Independent oracle: same FlipH batch through the pure sprite
/// core; returns (expected doc, flattened frame-1 bytes, hash).
fn sprite_expected() -> (SpriteDocument, Vec<u8>, String) {
    let doc = fixture_doc();
    let mut expected = doc.clone();
    apply_batch_op(
        &mut expected,
        &batch_transform_op(&[0, 1], BatchTransform::FlipH),
    )
    .expect("oracle batch");
    let flat = expected.flatten_frame(1).unwrap();
    let mut bytes = Vec::new();
    for px in &flat {
        bytes.extend_from_slice(px);
    }
    let hash = editor_model::revision::revision_of_bytes(&bytes);
    (expected, bytes, hash)
}

/// Seed the same sidecar doc into one copy; returns its revision.
fn seed_sprite(pd: &Path) -> String {
    let sprites = pd.join("sprites");
    std::fs::create_dir_all(&sprites).unwrap();
    let doc = fixture_doc();
    save_sprite_sidecar(&doc, &sprites.join("hero.sprite.json")).expect("seed sidecar");
    sprite_revision(&doc)
}

fn assert_sprite_copy(pd: &Path, expected_doc: &SpriteDocument, expected_bytes: &[u8]) {
    let stored = load_sprite_sidecar(&pd.join(SPRITE_REL)).expect("sidecar re-read");
    assert_eq!(&stored, expected_doc, "stored sidecar is the oracle doc");
    let decoded = image::open(pd.join(PNG_REL)).expect("png opens").to_rgba8();
    assert_eq!(decoded.dimensions(), (4, 2));
    assert_eq!(decoded.as_raw().as_slice(), expected_bytes, "export pixels");
}

/// AC1/AC2 (E2 sprite leg): the same FlipH compose+export on
/// four equivalent seeded copies; pixels hash, durations and
/// revisions equal the pure-core oracle on every channel, and
/// the exported PNG (this op's own export) decodes to the
/// oracle bytes by independent read.
#[test]
fn sprite_regenerate_equivalent_across_channels() {
    let (expected_doc, expected_bytes, expected_hash) = sprite_expected();

    // Rust service fn.
    let (_d1, pd1, _r1) = make_copy("sprite-rust");
    let rev1 = seed_sprite(&pd1);
    let started = Instant::now();
    let outcome = compose_export_sprite_frame(&SpriteComposeExportRequest {
        project_dir: &pd1,
        sprite: Path::new(SPRITE_REL),
        transform: BatchTransform::FlipH,
        frames: None,
        tag: None,
        all: true,
        export_frame: 1,
        expected_revision: Some(&rev1),
        png_out: Path::new(PNG_REL),
    })
    .expect("rust compose+export");
    assert_eq!(outcome.pixels_hash, expected_hash);
    assert_eq!(outcome.durations_ms, vec![100, 250]);
    assert_eq!(outcome.revision_after, sprite_revision(&expected_doc));
    let sidecar_bytes = std::fs::metadata(pd1.join(SPRITE_REL))
        .map(|m| m.len() as usize)
        .unwrap_or(0);
    measure("sprite", "rust", 1, started, sidecar_bytes.max(64));
    assert_sprite_copy(&pd1, &expected_doc, &expected_bytes);

    // CLI binary.
    let (_d2, pd2, _r2) = make_copy("sprite-cli");
    let rev2 = seed_sprite(&pd2);
    let p2 = pd2.to_str().unwrap().to_string();
    let env = cli_op(
        "sprite",
        "cli",
        &[
            "sprite-compose-export",
            "--project-dir",
            &p2,
            "--sprite",
            SPRITE_REL,
            "--op",
            "flip-h",
            "--all",
            "--export-frame",
            "1",
            "--expected-revision",
            &rev2,
            "--png-out",
            PNG_REL,
        ],
    );
    assert_eq!(env["pixels_hash"], json!(expected_hash), "{env}");
    assert_eq!(env["durations_ms"], json!([100, 250]));
    assert_sprite_copy(&pd2, &expected_doc, &expected_bytes);

    // SDK persistent server.
    let (_d3, pd3, _r3) = make_copy("sprite-sdk");
    let rev3 = seed_sprite(&pd3);
    let p3 = pd3.to_str().unwrap().to_string();
    let mut sdk = SdkClient::spawn(&pd3);
    let env = sdk_op(
        &mut sdk,
        "sprite",
        &p3,
        &[
            "sprite-compose-export",
            "--sprite",
            SPRITE_REL,
            "--op",
            "flip-h",
            "--all",
            "--export-frame",
            "1",
            "--expected-revision",
            &rev3,
            "--png-out",
            PNG_REL,
        ],
    );
    assert_eq!(env["pixels_hash"], json!(expected_hash), "{env}");
    drop(sdk);
    assert_sprite_copy(&pd3, &expected_doc, &expected_bytes);

    // MCP stdio.
    let (_d4, pd4, _r4) = make_copy("sprite-mcp");
    let rev4 = seed_sprite(&pd4);
    let mut mcp = McpClient::spawn(&pd4, &[]);
    mcp.handshake();
    let result = mcp.call_op(
        "sprite",
        "sprite.compose_export",
        json!({
            "sprite": SPRITE_REL,
            "op": "flip-h",
            "all": true,
            "export_frame": 1,
            "expected_revision": rev4,
            "png_out": PNG_REL,
        }),
    );
    assert_eq!(result["pixels_hash"], json!(expected_hash), "{result}");
    assert_eq!(result["durations_ms"], json!([100, 250]));
    mcp.shutdown();
    assert_sprite_copy(&pd4, &expected_doc, &expected_bytes);
}

// ── E2 Atlas: reempaquetar (`atlas.pack`) ─────────────────────────

fn patterned_png(path: &Path, size: u32, margin: u32, seed: u32) {
    let mut img = image::RgbaImage::new(size, size);
    for y in margin..size - margin {
        for x in margin..size - margin {
            let r = ((x * 7 + seed * 31) % 256) as u8;
            let g = ((y * 11 + seed * 17) % 256) as u8;
            let b = (((x + y) * 3 + seed) % 256) as u8;
            img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
        }
    }
    img.save(path).expect("png writes");
}

fn atlas_options() -> PackOptions {
    PackOptions {
        max_width: 128,
        max_height: 128,
        padding: 2,
        extrude: 2,
        ..PackOptions::default()
    }
}

/// Canonical frame rects of a written plan (identity survived
/// the repack; order-independent).
fn plan_canonical(out_dir: &Path) -> BTreeSet<(String, u32, u32, u32, u32, String)> {
    let plan: AtlasPlan =
        serde_json::from_slice(&std::fs::read(out_dir.join("plan.json")).expect("plan.json"))
            .expect("plan parses");
    plan.validate().expect("plan validates");
    plan.frames
        .iter()
        .filter(|f| f.is_canonical())
        .map(|f| {
            (
                f.id.as_str().to_string(),
                f.atlas_rect.x,
                f.atlas_rect.y,
                f.atlas_rect.w,
                f.atlas_rect.h,
                f.canonical_id.as_str().to_string(),
            )
        })
        .collect()
}

fn atlas_cli_args(input: &Path, output: &Path) -> Vec<String> {
    vec![
        "atlas-pack".to_string(),
        "--input-dir".to_string(),
        input.display().to_string(),
        "--output-dir".to_string(),
        output.display().to_string(),
        "--max-width".to_string(),
        "128".to_string(),
        "--max-height".to_string(),
        "128".to_string(),
        "--padding".to_string(),
        "2".to_string(),
        "--no-trim".to_string(),
    ]
}

/// AC1/AC2 (E2 atlas leg): one batch pack of the same input
/// directory through Rust service, CLI, SDK and MCP; every
/// written `plan.json` read back independently yields the same
/// canonical rects, and each output carries its sheet PNG
/// (this op's own export).
#[test]
fn atlas_repack_equivalent_across_channels() {
    let root = TempDir::new("atlas");
    let input = root.path().join("in");
    std::fs::create_dir_all(&input).unwrap();
    patterned_png(&input.join("hero.png"), 40, 6, 1);
    patterned_png(&input.join("wide.png"), 48, 4, 2);
    patterned_png(&input.join("small.png"), 20, 2, 3);

    type Rects = BTreeSet<(String, u32, u32, u32, u32, String)>;
    let mut expected: Option<Rects> = None;
    let mut check = |channel: &str, out: &Path| {
        let rects = plan_canonical(out);
        assert_eq!(rects.len(), 3, "{channel} canonical frames: {rects:?}");
        let sheets: Vec<_> = std::fs::read_dir(out)
            .expect("out dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".png"))
            .collect();
        assert!(!sheets.is_empty(), "{channel} sheet exported: {sheets:?}");
        match &expected {
            None => expected = Some(rects),
            Some(want) => assert_eq!(&rects, want, "{channel} rects must match"),
        }
    };

    // Rust service fn.
    let out_rust = root.path().join("out-rust");
    let started = Instant::now();
    // trim=false matches the CLI `--no-trim` / MCP `no_trim` legs.
    let outcome = pack_directory(&input, &out_rust, &atlas_options(), false).expect("rust pack");
    let plan_bytes = std::fs::metadata(outcome.plan_path.clone())
        .map(|m| m.len() as usize)
        .unwrap_or(0);
    measure("atlas", "rust", 1, started, plan_bytes.max(64));
    check("rust", &out_rust);

    // CLI binary (equivalent project copy for the SDK/MCP legs).
    let (_d2, _pd2, _r2) = make_copy("atlas-cli");
    let out_cli = _d2.path().join("out-cli");
    let args = atlas_cli_args(&input, &out_cli);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let env = cli_op("atlas", "cli", &refs);
    assert_eq!(env["command"], json!("atlas-pack"));
    check("cli", &out_cli);

    // SDK persistent server (args transport; atlas-pack takes no
    // project-dir, so the shared dispatch runs it as-is).
    let (_d3, pd3, _r3) = make_copy("atlas-sdk");
    let out_sdk = _d3.path().join("out-sdk");
    let mut sdk = SdkClient::spawn(&pd3);
    let sdk_args: Vec<String> = {
        let mut v = atlas_cli_args(&input, &out_sdk);
        v.remove(0);
        let mut with_cmd = vec!["atlas-pack".to_string()];
        with_cmd.extend(v);
        with_cmd
    };
    let started = Instant::now();
    let (code, stdout, stderr) = sdk.args(sdk_args);
    assert_eq!(code, 0, "atlas/sdk exit {code}: {stderr}");
    measure("atlas", "sdk", 1, started, stdout.len());
    drop(sdk);
    check("sdk", &out_sdk);

    // MCP stdio generic op.
    let (_d4, pd4, _r4) = make_copy("atlas-mcp");
    let out_mcp = _d4.path().join("out-mcp");
    let mut mcp = McpClient::spawn(&pd4, &[]);
    mcp.handshake();
    let result = mcp.call_op(
        "atlas",
        "atlas.pack",
        json!({
            "input_dir": input.display().to_string(),
            "output_dir": out_mcp.display().to_string(),
            "max_width": 128,
            "max_height": 128,
            "padding": 2,
            "no_trim": true,
        }),
    );
    assert!(result.get("fingerprint").is_some(), "{result}");
    mcp.shutdown();
    check("mcp", &out_mcp);
}

// ── E3 Animación: editar marcador (`anim.marker_add`) ────────────

const WALK_CLIP: &str = "{\"name\":\"walk\",\"atlas\":\"hero.png\",\
    \"frames\":[{\"x\":0,\"y\":0,\"w\":64,\"h\":64},{\"x\":64,\"y\":0,\"w\":64,\"h\":64},\
    {\"x\":128,\"y\":0,\"w\":64,\"h\":64}],\"frame_duration_ms\":200,\"loop\":true}";

/// Setup shared by every marker copy (not under test): upsert
/// `walk` and assign it to `hero`, so `paso` has an objective
/// clip. Returns the scene revision after assignment.
fn seed_walk_assigned(pd: &Path) -> String {
    let p = pd.to_str().unwrap().to_string();
    cli_ok(&[
        "anim-clip-upsert",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip",
        WALK_CLIP,
    ]);
    let assigned = cli_ok(&[
        "anim-assign",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--clip-name",
        "walk",
    ]);
    assigned["revision"]
        .as_str()
        .expect("assign revision")
        .to_string()
}

/// Independent read-back over the CLI binary: `walk` markers.
fn file_clip_markers(pd: &Path, clip: &str) -> Vec<Value> {
    let listed = cli_ok(&[
        "anim-clip-list",
        "--project-dir",
        &pd.to_str().unwrap().to_string(),
        "--path",
        SCENE,
    ]);
    let found = listed["clips"]
        .as_array()
        .expect("clips")
        .iter()
        .find(|c| c["name"] == json!(clip))
        .unwrap_or_else(|| panic!("clip {clip} listed: {}", listed["clips"]));
    // Empty marker lists serialize as absent/null on this lane.
    found["markers"].as_array().cloned().unwrap_or_default()
}

/// AC1/AC2 (E3 leg): the same marker edit (`paso` @250 ms on
/// the assigned `walk` clip) on four equivalent copies; every
/// effect read back through the CLI clip list — a channel
/// other than the one that wrote it for the Rust/SDK/MCP legs.
#[test]
fn marker_edit_equivalent_across_channels() {
    let want = vec![json!({"name": "paso", "elapsed_ms": 250})];

    // Rust service (in-process dispatch).
    let (_d1, pd1, _r1) = make_copy("marker-rust");
    let rev1 = seed_walk_assigned(&pd1);
    let p1 = pd1.to_str().unwrap().to_string();
    svc_op(
        "marker",
        &[
            "anim-marker-add",
            "--project-dir",
            &p1,
            "--path",
            SCENE,
            "--clip-name",
            "walk",
            "--name",
            "paso",
            "--elapsed-ms",
            "250",
            "--expected-revision",
            &rev1,
        ],
    );
    assert_eq!(file_clip_markers(&pd1, "walk"), want, "rust marker");

    // CLI binary.
    let (_d2, pd2, _r2) = make_copy("marker-cli");
    let rev2 = seed_walk_assigned(&pd2);
    let p2 = pd2.to_str().unwrap().to_string();
    cli_op(
        "marker",
        "cli",
        &[
            "anim-marker-add",
            "--project-dir",
            &p2,
            "--path",
            SCENE,
            "--clip-name",
            "walk",
            "--name",
            "paso",
            "--elapsed-ms",
            "250",
            "--expected-revision",
            &rev2,
        ],
    );
    assert_eq!(file_clip_markers(&pd2, "walk"), want, "cli marker");

    // SDK persistent server.
    let (_d3, pd3, _r3) = make_copy("marker-sdk");
    let rev3 = seed_walk_assigned(&pd3);
    let p3 = pd3.to_str().unwrap().to_string();
    let mut sdk = SdkClient::spawn(&pd3);
    sdk_op(
        &mut sdk,
        "marker",
        &p3,
        &[
            "anim-marker-add",
            "--path",
            SCENE,
            "--clip-name",
            "walk",
            "--name",
            "paso",
            "--elapsed-ms",
            "250",
            "--expected-revision",
            &rev3,
        ],
    );
    drop(sdk);
    assert_eq!(file_clip_markers(&pd3, "walk"), want, "sdk marker");

    // MCP stdio.
    let (_d4, pd4, _r4) = make_copy("marker-mcp");
    let rev4 = seed_walk_assigned(&pd4);
    let mut mcp = McpClient::spawn(&pd4, &[]);
    mcp.handshake();
    mcp.call_op(
        "marker",
        "anim.marker_add",
        json!({
            "path": SCENE,
            "clip_name": "walk",
            "name": "paso",
            "elapsed_ms": 250,
            "expected_revision": rev4,
        }),
    );
    mcp.shutdown();
    assert_eq!(file_clip_markers(&pd4, "walk"), want, "mcp marker");
}

// ── E4 Rigging: cambiar clave por ID (`rig.edit_clip_rotation_key`) ──

/// Deterministic template facts (seed 42 like the bridge):
/// the first walk track bone with rotation keys and its key-0
/// value — the ID the E4 edit targets on every copy.
fn rig_track_facts() -> (StableId, f32) {
    let service = editor_application::RigService::new(Principal::Agent("a02-facts".to_string()));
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
    let mut with_rig = SceneDocument::default();
    with_rig.set_rig_studio(Some(created.state.clone()));
    let walked = service
        .apply_op(
            &with_rig,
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
        .expect("walk clip");
    let track = clip
        .tracks
        .iter()
        .find(|t| !t.rotation.is_empty())
        .expect("rotation track");
    (track.bone.clone(), track.rotation[0].rotation_rad)
}

fn rig_rev_of(pd: &Path) -> String {
    cli_ok(&[
        "rig-get",
        "--project-dir",
        &pd.to_str().unwrap().to_string(),
        "--path",
        SCENE,
    ])["rig"]["rig_revision"]
        .as_str()
        .expect("rig revision")
        .to_string()
}

/// Setup shared by every rig copy (not under test): biped rig
/// + generated walk clip. Returns the guard rig revision.
fn seed_rig_walk(pd: &Path) -> String {
    let p = pd.to_str().unwrap().to_string();
    cli_ok(&[
        "rig-create",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--slug",
        "biped",
        "--size",
        "180",
        "--expected-revision",
        "",
    ]);
    cli_ok(&[
        "rig-generate-walk-clip",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--expected-revision",
        &rig_rev_of(pd),
    ]);
    rig_rev_of(pd)
}

/// Independent read-back from the stored scene file: walk
/// track `bone` key-0 rotation.
fn file_rig_key_rotation(pd: &Path, bone: &str) -> f64 {
    let doc: Value = serde_json::from_slice(&scene_bytes(pd)).expect("scene JSON");
    let clips = doc["rig_studio"]["clips"].as_array().expect("rig clips");
    let walk = clips
        .iter()
        .find(|c| c["name"] == json!("walk"))
        .expect("walk clip in file");
    let track = walk["tracks"]
        .as_array()
        .expect("tracks")
        .iter()
        .find(|t| t["bone"] == json!(bone))
        .unwrap_or_else(|| panic!("track {bone} in file: {walk}"));
    track["rotation"][0]["rotation_rad"]
        .as_f64()
        .expect("rotation_rad")
}

/// AC1/AC2 (E4 leg): the same key edit (bone by ID, key 0,
/// +0.25 rad, rig-revision guarded) on four equivalent copies;
/// every effect read back by parsing the stored scene file.
#[test]
fn rig_key_edit_equivalent_across_channels() {
    let (bone, value) = rig_track_facts();
    let bone_s = bone.as_str().to_string();
    let edited = (value + 0.25).to_string();
    let want = f64::from(value + 0.25);

    // Rust service (in-process dispatch).
    let (_d1, pd1, _r1) = make_copy("rigkey-rust");
    let guard1 = seed_rig_walk(&pd1);
    let p1 = pd1.to_str().unwrap().to_string();
    svc_op(
        "rigkey",
        &[
            "rig-edit-clip-rotation-key",
            "--project-dir",
            &p1,
            "--path",
            SCENE,
            "--clip-name",
            "walk",
            "--bone",
            &bone_s,
            "--key-index",
            "0",
            "--rotation-rad",
            &edited,
            "--expected-revision",
            &guard1,
        ],
    );
    let got = file_rig_key_rotation(&pd1, &bone_s);
    assert!((got - want).abs() < 1e-4, "rust key {got} want {want}");

    // CLI binary.
    let (_d2, pd2, _r2) = make_copy("rigkey-cli");
    let guard2 = seed_rig_walk(&pd2);
    let p2 = pd2.to_str().unwrap().to_string();
    cli_op(
        "rigkey",
        "cli",
        &[
            "rig-edit-clip-rotation-key",
            "--project-dir",
            &p2,
            "--path",
            SCENE,
            "--clip-name",
            "walk",
            "--bone",
            &bone_s,
            "--key-index",
            "0",
            "--rotation-rad",
            &edited,
            "--expected-revision",
            &guard2,
        ],
    );
    let got = file_rig_key_rotation(&pd2, &bone_s);
    assert!((got - want).abs() < 1e-4, "cli key {got} want {want}");

    // SDK persistent server.
    let (_d3, pd3, _r3) = make_copy("rigkey-sdk");
    let guard3 = seed_rig_walk(&pd3);
    let p3 = pd3.to_str().unwrap().to_string();
    let mut sdk = SdkClient::spawn(&pd3);
    sdk_op(
        &mut sdk,
        "rigkey",
        &p3,
        &[
            "rig-edit-clip-rotation-key",
            "--path",
            SCENE,
            "--clip-name",
            "walk",
            "--bone",
            &bone_s,
            "--key-index",
            "0",
            "--rotation-rad",
            &edited,
            "--expected-revision",
            &guard3,
        ],
    );
    drop(sdk);
    let got = file_rig_key_rotation(&pd3, &bone_s);
    assert!((got - want).abs() < 1e-4, "sdk key {got} want {want}");

    // MCP stdio.
    let (_d4, pd4, _r4) = make_copy("rigkey-mcp");
    let guard4 = seed_rig_walk(&pd4);
    let mut mcp = McpClient::spawn(&pd4, &[]);
    mcp.handshake();
    mcp.call_op(
        "rigkey",
        "rig.edit_clip_rotation_key",
        json!({
            "path": SCENE,
            "clip_name": "walk",
            "bone": bone_s,
            "key_index": 0,
            "rotation_rad": value + 0.25,
            "expected_revision": guard4,
        }),
    );
    mcp.shutdown();
    let got = file_rig_key_rotation(&pd4, &bone_s);
    assert!((got - want).abs() < 1e-4, "mcp key {got} want {want}");
}

// ── AC3/AC4: negative controls ────────────────────────────────────

/// AC3: the matrix must distinguish (a) an operation that
/// persists without effect from (b) a denied operation.
///
/// (a) Persisted-no-effect: `paso` is added to the orphan clip
/// `idle` — the call succeeds, the scene revision advances and
/// the stored file carries the marker, yet the objective
/// (marker on the clip assigned to `hero`, i.e. `walk`) is
/// unfulfilled: `walk` stays marker-less. Technical success,
/// persistence and first effect are therefore three separate
/// verdicts; this leg is FAIL on objective, not PASS.
///
/// (b) Denied: a stale `expected_revision` move is refused
/// with `revision_conflict` and byte-identical stored scene;
/// a `--read-only` MCP server refuses the same move with
/// `permission_denied`, also without touching bytes. A denied
/// operation changes nothing — the opposite signature of (a).
#[test]
fn negative_controls_persisted_no_effect_and_denied() {
    // (a) Marker persists on the orphan clip; assigned clip empty.
    let (_d1, pd1, _r1) = make_copy("neg-orphan");
    let rev_assigned = seed_walk_assigned(&pd1);
    let p1 = pd1.to_str().unwrap().to_string();
    let idle_clip = "{\"name\":\"idle\",\"atlas\":\"hero.png\",\
        \"frames\":[{\"x\":0,\"y\":0,\"w\":64,\"h\":64}],\
        \"frame_duration_ms\":200,\"loop\":true}";
    cli_ok(&[
        "anim-clip-upsert",
        "--project-dir",
        &p1,
        "--path",
        SCENE,
        "--clip",
        idle_clip,
    ]);
    let before = cli_ok(&["get", "--project-dir", &p1, "--path", SCENE]);
    let rev_before = before["revision"].as_str().expect("revision").to_string();
    let _ = rev_assigned;

    let added = cli_ok(&[
        "anim-marker-add",
        "--project-dir",
        &p1,
        "--path",
        SCENE,
        "--clip-name",
        "idle",
        "--name",
        "paso",
        "--elapsed-ms",
        "150",
    ]);
    let rev_after = envelope_revision(&added, "orphan marker");
    assert_ne!(rev_after, rev_before, "the orphan edit persisted");

    // Persistence proven independently; objective unfulfilled.
    assert_eq!(
        file_clip_markers(&pd1, "idle"),
        vec![json!({"name": "paso", "elapsed_ms": 150})],
        "marker persisted on the orphan clip"
    );
    assert_eq!(
        file_clip_markers(&pd1, "walk"),
        Vec::<Value>::new(),
        "assigned clip has no marker: objective unfulfilled despite success"
    );
    let hero = cli_ok(&[
        "entity-get",
        "--project-dir",
        &p1,
        "--path",
        SCENE,
        "--id",
        "hero",
    ]);
    let sprite = hero["entity"]["components"]
        .as_array()
        .expect("components")
        .iter()
        .find(|c| c["type_id"] == json!("editor.Sprite2D"))
        .expect("Sprite2D");
    assert_eq!(
        sprite["values"]["clip"],
        json!("walk"),
        "hero bound to walk"
    );

    // (b1) Stale revision denied, bytes unchanged (CLI + Rust svc).
    let (_d2, pd2, rev0) = make_copy("neg-stale");
    let p2 = pd2.to_str().unwrap().to_string();
    let bytes_before = scene_bytes(&pd2);
    let stale_args: [&str; 13] = [
        "component-set-field",
        "--project-dir",
        &p2,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.x",
        "--value",
        "99",
    ];
    let mut full: Vec<&str> = stale_args.to_vec();
    full.push("--expected-revision");
    let stale_revision = "0".repeat(64);
    full.push(&stale_revision);
    let (code, envelope) = cli_err(&full);
    assert_eq!(code, 4, "stale CLI exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("revision_conflict"));
    let (scode, senvelope) = svc_err(&full);
    assert_eq!(scode, 4, "stale svc exit: {senvelope}");
    assert_eq!(senvelope["error"]["code"], json!("revision_conflict"));
    assert_eq!(scene_bytes(&pd2), bytes_before, "denied write overwrote");
    assert_eq!(file_hero_xy(&pd2), (-270.0, -116.0));
    let _ = rev0;

    // (b2) Permission denied: --read-only MCP refuses the move.
    let (_d3, pd3, rev3) = make_copy("neg-readonly");
    let before3 = scene_bytes(&pd3);
    let mut mcp = McpClient::spawn(&pd3, &["--read-only"]);
    mcp.handshake();
    let denied = mcp.call_error(
        "component.set_field",
        json!({
            "path": SCENE,
            "entity_id": "hero",
            "type_id": "editor.Transform2D",
            "field_path": "translation.x",
            "value": 42,
            "expected_revision": rev3,
        }),
    );
    assert_eq!(
        denied["error"]["code"],
        json!("permission_denied"),
        "read-only denial: {denied}"
    );
    mcp.shutdown();
    assert_eq!(
        scene_bytes(&pd3),
        before3,
        "permission-denied write overwrote"
    );
    assert_eq!(file_hero_xy(&pd3), (-270.0, -116.0));
}
