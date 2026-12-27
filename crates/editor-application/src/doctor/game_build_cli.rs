//! `game_build_cli` — the `editor-build-cli` command dispatch as a
//! library function (TASK-580, `game_plan_cli` pattern).
//!
//! Native-only surface over [`crate::doctor::game_build`]:
//!
//! - `build --project-dir <dir> --out <dir> [--template <host-path>]`
//!   `[--profile <name>] [--target <t>] [--start-scene <id-or-path>]`
//!   `[--expected-template-digest <sha256>] [--run]`:
//!   assembles the playable Linux folder at `--out` from the
//!   precompiled player template and prints one JSON report on
//!   stdout. **Nothing is executed** unless `--run` is given: that
//!   flag is the separate, explicit permission to launch the built
//!   game (windowed, inheriting stdio); the process exit code then
//!   propagates the game's exit code.
//!
//! - `export --build-dir <built-folder> --out <file.tar.gz>`
//!   `[--id <build-info-sha256|plan-fingerprint>] [--force]`
//!   (TASK-582): packs an EXISTING built folder — never rebuilds
//!   anything — into a portable Linux tar.gz after verifying
//!   every file against its `BUILD-INFO.json` digests. The
//!   immutable build id is the SHA-256 of `BUILD-INFO.json`
//!   (the plan fingerprint is accepted too); a mismatched `--id`,
//!   a tampered/missing file or an incompatible target refuses
//!   before packing. The build folder is never modified: the
//!   tar is assembled from a staging copy that gains
//!   `EXPORT-INFO.json` (icon, controls, declared dependencies,
//!   licence, per-file digests, template digest) and the
//!   `<tar>.sha256` sidecar lands next to the archive. An
//!   existing `--out` is refused unless `--force`. Nothing is
//!   published anywhere.
//! - `verify --tar <file.tar.gz>`: consumer-side pre-flight
//!   (TASK-582 AC#3) — extracts to a private temp dir and checks
//!   `EXPORT-INFO.json`/`BUILD-INFO.json` consistency, every
//!   recorded digest, essential files, executable bits and
//!   target compatibility with THIS host, naming the cause in
//!   the JSON error before anything is started. Success reports
//!   this package as verified on this host only; other hosts
//!   stay NOT_RUN until run there.
//!
//! Exit codes: `0` build/export/verify OK (or OK + game win when
//! `--run`); `1` build refused by plan state (`blocked_plan`,
//! `stale_revision`, `no_start_scene` — previous build
//! preserved), or export/verify refused by integrity,
//! compatibility or a named build id; `2` usage,
//! missing/incompatible template, path collision, forbidden
//! inclusion or IO/store failure (all named in the JSON error
//! on stderr). The project directory must already exist;
//! opening the store never creates it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use editor_model::error_code::ErrorCode;
use serde_json::json;

use crate::adapters::filesystem::FilesystemProjectStore;
use crate::doctor::game_build::{GameBuildError, GameBuildRequest, build_game};

/// Outcome of one `game_build_cli::execute` call.
pub struct GameBuildExecResult {
    /// Process exit code.
    pub exit_code: i32,
    /// Stdout text (success JSON; with `--run`, the game's own
    /// output precedes it on the inherited terminal).
    pub stdout: String,
    /// Stderr text (error JSON).
    pub stderr: String,
}

const USAGE: &str = "usage: editor-build-cli build --project-dir <dir> --out <dir> [--template <host-path>] [--profile <name>] [--target <t>] [--start-scene <id-or-path>] [--expected-template-digest <sha256>] [--run]";

fn err(code: i32, error_code: ErrorCode, message: String) -> GameBuildExecResult {
    GameBuildExecResult {
        exit_code: code,
        stdout: String::new(),
        stderr: format!(
            "{}\n",
            json!({"ok": false, "error": {"code": error_code, "message": message}})
        ),
    }
}

fn usage_err(message: String) -> GameBuildExecResult {
    err(2, ErrorCode::InvalidInput, message)
}

fn build_err(error: GameBuildError) -> GameBuildExecResult {
    let exit_code = match &error {
        GameBuildError::BlockedPlan { .. }
        | GameBuildError::StaleRevision { .. }
        | GameBuildError::NoStartScene => 1,
        _ => 2,
    };
    let mut payload = json!({
        "ok": false,
        "command": "build",
        "error": {"code": error.code(), "message": error.to_string()},
    });
    if let GameBuildError::BlockedPlan { lines } = &error {
        payload["error"]["diagnostics"] = json!(lines);
    }
    GameBuildExecResult {
        exit_code,
        stdout: String::new(),
        stderr: format!("{payload}\n"),
    }
}

/// Execute one `editor-build-cli` invocation in-process. `args`
/// excludes the program name.
pub fn execute(args: Vec<String>) -> GameBuildExecResult {
    let Some(command) = args.first() else {
        return usage_err(USAGE.to_string());
    };
    match command.as_str() {
        "build" => execute_build(args),
        "export" => execute_export(&args[1..]),
        "verify" => execute_verify(&args[1..]),
        other => usage_err(format!(
            "unknown game-build subcommand '{other}' (valid: build, export, verify)\n{USAGE}\n{EXPORT_USAGE}\n{VERIFY_USAGE}"
        )),
    }
}

