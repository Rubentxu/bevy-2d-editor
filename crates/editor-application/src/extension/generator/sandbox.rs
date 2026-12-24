//! Sandbox class execution (TASK-215) through the existing
//! `editor-code-mode` OpenSandbox harness (TASK-189/195,
//! `docs/code-mode-opensandbox.md`): one fresh sandbox per run,
//! the generator script uploaded as a bundle, budgets enforced
//! by the harness owner (`--timeout-ms` interrupts the execd
//! command; `--max-output-bytes` caps each log stream;
//! `--max-artifact-bytes` is the hard cap on the artifact
//! transfer), deny-all egress, no host secrets in the sandbox
//! environment, and the sandbox destroyed by the harness on
//! every path.
//!
//! ## Artifact channel (TASK-239)
//!
//! Logs, result and artifacts travel on SEPARATE channels. The
//! candidate NEVER travels through stdout: the host-generated
//! wrapper writes the candidate bytes to
//! [`ARTIFACT_SANDBOX_PATH`] and a typed receipt to
//! [`RECEIPT_SANDBOX_PATH`] as files inside the sandbox
//! workspace, and the harness collects them over the execd
//! file API after a completed run, with a hard byte cap that
//! aborts the transfer (never a silent truncation). Program
//! stdout/stderr remain a bounded diagnostic log only
//! (`stdout_tail`/`stderr_tail` in the harness envelope); no
//! publication path in this module reads an artifact out of
//! stdout. The old `GENERATOR_CANDIDATE:` stdout-line contract
//! is retired: scripts keep exporting `generate(input)`, but
//! the wrapper no longer prints the candidate.
//!
//! ## Receipt and host-side validation
//!
//! The wrapper embeds the host-declared attribution (generator
//! id, version, algorithm version, seed, parameters hash, kind)
//! in the receipt it writes, plus the SHA-256 and size it
//! computed over the artifact bytes. Before anything is
//! returned as a candidate, the host recomputes and compares
//! every field ([`validate_artifact`]): size vs the declared
//! budget, byte length vs receipt, SHA-256 of the downloaded
//! bytes vs the receipt, kind vs the manifest, and attribution
//! vs the manifest + input. Any mismatch is a typed
//! [`GeneratorError::ArtifactValidation`] (or budget) rejection
//! and the candidate is discarded — publication through C02
//! never sees it.
//!
//! ## Limits (honest)
//!
//! The transport ceiling is now the declared budget itself, up
//! to [`MAX_SANDBOX_ARTIFACT_BYTES`] (1 MiB, the same cap as the
//! native class), enforced at install, as a hard transfer cap
//! in the harness, and again host-side after download. The
//! remaining bound is memory: the harness buffers one capped
//! artifact at a time.
//!
//! Fail-closed: without a configured/reachable provider the run
//! is rejected with [`GeneratorError::SandboxUnavailable`]
//! before anything executes — there is no host fallback.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{CancellationToken, GeneratorError, GeneratorInput, GeneratorManifest};

/// Maximum sandbox artifact budget accepted at install: the
/// artifact channel (execd file download with a hard cap)
/// carries candidates up to the same 1 MiB ceiling as the
/// native class — no longer bounded by the 2048-byte envelope
/// log tail.
pub const MAX_SANDBOX_ARTIFACT_BYTES: usize = 1024 * 1024;

/// Default artifact kind when a manifest declares none.
pub const DEFAULT_ARTIFACT_KIND: &str = "generator-candidate";

/// Sandbox path the wrapper writes the candidate bytes to.
pub const ARTIFACT_SANDBOX_PATH: &str = "/work/artifact.json";
/// Sandbox path the wrapper writes the receipt JSON to.
pub const RECEIPT_SANDBOX_PATH: &str = "/work/artifact.receipt.json";

/// Host file names the harness collects artifacts under.
const ARTIFACT_HOST_NAME: &str = "artifact.json";
const RECEIPT_HOST_NAME: &str = "artifact.receipt.json";

