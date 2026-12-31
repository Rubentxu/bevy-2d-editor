//! TASK-801 — one illumination-map case (asymmetric reliefs,
//! explicit parameters) executed end to end through every
//! applicable channel on the same reproducible inputs, with an
//! independent posterior read of the stored effect (`plan.json`
//! plus the normal sheets) per channel.
//!
//! The operation under test is the existing batch
//! `illuminator-pack-set` dispatch (TASK-224: `pack_illuminated_
//! set_directory` over the pure `generate_illuminated_maps`
//! service, TASK-774), inventoried as `illuminator.pack_set` by
//! TASK-801 — no new domain operation. One batch request packs
//! the two-ramp colour directory; one read of the written plan
//! and normal sheets queries back channels and normal
//! orientation (AC1). The same case is compared across:
//!
//! - Rust service: direct `pack_illuminated_set_directory`
//!   library call plus an independent pure-model recomputation
//!   (`generate_illuminated_maps` over the same file bytes) —
//!   PASS here.
//! - CLI (`editor-scene-cli` binary): envelope + read-back —
//!   PASS here.
//! - SDK server (`editor-sdk-server`, Rust consumer over the
//!   persistent NDJSON transport, shared args dispatch): PASS
//!   here.
//! - MCP (`editor-mcp-server` stdio generic op
//!   `illuminator.pack_set`): PASS here; a `--read-only` server
//!   denies the same call with `permission_denied` (AC3).
//! - Code Mode (`editor-code-mode`): a data-plan step through
//!   the derived `--allow-external-write` surface executes the
//!   case and reads back equal to the oracle, and an allowlist
//!   without the tool denies it with zero writes (AC3,
//!   TASK-798 pattern); discovery fail-closed envelopes are
//!   contrasted here too. JS *program* execution inside the
//!   OpenSandbox provider is NOT_RUN in this committed file
//!   (env stripped; the `#[ignore]`d provider tests in
//!   `tests/code_mode.rs` own that lane) and
//!   `provider_unavailable` is asserted, never counted success.
//!   A manual provider smoke on this revision (local
//!   OpenSandbox, `mcp.call('illuminator.pack_set', …)`, 2026-12-31)
//!   completed with `mcp_calls=1` and a byte-equal normal sheet /
//!   equal plan fingerprint vs the CLI channel; recorded in the
//!   TASK-801 backlog evidence, not credited by this file.
//! - WebMCP: host delivery. The batch requires host files, so
//!   the passport declares no `WebMcp` surface and the derived
//!   WebMCP tool list excludes `illuminator.pack_set`
//!   (asserted here): the browser gains no filesystem
//!   capability and the native host channels execute the case.
//!   Real-browser CDP execution is NOT_RUN in this environment
//!   (no Chromium); nothing browser-side is credited here.
//!
//! Orientation (TASK-774 declaration, image space y down,
//! OpenGL convention): a slope whose height grows toward `+x`
//! encodes `R < 128`; a slope growing toward `+y` (down) encodes
//! `G > 128`. The case plants one ramp of each kind, so the
//! read-back normal crops pin both axes per channel (AC2).
//!
//! AC3 negative lanes: corrupt PNG and a bogus `--gradient`
//! are rejected with equivalent `invalid_input` envelopes and
//! write nothing (sentinel byte-identical, no plan/sheets or
//! staging left); a negative normal strength is rejected at the
//! service before any output directory is created; the model
//! document gate rejects a stale `expected_revision` with a
//! typed conflict and no mutation (the batch dispatch itself
//! carries no revision input — it packs the colour directory
//! snapshot as found — so the revision lane lives at the
//! document service the batch generation shares).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_application::atlas_cli::{
    IlluminatorBatchOptions, pack_illuminated_set_directory, rotate_crop,
};
use editor_model::atlas::PackOptions;
use editor_model::sprite_illuminator::{
    GradientMethod, HeightSource, IlluminatorCommand, IlluminatorDocument, IlluminatorError,
    NormalConvention, NormalParams, apply_illuminator_command, generate_illuminated_maps,
};
use editor_model::texture_set::{MapKind, TextureSetLimits, TextureSetPlan};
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
            "bevy2d-illuminator801-{tag}-{}-{n}-{nanos}",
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

