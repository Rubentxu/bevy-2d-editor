//! Sandbox class execution (TASK-215) through the existing
//! `editor-code-mode` OpenSandbox harness (TASK-189/195,
//! `docs/code-mode-opensandbox.md`): one fresh sandbox per run,
//! the generator script uploaded as a bundle, budgets enforced
//! by the harness owner (`--timeout-ms` interrupts the execd
//! command; `--max-output-bytes` caps each stream), deny-all
//! egress, no host secrets in the sandbox environment, and the
//! sandbox destroyed by the harness on every path.
//!
//! Contract with the entry script: it must export
//! `async function generate(input)` where `input` is
//! `{generator_id, version, seed, parameters}` (parameters with
//! schema defaults already applied) and resolve to the candidate
//! value (JSON-serializable). A host-generated `main.js` calls
//! it and prints `GENERATOR_CANDIDATE:<compact JSON>` on its own
//! stdout line.
//!
//! Transport limit (honest constraint, enforced at install):
//! the harness envelope retains only a bounded stdout tail
//! (2048 bytes), so a sandbox candidate line longer than
//! [`MAX_SANDBOX_OUTPUT_BYTES`] cannot be recovered intact. Such
//! a manifest is rejected at install, and a truncated capture at
//! runtime is a typed [`GeneratorError::CandidateTransport`],
//! never a silently cut candidate.
//!
//! Fail-closed: without a configured/reachable provider the run
//! is rejected with [`GeneratorError::SandboxUnavailable`]
//! before anything executes — there is no host fallback.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{GeneratorError, GeneratorInput, GeneratorManifest};

/// Maximum sandbox candidate budget accepted at install: the
/// `GENERATOR_CANDIDATE:` prefix plus the compact candidate JSON
/// must fit the harness envelope tail (2048 bytes) with margin.
pub const MAX_SANDBOX_OUTPUT_BYTES: usize = 1900;

const CANDIDATE_PREFIX: &str = "GENERATOR_CANDIDATE:";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Configuration for the sandbox runtime used by `sandbox`
/// generators. Every field falls back to the same environment
/// variables `editor-code-mode` documents
/// (`EDITOR_CODEMODE_OPENSANDBOX_URL` /
/// `EDITOR_CODEMODE_OPENSANDBOX_API_KEY`), and the binary to a
/// sibling of the current executable.
#[derive(Debug, Clone, Default)]
pub struct SandboxConfig {
    /// Explicit `editor-code-mode` binary path.
    pub code_mode_binary: Option<PathBuf>,
    /// Explicit OpenSandbox provider URL (http:// loopback).
    pub provider_url: Option<String>,
    /// Explicit provider API key (host-side only; passed to the
    /// harness as a flag, never into the sandbox).
    pub provider_key: Option<String>,
}

impl SandboxConfig {
    fn resolved_binary(&self) -> Option<PathBuf> {
        if let Some(path) = &self.code_mode_binary {
            return Some(path.clone());
        }
        if let Ok(path) = std::env::var("EDITOR_GENERATOR_CODEMODE_BINARY") {
            if !path.is_empty() {
                return Some(PathBuf::from(path));
            }
        }
        let exe = std::env::current_exe().ok()?;
        let sibling = exe.parent()?.join("editor-code-mode");
        sibling.exists().then_some(sibling)
    }

    fn resolved_url(&self) -> Option<String> {
        self.provider_url
            .clone()
            .or_else(|| std::env::var("EDITOR_CODEMODE_OPENSANDBOX_URL").ok())
            .map(|u| u.trim().trim_end_matches('/').to_string())
            .filter(|u| !u.is_empty())
    }

    fn resolved_key(&self) -> Option<String> {
        self.provider_key
            .clone()
            .or_else(|| std::env::var("EDITOR_CODEMODE_OPENSANDBOX_API_KEY").ok())
            .filter(|k| !k.is_empty())
    }
}

/// Unique scratch directory for one sandbox run bundle, removed
/// on drop.
struct TempBundle(PathBuf);

