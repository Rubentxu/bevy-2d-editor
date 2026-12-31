//! TASK-802 — one bilingual localization case (two entries, en+es,
//! with `{player}`/`{amount}` variables) executed end to end
//! through every applicable channel on the same reproducible
//! inputs, with an independent posterior read of the stored
//! effect (the written catalog file) per channel.
//!
//! The operation under test is the existing
//! `LocalizationService::import_batch_idempotent` batch operation
//! (TASK-227) driven headlessly by the `localization-apply-batch`
//! verb (TASK-802), inventoried as `localization.apply_batch` — no
//! new domain operation. One batch request applies the whole
//! bilingual batch under the seed catalog revision; one posterior
//! read (parse the stored catalog, resolve the probe keys) queries
//! back texts, variables and fallback (AC1). The same case is
//! compared across:
//!
//! - Rust service: direct `LocalizationService` library call —
//!   PASS here.
//! - CLI (`editor-scene-cli` binary): envelope + catalog
//!   read-back — PASS here.
//! - SDK server (`editor-sdk-server`, Rust consumer over the
//!   persistent NDJSON transport, shared args dispatch): PASS
//!   here.
//! - MCP (`editor-mcp-server` stdio generic op
//!   `localization.apply_batch`): PASS here; a `--read-only`
//!   server denies the same call with `permission_denied` (AC3).
//! - Code Mode (`editor-code-mode`): the `--plan` data lane
//!   executes the case for real through the bridge (allowlist
//!   denial without `--allow-tool`, apply with it) — PASS here.
//!   The isolated `--program` lane stays fail-closed without a
//!   provider (asserted `provider_unavailable`, never counted as
//!   success); the provider-backed lane is owned by the
//!   `#[ignore]`d provider tests and a real-provider smoke
//!   recorded on the task ficha.
//! - WebMCP: host delivery. The batch requires host files, so
//!   the passport declares no `WebMcp` surface and the derived
//!   WebMCP tool list excludes `localization.apply_batch`
//!   (asserted here): the browser gains no filesystem capability
//!   and the native host channels above execute the case.
//!   Real-browser CDP execution is NOT_RUN in this environment
//!   (no Chromium); nothing browser-side is credited by this
//!   file. DSL dispatch likewise does not exist (NOT_RUN).
//!
//! AC3 negative lanes (CLI + MCP): malformed batch JSON, a
//! wrong-scope batch and a stale expected revision are rejected
//! with equivalent codes (`invalid_input` / `scope_mismatch` /
//! `revision_conflict`) and write nothing (the seed catalog file
//! stays byte-identical; a separate `--out` path is never
//! created; both read back independently).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[path = "support/mod.rs"]
mod support;

use editor_application::LocalizationService;
use editor_model::localization::{
    LocaleTag, LocalizationCatalog, LocalizationEntry, LocalizationFormat, Message, Scope,
};
use serde_json::{Value, json};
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
            "bevy2d-localization802-{tag}-{}-{n}-{nanos}",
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

fn tag(s: &str) -> LocaleTag {
    LocaleTag::parse(s).expect("test locale")
}

fn params(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

// ── The reproducible case ─────────────────────────────────────────

/// Empty game-scope seed catalog (revision 0, default `en`).
fn seed_catalog_text() -> String {
    LocalizationCatalog::new(Scope::Game, tag("en"))
        .to_json()
        .expect("seed catalog serializes")
}

fn entry(key: &str, usage: &str, translations: Vec<(&str, &str)>) -> LocalizationEntry {
    let mut e = LocalizationEntry::new(key);
    e.context.usage = usage.to_string();
    for (locale, text) in translations {
        e.translations
            .insert(tag(locale), Message::Simple(text.to_string()));
    }
    e
}

/// The bilingual batch: two entries, both locales, variables in
/// both — one full-catalog JSON request carries the whole case.
fn batch_catalog_text() -> String {
    let mut catalog = LocalizationCatalog::new(Scope::Game, tag("en"));
    for e in [
        entry(
            "hud.welcome",
            "HUD welcome screen: greeting banner",
            vec![("en", "Welcome, {player}!"), ("es", "¡Hola, {player}!")],
        ),
        entry(
            "quest.reward",
            "Quest complete screen: reward banner",
            vec![
                ("en", "You earned {amount} coins, {player}"),
                ("es", "Ganaste {amount} monedas, {player}"),
            ],
        ),
    ] {
        catalog.entries.insert(e.key.clone(), e);
    }
    catalog.to_json().expect("batch catalog serializes")
}

fn write_seed(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, seed_catalog_text()).unwrap();
    path
}

