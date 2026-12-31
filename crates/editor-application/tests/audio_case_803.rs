//! TASK-803 — one sound-effect case (the seed-sensitive
//! `explosion` preset at a fixed seed) executed end to end
//! through every applicable channel on the same reproducible
//! request, with an independent posterior read of the stored
//! effect (the exported WAV parsed back through
//! `import_wav_pcm16_mono` + `wav_fingerprint`) per channel.
//!
//! The operation under test is the existing render dispatch
//! (`SoundRecipe::export` over the pure `render_audio` synth,
//! TASK-226; the `audio-render` scene-cli subcommand, TASK-776),
//! inventoried as `audio.render` by TASK-803 — no new domain
//! operation. One batch request (`preset + seed [+ --out]`)
//! renders the case; the compared effect is PCM plus sample
//! rate (AC1/AC2). The same case is compared across:
//!
//! - Rust service: direct `SoundRecipe::export` library call
//!   plus an independent pure-model recomputation
//!   (`render_audio` over the preset params with the seed) —
//!   PASS here.
//! - CLI (`editor-scene-cli` binary): envelope + read-back of
//!   the `--out` WAV — PASS here.
//! - SDK server (`editor-sdk-server`, Rust consumer over the
//!   persistent NDJSON transport, shared args dispatch): PASS
//!   here.
//! - MCP (`editor-mcp-server` stdio generic op
//!   `audio.render`): PASS here; a `--read-only` server
//!   denies the same call with `permission_denied` (AC3).
//! - Code Mode (`editor-code-mode`): a data-plan step through
//!   the derived `--allow-external-write` surface executes the
//!   case and reads back equal to the oracle, and an allowlist
//!   without the tool denies it with zero writes (AC3,
//!   TASK-798/801 pattern); discovery fail-closed envelopes
//!   are contrasted here too. JS *program* execution inside
//!   the OpenSandbox provider is NOT_RUN in this committed
//!   file (env stripped; the `#[ignore]`d provider tests in
//!   `tests/code_mode.rs` own that lane) and
//!   `provider_unavailable` is asserted, never counted
//!   success. A manual provider smoke on this revision
//!   (local OpenSandbox at 127.0.0.1:18089,
//!   `mcp.call('audio.render', …)` with a project-relative
//!   `out`, 2026-12-31) completed with `mcp_calls=1` and a
//!   byte-identical WAV vs the CLI channel (fingerprint
//!   `c17ba00e315038f5`, sha256 `47faeb40…`); recorded in
//!   the TASK-803 backlog evidence, not credited by this
//!   file.
//! - WebMCP: host delivery. The render exports a WAV file to
//!   the host `--out` path, so the passport declares no
//!   `WebMcp` surface and the derived WebMCP tool list
//!   excludes `audio.render` (asserted here): the browser
//!   gains no filesystem capability and the native host
//!   channels execute the case. Real-browser CDP execution
//!   is NOT_RUN in this environment; nothing browser-side
//!   is credited here.
//! - Listening: NOT_RUN audible. Synthesis to WAV is not
//!   physical playback (`LISTENING_STATUS`); the studio
//!   preview with no host-reported output device is the
//!   typed `DeviceAbsent` limit with
//!   `listening_verified == false` (asserted here) — never
//!   counted as heard.
//!
//! AC3 negative lanes: an unknown preset and an envelope
//! that exceeds the duration are rejected with equivalent
//! `invalid_input` envelopes (CLI exit 5, MCP error code
//! equal) and write nothing (sentinel byte-identical, no
//! WAV left); the Rust service rejects an unknown preset
//! and a missing seed with typed errors before any file
//! exists; the recipe publication gate that shares the
//! `gen.audio.synth` generation service rejects a stale
//! `expected_revision` with a typed conflict, zero executor
//! calls and no mutation, then the same regeneration at the
//! current revision publishes the case WAV exactly once
//! (the `audio-render` dispatch itself is a pure function
//! of preset + seed and carries no revision input, so the
//! revision lane lives at that shared publication service).

