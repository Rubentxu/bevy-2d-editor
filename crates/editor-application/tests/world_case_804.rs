//! TASK-804 — one procedural-region case (a declared seed +
//! parameters + one declared region) executed end to end
//! through every applicable channel on the same reproducible
//! request, with an independent posterior read of the stored
//! effect (the canonical world JSON artifact parsed back by
//! this file: manifest hash, layer counts and the region's
//! derived IntGrid/Wang cells) per channel.
//!
//! The operation under test is the seeded generation dispatch
//! (`editor_model::world_studio::generate`, TASK-225, behind
//! the `world-generate` scene-cli subcommand added by
//! TASK-804; the canonical artifact is the same bytes the
//! `world.generate` recipe publishes), inventoried as
//! `world.generate` by TASK-804 — no new domain operation.
//! One batch request (`seed + width/height + declared
//! overrides [+ region] [+ --out]`) generates the world; the
//! compared effect is the canonical world hash plus the
//! region's derived cells (AC1/AC2). The same case is
//! compared across:
//!
//! - Rust service: direct `generate` library call — PASS
//!   here (the artifact it produces is read back below).
//! - CLI (`editor-scene-cli` binary): envelope + read-back of
//!   the `--out` artifact — PASS here.
//! - SDK server (`editor-sdk-server`, Rust consumer over the
//!   persistent NDJSON transport, shared args dispatch): PASS
//!   here.
//! - MCP (`editor-mcp-server` stdio generic op
//!   `world.generate`): PASS here; a `--read-only` server
//!   denies the same call with `permission_denied` (AC3).
//! - Code Mode (`editor-code-mode`): a data-plan step through
//!   the derived `--allow-external-write` surface executes the
//!   case and reads back equal to the oracle, and an allowlist
//!   without the tool denies it with zero writes (AC3,
//!   TASK-798/803 pattern); discovery fail-closed envelopes are
//!   contrasted here too. JS *program* execution inside the
//!   OpenSandbox provider is NOT_RUN in this committed file
//!   (env stripped; the `#[ignore]`d provider tests in
//!   `tests/code_mode.rs` own that lane) and
//!   `provider_unavailable` is asserted, never counted
//!   success. Manual provider smokes against the local
//!   OpenSandbox at 127.0.0.1:18089 on this revision
//!   (2026-12-31, three attempts) all stopped at sandbox
//!   creation with `setup_error` ("read status: Resource
//!   temporarily unavailable") while `/health` answered and
//!   the sandbox list read back empty — the JS provider lane
//!   is therefore NOT_RUN in this environment (host docker
//!   unresponsive), recorded as such in the TASK-804 backlog
//!   evidence and never credited here.
//! - WebMCP: host delivery. The generation writes its
//!   canonical artifact to the host `--out` path, so the
//!   passport declares no `WebMcp` surface and the derived
//!   WebMCP tool list excludes `world.generate` (asserted
//!   here): the browser gains no filesystem capability and
//!   the native host channels execute the case. Real-browser
//!   CDP execution is NOT_RUN in this environment; nothing
//!   browser-side is credited here.
//!
//! AC3 negative lanes: out-of-range parameters, an
//! out-of-grid region and a partial region flag set are
//! rejected with equivalent `invalid_input` envelopes (CLI
//! exit 5, MCP error code equal) and write nothing (sentinel
//! byte-identical, no artifact or temp file left); the Rust
//! service rejects a missing seed and an invalid parameter
//! with typed errors before any file exists. The
//! `world-generate` dispatch itself is a pure function of
//! seed + parameters and carries no revision input, so the
//! expired-revision lane lives at the region-regeneration
//! adoption service that consumes generated candidates
//! (TASK-771): an unreviewed seed change and a stale
//! `review_hash` preview both reject typed
//! (`UnreviewedChanges`) with the studio state byte-identical
//! on an independent posterior read, and a fresh reviewed
//! adoption then succeeds.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_model::principal::Principal;
use editor_model::tileset::TileCoord;
use editor_model::time::Timestamp;
use editor_model::world_studio::{
    BIOME_EMPTY, BIOME_WATER, GeneratedWorld, WORLD_GENERATOR_VERSION, WorldGenParams, WorldRegion,
    WorldStudioError, WorldStudioState, adopt_regeneration, generate, preview_regeneration,
    regenerate_from_state,
};
use serde_json::{Value, json};

#[path = "support/mod.rs"]
mod support;

use support::SdkClient;

static COUNTER: AtomicU64 = AtomicU64::new(0);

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
            "bevy2d-world804-{tag}-{}-{n}-{nanos}",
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

/// Sibling-binary lookup shared by every channel binary (the
/// build prelude must have built `editor-bevy` bins; the
/// `editor-code-mode` bin belongs to this crate).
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

// ── The reproducible case ─────────────────────────────────────────

const CASE_SEED: u64 = 804;
const CASE_WIDTH: u32 = 40;
const CASE_HEIGHT: u32 = 24;
const CASE_REGION: WorldRegion = WorldRegion {
    x: 4,
    y: 3,
    width: 12,
    height: 8,
};