fn write_batch(dir: &Path) -> PathBuf {
    let path = dir.join("batch.json");
    std::fs::write(&path, batch_catalog_text()).unwrap();
    path
}

/// Canonical comparison view of one channel's outcome: revision,
/// per-key/per-locale raw texts, and the resolved probes (exact,
/// base-language and default-locale fallback) with provenance.
#[derive(Debug, PartialEq)]
struct Canon {
    revision: u64,
    texts: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    probes: Vec<(String, String, String, String, Option<String>)>,
}

type ProbeSpec = (&'static str, &'static str, Vec<(&'static str, &'static str)>);

fn probe_specs() -> Vec<ProbeSpec> {
    vec![
        ("hud.welcome", "es", vec![("player", "Ana")]),
        ("hud.welcome", "en-US", vec![("player", "Ana")]),
        (
            "quest.reward",
            "fr",
            vec![("amount", "50"), ("player", "Ana")],
        ),
        (
            "quest.reward",
            "es-MX",
            vec![("amount", "50"), ("player", "Ana")],
        ),
    ]
}

fn canon_of_catalog(catalog: &LocalizationCatalog) -> Canon {
    let mut texts: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    for (key, entry) in &catalog.entries {
        let mut per_locale = BTreeMap::new();
        for (locale, message) in &entry.translations {
            per_locale.insert(
                locale.to_string(),
                message.texts().iter().map(|t| t.to_string()).collect(),
            );
        }
        texts.insert(key.clone(), per_locale);
    }
    let probes = probe_specs()
        .iter()
        .map(|(key, locale, pairs)| {
            let resolved = catalog
                .resolve(catalog.scope, key, &tag(locale), None, &params(pairs))
                .unwrap_or_else(|e| panic!("probe {key}@{locale} resolves: {e}"));
            (
                key.to_string(),
                locale.to_string(),
                resolved.text,
                format!("{:?}", resolved.source),
                resolved.locale.map(|l| l.to_string()),
            )
        })
        .collect();
    Canon {
        revision: catalog.revision,
        texts,
        probes,
    }
}

/// The expected outcome, spelled out literally (the oracle every
/// channel must match): revision 1 after one batch, both locales
/// per key, exact/base/default fallback probes resolved.
fn expected_canon() -> Canon {
    let texts: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::from([
        (
            "hud.welcome".to_string(),
            BTreeMap::from([
                ("en".to_string(), vec!["Welcome, {player}!".to_string()]),
                ("es".to_string(), vec!["¡Hola, {player}!".to_string()]),
            ]),
        ),
        (
            "quest.reward".to_string(),
            BTreeMap::from([
                (
                    "en".to_string(),
                    vec!["You earned {amount} coins, {player}".to_string()],
                ),
                (
                    "es".to_string(),
                    vec!["Ganaste {amount} monedas, {player}".to_string()],
                ),
            ]),
        ),
    ]);
    Canon {
        revision: 1,
        texts,
        probes: vec![
            (
                "hud.welcome".into(),
                "es".into(),
                "¡Hola, Ana!".into(),
                "Exact".into(),
                Some("es".into()),
            ),
            (
                "hud.welcome".into(),
                "en-US".into(),
                "Welcome, Ana!".into(),
                "BaseLanguage".into(),
                Some("en".into()),
            ),
            (
                "quest.reward".into(),
                "fr".into(),
                "You earned 50 coins, Ana".into(),
                "DefaultLocale".into(),
                Some("en".into()),
            ),
            (
                "quest.reward".into(),
                "es-MX".into(),
                "Ganaste 50 monedas, Ana".into(),
                "BaseLanguage".into(),
                Some("es".into()),
            ),
        ],
    }
}