impl TempBundle {
    fn new() -> Result<Self, GeneratorError> {
        let n = TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "bevy2d-generator-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(dir.join("bundle"))
            .and_then(|()| std::fs::create_dir_all(dir.join("project")))
            .map_err(|e| {
                GeneratorError::SandboxUnavailable(format!(
                    "cannot create sandbox bundle dir {}: {e}",
                    dir.display()
                ))
            })?;
        Ok(Self(dir))
    }
}

impl Drop for TempBundle {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wrapper_source(manifest: &GeneratorManifest, input: &GeneratorInput) -> String {
    let payload = serde_json::json!({
        "generator_id": input.generator_id,
        "parameters": input.parameters,
        "seed": input.seed,
        "version": input.version,
    });
    format!(
        "const INPUT = {payload};\n\
         const mod = await import(\"./{entry}\");\n\
         if (typeof mod.generate !== \"function\") {{\n\
         \x20 throw new Error(\"generator entry must export async function generate(input)\");\n\
         }}\n\
         const candidate = await mod.generate(INPUT);\n\
         console.log(\"{prefix}\" + JSON.stringify(candidate));\n",
        payload = serde_json::to_string(&payload).expect("input serializes"),
        entry = manifest.entry,
        prefix = CANDIDATE_PREFIX,
    )
}

/// Run one sandbox candidate through the Code Mode harness and
/// return the canonical compact candidate bytes. See the module
/// docs for the contract, budgets and fail-closed behaviour.
pub(crate) fn run_sandbox_candidate(
    config: &SandboxConfig,
    manifest: &GeneratorManifest,
    script_bytes: &[u8],
    input: &GeneratorInput,
) -> Result<Vec<u8>, GeneratorError> {
    let binary = config.resolved_binary().ok_or_else(|| {
        GeneratorError::SandboxUnavailable(
            "editor-code-mode binary not found (set SandboxConfig::code_mode_binary \
             or EDITOR_GENERATOR_CODEMODE_BINARY); nothing was executed"
                .to_string(),
        )
    })?;
    let url = config.resolved_url().ok_or_else(|| {
        GeneratorError::SandboxUnavailable(
            "no OpenSandbox provider configured (EDITOR_CODEMODE_OPENSANDBOX_URL unset); \
             nothing was executed (see docs/code-mode-opensandbox.md)"
                .to_string(),
        )
    })?;

    let tmp = TempBundle::new()?;
    let bundle = tmp.0.join("bundle");
    let entry_path = bundle.join(&manifest.entry);
    if let Some(parent) = entry_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            GeneratorError::SandboxUnavailable(format!("cannot create bundle subdir: {e}"))
        })?;
    }
    std::fs::write(&entry_path, script_bytes).map_err(|e| {
        GeneratorError::SandboxUnavailable(format!("cannot write entry script: {e}"))
    })?;
    let main_path = bundle.join("main.js");
    std::fs::write(&main_path, wrapper_source(manifest, input)).map_err(|e| {
        GeneratorError::SandboxUnavailable(format!("cannot write wrapper: {e}"))
    })?;

    let mut cmd = Command::new(&binary);
    cmd.arg("--project-dir")
        .arg(tmp.0.join("project"))
        .arg("--program")
        .arg(&main_path)
        .arg("--bundle-dir")
        .arg(&bundle)
        .arg(format!("--timeout-ms={}", manifest.budget.timeout_ms))
        .arg("--max-calls=0")
        .arg(format!(
            "--max-output-bytes={}",
            manifest.budget.max_output_bytes.max(CANDIDATE_PREFIX.len() + 64)
        ))
        .arg(format!("--opensandbox-url={url}"))
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_URL")
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_API_KEY")
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(key) = config.resolved_key() {
        cmd.arg(format!("--opensandbox-api-key={key}"));
    }
    let outcome = run_harness(&mut cmd, manifest)?;
    parse_candidate(&outcome, manifest)
}