const CASE_W: u32 = 32;
const CASE_H: u32 = 24;
const CASE_STRENGTH: f32 = 3.0;

/// Explicit normal parameters every channel must receive:
/// Sobel gradient, OpenGL convention, strength 3.
fn case_normal_params() -> NormalParams {
    NormalParams {
        strength: CASE_STRENGTH,
        method: GradientMethod::Sobel,
        convention: NormalConvention::OpenGl,
    }
}

fn case_pack_options() -> PackOptions {
    PackOptions {
        max_width: 128,
        max_height: 128,
        padding: 2,
        extrude: 0,
        ..PackOptions::default()
    }
}

fn case_batch_options() -> IlluminatorBatchOptions {
    IlluminatorBatchOptions {
        normal: case_normal_params(),
        height_source: HeightSource::LuminanceTimesAlpha,
        tile: false,
    }
}

/// Write the two-ramp colour directory: `ramp_x` brightens
/// toward +x only, `ramp_y` toward +y (down) only — asymmetric
/// reliefs whose normals must encode R<128 / G>128 respectively.
fn write_case_inputs(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let mut ramp_x = RgbaImage::new(CASE_W, CASE_H);
    let mut ramp_y = RgbaImage::new(CASE_W, CASE_H);
    for y in 0..CASE_H {
        for x in 0..CASE_W {
            let gx = (20 + x * 7).min(255) as u8;
            ramp_x.put_pixel(x, y, Rgba([gx, gx, gx, 255]));
            let gy = (20 + y * 9).min(255) as u8;
            ramp_y.put_pixel(x, y, Rgba([gy, gy, gy, 255]));
        }
    }
    ramp_x.save(dir.join("ramp_x.png")).expect("png writes");
    ramp_y.save(dir.join("ramp_y.png")).expect("png writes");
    dir.to_path_buf()
}

/// Independent pure-model oracle: decoded colour bytes through
/// `generate_illuminated_maps` under the explicit case params.
fn oracle_normal(input_dir: &Path, stem: &str) -> RgbaImage {
    let img = image::open(input_dir.join(format!("{stem}.png")))
        .expect("colour source opens")
        .to_rgba8();
    let (w, h) = img.dimensions();
    let px: Vec<[u8; 4]> = img.pixels().map(|p| p.0).collect();
    let generated = generate_illuminated_maps(
        &px,
        w,
        h,
        &case_normal_params(),
        HeightSource::LuminanceTimesAlpha,
        false,
    )
    .expect("oracle generation succeeds");
    RgbaImage::from_raw(
        w,
        h,
        generated.normal.pixels.iter().flatten().copied().collect(),
    )
    .expect("oracle normal image")
}

fn case_oracles(input_dir: &Path) -> BTreeMap<String, RgbaImage> {
    BTreeMap::from([
        ("ramp_x".to_string(), oracle_normal(input_dir, "ramp_x")),
        ("ramp_y".to_string(), oracle_normal(input_dir, "ramp_y")),
    ])
}

/// Orientation at the centre pixel (interior: Sobel neighbours
/// all inside the ramp): the axis with no slope encodes ~128,
/// the growing axis deviates to the declared side.
fn assert_orientation(channel: &str, stem: &str, img: &RgbaImage) {
    let (w, h) = img.dimensions();
    let c = img.get_pixel(w / 2, h / 2).0;
    assert_eq!(c[3], 255, "{channel}/{stem} centre alpha");
    match stem {
        "ramp_x" => {
            assert!(
                c[0] < 128,
                "{channel}/ramp_x centre R {} must be < 128 (height grows +x, OpenGL)",
                c[0]
            );
            assert!(
                (127..=129).contains(&c[1]),
                "{channel}/ramp_x centre G {} must be ~128 (no y slope)",
                c[1]
            );
        }
        "ramp_y" => {
            assert!(
                (127..=129).contains(&c[0]),
                "{channel}/ramp_y centre R {} must be ~128 (no x slope)",
                c[0]
            );
            assert!(
                c[1] > 128,
                "{channel}/ramp_y centre G {} must be > 128 (height grows +y down, OpenGL)",
                c[1]
            );
        }
        other => panic!("unexpected stem {other}"),
    }
}