/// The declared case parameters: seeded defaults plus the
/// explicit overrides every channel must forward verbatim.
fn case_params() -> WorldGenParams {
    let mut params = WorldGenParams::new(CASE_SEED, CASE_WIDTH, CASE_HEIGHT);
    params.sea_level_frac = 0.6;
    params.cave_fill_prob = 0.4;
    params.cave_steps = 3;
    params.max_props = 12;
    params.prop_min_dist = 2.5;
    params
}

/// One derived region cell: IntGrid biome value plus the Wang
/// tile painted over it (absent tiles read as `None`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct RegionCell {
    x: i32,
    y: i32,
    value: i32,
    tile_local_index: Option<u32>,
    tileset_id: Option<String>,
}

/// Canonical comparison view of one channel's outcome: world
/// hash, manifest identity, layer counts and the declared
/// region's derived cells.
#[derive(Debug, PartialEq, Eq)]
struct Canon {
    world_hash: String,
    seed: Option<u64>,
    width: u32,
    height: u32,
    generator_version: u32,
    cell_count: usize,
    tile_count: usize,
    object_count: usize,
    region_cells: Vec<RegionCell>,
}

fn canon_of_world(world: &GeneratedWorld) -> Canon {
    let region_cells = CASE_REGION
        .cells()
        .into_iter()
        .map(|(x, y)| {
            let tile = world.tile_layer.get_tile(&TileCoord::new(x, y));
            RegionCell {
                x,
                y,
                value: world.value_at(x, y),
                tile_local_index: tile.map(|t| t.local_index),
                tileset_id: tile.map(|t| t.tileset_id.clone()),
            }
        })
        .collect();
    Canon {
        world_hash: world.world_hash(),
        seed: world.manifest.seed,
        width: world.manifest.width,
        height: world.manifest.height,
        generator_version: world.manifest.generator_version,
        cell_count: world.int_grid.values.len(),
        tile_count: world.tile_layer.grid.len(),
        object_count: world.objects.len(),
        region_cells,
    }
}

/// Independent posterior read: parse the canonical artifact a
/// channel wrote (sorted `int_grid_cells` / `tiles` / `objects`
/// arrays, not the envelope) and rebuild the comparison view.
fn read_back_canon(path: &Path) -> (Vec<u8>, Canon) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let value: Value = serde_json::from_slice(&bytes).expect("artifact parses as JSON");
    let manifest = &value["manifest"];
    let cells: BTreeMap<(i64, i64), i64> = value["int_grid_cells"]
        .as_array()
        .expect("int_grid_cells array")
        .iter()
        .map(|c| {
            (
                (
                    c["x"].as_i64().expect("cell x"),
                    c["y"].as_i64().expect("cell y"),
                ),
                c["value"].as_i64().expect("cell value"),
            )
        })
        .collect();
    let tiles: BTreeMap<(i64, i64), (String, u64)> = value["tiles"]
        .as_array()
        .expect("tiles array")
        .iter()
        .map(|t| {
            (
                (
                    t["x"].as_i64().expect("tile x"),
                    t["y"].as_i64().expect("tile y"),
                ),
                (
                    t["tileset_id"].as_str().expect("tile tileset").to_string(),
                    t["local_index"].as_u64().expect("tile index"),
                ),
            )
        })
        .collect();
    let region_cells = CASE_REGION
        .cells()
        .into_iter()
        .map(|(x, y)| {
            let tile = tiles.get(&(i64::from(x), i64::from(y)));
            RegionCell {
                x,
                y,
                value: cells
                    .get(&(i64::from(x), i64::from(y)))
                    .copied()
                    .unwrap_or(0) as i32,
                tile_local_index: tile.map(|(_, index)| *index as u32),
                tileset_id: tile.map(|(tileset, _)| tileset.clone()),
            }
        })
        .collect();
    let canon = Canon {
        world_hash: manifest["world_hash"]
            .as_str()
            .expect("manifest world_hash")
            .to_string(),
        seed: manifest["seed"].as_u64(),
        width: manifest["width"].as_u64().expect("manifest width") as u32,
        height: manifest["height"].as_u64().expect("manifest height") as u32,
        generator_version: manifest["generator_version"]
            .as_u64()
            .expect("manifest generator_version") as u32,
        cell_count: cells.len(),
        tile_count: tiles.len(),
        object_count: value["objects"].as_array().expect("objects array").len(),
        region_cells,
    };
    (bytes, canon)
}

/// Per-channel posterior comparison: the artifact on disk must
/// rebuild exactly the oracle view, hash included.
fn assert_same_case(channel: &str, artifact: &Path, expected: &Canon) {
    let (_bytes, got) = read_back_canon(artifact);
    assert_eq!(&got, expected, "{channel} artifact read-back == oracle");
    assert_eq!(
        got.world_hash, expected.world_hash,
        "{channel} world hash == oracle world hash"
    );
    assert!(
        got.region_cells.iter().any(|c| c.value != BIOME_EMPTY),
        "{channel} region carries derived non-empty cells"
    );
    assert!(
        got.region_cells
            .iter()
            .any(|c| c.tile_local_index.is_some()),
        "{channel} region carries derived Wang tiles"
    );
}

