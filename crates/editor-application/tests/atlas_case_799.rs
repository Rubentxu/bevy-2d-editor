//! TASK-799 — one atlas case (two sources, one sheet) executed
//! end to end through every applicable channel on the same
//! reproducible inputs, with an independent posterior read of
//! the stored effect (`plan.json`) per channel.
//!
//! The operation under test is the existing batch
//! `atlas-pack` dispatch (TASK-220: `atlas_cli::pack_directory`
//! over the pure `editor-model` packer), inventoried as
//! `atlas.pack` by TASK-799 — no new domain operation. One batch
//! request packs the two-source directory; one read of the
//! written `plan.json` queries back coordinates, fingerprint
//! and occupancy (AC1). The same case is compared across:
//!
//! - Rust service: direct `pack_directory` library call plus an
//!   independent pure-model recomputation (`pack_atlas` over
//!   sources rebuilt from the same file bytes) — PASS here.
//! - CLI (`editor-scene-cli` binary): envelope + `plan.json`
//!   read-back — PASS here.
//! - SDK server (`editor-sdk-server`, Rust consumer over the
//!   persistent NDJSON transport, shared args dispatch): PASS
//!   here.
//! - MCP (`editor-mcp-server` stdio generic op `atlas.pack`):
//!   PASS here; a `--read-only` server denies the same call
//!   with `permission_denied` (AC3).
//! - Code Mode (`editor-code-mode`): discovery contrasted
//!   PASSES (derived surface contains `atlas.pack`; the default
//!   fail-closed allowlist excludes it as external-write;
//!   `--allow-external-write` restores it). Execution inside
//!   the sandbox is NOT_RUN: no OpenSandbox provider exists in
//!   this environment, both envelopes assert
//!   `provider_unavailable`, and that outcome is never counted
//!   as a success (the `#[ignore]`d provider tests own it).
//! - WebMCP: host delivery. The batch requires host files, so
//!   the passport declares no `WebMcp` surface and the derived
//!   WebMCP tool list excludes `atlas.pack` (asserted here):
//!   the browser gains no filesystem capability and the native
//!   host channels above execute the case. Real-browser CDP
//!   execution is NOT_RUN in this environment (no Chromium);
//!   nothing browser-side is credited by this file.
//!
//! AC3 negative lanes (CLI + MCP): corrupt PNG input and an
//! oversized frame are rejected with equivalent `invalid_input`
//! envelopes and write nothing (a sentinel file in the output
//! directory survives byte-identical, with no `plan.json` or
//! sheet added; the sentinel is read back independently).
//! Stale revision is not applicable to this operation: the
//! batch carries no revision/CAS input (it packs the input
//! directory snapshot as found); revision gates belong to the
//! studio-state ops (TASK-765), not to this batch.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_application::atlas_cli::pack_directory;
use editor_model::atlas::{AtlasPlan, AtlasSource, PackOptions, pack_atlas};
use editor_model::ids::StableId;
use editor_model::revision::revision_of_bytes;
use image::{Rgba, RgbaImage};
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
            "bevy2d-atlas799-{tag}-{}-{n}-{nanos}",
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

/// Fully opaque patterned PNG (alpha trim is a no-op, so the
/// pure-model mirror below is exact without replicating trim).
fn patterned_png(path: &Path, w: u32, h: u32, seed: u32) {
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let r = ((x * 7 + seed * 31) % 256) as u8;
            let g = ((y * 11 + seed * 17) % 256) as u8;
            let b = (((x + y) * 3 + seed) % 256) as u8;
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    img.save(path).expect("png writes");
}

fn case_options() -> PackOptions {
    PackOptions {
        max_width: 128,
        max_height: 128,
        padding: 2,
        extrude: 0,
        ..PackOptions::default()
    }
}

/// Write the two-source input directory (`alpha` 32x24, `beta`
/// 24x16) and return its path.
fn write_case_inputs(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    patterned_png(&dir.join("alpha.png"), 32, 24, 1);
    patterned_png(&dir.join("beta.png"), 24, 16, 2);
    dir.to_path_buf()
}

/// Canonical comparison view of one channel's outcome: plan
/// fingerprint, occupancy bits, sheet count, and per-frame
/// `(sheet, x, y, w, h)` coordinates.
#[derive(Debug, PartialEq)]
struct Canon {
    fingerprint: String,
    occupancy_bits: u64,
    sheets: usize,
    frames: BTreeMap<String, (u32, u32, u32, u32, u32)>,
}