fn execute_build(args: Vec<String>) -> GameBuildExecResult {
    let mut opts: HashMap<String, String> = HashMap::new();
    let mut run = false;
    let mut i = 1;
    while i < args.len() {
        let flag = &args[i];
        if flag == "--run" {
            run = true;
            i += 1;
            continue;
        }
        if !flag.starts_with("--") {
            return usage_err(format!(
                "unexpected argument '{flag}' (expected --flag value)\n{USAGE}"
            ));
        }
        let Some(value) = args.get(i + 1) else {
            return usage_err(format!("missing value for {flag}\n{USAGE}"));
        };
        opts.insert(flag.trim_start_matches("--").to_string(), value.clone());
        i += 2;
    }
    for flag in opts.keys() {
        if !matches!(
            flag.as_str(),
            "project-dir"
                | "out"
                | "template"
                | "profile"
                | "target"
                | "start-scene"
                | "expected-template-digest"
        ) {
            return usage_err(format!("unknown option --{flag}\n{USAGE}"));
        }
    }
    let (Some(project_dir), Some(out)) = (opts.get("project-dir"), opts.get("out")) else {
        return usage_err(format!(
            "missing required --project-dir <dir> and --out <dir>\n{USAGE}"
        ));
    };
    let root = Path::new(project_dir);
    if !root.is_dir() {
        return usage_err(format!(
            "project directory {} does not exist (build creates nothing inside the project; nothing changed)",
            root.display()
        ));
    }
    let project_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let store = match FilesystemProjectStore::new(root) {
        Ok(store) => Arc::new(store),
        Err(error) => return usage_err(format!("cannot open project store: {error}")),
    };
    let request = GameBuildRequest {
        project_root,
        out_dir: PathBuf::from(out),
        template: opts.get("template").map(PathBuf::from),
        profile: opts.get("profile").cloned(),
        target: opts.get("target").cloned(),
        start_scene: opts.get("start-scene").cloned(),
        expected_template_digest: opts.get("expected-template-digest").cloned(),
    };
    let report = match build_game(store.as_ref(), &request) {
        Ok(report) => report,
        Err(error) => return build_err(error),
    };

    let mut run_exit_code: Option<i32> = None;
    if run {
        // --run is the separate explicit permission to execute.
        let executable = report.out_dir.join(&report.executable);
        match Command::new(&executable).status() {
            Ok(status) => run_exit_code = status.code(),
            Err(error) => {
                return build_err(GameBuildError::Io(format!(
                    "build succeeded at {} but --run could not execute {}: {error}",
                    report.out_dir.display(),
                    executable.display()
                )));
            }
        }
    }
    let exit_code = run_exit_code.unwrap_or(0);
    GameBuildExecResult {
        exit_code,
        stdout: format!(
            "{}\n",
            json!({
                "ok": true,
                "command": "build",
                "out_dir": report.out_dir,
                "executable": report.executable,
                "start_scene": report.start_scene_path,
                "plan_fingerprint": report.plan_fingerprint,
                "profile": report.profile,
                "target": report.target,
                "project_name": report.project_name,
                "template": report.template,
                "files": report.files,
                "total_bytes": report.total_bytes,
                "build_info_sha256": report.build_info_sha256,
                "ran": run,
                "run_exit_code": run_exit_code,
            })
        ),
        stderr: String::new(),
    }
}

// ─── TASK-582: export (immutable build id -> tar.gz) + verify ───

const EXPORT_USAGE: &str = "usage: editor-build-cli export --build-dir <built-folder> --out <file.tar.gz> [--id <build-info-sha256|plan-fingerprint>] [--force]";
const VERIFY_USAGE: &str = "usage: editor-build-cli verify --tar <file.tar.gz>";

/// Named refusal for export/verify: stable machine `code`, a
/// human cause, and the process exit class (1 integrity /
/// compatibility / id, 2 usage / IO).
struct ExportFailure {
    code: &'static str,
    message: String,
    exit_code: i32,
}

impl ExportFailure {
    fn integrity(message: String) -> Self {
        Self { code: "integrity_mismatch", message, exit_code: 1 }
    }
    fn incompatible(message: String) -> Self {
        Self { code: "incompatible_target", message, exit_code: 1 }
    }
    fn io(message: String) -> Self {
        Self { code: "io", message, exit_code: 2 }
    }
}