fn expected_region_cells_json(expected: &Canon) -> Value {
    Value::Array(
        expected
            .region_cells
            .iter()
            .map(|c| {
                json!({
                    "x": c.x,
                    "y": c.y,
                    "value": c.value,
                    "tile_local_index": c.tile_local_index,
                    "tileset_id": c.tileset_id,
                })
            })
            .collect(),
    )
}

fn assert_generate_envelope(
    channel: &str,
    envelope: &Value,
    expected: &Canon,
    expected_out: Option<&Path>,
) {
    assert_eq!(
        envelope["ok"],
        json!(true),
        "{channel} envelope: {envelope}"
    );
    assert_eq!(
        envelope["command"],
        json!("world-generate"),
        "{channel} command"
    );
    assert_eq!(envelope["seed"], json!(CASE_SEED), "{channel} seed");
    assert_eq!(envelope["width"], json!(CASE_WIDTH), "{channel} width");
    assert_eq!(envelope["height"], json!(CASE_HEIGHT), "{channel} height");
    assert_eq!(
        envelope["generator_version"],
        json!(WORLD_GENERATOR_VERSION),
        "{channel} generator version"
    );
    assert_eq!(
        envelope["world_hash"],
        json!(expected.world_hash),
        "{channel} world hash == oracle"
    );
    assert_eq!(
        envelope["cell_count"],
        json!(expected.cell_count),
        "{channel} cell count"
    );
    assert_eq!(
        envelope["tile_count"],
        json!(expected.tile_count),
        "{channel} tile count"
    );
    assert_eq!(
        envelope["object_count"],
        json!(expected.object_count),
        "{channel} object count"
    );
    assert_eq!(
        envelope["region"],
        json!({
            "x": CASE_REGION.x,
            "y": CASE_REGION.y,
            "width": CASE_REGION.width,
            "height": CASE_REGION.height,
        }),
        "{channel} region echo"
    );
    assert_eq!(
        envelope["region_cells"],
        expected_region_cells_json(expected),
        "{channel} region cells == oracle derived cells"
    );
    match expected_out {
        Some(path) => assert_eq!(
            envelope["out_path"],
            json!(path.display().to_string()),
            "{channel} out_path"
        ),
        None => assert_eq!(envelope["out_path"], Value::Null, "{channel} out_path null"),
    }
}

// ── CLI channel helpers ───────────────────────────────────────────

fn run_cli(args: &[&str]) -> Output {
    Command::new(sibling_binary("editor-scene-cli"))
        .args(args)
        .output()
        .expect("spawn editor-scene-cli")
}