/// Attributable receipt of one sandbox artifact (TASK-239):
/// written by the host-generated wrapper inside the sandbox,
/// collected with the artifact, validated host-side (see
/// [`validate_artifact`]) and persisted with the published
/// candidate as provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactReceipt {
    /// Artifact kind (`generator-candidate` unless the manifest
    /// declares another `artifact_kind`).
    pub kind: String,
    /// Lowercase SHA-256 hex of the artifact bytes.
    pub sha256_hex: String,
    /// Artifact size in bytes.
    pub size_bytes: u64,
    /// Generator identifier that produced the artifact.
    pub generator_id: String,
    /// Generator version that produced the artifact.
    pub version: String,
    /// Generator algorithm version bound into the receipt.
    pub algorithm_version: u32,
    /// Seed the artifact was generated from.
    pub seed: u64,
    /// SHA-256 hex of the canonical effective-parameters JSON
    /// the host sent into the sandbox.
    pub parameters_sha256_hex: String,
}

/// One validated sandbox artifact: candidate bytes plus the
/// receipt that attributes them.
#[derive(Debug, Clone, PartialEq)]
pub struct SandboxArtifact {
    /// Candidate bytes, exactly as downloaded and validated.
    pub bytes: Vec<u8>,
    /// Validated receipt (hash/size/kind/attribution checked).
    pub receipt: ArtifactReceipt,
}

/// The artifact kind a sandbox manifest expects.
pub fn expected_artifact_kind(manifest: &GeneratorManifest) -> &str {
    manifest
        .artifact_kind
        .as_deref()
        .unwrap_or(DEFAULT_ARTIFACT_KIND)
}