use std::io::{BufRead, BufReader, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_application::extension::generator::audio_synth::render_audio_sound;
use editor_model::AssetId;
use editor_model::audio_synth::{
    AudioOutputStatus, AudioPreset, AudioSynthError, DEVICE_ABSENT_LIMIT, GeneratedSound,
    PcmSummary, PreviewState, PreviewStatus, SoundRecipe, SoundStudioSession,
    import_wav_pcm16_mono, render_audio, wav_fingerprint,
};
use editor_model::recipes::{
    DerivativeBinding, DerivativeId, RecipeContext, RecipeDefinition, RecipeError, RecipeExecutor,
    RecipeId, RecipeRegistry,
};
use editor_model::time::Timestamp;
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
            "bevy2d-audio803-{tag}-{}-{n}-{nanos}",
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

const CASE_PRESET: &str = "explosion";
const CASE_SEED: u64 = 803;
const CASE_SAMPLE_RATE_HZ: u32 = 22_050;

/// Independent pure-model oracle: preset params with the case
/// seed through `render_audio` (the model pipeline itself,
/// not the recipe/CLI overlays).
fn oracle_sound() -> GeneratedSound {
    let mut params = AudioPreset::Explosion.params();
    params.seed = Some(CASE_SEED);
    render_audio(&params).expect("oracle render succeeds")
}

/// The Rust-service reference export every channel must match
/// (recipe export plus an independent PCM read-back of its
/// own bytes: channels / rate / samples / fingerprint).
fn service_reference() -> (Vec<u8>, PcmSummary, Vec<i16>) {
    let export = SoundRecipe::from_preset(CASE_PRESET, CASE_SEED)
        .expect("case recipe builds")
        .export()
        .expect("service export succeeds");
    let imported = import_wav_pcm16_mono(&export.wav_bytes).expect("export imports");
    (export.wav_bytes, export.summary, imported.samples)
}

/// Per-channel canonical comparison: read the WAV file the
/// channel wrote back from disk, parse it independently, and
/// require byte equality plus PCM + sample-rate equality
/// against the oracle.
fn assert_same_case(channel: &str, wav_path: &Path, oracle: &GeneratedSound) {
    let bytes = std::fs::read(wav_path)
        .unwrap_or_else(|e| panic!("{channel} read {}: {e}", wav_path.display()));
    assert_eq!(bytes, oracle.wav_bytes, "{channel} WAV bytes == oracle");
    assert_eq!(&bytes[0..4], b"RIFF", "{channel} WAV magic");
    let imported = import_wav_pcm16_mono(&bytes).expect("channel WAV imports");
    assert_eq!(
        imported.sample_rate_hz, CASE_SAMPLE_RATE_HZ,
        "{channel} sample rate"
    );
    assert_eq!(imported.channels(), 1, "{channel} mono");
    assert_eq!(
        imported.samples, oracle.samples,
        "{channel} PCM samples == oracle PCM"
    );
    let summary = wav_fingerprint(&bytes).expect("channel WAV fingerprints");
    assert_eq!(summary.channels, 1, "{channel} channels");
    assert_eq!(
        summary.sample_rate_hz, CASE_SAMPLE_RATE_HZ,
        "{channel} fingerprint sample rate"
    );
    assert_eq!(
        summary.sample_count,
        oracle.samples.len() as u64,
        "{channel} sample count"
    );
    assert_eq!(
        summary.fingerprint,
        wav_fingerprint(&oracle.wav_bytes)
            .expect("oracle fingerprints")
            .fingerprint,
        "{channel} fingerprint == oracle fingerprint"
    );
}

fn assert_render_envelope(channel: &str, envelope: &Value, expected_out: &Path) {
    assert_eq!(
        envelope["ok"],
        json!(true),
        "{channel} envelope: {envelope}"
    );
    assert_eq!(
        envelope["command"],
        json!("audio-render"),
        "{channel} command"
    );
    assert_eq!(envelope["channels"], json!(1), "{channel} channels");
    assert_eq!(
        envelope["sample_rate_hz"],
        json!(CASE_SAMPLE_RATE_HZ),
        "{channel} sample rate"
    );
    assert_eq!(
        envelope["wav_path"],
        json!(expected_out.display().to_string()),
        "{channel} wav_path"
    );
    assert!(
        envelope["fingerprint"]
            .as_str()
            .is_some_and(|f| !f.is_empty()),
        "{channel} fingerprint present: {envelope}"
    );
    assert!(
        envelope["samples"].as_u64().is_some_and(|n| n > 0),
        "{channel} samples positive: {envelope}"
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

/// Shared-dispatch argv tail (everything after the
/// subcommand), identical for the CLI binary and the SDK
/// server channel.
fn audio_cli_tail(out: &Path) -> Vec<String> {
    vec![
        "--preset".to_string(),
        CASE_PRESET.to_string(),
        "--seed".to_string(),
        CASE_SEED.to_string(),
        "--out".to_string(),
        out.display().to_string(),
    ]
}

// ── AC1 + AC2: Rust service, CLI and discovery ────────────────────

#[test]
fn rust_service_cli_and_model_agree_on_the_case() {
    let dir = TempDir::new("service-cli");
    let oracle = oracle_sound();
    let (service_bytes, service_summary, service_pcm) = service_reference();
    // The recipe service and the raw model pipeline agree on
    // the case (same preset params, seed filled).
    assert_eq!(service_bytes, oracle.wav_bytes, "service WAV == model WAV");
    assert_eq!(service_pcm, oracle.samples, "service PCM == model PCM");
    assert_eq!(service_summary.sample_rate_hz, CASE_SAMPLE_RATE_HZ);
    assert_eq!(service_summary.channels, 1);

    // The seed drives the noise PCM: a different seed renders
    // different samples (the case is seed-sensitive, so the
    // cross-channel equality above pins the seed, not luck).
    let other_seed = SoundRecipe::from_preset(CASE_PRESET, CASE_SEED + 1)
        .expect("other recipe builds")
        .export()
        .expect("other export succeeds");
    assert_ne!(
        other_seed.wav_bytes, service_bytes,
        "explosion PCM must follow the seed"
    );

    // Rust service channel: one recipe export written to the
    // host path, then one independent read-back — no GUI.
    let service_out = dir.path().join("case-service.wav");
    std::fs::write(&service_out, &service_bytes).expect("service WAV writes");
    assert_same_case("rust-service", &service_out, &oracle);

    // CLI channel: the real binary over the same request.
    let cli_out = dir.path().join("case-cli.wav");
    let mut argv = vec!["audio-render".to_string()];
    argv.extend(audio_cli_tail(&cli_out));
    let arg_refs: Vec<&str> = argv.iter().map(String::as_str).collect();
    let envelope = cli_ok(&arg_refs);
    assert_render_envelope("cli", &envelope, &cli_out);
    assert_eq!(
        envelope["fingerprint"],
        json!(service_summary.fingerprint),
        "cli fingerprint == service fingerprint"
    );
    assert_eq!(
        envelope["samples"],
        json!(service_summary.sample_count),
        "cli samples == service samples"
    );
    assert_same_case("cli", &cli_out, &oracle);

    // AC1 discovery: the passport names entry point, effect,
    // permission and surfaces; the real `capabilities` payload
    // carries the same contract.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "audio.render")
        .expect("audio.render passport exists");
    assert_eq!(passport.contract, "editor-scene-cli audio-render");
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
            "audio.render must declare surface {surface:?}"
        );
    }
    let discovery = cli_ok(&["capabilities"]);
    let entry = discovery["capabilities"]
        .as_array()
        .expect("capabilities array")
        .iter()
        .find(|c| c["id"] == json!("audio.render"))
        .expect("audio.render in discovered capabilities");
    assert_eq!(entry["contract"], json!("editor-scene-cli audio-render"));
    assert_eq!(entry["effect"], json!("external-write"));
    let discovered_passport = discovery["passports"]
        .as_array()
        .expect("passports array")
        .iter()
        .find(|p| p["id"] == json!("audio.render"))
        .expect("audio.render in discovered passports");
    assert_eq!(
        discovered_passport["required_permission"],
        json!("project.external-write")
    );
}

#[test]
fn listening_lane_is_typed_not_run_without_a_device() {
    // Synthesis is not hearing: with no host-reported output
    // device the studio preview is the typed DeviceAbsent
    // limit, preview stays stopped, and listening is never
    // verified. (Physical playback is NOT_RUN in this
    // environment — no output device is claimed here.)
    let recipe = SoundRecipe::from_preset(CASE_PRESET, CASE_SEED).expect("recipe builds");
    let mut session = SoundStudioSession::new(recipe);
    assert_eq!(session.output(), AudioOutputStatus::DeviceAbsent);
    let outcome = session.play().expect("preview request renders");
    assert_eq!(outcome.status, PreviewStatus::DeviceAbsent);
    assert_eq!(outcome.limit.as_deref(), Some(DEVICE_ABSENT_LIMIT));
    assert!(!outcome.listening_verified, "synthesis is not listening");
    assert_eq!(session.preview(), &PreviewState::Stopped);
    // The rendered report still describes the case PCM: the
    // render happened, only the listening claim is refused.
    let report = outcome.report.expect("render report present");
    assert_eq!(report.sample_rate_hz, CASE_SAMPLE_RATE_HZ);
    assert_eq!(report.channels, 1);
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
                "clientInfo": { "name": "task803-audio", "version": "0.1.0" }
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
fn render_args(out: &Path) -> Value {
    json!({
        "preset": CASE_PRESET,
        "seed": CASE_SEED,
        "out": out.display().to_string(),
    })
}

// ── AC2: SDK server and MCP channels ──────────────────────────────

#[test]
fn sdk_server_and_mcp_agree_then_mcp_readonly_denies() {
    let dir = TempDir::new("sdk-mcp");
    let oracle = oracle_sound();
    let (_service_bytes, service_summary, _service_pcm) = service_reference();

    // SDK server channel: Rust server binary, shared args
    // dispatch, consumed by the Rust SdkClient.
    let sdk_out = dir.path().join("case-sdk.wav");
    let mut sdk = SdkClient::spawn(dir.path());
    let mut argv = vec!["audio-render".to_string()];
    argv.extend(audio_cli_tail(&sdk_out));
    let envelope = sdk.args_ok(argv);
    assert_render_envelope("sdk-server", &envelope, &sdk_out);
    assert_eq!(
        envelope["fingerprint"],
        json!(service_summary.fingerprint),
        "sdk fingerprint == service fingerprint"
    );
    assert_same_case("sdk-server", &sdk_out, &oracle);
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
    let mcp_out = dir.path().join("case-mcp.wav");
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
        discovered.iter().any(|n| n == "audio.render"),
        "tools/list must announce audio.render: {discovered:?}"
    );
    let result = mcp.call("audio.render", render_args(&mcp_out));
    assert_render_envelope("mcp", &result, &mcp_out);
    assert_eq!(
        result["fingerprint"],
        json!(service_summary.fingerprint),
        "mcp fingerprint == service fingerprint"
    );
    assert_same_case("mcp", &mcp_out, &oracle);
    mcp.shutdown();

    // AC3 permission lane: a --read-only MCP server denies the
    // external-write render before dispatch; nothing is
    // written (the pre-seeded sentinel at --out survives).
    let denied_out = dir.path().join("case-denied.wav");
    std::fs::write(&denied_out, b"keep-me").unwrap();
    let mut readonly = McpClient::spawn(&project, &["--read-only"]);
    readonly.handshake();
    let denied = readonly.call_error("audio.render", render_args(&denied_out));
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
}

#[test]
fn cli_rejections_write_nothing() {
    let dir = TempDir::new("reject-cli");

    // Unknown preset: rejected at recipe construction, before
    // any WAV is written.
    let bogus_out = dir.path().join("bogus.wav");
    seed_sentinel(&bogus_out);
    let (code, envelope) = cli_err_envelope(&[
        "audio-render",
        "--preset",
        "bogus",
        "--seed",
        "803",
        "--out",
        bogus_out.to_str().unwrap(),
    ]);
    assert_eq!(code, 5, "unknown preset exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_sentinel_untouched(&bogus_out);

    // Envelope overflow: attack alone exceeds the preset
    // duration — rejected by model validation, nothing
    // written.
    let env_out = dir.path().join("envelope.wav");
    seed_sentinel(&env_out);
    let (code, envelope) = cli_err_envelope(&[
        "audio-render",
        "--preset",
        CASE_PRESET,
        "--seed",
        "803",
        "--attack-ms",
        "900",
        "--out",
        env_out.to_str().unwrap(),
    ]);
    assert_eq!(code, 5, "invalid envelope exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert!(
        envelope["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("invalid audio envelope"),
        "envelope rejection names the model rule: {envelope}"
    );
    assert_sentinel_untouched(&env_out);
}

#[test]
fn mcp_rejection_matches_cli_and_writes_nothing() {
    let dir = TempDir::new("reject-mcp");
    let cli_out = dir.path().join("cli-bogus.wav");
    seed_sentinel(&cli_out);

    // The CLI envelope for the same input (the equivalence the
    // MCP lane must match by construction).
    let (cli_code, cli_envelope) = cli_err_envelope(&[
        "audio-render",
        "--preset",
        "bogus",
        "--seed",
        "803",
        "--out",
        cli_out.to_str().unwrap(),
    ]);
    assert_eq!(cli_code, 5);
    assert_eq!(cli_envelope["error"]["code"], json!("invalid_input"));
    assert_sentinel_untouched(&cli_out);

    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mcp_out = dir.path().join("mcp-bogus.wav");
    seed_sentinel(&mcp_out);
    let mut mcp = McpClient::spawn(&project, &[]);
    mcp.handshake();
    let denied = mcp.call_error(
        "audio.render",
        json!({
            "preset": "bogus",
            "seed": CASE_SEED,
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

// ── AC3: service-level invalid input + stale revision ─────────────

/// Counting executor for the publication gate: returns the
/// case WAV rendered through the shipped generator pipeline
/// (`render_audio_sound`, the same bytes the registry
/// `gen.audio.synth` candidate carries) and records every
/// call, so a stale revision can be proven to never reach it.
struct CaseExecutor {
    calls: Arc<AtomicU64>,
}

impl RecipeExecutor for CaseExecutor {
    fn generate(&self, _ctx: &RecipeContext) -> Result<Vec<u8>, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let sound = render_audio_sound(CASE_SEED, &json!({ "preset": CASE_PRESET }))
            .map_err(|e| e.to_string())?;
        Ok(sound.wav_bytes)
    }
}

#[test]
fn service_rejections_and_stale_revision_write_nothing() {
    let dir = TempDir::new("service-reject");
    let oracle = oracle_sound();

    // Unknown preset at the Rust service: typed error, and
    // no export file appears at the would-be output path.
    let bogus_out = dir.path().join("service-bogus.wav");
    let err =
        SoundRecipe::from_preset("bogus", CASE_SEED).expect_err("unknown preset must be rejected");
    assert_eq!(err, AudioSynthError::UnknownPreset("bogus".to_string()));
    assert!(!bogus_out.exists(), "rejected recipe writes nothing");

    // Missing seed at the model pipeline: typed error (the
    // C09 mandatory-seed contract never falls back).
    let mut seedless = AudioPreset::Explosion.params();
    seedless.seed = None;
    assert_eq!(render_audio(&seedless), Err(AudioSynthError::MissingSeed));

    // Stale revision at the recipe publication gate (the
    // audio-render dispatch is pure preset+seed and carries
    // no revision input; its generation service shares this
    // registry): typed conflict, executor never called, no
    // mutation, then the same regeneration at the current
    // revision publishes the case WAV exactly once.
    let mut recipes = RecipeRegistry::new();
    let recipe_id = RecipeId::new("gen.audio.synth");
    recipes
        .register_recipe(
            RecipeDefinition::new(recipe_id.clone(), "generator.native.audio_synth", 1)
                .with_params(Value::Null),
        )
        .expect("recipe registers");
    let asset_id = AssetId::new("case803-synth-input");
    recipes.set_source(asset_id.clone(), b"preset=explosion;seed=803".to_vec());
    let derivative_id = DerivativeId::new("sfx-explosion-803");
    recipes
        .register_derivative(DerivativeBinding {
            id: derivative_id.clone(),
            recipe_id: recipe_id.clone(),
            input_asset_ids: vec![asset_id],
            params: json!({ "preset": CASE_PRESET, "seed": CASE_SEED }),
        })
        .expect("derivative registers");
    assert_eq!(recipes.revision(), 0);

    let calls = Arc::new(AtomicU64::new(0));
    let executor = CaseExecutor {
        calls: Arc::clone(&calls),
    };
    let stale = recipes.regenerate(&derivative_id, &executor, Some(7), Timestamp(1));
    assert_eq!(
        stale,
        Err(RecipeError::RevisionConflict {
            expected: 7,
            actual: 0
        }),
        "stale revision must conflict typed"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0, "executor untouched");
    assert_eq!(recipes.revision(), 0, "conflict moves no revision");
    let record = recipes
        .derivative(&derivative_id)
        .expect("derivative read back");
    assert!(record.published.is_none(), "conflict publishes nothing");

    let outcome = recipes
        .regenerate(&derivative_id, &executor, Some(0), Timestamp(2))
        .expect("current-revision regeneration publishes");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "executor runs exactly once"
    );
    assert_eq!(recipes.revision(), 1);
    assert_eq!(outcome.revision, 1);
    // Independent posterior read of the published effect:
    // effective content is the case WAV, PCM + rate equal.
    let effective = recipes
        .effective(&derivative_id)
        .expect("published derivative reads back");
    assert_eq!(
        effective.content,
        oracle.wav_bytes.as_slice(),
        "published WAV == oracle WAV"
    );
    let published_path = dir.path().join("published.wav");
    std::fs::write(&published_path, effective.content).expect("published WAV writes");
    assert_same_case("recipe-publication", &published_path, &oracle);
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
    let oracle = oracle_sound();
    let (_service_bytes, service_summary, _service_pcm) = service_reference();

    // Happy path: one data-plan step through the derived
    // external-write allowlist, same explicit parameters.
    // `out` is project-relative (bridge confinement); the
    // posterior read resolves it inside the project dir.
    let project = dir.path().join("project");
    let cm_out = project.join("case-codemode.wav");
    let plan_value = json!({ "version": 1, "steps": [
        { "id": "render", "tool": "audio.render", "args": {
            "preset": CASE_PRESET,
            "seed": CASE_SEED,
            "out": "case-codemode.wav",
        } },
    ]});
    let plan = write_plan(dir.path(), "audio-plan.json", &plan_value);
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
        json!("audio-render"),
        "code-mode command"
    );
    assert_eq!(
        steps[0]["result"]["sample_rate_hz"],
        json!(CASE_SAMPLE_RATE_HZ),
        "code-mode sample rate"
    );
    assert_eq!(
        steps[0]["result"]["wav_path"],
        json!("case-codemode.wav"),
        "code-mode wav_path stays project-relative"
    );
    assert_eq!(
        steps[0]["result"]["fingerprint"],
        json!(service_summary.fingerprint),
        "code-mode fingerprint == service fingerprint"
    );
    assert_same_case("code-mode", &cm_out, &oracle);

    // AC3 permission lane: without the tool in the allowlist
    // the step is denied at the bridge and nothing is
    // written.
    let denied_out = project.join("case-denied.wav");
    seed_sentinel(&denied_out);
    let denied_plan_value = json!({ "version": 1, "steps": [
        { "id": "render", "tool": "audio.render", "args": {
            "preset": CASE_PRESET,
            "seed": CASE_SEED,
            "out": "case-denied.wav",
        } },
    ]});
    let denied_plan = write_plan(dir.path(), "audio-plan-deny.json", &denied_plan_value);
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
    // Derived Code Mode surface contains audio.render.
    let derived: Vec<String> = editor_protocol::derived_codemode_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        derived.iter().any(|n| n == "audio.render"),
        "derived Code Mode surface must contain audio.render: {derived:?}"
    );
    let derived_mcp: Vec<String> = editor_protocol::derived_mcp_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        derived_mcp.iter().any(|n| n == "audio.render"),
        "derived MCP surface must contain audio.render: {derived_mcp:?}"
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
        !allowlist.iter().any(|n| n == "audio.render"),
        "default allowlist must exclude external-write audio.render"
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
        allowlist.iter().any(|n| n == "audio.render"),
        "--allow-external-write must restore audio.render discovery"
    );

    // WebMCP host delivery: no WebMcp surface, no derived
    // browser tool, absence reads not-on-surface — the case
    // is delivered to the native host and the browser gains
    // no filesystem capability.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "audio.render")
        .expect("audio.render passport exists");
    assert!(
        !passport
            .surfaces
            .contains(&editor_protocol::CapabilitySurface::WebMcp),
        "audio.render requires a host file path: no WebMcp surface"
    );
    let webmcp_tools: Vec<String> = editor_protocol::derived_webmcp_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        !webmcp_tools.iter().any(|n| n == "audio.render"),
        "audio.render must not derive a WebMCP tool"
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
        "no browser session effect may be claimed for audio.render"
    );
}