fn cli_ok(args: &[&str]) -> Value {
    let out = run_cli(args);
    assert_eq!(
        out.status.code(),
        Some(0),
        "expected CLI success for {args:?}, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

fn cli_err_envelope(args: &[&str]) -> (i32, Value) {
    let out = run_cli(args);
    let code = out.status.code().expect("exit code");
    assert_ne!(code, 0, "expected CLI failure for {args:?}");
    assert!(out.stdout.is_empty(), "failure writes nothing to stdout");
    let envelope: Value = serde_json::from_slice(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["ok"], json!(false));
    (code, envelope)
}

/// Shared-dispatch argv tail (everything after the subcommand),
/// identical for the CLI binary and the SDK server channel.
fn world_cli_tail(out: &Path) -> Vec<String> {
    vec![
        "--seed".to_string(),
        CASE_SEED.to_string(),
        "--width".to_string(),
        CASE_WIDTH.to_string(),
        "--height".to_string(),
        CASE_HEIGHT.to_string(),
        "--sea-level-frac".to_string(),
        "0.6".to_string(),
        "--cave-fill-prob".to_string(),
        "0.4".to_string(),
        "--cave-steps".to_string(),
        "3".to_string(),
        "--max-props".to_string(),
        "12".to_string(),
        "--prop-min-dist".to_string(),
        "2.5".to_string(),
        "--region-x".to_string(),
        CASE_REGION.x.to_string(),
        "--region-y".to_string(),
        CASE_REGION.y.to_string(),
        "--region-width".to_string(),
        CASE_REGION.width.to_string(),
        "--region-height".to_string(),
        CASE_REGION.height.to_string(),
        "--out".to_string(),
        out.display().to_string(),
    ]
}

// ── AC1 + AC2: Rust service, CLI and discovery ────────────────────

#[test]
fn rust_service_cli_and_model_agree_on_the_case() {
    let dir = TempDir::new("service-cli");
    let oracle = generate(&case_params()).expect("oracle generation succeeds");
    let expected = canon_of_world(&oracle);
    assert_eq!(expected.seed, Some(CASE_SEED));
    assert_eq!(expected.generator_version, WORLD_GENERATOR_VERSION);
    assert_eq!(
        oracle.manifest.world_hash, expected.world_hash,
        "manifest hash is the canonical world hash"
    );
    assert!(
        expected.cell_count > 0 && expected.tile_count > 0,
        "case world carries derived cells and tiles: {expected:?}"
    );

    // The seed drives the world: a different seed generates a
    // different hash and different canonical bytes (the
    // cross-channel equality below pins the seed, not luck).
    let mut other_params = case_params();
    other_params.seed = Some(CASE_SEED + 1);
    let other = generate(&other_params).expect("other-seed generation succeeds");
    assert_ne!(
        other.world_hash(),
        expected.world_hash,
        "world hash follows the seed"
    );
    assert_ne!(
        other.to_canonical_json(),
        oracle.to_canonical_json(),
        "canonical artifact follows the seed"
    );

    // Rust service channel: one batch library request, then one
    // independent read of the written artifact — no GUI anywhere
    // in the path.
    let service_out = dir.path().join("case-service.json");
    std::fs::write(&service_out, oracle.to_canonical_json()).expect("service artifact writes");
    assert_same_case("rust-service", &service_out, &expected);

    // CLI channel: the real binary over the same request.
    let cli_out = dir.path().join("case-cli.json");
    let mut argv = vec!["world-generate".to_string()];
    argv.extend(world_cli_tail(&cli_out));
    let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let envelope = cli_ok(&arg_refs);
    assert_generate_envelope("cli", &envelope, &expected, Some(&cli_out));
    assert_same_case("cli", &cli_out, &expected);

    // The canonical artifact bytes are identical across the
    // service and CLI channels (sorted encoding, no process
    // leakage).
    let (service_bytes, _) = read_back_canon(&service_out);
    let (cli_bytes, _) = read_back_canon(&cli_out);
    assert_eq!(
        cli_bytes, service_bytes,
        "cli artifact bytes == service bytes"
    );

    // AC1 discovery: the passport names entry point, effect,
    // permission and surfaces; the real `capabilities` payload
    // carries the same contract.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "world.generate")
        .expect("world.generate passport exists");
    assert_eq!(passport.contract, "editor-scene-cli world-generate");
    assert_eq!(
        passport.effect,
        editor_protocol::CapabilityEffect::ExternalWrite
    );
    assert_eq!(passport.required_permission, "project.external-write");
    assert!(passport.implemented && passport.authorized && passport.verified);
    assert_eq!(passport.evidence, editor_protocol::EvidenceStatus::Pass);
    for surface in [
        editor_protocol::CapabilitySurface::Cli,
        editor_protocol::CapabilitySurface::Sdk,
        editor_protocol::CapabilitySurface::Mcp,
        editor_protocol::CapabilitySurface::CodeMode,
    ] {
        assert!(
            passport.surfaces.contains(&surface),
            "world.generate must declare surface {surface:?}"
        );
    }
    let discovery = cli_ok(&["capabilities"]);
    let entry = discovery["capabilities"]
        .as_array()
        .expect("capabilities array")
        .iter()
        .find(|c| c["id"] == json!("world.generate"))
        .expect("world.generate in discovered capabilities");
    assert_eq!(entry["contract"], json!("editor-scene-cli world-generate"));
    assert_eq!(entry["effect"], json!("external-write"));
    let discovered_passport = discovery["passports"]
        .as_array()
        .expect("passports array")
        .iter()
        .find(|p| p["id"] == json!("world.generate"))
        .expect("world.generate in discovered passports");
    assert_eq!(
        discovered_passport["required_permission"],
        json!("project.external-write")
    );
}

// ── MCP channel helpers (patterned on capability_channels_793) ────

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
                "clientInfo": { "name": "task804-world", "version": "0.1.0" }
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

/// MCP argument object for the case (snake_case catalog names).
fn world_mcp_args(out: &Path) -> Value {
    json!({
        "seed": CASE_SEED,
        "width": CASE_WIDTH,
        "height": CASE_HEIGHT,
        "sea_level_frac": 0.6,
        "cave_fill_prob": 0.4,
        "cave_steps": 3,
        "max_props": 12,
        "prop_min_dist": 2.5,
        "region_x": CASE_REGION.x,
        "region_y": CASE_REGION.y,
        "region_width": CASE_REGION.width,
        "region_height": CASE_REGION.height,
        "out": out.display().to_string(),
    })
}

// ── AC2: SDK server and MCP channels ──────────────────────────────

#[test]
fn sdk_server_and_mcp_agree_then_mcp_readonly_denies() {
    let dir = TempDir::new("sdk-mcp");
    let oracle = generate(&case_params()).expect("oracle generation succeeds");
    let expected = canon_of_world(&oracle);

    // SDK server channel: Rust server binary, shared args
    // dispatch, consumed by the Rust SdkClient.
    let sdk_out = dir.path().join("case-sdk.json");
    let mut sdk = SdkClient::spawn(dir.path());
    let mut argv = vec!["world-generate".to_string()];
    argv.extend(world_cli_tail(&sdk_out));
    let envelope = sdk.args_ok(argv);
    assert_generate_envelope("sdk-server", &envelope, &expected, Some(&sdk_out));
    assert_same_case("sdk-server", &sdk_out, &expected);
    let close = sdk.call(json!({ "method": "session.close", "params": {} }));
    assert_eq!(close["ok"], json!(true));
    std::thread::sleep(Duration::from_millis(300));
    let status = sdk
        .try_wait()
        .expect("poll child after close")
        .expect("child exits after session.close");
    assert!(status.success(), "clean SDK shutdown, got {status}");

    // MCP channel: generic op over the same shared dispatch.
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mcp_out = dir.path().join("case-mcp.json");
    let mut mcp = McpClient::spawn(&project, &[]);
    mcp.handshake();
    let listed = mcp.request("tools/list", json!({}));
    let discovered: Vec<String> = listed["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().expect("tool name").to_string())
        .collect();
    assert!(
        discovered.iter().any(|n| n == "world.generate"),
        "tools/list must announce world.generate: {discovered:?}"
    );
    let result = mcp.call("world.generate", world_mcp_args(&mcp_out));
    assert_generate_envelope("mcp", &result, &expected, Some(&mcp_out));
    assert_same_case("mcp", &mcp_out, &expected);
    mcp.shutdown();

    // AC3 permission lane: a --read-only MCP server denies the
    // external-write generation before dispatch; nothing is
    // written (the pre-seeded sentinel at --out survives).
    let denied_out = dir.path().join("case-denied.json");
    std::fs::write(&denied_out, b"keep-me").unwrap();
    let mut readonly = McpClient::spawn(&project, &["--read-only"]);
    readonly.handshake();
    let denied = readonly.call_error("world.generate", world_mcp_args(&denied_out));
    assert_eq!(
        denied["error"]["code"],
        json!("permission_denied"),
        "read-only denial: {denied}"
    );
    readonly.shutdown();
    assert_eq!(
        std::fs::read(&denied_out).expect("sentinel survives"),
        b"keep-me",
        "denied call must write nothing (independent read-back)"
    );
}

// ── AC3: invalid input rejected equivalently, nothing written ─────

fn seed_sentinel(path: &Path) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, b"keep-me").unwrap();
}

fn assert_sentinel_untouched(path: &Path) {
    assert_eq!(
        std::fs::read(path).expect("sentinel survives"),
        b"keep-me",
        "rejection must leave prior output byte-identical"
    );
    let siblings: Vec<String> = std::fs::read_dir(path.parent().expect("parent"))
        .expect("output dir lists")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".tmp"))
        .collect();
    assert!(
        siblings.is_empty(),
        "no partial temp artifacts left: {siblings:?}"
    );
}