/// SHA-256 hex of the canonical effective-parameters JSON.
/// This is the exact byte string the host embeds in the
/// sandbox input, so the receipt attribution is host-computed,
/// never trusted from the sandbox program.
pub fn parameters_sha256_hex(input: &GeneratorInput) -> String {
    let bytes = serde_json::to_vec(&input.parameters).expect("parameters serialize");
    hex::encode(Sha256::digest(&bytes))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Host-side validation of one downloaded artifact against its
/// receipt, the manifest and the run input. Every failure is a
/// typed rejection; nothing here is advisory.
pub fn validate_artifact(
    manifest: &GeneratorManifest,
    input: &GeneratorInput,
    bytes: &[u8],
    receipt: &ArtifactReceipt,
) -> Result<(), GeneratorError> {
    let reject = |reason: String| GeneratorError::ArtifactValidation(reason);
    if bytes.len() > manifest.budget.max_output_bytes {
        return Err(GeneratorError::BudgetExceeded {
            generator: manifest.id.clone(),
            message: format!(
                "sandbox artifact is {} bytes, over the declared max_output_bytes {}",
                bytes.len(),
                manifest.budget.max_output_bytes
            ),
        });
    }
    if receipt.size_bytes != bytes.len() as u64 {
        return Err(reject(format!(
            "generator '{}' artifact size mismatch: receipt declares {} bytes, \
             downloaded {} bytes",
            manifest.id,
            receipt.size_bytes,
            bytes.len()
        )));
    }
    let computed = sha256_hex(bytes);
    if !receipt.sha256_hex.eq_ignore_ascii_case(&computed) {
        return Err(reject(format!(
            "generator '{}' artifact hash mismatch: receipt declares {}, \
             recomputed {computed}",
            manifest.id, receipt.sha256_hex
        )));
    }
    let expected_kind = expected_artifact_kind(manifest);
    if receipt.kind != expected_kind {
        return Err(reject(format!(
            "generator '{}' artifact kind mismatch: receipt declares '{}', \
             manifest expects '{expected_kind}'",
            manifest.id, receipt.kind
        )));
    }
    if receipt.generator_id != manifest.id
        || receipt.version != manifest.version
        || receipt.algorithm_version != manifest.algorithm_version
    {
        return Err(reject(format!(
            "generator '{}' artifact attribution mismatch: receipt is for \
             {}/{} algorithm {}, run is {}/{}/{}",
            manifest.id,
            receipt.generator_id,
            receipt.version,
            receipt.algorithm_version,
            manifest.id,
            manifest.version,
            manifest.algorithm_version
        )));
    }
    if receipt.seed != input.seed {
        return Err(reject(format!(
            "generator '{}' artifact seed mismatch: receipt seed {}, run seed {}",
            manifest.id, receipt.seed, input.seed
        )));
    }
    let expected_params = parameters_sha256_hex(input);
    if !receipt
        .parameters_sha256_hex
        .eq_ignore_ascii_case(&expected_params)
    {
        return Err(reject(format!(
            "generator '{}' artifact parameters hash mismatch: receipt {}, \
             host computed {expected_params}",
            manifest.id, receipt.parameters_sha256_hex
        )));
    }
    Ok(())
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Configuration for the sandbox runtime used by `sandbox`
/// generators. Every field falls back to the same environment
/// variables `editor-code-mode` documents
/// (`EDITOR_CODEMODE_OPENSANDBOX_URL` /
/// `EDITOR_CODEMODE_OPENSANDBOX_API_KEY`), and the binary to a
/// sibling of the current executable.
#[derive(Clone, Default)]
pub struct SandboxConfig {
    /// Explicit `editor-code-mode` binary path.
    pub code_mode_binary: Option<PathBuf>,
    /// Explicit OpenSandbox provider URL (http:// loopback).
    pub provider_url: Option<String>,
    /// Explicit provider API key (host-side only; passed to the
    /// harness through the child process environment
    /// (`EDITOR_CODEMODE_OPENSANDBOX_API_KEY`), never as an argv
    /// flag — argv is visible in `/proc` to same-user processes
    /// — and never into the sandbox).
    pub provider_key: Option<String>,
}

/// Manual `Debug` (TASK-261): the derived impl printed the
/// provider key verbatim, so any diagnostic formatting of the
/// config leaked the host credential. A configured key renders
/// as `Some("<redacted>")`; the key itself never appears.
impl std::fmt::Debug for SandboxConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SandboxConfig")
            .field("code_mode_binary", &self.code_mode_binary)
            .field("provider_url", &self.provider_url)
            .field(
                "provider_key",
                &self.provider_key.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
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

/// Create exactly one directory (never parents), failing if
/// the path already exists, with owner-only (`0700`)
/// permissions from creation on Unix. `mkdir` refuses an
/// existing path atomically, so a symlink pre-planted in the
/// shared temp dir cannot redirect the bundle write, and the
/// mode applies from the first instant — there is no window in
/// which the directory exists with laxer permissions.
fn create_dir_private(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(path)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir(path)
    }
}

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
        Self::create_at(dir)
    }

    /// Create the bundle tree at an explicit path, failing
    /// closed when the path already exists (directory or
    /// symlink). There is deliberately no retry-and-relocate:
    /// the per-process counter makes the generated name unique
    /// in-process and the pid unique across processes, so a
    /// collision here means a pre-planted path or a stale
    /// leftover; writing anywhere else would mask exactly the
    /// case that must fail. On failure the pre-existing path
    /// is left untouched (never written through, never removed).
    fn create_at(dir: PathBuf) -> Result<Self, GeneratorError> {
        create_dir_private(&dir).map_err(|e| {
            GeneratorError::SandboxUnavailable(format!(
                "cannot create sandbox bundle dir {}: {e} \
                 (refusing to reuse an existing path in the shared temp dir)",
                dir.display()
            ))
        })?;
        // The root is ours (created atomically above, `0700`);
        // subdirectories are created the same way inside it.
        for sub in ["bundle", "project", "artifacts"] {
            let sub_path = dir.join(sub);
            if let Err(e) = create_dir_private(&sub_path) {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(GeneratorError::SandboxUnavailable(format!(
                    "cannot create sandbox bundle subdir {}: {e}",
                    sub_path.display()
                )));
            }
        }
        Ok(Self(dir))
    }
}