fn canon_of_plan(plan: &AtlasPlan) -> Canon {
    let mut frames = BTreeMap::new();
    for frame in &plan.frames {
        frames.insert(
            frame.id.as_str().to_string(),
            (
                frame.atlas_index,
                frame.atlas_rect.x,
                frame.atlas_rect.y,
                frame.atlas_rect.w,
                frame.atlas_rect.h,
            ),
        );
    }
    Canon {
        fingerprint: plan.fingerprint.clone(),
        occupancy_bits: plan.occupancy().to_bits(),
        sheets: plan.sheets.len(),
        frames,
    }
}

/// Independent posterior read: parse the `plan.json` a channel
/// wrote and validate it as its own stored effect.
fn read_back_plan(output_dir: &Path) -> AtlasPlan {
    let path = output_dir.join("plan.json");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let plan: AtlasPlan = serde_json::from_slice(&bytes).expect("plan.json parses");
    plan.validate().expect("stored plan validates");
    plan
}

/// Pure-model recomputation from the same file bytes: sources
/// rebuilt exactly as the batch builder constructs them with
/// trimming disabled (full-size trim, content hash over bytes).
fn model_mirror_plan(input_dir: &Path, options: &PackOptions) -> AtlasPlan {
    let mut sources = Vec::new();
    for (stem, w, h) in [("alpha", 32u32, 24u32), ("beta", 24u32, 16u32)] {
        let bytes = std::fs::read(input_dir.join(format!("{stem}.png"))).expect("input bytes");
        let mut source = AtlasSource::new(StableId::new(stem), w, h);
        source.content_hash = revision_of_bytes(&bytes);
        sources.push(source);
    }
    let plan = pack_atlas(&sources, options).expect("model pack succeeds");
    assert_eq!(plan.sheets.len(), 1, "both sources fit one sheet");
    plan
}

fn assert_same_case(channel: &str, got: &Canon, expected: &Canon) {
    assert_eq!(
        got.fingerprint, expected.fingerprint,
        "{channel} fingerprint"
    );
    assert_eq!(
        got.occupancy_bits, expected.occupancy_bits,
        "{channel} occupancy"
    );
    assert_eq!(got.sheets, expected.sheets, "{channel} sheet count");
    assert_eq!(got.frames, expected.frames, "{channel} frame coordinates");
    let occupancy = f64::from_bits(got.occupancy_bits);
    assert!(
        occupancy > 0.0 && occupancy <= 1.0,
        "{channel} occupancy range"
    );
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

fn atlas_pack_cli_args(input: &Path, output: &Path) -> Vec<String> {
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
                "clientInfo": { "name": "task799-atlas", "version": "0.1.0" }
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

// ── AC1 + AC2: Rust service, CLI and discovery ────────────────────

#[test]
fn rust_service_cli_and_model_agree_on_the_case() {
    let dir = TempDir::new("service-cli");
    let input = write_case_inputs(&dir.path().join("in"));
    let options = case_options();

    // Independent pure-model recomputation (the oracle every
    // other channel must match).
    let expected_plan = model_mirror_plan(&input, &options);
    assert_eq!(expected_plan.frames.len(), 2, "two sources planned");
    let expected = canon_of_plan(&expected_plan);

    // Rust service channel: one batch library request, then one
    // read of the written plan — no GUI anywhere in the path.
    let service_out = dir.path().join("out-service");
    let outcome = pack_directory(&input, &service_out, &options, false)
        .expect("Rust service batch pack succeeds");
    assert_eq!(outcome.plan.fingerprint, expected.fingerprint);
    let service_readback = read_back_plan(&service_out);
    assert_same_case("rust-service", &canon_of_plan(&service_readback), &expected);
    assert!(
        service_out.join(format!("atlas_{}.png", 0)).is_file(),
        "sheet PNG written beside plan.json"
    );

    // CLI channel: the real binary over the same inputs.
    let cli_out = dir.path().join("out-cli");
    let args = atlas_pack_cli_args(&input, &cli_out);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let envelope = cli_ok(&arg_refs);
    assert_eq!(envelope["ok"], json!(true));
    assert_eq!(envelope["command"], json!("atlas-pack"));
    assert_eq!(envelope["fingerprint"], json!(expected.fingerprint));
    assert_eq!(
        envelope["occupancy"].as_f64().map(f64::to_bits),
        Some(expected.occupancy_bits),
        "CLI occupancy must equal the model occupancy"
    );
    assert_eq!(envelope["frames"], json!(2));
    assert_eq!(envelope["sheets"].as_array().expect("sheets").len(), 1);
    let cli_readback = read_back_plan(&cli_out);
    assert_same_case("cli", &canon_of_plan(&cli_readback), &expected);

    // AC1 discovery: the passport names input entry point,
    // effect, permission and surfaces; the real `capabilities`
    // discovery payload carries the same contract.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "atlas.pack")
        .expect("atlas.pack passport exists");
    assert_eq!(passport.contract, "editor-scene-cli atlas-pack");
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
            "atlas.pack must declare surface {surface:?}"
        );
    }
    let discovery = cli_ok(&["capabilities"]);
    let entry = discovery["capabilities"]
        .as_array()
        .expect("capabilities array")
        .iter()
        .find(|c| c["id"] == json!("atlas.pack"))
        .expect("atlas.pack in discovered capabilities");
    assert_eq!(entry["contract"], json!("editor-scene-cli atlas-pack"));
    assert_eq!(entry["effect"], json!("external-write"));
    let discovered_passport = discovery["passports"]
        .as_array()
        .expect("passports array")
        .iter()
        .find(|p| p["id"] == json!("atlas.pack"))
        .expect("atlas.pack in discovered passports");
    assert_eq!(
        discovered_passport["required_permission"],
        json!("project.external-write")
    );
}