#[test]
fn cli_rejections_write_nothing() {
    let dir = TempDir::new("reject-cli");

    // Width below the declared 4..=512 range: rejected by model
    // validation, before any artifact is written.
    let narrow_out = dir.path().join("narrow.json");
    seed_sentinel(&narrow_out);
    let (code, envelope) = cli_err_envelope(&[
        "world-generate",
        "--seed",
        "804",
        "--width",
        "2",
        "--height",
        "24",
        "--out",
        narrow_out.to_str().unwrap(),
    ]);
    assert_eq!(code, 5, "invalid width exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert!(
        envelope["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("width 2 outside 4..=512"),
        "width rejection names the model rule: {envelope}"
    );
    assert_sentinel_untouched(&narrow_out);

    // Sea level outside [0, 1]: same typed family, nothing written.
    let sea_out = dir.path().join("sea.json");
    seed_sentinel(&sea_out);
    let (code, envelope) = cli_err_envelope(&[
        "world-generate",
        "--seed",
        "804",
        "--width",
        "40",
        "--height",
        "24",
        "--sea-level-frac",
        "1.5",
        "--out",
        sea_out.to_str().unwrap(),
    ]);
    assert_eq!(code, 5, "invalid sea level exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_sentinel_untouched(&sea_out);

    // Region escaping the declared grid (35 + 12 > 40 columns):
    // rejected before generation writes anything.
    let region_out = dir.path().join("region.json");
    seed_sentinel(&region_out);
    let (code, envelope) = cli_err_envelope(&[
        "world-generate",
        "--seed",
        "804",
        "--width",
        "40",
        "--height",
        "24",
        "--region-x",
        "35",
        "--region-y",
        "3",
        "--region-width",
        "12",
        "--region-height",
        "8",
        "--out",
        region_out.to_str().unwrap(),
    ]);
    assert_eq!(code, 5, "out-of-grid region exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert!(
        envelope["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("outside the 40x24 grid"),
        "region rejection names the bounds rule: {envelope}"
    );
    assert_sentinel_untouched(&region_out);

    // Partial region flags: the four --region-* values are
    // all-or-none, never silently completed.
    let partial_out = dir.path().join("partial.json");
    seed_sentinel(&partial_out);
    let (code, envelope) = cli_err_envelope(&[
        "world-generate",
        "--seed",
        "804",
        "--width",
        "40",
        "--height",
        "24",
        "--region-x",
        "4",
        "--out",
        partial_out.to_str().unwrap(),
    ]);
    assert_eq!(code, 5, "partial region exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_sentinel_untouched(&partial_out);
}

#[test]
fn mcp_rejection_matches_cli_and_writes_nothing() {
    let dir = TempDir::new("reject-mcp");
    let cli_out = dir.path().join("cli-narrow.json");
    seed_sentinel(&cli_out);

    // The CLI envelope for the same input (the equivalence the
    // MCP lane must match by construction).
    let (cli_code, cli_envelope) = cli_err_envelope(&[
        "world-generate",
        "--seed",
        "804",
        "--width",
        "2",
        "--height",
        "24",
        "--out",
        cli_out.to_str().unwrap(),
    ]);
    assert_eq!(cli_code, 5);
    assert_eq!(cli_envelope["error"]["code"], json!("invalid_input"));
    assert_sentinel_untouched(&cli_out);

    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mcp_out = dir.path().join("mcp-narrow.json");
    seed_sentinel(&mcp_out);
    let mut mcp = McpClient::spawn(&project, &[]);
    mcp.handshake();
    let denied = mcp.call_error(
        "world.generate",
        json!({
            "seed": CASE_SEED,
            "width": 2,
            "height": CASE_HEIGHT,
            "out": mcp_out.display().to_string(),
        }),
    );
    mcp.shutdown();
    assert_eq!(
        denied["error"]["code"], cli_envelope["error"]["code"],
        "MCP rejection code must equal the CLI code: {denied}"
    );
    assert_eq!(
        denied["error"]["code"],
        json!("invalid_input"),
        "MCP rejection: {denied}"
    );
    assert_sentinel_untouched(&mcp_out);
}

// ── AC3: service invalid input + expired review (stale revision) ──

#[test]
fn service_rejections_and_stale_review_write_nothing() {
    // Missing seed at the Rust service: typed error, never an
    // invented default (the C25 mandatory-seed contract).
    let mut seedless = case_params();
    seedless.seed = None;
    assert_eq!(generate(&seedless), Err(WorldStudioError::MissingSeed));

    // Out-of-range parameter at the Rust service: typed error.
    let mut narrow = case_params();
    narrow.width = 2;
    assert!(matches!(
        generate(&narrow),
        Err(WorldStudioError::InvalidParam(_))
    ));

    // Expired revision lane (TASK-771): the world-generate
    // dispatch is pure seed+params with no revision input, so
    // expiry is proven at the region-regeneration adoption
    // service that consumes generated candidates. An unreviewed
    // seed change and a stale review_hash both reject typed
    // and leave the studio state untouched (independent
    // posterior read: regenerate_from_state hash unchanged).
    let mut state = WorldStudioState {
        params: Some(case_params()),
        ..Default::default()
    };
    let base = regenerate_from_state(&state).expect("stored manifest regenerates");
    let cell = (CASE_REGION.x + 1, CASE_REGION.y + 1);
    let hand_value = if base.value_at(cell.0, cell.1) == BIOME_WATER {
        BIOME_EMPTY
    } else {
        BIOME_WATER
    };
    state
        .paint_override(cell, hand_value, Principal::User, Timestamp(5), "hand edit")
        .expect("hand edit paints inside the grid");
    let state_before = state.clone();
    let mut candidate = case_params();
    candidate.seed = Some(CASE_SEED + 1);

    // Without any review the seed change is refused, untouched.
    assert!(matches!(
        adopt_regeneration(&mut state, &candidate, None),
        Err(WorldStudioError::UnreviewedChanges(_))
    ));
    assert_eq!(state, state_before, "unreviewed adoption mutates nothing");

    // Review the candidate, then move the state (a second hand
    // edit inside the region): the reviewed preview is now
    // stale — its review_hash no longer matches — and adoption
    // refuses typed with the moved state intact.
    let reviewed =
        preview_regeneration(&state, &candidate, &CASE_REGION).expect("region preview computes");
    let moved = regenerate_from_state(&state).expect("pre-move world regenerates");
    let second = (CASE_REGION.x + 2, CASE_REGION.y + 1);
    let second_value = if moved.value_at(second.0, second.1) == BIOME_WATER {
        BIOME_EMPTY
    } else {
        BIOME_WATER
    };
    state
        .paint_override(
            second,
            second_value,
            Principal::User,
            Timestamp(6),
            "later edit",
        )
        .expect("later edit paints inside the grid");
    let state_moved = state.clone();
    let hash_moved = regenerate_from_state(&state)
        .expect("moved state regenerates")
        .world_hash();
    assert!(matches!(
        adopt_regeneration(&mut state, &candidate, Some(&reviewed)),
        Err(WorldStudioError::UnreviewedChanges(_))
    ));
    assert_eq!(state, state_moved, "stale adoption mutates nothing");
    assert_eq!(
        regenerate_from_state(&state)
            .expect("posterior read regenerates")
            .world_hash(),
        hash_moved,
        "independent posterior read: moved state hash unchanged after stale adoption"
    );

    // A fresh reviewed preview adopts: the seed moves, hand
    // values survive per the declared override policy, and the
    // adopted world reads back equal to a regeneration from
    // the adopted state.
    let fresh =
        preview_regeneration(&state, &candidate, &CASE_REGION).expect("fresh preview computes");
    let adopted = adopt_regeneration(&mut state, &candidate, Some(&fresh))
        .expect("reviewed adoption succeeds");
    assert_eq!(
        state.params.as_ref().expect("params stored").seed,
        Some(CASE_SEED + 1)
    );
    assert_eq!(adopted.value_at(cell.0, cell.1), hand_value);
    assert_eq!(
        adopted.world_hash(),
        regenerate_from_state(&state)
            .expect("adopted state regenerates")
            .world_hash()
    );
}

// ── AC2: Code Mode data-plan execution + allowlist denial ─────────

struct CodeModeRun {
    envelope: Value,
    exit_code: i32,
}

/// Run `editor-code-mode --plan` with provider vars stripped
/// (data plans execute host-side through the MCP bridge; the
/// JS+provider lane is owned by the ignored tests in
/// `tests/code_mode.rs`).
fn run_data_plan(project: &Path, plan: &Path, extra_args: &[&str]) -> CodeModeRun {
    // The bridge confines `out` to project-relative paths and
    // the MCP child inherits this process's cwd, so run from
    // the project dir (the intended host usage).
    std::fs::create_dir_all(project).expect("create project dir");
    let mut cmd = Command::new(sibling_binary("editor-code-mode"));
    cmd.current_dir(project);
    cmd.arg("--project-dir")
        .arg(project)
        .arg("--plan")
        .arg(plan)
        .args(extra_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_URL")
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_API_KEY")
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_IMAGE");
    let started = Instant::now();
    let mut child = cmd.spawn().expect("spawn editor-code-mode --plan");
    let stdout = child.stdout.take().expect("child stdout");
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        let mut text = String::new();
        let mut reader = BufReader::new(stdout);
        let _ = reader.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let deadline = started + Duration::from_secs(60);
    loop {
        if let Some(status) = child.try_wait().expect("wait editor-code-mode") {
            let text = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            let envelope: Value =
                serde_json::from_str(text.trim()).expect("envelope is one JSON object");
            return CodeModeRun {
                envelope,
                exit_code: status.code().unwrap_or(-1),
            };
        }
        assert!(
            Instant::now() < deadline,
            "editor-code-mode did not finish within 60s"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn write_plan(dir: &Path, name: &str, value: &Value) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, serde_json::to_string(value).unwrap()).unwrap();
    path
}

#[test]
fn codemode_dataplan_executes_and_allowlist_denies() {
    let dir = TempDir::new("codemode-plan");
    let oracle = generate(&case_params()).expect("oracle generation succeeds");
    let expected = canon_of_world(&oracle);

    // Happy path: one data-plan step through the derived
    // external-write allowlist, same explicit parameters.
    // `out` is project-relative (bridge confinement); the
    // posterior read resolves it inside the project dir.
    let project = dir.path().join("project");
    let cm_out = project.join("case-codemode.json");
    let plan_value = json!({ "version": 1, "steps": [
        { "id": "generate", "tool": "world.generate", "args": {
            "seed": CASE_SEED,
            "width": CASE_WIDTH,
            "height": CASE_HEIGHT,
            "sea_level_frac": 0.6,
            "cave_fill_prob": 0.4,
            "cave_steps": 3,
            "max_props": 12,
            "prop_min_dist": 2.5,
            "region_x": CASE_REGION.x,
            "region_y": CASE_REGION.y,
            "region_width": CASE_REGION.width,
            "region_height": CASE_REGION.height,
            "out": "case-codemode.json",
        } },
    ]});
    let plan = write_plan(dir.path(), "world-plan.json", &plan_value);
    let run = run_data_plan(&project, &plan, &["--allow-external-write"]);
    assert_eq!(run.exit_code, 0, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "completed");
    assert_eq!(run.envelope["mcp_calls"], 1);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0]["ok"], json!(true), "{steps:?}");
    assert_eq!(steps[0]["result"]["ok"], json!(true), "code-mode envelope");
    assert_eq!(
        steps[0]["result"]["command"],
        json!("world-generate"),
        "code-mode command"
    );
    assert_eq!(
        steps[0]["result"]["world_hash"],
        json!(expected.world_hash),
        "code-mode world hash == oracle hash"
    );
    assert_eq!(
        steps[0]["result"]["out_path"],
        json!("case-codemode.json"),
        "code-mode out_path stays project-relative"
    );
    assert_same_case("code-mode", &cm_out, &expected);

    // AC3 permission lane: without the tool in the allowlist
    // the step is denied at the bridge and nothing is
    // written.
    let denied_out = project.join("case-denied.json");
    seed_sentinel(&denied_out);
    let denied_plan_value = json!({ "version": 1, "steps": [
        { "id": "generate", "tool": "world.generate", "args": {
            "seed": CASE_SEED,
            "width": CASE_WIDTH,
            "height": CASE_HEIGHT,
            "out": "case-denied.json",
        } },
    ]});
    let denied_plan = write_plan(dir.path(), "world-plan-deny.json", &denied_plan_value);
    let run = run_data_plan(&project, &denied_plan, &["--allow-tool", "scene.get"]);
    assert_eq!(run.exit_code, 4, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "program_error");
    assert_eq!(run.envelope["denied_calls"], 1);
    assert_eq!(run.envelope["mcp_calls"], 0);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1, "plan must stop at the denied step");
    assert_eq!(steps[0]["error"]["code"], "denied");
    assert_sentinel_untouched(&denied_out);
}

// ── AC2: Code Mode discovery boundary + WebMCP host delivery ──────

fn run_code_mode_failclosed(project: &Path, extra_args: &[&str]) -> Value {
    std::fs::create_dir_all(project).expect("create project dir");
    let program = project.join("noop.js");
    std::fs::write(&program, "console.log('noop');\n").expect("write program");
    let mut cmd = Command::new(sibling_binary("editor-code-mode"));
    cmd.arg("--project-dir")
        .arg(project)
        .arg("--program")
        .arg(program)
        .args(extra_args)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_URL")
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_API_KEY")
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_IMAGE");
    let mut child = cmd.spawn().expect("spawn editor-code-mode");
    let stdout = child.stdout.take().expect("child stdout");
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        let mut text = String::new();
        let mut reader = BufReader::new(stdout);
        let _ = reader.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if child.try_wait().expect("wait editor-code-mode").is_some() {
            let text = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            return serde_json::from_str(text.trim()).expect("envelope is one JSON object");
        }
        assert!(
            Instant::now() < deadline,
            "editor-code-mode did not finish within 60s"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn codemode_discovery_boundary_and_webmcp_host_delivery() {
    // Derived Code Mode and MCP surfaces contain world.generate.
    let derived: Vec<String> = editor_protocol::derived_codemode_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        derived.iter().any(|n| n == "world.generate"),
        "derived Code Mode surface must contain world.generate: {derived:?}"
    );
    let derived_mcp: Vec<String> = editor_protocol::derived_mcp_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        derived_mcp.iter().any(|n| n == "world.generate"),
        "derived MCP surface must contain world.generate: {derived_mcp:?}"
    );

    // Default fail-closed allowlist excludes it
    // (external-write); --allow-external-write restores it.
    // JS program execution stays NOT_RUN: provider_unavailable
    // is asserted here, never success.
    let dir = TempDir::new("codemode-discovery");
    let project = dir.path().join("project");
    let envelope = run_code_mode_failclosed(&project, &[]);
    assert_eq!(
        envelope["outcome"],
        json!("provider_unavailable"),
        "without a provider the JS run must fail closed: {envelope}"
    );
    let allowlist: Vec<String> = envelope["allowlist"]
        .as_array()
        .expect("allowlist array")
        .iter()
        .map(|v| v.as_str().expect("allowlist entry").to_string())
        .collect();
    assert!(
        !allowlist.iter().any(|n| n == "world.generate"),
        "default allowlist must exclude external-write world.generate"
    );
    let envelope = run_code_mode_failclosed(&project, &["--allow-external-write"]);
    assert_eq!(envelope["outcome"], json!("provider_unavailable"));
    let allowlist: Vec<String> = envelope["allowlist"]
        .as_array()
        .expect("allowlist array")
        .iter()
        .map(|v| v.as_str().expect("allowlist entry").to_string())
        .collect();
    assert!(
        allowlist.iter().any(|n| n == "world.generate"),
        "--allow-external-write must restore world.generate discovery"
    );

    // WebMCP host delivery: no WebMcp surface, no derived
    // browser tool, absence reads not-on-surface — the case
    // is delivered to the native host and the browser gains
    // no filesystem capability.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "world.generate")
        .expect("world.generate passport exists");
    assert!(
        !passport
            .surfaces
            .contains(&editor_protocol::CapabilitySurface::WebMcp),
        "world.generate requires a host file path: no WebMcp surface"
    );
    let webmcp_tools: Vec<String> = editor_protocol::derived_webmcp_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        !webmcp_tools.iter().any(|n| n == "world.generate"),
        "world.generate must not derive a WebMCP tool"
    );
    assert_eq!(
        editor_protocol::capability_absence(
            Some(passport),
            Some(editor_protocol::CapabilitySurface::WebMcp),
        ),
        Some(editor_protocol::CapabilityAbsence::NotOnSurface),
        "WebMCP absence must read as not-on-surface (host delivery)"
    );
    let view = editor_protocol::channel_view(
        passport,
        Some(editor_protocol::CapabilitySurface::WebMcp),
        false,
        None,
    );
    assert_eq!(
        view.last_effect_outcome(),
        editor_protocol::CheckedOutcome::NotRun,
        "no browser session effect may be claimed for world.generate"
    );
}