/// Independent posterior read: parse the `plan.json` a channel
/// wrote, validate it as its own stored effect, and return it.
fn read_back_plan(output_dir: &Path) -> TextureSetPlan {
    let path = output_dir.join("plan.json");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let plan: TextureSetPlan = serde_json::from_slice(&bytes).expect("plan.json parses");
    plan.validate().expect("stored plan validates");
    assert_eq!(
        plan.maps,
        vec![MapKind::Color, MapKind::Normal, MapKind::Emissive],
        "stored plan maps"
    );
    plan
}

/// Per-channel canonical comparison: plan fingerprint plus, for
/// every canonical frame, the normal sheet crop at the shared
/// rect (de-rotated) byte-equal to the oracle normal, with the
/// declared centre orientation.
fn assert_same_case(
    channel: &str,
    output_dir: &Path,
    expected_fingerprint: &str,
    oracles: &BTreeMap<String, RgbaImage>,
) {
    let plan = read_back_plan(output_dir);
    assert_eq!(
        plan.fingerprint, expected_fingerprint,
        "{channel} plan fingerprint"
    );
    assert_eq!(
        plan.plan.frames.iter().filter(|f| f.is_canonical()).count(),
        2
    );
    for frame in plan.plan.frames.iter().filter(|f| f.is_canonical()) {
        assert_eq!(
            (frame.trim_offset.x, frame.trim_offset.y),
            (0.0, 0.0),
            "{channel}/{} no-trim offset",
            frame.id
        );
        let sheet_path = output_dir
            .join("normal")
            .join(format!("atlas_{}.png", frame.atlas_index));
        let sheet = image::open(&sheet_path)
            .unwrap_or_else(|e| panic!("{channel} normal sheet {}: {e}", sheet_path.display()))
            .to_rgba8();
        let r = frame.atlas_rect;
        let cropped = image::imageops::crop_imm(&sheet, r.x, r.y, r.w, r.h).to_image();
        let unrotated = rotate_crop(&cropped, frame.rotation.inverse());
        let stem = frame.id.as_str();
        let oracle = oracles
            .get(stem)
            .unwrap_or_else(|| panic!("oracle for {stem}"));
        assert_eq!(
            unrotated.as_raw(),
            oracle.as_raw(),
            "{channel}/{stem} normal crop must equal the model oracle"
        );
        assert_orientation(channel, stem, &unrotated);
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
fn illuminator_cli_tail(input: &Path, output: &Path) -> Vec<String> {
    vec![
        "--color-dir".to_string(),
        input.display().to_string(),
        "--output-dir".to_string(),
        output.display().to_string(),
        "--name".to_string(),
        "illuminated-set".to_string(),
        "--max-width".to_string(),
        "128".to_string(),
        "--max-height".to_string(),
        "128".to_string(),
        "--padding".to_string(),
        "2".to_string(),
        "--no-trim".to_string(),
        "--normal-strength".to_string(),
        CASE_STRENGTH.to_string(),
        "--gradient".to_string(),
        "sobel".to_string(),
        "--convention".to_string(),
        "opengl".to_string(),
        "--height-source".to_string(),
        "luminance_times_alpha".to_string(),
    ]
}

fn assert_pack_envelope(channel: &str, envelope: &Value) {
    assert_eq!(envelope["ok"], json!(true), "{channel} envelope");
    assert_eq!(
        envelope["command"],
        json!("illuminator-pack-set"),
        "{channel}"
    );
    assert_eq!(envelope["frames"], json!(2), "{channel} frames");
    assert_eq!(
        envelope["maps"],
        json!(["color", "normal", "emissive"]),
        "{channel} maps"
    );
    assert_eq!(
        envelope["map_spaces"]["normal"],
        json!("linear-data"),
        "{channel} normal space"
    );
    assert_eq!(
        envelope["sheets"].as_array().expect("sheets").len(),
        1,
        "{channel} one sheet"
    );
}

// ── AC1 + AC2: Rust service, CLI and discovery ────────────────────

#[test]
fn rust_service_cli_and_model_agree_on_the_case() {
    let dir = TempDir::new("service-cli");
    let input = write_case_inputs(&dir.path().join("in"));
    let oracles = case_oracles(&input);
    for (stem, img) in &oracles {
        assert_orientation("model-oracle", stem, img);
    }

    // Rust service channel: one batch library request, then one
    // read of the written plan + normal sheets — no GUI anywhere.
    let service_out = dir.path().join("out-service");
    let outcome = pack_illuminated_set_directory(
        &input,
        None,
        &service_out,
        "illuminated-set",
        &case_pack_options(),
        &TextureSetLimits::default(),
        &[],
        false,
        &case_batch_options(),
    )
    .expect("Rust service batch pack succeeds");
    let expected_fingerprint = outcome.plan.fingerprint.clone();
    assert!(service_out.join("normal/atlas_0.png").is_file());
    assert!(service_out.join("color/atlas_0.png").is_file());
    assert!(service_out.join("emissive/atlas_0.png").is_file());
    assert_same_case(
        "rust-service",
        &service_out,
        &expected_fingerprint,
        &oracles,
    );

    // CLI channel: the real binary over the same inputs.
    let cli_out = dir.path().join("out-cli");
    let mut argv = vec!["illuminator-pack-set".to_string()];
    argv.extend(illuminator_cli_tail(&input, &cli_out));
    let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let envelope = cli_ok(&arg_refs);
    assert_pack_envelope("cli", &envelope);
    assert_same_case("cli", &cli_out, &expected_fingerprint, &oracles);

    // AC1 discovery: the passport names entry point, effect,
    // permission and surfaces; the real `capabilities` payload
    // carries the same contract.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "illuminator.pack_set")
        .expect("illuminator.pack_set passport exists");
    assert_eq!(passport.contract, "editor-scene-cli illuminator-pack-set");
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
            "illuminator.pack_set must declare surface {surface:?}"
        );
    }
    let discovery = cli_ok(&["capabilities"]);
    let entry = discovery["capabilities"]
        .as_array()
        .expect("capabilities array")
        .iter()
        .find(|c| c["id"] == json!("illuminator.pack_set"))
        .expect("illuminator.pack_set in discovered capabilities");
    assert_eq!(
        entry["contract"],
        json!("editor-scene-cli illuminator-pack-set")
    );
    assert_eq!(entry["effect"], json!("external-write"));
    let discovered_passport = discovery["passports"]
        .as_array()
        .expect("passports array")
        .iter()
        .find(|p| p["id"] == json!("illuminator.pack_set"))
        .expect("illuminator.pack_set in discovered passports");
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
                "clientInfo": { "name": "task801-illuminator", "version": "0.1.0" }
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
fn pack_args(input: &Path, output: &Path) -> Value {
    json!({
        "color_dir": input.display().to_string(),
        "output_dir": output.display().to_string(),
        "name": "illuminated-set",
        "max_width": 128,
        "max_height": 128,
        "padding": 2,
        "no_trim": true,
        "normal_strength": CASE_STRENGTH,
        "gradient": "sobel",
        "convention": "opengl",
        "height_source": "luminance_times_alpha",
    })
}

// ── AC2: SDK server and MCP channels ──────────────────────────────

#[test]
fn sdk_server_and_mcp_agree_then_mcp_readonly_denies() {
    let dir = TempDir::new("sdk-mcp");
    let input = write_case_inputs(&dir.path().join("in"));
    let oracles = case_oracles(&input);

    // Oracle fingerprint from the Rust service on its own
    // output (the reference every other channel must match).
    let service_out = dir.path().join("out-service");
    let outcome = pack_illuminated_set_directory(
        &input,
        None,
        &service_out,
        "illuminated-set",
        &case_pack_options(),
        &TextureSetLimits::default(),
        &[],
        false,
        &case_batch_options(),
    )
    .expect("Rust service batch pack succeeds");
    let expected_fingerprint = outcome.plan.fingerprint.clone();

    // SDK server channel: Rust server binary, shared args
    // dispatch, consumed by the Rust SdkClient.
    let sdk_out = dir.path().join("out-sdk");
    let mut sdk = SdkClient::spawn(dir.path());
    let mut argv = vec!["illuminator-pack-set".to_string()];
    argv.extend(illuminator_cli_tail(&input, &sdk_out));
    let envelope = sdk.args_ok(argv);
    assert_pack_envelope("sdk-server", &envelope);
    assert_same_case("sdk-server", &sdk_out, &expected_fingerprint, &oracles);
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
        discovered.iter().any(|n| n == "illuminator.pack_set"),
        "tools/list must announce illuminator.pack_set: {discovered:?}"
    );
    let result = mcp.call("illuminator.pack_set", pack_args(&input, &mcp_out));
    assert_pack_envelope("mcp", &result);
    assert_same_case("mcp", &mcp_out, &expected_fingerprint, &oracles);
    mcp.shutdown();

    // AC3 permission lane: a --read-only MCP server denies the
    // external-write batch before dispatch; nothing is written.
    let denied_out = dir.path().join("out-denied");
    std::fs::create_dir_all(&denied_out).unwrap();
    std::fs::write(denied_out.join("sentinel.txt"), b"keep-me").unwrap();
    let mut readonly = McpClient::spawn(&project, &["--read-only"]);
    readonly.handshake();
    let denied = readonly.call_error("illuminator.pack_set", pack_args(&input, &denied_out));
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
    let mut names: Vec<String> = std::fs::read_dir(output)
        .expect("output dir lists")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["sentinel.txt".to_string()], "no partial writes");
}