impl Drop for TempBundle {
    fn drop(&mut self) {
        // Cleanup must never follow a swapped-in symlink out
        // of the staging dir: unlink the link itself instead
        // of deleting through it.
        match std::fs::symlink_metadata(&self.0) {
            Ok(md) if md.file_type().is_symlink() => {
                let _ = std::fs::remove_file(&self.0);
            }
            _ => {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }
}

fn wrapper_source(manifest: &GeneratorManifest, input: &GeneratorInput) -> String {
    let payload = serde_json::json!({
        "generator_id": input.generator_id,
        "parameters": input.parameters,
        "seed": input.seed,
        "version": input.version,
    });
    let json_str = |v: &str| serde_json::to_string(v).expect("string literal serializes");
    format!(
        "import {{ writeFileSync }} from \"node:fs\";\n\
         import {{ createHash }} from \"node:crypto\";\n\
         const INPUT = {payload};\n\
         const mod = await import(\"./{entry}\");\n\
         if (typeof mod.generate !== \"function\") {{\n\
         \x20 throw new Error(\"generator entry must export async function generate(input)\");\n\
         }}\n\
         const candidate = await mod.generate(INPUT);\n\
         const bytes = JSON.stringify(candidate);\n\
         if (typeof bytes !== \"string\") {{\n\
         \x20 throw new Error(\"generator candidate is not JSON-serializable\");\n\
         }}\n\
         writeFileSync({artifact_path}, bytes, \"utf8\");\n\
         const receipt = {{\n\
         \x20 kind: {kind},\n\
         \x20 sha256_hex: createHash(\"sha256\").update(bytes, \"utf8\").digest(\"hex\"),\n\
         \x20 size_bytes: Buffer.byteLength(bytes, \"utf8\"),\n\
         \x20 generator_id: {generator_id},\n\
         \x20 version: {version},\n\
         \x20 algorithm_version: {algorithm_version},\n\
         \x20 seed: {seed},\n\
         \x20 parameters_sha256_hex: {parameters_sha256},\n\
         }};\n\
         writeFileSync({receipt_path}, JSON.stringify(receipt), \"utf8\");\n",
        payload = serde_json::to_string(&payload).expect("input serializes"),
        entry = manifest.entry,
        artifact_path = json_str(ARTIFACT_SANDBOX_PATH),
        receipt_path = json_str(RECEIPT_SANDBOX_PATH),
        kind = json_str(expected_artifact_kind(manifest)),
        generator_id = json_str(&manifest.id),
        version = json_str(&manifest.version),
        algorithm_version = manifest.algorithm_version,
        seed = input.seed,
        parameters_sha256 = json_str(&parameters_sha256_hex(input)),
    )
}

/// Run one sandbox candidate through the Code Mode harness and
/// return the validated artifact with its receipt. See the
/// module docs for the artifact channel, receipt validation
/// and fail-closed behaviour.
pub(crate) fn run_sandbox_artifact(
    config: &SandboxConfig,
    manifest: &GeneratorManifest,
    script_bytes: &[u8],
    input: &GeneratorInput,
    external: Option<&CancellationToken>,
) -> Result<SandboxArtifact, GeneratorError> {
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
    std::fs::write(&main_path, wrapper_source(manifest, input))
        .map_err(|e| GeneratorError::SandboxUnavailable(format!("cannot write wrapper: {e}")))?;

    let artifacts_dir = tmp.0.join("artifacts");
    let mut cmd = Command::new(&binary);
    cmd.arg("--project-dir")
        .arg(tmp.0.join("project"))
        .arg("--program")
        .arg(&main_path)
        .arg("--bundle-dir")
        .arg(&bundle)
        .arg(format!("--timeout-ms={}", manifest.budget.timeout_ms))
        .arg("--max-calls=0")
        // Log streams stay bounded diagnostic channels; the
        // artifact travels over the file channel below.
        .arg(format!(
            "--max-output-bytes={}",
            manifest.budget.max_output_bytes.max(8192)
        ))
        .arg(format!("--collect-artifact={ARTIFACT_SANDBOX_PATH}"))
        .arg(format!("--collect-artifact={RECEIPT_SANDBOX_PATH}"))
        .arg(format!("--artifact-out-dir={}", artifacts_dir.display()))
        .arg(format!(
            "--max-artifact-bytes={}",
            manifest.budget.max_output_bytes
        ))
        .arg(format!("--opensandbox-url={url}"))
        .env_remove("EDITOR_CODEMODE_OPENSANDBOX_URL")
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // TASK-301: the provider key travels in the harness child's
    // environment, never in argv (`/proc/<pid>/cmdline` is
    // readable by same-user processes). The harness reads
    // `EDITOR_CODEMODE_OPENSANDBOX_API_KEY` itself
    // (`ProviderConfig::resolve` in `editor-code-mode`); with no
    // configured key the variable is scrubbed so a host env
    // leak cannot configure the child by accident. This is the
    // only in-repo producer of the old `--opensandbox-api-key`
    // argv (grep-verified); the harness flag remains accepted
    // for external callers with a deprecation warning.
    match config.resolved_key() {
        Some(key) => {
            cmd.env("EDITOR_CODEMODE_OPENSANDBOX_API_KEY", key);
        }
        None => {
            cmd.env_remove("EDITOR_CODEMODE_OPENSANDBOX_API_KEY");
        }
    }
    let outcome = run_harness(&mut cmd, manifest, external)?;
    artifact_from_envelope(&outcome, manifest, input, &artifacts_dir)
}

/// Spawn the harness, read its stdout envelope, bounded by the
/// manifest timeout plus a generous sandbox-startup allowance;
/// on expiry the harness child is killed (its sandbox is
/// destroyed by the harness/provider TTL paths).
///
/// TASK-266: `external` is the caller's cancellation token.
/// Firing it mid-run kills the harness child at once — the
/// same teardown as the deadline path — and fails typed with
/// no artifact kept, instead of waiting out the budget.
fn run_harness(
    cmd: &mut Command,
    manifest: &GeneratorManifest,
    external: Option<&CancellationToken>,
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
        if let Some(status) = child
            .try_wait()
            .map_err(|e| GeneratorError::SandboxUnavailable(format!("waiting harness: {e}")))?
        {
            let _ = status;
            let text = rx.recv_timeout(Duration::from_secs(10)).unwrap_or_default();
            return serde_json::from_str(text.trim()).map_err(|e| {
                GeneratorError::CandidateTransport(format!(
                    "harness envelope is not one JSON object ({e}); raw: {}",
                    text.chars().take(300).collect::<String>()
                ))
            });
        }
        if let Some(ext) = external {
            if ext.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(GeneratorError::BudgetExceeded {
                    generator: manifest.id.clone(),
                    message: "sandbox execution cancelled through the caller's token; \
                             harness child killed, no artifact kept"
                        .to_string(),
                });
            }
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

fn artifact_from_envelope(
    envelope: &Value,
    manifest: &GeneratorManifest,
    input: &GeneratorInput,
    artifacts_dir: &std::path::Path,
) -> Result<SandboxArtifact, GeneratorError> {
    let outcome = envelope["outcome"].as_str().unwrap_or("");
    match outcome {
        "completed" => {
            let listed: Vec<String> = envelope["artifacts"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|i| i.get("name").and_then(Value::as_str).map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            for required in [ARTIFACT_HOST_NAME, RECEIPT_HOST_NAME] {
                if !listed.iter().any(|n| n == required) {
                    return Err(GeneratorError::CandidateTransport(format!(
                        "generator '{}' completed without collecting {required} \
                         (harness artifacts: {listed:?}); nothing was published",
                        manifest.id
                    )));
                }
            }
            let bytes = std::fs::read(artifacts_dir.join(ARTIFACT_HOST_NAME)).map_err(|e| {
                GeneratorError::CandidateTransport(format!(
                    "collected artifact {ARTIFACT_HOST_NAME} unreadable on host: {e}"
                ))
            })?;
            let receipt_bytes =
                std::fs::read(artifacts_dir.join(RECEIPT_HOST_NAME)).map_err(|e| {
                    GeneratorError::CandidateTransport(format!(
                        "collected receipt {RECEIPT_HOST_NAME} unreadable on host: {e}"
                    ))
                })?;
            let receipt: ArtifactReceipt = serde_json::from_slice(&receipt_bytes).map_err(|e| {
                GeneratorError::ArtifactValidation(format!(
                    "generator '{}' artifact receipt is not valid receipt JSON ({e})",
                    manifest.id
                ))
            })?;
            validate_artifact(manifest, input, &bytes, &receipt)?;
            Ok(SandboxArtifact { bytes, receipt })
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
                "sandbox log output exceeded the declared budget {} (harness interrupted the command)",
                manifest.budget.max_output_bytes.max(8192)
            ),
        }),
        "artifact_limit" => Err(GeneratorError::BudgetExceeded {
            generator: manifest.id.clone(),
            message: format!(
                "sandbox artifact exceeded the declared max_output_bytes {} \
                 (hard transfer cap aborted; nothing was kept or published)",
                manifest.budget.max_output_bytes
            ),
        }),
        "artifact_error" => Err(GeneratorError::CandidateTransport(format!(
            "sandbox artifact collection failed: {}",
            envelope["error"].as_str().unwrap_or("no detail")
        ))),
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> GeneratorManifest {
        serde_json::from_value(json!({
            "format_version": 1,
            "id": "gen.test.sandbox",
            "version": "1.2.3",
            "algorithm_version": 2,
            "required_domain_version": "0.1",
            "class": "sandbox",
            "entry": "gen.js",
            "dependencies": [],
            "parameters_schema": { "type": "object", "properties": {}, "required": [] },
            "seed_sensitive": true,
            "budget": { "timeout_ms": 5000, "max_output_bytes": 4096 },
            "permissions": { "network": false, "write_assets": false }
        }))
        .expect("test manifest parses")
    }

    fn input() -> GeneratorInput {
        GeneratorInput {
            generator_id: "gen.test.sandbox".to_string(),
            version: "1.2.3".to_string(),
            seed: 42,
            parameters: json!({"a": 1}),
            inputs: Vec::new(),
        }
    }

    fn receipt_for(input: &GeneratorInput, bytes: &[u8]) -> ArtifactReceipt {
        ArtifactReceipt {
            kind: DEFAULT_ARTIFACT_KIND.to_string(),
            sha256_hex: sha256_hex(bytes),
            size_bytes: bytes.len() as u64,
            generator_id: "gen.test.sandbox".to_string(),
            version: "1.2.3".to_string(),
            algorithm_version: 2,
            seed: input.seed,
            parameters_sha256_hex: parameters_sha256_hex(input),
        }
    }

    #[test]
    fn valid_artifact_passes_host_validation() {
        let m = manifest();
        let i = input();
        let bytes = b"{\"entities\":[]}".to_vec();
        let receipt = receipt_for(&i, &bytes);
        validate_artifact(&m, &i, &bytes, &receipt).unwrap();
    }

    #[test]
    fn tampered_hash_is_rejected() {
        let m = manifest();
        let i = input();
        let bytes = b"{\"entities\":[]}".to_vec();
        let mut receipt = receipt_for(&i, &bytes);
        receipt.sha256_hex = "0".repeat(64);
        let err = validate_artifact(&m, &i, &bytes, &receipt).unwrap_err();
        assert!(
            matches!(err, GeneratorError::ArtifactValidation(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn tampered_artifact_bytes_are_rejected() {
        let m = manifest();
        let i = input();
        let receipt = receipt_for(&i, b"honest-bytes");
        let err = validate_artifact(&m, &i, b"tampered-bytes", &receipt).unwrap_err();
        assert!(
            matches!(err, GeneratorError::ArtifactValidation(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn size_mismatch_is_rejected() {
        let m = manifest();
        let i = input();
        let bytes = b"abc".to_vec();
        let mut receipt = receipt_for(&i, &bytes);
        receipt.size_bytes += 1;
        let err = validate_artifact(&m, &i, &bytes, &receipt).unwrap_err();
        assert!(
            matches!(err, GeneratorError::ArtifactValidation(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn oversized_artifact_is_a_budget_rejection() {
        let m = manifest();
        let i = input();
        let bytes = vec![7u8; 4097];
        let receipt = receipt_for(&i, &bytes);
        let err = validate_artifact(&m, &i, &bytes, &receipt).unwrap_err();
        assert!(
            matches!(err, GeneratorError::BudgetExceeded { .. }),
            "got {err:?}"
        );
    }

    #[test]
    fn wrong_kind_is_rejected() {
        let m = manifest();
        let i = input();
        let bytes = b"abc".to_vec();
        let mut receipt = receipt_for(&i, &bytes);
        receipt.kind = "something-else".to_string();
        let err = validate_artifact(&m, &i, &bytes, &receipt).unwrap_err();
        assert!(
            matches!(err, GeneratorError::ArtifactValidation(_)),
            "got {err:?}"
        );
    }

    #[test]
    fn wrong_attribution_is_rejected() {
        let m = manifest();
        let i = input();
        let bytes = b"abc".to_vec();
        for mutate in [
            |r: &mut ArtifactReceipt| r.generator_id = "gen.evil".to_string(),
            |r: &mut ArtifactReceipt| r.version = "9.9.9".to_string(),
            |r: &mut ArtifactReceipt| r.algorithm_version = 99,
            |r: &mut ArtifactReceipt| r.seed = 7,
            |r: &mut ArtifactReceipt| r.parameters_sha256_hex = "0".repeat(64),
        ] {
            let mut receipt = receipt_for(&i, &bytes);
            mutate(&mut receipt);
            let err = validate_artifact(&m, &i, &bytes, &receipt).unwrap_err();
            assert!(
                matches!(err, GeneratorError::ArtifactValidation(_)),
                "got {err:?}"
            );
        }
    }

    #[test]
    fn wrapper_writes_artifact_files_never_stdout() {
        let m = manifest();
        let i = input();
        let source = wrapper_source(&m, &i);
        assert!(source.contains(ARTIFACT_SANDBOX_PATH), "wrapper: {source}");
        assert!(source.contains(RECEIPT_SANDBOX_PATH), "wrapper: {source}");
        assert!(source.contains("writeFileSync"), "wrapper: {source}");
        assert!(!source.contains("GENERATOR_CANDIDATE"), "wrapper: {source}");
        assert!(!source.contains("console.log"), "wrapper: {source}");
    }

    #[test]
    fn sandbox_config_debug_redacts_provider_key() {
        let key = "task261-secret-probe-key-do-not-print";
        let config = SandboxConfig {
            code_mode_binary: Some(PathBuf::from("/tmp/editor-code-mode")),
            provider_url: Some("http://127.0.0.1:18261".to_string()),
            provider_key: Some(key.to_string()),
        };
        let rendered = format!("{config:?}");
        assert!(
            !rendered.contains(key),
            "Debug must never print the provider key: {rendered}"
        );
        assert!(
            rendered.contains("<redacted>"),
            "configured key must render as redacted: {rendered}"
        );
        let empty = SandboxConfig::default();
        let rendered_empty = format!("{empty:?}");
        assert!(
            rendered_empty.contains("provider_key: None"),
            "unconfigured key renders as None: {rendered_empty}"
        );
    }

    #[test]
    fn harness_cancel_kills_sleeping_child_promptly() {
        // TASK-266: a caller token fired mid-run must kill the
        // harness child instead of waiting out the deadline
        // (manifest timeout + 90 s startup allowance). Probe: a
        // `sleep 30` child with piped stdout stands in for a
        // slow harness; without cancellation the call could not
        // return before the child exits or the deadline fires.
        let m = manifest();
        let token = std::sync::Arc::new(CancellationToken::with_timeout(Duration::from_secs(60)));
        let canceller = std::sync::Arc::clone(&token);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            canceller.cancel();
        });
        let mut cmd = Command::new("sleep");
        cmd.arg("30").stdout(std::process::Stdio::piped());
        let started = Instant::now();
        let err = run_harness(&mut cmd, &m, Some(&token)).unwrap_err();
        let elapsed = started.elapsed();
        assert!(
            matches!(err, GeneratorError::BudgetExceeded { .. }),
            "expected a typed budget/cancel rejection, got {err:?}"
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "cancellation must stop the harness promptly, took {elapsed:?}"
        );
    }

    /// TASK-301: the provider key must reach the harness child
    /// through its environment, never through argv. A fake
    /// harness script captures argv + the env variable, then
    /// answers a `provider_unavailable` envelope so the run
    /// ends fail-closed without any real provider.
    #[cfg(unix)]
    #[test]
    fn provider_key_reaches_harness_via_env_never_argv() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!(
            "bevy2d-sandbox-keyenv-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("capture dir");
        let capture = dir.join("capture.txt");
        let script = dir.join("fake-harness.sh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\n\
                 printf 'ARGV:%s\\n' \"$*\" >> '{}'\n\
                 printf 'KEY:%s\\n' \"$EDITOR_CODEMODE_OPENSANDBOX_API_KEY\" >> '{}'\n\
                 echo '{{\"outcome\":\"provider_unavailable\",\"error\":\"fake harness\"}}'\n",
                capture.display(),
                capture.display()
            ),
        )
        .expect("fake harness script");
        let mut perms = std::fs::metadata(&script)
            .expect("script metadata")
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).expect("chmod fake harness");

        let key = "task301-probe-key-must-not-enter-argv";
        let config = SandboxConfig {
            code_mode_binary: Some(script),
            provider_url: Some("http://127.0.0.1:9".to_string()),
            provider_key: Some(key.to_string()),
        };
        let m = manifest();
        let err = run_sandbox_artifact(&config, &m, b"gen();", &input(), None).unwrap_err();
        assert!(
            matches!(err, GeneratorError::SandboxUnavailable(_)),
            "fake harness envelope must fail closed: {err:?}"
        );
        let captured = std::fs::read_to_string(&capture).expect("harness captured argv/env");
        let _ = std::fs::remove_dir_all(&dir);
        let argv_line = captured
            .lines()
            .find(|l| l.starts_with("ARGV:"))
            .expect("captured argv line");
        assert!(
            !argv_line.contains(key) && !argv_line.contains("--opensandbox-api-key"),
            "provider key must never travel in argv: {argv_line}"
        );
        assert!(
            captured.contains(&format!("KEY:{key}")),
            "provider key must reach the harness via its environment: {captured}"
        );
    }

    #[test]
    fn manifest_declared_kind_overrides_default() {
        let mut m = manifest();
        m.artifact_kind = Some("level-fragment".to_string());
        assert_eq!(expected_artifact_kind(&m), "level-fragment");
        let i = input();
        let bytes = b"abc".to_vec();
        let mut receipt = receipt_for(&i, &bytes);
        receipt.kind = "level-fragment".to_string();
        validate_artifact(&m, &i, &bytes, &receipt).unwrap();
    }

    /// TASK-304: a candidate path that already exists (here: a
    /// plain directory planted ahead of bundle creation) must
    /// fail closed and receive no writes. The old
    /// `create_dir_all` chain silently reused such a path.
    #[test]
    fn temp_bundle_preexisting_dir_fails_closed_and_writes_nothing() {
        let candidate = temp_candidate_path("preexisting");
        let _ = std::fs::remove_dir_all(&candidate);
        std::fs::create_dir(&candidate).expect("plant pre-existing dir");
        let err = match TempBundle::create_at(candidate.clone()) {
            Ok(_) => panic!("pre-existing path must fail closed"),
            Err(e) => e,
        };
        assert!(
            matches!(err, GeneratorError::SandboxUnavailable(_)),
            "expected a typed sandbox-unavailable rejection, got {err:?}"
        );
        assert!(
            std::fs::read_dir(&candidate)
                .expect("planted dir still readable")
                .next()
                .is_none(),
            "nothing may be written into a pre-existing path"
        );
        let _ = std::fs::remove_dir_all(&candidate);
    }

    /// TASK-304: a symlink pre-planted at the predictable
    /// bundle path must fail closed instead of redirecting
    /// the bundle write outside the staging dir. The victim
    /// directory behind the link must stay empty and the link
    /// itself must be left in place (never followed, never
    /// removed by the failure path).
    #[cfg(unix)]
    #[test]
    fn temp_bundle_preplanted_symlink_fails_closed_and_writes_nothing() {
        let candidate = temp_candidate_path("symlink-target-path");
        let victim = temp_candidate_path("symlink-victim");
        let _ = std::fs::remove_file(&candidate);
        let _ = std::fs::remove_dir_all(&victim);
        std::fs::create_dir(&victim).expect("victim dir");
        std::os::unix::fs::symlink(&victim, &candidate).expect("plant symlink");
        let err = match TempBundle::create_at(candidate.clone()) {
            Ok(_) => panic!("pre-planted symlink must fail closed"),
            Err(e) => e,
        };
        assert!(
            matches!(err, GeneratorError::SandboxUnavailable(_)),
            "expected a typed sandbox-unavailable rejection, got {err:?}"
        );
        let md = std::fs::symlink_metadata(&candidate).expect("symlink still present");
        assert!(
            md.file_type().is_symlink(),
            "the planted symlink must be left untouched"
        );
        assert!(
            std::fs::read_dir(&victim)
                .expect("victim still readable")
                .next()
                .is_none(),
            "no bundle write may escape through the symlink"
        );
        let _ = std::fs::remove_file(&candidate);
        let _ = std::fs::remove_dir_all(&victim);
    }

    /// TASK-304: the happy path is unchanged — internal names
    /// exist, the tree is owner-only (`0700`) from creation on
    /// Unix, and drop still removes it.
    #[test]
    fn temp_bundle_creates_private_tree_and_drop_cleans_up() {
        let root = temp_candidate_path("happy");
        let _ = std::fs::remove_dir_all(&root);
        let bundle = TempBundle::create_at(root.clone()).expect("fresh bundle path");
        for sub in ["bundle", "project", "artifacts"] {
            assert!(
                root.join(sub).is_dir(),
                "missing internal subdir {sub} in {}",
                root.display()
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for path in [
                root.clone(),
                root.join("bundle"),
                root.join("project"),
                root.join("artifacts"),
            ] {
                let mode = std::fs::metadata(&path)
                    .expect("bundle path metadata")
                    .permissions()
                    .mode();
                assert_eq!(
                    mode & 0o777,
                    0o700,
                    "bundle path {} must be owner-only from creation",
                    path.display()
                );
            }
        }
        drop(bundle);
        assert!(
            std::fs::symlink_metadata(&root).is_err(),
            "drop must remove the bundle dir"
        );
    }

    fn temp_candidate_path(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "bevy2d-tempbundle-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }
}
