//! `editor-code-mode` — isolated composed execution over the MCP
//! tools (TASK-177, proposal A07 "Code Mode"; TASK-189: real
//! OpenSandbox provider, fail-closed host).
//!
//! The agent writes one JavaScript program against a small typed
//! SDK (`globalThis.mcp`, injected by a shim) and the program
//! composes many editor operations in a single execution instead
//! of one agent round-trip per MCP tool call. Since TASK-189 the
//! program NEVER runs on the host: it executes inside an
//! OpenSandbox sandbox (Docker runtime + execd) driven through
//! the official OpenSandbox HTTP API (the same API the Python SDK
//! speaks; this binary implements a minimal std-only client for
//! it, so no new Rust dependencies are needed offline):
//!
//! 1. Fail-closed gate, before anything is spawned: the provider
//!    URL must be configured (`--opensandbox-url` or
//!    `EDITOR_CODEMODE_OPENSANDBOX_URL`, plain `http://` on a
//!    loopback host only — TASK-301: `127.0.0.0/8`, `::1`, or
//!    `localhost`; there is no non-loopback opt-in, so the
//!    provider API key is never sent in clear to a remote host)
//!    and `GET /health` must answer. Otherwise the run is
//!    rejected with outcome `provider_unavailable` (exit 9) and
//!    NOTHING executes — there is no host fallback path.
//! 2. `editor-mcp-server` (TASK-176) runs as a trusted host child
//!    rooted at the one authorized `--project-dir`. The program
//!    never talks to it directly: every `mcp.call(...)` crosses
//!    the file bridge below to this process, which enforces,
//!    before forwarding anything:
//!    - the tool allowlist (`--allow-tool`, repeatable; the
//!      default is derived from the catalog passports, TASK-195:
//!      every MCP+CodeMode-applicable capability EXCEPT
//!      `external-write`-effect tools, which the default excludes
//!      since TASK-305 — pass `--allow-external-write` (or name
//!      tools explicitly with `--allow-tool`) only for trusted
//!      programs);
//!    - path confinement for `path`/`prefix` arguments (absolute
//!      paths and `..` escapes are denied at the bridge; the MCP
//!      store enforces the same rule again underneath);
//!    - the call budget (`--max-calls`): the call that would
//!      exceed it is refused and the sandbox command is killed.
//! 3. One fresh sandbox per run: image `--opensandbox-image`
//!    (default `node:latest`, must already exist locally — the
//!    server pulls nothing when the image is present), hard
//!    resource limits `--sandbox-cpu` / `--sandbox-memory`
//!    (Kubernetes quantity strings the Docker runtime enforces),
//!    sandbox TTL derived from `--timeout-ms`, egress policy
//!    `deny`-all, and an empty environment: no host variables
//!    are copied in, and the provider API key (host-side only,
//!    read from `EDITOR_CODEMODE_OPENSANDBOX_API_KEY`; the
//!    legacy `--opensandbox-api-key` flag was removed in
//!    TASK-330 — argv is visible in `/proc` to same-user
//!    processes, so passing it fails immediately with a message
//!    pointing at the environment variable) is never sent into
//!    the sandbox. The only variable the program receives is
//!    `EDITOR_CODEMODE_BRIDGE_DIR`.
//! 4. The program and shim are uploaded into the sandbox over
//!    the execd file API and started with `node --import`.
//!    Bridge traffic is files, not sockets: the shim writes
//!    request files under `/work/bridge/in/` and polls for
//!    responses under `/work/bridge/out/`; this process polls
//!    the same directories through execd and answers each
//!    request file. The sandbox needs no route back to the
//!    host, so the deny-all egress policy does not break the
//!    bridge — and the program's only path to the domain stays
//!    the host-enforced bridge.
//! 5. Budgets with teeth, enforced host-side: `--timeout-ms`
//!    is passed to execd as the command timeout AND watched by
//!    the supervision loop, which interrupts the command
//!    (`DELETE /command?id=...`); `--max-output-bytes` (per
//!    stream, counted from the execd SSE events) interrupts as
//!    soon as a stream passes the cap. Output is counted and
//!    only a bounded tail is retained. The sandbox is always
//!    deleted (`DELETE /sandboxes/{id}`) when the run ends,
//!    on every path after creation.
//!
//! Guarantees, precisely (measured on this machine 2026-12-23,
//! see `docs/code-mode-opensandbox.md` for the reproducible
//! local deployment procedure):
//! - REAL: no host execution of untrusted code (fail-closed
//!   gate); program environment carries no host secrets and no
//!   provider credentials; CPU/memory hard limits applied by
//!   the Docker runtime (metrics reported `memory_total_in_mib`
//!   equal to the requested limit in the probe); egress denied
//!   by policy (DNS resolution failed inside the sandbox in the
//!   probe); timeout/output/call budgets interrupt the sandbox
//!   command; sandbox destroyed after every run.
//! - NOT_RUN: nothing in this increment — the provider tests
//!   are `#[ignore]`d because they need the local server, but
//!   they were executed against it (see the task evidence). No
//!   claim is made about multi-tenant or remote deployments.
//!
//! TASK-625 (RS-04/R22): the NORMAL product path is a Rust data
//! plan (`--plan PLAN.json`), not a program. A plan is data only
//! — an ordered list of `{id, tool, args}` steps naming MCP tools
//! from the same allowlist the bridge enforces (derived default
//! excluding `external-write`, or explicit `--allow-tool`), with
//! the same path confinement, `--max-calls` budget, `--timeout-ms`
//! deadline and the same derived `game.*` server permissions. A
//! string argument of the exact form `$step.path.to.value`
//! resolves against an earlier step's result (no code, no
//! expression language); any other string is a literal. Plans
//! run in this Rust process against the trusted MCP server:
//! NO sandbox, NO provider, NO Node and NO npm package are
//! involved, so the plan/build/verify game composition and the
//! scene create/save/get round-trips work wherever the MCP
//! server binary is available. A step failure (denial, path
//! escape, tool error, unresolved reference) stops the plan —
//! later steps never execute — and a repeated write step cannot
//! duplicate state: the underlying services reject the replay
//! (`already_exists`, revision conflicts) instead of applying
//! it twice.
//!
//! The JavaScript program path (`--program`, optionally with
//! `--bundle-dir` staging explicit caller files) is retained
//! ONLY as the explicit isolated-execution mode above: it still
//! requires a reachable loopback OpenSandbox provider, still
//! never runs on the host, and is no longer the default or the
//! product recorrido. Exact cut (TASK-625): `--bundle-dir` no
//! longer uploads a compiled TypeScript product SDK and no
//! `@bevy2d/sdk` module is read, uploaded or required by either
//! mode; the flag remains solely as generic multi-file staging
//! for the generator sandbox harness (host-generated wrapper +
//! entry script, TASK-239), which is not a product-SDK contract.
//! Migrating the sandbox guest itself from Node to Rust is a
//! separate image/interface change (R22) and is NOT done here:
//! what stays in JS, deliberately, is arbitrary sandboxed
//! programs (and generator entries) that a caller explicitly
//! asks to isolate; everything data-shaped goes through `--plan`.
//!
//! Programs are ES modules (`package.json` type:module is
//! written into the sandbox) using top-level await and the
//! injected `mcp` global:
//!
//! ```js
//! const created = await mcp.sceneCreate({
//!   path: "scenes/main.scene.json", scene_id: "main", name: "Main",
//! });
//! await mcp.sceneSave({
//!   path: "scenes/main.scene.json", document,
//!   expected_revision: created.revision,
//! });
//! const seen = await mcp.inspect({ path: "scenes/main.scene.json" });
//! ```
//!
//! Output contract: exactly one JSON envelope on stdout.
//! `outcome` is one of `completed`, `program_error`, `timeout`,
//! `output_limit`, `call_limit`, `provider_unavailable`,
//! `setup_error`, `artifact_limit`, `artifact_error`; exit
//! codes are 0 (completed, program exit 0),
//! 4 (program_error), 5 (timeout), 6 (output_limit), 7
//! (call_limit), 8 (setup_error), 9 (provider_unavailable),
//! 10 (artifact_limit), 11 (artifact_error);
//! clap usage errors exit 2. `program_pid` is always null now:
//! the program has no host pid (it runs in the sandbox);
//! `sandbox_id` and `execution_id` identify it instead.
//! `payload_bytes` counts bridge request+response bytes
//! between the program and this host process — a byte proxy
//! for caller-side traffic, deliberately not labelled as LLM
//! tokens (no LLM is in this loop). `denied_calls` counts
//! allowlist and path denials; denied calls are never
//! forwarded.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clap::{ArgGroup, Parser};
use serde_json::{Value, json};

/// Default wall-clock budget for one program execution.
const DEFAULT_TIMEOUT_MS: u64 = 10_000;
/// Default cap on forwarded MCP calls per execution.
const DEFAULT_MAX_CALLS: u64 = 32;
/// Default per-stream output cap (stdout and stderr separately).
const DEFAULT_MAX_OUTPUT_BYTES: u64 = 65_536;
/// Bytes of program output retained in the envelope tails.
const TAIL_BYTES: usize = 2048;
/// Maximum accepted program file size (1 MiB).
const MAX_PROGRAM_BYTES: u64 = editor_model::MAX_PROGRAM_BYTES as u64;
/// Default sandbox image (must exist in the local Docker cache;
/// the provider must never need a network pull for a test run).
const DEFAULT_SANDBOX_IMAGE: &str = "node:latest";
/// Default sandbox CPU hard limit (Kubernetes quantity syntax).
const DEFAULT_SANDBOX_CPU: &str = "500m";
/// Default sandbox memory hard limit (Kubernetes quantity syntax).
const DEFAULT_SANDBOX_MEMORY: &str = "512Mi";
/// Default hard cap on one collected artifact file (TASK-239).
const DEFAULT_MAX_ARTIFACT_BYTES: u64 = editor_model::MAX_CANDIDATE_BYTES as u64;
/// Sandbox workspace root collected artifacts must live under.
const ARTIFACT_ROOT: &str = "/work";
/// execd listens on this port inside every sandbox (server
/// constant `DEFAULT_EXECD_PORT`).
const EXECD_PORT: u16 = 44772;
/// Bridge directory inside the sandbox; the only path the
/// program and this process share.
const BRIDGE_DIR: &str = "/work/bridge";
/// Work directory inside the sandbox holding program + shim.
const WORK_DIR: &str = "/work";

/// Maximum total bundle size uploaded into a sandbox (TASK-195).
const MAX_BUNDLE_BYTES: u64 = 4 * 1024 * 1024;

/// Collect a `--bundle-dir` tree for upload: `.js`/`.mjs`/`.json`
/// files only, relative POSIX paths, each capped at
/// [`MAX_PROGRAM_BYTES`], total capped at [`MAX_BUNDLE_BYTES`].
/// Returns `(relative path, bytes)` pairs in directory order.
fn collect_bundle(root: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    fn walk(
        root: &Path,
        dir: &Path,
        out: &mut Vec<(String, Vec<u8>)>,
        total: &mut u64,
    ) -> Result<(), String> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| format!("read bundle dir {}: {e}", dir.display()))?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(root, &path, out, total)?;
                continue;
            }
            let allowed = ["js", "mjs", "json"].iter().any(|ext| {
                path.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext))
            });
            if !allowed {
                continue;
            }
            let bytes = std::fs::read(&path)
                .map_err(|e| format!("read bundle file {}: {e}", path.display()))?;
            if (bytes.len() as u64) > MAX_PROGRAM_BYTES {
                return Err(format!(
                    "bundle file {} is {} bytes, over the {MAX_PROGRAM_BYTES} byte limit",
                    path.display(),
                    bytes.len()
                ));
            }
            *total += bytes.len() as u64;
            if *total > MAX_BUNDLE_BYTES {
                return Err(format!(
                    "bundle exceeds the {MAX_BUNDLE_BYTES} byte total limit"
                ));
            }
            let relative = path
                .strip_prefix(root)
                .map_err(|e| {
                    format!(
                        "bundle path {} outside {}: {e}",
                        path.display(),
                        root.display()
                    )
                })?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((relative, bytes));
        }
        Ok(())
    }
    let mut out = Vec::new();
    let mut total = 0u64;
    walk(root, root, &mut out, &mut total)?;
    if out.is_empty() {
        return Err(format!(
            "bundle dir {} contains no .js/.mjs/.json files",
            root.display()
        ));
    }
    Ok(out)
}

/// Default Code Mode allowlist, DERIVED from the catalog
/// passports (TASK-195): every implemented capability applicable
/// to both MCP and Code Mode, deduplicated by tool name. There is
/// no hand-maintained tool list here any more; the `code_mode`
/// parity test fails if this derivation and the envelope diverge.
///
/// TASK-305: unless `include_external_write` is set (the explicit
/// `--allow-external-write` opt-in for trusted programs), tools
/// whose passport effect is `external-write` — writes to the
/// native project filesystem outside the process — are excluded
/// from the default, so an untrusted program's default surface
/// cannot write through the bridge. The full catalog derivation
/// stays available behind the opt-in and through explicit
/// `--allow-tool` naming (which replaces this default entirely).
fn derived_allowlist(include_external_write: bool) -> HashSet<String> {
    let effects: HashMap<&str, editor_protocol::CapabilityEffect> = editor_protocol::passports()
        .into_iter()
        .map(|passport| (passport.id, passport.effect))
        .collect();
    editor_protocol::derived_codemode_tools()
        .into_iter()
        .filter(|(_, passport_id)| {
            include_external_write
                || effects.get(passport_id)
                    != Some(&editor_protocol::CapabilityEffect::ExternalWrite)
        })
        .map(|(tool, _)| tool)
        .collect()
}