fn export_err(command: &str, failure: ExportFailure) -> GameBuildExecResult {
    GameBuildExecResult {
        exit_code: failure.exit_code,
        stdout: String::new(),
        stderr: format!(
            "{}\n",
            json!({"ok": false, "command": command,
                   "error": {"code": failure.code, "message": failure.message}})
        ),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    editor_model::revision::revision_of_bytes(bytes)
}

fn read_file_named(path: &Path, what: &str) -> Result<Vec<u8>, ExportFailure> {
    std::fs::read(path).map_err(|e| {
        ExportFailure::integrity(format!(
            "essential {what} '{}' cannot be read ({e}); the package is incomplete — re-export or rebuild the game",
            path.display()
        ))
    })
}

/// Identity read back from a built folder's `BUILD-INFO.json`.
struct BuildIdentity {
    build_id: String,
    plan_fingerprint: String,
    project_name: Option<String>,
    executable: String,
    start_scene: String,
    profile: String,
    target: String,
    template_sha256: String,
    template_bytes: u64,
    files: Vec<serde_json::Value>,
    icon: Option<serde_json::Value>,
    controls: String,
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn find_icon(root: &Path, files: &[serde_json::Value]) -> Option<serde_json::Value> {
    let is_icon = |rel: &str| {
        let base = rel.rsplit('/').next().unwrap_or(rel).to_ascii_lowercase();
        base == "icon.png"
            || base == "icon.svg"
            || base == "icon.ico"
            || (base.starts_with("icon.") && base.len() <= "icon.webp".len())
    };
    // Prefer an icon the build itself shipped (recorded file).
    for file in files {
        if let Some(rel) = file.get("path").and_then(|p| p.as_str()) {
            if is_icon(rel) {
                return Some(file.clone());
            }
        }
    }
    // Otherwise any top-level icon file present in the folder.
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_icon(&name) && entry.path().is_file() {
                if let Ok(bytes) = std::fs::read(entry.path()) {
                    return Some(json!({"path": name, "bytes": bytes.len(),
                                        "sha256": sha256_hex(&bytes)}));
                }
            }
        }
    }
    None
}

fn extract_controls(root: &Path) -> String {
    if let Ok(text) = std::fs::read_to_string(root.join("README.txt")) {
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("Controls") {
                return trimmed.trim_end_matches(':').to_string();
            }
        }
    }
    "Controls (window): Left/Right arrows or A/D move, Space jump, P pause/resume, R restart, Esc/Q quit (declared by the BUILD-INFO README of TASK-580; see packaged README.txt)".to_string()
}

/// Verify a built folder against its own BUILD-INFO before any
/// packing/starting: digests, essentials, exec bits, target.
fn inspect_build(root: &Path) -> Result<BuildIdentity, ExportFailure> {
    let info_path = root.join("BUILD-INFO.json");
    let info_bytes = read_file_named(&info_path, "BUILD-INFO.json")?;
    let info: serde_json::Value = serde_json::from_slice(&info_bytes).map_err(|e| {
        ExportFailure::integrity(format!(
            "BUILD-INFO.json in '{}' does not parse ({e}); refusing to export an unidentified build",
            root.display()
        ))
    })?;
    let str_field = |key: &str| -> Result<String, ExportFailure> {
        info.get(key)
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .ok_or_else(|| {
                ExportFailure::integrity(format!(
                    "BUILD-INFO.json lacks string field '{key}'; refusing an unidentified build"
                ))
            })
    };
    let executable = str_field("executable")?;
    let start_scene = str_field("start_scene")?;
    let target = str_field("target")?;
    let files = info
        .get("files")
        .and_then(|v| v.as_array())
        .cloned()
        .ok_or_else(|| {
            ExportFailure::integrity(
                "BUILD-INFO.json lacks the files array; refusing to export".to_string(),
            )
        })?;
    // Every recorded file must exist with the recorded size+digest.
    for file in &files {
        let rel = file.get("path").and_then(|p| p.as_str()).unwrap_or_default();
        let want_sha = file.get("sha256").and_then(|v| v.as_str()).unwrap_or_default();
        let want_bytes = file.get("bytes").and_then(|v| v.as_u64()).unwrap_or(u64::MAX);
        let path = root.join(rel);
        let bytes = read_file_named(&path, "recorded file")?;
        if bytes.len() as u64 != want_bytes || sha256_hex(&bytes) != want_sha {
            return Err(ExportFailure::integrity(format!(
                "integrity mismatch on '{rel}': BUILD-INFO records {} bytes sha256 {want_sha} but the folder holds {} bytes sha256 {}; re-export from the untouched build folder (nothing was packed)",
                want_bytes,
                bytes.len(),
                sha256_hex(&bytes)
            )));
        }
    }
    // Essentials: player + launcher executable, start scene, docs.
    for rel in [
        "player".to_string(),
        executable.clone(),
        format!("data/{start_scene}"),
        "LICENSES.txt".to_string(),
        "SYSTEM-REQUIREMENTS.txt".to_string(),
        "README.txt".to_string(),
    ] {
        if !root.join(&rel).is_file() {
            return Err(ExportFailure::integrity(format!(
                "essential file '{rel}' is missing from the build folder; refusing before packing (re-run build, then export)"
            )));
        }
    }
    for rel in ["player", executable.as_str()] {
        if !is_executable(&root.join(rel)) {
            return Err(ExportFailure::integrity(format!(
                "essential executable '{rel}' has no executable bit in the build folder; refusing (permissions are part of the portable package)"
            )));
        }
    }
    crate::doctor::game_build::check_target_strings(
        &target,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
    .map_err(|e| ExportFailure::incompatible(e.to_string()))?;
    Ok(BuildIdentity {
        build_id: sha256_hex(&info_bytes),
        plan_fingerprint: str_field("plan_fingerprint").unwrap_or_default(),
        project_name: info.get("project_name").and_then(|v| v.as_str()).map(str::to_string),
        executable,
        start_scene,
        profile: str_field("profile").unwrap_or_default(),
        target,
        template_sha256: info.get("template").and_then(|t| t.get("sha256")).and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        template_bytes: info.get("template").and_then(|t| t.get("bytes")).and_then(|v| v.as_u64()).unwrap_or(0),
        icon: find_icon(root, &files),
        controls: extract_controls(root),
        files,
    })
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), ExportFailure> {
    std::fs::create_dir_all(dst)
        .map_err(|e| ExportFailure::io(format!("create {}: {e}", dst.display())))?;
    for entry in std::fs::read_dir(src)
        .map_err(|e| ExportFailure::io(format!("read {}: {e}", src.display())))?
    {
        let entry = entry.map_err(|e| ExportFailure::io(format!("read {}: {e}", src.display())))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let kind = entry.file_type()
            .map_err(|e| ExportFailure::io(format!("stat {}: {e}", from.display())))?;
        if kind.is_dir() {
            copy_tree(&from, &to)?;
        } else if kind.is_file() {
            std::fs::copy(&from, &to)
                .map_err(|e| ExportFailure::io(format!("copy {} -> {}: {e}", from.display(), to.display())))?;
        } else {
            return Err(ExportFailure::io(format!(
                "refusing non-regular entry '{}' in the build folder",
                from.display()
            )));
        }
    }
    Ok(())
}

fn unique_temp(tag: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("bevy2d-{tag}-{}-{n}", std::process::id()))
}