/// Spawn the harness, read its stdout envelope, bounded by the
/// manifest timeout plus a generous sandbox-startup allowance;
/// on expiry the harness child is killed (its sandbox is
/// destroyed by the harness/provider TTL paths).
fn run_harness(
    cmd: &mut Command,
    manifest: &GeneratorManifest,
) -> Result<Value, GeneratorError> {
    let mut child = cmd.spawn().map_err(|e| {
        GeneratorError::SandboxUnavailable(format!("cannot spawn editor-code-mode: {e}"))
    })?;
    let mut stdout = child.stdout.take().expect("piped stdout");
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        let _ = tx.send(text);
    });
    let deadline = Instant::now()
        + Duration::from_millis(manifest.budget.timeout_ms)
        + Duration::from_secs(90);
    loop {
        if let Some(status) = child.try_wait().map_err(|e| {
            GeneratorError::SandboxUnavailable(format!("waiting harness: {e}"))
        })? {
            let _ = status;
            let text = rx.recv_timeout(Duration::from_secs(10)).unwrap_or_default();
            return serde_json::from_str(text.trim()).map_err(|e| {
                GeneratorError::CandidateTransport(format!(
                    "harness envelope is not one JSON object ({e}); raw: {}",
                    text.chars().take(300).collect::<String>()
                ))
            });
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(GeneratorError::BudgetExceeded {
                generator: manifest.id.clone(),
                message: format!(
                    "sandbox harness did not finish within timeout + startup allowance ({} ms budget)",
                    manifest.budget.timeout_ms
                ),
            });
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn parse_candidate(envelope: &Value, manifest: &GeneratorManifest) -> Result<Vec<u8>, GeneratorError> {
    let outcome = envelope["outcome"].as_str().unwrap_or("");
    match outcome {
        "completed" => {
            if envelope["stdout_truncated"].as_bool() == Some(true) {
                return Err(GeneratorError::CandidateTransport(format!(
                    "generator '{}' candidate exceeded the harness envelope tail; \
                     lower max_output_bytes/parameters or split the fragment",
                    manifest.id
                )));
            }
            let tail = envelope["stdout_tail"].as_str().unwrap_or_default();
            let line = tail
                .lines()
                .find(|l| l.starts_with(CANDIDATE_PREFIX))
                .ok_or_else(|| {
                    GeneratorError::GeneratorFailed(format!(
                        "sandbox generator '{}' printed no candidate (stderr tail: {})",
                        manifest.id,
                        envelope["stderr_tail"].as_str().unwrap_or_default()
                    ))
                })?;
            let candidate: Value = serde_json::from_str(&line[CANDIDATE_PREFIX.len()..])
                .map_err(|e| {
                    GeneratorError::CandidateTransport(format!(
                        "candidate line is not JSON ({e})"
                    ))
                })?;
            serde_json::to_vec(&candidate).map_err(|e| {
                GeneratorError::CandidateTransport(format!("candidate re-serialize: {e}"))
            })
        }
        "timeout" => Err(GeneratorError::BudgetExceeded {
            generator: manifest.id.clone(),
            message: format!(
                "sandbox execution exceeded the declared timeout {} ms (harness interrupted the command)",
                manifest.budget.timeout_ms
            ),
        }),
        "output_limit" => Err(GeneratorError::BudgetExceeded {
            generator: manifest.id.clone(),
            message: format!(
                "sandbox output exceeded the declared max_output_bytes {} (harness interrupted the command)",
                manifest.budget.max_output_bytes
            ),
        }),
        "provider_unavailable" => Err(GeneratorError::SandboxUnavailable(format!(
            "provider unavailable: {}",
            envelope["error"].as_str().unwrap_or("no detail")
        ))),
        other => Err(GeneratorError::GeneratorFailed(format!(
            "sandbox generator '{}' ended with outcome '{other}': {} (stderr tail: {})",
            manifest.id,
            envelope["error"].as_str().unwrap_or_default(),
            envelope["stderr_tail"].as_str().unwrap_or_default()
        ))),
    }
}