// ── AC2: SDK server and MCP channels ──────────────────────────────

#[test]
fn sdk_server_and_mcp_agree_then_mcp_readonly_denies() {
    let dir = TempDir::new("sdk-mcp");
    let input = write_case_inputs(&dir.path().join("in"));
    let options = case_options();
    let expected = canon_of_plan(&model_mirror_plan(&input, &options));

    // SDK server channel: Rust server binary, shared args
    // dispatch, consumed by the Rust SdkClient.
    let sdk_out = dir.path().join("out-sdk");
    let mut sdk = SdkClient::spawn(dir.path());
    let mut argv = vec!["atlas-pack".to_string()];
    argv.extend(atlas_pack_cli_args(&input, &sdk_out).into_iter().skip(1));
    let envelope = sdk.args_ok(argv);
    assert_eq!(envelope["command"], json!("atlas-pack"));
    assert_eq!(envelope["fingerprint"], json!(expected.fingerprint));
    assert_eq!(
        envelope["occupancy"].as_f64().map(f64::to_bits),
        Some(expected.occupancy_bits),
        "SDK occupancy must equal the model occupancy"
    );
    let sdk_readback = read_back_plan(&sdk_out);
    assert_same_case("sdk-server", &canon_of_plan(&sdk_readback), &expected);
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
    let mcp_out = dir.path().join("out-mcp");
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
        discovered.iter().any(|n| n == "atlas.pack"),
        "tools/list must announce atlas.pack: {discovered:?}"
    );
    let result = mcp.call(
        "atlas.pack",
        json!({
            "input_dir": input.display().to_string(),
            "output_dir": mcp_out.display().to_string(),
            "max_width": 128,
            "max_height": 128,
            "padding": 2,
            "no_trim": true,
        }),
    );
    assert_eq!(result["fingerprint"], json!(expected.fingerprint));
    assert_eq!(
        result["occupancy"].as_f64().map(f64::to_bits),
        Some(expected.occupancy_bits),
        "MCP occupancy must equal the model occupancy"
    );
    let mcp_readback = read_back_plan(&mcp_out);
    assert_same_case("mcp", &canon_of_plan(&mcp_readback), &expected);
    mcp.shutdown();

    // AC3 permission lane: a --read-only MCP server denies the
    // external-write batch before dispatch; nothing is written.
    let denied_out = dir.path().join("out-denied");
    std::fs::create_dir_all(&denied_out).unwrap();
    std::fs::write(denied_out.join("sentinel.txt"), b"keep-me").unwrap();
    let mut readonly = McpClient::spawn(&project, &["--read-only"]);
    readonly.handshake();
    let denied = readonly.call_error(
        "atlas.pack",
        json!({
            "input_dir": input.display().to_string(),
            "output_dir": denied_out.display().to_string(),
            "no_trim": true,
        }),
    );
    assert_eq!(
        denied["error"]["code"],
        json!("permission_denied"),
        "read-only denial: {denied}"
    );
    readonly.shutdown();
    assert_eq!(
        std::fs::read(denied_out.join("sentinel.txt")).expect("sentinel survives"),
        b"keep-me",
        "denied call must write nothing (independent read-back)"
    );
    assert!(
        !denied_out.join("plan.json").exists(),
        "denied call must not write plan.json"
    );
}

// ── AC3: invalid input rejected equivalently, nothing written ─────

fn assert_output_untouched(output: &Path) {
    assert_eq!(
        std::fs::read(output.join("sentinel.txt")).expect("sentinel survives"),
        b"keep-me",
        "rejection must leave prior output byte-identical"
    );
    let names: Vec<String> = std::fs::read_dir(output)
        .expect("output dir lists")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["sentinel.txt".to_string()], "no partial writes");
}