fn run_tar(args: &[String]) -> Result<(), ExportFailure> {
    let output = Command::new("tar")
        .args(args)
        .output()
        .map_err(|e| ExportFailure::io(format!("cannot run system tar (needed to pack/extract the portable package): {e}")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(ExportFailure::io(format!(
            "system tar failed (exit {}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// Pack `root` (already inspected) into `out_tar`. Assembled in a
/// staging copy so the build folder stays byte-identical; the
/// archive is written to a sibling temp file and renamed in.
fn pack_build(
    root: &Path,
    identity: &BuildIdentity,
    out_tar: &Path,
) -> Result<(u64, String), ExportFailure> {
    let top = if identity.executable.is_empty() { "game".to_string() } else { identity.executable.clone() };
    let staging = unique_temp("export-staging");
    let cleanup = |staging: &Path| {
        let _ = std::fs::remove_dir_all(staging);
    };
    let staged_root = staging.join(&top);
    if let Err(e) = copy_tree(root, &staged_root) {
        cleanup(&staging);
        return Err(e);
    }
    let export_info = json!({
        "format_version": "1",
        "task": "TASK-582",
        "package_status": "created_not_verified_on_target",
        "build_id": identity.build_id,
        "plan_fingerprint": identity.plan_fingerprint,
        "project_name": identity.project_name,
        "executable": identity.executable,
        "start_scene": identity.start_scene,
        "profile": identity.profile,
        "target": identity.target,
        "template": {"sha256": identity.template_sha256, "bytes": identity.template_bytes},
        "icon": identity.icon,
        "controls": identity.controls,
        "dependencies_declared": "SYSTEM-REQUIREMENTS.txt in this package (Linux host graphics stack for the window; no editor, Rust, Node or network needed)",
        "license_file": "LICENSES.txt",
        "system_requirements_file": "SYSTEM-REQUIREMENTS.txt",
        "build_info_sha256": identity.build_id,
        "files": identity.files,
        "created_on_host": {"os": std::env::consts::OS, "arch": std::env::consts::ARCH},
    });
    let info_text = format!("{}\n", serde_json::to_string_pretty(&export_info).unwrap_or_default());
    if let Err(e) = std::fs::write(staged_root.join("EXPORT-INFO.json"), info_text.as_bytes()) {
        cleanup(&staging);
        return Err(ExportFailure::io(format!("write EXPORT-INFO.json: {e}")));
    }
    #[cfg(unix)]
    for rel in ["player", identity.executable.as_str()] {
        use std::os::unix::fs::PermissionsExt;
        let path = staged_root.join(rel);
        if let Ok(meta) = std::fs::metadata(&path) {
            let mut perm = meta.permissions();
            perm.set_mode(perm.mode() | 0o755);
            let _ = std::fs::set_permissions(&path, perm);
        }
    }
    let parent = out_tar.parent().filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&parent)
        .map_err(|e| ExportFailure::io(format!("create {}: {e}", parent.display())))?;
    let tmp_tar = parent.join(format!(".{}.{}.tmp", out_tar.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "package.tar.gz".into()), std::process::id()));
    let args: Vec<String> = vec![
        "--sort=name".to_string(),
        "--owner=0".to_string(),
        "--group=0".to_string(),
        "--numeric-owner".to_string(),
        "--mtime=@0".to_string(),
        "-I".to_string(),
        "gzip -n".to_string(),
        "-cf".to_string(),
        tmp_tar.display().to_string(),
        "-C".to_string(),
        staging.display().to_string(),
        top.clone(),
    ];
    if let Err(e) = run_tar(&args) {
        let _ = std::fs::remove_file(&tmp_tar);
        cleanup(&staging);
        return Err(e);
    }
    cleanup(&staging);
    std::fs::rename(&tmp_tar, out_tar)
        .map_err(|e| ExportFailure::io(format!("install {} : {e}", out_tar.display())))?;
    let bytes = std::fs::read(out_tar)
        .map_err(|e| ExportFailure::io(format!("read {}: {e}", out_tar.display())))?;
    Ok((bytes.len() as u64, sha256_hex(&bytes)))
}

fn parse_opts(args: &[String], allowed: &[&str], usage: &str) -> Result<(std::collections::HashMap<String, String>, bool), GameBuildExecResult> {
    let mut opts: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        let flag = &args[i];
        if flag == "--force" {
            force = true;
            i += 1;
            continue;
        }
        if !flag.starts_with("--") {
            return Err(usage_err(format!("unexpected argument '{flag}' (expected --flag value)\n{usage}")));
        }
        let name = flag.trim_start_matches("--");
        if !allowed.contains(&name) {
            return Err(usage_err(format!("unknown option --{name}\n{usage}")));
        }
        let Some(value) = args.get(i + 1) else {
            return Err(usage_err(format!("missing value for {flag}\n{usage}")));
        };
        opts.insert(name.to_string(), value.clone());
        i += 2;
    }
    Ok((opts, force))
}

fn execute_export(args: &[String]) -> GameBuildExecResult {
    let (opts, force) = match parse_opts(args, &["build-dir", "out", "id"], EXPORT_USAGE) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let (Some(build_dir), Some(out)) = (opts.get("build-dir"), opts.get("out")) else {
        return usage_err(format!("missing required --build-dir <built-folder> and --out <file.tar.gz>\n{EXPORT_USAGE}"));
    };
    let root = Path::new(build_dir);
    if !root.is_dir() {
        return export_err("export", ExportFailure::integrity(format!(
            "build directory '{}' does not exist or is not a directory; export packs an existing TASK-580 build folder and never rebuilds a different project (nothing packed)",
            root.display()
        )));
    }
    let root_abs = crate::doctor::game_build::normalize_abs(root);
    let identity = match inspect_build(&root_abs) {
        Ok(i) => i,
        Err(f) => return export_err("export", f),
    };
    if let Some(want) = opts.get("id") {
        if want.as_str() != identity.build_id && want.as_str() != identity.plan_fingerprint {
            return export_err("export", ExportFailure {
                code: "build_id_mismatch",
                message: format!(
                    "--id {want} does not match this build (build_id {} / plan_fingerprint {}); refusing to export a different build than the immutable id named",
                    identity.build_id, identity.plan_fingerprint
                ),
                exit_code: 1,
            });
        }
    }
    let out_path = PathBuf::from(out);
    if out_path.exists() && !force {
        return export_err("export", ExportFailure::io(format!(
            "output '{}' already exists; refusing to overwrite an earlier export (choose a new name or pass --force)",
            out_path.display()
        )));
    }
    match pack_build(&root_abs, &identity, &out_path) {
        Ok((tar_bytes, tar_sha256)) => {
            let sidecar = PathBuf::from(format!("{}.sha256", out_path.display()));
            let line = format!("{}  {}\n", tar_sha256, out_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            let _ = std::fs::write(&sidecar, line);
            GameBuildExecResult {
                exit_code: 0,
                stdout: format!("{}\n", json!({
                    "ok": true, "command": "export",
                    "status": "created_not_verified_on_target",
                    "build_id": identity.build_id,
                    "plan_fingerprint": identity.plan_fingerprint,
                    "tar": out_path, "tar_bytes": tar_bytes, "tar_sha256": tar_sha256,
                    "sidecar": sidecar,
                    "executable": identity.executable,
                    "target": identity.target,
                    "icon": identity.icon.as_ref().and_then(|v| v.get("path")).cloned(),
                    "files": identity.files.len(),
                })),
                stderr: String::new(),
            }
        }
        Err(f) => export_err("export", f),
    }
}

fn execute_verify(args: &[String]) -> GameBuildExecResult {
    let (opts, _force) = match parse_opts(args, &["tar"], VERIFY_USAGE) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let Some(tar_path) = opts.get("tar") else {
        return usage_err(format!("missing required --tar <file.tar.gz>\n{VERIFY_USAGE}"));
    };
    match verify_tar(Path::new(tar_path)) {
        Ok(report) => GameBuildExecResult {
            exit_code: 0,
            stdout: format!("{report}\n"),
            stderr: String::new(),
        },
        Err(f) => export_err("verify", f),
    }
}

/// Consumer pre-flight over an extracted package copy: re-runs
/// the same BUILD-INFO inspection used at export time, plus the
/// EXPORT-INFO <-> BUILD-INFO binding and this host's target.
fn verify_tar(tar_path: &Path) -> Result<String, ExportFailure> {
    if !tar_path.is_file() {
        return Err(ExportFailure::integrity(format!(
            "package '{}' does not exist; nothing verified (create it with export first)",
            tar_path.display()
        )));
    }
    let extract_root = unique_temp("verify-extract");
    std::fs::create_dir_all(&extract_root)
        .map_err(|e| ExportFailure::io(format!("create {}: {e}", extract_root.display())))?;
    let args = vec![
        "-xzf".to_string(),
        tar_path.display().to_string(),
        "-C".to_string(),
        extract_root.display().to_string(),
    ];
    let outcome = run_tar(&args);
    if let Err(e) = outcome {
        let _ = std::fs::remove_dir_all(&extract_root);
        return Err(ExportFailure::integrity(format!(
            "package '{}' cannot be extracted ({}) — corrupt or truncated archive; cause shown before starting anything",
            tar_path.display(), e.message
        )));
    }
    // Package root = the directory holding BUILD-INFO.json.
    fn find_build_info(dir: &Path, depth: usize) -> Option<PathBuf> {
        if depth > 4 {
            return None;
        }
        let candidate = dir.join("BUILD-INFO.json");
        if candidate.is_file() {
            return Some(dir.to_path_buf());
        }
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if let Some(found) = find_build_info(&entry.path(), depth + 1) {
                    return Some(found);
                }
            }
        }
        None
    }
    let Some(package_root) = find_build_info(&extract_root, 0) else {
        let _ = std::fs::remove_dir_all(&extract_root);
        return Err(ExportFailure::integrity(
            "extracted package has no BUILD-INFO.json; it is not a TASK-580/582 game package — refusing before starting".to_string(),
        ));
    };
    let export_info_path = package_root.join("EXPORT-INFO.json");
    let export_info_bytes = match std::fs::read(&export_info_path) {
        Ok(b) => b,
        Err(_) => {
            let _ = std::fs::remove_dir_all(&extract_root);
            return Err(ExportFailure::integrity(
                "extracted package has no EXPORT-INFO.json; it was not created by TASK-582 export (or lost its manifest) — refusing before starting".to_string(),
            ));
        }
    };
    let export_info: serde_json::Value = serde_json::from_slice(&export_info_bytes).unwrap_or_default();
    let identity = inspect_build(&package_root);
    let icon_missing = match &identity {
        Ok(id) => id.icon.as_ref().map(|icon| {
            let rel = icon.get("path").and_then(|v| v.as_str()).unwrap_or_default();
            (!rel.is_empty() && !package_root.join(rel).is_file()).then(|| rel.to_string())
        }).flatten(),
        Err(_) => None,
    };
    let _ = std::fs::remove_dir_all(&extract_root);
    let identity = identity?;
    if let Some(rel) = icon_missing {
        return Err(ExportFailure::integrity(format!(
            "declared icon '{rel}' is missing from the package; refusing before starting"
        )));
    }
    let declared = export_info.get("build_id").and_then(|v| v.as_str()).unwrap_or_default();
    if declared != identity.build_id {
        return Err(ExportFailure::integrity(format!(
            "EXPORT-INFO build_id {declared} does not match BUILD-INFO sha256 {}; the package manifest and payload disagree — refusing before starting",
            identity.build_id
        )));
    }
    Ok(json!({
        "ok": true, "command": "verify",
        "status": "verified_on_this_host",
        "package_status": export_info.get("package_status").cloned().unwrap_or(json!("created_not_verified_on_target")),
        "build_id": identity.build_id,
        "plan_fingerprint": identity.plan_fingerprint,
        "target": identity.target,
        "executable": identity.executable,
        "host": {"os": std::env::consts::OS, "arch": std::env::consts::ARCH},
        "graphics": {
            "DISPLAY": std::env::var_os("DISPLAY").is_some(),
            "WAYLAND_DISPLAY": std::env::var_os("WAYLAND_DISPLAY").is_some(),
        },
        "files_verified": identity.files.len(),
        "icon": identity.icon.as_ref().and_then(|v| v.get("path")).cloned(),
        "note": "verified on this host only; other hosts (e.g. Bazzite, minimal Linux) remain NOT_RUN until run there",
    })
    .to_string())
}

#[cfg(test)]
mod export_verify_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_root(tag: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir()
            .join(format!("game-export-test-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&root).expect("temp root");
        root
    }

    fn set_exec(path: &Path) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
    }

    /// Hand-built TASK-580-shaped folder with a correct
    /// BUILD-INFO (digests recomputed over the written bytes).
    fn fake_build(dir: &Path, target: &str, with_icon: bool) -> PathBuf {
        let root = dir.join("test-game-build");
        std::fs::create_dir_all(root.join("data/scenes")).unwrap();
        std::fs::create_dir_all(root.join("data/resources")).unwrap();
        let mut contents: Vec<(String, Vec<u8>)> = vec![
            ("player".into(), b"#!/bin/sh\necho fake player \"$@\"\n".to_vec()),
            ("test-game".into(), b"#!/bin/sh\nexec \"$(dirname \"$0\")/player\" \"$@\"\n".to_vec()),
            ("data/scenes/main.scene.json".into(), b"{\"scene_id\":\"main\"}\n".to_vec()),
            ("data/resources/hero.png".into(), b"png-bytes".to_vec()),
            ("LICENSES.txt".into(), b"MIT OR Apache-2.0\n".to_vec()),
            ("SYSTEM-REQUIREMENTS.txt".into(), b"Linux x86_64, graphics stack\n".to_vec()),
            ("README.txt".into(), b"Test Game\nRun: ./test-game\n\nControls (window): Left/Right move, Space jump, R restart.\n".to_vec()),
        ];
        if with_icon {
            contents.push(("icon.png".into(), b"fake-png-icon".to_vec()));
        }
        let mut files = Vec::new();
        for (rel, bytes) in &contents {
            let path = root.join(rel);
            std::fs::write(&path, bytes).unwrap();
            if rel == "player" || rel == "test-game" {
                set_exec(&path);
            }
            files.push(json!({"path": rel, "bytes": bytes.len(), "sha256": sha256_hex(bytes)}));
        }
        files.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        let player_sha = files.iter().find(|f| f["path"] == "player").unwrap()["sha256"].as_str().unwrap().to_string();
        let info = json!({
            "format_version": "1", "task": "TASK-580", "project_name": "Test Game",
            "executable": "test-game", "start_scene": "scenes/main.scene.json",
            "plan_fingerprint": "fingerprint-test-582", "profile": "linux",
            "target": target,
            "template": {"sha256": player_sha, "bytes": 42, "capabilities": ["play-window"]},
            "files": files,
        });
        std::fs::write(root.join("BUILD-INFO.json"), format!("{}\n", serde_json::to_string_pretty(&info).unwrap())).unwrap();
        root
    }

    fn host_target() -> String {
        format!("linux-{}", std::env::consts::ARCH)
    }

    fn tar_extract(tar_path: &Path, dest: &Path) {
        std::fs::create_dir_all(dest).unwrap();
        let status = Command::new("tar")
            .args(["-xzf", &tar_path.display().to_string(), "-C", &dest.display().to_string()])
            .status()
            .expect("tar runs");
        assert!(status.success(), "tar extract ok");
    }

    #[test]
    fn game_build_export_packs_immutable_build_with_manifest() {
        let root = temp_root("pack");
        let build = fake_build(&root, &host_target(), true);
        let build_info_before = std::fs::read(build.join("BUILD-INFO.json")).unwrap();
        let player_before = std::fs::read(build.join("player")).unwrap();
        let out = root.join("exports/test-game.tar.gz");
        let result = execute(vec![
            "export".into(), "--build-dir".into(), build.display().to_string(),
            "--out".into(), out.display().to_string(),
        ]);
        assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
        let report: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
        assert_eq!(report["status"], "created_not_verified_on_target");
        assert_eq!(report["icon"], "icon.png");
        assert!(!report["tar_sha256"].as_str().unwrap().is_empty());
        // Sidecar digest matches the archive bytes.
        let tar_bytes = std::fs::read(&out).unwrap();
        let sidecar = std::fs::read_to_string(format!("{}.sha256", out.display())).unwrap();
        assert!(sidecar.starts_with(&sha256_hex(&tar_bytes)), "{sidecar}");
        // The build folder is byte-identical (never rebuilt/modified).
        assert_eq!(std::fs::read(build.join("BUILD-INFO.json")).unwrap(), build_info_before);
        assert_eq!(std::fs::read(build.join("player")).unwrap(), player_before);
        assert!(!build.join("EXPORT-INFO.json").exists(), "manifest goes in the tar, not the build");
        // Extracted package: manifest binds the same build id,
        // player keeps its executable bit, icon ships.
        let extract = root.join("extracted");
        tar_extract(&out, &extract);
        let pkg = extract.join("test-game");
        let export_info: serde_json::Value =
            serde_json::from_slice(&std::fs::read(pkg.join("EXPORT-INFO.json")).unwrap()).unwrap();
        assert_eq!(export_info["build_id"], sha256_hex(&build_info_before));
        assert_eq!(export_info["controls"].as_str().unwrap().contains("Left/Right"), true);
        assert!(pkg.join("icon.png").is_file());
        assert!(is_executable(&pkg.join("player")));
        assert!(is_executable(&pkg.join("test-game")));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_build_export_refuses_wrong_id_tamper_and_overwrite() {
        let root = temp_root("refuse");
        let build = fake_build(&root, &host_target(), false);
        let out = root.join("out.tar.gz");
        // Wrong immutable id: pack nothing.
        let wrong = execute(vec![
            "export".into(), "--build-dir".into(), build.display().to_string(),
            "--out".into(), out.display().to_string(), "--id".into(), "0".repeat(64),
        ]);
        assert_eq!(wrong.exit_code, 1);
        assert!(wrong.stderr.contains("build_id_mismatch"), "{}", wrong.stderr);
        assert!(!out.exists());
        // plan_fingerprint is accepted as the id too.
        let by_fingerprint = execute(vec![
            "export".into(), "--build-dir".into(), build.display().to_string(),
            "--out".into(), out.display().to_string(), "--id".into(), "fingerprint-test-582".into(),
        ]);
        assert_eq!(by_fingerprint.exit_code, 0, "{}", by_fingerprint.stderr);
        // Existing output refused without --force.
        let again = execute(vec![
            "export".into(), "--build-dir".into(), build.display().to_string(),
            "--out".into(), out.display().to_string(),
        ]);
        assert_eq!(again.exit_code, 2);
        assert!(again.stderr.contains("already exists"), "{}", again.stderr);
        // Tampered payload asset: integrity cause, nothing packed.
        std::fs::write(build.join("data/resources/hero.png"), b"tampered").unwrap();
        let out2 = root.join("out2.tar.gz");
        let tampered = execute(vec![
            "export".into(), "--build-dir".into(), build.display().to_string(),
            "--out".into(), out2.display().to_string(),
        ]);
        assert_eq!(tampered.exit_code, 1);
        assert!(tampered.stderr.contains("integrity mismatch"), "{}", tampered.stderr);
        assert!(tampered.stderr.contains("hero.png"), "{}", tampered.stderr);
        assert!(!out2.exists());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_build_export_is_deterministic_for_same_build_id() {
        let root = temp_root("deterministic");
        let build = fake_build(&root, &host_target(), true);
        let mut shas = Vec::new();
        for name in ["a.tar.gz", "b.tar.gz"] {
            let out = root.join(name);
            let result = execute(vec![
                "export".into(), "--build-dir".into(), build.display().to_string(),
                "--out".into(), out.display().to_string(),
            ]);
            assert_eq!(result.exit_code, 0, "{}", result.stderr);
            let report: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
            shas.push(report["tar_sha256"].as_str().unwrap().to_string());
            // Same build exported elsewhere carries the same id.
            assert_eq!(report["build_id"].as_str().unwrap().len(), 64);
        }
        assert_eq!(shas[0], shas[1], "same immutable build -> identical portable package");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_build_verify_accepts_good_package_and_names_tamper() {
        let root = temp_root("verify");
        let build = fake_build(&root, &host_target(), true);
        let out = root.join("pkg.tar.gz");
        let exported = execute(vec![
            "export".into(), "--build-dir".into(), build.display().to_string(),
            "--out".into(), out.display().to_string(),
        ]);
        assert_eq!(exported.exit_code, 0, "{}", exported.stderr);
        let verified = execute(vec!["verify".into(), "--tar".into(), out.display().to_string()]);
        assert_eq!(verified.exit_code, 0, "{}", verified.stderr);
        let report: serde_json::Value = serde_json::from_str(&verified.stdout).unwrap();
        assert_eq!(report["status"], "verified_on_this_host");
        assert_eq!(report["host"]["arch"], std::env::consts::ARCH);
        // Tamper inside a copy: verify names the cause pre-start.
        let extract = root.join("tamper-extract");
        tar_extract(&out, &extract);
        std::fs::write(extract.join("test-game/player"), b"evil").unwrap();
        let bad_tar = root.join("bad.tar.gz");
        let status = Command::new("tar")
            .args(["--sort=name", "--owner=0", "--group=0", "--numeric-owner", "-czf",
                   &bad_tar.display().to_string(), "-C", &extract.display().to_string(), "test-game"])
            .status()
            .expect("tar runs");
        assert!(status.success());
        let refused = execute(vec!["verify".into(), "--tar".into(), bad_tar.display().to_string()]);
        assert_eq!(refused.exit_code, 1);
        assert!(refused.stderr.contains("integrity mismatch"), "{}", refused.stderr);
        assert!(refused.stderr.contains("player"), "{}", refused.stderr);
        // Missing archive: named, exit 1.
        let missing = execute(vec!["verify".into(), "--tar".into(), root.join("nope.tar.gz").display().to_string()]);
        assert_eq!(missing.exit_code, 1);
        assert!(missing.stderr.contains("does not exist"), "{}", missing.stderr);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_build_verify_names_incompatible_target_before_start() {
        let root = temp_root("incompat");
        let other_arch = if std::env::consts::ARCH == "x86_64" { "aarch64" } else { "x86_64" };
        let build = fake_build(&root, &format!("linux-{other_arch}"), false);
        // Export itself refuses the foreign-arch build.
        let out = root.join("pkg.tar.gz");
        let refused_export = execute(vec![
            "export".into(), "--build-dir".into(), build.display().to_string(),
            "--out".into(), out.display().to_string(),
        ]);
        assert_eq!(refused_export.exit_code, 1);
        assert!(refused_export.stderr.contains("incompatible"), "{}", refused_export.stderr);
        assert!(!out.exists());
        // A hand-packed foreign package is named by verify too.
        let hand = root.join("hand.tar.gz");
        let status = Command::new("tar")
            .args(["-czf", &hand.display().to_string(), "-C", &root.display().to_string(), "test-game-build"])
            .status()
            .expect("tar runs");
        assert!(status.success());
        let refused = execute(vec!["verify".into(), "--tar".into(), hand.display().to_string()]);
        assert_eq!(refused.exit_code, 1);
        assert!(
            refused.stderr.contains("EXPORT-INFO") || refused.stderr.contains("incompatible"),
            "{}",
            refused.stderr
        );
        std::fs::remove_dir_all(&root).ok();
    }
}