/// Independent posterior read: re-parse the catalog file a channel
/// wrote and rebuild the canonical view from the stored bytes.
fn read_back_canon(catalog_path: &Path) -> Canon {
    let bytes = std::fs::read(catalog_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", catalog_path.display()));
    let text = String::from_utf8(bytes).expect("catalog file is UTF-8");
    let catalog = LocalizationCatalog::from_json(&text).expect("stored catalog parses");
    catalog.validate().expect("stored catalog validates");
    canon_of_catalog(&catalog)
}

fn assert_same_case(channel: &str, got: &Canon, expected: &Canon) {
    assert_eq!(got.revision, expected.revision, "{channel} revision");
    assert_eq!(got.texts, expected.texts, "{channel} key/locale texts");
    assert_eq!(
        got.probes, expected.probes,
        "{channel} resolved probes (variables + fallback)"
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

fn apply_cli_args(catalog: &Path, batch: &Path, expected_revision: u64) -> Vec<String> {
    vec![
        "localization-apply-batch".to_string(),
        "--catalog".to_string(),
        catalog.display().to_string(),
        "--batch".to_string(),
        batch.display().to_string(),
        "--expected-revision".to_string(),
        expected_revision.to_string(),
    ]
}

fn assert_apply_envelope(envelope: &Value) {
    assert_eq!(envelope["ok"], json!(true));
    assert_eq!(envelope["command"], json!("localization-apply-batch"));
    assert_eq!(envelope["touched"], json!(2));
    assert_eq!(envelope["changed"], json!(true));
    assert_eq!(envelope["revision"], json!(1));
    assert_eq!(envelope["entries"], json!(2));
    assert_eq!(envelope["keys"], json!(["hud.welcome", "quest.reward"]));
    assert_eq!(
        envelope["placeholder_issues"],
        json!([]),
        "both locales carry the same variables: {envelope}"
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
                "clientInfo": { "name": "task802-localization", "version": "0.1.0" }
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
fn rust_service_cli_and_discovery_agree_on_the_case() {
    let dir = TempDir::new("service-cli");
    let expected = expected_canon();

    // Rust service channel: one batch request on the public
    // service, then one read of the resulting catalog — no GUI
    // anywhere in the path.
    let mut service = LocalizationService::new(
        LocalizationCatalog::from_json(&seed_catalog_text()).expect("seed parses"),
    );
    let outcome = service
        .import_batch_idempotent(&batch_catalog_text(), LocalizationFormat::Json, 0)
        .expect("Rust service batch applies");
    assert_eq!(outcome.touched, 2);
    assert!(outcome.changed);
    assert_eq!(outcome.revision, 1);
    let report = service
        .placeholder_report(&tag("en"))
        .expect("placeholder report");
    assert!(
        report.is_clean(),
        "no placeholder gaps: {:?}",
        report.issues
    );
    assert_same_case(
        "rust-service",
        &canon_of_catalog(service.catalog()),
        &expected,
    );

    // CLI channel: the real binary over the same inputs (in-place
    // catalog update).
    let batch = write_batch(dir.path());
    let cli_catalog = write_seed(dir.path(), "cli-catalog.json");
    let args = apply_cli_args(&cli_catalog, &batch, 0);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let envelope = cli_ok(&arg_refs);
    assert_apply_envelope(&envelope);
    let cli_readback = read_back_canon(&cli_catalog);
    assert_same_case("cli", &cli_readback, &expected);

    // AC1 discovery: the passport names the input entry point,
    // effect, permission and surfaces; the real `capabilities`
    // discovery payload carries the same contract.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "localization.apply_batch")
        .expect("localization.apply_batch passport exists");
    assert_eq!(
        passport.contract,
        "editor-scene-cli localization-apply-batch"
    );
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
            "localization.apply_batch must declare surface {surface:?}"
        );
    }
    let discovery = cli_ok(&["capabilities"]);
    let entry = discovery["capabilities"]
        .as_array()
        .expect("capabilities array")
        .iter()
        .find(|c| c["id"] == json!("localization.apply_batch"))
        .expect("localization.apply_batch in discovered capabilities");
    assert_eq!(
        entry["contract"],
        json!("editor-scene-cli localization-apply-batch")
    );
    assert_eq!(entry["effect"], json!("external-write"));
    let discovered_passport = discovery["passports"]
        .as_array()
        .expect("passports array")
        .iter()
        .find(|p| p["id"] == json!("localization.apply_batch"))
        .expect("localization.apply_batch in discovered passports");
    assert_eq!(
        discovered_passport["required_permission"],
        json!("project.external-write")
    );
}

// ── AC2: SDK server and MCP channels ──────────────────────────────

#[test]
fn sdk_server_and_mcp_agree_then_mcp_readonly_denies() {
    let dir = TempDir::new("sdk-mcp");
    let batch = write_batch(dir.path());
    let expected = expected_canon();

    // SDK server channel: Rust server binary, shared args
    // dispatch, consumed by the Rust SdkClient.
    let sdk_catalog = write_seed(dir.path(), "sdk-catalog.json");
    let mut sdk = SdkClient::spawn(dir.path());
    let envelope = sdk.args_ok(apply_cli_args(&sdk_catalog, &batch, 0));
    assert_apply_envelope(&envelope);
    let sdk_readback = read_back_canon(&sdk_catalog);
    assert_same_case("sdk-server", &sdk_readback, &expected);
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
    let mcp_catalog = write_seed(dir.path(), "mcp-catalog.json");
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
        discovered.iter().any(|n| n == "localization.apply_batch"),
        "tools/list must announce localization.apply_batch: {discovered:?}"
    );
    let result = mcp.call(
        "localization.apply_batch",
        json!({
            "catalog_path": mcp_catalog.display().to_string(),
            "batch_path": batch.display().to_string(),
            "expected_revision": 0,
        }),
    );
    assert_eq!(result["touched"], json!(2));
    assert_eq!(result["revision"], json!(1));
    let mcp_readback = read_back_canon(&mcp_catalog);
    assert_same_case("mcp", &mcp_readback, &expected);
    mcp.shutdown();

    // AC3 permission lane: a --read-only MCP server denies the
    // external-write batch before dispatch; nothing is written.
    let denied_catalog = write_seed(dir.path(), "denied-catalog.json");
    let denied_before = std::fs::read(&denied_catalog).unwrap();
    let mut readonly = McpClient::spawn(&project, &["--read-only"]);
    readonly.handshake();
    let denied = readonly.call_error(
        "localization.apply_batch",
        json!({
            "catalog_path": denied_catalog.display().to_string(),
            "batch_path": batch.display().to_string(),
            "expected_revision": 0,
        }),
    );
    assert_eq!(
        denied["error"]["code"],
        json!("permission_denied"),
        "read-only denial: {denied}"
    );
    readonly.shutdown();
    assert_eq!(
        std::fs::read(&denied_catalog).expect("catalog survives denial"),
        denied_before,
        "denied call must write nothing (independent read-back)"
    );
}

// ── AC3: invalid input / stale revision rejected, nothing written ──

fn assert_catalog_unchanged(catalog: &Path, before: &[u8]) {
    assert_eq!(
        std::fs::read(catalog).expect("catalog survives rejection"),
        before,
        "rejection must leave the catalog byte-identical (independent read-back)"
    );
}

#[test]
fn cli_rejections_write_nothing() {
    let dir = TempDir::new("reject-cli");
    let catalog = write_seed(dir.path(), "catalog.json");
    let before = std::fs::read(&catalog).unwrap();
    let batch = write_batch(dir.path());

    // Malformed batch JSON.
    let bad_batch = dir.path().join("bad-batch.json");
    std::fs::write(&bad_batch, "this is not a json catalog").unwrap();
    let args = apply_cli_args(&catalog, &bad_batch, 0);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(code, 5, "invalid input exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert_catalog_unchanged(&catalog, &before);

    // Wrong-scope batch (editor-scope catalog into a game catalog).
    let editor_batch = dir.path().join("editor-batch.json");
    let editor_text = LocalizationCatalog::new(Scope::Editor, tag("en"))
        .to_json()
        .unwrap();
    std::fs::write(&editor_batch, editor_text).unwrap();
    let args = apply_cli_args(&catalog, &editor_batch, 0);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(code, 5, "scope mismatch exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("scope_mismatch"));
    assert_catalog_unchanged(&catalog, &before);

    // Stale expected revision: refuses before applying, and a
    // separate --out path is never created.
    let out = dir.path().join("must-not-exist.json");
    let mut args = apply_cli_args(&catalog, &batch, 7);
    args.push("--out".to_string());
    args.push(out.display().to_string());
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (code, envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(code, 4, "revision conflict exit: {envelope}");
    assert_eq!(envelope["error"]["code"], json!("revision_conflict"));
    assert_eq!(envelope["error"]["expected_revision"], json!(7));
    assert_eq!(envelope["error"]["actual_revision"], json!(0));
    assert_catalog_unchanged(&catalog, &before);
    assert!(!out.exists(), "stale revision must not create --out");
}

#[test]
fn mcp_rejections_match_cli_and_write_nothing() {
    let dir = TempDir::new("reject-mcp");
    let catalog = write_seed(dir.path(), "catalog.json");
    let before = std::fs::read(&catalog).unwrap();
    let bad_batch = dir.path().join("bad-batch.json");
    std::fs::write(&bad_batch, "this is not a json catalog").unwrap();

    // The CLI envelope for the same input (the equivalence the
    // MCP lane must match by construction).
    let args = apply_cli_args(&catalog, &bad_batch, 0);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (cli_code, cli_envelope) = cli_err_envelope(&arg_refs);
    assert_eq!(cli_code, 5);
    assert_eq!(cli_envelope["error"]["code"], json!("invalid_input"));

    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    let mut mcp = McpClient::spawn(&project, &[]);
    mcp.handshake();
    let denied = mcp.call_error(
        "localization.apply_batch",
        json!({
            "catalog_path": catalog.display().to_string(),
            "batch_path": bad_batch.display().to_string(),
            "expected_revision": 0,
        }),
    );
    assert_eq!(
        denied["error"]["code"], cli_envelope["error"]["code"],
        "MCP rejection code must equal the CLI code: {denied}"
    );
    assert_catalog_unchanged(&catalog, &before);

    // Stale revision equivalence (same case, real batch).
    let batch = write_batch(dir.path());
    let stale = mcp.call_error(
        "localization.apply_batch",
        json!({
            "catalog_path": catalog.display().to_string(),
            "batch_path": batch.display().to_string(),
            "expected_revision": 7,
        }),
    );
    mcp.shutdown();
    assert_eq!(
        stale["error"]["code"],
        json!("revision_conflict"),
        "{stale}"
    );
    assert_eq!(stale["error"]["expected_revision"], json!(7));
    assert_eq!(stale["error"]["actual_revision"], json!(0));
    assert_catalog_unchanged(&catalog, &before);
}

// ── AC2: Code Mode (--plan execution + discovery) and WebMCP ──────

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn read_child_stdout(child: &mut ChildGuard, deadline_secs: u64, what: &str) -> Value {
    let stdout = child.0.stdout.take().expect("child stdout");
    let (tx, rx) = channel::<String>();
    std::thread::spawn(move || {
        let mut text = String::new();
        let mut reader = BufReader::new(stdout);
        let _ = reader.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let deadline = Instant::now() + Duration::from_secs(deadline_secs);
    loop {
        if child.0.try_wait().expect("wait editor-code-mode").is_some() {
            let text = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
            return serde_json::from_str(text.trim()).expect("envelope is one JSON object");
        }
        assert!(
            Instant::now() < deadline,
            "{what} did not finish within {deadline_secs}s"
        );
    }
}

/// `--program` lane with the provider env scrubbed: must fail
/// closed and report the derived allowlist (799 pattern).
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
    let mut child = ChildGuard(cmd.spawn().expect("spawn editor-code-mode"));
    read_child_stdout(&mut child, 60, "editor-code-mode")
}

/// `--plan` data lane with the provider env scrubbed: data steps
/// never consult a provider (TASK-625).
fn run_code_mode_plan(project: &Path, plan: &Path, extra_args: &[&str]) -> Value {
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
    let mut child = ChildGuard(cmd.spawn().expect("spawn editor-code-mode --plan"));
    read_child_stdout(&mut child, 60, "editor-code-mode --plan")
}

fn write_plan(dir: &Path, catalog: &Path, batch: &Path) -> PathBuf {
    let plan = json!({
        "version": 1,
        "steps": [
            { "id": "apply", "tool": "localization.apply_batch", "args": {
                "catalog_path": catalog.display().to_string(),
                "batch_path": batch.display().to_string(),
                "expected_revision": 0 } },
        ]
    });
    let path = dir.join("apply-plan.json");
    std::fs::write(&path, serde_json::to_string_pretty(&plan).unwrap()).unwrap();
    path
}

#[test]
fn codemode_plan_execution_and_webmcp_host_delivery() {
    // Derived Code Mode surface contains localization.apply_batch
    // (Mcp + CodeMode surfaces, full external-write derivation).
    let derived: Vec<String> = editor_protocol::derived_codemode_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        derived.iter().any(|n| n == "localization.apply_batch"),
        "derived Code Mode surface must contain localization.apply_batch: {derived:?}"
    );

    let dir = TempDir::new("codemode");
    let project = dir.path().join("project");

    // Default fail-closed allowlist excludes it (external-write);
    // --allow-external-write restores it. The --program lane
    // without a provider stays NOT_RUN (provider_unavailable is
    // asserted, never success).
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
        !allowlist.iter().any(|n| n == "localization.apply_batch"),
        "default allowlist must exclude external-write localization.apply_batch"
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
        allowlist.iter().any(|n| n == "localization.apply_batch"),
        "--allow-external-write must restore localization.apply_batch discovery"
    );

    // --plan lane: without naming the tool the bridge denies the
    // step and nothing is written.
    let batch = write_batch(dir.path());
    let catalog = write_seed(dir.path(), "codemode-catalog.json");
    let before = std::fs::read(&catalog).unwrap();
    let plan = write_plan(dir.path(), &catalog, &batch);
    let denied = run_code_mode_plan(&project, &plan, &[]);
    assert_eq!(denied["ok"], json!(false), "denied plan: {denied}");
    assert_eq!(denied["outcome"], json!("program_error"));
    assert_eq!(denied["denied_calls"], json!(1));
    assert_eq!(denied["steps"][0]["ok"], json!(false));
    assert_eq!(denied["steps"][0]["error"]["code"], json!("denied"));
    assert_catalog_unchanged(&catalog, &before);

    // --plan lane with the tool named: the case executes for real
    // through the bridge; the posterior catalog read must match
    // the same canonical case as every other channel.
    let envelope = run_code_mode_plan(
        &project,
        &plan,
        &["--allow-tool", "localization.apply_batch"],
    );
    assert_eq!(envelope["outcome"], json!("completed"), "{envelope}");
    assert_eq!(envelope["ok"], json!(true));
    assert_eq!(envelope["mode"], json!("data-plan"));
    assert_eq!(envelope["denied_calls"], json!(0));
    assert_eq!(envelope["steps"][0]["ok"], json!(true));
    assert_eq!(envelope["steps"][0]["result"]["touched"], json!(2));
    assert_eq!(envelope["steps"][0]["result"]["revision"], json!(1));
    let readback = read_back_canon(&catalog);
    assert_same_case("code-mode-plan", &readback, &expected_canon());

    // WebMCP host delivery: no WebMcp surface, no derived
    // browser tool, absence reads not-on-surface — the case is
    // delivered to the native host and the browser gains no
    // filesystem capability.
    let passports = editor_protocol::passports();
    let passport = editor_protocol::passport_by_id(&passports, "localization.apply_batch")
        .expect("localization.apply_batch passport exists");
    assert!(
        !passport
            .surfaces
            .contains(&editor_protocol::CapabilitySurface::WebMcp),
        "localization.apply_batch requires host files: no WebMcp surface"
    );
    let webmcp_tools: Vec<String> = editor_protocol::derived_webmcp_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    assert!(
        !webmcp_tools.iter().any(|n| n == "localization.apply_batch"),
        "localization.apply_batch must not derive a WebMCP tool"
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
        "no browser session effect may be claimed for localization.apply_batch"
    );
}