/// Code Mode (TASK-625): exactly one execution input — a Rust
/// data plan (`--plan`, the normal product path, no sandbox) or
/// an isolated JS program (`--program`, explicit opt-in, needs
/// a reachable OpenSandbox provider; TASK-189).
#[derive(Debug, Parser)]
#[command(name = "editor-code-mode", version, about, long_about = None,
    group(ArgGroup::new("execution_input").required(true).args(["program", "plan"])))]
struct Cli {
    /// Authorized project directory for the MCP server; all scene
    /// paths resolve inside it.
    #[arg(long)]
    project_dir: PathBuf,
    /// Rust data plan (JSON, TASK-625): the normal product path.
    /// `{"version":1,"steps":[{"id":"s","tool":"scene.get",
    /// "args":{...}}]}` executed in this process against the
    /// trusted MCP server with the bridge permissions (allowlist,
    /// path confinement, call/time budgets). Argument strings of
    /// the exact form `$step.dotted.path` resolve from an earlier
    /// step's result. No provider, sandbox, Node or npm package.
    #[arg(long)]
    plan: Option<PathBuf>,
    /// JavaScript program (ES module) to run in the sandbox. It
    /// is uploaded into the sandbox and executed with Node
    /// there; no host Node is involved any more. Explicit
    /// isolated-execution mode only (TASK-625): without a
    /// reachable provider the run is rejected, never hosted.
    #[arg(long)]
    program: Option<PathBuf>,
    /// `editor-mcp-server` binary (default: sibling of this binary).
    #[arg(long)]
    mcp_server: Option<PathBuf>,
    /// Tool the program may invoke through the bridge. Repeatable;
    /// when any `--allow-tool` is given it replaces the default
    /// catalog-derived allowlist (TASK-195). Naming a tool here is
    /// an explicit per-tool opt-in, including for
    /// `external-write`-effect tools (TASK-305).
    #[arg(long)]
    allow_tool: Vec<String>,
    /// Include `external-write`-effect tools (native project
    /// filesystem writes) in the default catalog-derived
    /// allowlist (TASK-305). Without this flag the default
    /// excludes them, so an untrusted program can only read
    /// through the bridge; pass it only for trusted programs.
    /// Ignored when any `--allow-tool` is given, which replaces
    /// the default entirely.
    #[arg(long)]
    allow_external_write: bool,
    /// Directory of explicit caller JS/JSON files to stage into
    /// the sandbox under `/work/bundle/` for an isolated
    /// `--program` run; the program file itself is then expected
    /// at the bundle root and is run from there. Only
    /// `.js`/`.mjs`/`.json` files are uploaded, each capped at
    /// the program size limit. TASK-625 cut: this is generic
    /// staging for the generator sandbox harness (TASK-239) —
    /// it no longer carries a compiled TypeScript product SDK,
    /// and no SDK bundle is a Code Mode contract or default.
    #[arg(long)]
    bundle_dir: Option<PathBuf>,
    /// Wall-clock budget in milliseconds; on expiry the sandbox
    /// command is interrupted (execd enforces the same timeout).
    #[arg(long, default_value_t = DEFAULT_TIMEOUT_MS)]
    timeout_ms: u64,
    /// Maximum number of forwarded MCP calls; the call that would
    /// exceed the budget is refused and the program is killed.
    #[arg(long, default_value_t = DEFAULT_MAX_CALLS)]
    max_calls: u64,
    /// Per-stream output cap in bytes (stdout and stderr); passing
    /// it kills the program.
    #[arg(long, default_value_t = DEFAULT_MAX_OUTPUT_BYTES)]
    max_output_bytes: u64,
    /// OpenSandbox server base URL (loopback host required —
    /// TASK-301: `127.0.0.0/8`, `::1`, or `localhost`; plain
    /// `http://` so the provider API key never travels in clear
    /// to a remote host, and no non-loopback opt-in exists).
    /// Falls back to `EDITOR_CODEMODE_OPENSANDBOX_URL`. Without
    /// a reachable provider the run is rejected
    /// (`provider_unavailable`).
    #[arg(long)]
    opensandbox_url: Option<String>,
    // TASK-330: no `--opensandbox-api-key` flag any more. The
    // provider key is read ONLY from
    // `EDITOR_CODEMODE_OPENSANDBOX_API_KEY`; `main` rejects the
    // legacy flag before clap parses anything (argv is visible
    // in `/proc` to same-user processes — TASK-301).
    /// Sandbox container image; must already exist locally.
    #[arg(long, default_value = DEFAULT_SANDBOX_IMAGE)]
    opensandbox_image: String,
    /// Sandbox CPU hard limit (Kubernetes quantity, e.g. `500m`).
    #[arg(long, default_value = DEFAULT_SANDBOX_CPU)]
    sandbox_cpu: String,
    /// Sandbox memory hard limit (Kubernetes quantity, e.g. `512Mi`).
    #[arg(long, default_value = DEFAULT_SANDBOX_MEMORY)]
    sandbox_memory: String,
    /// Sandbox file to collect after a completed run (TASK-239):
    /// repeatable. The path must live under `/work` with no `..`
    /// segments. Collection happens over the execd file API —
    /// never through stdout — and only for a `completed`
    /// preliminary outcome; bytes land in `--artifact-out-dir`
    /// under their basename via write-to-temp + rename, so a
    /// failed/interrupted transfer leaves no host file behind.
    #[arg(long)]
    collect_artifact: Vec<String>,
    /// Host directory receiving collected artifacts (required
    /// when `--collect-artifact` is given).
    #[arg(long)]
    artifact_out_dir: Option<PathBuf>,
    /// Hard per-file cap in bytes for collected artifacts: a
    /// file over the cap aborts the transfer (`artifact_limit`)
    /// and nothing is kept, never a silent truncation.
    #[arg(long, default_value_t = DEFAULT_MAX_ARTIFACT_BYTES)]
    max_artifact_bytes: u64,
}

/// One validated data-plan step (TASK-625).
#[derive(Debug, Clone)]
struct PlanStep {
    id: String,
    tool: String,
    args: Value,
}

/// Hard cap on steps in one data plan (the 1 MiB file cap is the
/// other bound; the call budget stops execution regardless).
const MAX_PLAN_STEPS: usize = 1024;

/// Parse one `$step.path` reference into segments. `None` when
/// malformed (no step id, or an empty segment). A bare `$` or a
/// string not starting with `$` is a literal, never a reference.
fn parse_ref(text: &str) -> Option<Vec<String>> {
    let rest = text.strip_prefix('$')?;
    if rest.is_empty() {
        return None;
    }
    let segments: Vec<String> = rest.split('.').map(str::to_string).collect();
    if segments.iter().any(|s| s.is_empty()) {
        return None;
    }
    Some(segments)
}

/// Collect every exact-`$ref` string occurring in a JSON value.
fn collect_ref_strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) if text.starts_with('$') && text.len() > 1 => {
            out.push(text.clone());
        }
        Value::Array(items) => {
            for item in items {
                collect_ref_strings(item, out);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_ref_strings(item, out);
            }
        }
        _ => {}
    }
}

/// Parse and statically validate a data plan: version 1, 1..=
/// [`MAX_PLAN_STEPS`] steps, unique ids (explicit, or `step<N>`
/// 1-based when omitted), non-empty tool names, object args, and
/// every `$ref` naming a strictly earlier step. `Err` is the
/// exact `setup_error` message; nothing has executed yet.
fn parse_data_plan(bytes: &[u8]) -> Result<Vec<PlanStep>, String> {
    let root: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("data plan is not valid JSON: {e}"))?;
    let obj = root
        .as_object()
        .ok_or_else(|| "data plan root must be a JSON object".to_string())?;
    if obj.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(format!(
            "data plan `version` must be 1, got {}",
            obj.get("version").cloned().unwrap_or(Value::Null)
        ));
    }
    let raw_steps = obj
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| "data plan `steps` must be an array".to_string())?;
    if raw_steps.is_empty() {
        return Err("data plan `steps` must not be empty".to_string());
    }
    if raw_steps.len() > MAX_PLAN_STEPS {
        return Err(format!(
            "data plan has {} steps, over the {MAX_PLAN_STEPS} step limit",
            raw_steps.len()
        ));
    }
    let mut steps: Vec<PlanStep> = Vec::with_capacity(raw_steps.len());
    let mut seen_ids: HashSet<String> = HashSet::new();
    for (index, raw) in raw_steps.iter().enumerate() {
        let step_obj = raw
            .as_object()
            .ok_or_else(|| format!("plan step {} must be an object", index + 1))?;
        let tool = step_obj
            .get("tool")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| format!("plan step {} needs a non-empty `tool` string", index + 1))?
            .to_string();
        let id = match step_obj.get("id") {
            Some(Value::String(text)) if !text.is_empty() => text.clone(),
            Some(_) => {
                return Err(format!(
                    "plan step {} `id` must be a non-empty string",
                    index + 1
                ));
            }
            None => format!("step{}", index + 1),
        };
        if !seen_ids.insert(id.clone()) {
            return Err(format!("duplicate plan step id `{id}`"));
        }
        let args = match step_obj.get("args") {
            Some(value @ Value::Object(_)) => value.clone(),
            Some(_) => return Err(format!("plan step `{id}` `args` must be a JSON object")),
            None => json!({}),
        };
        steps.push(PlanStep { id, tool, args });
    }
    // Static reference check: `$ref` ids must name earlier steps
    // (a forward or unknown reference is a setup error, so a
    // malformed plan never executes a single step).
    for (index, step) in steps.iter().enumerate() {
        let mut refs = Vec::new();
        collect_ref_strings(&step.args, &mut refs);
        for reference in refs {
            let segments = parse_ref(&reference).ok_or_else(|| {
                format!(
                    "plan step `{}` has malformed reference `{reference}`",
                    step.id
                )
            })?;
            let target = &segments[0];
            let earlier = steps[..index].iter().any(|s| &s.id == target);
            if !earlier {
                return Err(format!(
                    "plan step `{}` references `{reference}`, but `{target}` \
                     is not an earlier step id",
                    step.id
                ));
            }
        }
    }
    Ok(steps)
}

/// Resolve every exact-`$ref` string in one step's args against
/// earlier step results. Dotted segments traverse objects by key
/// and arrays by numeric index. `Err` names the failing
/// reference; the caller stops the plan without executing it.
fn resolve_step_refs(args: &Value, results: &HashMap<String, Value>) -> Result<Value, String> {
    match args {
        Value::String(text) if text.starts_with('$') && text.len() > 1 => {
            let segments =
                parse_ref(text).ok_or_else(|| format!("malformed reference `{text}`"))?;
            let mut current = results.get(&segments[0]).ok_or_else(|| {
                format!("reference `{text}` names unknown step `{}`", segments[0])
            })?;
            for segment in &segments[1..] {
                current = match current {
                    Value::Object(map) => map
                        .get(segment)
                        .ok_or_else(|| format!("reference `{text}` has no field `{segment}`"))?,
                    Value::Array(items) => {
                        let index: usize = segment.parse().map_err(|_| {
                            format!(
                                "reference `{text}` segment `{segment}` is not \
                                 an array index"
                            )
                        })?;
                        items.get(index).ok_or_else(|| {
                            format!("reference `{text}` index {index} is out of range")
                        })?
                    }
                    other => {
                        return Err(format!(
                            "reference `{text}` cannot descend into {} at \
                             `{segment}`",
                            match other {
                                Value::Null => "null",
                                Value::Bool(_) => "a boolean",
                                Value::Number(_) => "a number",
                                Value::String(_) => "a string",
                                _ => "a value",
                            }
                        ));
                    }
                };
            }
            Ok(current.clone())
        }
        Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Null => Ok(args.clone()),
        Value::Array(items) => items
            .iter()
            .map(|item| resolve_step_refs(item, results))
            .collect::<Result<Vec<Value>, String>>()
            .map(Value::Array),
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (key, value) in map {
                out.insert(key.clone(), resolve_step_refs(value, results)?);
            }
            Ok(Value::Object(out))
        }
    }
}

/// Build the data-plan result envelope. Same counter/limit field
/// names as the program envelope; `provider`/`sandbox_id` are
/// null by construction — a data plan never touches a provider.
fn envelope_plan(
    outcome: &str,
    duration_ms: u128,
    shared: &Shared,
    allowlist: &HashSet<String>,
    cli: &Cli,
    steps: &[Value],
    error: Option<String>,
) -> Value {
    let mut sorted_allowlist: Vec<&String> = allowlist.iter().collect();
    sorted_allowlist.sort();
    let mut out = json!({
        "ok": outcome == "completed",
        "outcome": outcome,
        "exit_code": if outcome == "completed" { json!(0) } else { Value::Null },
        "duration_ms": duration_ms,
        "mode": "data-plan",
        "provider": Value::Null,
        "provider_url": Value::Null,
        "sandbox_id": Value::Null,
        "execution_id": Value::Null,
        "program_pid": Value::Null,
        "mcp_calls": shared.forwarded_calls.load(Ordering::SeqCst),
        "denied_calls": shared.denied_calls.load(Ordering::SeqCst),
        "payload_bytes": shared.payload_bytes.load(Ordering::SeqCst),
        "tools_used": shared.tools_used.lock().expect("tools_used lock").clone(),
        "allowlist": sorted_allowlist,
        "allow_external_write": cli.allow_external_write,
        "limits": {
            "timeout_ms": cli.timeout_ms,
            "max_calls": cli.max_calls,
            "max_output_bytes": cli.max_output_bytes,
        },
        "steps": steps,
    });
    if let Some(error) = error {
        out["error"] = json!(error);
    }
    out
}