#[test]
fn cli_rejections_write_nothing() {
    let dir = TempDir::new("reject-cli");

    // Corrupt PNG beside a good one.
    let bad_in = dir.path().join("bad-in");
    std::fs::create_dir_all(&bad_in).unwrap();
    patterned_png(&bad_in.join("alpha.png"), 32, 24, 1);
    std::fs::write(bad_in.join("beta.png"), b"not a png").unwrap();
    let bad_out = dir.path().join("bad-out");
    std::fs::create_dir_all(&bad_out).unwrap();
    std::fs::write(bad_out.join("sentinel.txt"), b"keep-me").unwrap();
    let args = atlas_pack_cli_args(&bad_in, &bad_out);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(code, 5, "invalid input exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_output_untouched(&bad_out);

    // Oversized frame: 200px wide source against a 64px bin.
    let big_in = dir.path().join("big-in");
    std::fs::create_dir_all(&big_in).unwrap();
    patterned_png(&big_in.join("alpha.png"), 200, 10, 3);
    patterned_png(&big_in.join("beta.png"), 24, 16, 2);
    let big_out = dir.path().join("big-out");
    std::fs::create_dir_all(&big_out).unwrap();
    std::fs::write(big_out.join("sentinel.txt"), b"keep-me").unwrap();
    let (code, envelope) = cli_err_envelope(&[
        "atlas-pack",
        "--input-dir",
        big_in.to_str().unwrap(),
        "--output-dir",
        big_out.to_str().unwrap(),
        "--max-width",
        "64",
        "--max-height",
        "64",
        "--no-trim",
    ]);
    assert_eq!(code, 5, "oversized exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_output_untouched(&big_out);
}

#[test]
fn mcp_rejection_matches_cli_and_writes_nothing() {
    let dir = TempDir::new("reject-mcp");
    let bad_in = dir.path().join("bad-in");
    std::fs::create_dir_all(&bad_in).unwrap();
    patterned_png(&bad_in.join("alpha.png"), 32, 24, 1);
    std::fs::write(bad_in.join("beta.png"), b"not a png").unwrap();
    let bad_out = dir.path().join("bad-out");
    std::fs::create_dir_all(&bad_out).unwrap();
    std::fs::write(bad_out.join("sentinel.txt"), b"keep-me").unwrap();

    // The CLI envelope for the same input (the equivalence the
    // MCP lane must match by construction).
    let args = atlas_pack_cli_args(&bad_in, &dir.path().join("cli-out"));
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (cli_code, cli_envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(cli_code, 5);
    assert_eq!(cli_envelope["error"]["code"], json!("invalid_input"));

    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mut mcp = McpClient::spawn(&project, &[]);
    mcp.handshake();
    let denied = mcp.call_error(
        "atlas.pack",
        json!({
            "input_dir": bad_in.display().to_string(),
            "output_dir": bad_out.display().to_string(),
            "no_trim": true,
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
    assert_output_untouched(&bad_out);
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
    // Derived Code Mode surface contains atlas.pack (Mcp +
    // CodeMode surfaces, full external-write derivation).
    let derived: Vec<String> = editor_protocol::derived_codemode_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        derived.iter().any(|n| n == "atlas.pack"),
        "derived Code Mode surface must contain atlas.pack: {derived:?}"
    );

    // Default fail-closed allowlist excludes it (external-write);
    // --allow-external-write restores it. Execution stays
    // NOT_RUN: provider_unavailable is asserted, never success.
    let dir = TempDir::new("codemode");
    let project = dir.path().join("project");
    let envelope = run_code_mode_failclosed(&project, &[]);
    assert_eq!(
        envelope["outcome"],
        json!("provider_unavailable"),
        "without a provider the run must fail closed: {envelope}"
    );
    let allowlist: Vec<String> = envelope["allowlist"]
        .as_array()
        .expect("allowlist array")
        .iter()
        .map(|v| v.as_str().expect("allowlist entry").to_string())
        .collect();
    assert!(
        !allowlist.iter().any(|n| n == "atlas.pack"),
        "default allowlist must exclude external-write atlas.pack"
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
        allowlist.iter().any(|n| n == "atlas.pack"),
        "--allow-external-write must restore atlas.pack discovery"
    );

    // WebMCP host delivery: no WebMcp surface, no derived
    // browser tool, absence reads not-on-surface — the case is
    // delivered to the native host and the browser gains no
    // filesystem capability.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "atlas.pack")
        .expect("atlas.pack passport exists");
    assert!(
        !passport
            .surfaces
            .contains(&editor_protocol::CapabilitySurface::WebMcp),
        "atlas.pack requires host files: no WebMcp surface"
    );
    let webmcp_tools: Vec<String> = editor_protocol::derived_webmcp_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        !webmcp_tools.iter().any(|n| n == "atlas.pack"),
        "atlas.pack must not derive a WebMCP tool"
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
        "no browser session effect may be claimed for atlas.pack"
    );
}