fn write_corrupt_inputs(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let mut ramp_x = RgbaImage::new(CASE_W, CASE_H);
    for y in 0..CASE_H {
        for x in 0..CASE_W {
            let g = (20 + x * 7).min(255) as u8;
            ramp_x.put_pixel(x, y, Rgba([g, g, g, 255]));
        }
    }
    ramp_x.save(dir.join("ramp_x.png")).expect("png writes");
    std::fs::write(dir.join("ramp_y.png"), b"not a png").unwrap();
    dir.to_path_buf()
}

#[test]
fn cli_rejections_write_nothing() {
    let dir = TempDir::new("reject-cli");

    // Corrupt PNG beside a good one.
    let bad_in = write_corrupt_inputs(&dir.path().join("bad-in"));
    let bad_out = dir.path().join("bad-out");
    std::fs::create_dir_all(&bad_out).unwrap();
    std::fs::write(bad_out.join("sentinel.txt"), b"keep-me").unwrap();
    let mut argv = vec!["illuminator-pack-set".to_string()];
    argv.extend(illuminator_cli_tail(&bad_in, &bad_out));
    let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let (code, envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(code, 5, "invalid input exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_output_untouched(&bad_out);

    // Bogus explicit parameter (`--gradient`): rejected at parse
    // time, before the batch creates anything.
    let good_in = write_case_inputs(&dir.path().join("good-in"));
    let bogus_out = dir.path().join("bogus-out");
    std::fs::create_dir_all(&bogus_out).unwrap();
    std::fs::write(bogus_out.join("sentinel.txt"), b"keep-me").unwrap();
    let (code, envelope) = cli_err_envelope(&[
        "illuminator-pack-set",
        "--color-dir",
        good_in.to_str().unwrap(),
        "--output-dir",
        bogus_out.to_str().unwrap(),
        "--gradient",
        "bogus",
    ]);
    assert_eq!(code, 5, "bogus gradient exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_output_untouched(&bogus_out);
}

#[test]
fn mcp_rejection_matches_cli_and_writes_nothing() {
    let dir = TempDir::new("reject-mcp");
    let bad_in = write_corrupt_inputs(&dir.path().join("bad-in"));
    let bad_out = dir.path().join("bad-out");
    std::fs::create_dir_all(&bad_out).unwrap();
    std::fs::write(bad_out.join("sentinel.txt"), b"keep-me").unwrap();

    // The CLI envelope for the same input (the equivalence the
    // MCP lane must match by construction).
    let mut argv = vec!["illuminator-pack-set".to_string()];
    argv.extend(illuminator_cli_tail(&bad_in, &dir.path().join("cli-out")));
    let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let (cli_code, cli_envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(cli_code, 5);
    assert_eq!(cli_envelope["error"]["code"], json!("invalid_input"));

    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mut mcp = McpClient::spawn(&project, &[]);
    mcp.handshake();
    let denied = mcp.call_error("illuminator.pack_set", pack_args(&bad_in, &bad_out));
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

// ── AC3: service-level invalid strength + stale revision ──────────

#[test]
fn stale_revision_and_invalid_strength_write_nothing() {
    let dir = TempDir::new("service-reject");
    let input = write_case_inputs(&dir.path().join("in"));

    // Negative strength: rejected before the output directory
    // is created (validation precedes any filesystem write).
    let out = dir.path().join("out-neg");
    let mut bad_batch = case_batch_options();
    bad_batch.normal.strength = -1.0;
    let err = pack_illuminated_set_directory(
        &input,
        None,
        &out,
        "illuminated-set",
        &case_pack_options(),
        &TextureSetLimits::default(),
        &[],
        false,
        &bad_batch,
    )
    .expect_err("negative strength must be rejected");
    assert!(
        err.to_string().contains("invalid strength")
            || format!("{err:?}").contains("InvalidStrength"),
        "negative strength error: {err:?}"
    );
    assert!(!out.exists(), "rejected batch creates no output directory");

    // Stale revision at the document service (the batch carries
    // no revision input; its generation service shares this
    // document model): typed conflict, zero mutation, then the
    // same command at the current revision applies exactly once.
    let mut doc = IlluminatorDocument::new(CASE_W, CASE_H, false).expect("doc builds");
    let stale = apply_illuminator_command(
        &mut doc,
        &IlluminatorCommand::SetTileMode {
            tile: true,
            expected_revision: Some(7),
        },
    );
    assert_eq!(
        stale,
        Err(IlluminatorError::RevisionConflict {
            expected: 7,
            actual: 0
        }),
        "stale revision must conflict typed"
    );
    assert_eq!(doc.revision, 0, "conflict moves no revision");
    assert!(!doc.height.tile, "conflict mutates nothing");
    apply_illuminator_command(
        &mut doc,
        &IlluminatorCommand::SetTileMode {
            tile: true,
            expected_revision: Some(0),
        },
    )
    .expect("current-revision command applies");
    assert_eq!(doc.revision, 1);
    assert!(doc.height.tile);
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
    let mut cmd = Command::new(sibling_binary("editor-code-mode"));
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
    // Oracle fingerprint from the Rust service.
    let dir = TempDir::new("codemode-plan");
    let input = write_case_inputs(&dir.path().join("in"));
    let oracles = case_oracles(&input);
    let service_out = dir.path().join("out-service");
    let outcome = pack_illuminated_set_directory(
        &input,
        None,
        &service_out,
        "illuminated-set",
        &case_pack_options(),
        &TextureSetLimits::default(),
        &[],
        false,
        &case_batch_options(),
    )
    .expect("Rust service batch pack succeeds");
    let expected_fingerprint = outcome.plan.fingerprint.clone();

    // Happy path: one data-plan step through the derived
    // external-write allowlist, same explicit parameters.
    let project = dir.path().join("project");
    let cm_out = project.join("out-codemode");
    let plan_value = json!({ "version": 1, "steps": [
        { "id": "pack", "tool": "illuminator.pack_set", "args": {
            "color_dir": input.display().to_string(),
            "output_dir": cm_out.display().to_string(),
            "name": "illuminated-set",
            "max_width": 128,
            "max_height": 128,
            "padding": 2,
            "no_trim": true,
            "normal_strength": CASE_STRENGTH,
            "gradient": "sobel",
            "convention": "opengl",
            "height_source": "luminance_times_alpha",
        } },
    ]});
    let plan = write_plan(dir.path(), "illuminator-plan.json", &plan_value);
    let run = run_data_plan(&project, &plan, &["--allow-external-write"]);
    assert_eq!(run.exit_code, 0, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "completed");
    assert_eq!(run.envelope["mcp_calls"], 1);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0]["ok"], json!(true), "{steps:?}");
    assert_pack_envelope("code-mode", &steps[0]["result"]);
    assert_same_case("code-mode", &cm_out, &expected_fingerprint, &oracles);

    // AC3 permission lane: without the tool in the allowlist
    // the step is denied at the bridge and nothing is written.
    let denied_out = project.join("out-denied");
    std::fs::create_dir_all(&denied_out).unwrap();
    std::fs::write(denied_out.join("sentinel.txt"), b"keep-me").unwrap();
    let denied_plan_value = json!({ "version": 1, "steps": [
        { "id": "pack", "tool": "illuminator.pack_set", "args": {
            "color_dir": input.display().to_string(),
            "output_dir": denied_out.display().to_string(),
            "no_trim": true,
        } },
    ]});
    let denied_plan = write_plan(dir.path(), "illuminator-plan-deny.json", &denied_plan_value);
    let run = run_data_plan(&project, &denied_plan, &["--allow-tool", "scene.get"]);
    assert_eq!(run.exit_code, 4, "envelope: {}", run.envelope);
    assert_eq!(run.envelope["outcome"], "program_error");
    assert_eq!(run.envelope["denied_calls"], 1);
    assert_eq!(run.envelope["mcp_calls"], 0);
    let steps = run.envelope["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1, "plan must stop at the denied step");
    assert_eq!(steps[0]["error"]["code"], "denied");
    assert_output_untouched(&denied_out);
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
    // Derived Code Mode surface contains illuminator.pack_set.
    let derived: Vec<String> = editor_protocol::derived_codemode_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        derived.iter().any(|n| n == "illuminator.pack_set"),
        "derived Code Mode surface must contain illuminator.pack_set: {derived:?}"
    );

    // Default fail-closed allowlist excludes it (external-write);
    // --allow-external-write restores it. JS program execution
    // stays NOT_RUN: provider_unavailable is asserted here,
    // never success.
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
        !allowlist.iter().any(|n| n == "illuminator.pack_set"),
        "default allowlist must exclude external-write illuminator.pack_set"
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
        allowlist.iter().any(|n| n == "illuminator.pack_set"),
        "--allow-external-write must restore illuminator.pack_set discovery"
    );

    // WebMCP host delivery: no WebMcp surface, no derived
    // browser tool, absence reads not-on-surface — the case is
    // delivered to the native host and the browser gains no
    // filesystem capability.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "illuminator.pack_set")
        .expect("illuminator.pack_set passport exists");
    assert!(
        !passport
            .surfaces
            .contains(&editor_protocol::CapabilitySurface::WebMcp),
        "illuminator.pack_set requires host files: no WebMcp surface"
    );
    let webmcp_tools: Vec<String> = editor_protocol::derived_webmcp_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        !webmcp_tools.iter().any(|n| n == "illuminator.pack_set"),
        "illuminator.pack_set must not derive a WebMCP tool"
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
        "no browser session effect may be claimed for illuminator.pack_set"
    );
}