/// Execute one Rust data plan (TASK-625): the normal Code Mode
/// path. Steps run sequentially in this process against the
/// trusted MCP server through the very same `bridge_handle`
/// enforcement the sandbox bridge uses (allowlist, path
/// confinement, call budget), so data batches carry equivalent
/// permissions without executing any caller code — there is no
/// program to isolate, hence no provider/sandbox requirement.
/// The first failure stops the plan; the deadline is checked
/// before every step (cancellation never starts later steps).
/// TASK-605: a blocked `game.plan` step is a successful step
/// result (`phase: "blocked"` with its diagnostics/identity,
/// exactly as CLI/MCP report it), so composition can inspect
/// the impediments and a following `game.build` step surfaces
/// the structured `blocked_plan` failure — both recorded in
/// `steps[]` with the call counters in the envelope.
fn run_data_plan(cli: &Cli, plan_path: &Path) -> (Value, u8) {
    let allowlist: HashSet<String> = if cli.allow_tool.is_empty() {
        derived_allowlist(cli.allow_external_write)
    } else {
        cli.allow_tool.iter().cloned().collect()
    };
    let shared = Shared::new(cli.timeout_ms);
    let finish =
        |outcome: &str, duration_ms: u128, steps: &[Value], error: Option<String>| -> (Value, u8) {
            let env = envelope_plan(outcome, duration_ms, &shared, &allowlist, cli, steps, error);
            (env, exit_code_for(outcome))
        };

    let bytes = match std::fs::read(plan_path) {
        Ok(bytes) if (bytes.len() as u64) <= MAX_PROGRAM_BYTES => bytes,
        Ok(bytes) => {
            return finish(
                "setup_error",
                0,
                &[],
                Some(format!(
                    "data plan is {} bytes, over the {MAX_PROGRAM_BYTES} byte limit",
                    bytes.len()
                )),
            );
        }
        Err(e) => {
            return finish(
                "setup_error",
                0,
                &[],
                Some(format!(
                    "cannot read data plan {}: {e}",
                    plan_path.display()
                )),
            );
        }
    };
    let steps = match parse_data_plan(&bytes) {
        Ok(steps) => steps,
        Err(message) => return finish("setup_error", 0, &[], Some(message)),
    };
    let project_dir = match resolve_project_dir(cli) {
        Ok(path) => path,
        Err(message) => return finish("setup_error", 0, &[], Some(message)),
    };
    let mut client = match spawn_mcp_client(cli, &project_dir, &allowlist) {
        Ok(client) => client,
        Err(message) => return finish("setup_error", 0, &[], Some(message)),
    };

    // Budget clock arms at plan execution (spawn/handshake are
    // setup overhead, mirroring the sandbox launch semantics).
    shared.reset_deadline(cli.timeout_ms);
    let started = Instant::now();
    let mut results: HashMap<String, Value> = HashMap::new();
    let mut records: Vec<Value> = Vec::new();
    let mut outcome = "completed";
    let mut error: Option<String> = None;
    for step in &steps {
        if Instant::now() >= shared.deadline_now() {
            outcome = "timeout";
            error = Some(format!(
                "data plan exceeded the {}ms timeout before step `{}`; \
                 remaining steps not executed",
                cli.timeout_ms, step.id
            ));
            break;
        }
        if shared.forwarded_calls.load(Ordering::SeqCst) >= cli.max_calls {
            shared.call_limit_hit.store(true, Ordering::SeqCst);
            outcome = "call_limit";
            error = Some(format!(
                "data plan step `{}` would exceed the {}-call budget; \
                 remaining steps not executed",
                step.id, cli.max_calls
            ));
            break;
        }
        let resolved = match resolve_step_refs(&step.args, &results) {
            Ok(value) => value,
            Err(message) => {
                records.push(json!({
                    "id": step.id, "tool": step.tool, "ok": false,
                    "error": { "code": "unresolved_ref", "message": message },
                }));
                outcome = "program_error";
                error = Some(format!(
                    "step `{}` ({}) failed: reference did not resolve",
                    step.id, step.tool
                ));
                break;
            }
        };
        let request = json!({ "tool": step.tool, "args": resolved });
        let mut req_line = serde_json::to_string(&request).unwrap_or_default();
        req_line.push('\n');
        shared
            .payload_bytes
            .fetch_add(req_line.len() as u64, Ordering::SeqCst);
        let response = bridge_handle(&request, &mut client, &shared, &allowlist, cli.max_calls);
        let mut resp_line = serde_json::to_string(&response).unwrap_or_default();
        resp_line.push('\n');
        shared
            .payload_bytes
            .fetch_add(resp_line.len() as u64, Ordering::SeqCst);
        if response.get("ok").and_then(Value::as_bool) == Some(true) {
            let result = response.get("result").cloned().unwrap_or(Value::Null);
            records.push(json!({
                "id": step.id, "tool": step.tool, "ok": true, "result": result,
            }));
            results.insert(step.id.clone(), result);
        } else {
            let step_error = response.get("error").cloned().unwrap_or(Value::Null);
            // TASK-605: a game failure envelope nests the human
            // message at `error.message`; semantic/bridge errors
            // carry it at the top. The recorded step error above
            // keeps the whole structured value either way.
            let message = step_error["message"]
                .as_str()
                .or_else(|| step_error["error"]["message"].as_str())
                .unwrap_or("step failed")
                .to_string();
            records.push(json!({
                "id": step.id, "tool": step.tool, "ok": false, "error": step_error,
            }));
            outcome = "program_error";
            error = Some(format!(
                "step `{}` ({}) failed: {message}",
                step.id, step.tool
            ));
            break;
        }
    }
    finish(outcome, started.elapsed().as_millis(), &records, error)
}

/// Provider configuration resolved from flags/env. The API key
/// lives only here, host-side; it is never placed in sandbox
/// env, uploads, or the envelope.
struct ProviderConfig {
    url: String,
    api_key: Option<String>,
    image: String,
    cpu: String,
    memory: String,
}

impl ProviderConfig {
    fn resolve(cli: &Cli) -> Result<Self, String> {
        let url = cli
            .opensandbox_url
            .clone()
            .or_else(|| std::env::var("EDITOR_CODEMODE_OPENSANDBOX_URL").ok())
            .map(|u| u.trim().trim_end_matches('/').to_string())
            .filter(|u| !u.is_empty())
            .ok_or_else(|| {
                "no OpenSandbox provider configured: pass --opensandbox-url or set \
                 EDITOR_CODEMODE_OPENSANDBOX_URL (see docs/code-mode-opensandbox.md)"
                    .to_string()
            })?;
        if !url.starts_with("http://") {
            return Err(format!(
                "opensandbox url must be plain http:// (loopback deployment): {url}"
            ));
        }
        // TASK-301: plain http:// carries the provider API key
        // in clear, so the host must be loopback. There is no
        // pre-existing non-loopback opt-in in this binary and
        // none is invented here: loopback is mandatory.
        if !is_loopback_provider_url(&url) {
            return Err(format!(
                "opensandbox url must use a loopback host (127.0.0.0/8, ::1, or localhost) \
                 so the provider API key is never sent in clear to a remote host; \
                 there is no non-loopback opt-in: {url}"
            ));
        }
        // TASK-330: the key comes ONLY from the environment.
        // The legacy argv flag is rejected in `main` before
        // parsing, so no Cli field can carry it here.
        let api_key = std::env::var("EDITOR_CODEMODE_OPENSANDBOX_API_KEY")
            .ok()
            .filter(|k| !k.is_empty());
        Ok(Self {
            url,
            api_key,
            image: cli.opensandbox_image.clone(),
            cpu: cli.sandbox_cpu.clone(),
            memory: cli.sandbox_memory.clone(),
        })
    }
}

/// Whether an `http://` provider URL (already scheme-checked by
/// the caller) names a loopback host (TASK-301). Fail-closed
/// parsing with no DNS resolution: the host must be an IP
/// literal in `127.0.0.0/8` or `::1` (bracketed), or exactly
/// `localhost` (case-insensitive). Anything else — remote IPs,
/// DNS names, wildcard addresses, numeric-obfuscation forms
/// (`2130706433`, `0x7f000001`, `0177.0.0.1`), unbracketed IPv6,
/// empty host, or a userinfo trick (`127.0.0.1@evil.example`) —
/// is not loopback. Userinfo, when present, is dropped before
/// the check so the authority after the last `@` decides.
fn is_loopback_provider_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    if let Some(bracketed) = authority.strip_prefix('[') {
        let Some(end) = bracketed.find(']') else {
            return false;
        };
        let host = &bracketed[..end];
        return host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    }
    let host = authority.split(':').next().unwrap_or("");
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// State shared between the supervision loop, the bridge
/// polling and the SSE pump thread.
struct Shared {
    forwarded_calls: AtomicU64,
    denied_calls: AtomicU64,
    payload_bytes: AtomicU64,
    /// Set by the bridge when a call would exceed the budget.
    call_limit_hit: AtomicBool,
    tools_used: Mutex<Vec<String>>,
    /// Execution deadline; (re)armed at program launch so sandbox
    /// creation/upload time does not eat the program's budget
    /// (the execd command timeout runs from command start too).
    deadline: Mutex<Instant>,
}

impl Shared {
    fn new(timeout_ms: u64) -> Self {
        Self {
            forwarded_calls: AtomicU64::new(0),
            denied_calls: AtomicU64::new(0),
            payload_bytes: AtomicU64::new(0),
            call_limit_hit: AtomicBool::new(false),
            tools_used: Mutex::new(Vec::new()),
            deadline: Mutex::new(Instant::now() + Duration::from_millis(timeout_ms)),
        }
    }

    /// Time left before the execution deadline, saturating at 0.
    fn remaining(&self) -> Duration {
        self.deadline
            .lock()
            .expect("deadline lock")
            .saturating_duration_since(Instant::now())
    }

    fn deadline_now(&self) -> Instant {
        *self.deadline.lock().expect("deadline lock")
    }

    /// Arm the deadline from now (called at program launch).
    fn reset_deadline(&self, timeout_ms: u64) {
        *self.deadline.lock().expect("deadline lock") =
            Instant::now() + Duration::from_millis(timeout_ms);
    }
}

/// Owning guard for the MCP server child: kill + wait on drop, so
/// no server outlives the run even on early error paths.
struct McpChildGuard(Child);

impl Drop for McpChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Minimal synchronous JSON-RPC client for the trusted MCP server,
/// mirroring the wire pattern of the TASK-176 integration test.
struct McpClient {
    _child: McpChildGuard,
    stdin: Option<ChildStdin>,
    lines: mpsc::Receiver<String>,
    next_id: u64,
}

impl McpClient {
    fn spawn(server: &Path, project_dir: &Path, extra_args: &[&str]) -> Result<Self, String> {
        let mut child = Command::new(server)
            .arg("--project-dir")
            .arg(project_dir)
            .args(extra_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("spawn {}: {e}", server.display()))?;
        let stdin = child.stdin.take().expect("child stdin");
        let stdout = child.stdout.take().expect("child stdout");
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            let reader = std::io::BufReader::new(stdout);
            use std::io::BufRead;
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            _child: McpChildGuard(child),
            stdin: Some(stdin),
            lines: rx,
            next_id: 0,
        })
    }

    fn send(&mut self, value: &Value) -> Result<(), String> {
        let mut line = serde_json::to_string(value).map_err(|e| e.to_string())?;
        line.push('\n');
        let stdin = self.stdin.as_mut().ok_or("mcp stdin closed")?;
        stdin
            .write_all(line.as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|e| format!("write to mcp server: {e}"))
    }

    /// One request/response round-trip; notifications are skipped.
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params,
        }))?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("timeout waiting for {method} response"));
            }
            let line = self
                .lines
                .recv_timeout(left)
                .map_err(|_| format!("timeout waiting for {method} response"))?;
            let msg: Value =
                serde_json::from_str(&line).map_err(|e| format!("mcp line not JSON: {e}"))?;
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(error) = msg.get("error") {
                    return Err(format!("wire error for {method}: {error}"));
                }
                return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
            }
        }
    }

    /// `tools/call` returning the structured payload, or the
    /// tool's structured error value as `Err` (TASK-605): the
    /// error is forwarded UNFLATTENED — a semantic `{code,
    /// message}` object as-is, or a whole game-operation failure
    /// envelope (`identity`, `error.diagnostics`, `next_action`
    /// included) — so bridge consumers record the same causes
    /// and identity the MCP/CLI surfaces reported instead of a
    /// lossy `"code: message"` string. Transport failures become
    /// `{code: "transport", message}`.
    fn call_tool(
        &mut self,
        name: &str,
        arguments: &Value,
        timeout: Duration,
    ) -> Result<Value, Value> {
        let transport = |message: String| json!({ "code": "transport", "message": message });
        let result = self
            .request(
                "tools/call",
                json!({ "name": name, "arguments": arguments }),
                timeout,
            )
            .map_err(|e| transport(format!("transport: {e}")))?;
        let structured = result["structuredContent"].clone();
        if result.get("isError").and_then(Value::as_bool) == Some(true) {
            return Err(structured
                .get("error")
                .cloned()
                .unwrap_or_else(|| transport("tool failed".to_string())));
        }
        if structured.is_null() {
            return Err(transport(
                "mcp result carried no structuredContent".to_string(),
            ));
        }
        Ok(structured)
    }

    /// MCP handshake (`initialize` + `initialized` notification).
    fn handshake(&mut self) -> Result<(), String> {
        self.request(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "editor-code-mode", "version": "0.1.0" }
            }),
            Duration::from_secs(10),
        )?;
        self.send(&json!({
            "jsonrpc": "2.0", "method": "notifications/initialized"
        }))
    }
}

/// Resolve the MCP server binary: explicit `--mcp-server`, else
/// the sibling of this binary (the cargo layout TASK-176 uses).
fn resolve_mcp_server(explicit: &Option<PathBuf>) -> PathBuf {
    if let Some(path) = explicit {
        return path.clone();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("editor-mcp-server");
            if sibling.exists() {
                return sibling;
            }
        }
    }
    PathBuf::from("editor-mcp-server")
}

/// One parsed HTTP response.
struct HttpResponse {
    status: u16,
    body: Vec<u8>,
}

impl HttpResponse {
    fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }
}

/// Percent-encode a query value (paths inside the sandbox).
fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Minimal blocking HTTP/1.1 client over std TCP — just enough
/// for the OpenSandbox control plane and the execd API on
/// loopback (no new dependencies; the registry is offline).
/// HTTPS is deliberately unsupported: `ProviderConfig::resolve`
/// rejects non-`http://` URLs, since the documented deployment
/// is a loopback-only local server.
#[derive(Clone)]
struct HttpClient {
    /// `host:port` authority (IPv6 bracketed when needed).
    authority: String,
}

impl HttpClient {
    /// Build from a base URL (`http://authority[/ignored]`) or a
    /// bare authority (`127.0.0.1:45030`).
    fn from_base(base: &str) -> Result<Self, String> {
        let rest = base.strip_prefix("http://").unwrap_or(base);
        let authority = rest.split('/').next().unwrap_or("").trim().to_string();
        if authority.is_empty() {
            return Err(format!("empty http authority in {base:?}"));
        }
        Ok(Self { authority })
    }

    fn connect(&self, timeout: Duration) -> Result<TcpStream, String> {
        let addr = self
            .authority
            .to_socket_addrs()
            .map_err(|e| format!("resolve {}: {e}", self.authority))?
            .next()
            .ok_or_else(|| format!("no address for {}", self.authority))?;
        let stream = TcpStream::connect_timeout(&addr, timeout)
            .map_err(|e| format!("connect {}: {e}", self.authority))?;
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));
        let _ = stream.set_nodelay(true);
        Ok(stream)
    }

    /// One request/response round-trip; the body is read in full
    /// (Content-Length, chunked, or until EOF).
    fn request(
        &self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<HttpResponse, String> {
        let mut stream = self.connect(timeout)?;
        let mut head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            self.authority
        );
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        if let Some(bytes) = body {
            head.push_str(&format!("Content-Length: {}\r\n", bytes.len()));
        }
        head.push_str("\r\n");
        stream
            .write_all(head.as_bytes())
            .map_err(|e| format!("write request: {e}"))?;
        if let Some(bytes) = body {
            stream
                .write_all(bytes)
                .map_err(|e| format!("write body: {e}"))?;
        }
        let _ = stream.flush();
        let mut reader = BufReader::new(stream);
        let mut status_line = String::new();
        reader
            .read_line(&mut status_line)
            .map_err(|e| format!("read status: {e}"))?;
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("bad status line: {}", status_line.trim()))?;
        let mut resp_headers: Vec<(String, String)> = Vec::new();
        loop {
            let mut line = String::new();
            let n = reader
                .read_line(&mut line)
                .map_err(|e| format!("read headers: {e}"))?;
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if n == 0 || trimmed.is_empty() {
                break;
            }
            if let Some((name, value)) = trimmed.split_once(':') {
                resp_headers.push((name.trim().to_string(), value.trim().to_string()));
            }
        }
        let body = read_body(&mut reader, &resp_headers)?;
        Ok(HttpResponse { status, body })
    }
}

/// Read a response body per its framing headers.
fn read_body<R: Read + BufRead>(
    reader: &mut R,
    headers: &[(String, String)],
) -> Result<Vec<u8>, String> {
    let get = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    if get("transfer-encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false)
    {
        let mut out = Vec::new();
        loop {
            let mut line = String::new();
            reader
                .read_line(&mut line)
                .map_err(|e| format!("read chunk size: {e}"))?;
            let size_str = line.trim().split(';').next().unwrap_or("");
            let size = usize::from_str_radix(size_str, 16)
                .map_err(|_| format!("bad chunk size {size_str:?}"))?;
            if size == 0 {
                // Trailer lines until the empty line (or EOF).
                let mut trailer = String::new();
                let _ = reader.read_line(&mut trailer);
                break;
            }
            let start = out.len();
            out.resize(start + size, 0);
            reader
                .read_exact(&mut out[start..])
                .map_err(|e| format!("read chunk: {e}"))?;
            let mut crlf = [0u8; 2];
            reader
                .read_exact(&mut crlf)
                .map_err(|e| format!("read chunk CRLF: {e}"))?;
        }
        return Ok(out);
    }
    if let Some(len_str) = get("content-length") {
        let len: usize = len_str
            .trim()
            .parse()
            .map_err(|_| format!("bad content-length {len_str:?}"))?;
        let mut out = vec![0u8; len];
        reader
            .read_exact(&mut out)
            .map_err(|e| format!("read body: {e}"))?;
        return Ok(out);
    }
    let mut out = Vec::new();
    reader
        .read_to_end(&mut out)
        .map_err(|e| format!("read body: {e}"))?;
    Ok(out)
}

/// Failure modes of a capped artifact download (TASK-239).
#[derive(Debug)]
enum ArtifactError {
    /// The sandbox answered a non-200 status (e.g. file absent).
    Status(String),
    /// The body passed the declared cap; the transfer aborted.
    OverLimit(u64),
    /// Transport-level failure.
    Transport(String),
}

impl ArtifactError {
    fn message(&self) -> String {
        match self {
            ArtifactError::Status(m) | ArtifactError::Transport(m) => m.clone(),
            ArtifactError::OverLimit(cap) => format!(
                "artifact exceeds the hard transfer cap of {cap} bytes; transfer aborted, nothing kept"
            ),
        }
    }
}

/// Failure modes of [`read_body_capped`].
#[derive(Debug)]
enum BodyReadError {
    OverLimit,
    Transport(String),
}

/// Read a response body like [`read_body`] but abort with
/// [`BodyReadError::OverLimit`] as soon as more than `cap` bytes
/// arrive (Content-Length is honoured up front; chunked/EOF
/// bodies abort mid-stream). Never returns a truncated body as
/// if it were whole.
fn read_body_capped<R: Read + BufRead>(
    reader: &mut R,
    headers: &[(String, String)],
    cap: usize,
) -> Result<Vec<u8>, BodyReadError> {
    let get = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    if get("transfer-encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false)
    {
        let mut out = Vec::new();
        loop {
            let mut line = String::new();
            reader
                .read_line(&mut line)
                .map_err(|e| BodyReadError::Transport(format!("read chunk size: {e}")))?;
            let size_str = line.trim().split(';').next().unwrap_or("");
            let size = usize::from_str_radix(size_str, 16)
                .map_err(|_| BodyReadError::Transport(format!("bad chunk size {size_str:?}")))?;
            if size == 0 {
                let mut trailer = String::new();
                let _ = reader.read_line(&mut trailer);
                break;
            }
            if out.len() + size > cap {
                return Err(BodyReadError::OverLimit);
            }
            let start = out.len();
            out.resize(start + size, 0);
            reader
                .read_exact(&mut out[start..])
                .map_err(|e| BodyReadError::Transport(format!("read chunk: {e}")))?;
            let mut crlf = [0u8; 2];
            reader
                .read_exact(&mut crlf)
                .map_err(|e| BodyReadError::Transport(format!("read chunk CRLF: {e}")))?;
        }
        return Ok(out);
    }
    if let Some(len_str) = get("content-length") {
        let len: usize = len_str
            .trim()
            .parse()
            .map_err(|_| BodyReadError::Transport(format!("bad content-length {len_str:?}")))?;
        if len > cap {
            return Err(BodyReadError::OverLimit);
        }
        let mut out = vec![0u8; len];
        reader
            .read_exact(&mut out)
            .map_err(|e| BodyReadError::Transport(format!("read body: {e}")))?;
        return Ok(out);
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| BodyReadError::Transport(format!("read body: {e}")))?;
        if n == 0 {
            break;
        }
        if out.len() + n > cap {
            return Err(BodyReadError::OverLimit);
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

/// Validate one `--collect-artifact` sandbox path (TASK-239): it
/// must be normalized and live under the sandbox workspace
/// [`ARTIFACT_ROOT`]. Absolute escapes, `..`/`.` segments,
/// backslashes and trailing slashes are rejected before any
/// sandbox exists.
fn validate_collect_path(path: &str) -> Result<(), String> {
    let prefix = format!("{ARTIFACT_ROOT}/");
    if !path.starts_with(&prefix) {
        return Err(format!(
            "artifact path {path:?} must live under {prefix} inside the sandbox workspace"
        ));
    }
    if path.contains('\\') || path.ends_with('/') {
        return Err(format!(
            "artifact path {path:?} must be a plain file path inside the sandbox workspace"
        ));
    }
    for segment in path.trim_start_matches('/').split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!(
                "artifact path {path:?} contains an unnormalized segment {segment:?}"
            ));
        }
    }
    Ok(())
}

/// Basename of a validated collect path (host file name).
fn artifact_basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Collect `--collect-artifact` files into the host out-dir
/// (TASK-239). Each file is downloaded with the hard cap and
/// published host-side via write-to-temp + rename; any failure
/// removes every file written by this call and reports the
/// typed [`ArtifactError`]. Returns envelope metadata
/// (`sandbox_path`, `name`, `bytes`) — never file content.
fn collect_artifacts(
    execd: &ExecdClient,
    sandbox_paths: &[String],
    out_dir: &Path,
    cap: u64,
) -> Result<Vec<Value>, ArtifactError> {
    let mut written: Vec<PathBuf> = Vec::new();
    let mut meta: Vec<Value> = Vec::new();
    let cleanup = |written: &[PathBuf]| {
        for p in written {
            let _ = std::fs::remove_file(p);
        }
    };
    for sandbox_path in sandbox_paths {
        let bytes = match execd.download_capped(sandbox_path, cap) {
            Ok(bytes) => bytes,
            Err(e) => {
                cleanup(&written);
                return Err(e);
            }
        };
        let name = artifact_basename(sandbox_path);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp = out_dir.join(format!(".{name}.tmp-{}-{nanos}", std::process::id()));
        let dest = out_dir.join(name);
        let write_result = std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, &dest));
        if let Err(e) = write_result {
            let _ = std::fs::remove_file(&tmp);
            cleanup(&written);
            return Err(ArtifactError::Transport(format!(
                "cannot write collected artifact {name}: {e}"
            )));
        }
        written.push(dest);
        meta.push(json!({
            "sandbox_path": sandbox_path,
            "name": name,
            "bytes": bytes.len(),
        }));
    }
    Ok(meta)
}

/// Short excerpt of a response body for error messages.
fn excerpt(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let flat: String = text.chars().take(300).collect();
    flat.replace(['\r', '\n'], " ")
}

/// OpenSandbox control-plane client (server API). The API key
/// header exists only here, host-side.
struct ControlClient {
    http: HttpClient,
    api_key: Option<String>,
}

impl ControlClient {
    fn headers(&self) -> Vec<(String, String)> {
        match &self.api_key {
            Some(key) => vec![("OPEN-SANDBOX-API-KEY".to_string(), key.clone())],
            None => Vec::new(),
        }
    }

    /// `GET /health` — the fail-closed availability probe.
    fn health(&self) -> Result<(), String> {
        let resp = self.http.request(
            "GET",
            "/health",
            &self.headers(),
            None,
            Duration::from_secs(2),
        )?;
        if resp.status == 200 {
            Ok(())
        } else {
            Err(format!(
                "provider health status {}: {}",
                resp.status,
                excerpt(&resp.body)
            ))
        }
    }

    /// `POST /sandboxes`; returns the sandbox id on 202.
    fn create_sandbox(&self, body: &Value, timeout: Duration) -> Result<String, String> {
        let bytes = serde_json::to_vec(body).map_err(|e| e.to_string())?;
        let mut headers = self.headers();
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
        let resp = self
            .http
            .request("POST", "/sandboxes", &headers, Some(&bytes), timeout)?;
        if resp.status != 202 {
            return Err(format!(
                "create sandbox status {}: {}",
                resp.status,
                excerpt(&resp.body)
            ));
        }
        resp.json()
            .and_then(|v| v.get("id").and_then(Value::as_str).map(str::to_string))
            .ok_or_else(|| {
                format!(
                    "create sandbox response without id: {}",
                    excerpt(&resp.body)
                )
            })
    }

    /// Current lifecycle state (`Running`, `Pending`, ...).
    fn sandbox_state(&self, id: &str) -> Result<String, String> {
        let resp = self.http.request(
            "GET",
            &format!("/sandboxes/{id}"),
            &self.headers(),
            None,
            Duration::from_secs(5),
        )?;
        if resp.status != 200 {
            return Err(format!(
                "get sandbox status {}: {}",
                resp.status,
                excerpt(&resp.body)
            ));
        }
        Ok(resp
            .json()
            .and_then(|v| {
                v.get("status")
                    .and_then(|s| s.get("state"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default())
    }

    /// Poll until Running (or a terminal/failed state), bounded
    /// by `budget`. A fresh sandbox from a present local image
    /// reaches Running almost immediately (probed 2026-12-23).
    fn wait_running(&self, id: &str, budget: Duration) -> Result<(), String> {
        let deadline = Instant::now() + budget;
        loop {
            match self.sandbox_state(id) {
                Ok(state) if state.eq_ignore_ascii_case("Running") => return Ok(()),
                Ok(state) => {
                    if Instant::now() >= deadline {
                        return Err(format!(
                            "sandbox {id} not Running after {budget:?} (last state {state:?})"
                        ));
                    }
                }
                Err(e) => {
                    if Instant::now() >= deadline {
                        return Err(format!("sandbox {id} never became Running: {e}"));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Published execd endpoint: `(authority, extra headers)`.
    /// The endpoint string looks like `127.0.0.1:45030/proxy/44772`;
    /// probed execd answers at the authority root too, so the
    /// proxy path segment is dropped. Any returned headers stay
    /// host-side (they can carry endpoint credentials).
    fn execd_endpoint(&self, id: &str) -> Result<(String, Vec<(String, String)>), String> {
        let resp = self.http.request(
            "GET",
            &format!("/sandboxes/{id}/endpoints/{EXECD_PORT}"),
            &self.headers(),
            None,
            Duration::from_secs(5),
        )?;
        if resp.status != 200 {
            return Err(format!(
                "get endpoint status {}: {}",
                resp.status,
                excerpt(&resp.body)
            ));
        }
        let value = resp
            .json()
            .ok_or_else(|| format!("endpoint response not JSON: {}", excerpt(&resp.body)))?;
        let endpoint = value
            .get("endpoint")
            .and_then(Value::as_str)
            .ok_or("endpoint response without `endpoint`")?;
        let authority = endpoint.split('/').next().unwrap_or("").to_string();
        let mut headers = Vec::new();
        if let Some(map) = value.get("headers").and_then(Value::as_object) {
            for (name, val) in map {
                if let Some(text) = val.as_str() {
                    headers.push((name.clone(), text.to_string()));
                }
            }
        }
        Ok((authority, headers))
    }

    /// `DELETE /sandboxes/{id}` — best-effort (204 accepted
    /// while runtime cleanup continues server-side).
    fn delete_sandbox(&self, id: &str) {
        let _ = self.http.request(
            "DELETE",
            &format!("/sandboxes/{id}"),
            &self.headers(),
            None,
            Duration::from_secs(10),
        );
    }
}

/// execd client (in-sandbox agent API) over the published
/// endpoint. All requests are host-side.
#[derive(Clone)]
struct ExecdClient {
    http: HttpClient,
    headers: Vec<(String, String)>,
}

impl ExecdClient {
    /// Upload one file via `POST /files/upload` (multipart with
    /// a `metadata` JSON part and a `file` part — the exact
    /// shape the Python SDK sends; parent dirs are created by
    /// execd, probed 2026-12-23). Parent dirs being implicit is
    /// what lets every bridge write land in a fresh sandbox.
    fn upload(&self, path: &str, content: &[u8], content_type: &str) -> Result<(), String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let boundary = format!("task189{:x}{:x}", std::process::id(), nanos);
        let metadata = json!({ "path": path }).to_string();
        let mut body: Vec<u8> = Vec::new();
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"metadata\"; filename=\"metadata\"\r\nContent-Type: application/json\r\n\r\n{metadata}\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{path}\"\r\nContent-Type: {content_type}\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(content);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let mut headers = self.headers.clone();
        headers.push((
            "Content-Type".to_string(),
            format!("multipart/form-data; boundary={boundary}"),
        ));
        let resp = self.http.request(
            "POST",
            "/files/upload",
            &headers,
            Some(&body),
            Duration::from_secs(15),
        )?;
        if resp.status == 200 {
            Ok(())
        } else {
            Err(format!(
                "upload {path} status {}: {}",
                resp.status,
                excerpt(&resp.body)
            ))
        }
    }

    /// Names of files directly inside `dir` (`GET /directories/list`).
    fn list_files(&self, dir: &str) -> Result<Vec<String>, String> {
        let path = format!("/directories/list?path={}&depth=1", url_encode(dir));
        let resp = self
            .http
            .request("GET", &path, &self.headers, None, Duration::from_secs(5))?;
        if resp.status != 200 {
            return Err(format!(
                "list {dir} status {}: {}",
                resp.status,
                excerpt(&resp.body)
            ));
        }
        let value = resp
            .json()
            .ok_or_else(|| format!("list {dir} response not JSON"))?;
        let mut names = Vec::new();
        if let Some(items) = value.as_array() {
            for item in items {
                if item.get("type").and_then(Value::as_str) == Some("file") {
                    if let Some(p) = item.get("path").and_then(Value::as_str) {
                        if let Some(name) = p.rsplit('/').next() {
                            names.push(name.to_string());
                        }
                    }
                }
            }
        }
        Ok(names)
    }

    /// File bytes (`GET /files/download?path=...`).
    fn download(&self, path: &str) -> Result<Vec<u8>, String> {
        let req = format!("/files/download?path={}", url_encode(path));
        let resp = self
            .http
            .request("GET", &req, &self.headers, None, Duration::from_secs(5))?;
        if resp.status == 200 {
            Ok(resp.body)
        } else {
            Err(format!(
                "download {path} status {}: {}",
                resp.status,
                excerpt(&resp.body)
            ))
        }
    }

    /// File bytes with a hard cap (`GET /files/download?path=...`,
    /// TASK-239): the transfer aborts as soon as the body passes
    /// `cap` bytes — an over-limit artifact is never silently
    /// truncated and never buffered whole on the host.
    fn download_capped(&self, path: &str, cap: u64) -> Result<Vec<u8>, ArtifactError> {
        let req = format!("/files/download?path={}", url_encode(path));
        let cap_usize = usize::try_from(cap).unwrap_or(usize::MAX);
        let mut stream = self
            .http
            .connect(Duration::from_secs(15))
            .map_err(ArtifactError::Transport)?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
        let mut head = format!(
            "GET {req} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            self.http.authority
        );
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        stream
            .write_all(head.as_bytes())
            .map_err(|e| ArtifactError::Transport(format!("write download request: {e}")))?;
        let _ = stream.flush();
        let mut reader = BufReader::new(stream);
        let mut status_line = String::new();
        reader
            .read_line(&mut status_line)
            .map_err(|e| ArtifactError::Transport(format!("read download status: {e}")))?;
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let mut resp_headers: Vec<(String, String)> = Vec::new();
        loop {
            let mut line = String::new();
            let n = reader
                .read_line(&mut line)
                .map_err(|e| ArtifactError::Transport(format!("read download headers: {e}")))?;
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if n == 0 || trimmed.is_empty() {
                break;
            }
            if let Some((name, value)) = trimmed.split_once(':') {
                resp_headers.push((name.trim().to_string(), value.trim().to_string()));
            }
        }
        if status != 200 {
            return Err(ArtifactError::Status(format!(
                "download {path} status {status}"
            )));
        }
        read_body_capped(&mut reader, &resp_headers, cap_usize).map_err(|e| match e {
            BodyReadError::OverLimit => ArtifactError::OverLimit(cap),
            BodyReadError::Transport(msg) => ArtifactError::Transport(msg),
        })
    }

    /// Interrupt a running command (`DELETE /command?id=...`).
    fn interrupt(&self, execution_id: &str) {
        let req = format!("/command?id={}", url_encode(execution_id));
        let _ = self
            .http
            .request("DELETE", &req, &self.headers, None, Duration::from_secs(5));
    }

    /// `(running, exit_code)` from `GET /command/status/{id}`.
    fn command_status(&self, execution_id: &str) -> Option<(bool, Option<i32>)> {
        let resp = self
            .http
            .request(
                "GET",
                &format!("/command/status/{execution_id}"),
                &self.headers,
                None,
                Duration::from_secs(5),
            )
            .ok()?;
        if resp.status != 200 {
            return None;
        }
        let value = resp.json()?;
        let running = value
            .get("running")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let exit_code = value
            .get("exit_code")
            .and_then(Value::as_i64)
            .map(|n| n as i32);
        Some((running, exit_code))
    }
}

/// JS shim uploaded into the sandbox and injected with
/// `node --import`. It owns the file bridge and exposes the
/// typed `mcp` global; calls are serialized so request/response
/// files pair by sequence number. Requests land by write-to-tmp
/// + rename (atomic visibility); responses are parsed before
/// unlinking, with a short retry in case a read raced the host
/// upload. It never writes to stdout/stderr.
const SHIM_SOURCE: &str = r##"
import {
  mkdirSync,
  readFileSync,
  renameSync,
  unlinkSync,
  writeFileSync,
} from "node:fs";

const bridgeDir = process.env.EDITOR_CODEMODE_BRIDGE_DIR;
if (!bridgeDir) {
  throw new Error("codemode shim: EDITOR_CODEMODE_BRIDGE_DIR is not set");
}
const inDir = bridgeDir + "/in";
const outDir = bridgeDir + "/out";
mkdirSync(inDir, { recursive: true });
mkdirSync(outDir, { recursive: true });

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
let seq = 0;

async function requestOnce(tool, args) {
  seq += 1;
  const name = String(seq).padStart(6, "0") + ".json";
  const tmpPath = inDir + "/" + name + ".tmp";
  const reqPath = inDir + "/" + name;
  const resPath = outDir + "/" + name;
  writeFileSync(tmpPath, JSON.stringify({ tool, args }) + "\n");
  renameSync(tmpPath, reqPath);
  // Timers are ref'd by default, so this wait keeps the process
  // alive exactly while a call is in flight — and never after.
  for (;;) {
    let text;
    try {
      text = readFileSync(resPath, "utf8");
    } catch {
      await sleep(10);
      continue;
    }
    try {
      const parsed = JSON.parse(text);
      try { unlinkSync(resPath); } catch {}
      try { unlinkSync(reqPath); } catch {}
      return parsed;
    } catch {
      // Partial visibility of the host upload; retry briefly.
      await sleep(10);
    }
  }
}

let chain = Promise.resolve();
function call(tool, args = {}) {
  const run = chain.then(async () => {
    const response = await requestOnce(tool, args);
    if (!response.ok) {
      // TASK-605: bridge errors are structured — either a plain
      // {code, message} or a whole game-operation envelope whose
      // {code, message, diagnostics} nest under `error`. Surface
      // the innermost code/message and keep the full payload
      // (diagnostics, identity, next_action) on the Error.
      const failure = response.error ?? {};
      const inner = failure.error ?? failure;
      const error = new Error(inner.message ?? failure.message ?? "bridge error");
      error.code = inner.code ?? failure.code ?? "transport";
      error.tool = tool;
      error.diagnostics = inner.diagnostics ?? failure.diagnostics ?? [];
      if (failure.identity) error.identity = failure.identity;
      if (failure.next_action) error.nextAction = failure.next_action;
      error.envelope = failure;
      throw error;
    }
    return response.result;
  });
  chain = run.catch(() => {});
  return run;
}

globalThis.mcp = {
  call,
  discover: (args = {}) => call("discover", args),
  describe: (id) => call("describe", { id }),
  inspect: (args) => call("inspect", args),
  sceneCreate: (args) => call("scene.create", args),
  sceneSave: (args) => call("scene.save", args),
  sceneGet: (path) => call("scene.get", { path }),
  sceneList: (args = {}) => call("scene.list", args),
  lensList: (args = {}) => call("lens.list", args),
  lensQuery: (args) => call("lens.query", args),
  // TASK-588 typed game operations (TASK-587 envelope verbatim):
  // compose plan/build/export/verify in one execution; results
  // carry references (identity.build_id, tar path) only — build
  // bytes never travel through the bridge into this context.
  gamePlan: (args = {}) => call("game.plan", args),
  gameBuild: (args) => call("game.build", args),
  gamePlay: (args) => call("game.play", args),
  gameStop: (args = {}) => call("game.stop", args),
  gameStatus: (args = {}) => call("game.status", args),
  gameCancel: (args = {}) => call("game.cancel", args),
  gameExport: (args) => call("game.export", args),
  gameVerify: (args) => call("game.verify", args),
};
"##;

/// Bridge-side path confinement: `path`/`prefix`/`logical_path`/
/// `from_path` arguments must be relative and free of `..`
/// segments. The MCP store/server repeats this check underneath
/// (`from_path` is additionally confined to the project dir by
/// the MCP server); denying here keeps escapes out of the wire.
fn path_violation(args: &serde_json::Map<String, Value>) -> Option<String> {
    // TASK-588: game path arguments follow the same rule — a
    // sandboxed program names only relative paths (the MCP server
    // resolves `template`/`ops_dir` inside the project and
    // outputs beside it, and re-checks underneath this bridge).
    for key in [
        "path",
        "prefix",
        "logical_path",
        "from_path",
        "template",
        "out_dir",
        "build_dir",
        "tar",
        "out",
        "ops_dir",
        "progress_file",
    ] {
        if let Some(Value::String(text)) = args.get(key) {
            let absolute = text.starts_with('/') || text.starts_with('\\');
            let escapes = text.split('/').any(|segment| segment == "..");
            if absolute || escapes {
                return Some(format!("argument `{key}` escapes the project dir: {text}"));
            }
        }
    }
    None
}

/// Handle one bridge request (already counted by the caller):
/// enforce allowlist, path confinement and the call budget,
/// then forward to the trusted MCP server. Returns the response
/// value to upload back into the sandbox.
fn bridge_handle(
    request: &Value,
    client: &mut McpClient,
    shared: &Shared,
    allowlist: &HashSet<String>,
    max_calls: u64,
) -> Value {
    let tool = request.get("tool").and_then(Value::as_str).unwrap_or("");
    let args = request.get("args").cloned().unwrap_or(Value::Null);
    let error_response = |code: &str, message: String| json!({ "ok": false, "error": { "code": code, "message": message } });
    if !allowlist.contains(tool) {
        shared.denied_calls.fetch_add(1, Ordering::SeqCst);
        return error_response(
            "denied",
            format!("tool `{tool}` is not in the Code Mode allowlist"),
        );
    }
    if let Some(args_map) = args.as_object() {
        if let Some(message) = path_violation(args_map) {
            shared.denied_calls.fetch_add(1, Ordering::SeqCst);
            return error_response("denied_path", message);
        }
    }
    if shared.forwarded_calls.load(Ordering::SeqCst) >= max_calls {
        shared.call_limit_hit.store(true, Ordering::SeqCst);
        return error_response(
            "call_limit",
            format!("Code Mode call budget of {max_calls} exhausted"),
        );
    }
    shared.forwarded_calls.fetch_add(1, Ordering::SeqCst);
    {
        let mut used = shared.tools_used.lock().expect("tools_used lock");
        if !used.iter().any(|t| t == tool) {
            used.push(tool.to_string());
        }
    }
    // The MCP server is a trusted local child; give an in-flight
    // call the remaining budget plus a grace tail, never forever.
    let timeout = shared.remaining() + Duration::from_secs(2);
    match client.call_tool(tool, &args, timeout) {
        Ok(result) => json!({ "ok": true, "result": result }),
        // TASK-605: forward the structured error unflattened
        // (semantic `{code, message}` or a whole game failure
        // envelope with identity/diagnostics), so the sandbox
        // shim and data-plan records keep the same causes the
        // MCP surface reported.
        Err(failure) => json!({ "ok": false, "error": failure }),
    }
}

/// Output state fed by the SSE pump thread: byte counters, the
/// bounded tails, the execution id (from the `init` event) and
/// the terminal error event, when execd sent one.
struct PumpState {
    stdout_bytes: AtomicU64,
    stderr_bytes: AtomicU64,
    stdout_tail: Mutex<Vec<u8>>,
    stderr_tail: Mutex<Vec<u8>>,
    execution_id: Mutex<Option<String>>,
    /// `(ename, exit_code)` from the execd `error` event.
    exec_error: Mutex<Option<(String, i32)>>,
    stream_done: AtomicBool,
}

impl PumpState {
    fn new() -> Self {
        Self {
            stdout_bytes: AtomicU64::new(0),
            stderr_bytes: AtomicU64::new(0),
            stdout_tail: Mutex::new(Vec::new()),
            stderr_tail: Mutex::new(Vec::new()),
            execution_id: Mutex::new(None),
            exec_error: Mutex::new(None),
            stream_done: AtomicBool::new(false),
        }
    }

    fn push(&self, is_stderr: bool, text: &str) {
        let bytes = text.as_bytes();
        let (counter, tail) = if is_stderr {
            (&self.stderr_bytes, &self.stderr_tail)
        } else {
            (&self.stdout_bytes, &self.stdout_tail)
        };
        counter.fetch_add(bytes.len() as u64, Ordering::SeqCst);
        let mut tail = tail.lock().expect("tail lock");
        tail.extend_from_slice(bytes);
        if tail.len() > TAIL_BYTES {
            let excess = tail.len() - TAIL_BYTES;
            tail.drain(..excess);
        }
    }
}

/// Pump one execd command stream (`POST /command`, SSE): parse
/// each bare-JSON event line (a `data:` prefix is tolerated),
/// count stdout/stderr bytes, retain bounded tails, and record
/// the execution id + terminal error. Runs to EOF; execd closes
/// the stream when the command ends or is interrupted (probed
/// 2026-12-23). The socket read timeout is generous because the
/// execd-side command timeout is the backstop that guarantees
/// the stream ends.
fn pump_command_stream(
    execd: ExecdClient,
    argv: Vec<String>,
    cwd: &str,
    timeout_ms: u64,
    bridge_dir: &str,
    pump: Arc<PumpState>,
) {
    let result = (|| -> Result<(), String> {
        let mut stream = execd
            .http
            .connect(Duration::from_secs(5))
            .map_err(|e| format!("connect execd: {e}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3600)));
        let payload = json!({
            "argv": argv,
            "cwd": cwd,
            "background": false,
            "timeout": timeout_ms,
            "envs": { "EDITOR_CODEMODE_BRIDGE_DIR": bridge_dir },
        });
        let body = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
        let mut head = format!(
            "POST /command HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
            execd.http.authority,
            body.len()
        );
        for (name, value) in &execd.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        stream
            .write_all(head.as_bytes())
            .and_then(|()| stream.write_all(&body))
            .map_err(|e| format!("write command request: {e}"))?;
        let _ = stream.flush();
        let mut reader = BufReader::new(stream);
        // Status line + headers first.
        let mut status_line = String::new();
        reader
            .read_line(&mut status_line)
            .map_err(|e| format!("read command status: {e}"))?;
        if !status_line.contains(" 200") {
            return Err(format!("command status line: {}", status_line.trim()));
        }
        loop {
            let mut line = String::new();
            let n = reader
                .read_line(&mut line)
                .map_err(|e| format!("read command event: {e}"))?;
            if n == 0 {
                break;
            }
            let trimmed = line.trim();
            let trimmed = trimmed.strip_prefix("data:").unwrap_or(trimmed).trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(event) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            match event.get("type").and_then(Value::as_str) {
                Some("init") => {
                    if let Some(id) = event.get("text").and_then(Value::as_str) {
                        *pump.execution_id.lock().expect("execution id lock") =
                            Some(id.to_string());
                    }
                }
                Some("stdout") => {
                    if let Some(text) = event.get("text").and_then(Value::as_str) {
                        pump.push(false, text);
                    }
                }
                Some("stderr") => {
                    if let Some(text) = event.get("text").and_then(Value::as_str) {
                        pump.push(true, text);
                    }
                }
                Some("error") => {
                    let ename = event
                        .get("error")
                        .and_then(|e| e.get("ename"))
                        .and_then(Value::as_str)
                        .unwrap_or("CommandExecError")
                        .to_string();
                    let code = event
                        .get("error")
                        .and_then(|e| e.get("exit_code"))
                        .and_then(Value::as_i64)
                        .unwrap_or(-1) as i32;
                    *pump.exec_error.lock().expect("exec error lock") = Some((ename, code));
                }
                _ => {}
            }
        }
        Ok(())
    })();
    if let Err(message) = result {
        let mut slot = pump.exec_error.lock().expect("exec error lock");
        if slot.is_none() {
            *slot = Some(("TransportError".to_string(), -1));
            eprintln!("editor-code-mode: command stream: {message}");
        }
    }
    pump.stream_done.store(true, Ordering::SeqCst);
}

/// Build the result envelope printed on stdout.
#[allow(clippy::too_many_arguments)]
fn envelope(
    outcome: &str,
    exit_code: Option<i32>,
    duration_ms: u128,
    sandbox_id: Option<&str>,
    execution_id: Option<&str>,
    shared: &Shared,
    pump: &PumpState,
    allowlist: &HashSet<String>,
    cli: &Cli,
    provider_url: Option<&str>,
    error: Option<String>,
    artifacts: &[Value],
) -> Value {
    let mut sorted_allowlist: Vec<&String> = allowlist.iter().collect();
    sorted_allowlist.sort();
    let stdout_bytes = pump.stdout_bytes.load(Ordering::SeqCst);
    let stderr_bytes = pump.stderr_bytes.load(Ordering::SeqCst);
    let stdout_tail = pump.stdout_tail.lock().expect("tail lock");
    let stderr_tail = pump.stderr_tail.lock().expect("tail lock");
    let mut out = json!({
        "ok": outcome == "completed" && exit_code == Some(0),
        "outcome": outcome,
        "exit_code": exit_code,
        "duration_ms": duration_ms,
        // No host pid exists any more: the program runs in the
        // sandbox. Kept (null) so envelope consumers keep a
        // stable shape; sandbox/execution ids carry identity.
        "program_pid": null,
        "provider": "opensandbox",
        "provider_url": provider_url,
        "sandbox_id": sandbox_id,
        "execution_id": execution_id,
        "mcp_calls": shared.forwarded_calls.load(Ordering::SeqCst),
        "denied_calls": shared.denied_calls.load(Ordering::SeqCst),
        "payload_bytes": shared.payload_bytes.load(Ordering::SeqCst),
        "stdout_bytes": stdout_bytes,
        "stderr_bytes": stderr_bytes,
        // Diagnostic logs only (bounded tails). Artifact bytes
        // NEVER travel here (TASK-239): they are collected over
        // the execd file API and listed (metadata only) under
        // `artifacts`.
        "stdout_tail": String::from_utf8_lossy(&stdout_tail),
        "artifacts": artifacts,
        "stderr_tail": String::from_utf8_lossy(&stderr_tail),
        "stdout_truncated": stdout_bytes as usize > stdout_tail.len(),
        "tools_used": shared.tools_used.lock().expect("tools_used lock").clone(),
        "allowlist": sorted_allowlist,
        // TASK-305: whether the trusted-program opt-in widened the
        // default allowlist to external-write tools. (With explicit
        // `--allow-tool` naming this stays the flag value; the
        // effective `allowlist` above is the authority either way.)
        "allow_external_write": cli.allow_external_write,
        "limits": {
            "timeout_ms": cli.timeout_ms,
            "max_calls": cli.max_calls,
            "max_output_bytes": cli.max_output_bytes,
            "sandbox_cpu": cli.sandbox_cpu,
            "sandbox_memory": cli.sandbox_memory,
            "sandbox_image": cli.opensandbox_image,
        },
    });
    if let Some(error) = error {
        out["error"] = json!(error);
    }
    out
}

/// Process exit code per outcome (documented in the module header).
fn exit_code_for(outcome: &str) -> u8 {
    match outcome {
        "completed" => 0,
        "program_error" => 4,
        "timeout" => 5,
        "output_limit" => 6,
        "call_limit" => 7,
        "provider_unavailable" => 9,
        "artifact_limit" => 10,
        "artifact_error" => 11,
        _ => 8,
    }
}

/// One bridge poll: list pending request files, answer each new
/// one (allowlist/budgets/MCP), and upload the response file.
/// Download/bridge/upload failures skip that file this round;
/// the supervision loop owns every kill decision.
#[allow(clippy::too_many_arguments)]
fn poll_bridge(
    execd: &ExecdClient,
    client: &mut McpClient,
    shared: &Shared,
    allowlist: &HashSet<String>,
    max_calls: u64,
    seen: &mut HashSet<String>,
) {
    let Ok(mut names) = execd.list_files(&format!("{BRIDGE_DIR}/in")) else {
        return;
    };
    names.retain(|n| n.ends_with(".json") && !seen.contains(n));
    names.sort();
    for name in names {
        seen.insert(name.clone());
        let req_path = format!("{BRIDGE_DIR}/in/{name}");
        let Ok(bytes) = execd.download(&req_path) else {
            continue;
        };
        shared
            .payload_bytes
            .fetch_add(bytes.len() as u64, Ordering::SeqCst);
        let request: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));
        let response = bridge_handle(&request, client, shared, allowlist, max_calls);
        let mut line = serde_json::to_string(&response).unwrap_or_default();
        line.push('\n');
        shared
            .payload_bytes
            .fetch_add(line.len() as u64, Ordering::SeqCst);
        let _ = execd.upload(
            &format!("{BRIDGE_DIR}/out/{name}"),
            line.as_bytes(),
            "application/json",
        );
    }
}

/// Interrupt the running command once its execution id is known
/// (the SSE `init` event normally lands immediately). Bounded:
/// the execd-side command timeout is the backstop kill.
fn interrupt_when_known(execd: &ExecdClient, pump: &PumpState) {
    for _ in 0..100 {
        if let Some(id) = pump.execution_id.lock().expect("execution id lock").clone() {
            execd.interrupt(&id);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Fail-closed provider gate (TASK-189): build the control
/// client and probe `/health`. `Err` carries the exact
/// `provider_unavailable` message; nothing was executed.
fn open_provider(
    provider: Result<ProviderConfig, String>,
) -> Result<(ProviderConfig, ControlClient), String> {
    let cfg = match provider {
        Ok(cfg) => cfg,
        Err(message) => return Err(message),
    };
    let control = match HttpClient::from_base(&cfg.url) {
        Ok(http) => ControlClient {
            http,
            api_key: cfg.api_key.clone(),
        },
        Err(message) => return Err(message),
    };
    if let Err(message) = control.health() {
        return Err(format!(
            "OpenSandbox provider unavailable at {}: {message}; nothing was executed",
            cfg.url
        ));
    }
    Ok((cfg, control))
}

/// Validate the artifact collection contract (TASK-239)
/// before anything is spawned, and create the out dir.
/// `Err` carries the exact `setup_error` message.
fn validate_artifact_contract(cli: &Cli) -> Result<(), String> {
    if cli.collect_artifact.is_empty() {
        return Ok(());
    }
    let _out_dir = cli
        .artifact_out_dir
        .as_ref()
        .ok_or_else(|| "--collect-artifact requires --artifact-out-dir".to_string())?;
    let mut names: HashSet<&str> = HashSet::new();
    for path in &cli.collect_artifact {
        validate_collect_path(path)?;
        let name = artifact_basename(path);
        if !names.insert(name) {
            return Err(format!(
                "duplicate artifact basename {name:?} in --collect-artifact"
            ));
        }
    }
    std::fs::create_dir_all(cli.artifact_out_dir.as_deref().expect("validated")).map_err(|e| {
        format!(
            "cannot create artifact out dir {}: {e}",
            cli.artifact_out_dir
                .as_deref()
                .expect("validated")
                .display()
        )
    })
}

/// Read the program file under the size cap. `Err` carries
/// the exact `setup_error` message.
fn read_program_bytes(cli: &Cli) -> Result<Vec<u8>, String> {
    // The `execution_input` group guarantees exactly one of
    // `--plan`/`--program`; the plan path returns before here.
    let program = cli
        .program
        .as_deref()
        .expect("program mode guarantees --program (clap group)");
    match std::fs::read(program) {
        Ok(bytes) if (bytes.len() as u64) <= MAX_PROGRAM_BYTES => Ok(bytes),
        Ok(bytes) => Err(format!(
            "program is {} bytes, over the {MAX_PROGRAM_BYTES} byte limit",
            bytes.len()
        )),
        Err(e) => Err(format!("cannot read program {}: {e}", program.display())),
    }
}

/// Create + canonicalize the project dir. `Err` carries
/// the exact `setup_error` message.
fn resolve_project_dir(cli: &Cli) -> Result<PathBuf, String> {
    std::fs::create_dir_all(&cli.project_dir)
        .and_then(|()| std::fs::canonicalize(&cli.project_dir))
        .map_err(|e| format!("project dir {}: {e}", cli.project_dir.display()))
}

/// TASK-588: MCP server `--allow-game-*` flags granted for
/// exactly the game verbs present in `allowlist` (pure,
/// unit-tested; the bridge allowlist above is checked first).
fn game_permission_flags(allowlist: &HashSet<String>) -> Vec<&'static str> {
    let mut flags = Vec::new();
    if allowlist.contains("game.build") {
        flags.push("--allow-game-build");
    }
    if allowlist.contains("game.play") {
        flags.push("--allow-game-play");
    }
    if allowlist.contains("game.stop") {
        flags.push("--allow-game-stop");
    }
    if allowlist.contains("game.cancel") {
        flags.push("--allow-game-cancel");
    }
    if allowlist.contains("game.export") {
        flags.push("--allow-game-export");
    }
    flags
}

/// Spawn + handshake the trusted MCP server. `Err` carries
/// the exact `setup_error` message.
fn spawn_mcp_client(
    cli: &Cli,
    project_dir: &Path,
    allowlist: &HashSet<String>,
) -> Result<McpClient, String> {
    let mcp_server = resolve_mcp_server(&cli.mcp_server);
    // TASK-588: the per-program allowlist is also the server's
    // separate game-permission grant set — the trusted MCP child
    // only receives the `--allow-game-*` flags for verbs this
    // program was explicitly allowed to call, so the bridge and
    // the server enforce the same per-operation permissions.
    let game_flags = game_permission_flags(allowlist);
    let mut client = McpClient::spawn(&mcp_server, project_dir, &game_flags)?;
    client.handshake()?;
    Ok(client)
}

/// Create the fresh run sandbox and its execd client.
/// Post-create failures delete the sandbox exactly once
/// (as before) and report `Some(id)`; create failures
/// report `None`. `Err` carries the exact message.
fn create_run_sandbox(
    control: &ControlClient,
    cfg: &ProviderConfig,
    cli: &Cli,
) -> Result<(String, ExecdClient), (Option<String>, String)> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let run_tag = format!("{}-{nanos}", std::process::id());
    let sandbox_ttl_secs = ((cli.timeout_ms + 999) / 1000).max(60) + 60;
    let create_body = json!({
        "image": { "uri": cfg.image.clone() },
        "entrypoint": ["tail", "-f", "/dev/null"],
        "timeout": sandbox_ttl_secs,
        "resourceLimits": { "cpu": cfg.cpu.clone(), "memory": cfg.memory.clone() },
        "networkPolicy": { "defaultAction": "deny", "egress": [] },
        "env": {},
        "metadata": { "app": "editor-code-mode", "run": run_tag },
    });
    let sandbox_id = match control.create_sandbox(&create_body, Duration::from_secs(30)) {
        Ok(id) => id,
        Err(message) => {
            return Err((
                None,
                format!("create sandbox via provider at {}: {message}", cfg.url),
            ));
        }
    };
    // From here on the sandbox MUST be deleted on every path out.
    if let Err(message) = control.wait_running(&sandbox_id, Duration::from_secs(30)) {
        control.delete_sandbox(&sandbox_id);
        return Err((Some(sandbox_id), message));
    }
    let (authority, execd_headers) = match control.execd_endpoint(&sandbox_id) {
        Ok(pair) => pair,
        Err(message) => {
            control.delete_sandbox(&sandbox_id);
            return Err((Some(sandbox_id), message));
        }
    };
    let execd = match HttpClient::from_base(&authority) {
        Ok(http) => ExecdClient {
            http,
            headers: execd_headers,
        },
        Err(message) => {
            control.delete_sandbox(&sandbox_id);
            return Err((Some(sandbox_id), message));
        }
    };
    Ok((sandbox_id, execd))
}

/// Build and upload the program + shim + manifest set.
/// Returns the in-sandbox program path. `Err` carries the
/// exact `setup_error` message (caller deletes sandbox).
fn stage_program_files(
    cli: &Cli,
    program_bytes: Vec<u8>,
    execd: &ExecdClient,
) -> Result<String, String> {
    let mut uploads: Vec<(String, Vec<u8>, &'static str)> = Vec::new();
    let program_sandbox_path = if let Some(bundle_dir) = &cli.bundle_dir {
        let files = match collect_bundle(bundle_dir) {
            Ok(files) => files,
            Err(message) => return Err(message),
        };
        for (relative, content) in files {
            uploads.push((
                format!("{WORK_DIR}/bundle/{relative}"),
                content,
                "text/javascript; charset=utf-8",
            ));
        }
        let program_name = cli
            .program
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "program.js".to_string());
        format!("{WORK_DIR}/bundle/{program_name}")
    } else {
        uploads.push((
            format!("{WORK_DIR}/program.js"),
            program_bytes,
            "text/javascript; charset=utf-8",
        ));
        format!("{WORK_DIR}/program.js")
    };
    uploads.push((
        format!("{WORK_DIR}/codemode-shim.mjs"),
        SHIM_SOURCE.as_bytes().to_vec(),
        "text/javascript; charset=utf-8",
    ));
    uploads.push((
        format!("{WORK_DIR}/package.json"),
        b"{\"type\":\"module\"}\n".to_vec(),
        "application/json",
    ));
    for (path, content, content_type) in &uploads {
        if let Err(message) = execd.upload(path, content, content_type) {
            return Err(message);
        }
    }
    Ok(program_sandbox_path)
}

/// Supervision loop: answer bridge requests while the
/// command stream lives; first tripped budget wins.
fn supervise_until_done(
    execd: &ExecdClient,
    client: &mut McpClient,
    shared: &Shared,
    pump: &PumpState,
    allowlist: &HashSet<String>,
    cli: &Cli,
) -> Option<&'static str> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut last_poll = Instant::now();
    let mut kill_reason: Option<&'static str> = None;
    loop {
        if pump.stream_done.load(Ordering::SeqCst) {
            break;
        }
        if last_poll.elapsed() >= Duration::from_millis(15) {
            poll_bridge(execd, client, shared, allowlist, cli.max_calls, &mut seen);
            last_poll = Instant::now();
        }
        let reason = if Instant::now() >= shared.deadline_now() {
            Some("timeout")
        } else if pump.stdout_bytes.load(Ordering::SeqCst) > cli.max_output_bytes
            || pump.stderr_bytes.load(Ordering::SeqCst) > cli.max_output_bytes
        {
            Some("output_limit")
        } else if shared.call_limit_hit.load(Ordering::SeqCst) {
            Some("call_limit")
        } else {
            None
        };
        if let Some(reason) = reason {
            kill_reason = Some(reason);
            interrupt_when_known(execd, pump);
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    kill_reason
}

/// Bounded poll for the terminal exit status (the SSE
/// error event is the fallback in the caller).
fn poll_terminal_status(execd: &ExecdClient, execution_id: &Option<String>) -> Option<i32> {
    let mut status_exit: Option<i32> = None;
    if let Some(id) = &execution_id {
        let poll_deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match execd.command_status(id) {
                Some((false, code)) => {
                    status_exit = code;
                    break;
                }
                _ => {
                    if Instant::now() >= poll_deadline {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
    status_exit
}

/// Terminal outcome from kill reason, exit status, execd
/// error and byte/call flags (post-exit precedence as in
/// TASK-177, verbatim).
fn determine_outcome(
    kill_reason: Option<&'static str>,
    status_exit: Option<i32>,
    exec_error: &Option<(String, i32)>,
    stdout_bytes: u64,
    stderr_bytes: u64,
    cli: &Cli,
    shared: &Shared,
) -> (&'static str, Option<i32>, Option<String>) {
    match kill_reason {
        Some("timeout") => (
            "timeout",
            None,
            Some(format!(
                "program exceeded the {}ms timeout; sandbox command interrupted",
                cli.timeout_ms
            )),
        ),
        Some("output_limit") => (
            "output_limit",
            None,
            Some(
                "program output exceeded the per-stream byte cap; sandbox command interrupted"
                    .to_string(),
            ),
        ),
        Some("call_limit") => (
            "call_limit",
            None,
            Some(format!(
                "program exceeded the {}-call budget; sandbox command interrupted",
                cli.max_calls
            )),
        ),
        Some(_) => (
            "program_error",
            None,
            Some("program killed by budget enforcement".to_string()),
        ),
        None if stdout_bytes > cli.max_output_bytes || stderr_bytes > cli.max_output_bytes => (
            "output_limit",
            None,
            Some("program output exceeded the per-stream byte cap".to_string()),
        ),
        None if shared.call_limit_hit.load(Ordering::SeqCst) => (
            "call_limit",
            None,
            Some(format!(
                "program exceeded the {}-call budget",
                cli.max_calls
            )),
        ),
        None => match (status_exit, &exec_error) {
            (Some(0), _) => ("completed", Some(0), None),
            (Some(c), _) => (
                "program_error",
                Some(c),
                Some(format!("program exited with status {c}")),
            ),
            (None, Some((name, c))) if *c >= 0 => {
                ("program_error", Some(*c), Some(format!("{name}: exit {c}")))
            }
            (None, Some((name, _))) => (
                "program_error",
                None,
                Some(format!("program terminated by execd: {name}")),
            ),
            (None, None) => (
                "program_error",
                None,
                Some("execd reported no exit status for the program".to_string()),
            ),
        },
    }
}

/// Artifact collection (TASK-239): only a completed
/// preliminary outcome collects; any failure downgrades
/// the outcome and keeps no artifact bytes.
fn collect_run_artifacts(
    cli: &Cli,
    execd: &ExecdClient,
    outcome: &'static str,
    code: Option<i32>,
    error: Option<String>,
) -> (&'static str, Option<i32>, Option<String>, Vec<Value>) {
    let mut artifacts: Vec<Value> = Vec::new();
    if outcome == "completed" && !cli.collect_artifact.is_empty() {
        let out_dir = cli
            .artifact_out_dir
            .as_deref()
            .expect("collection validated before sandbox creation");
        match collect_artifacts(
            execd,
            &cli.collect_artifact,
            out_dir,
            cli.max_artifact_bytes,
        ) {
            Ok(meta) => artifacts = meta,
            Err(ArtifactError::OverLimit(cap)) => {
                return (
                    "artifact_limit",
                    None,
                    Some(format!(
                        "collected artifact exceeds the hard transfer cap of {cap} bytes; \
                         transfer aborted, nothing kept, nothing published"
                    )),
                    Vec::new(),
                );
            }
            Err(e) => {
                return (
                    "artifact_error",
                    None,
                    Some(format!("artifact collection failed: {}", e.message())),
                    Vec::new(),
                );
            }
        }
    }
    (outcome, code, error, artifacts)
}

/// Run one composed program in an OpenSandbox sandbox under the
/// Code Mode budgets and return the envelope plus exit code.
/// Fail-closed: without a configured, reachable provider the
/// answer is `provider_unavailable` and nothing executes.
fn run(cli: Cli) -> (Value, u8) {
    // TASK-625: the data-plan path never reaches the provider
    // gate below — there is no caller code to isolate.
    if let Some(plan_path) = &cli.plan {
        let plan_path = plan_path.clone();
        return run_data_plan(&cli, &plan_path);
    }
    let allowlist: HashSet<String> = if cli.allow_tool.is_empty() {
        derived_allowlist(cli.allow_external_write)
    } else {
        cli.allow_tool.iter().cloned().collect()
    };
    let shared = Shared::new(cli.timeout_ms);
    let pump = Arc::new(PumpState::new());
    let provider = ProviderConfig::resolve(&cli);
    let provider_url = match &provider {
        Ok(cfg) => Some(cfg.url.clone()),
        Err(_) => None,
    };
    let finish = |outcome: &str,
                  code: Option<i32>,
                  duration_ms: u128,
                  sandbox_id: Option<&str>,
                  execution_id: Option<&str>,
                  error: Option<String>,
                  artifacts: &[Value]|
     -> (Value, u8) {
        let env = envelope(
            outcome,
            code,
            duration_ms,
            sandbox_id,
            execution_id,
            &shared,
            &pump,
            &allowlist,
            &cli,
            provider_url.as_deref(),
            error,
            artifacts,
        );
        (env, exit_code_for(outcome))
    };

    // FAIL-CLOSED GATE (TASK-189): no configured provider, or a
    // provider that does not answer /health, rejects the run
    // before the MCP server is spawned and before anything
    // executes anywhere. There is deliberately no host fallback.
    let (cfg, control) = match open_provider(provider) {
        Ok(pair) => pair,
        Err(message) => {
            return finish(
                "provider_unavailable",
                None,
                0,
                None,
                None,
                Some(message),
                &[],
            );
        }
    };

    // Artifact collection contract (TASK-239), validated before
    // anything is spawned: `--artifact-out-dir` is required, every
    // sandbox path must be normalized under the workspace, and
    // host basenames must be unique (they share one out-dir).
    if let Err(message) = validate_artifact_contract(&cli) {
        return finish("setup_error", None, 0, None, None, Some(message), &[]);
    }

    // Setup phase: every failure here is a `setup_error` envelope
    // with zeroed counters (nothing was forwarded or executed).
    let program_bytes = match read_program_bytes(&cli) {
        Ok(bytes) => bytes,
        Err(message) => {
            return finish("setup_error", None, 0, None, None, Some(message), &[]);
        }
    };
    let project_dir = match resolve_project_dir(&cli) {
        Ok(path) => path,
        Err(message) => {
            return finish("setup_error", None, 0, None, None, Some(message), &[]);
        }
    };

    // Trusted MCP server + handshake, still before any program runs.
    let mut client = match spawn_mcp_client(&cli, &project_dir, &allowlist) {
        Ok(client) => client,
        Err(message) => {
            return finish("setup_error", None, 0, None, None, Some(message), &[]);
        }
    };

    // Fresh sandbox for this run: declared hard limits, deny-all
    // egress, empty env (the entrypoint inherits only the image
    // defaults; the provider key never enters the sandbox).
    let (sandbox_id, execd) = match create_run_sandbox(&control, &cfg, &cli) {
        Ok(pair) => pair,
        Err((sandbox_id, message)) => {
            return finish(
                "setup_error",
                None,
                0,
                sandbox_id.as_deref(),
                None,
                Some(message),
                &[],
            );
        }
    };

    // Upload program + shim + module manifest. execd creates
    // parent directories (probed), so the bridge dirs appear
    // with the first response upload; the shim also mkdirs.
    // With `--bundle-dir` the caller's explicit files are
    // uploaded under `/work/bundle/` and the program runs from
    // the bundle root (generic staging for the generator
    // sandbox harness; TASK-625 removed the compiled-TS-SDK
    // bundle contract from this path).
    let program_sandbox_path = match stage_program_files(&cli, program_bytes, &execd) {
        Ok(path) => path,
        Err(message) => {
            control.delete_sandbox(&sandbox_id);
            return finish(
                "setup_error",
                None,
                0,
                Some(&sandbox_id),
                None,
                Some(message),
                &[],
            );
        }
    };

    // Launch the program inside the sandbox. The budget clock
    // (host deadline + execd command timeout) starts at launch:
    // sandbox creation/upload time is provider overhead, not
    // program execution, and must not eat a small budget before
    // the program's first instruction.
    shared.reset_deadline(cli.timeout_ms);
    let started = Instant::now();
    let argv = vec![
        "node".to_string(),
        "--import".to_string(),
        format!("file://{WORK_DIR}/codemode-shim.mjs"),
        program_sandbox_path,
    ];
    let cmd_timeout_ms = cli.timeout_ms;
    let pump_thread = {
        let pump = Arc::clone(&pump);
        let execd = execd.clone();
        std::thread::spawn(move || {
            pump_command_stream(execd, argv, WORK_DIR, cmd_timeout_ms, BRIDGE_DIR, pump)
        })
    };

    // Supervision loop (this thread owns the MCP client): keep
    // answering bridge requests while the command stream lives;
    // the first budget to trip interrupts the sandbox command.
    let kill_reason = supervise_until_done(&execd, &mut client, &shared, &pump, &allowlist, &cli);
    // execd closes the stream at command end/interrupt, and its
    // own timeout backstops the join: the pump always ends.
    let _ = pump_thread.join();
    let duration_ms = started.elapsed().as_millis();
    let execution_id = pump.execution_id.lock().expect("execution id lock").clone();

    // Terminal exit status (bounded poll; the SSE error event is
    // the fallback when status never converges).
    let status_exit = poll_terminal_status(&execd, &execution_id);
    let exec_error = pump.exec_error.lock().expect("exec error lock").clone();

    let stdout_bytes = pump.stdout_bytes.load(Ordering::SeqCst);
    let stderr_bytes = pump.stderr_bytes.load(Ordering::SeqCst);

    // Post-exit flag precedence (as in TASK-177): a tripped
    // budget is reported even if the program exited 0 first.
    let (outcome, code, error) = determine_outcome(
        kill_reason,
        status_exit,
        &exec_error,
        stdout_bytes,
        stderr_bytes,
        &cli,
        &shared,
    );

    // Artifact collection (TASK-239): only a completed
    // preliminary outcome collects, over the execd file API,
    // while the sandbox is still alive. Any collection failure
    // downgrades the outcome — the run is NOT completed and the
    // host keeps no artifact bytes. The sandbox dies with the
    // run on every path, after collection.
    let (outcome, code, error, artifacts) =
        collect_run_artifacts(&cli, &execd, outcome, code, error);
    control.delete_sandbox(&sandbox_id);
    finish(
        outcome,
        code,
        duration_ms,
        Some(&sandbox_id),
        execution_id.as_deref(),
        error,
        &artifacts,
    )
}

#[cfg(test)]
mod artifact_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn collect_paths_must_stay_inside_workspace() {
        assert!(validate_collect_path("/work/artifact.json").is_ok());
        assert!(validate_collect_path("/work/out/receipt.json").is_ok());
        for bad in [
            "/work/../etc/passwd",
            "/work/out/../../etc/passwd",
            "/etc/passwd",
            "relative/path.json",
            "/work/",
            "/work//artifact.json",
            "/work/./artifact.json",
            "/work\\artifact.json",
            "/work2/artifact.json",
        ] {
            assert!(validate_collect_path(bad).is_err(), "must reject {bad:?}");
        }
    }

    /// TASK-588: server game flags mirror the allowlist exactly
    /// — each mutating verb grants only its own flag.
    #[test]
    fn game_permission_flags_mirror_allowlist() {
        let none: HashSet<String> = HashSet::new();
        assert!(game_permission_flags(&none).is_empty());
        let composed: HashSet<String> = ["game.plan", "game.build", "game.export", "game.verify"]
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(
            game_permission_flags(&composed),
            vec!["--allow-game-build", "--allow-game-export"],
            "reads need no flag; play/stop/cancel stay ungranted"
        );
        let all: HashSet<String> = [
            "game.build",
            "game.play",
            "game.stop",
            "game.cancel",
            "game.export",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        assert_eq!(game_permission_flags(&all).len(), 5);
    }

    /// TASK-301: only loopback hosts may carry the provider
    /// key over plain http://; remote, wildcard, obfuscated,
    /// and userinfo-trick hosts are rejected (fail-closed).
    #[test]
    fn provider_url_loopback_gate() {
        for good in [
            "http://127.0.0.1:18089",
            "http://127.0.0.1",
            "http://127.5.0.9:8080/path",
            "http://[::1]:18089",
            "http://[0:0:0:0:0:0:0:1]:18089",
            "http://localhost:18089",
            "http://LOCALHOST:18089",
            "http://user@127.0.0.1:18089",
        ] {
            assert!(is_loopback_provider_url(good), "must accept {good:?}");
        }
        for bad in [
            "http://192.168.1.5:18089",
            "http://8.8.8.8:18089",
            "http://example.com:18089",
            "http://opensandbox.internal:18089",
            "http://0.0.0.0:18089",
            "http://[::]:18089",
            "http://[2001:db8::1]:18089",
            "http://2130706433:18089",
            "http://0x7f000001:18089",
            "http://0177.0.0.1:18089",
            "http://127.0.0.1@evil.example:18089",
            "http://::1:18089",
            "http://:18089",
            "http://",
            "https://127.0.0.1:18089",
            "http://localhost.:18089",
            "http://sub.localhost:18089",
        ] {
            assert!(!is_loopback_provider_url(bad), "must reject {bad:?}");
        }
    }

    /// TASK-330: the legacy argv key flag is detected in both
    /// spellings and rejected before clap runs; lookalike flags
    /// are not the legacy flag.
    #[test]
    fn legacy_api_key_flag_is_detected() {
        assert!(carries_legacy_api_key_flag([
            "editor-code-mode",
            "--opensandbox-api-key",
            "secret",
        ]));
        assert!(carries_legacy_api_key_flag([
            "editor-code-mode",
            "--opensandbox-api-key=secret",
        ]));
        assert!(!carries_legacy_api_key_flag([
            "editor-code-mode",
            "--opensandbox-url",
            "http://127.0.0.1:18089",
        ]));
        assert!(!carries_legacy_api_key_flag([
            "editor-code-mode",
            "--opensandbox-api-key-extra",
            "secret",
        ]));
    }

    #[test]
    fn capped_reader_aborts_over_limit_content_length() {
        let body = vec![7u8; 64];
        let mut reader = Cursor::new(body);
        let headers = vec![("Content-Length".to_string(), "64".to_string())];
        assert!(matches!(
            read_body_capped(&mut reader, &headers, 32),
            Err(BodyReadError::OverLimit)
        ));
        let mut reader = Cursor::new(vec![7u8; 64]);
        let out = read_body_capped(&mut reader, &headers, 64).unwrap();
        assert_eq!(out.len(), 64);
    }

    #[test]
    fn capped_reader_aborts_over_limit_chunked() {
        // One 10-byte chunk ("0123456789") + terminal chunk.
        let raw = b"a\r\n0123456789\r\n0\r\n\r\n".to_vec();
        let mut reader = Cursor::new(raw.clone());
        let headers = vec![("Transfer-Encoding".to_string(), "chunked".to_string())];
        assert!(matches!(
            read_body_capped(&mut reader, &headers, 4),
            Err(BodyReadError::OverLimit)
        ));
        let mut reader = Cursor::new(raw);
        let out = read_body_capped(&mut reader, &headers, 64).unwrap();
        assert_eq!(out, b"0123456789");
    }

    /// TASK-625: plan parsing assigns positional ids, rejects
    /// duplicates and statically rejects forward/unknown refs —
    /// a malformed plan fails before anything executes.
    #[test]
    fn data_plan_parse_validates_ids_and_refs() {
        let ok = br#"{"version":1,"steps":[
            {"tool":"game.plan","args":{"template":"tpl/player"}},
            {"id":"build","tool":"game.build",
             "args":{"expected_revision":"$step1.identity.revision"}}
        ]}"#;
        let steps = parse_data_plan(ok).unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].id, "step1", "omitted id gets positional id");
        assert_eq!(steps[1].id, "build");

        for (name, bad) in [
            (
                "duplicate id",
                br#"{"version":1,"steps":[
                    {"id":"a","tool":"x.a"},
                    {"id":"a","tool":"x.b"}]}"#
                    .as_slice(),
            ),
            (
                "forward ref",
                br#"{"version":1,"steps":[
                    {"id":"a","tool":"x.a","args":{"v":"$b.rev"}},
                    {"id":"b","tool":"x.b"}]}"#
                    .as_slice(),
            ),
            (
                "unknown ref",
                br#"{"version":1,"steps":[
                    {"id":"a","tool":"x.a","args":{"v":"$nope.rev"}}]}"#
                    .as_slice(),
            ),
            (
                "malformed ref",
                br#"{"version":1,"steps":[
                    {"id":"a","tool":"x.a","args":{"v":"$a..rev"}}]}"#
                    .as_slice(),
            ),
            (
                "wrong version",
                br#"{"version":2,"steps":[{"tool":"x.a"}]}"#.as_slice(),
            ),
            ("empty steps", br#"{"version":1,"steps":[]}"#.as_slice()),
            (
                "non-object args",
                br#"{"version":1,"steps":[{"tool":"x.a","args":[1]}]}"#.as_slice(),
            ),
        ] {
            assert!(
                parse_data_plan(bad).is_err(),
                "{name} plan must be rejected"
            );
        }
    }

    /// TASK-625: `$ref` resolution traverses objects and arrays,
    /// substitutes exact strings only, and fails loudly on a
    /// missing path (never a silent literal).
    #[test]
    fn data_plan_ref_resolution() {
        let mut results: HashMap<String, Value> = HashMap::new();
        results.insert(
            "plan".to_string(),
            json!({ "identity": { "revision": "rev-1" }, "items": ["a", "b"] }),
        );
        let args = json!({
            "expected_revision": "$plan.identity.revision",
            "second": "$plan.items.1",
            "literal": "plain $not-a-ref-at-start",
            "bare_dollar": "$",
            "nested": [{ "deep": "$plan.identity" }],
        });
        let resolved = resolve_step_refs(&args, &results).unwrap();
        assert_eq!(resolved["expected_revision"], json!("rev-1"));
        assert_eq!(resolved["second"], json!("b"));
        assert_eq!(resolved["literal"], json!("plain $not-a-ref-at-start"));
        assert_eq!(resolved["bare_dollar"], json!("$"));
        assert_eq!(
            resolved["nested"][0]["deep"],
            json!({ "revision": "rev-1" })
        );
        assert!(
            resolve_step_refs(&json!({ "v": "$plan.identity.missing" }), &results).is_err(),
            "missing field must fail resolution"
        );
        assert!(
            resolve_step_refs(&json!({ "v": "$plan.items.9" }), &results).is_err(),
            "out-of-range index must fail resolution"
        );
    }
}

/// Whether an argv slice carries the removed legacy
/// `--opensandbox-api-key` flag (bare or `--flag=value` form;
/// a longer flag sharing the prefix does not count).
fn carries_legacy_api_key_flag<'a>(args: impl IntoIterator<Item = &'a str>) -> bool {
    args.into_iter()
        .any(|arg| arg == "--opensandbox-api-key" || arg.starts_with("--opensandbox-api-key="))
}

fn main() -> ExitCode {
    // TASK-330: fail immediately on the removed legacy flag,
    // pointing at the environment variable instead of leaving
    // clap to emit a bare "unexpected argument". The flag value
    // is never printed. Exit 2 matches clap's usage-error code.
    let argv: Vec<String> = std::env::args().collect();
    if carries_legacy_api_key_flag(argv.iter().map(String::as_str)) {
        eprintln!(
            "error: --opensandbox-api-key was removed: the provider key is visible \
             in argv (/proc) to same-user processes; set the \
             EDITOR_CODEMODE_OPENSANDBOX_API_KEY environment variable instead"
        );
        return ExitCode::from(2);
    }
    let (envelope, code) = run(Cli::parse());
    println!(
        "{}",
        serde_json::to_string(&envelope).expect("envelope always serializes")
    );
    ExitCode::from(code)
}
