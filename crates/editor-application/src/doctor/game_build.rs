//! `game_build` — assemble a playable Linux folder from a resolved
//! distribution plan plus a precompiled player template (TASK-580,
//! PG-06 R16).
//!
//! The template is the already-built native `play-window` binary
//! (TASK-575): this module copies it into the output folder under
//! the name `player`, never compiles anything per project, and
//! pairs it with exactly the project data [`crate::doctor::game_plan`]
//! admits (the plan's recorded inputs, scenes and resolved
//! dependencies). A blocked plan builds nothing. On top of the
//! plan, the TASK-828 export gate refuses folders whose clips are
//! invalid/dangling or whose atlas would not ship, whose instance
//! pins are stale, or whose declared behaviour has no projection
//! in the exported player — always with the declaring scene and
//! field route, and never blocking a save (the gate is read-only).
//! [`verify_built_folder`] re-checks a finished folder against
//! its `BUILD-INFO.json`, so corrupting a shipped resource
//! invalidates the verification by name.
//!
//! Output layout (every path relative to the folder itself):
//!
//! ```text
//! <out>/
//!   <game-slug>              launcher script (executable); resolves
//!                            its own directory and execs the player
//!                            with --scene/--project, or --campaign
//!                            when the project carries a campaign
//!                            catalog (TASK-598), under data/
//!   player                   the template binary, renamed
//!   data/<store path>…       scenes, resources, manifest (only
//!                            what the plan admitted)
//!   BUILD-INFO.json          identity: plan fingerprint, profile,
//!                            target, template digest/sizes, and
//!                            per-file sizes + SHA-256 (the file
//!                            does not list its own hash)
//!   LICENSES.txt             template licence note + any project
//!                            licence files found at the store root
//!   SYSTEM-REQUIREMENTS.txt  host requirements for the folder
//!   README.txt               how to run + controls
//! ```
//!
//! Safety properties (AC#3):
//!
//! - **Atomic staging**: everything lands in a private sibling
//!   staging directory first. Only after the staging tree is
//!   complete and the plan fingerprint is re-verified against a
//!   fresh resolution (`stale_revision` aborts otherwise) is the
//!   folder swapped into place (old folder renamed aside, staging
//!   renamed in, old folder removed; a failed swap restores the
//!   old folder). Any failure or cancellation before the swap
//!   leaves the previous build byte-identical.
//! - **No editor/source/secret leakage**: files are admitted only
//!   from the plan's input set, and a deny-list (`.env*`,
//!   credential/secret/token names, progress saves, `.git`,
//!   Rust sources, editor lock/shadow files) excludes
//!   classification-only inputs and fails the build closed when
//!   such a path belongs to the must-ship set (scenes, resolved
//!   dependencies, manifest). Editor panel prefs and transfer
//!   receipts are likewise never shipped nor fingerprinted
//!   (TASK-618): the plan names them in `excluded_non_playable`
//!   and BUILD-INFO repeats the list as external traceability,
//!   while the receipt file itself stays beside the project.
//! - **Path collisions refused**: the output may not overlap the
//!   project root or contain the template file, and may not be an
//!   existing file.
//!
//! Template selection (AC#1, by destination/profile/capabilities/
//! digest): explicit path, else `$BEVY2D_PLAYER_TEMPLATE`, else
//! `$CARGO_TARGET_DIR/release/play-window`, else
//! `./target/release/play-window`. The candidate must be an
//! executable file that answers `--help` as `play-window`
//! (capability probe: ONE centralized run per build under a
//! 10 s deadline with process-group cleanup — TASK-649;
//! `scripts/build-game.sh` only locates/compiles the template
//! and never re-probes), its SHA-256 must match
//! `expected_template_digest` when given, the plan target must be
//! a Linux target compatible with this host, and the plan itself
//! (which already refuses unsupported capabilities with blocking
//! diagnostics) must be unblocked.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::doctor::game_plan::{
    GamePlan, GamePlanRequest, OmissionImpact, TemplateRequest, build_game_plan,
};
use crate::ports::project_store::ProjectStore;

/// Name of the environment override for the player template path.
pub const TEMPLATE_ENV: &str = "BEVY2D_PLAYER_TEMPLATE";

/// File name the template binary receives inside the output folder.
pub const PLAYER_NAME: &str = "player";

/// Request one `build_game` assembly.
#[derive(Debug, Clone)]
pub struct GameBuildRequest {
    /// Project root on the host filesystem (collision checks only;
    /// the data itself is read through the store).
    pub project_root: PathBuf,
    /// Output folder path (created or atomically replaced).
    pub out_dir: PathBuf,
    /// Explicit host path to the precompiled player template.
    pub template: Option<PathBuf>,
    /// Distribution profile override (forwarded to `game.plan`).
    pub profile: Option<String>,
    /// Distribution target override (forwarded to `game.plan`).
    pub target: Option<String>,
    /// Start scene override (forwarded to `game.plan`).
    pub start_scene: Option<String>,
    /// Required SHA-256 (hex) of the template binary, when pinned.
    pub expected_template_digest: Option<String>,
}

/// Resolved player template identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateInfo {
    /// Host path the template was copied from.
    pub source: PathBuf,
    /// SHA-256 hex of the template bytes.
    pub sha256: String,
    /// Template size in bytes.
    pub bytes: u64,
    /// Capabilities the candidate proved (identity probe) and the
    /// fixed TASK-575 contract it implements.
    pub capabilities: Vec<String>,
}

/// One file written into the output folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltFile {
    /// Folder-relative path (`player`, `data/scenes/…`, …).
    pub path: String,
    /// Size in bytes.
    pub bytes: u64,
    /// SHA-256 hex of the written bytes.
    pub sha256: String,
}

/// Identity of one completed build (also the `BUILD-INFO.json`
/// payload, plus `build_info_sha256` recorded in the report).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameBuildReport {
    /// Output folder path.
    pub out_dir: PathBuf,
    /// Launcher executable name inside the folder.
    pub executable: String,
    /// Store path of the start scene.
    pub start_scene_path: String,
    /// `game.plan` fingerprint the folder was built from.
    pub plan_fingerprint: String,
    /// Resolved distribution profile name.
    pub profile: String,
    /// Resolved distribution target.
    pub target: String,
    /// Project name from the plan, when known.
    pub project_name: Option<String>,
    /// Template identity.
    pub template: TemplateInfo,
    /// Every written file except `BUILD-INFO.json` itself.
    pub files: Vec<BuiltFile>,
    /// Sum of `files` bytes plus `BUILD-INFO.json` bytes.
    pub total_bytes: u64,
    /// SHA-256 hex of `BUILD-INFO.json`.
    pub build_info_sha256: String,
}

/// Why a build did not (or must not) produce a folder. Every
/// variant leaves the previous build untouched.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GameBuildError {
    /// No player template was found at any searched location.
    #[error("missing_template: {0}")]
    MissingTemplate(String),
    /// The template (or target) is not compatible with this build.
    #[error("incompatible_template: {0}")]
    IncompatibleTemplate(String),
    /// The resolved plan carries blocking diagnostics.
    #[error("blocked_plan: {}", .lines.join("; "))]
    BlockedPlan {
        /// Blocking diagnostic summaries (`kind: message`).
        lines: Vec<String>,
    },
    /// The plan resolved no start scene.
    #[error("no_start_scene: the plan resolved no start scene to launch")]
    NoStartScene,
    /// The project changed while the folder was being assembled.
    #[error(
        "stale_revision: plan fingerprint was {expected} but a fresh resolution gives {actual}; previous build preserved"
    )]
    StaleRevision {
        /// Fingerprint the assembly started from.
        expected: String,
        /// Fingerprint of the fresh resolution.
        actual: String,
    },
    /// Output/project/template paths collide.
    #[error("path_collision: {0}")]
    PathCollision(String),
    /// A deny-listed file would have been included.
    #[error("forbidden_inclusion: {0}")]
    ForbiddenInclusion(String),
    /// Host filesystem failure.
    #[error("io: {0}")]
    Io(String),
    /// Project store failure.
    #[error("store: {0}")]
    Store(String),
    /// A built folder no longer matches its `BUILD-INFO.json`
    /// (missing file, size or SHA-256 mismatch): the shipped
    /// bytes were corrupted after assembly (TASK-828 AC3).
    #[error("verification_failed: {0}")]
    VerificationFailed(String),
}

impl GameBuildError {
    /// Stable machine code for CLI/JSON consumers.
    pub fn code(&self) -> &'static str {
        match self {
            GameBuildError::MissingTemplate(_) => "missing_template",
            GameBuildError::IncompatibleTemplate(_) => "incompatible_template",
            GameBuildError::BlockedPlan { .. } => "blocked_plan",
            GameBuildError::NoStartScene => "no_start_scene",
            GameBuildError::StaleRevision { .. } => "stale_revision",
            GameBuildError::PathCollision(_) => "path_collision",
            GameBuildError::ForbiddenInclusion(_) => "forbidden_inclusion",
            GameBuildError::Io(_) => "io",
            GameBuildError::Store(_) => "store",
            GameBuildError::VerificationFailed(_) => "verification_failed",
        }
    }
}

/// Search order for the precompiled player template. An explicit
/// path is authoritative (only candidate); otherwise environment
/// and well-known locations are tried in order.
pub fn template_search_paths(explicit: Option<&Path>) -> Vec<PathBuf> {
    if let Some(path) = explicit {
        return vec![path.to_path_buf()];
    }
    let mut paths = Vec::new();
    if let Ok(env_path) = std::env::var(TEMPLATE_ENV) {
        if !env_path.is_empty() {
            paths.push(PathBuf::from(env_path));
        }
    }
    if let Ok(target_dir) = std::env::var("CARGO_TARGET_DIR") {
        if !target_dir.is_empty() {
            paths.push(
                PathBuf::from(target_dir)
                    .join("release")
                    .join("play-window"),
            );
        }
    }
    paths.push(PathBuf::from("target").join("release").join("play-window"));
    paths
}

/// Resolve the template candidate path (existence is probed
/// separately so a declared-but-missing path names itself).
pub fn resolve_template(explicit: Option<&Path>) -> Result<PathBuf, GameBuildError> {
    let searched = template_search_paths(explicit);
    for candidate in &searched {
        if candidate.is_file() {
            return Ok(candidate.clone());
        }
    }
    let searched_text = searched
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(GameBuildError::MissingTemplate(format!(
        "no precompiled player template (play-window) found; searched: {searched_text}; build it once with `cargo build --release -p editor-bevy --bin play-window` and pass --template <path>, set {TEMPLATE_ENV}, or place it at target/release/play-window (the template is compiled once and reused for every project; it is never compiled per project)"
    )))
}

/// Deadline for the single template capability probe
/// (TASK-649): a template whose `--help` does not answer within
/// this budget is incompatible, and its process group is
/// terminated so no probe process is left pending.
pub const TEMPLATE_PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// Cap on captured `--help` output per stream: the identity
/// check only needs a substring, so a template spewing output
/// cannot grow the probe's memory without bound.
const HELP_OUTPUT_CAP: u64 = 1 << 20;

/// Outcome of one bounded `--help` run.
struct HelpRun {
    status: std::process::ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Read a piped stream to EOF on its own thread (bounded by
/// `HELP_OUTPUT_CAP`) so polling `try_wait` never deadlocks
/// against a full pipe buffer.
fn spawn_reader<R: Read + Send + 'static>(stream: R) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stream.take(HELP_OUTPUT_CAP).read_to_end(&mut bytes);
        bytes
    })
}

/// SIGTERM/SIGKILL the probe child's whole process group: the
/// child was put in its own session at spawn (see
/// `run_template_help`), so `-pid` names its group — template
/// helpers included — and nothing else.
#[cfg(unix)]
fn terminate_probe(child: &mut std::process::Child) {
    let pid = child.id() as libc::pid_t;
    // SAFETY: signalling our own just-spawned probe child's group.
    unsafe {
        libc::kill(-pid, libc::SIGTERM);
    }
    let grace_deadline = Instant::now() + Duration::from_millis(500);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() < grace_deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => break,
        }
    }
    // SAFETY: same group, still our probe tree.
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
    }
    let _ = child.kill();
}

#[cfg(not(unix))]
fn terminate_probe(child: &mut std::process::Child) {
    let _ = child.kill();
}

/// Run `<template> --help` exactly once under a hard deadline.
/// The child starts in its own session/process group (unix) so
/// a timeout terminates the whole tree, grandchildren included.
/// Reader threads are joined only on the normal path: on the
/// timeout path the group kill closes their pipes, and a stray
/// pipe holder must never hang the probe.
fn run_template_help(path: &Path, timeout: Duration) -> Result<HelpRun, GameBuildError> {
    let mut command = Command::new(path);
    command
        .arg("--help")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: `setsid` only touches the child's own session
        // state before exec; a failure just leaves the probe in
        // our group, where the timeout fallback (`child.kill`)
        // still applies.
        unsafe {
            command.pre_exec(|| {
                let _ = libc::setsid();
                Ok(())
            });
        }
    }
    let mut child = command.spawn().map_err(|e| {
        GameBuildError::IncompatibleTemplate(format!(
            "player template '{}' cannot be executed: {e}",
            path.display()
        ))
    })?;
    let stdout_reader = child.stdout.take().map(spawn_reader);
    let stderr_reader = child.stderr.take().map(spawn_reader);
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    terminate_probe(&mut child);
                    let _ = child.wait();
                    return Err(GameBuildError::IncompatibleTemplate(format!(
                        "player template '{}' did not answer --help within {timeout:?} (probe timed out; process terminated, nothing built); refusing an unverified binary as game template",
                        path.display()
                    )));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                return Err(GameBuildError::IncompatibleTemplate(format!(
                    "player template '{}' cannot be executed: {e}",
                    path.display()
                )));
            }
        }
    };
    let join_reader = |handle: Option<std::thread::JoinHandle<Vec<u8>>>| {
        handle
            .map(|handle| handle.join().unwrap_or_default())
            .unwrap_or_default()
    };
    Ok(HelpRun {
        status,
        stdout: join_reader(stdout_reader),
        stderr: join_reader(stderr_reader),
    })
}

/// Probe a template candidate: executable file answering `--help`
/// as `play-window`, with recorded digest/size/capabilities.
///
/// TASK-649: this is the single capability probe for every entry
/// point (editor-build-cli, the GUI build operation, and
/// `scripts/build-game.sh`, which only locates/compiles the
/// template). `--help` runs exactly once per call under a hard
/// deadline (`TEMPLATE_PROBE_TIMEOUT`) with process-group
/// cleanup on timeout — probe is step 1 of `build_game`, before
/// any staging, so a slow or incompatible template fails with
/// `incompatible_template`, leaves no pending process, and
/// builds no partial package, identically on CLI and GUI.
pub fn probe_template(path: &Path) -> Result<TemplateInfo, GameBuildError> {
    probe_template_with_timeout(path, TEMPLATE_PROBE_TIMEOUT)
}

/// `probe_template` under an explicit deadline (production
/// callers use `TEMPLATE_PROBE_TIMEOUT`; tests pass a short one).
pub fn probe_template_with_timeout(
    path: &Path,
    timeout: Duration,
) -> Result<TemplateInfo, GameBuildError> {
    if !path.is_file() {
        return Err(GameBuildError::MissingTemplate(format!(
            "player template '{}' does not exist or is not a file; build it once with `cargo build --release -p editor-bevy --bin play-window`",
            path.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path)
            .map_err(|e| GameBuildError::Io(format!("stat {}: {e}", path.display())))?
            .permissions()
            .mode();
        if mode & 0o111 == 0 {
            return Err(GameBuildError::IncompatibleTemplate(format!(
                "player template '{}' is not executable (mode {mode:o}); chmod +x it or rebuild it",
                path.display()
            )));
        }
    }
    let help = run_template_help(path, timeout)?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&help.stdout),
        String::from_utf8_lossy(&help.stderr)
    );
    if !help.status.success() || !text.contains("play-window") {
        return Err(GameBuildError::IncompatibleTemplate(format!(
            "player template '{}' does not identify as play-window on --help (exit {}); refusing an unverified binary as game template",
            path.display(),
            help.status
        )));
    }
    let bytes =
        fs::read(path).map_err(|e| GameBuildError::Io(format!("read {}: {e}", path.display())))?;
    Ok(TemplateInfo {
        source: path.to_path_buf(),
        sha256: editor_model::revision::revision_of_bytes(&bytes),
        bytes: bytes.len() as u64,
        capabilities: vec![
            "play-window".to_string(),
            "profile=legacy".to_string(),
            "window".to_string(),
            "headless-script".to_string(),
        ],
    })
}

/// Pure destination check: the plan target must name Linux on this
/// host architecture (an explicit arch token must match exactly).
pub fn check_target_strings(
    plan_target: &str,
    host_os: &str,
    host_arch: &str,
) -> Result<(), GameBuildError> {
    let target = plan_target.to_ascii_lowercase();
    if host_os != "linux" {
        return Err(GameBuildError::IncompatibleTemplate(format!(
            "this build produces Linux folders from a Linux host; host OS is '{host_os}' (target '{plan_target}')"
        )));
    }
    if !target.starts_with("linux") {
        return Err(GameBuildError::IncompatibleTemplate(format!(
            "distribution target '{plan_target}' is not a Linux target; the precompiled play-window template only ships Linux folders here"
        )));
    }
    for known_arch in ["x86_64", "aarch64"] {
        if target.contains(known_arch) && known_arch != host_arch {
            return Err(GameBuildError::IncompatibleTemplate(format!(
                "distribution target '{plan_target}' names {known_arch} but this host/template is {host_arch}"
            )));
        }
    }
    Ok(())
}

/// Lexically absolutize + normalize a path (`.`, `..` folded; no
/// symlink resolution, so virtual roots in tests behave the same).
pub fn normalize_abs(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    a == b || a.starts_with(b) || b.starts_with(a)
}

/// Deny-list for folder inclusion: editor state, progress saves,
/// VCS data, Rust/editor sources and credential-shaped names must
/// never ship in a game folder (fail closed). Non-playable
/// provenance (editor panel prefs, transfer receipts —
/// TASK-618, see `game_plan::is_non_playable_store_path`) is
/// deny-listed here too: excluded from the folder, and a
/// must-ship member of that kind fails the build closed.
pub fn is_forbidden(store_path: &str) -> bool {
    if crate::doctor::game_plan::is_non_playable_store_path(store_path) {
        return true;
    }
    let segments: Vec<&str> = store_path.split('/').collect();
    if segments
        .iter()
        .any(|s| *s == ".git" || *s == ".editor-write.lock")
    {
        return true;
    }
    let Some(base) = segments.last().copied() else {
        return true;
    };
    let lower = base.to_ascii_lowercase();
    lower.starts_with(".env")
        || lower.contains("credential")
        || lower.contains("secret")
        || lower.contains("token")
        || lower == "progreso.json"
        || lower.contains("progress")
        || lower.ends_with(".rs")
        || lower.contains(".tmp-")
        || lower.ends_with(".tmp")
}

/// Filesystem-safe executable slug from a display name.
pub fn slugify(name: &str) -> String {
    fn base_letter(ch: char) -> char {
        match ch {
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            'ý' | 'ÿ' => 'y',
            other => other,
        }
    }
    let mut slug = String::new();
    for ch in name.chars() {
        let ch = base_letter(ch.to_lowercase().next().unwrap_or(ch));
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-').to_string();
    let slug = if slug.is_empty() {
        "game".to_string()
    } else {
        slug
    };
    match slug.as_str() {
        PLAYER_NAME
        | "data"
        | "build-info.json"
        | "licenses.txt"
        | "system-requirements.txt"
        | "readme.txt" => format!("{slug}-game"),
        _ => slug,
    }
}

/// Abort when a fresh plan resolution no longer matches the plan
/// the assembly started from (the project changed mid-build).
pub fn ensure_fresh(before: &GamePlan, after: &GamePlan) -> Result<(), GameBuildError> {
    if before.fingerprint != after.fingerprint {
        return Err(GameBuildError::StaleRevision {
            expected: before.fingerprint.clone(),
            actual: after.fingerprint.clone(),
        });
    }
    Ok(())
}

fn blocked_summaries(plan: &GamePlan) -> Vec<String> {
    plan.diagnostics
        .iter()
        .filter(|d| d.severity == crate::doctor::game_plan::PlanDiagnosticSeverity::Error)
        .map(|d| format!("{}: {}", d.kind.as_str(), d.message))
        .collect()
}

/// TASK-828 (Studio D02 AC3/AC4) export gate: the extra
/// distribution-only checks the shipped player needs beyond the
/// plan's blocking diagnostics. The plan stays a dry run (its
/// omissions remain vocabulary, never a save blocker — saving the
/// draft/project is never gated here); only assembling the folder
/// is refused, with one line per problem carrying its stable kind,
/// the declaring scene, the in-file route and the reason:
///
/// - `mandatory_without_projection`: a classified omission whose
///   impact on the exported player is mandatory behaviour
///   (component types the player route cannot carry). Placed
///   instances are excluded: their verbatim conversion is the
///   plan's documented route, and a stale pin is gated separately
///   below with its own identity.
/// - `invalid_clip` / `duplicate_clip`: an `animation_clips`
///   definition in a shipped scene fails
///   [`editor_model::animation_clip::AnimationClip::validate`]
///   (empty frames are the silent-empty-clip invalid delivery),
///   or two clips share one name.
/// - `missing_clip_atlas`: a clip's atlas image is not among the
///   plan's present inputs, so it would not ship — a mandatory
///   material without projection.
/// - `dangling_clip_binding`: an `editor.Sprite2D` `clip` value
///   names no clip defined in the same scene.
/// - `incompatible_instance`: a placed instance pins an asset
///   version the asset document no longer has.
///
/// Read-only over the store: a blocked export never rewrites the
/// project, so the unfinished work remains guardable/savable.
fn export_gate_lines(plan: &GamePlan, store: &dyn ProjectStore) -> Vec<String> {
    let mut lines = Vec::new();
    for omission in &plan.omissions {
        if omission.player == OmissionImpact::MandatoryBehavior
            && !omission.origin_ref.starts_with("instances[")
        {
            lines.push(format!(
                "mandatory_without_projection: {} ({}) '{}' has no projection in the exported player; the shipped game would lose mandatory behaviour declared here — remove the component, port it to a carried type, or keep exporting without it (saving the project is not blocked)",
                omission.origin_path, omission.origin_ref, omission.reference
            ));
        }
    }
    // Present inputs are the truth of what the folder can ship.
    let present: BTreeSet<&str> = plan
        .inputs
        .iter()
        .filter(|input| input.revision != "<absent>")
        .map(|input| input.path.as_str())
        .collect();
    let atlas_resolves = |atlas: &str| -> bool {
        if atlas.contains('/') {
            present.contains(atlas)
        } else {
            present.contains(format!("resources/{atlas}").as_str())
                || present.contains(atlas)
                || present
                    .iter()
                    .any(|path| path.ends_with(&format!("/{atlas}")))
        }
    };
    for scene in &plan.scenes {
        let Ok(bytes) = store.read(&scene.path) else {
            continue;
        };
        let Ok(doc) = serde_json::from_slice::<editor_model::document::SceneDocument>(&bytes)
        else {
            continue;
        };
        let clips = doc.animation_clips();
        let mut seen_names: BTreeSet<&str> = BTreeSet::new();
        for (index, clip) in clips.iter().enumerate() {
            let label = if clip.name.trim().is_empty() {
                format!("#{index}")
            } else {
                clip.name.clone()
            };
            if !clip.name.trim().is_empty() && !seen_names.insert(clip.name.as_str()) {
                lines.push(format!(
                    "duplicate_clip: {} (animation_clips[{index}]) animation clip '{label}' is defined more than once in this scene; entity bindings would be ambiguous — remove the duplicate (saving the project is not blocked)",
                    scene.path
                ));
            }
            if let Err(reason) = clip.validate() {
                lines.push(format!(
                    "invalid_clip: {} (animation_clips[{index}]) clip '{label}': {reason}; fix or remove the clip in the editor (saving the project is not blocked)",
                    scene.path
                ));
            }
            if !clip.atlas.trim().is_empty() && !atlas_resolves(clip.atlas.trim()) {
                lines.push(format!(
                    "missing_clip_atlas: {} (animation_clips[{index}].atlas) clip '{label}' atlas '{}' is not present in the project, so it cannot ship in the exported game — import the atlas or fix the clip (saving the project is not blocked)",
                    scene.path, clip.atlas
                ));
            }
        }
        let defined: BTreeSet<&str> = clips.iter().map(|clip| clip.name.as_str()).collect();
        for entity in &doc.entities {
            for component in &entity.components {
                if component.type_id.as_str() != "editor.Sprite2D" {
                    continue;
                }
                let Some(clip_name) = component
                    .values
                    .get("clip")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                else {
                    continue;
                };
                if !defined.contains(clip_name) {
                    lines.push(format!(
                        "dangling_clip_binding: {} (entities[{}].components[editor.Sprite2D].values.clip) clip '{clip_name}' is not defined in this scene; the bound sprite would ship without its animation — define the clip or unbind it (saving the project is not blocked)",
                        scene.path,
                        entity.id.as_str()
                    ));
                }
            }
        }
        for (instance_id, instance) in &doc.instances {
            let Some(destination) = plan
                .dependencies
                .iter()
                .filter(|dep| {
                    dep.kind == "scene_asset"
                        && dep.resolved
                        && dep.reference == instance.asset_ref.as_str()
                })
                .map(|dep| dep.destination.clone())
                .min()
            else {
                continue;
            };
            let current = store
                .read(&destination)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .and_then(|value| value.get("version").and_then(serde_json::Value::as_u64));
            if let Some(current) = current
                && current != u64::from(instance.asset_version_seen)
            {
                lines.push(format!(
                    "incompatible_instance: {} (instances[{}].asset_ref) instance pins asset '{}' v{} but the asset is v{current}; overrides may be stale on export — re-place the instance to refresh the pin (saving the project is not blocked)",
                    scene.path,
                    instance_id.as_str(),
                    instance.asset_ref.as_str(),
                    instance.asset_version_seen
                ));
            }
        }
    }
    lines.sort();
    lines.dedup();
    lines
}

/// Re-verify a built folder against its own `BUILD-INFO.json`
/// (TASK-828 AC3): every listed file must still exist with the
/// recorded size and SHA-256. Corrupting any shipped resource
/// therefore invalidates the verification with the offending
/// folder-relative path named. `BUILD-INFO.json` itself is not
/// listed (by contract) and is not hashed here.
pub fn verify_built_folder(out_dir: &Path) -> Result<Vec<BuiltFile>, GameBuildError> {
    let info_path = out_dir.join("BUILD-INFO.json");
    let info_bytes =
        fs::read(&info_path).map_err(|e| io_err(&format!("read {}", info_path.display()), e))?;
    let info: serde_json::Value = serde_json::from_slice(&info_bytes).map_err(|e| {
        GameBuildError::VerificationFailed(format!(
            "BUILD-INFO.json in '{}' is not valid JSON: {e}",
            out_dir.display()
        ))
    })?;
    let Some(files) = info.get("files").and_then(serde_json::Value::as_array) else {
        return Err(GameBuildError::VerificationFailed(format!(
            "BUILD-INFO.json in '{}' carries no files inventory",
            out_dir.display()
        )));
    };
    let mut verified = Vec::new();
    for entry in files {
        let path = entry
            .get("path")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        if path.is_empty() || Path::new(&path).is_absolute() || path.split('/').any(|s| s == "..") {
            return Err(GameBuildError::VerificationFailed(format!(
                "BUILD-INFO.json lists unsafe path '{path}'; refusing to verify outside the folder"
            )));
        }
        let expected_bytes = entry.get("bytes").and_then(serde_json::Value::as_u64);
        let expected_sha = entry
            .get("sha256")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let actual = fs::read(out_dir.join(&path)).map_err(|e| {
            GameBuildError::VerificationFailed(format!(
                "'{path}' is missing from the built folder ({}): {e}",
                out_dir.display()
            ))
        })?;
        let actual_sha = editor_model::revision::revision_of_bytes(&actual);
        if expected_bytes != Some(actual.len() as u64) || expected_sha != actual_sha {
            return Err(GameBuildError::VerificationFailed(format!(
                "'{path}' does not match BUILD-INFO.json (expected {} bytes sha256 {expected_sha}, found {} bytes sha256 {actual_sha}); the shipped resource was corrupted or replaced",
                expected_bytes.map_or_else(|| "?".to_string(), |n| n.to_string()),
                actual.len()
            )));
        }
        verified.push(BuiltFile {
            path,
            bytes: actual.len() as u64,
            sha256: actual_sha,
        });
    }
    Ok(verified)
}

/// The exact store-path set the plan admits: every ordered scene,
/// resolved dependency destination and the manifest (the
/// must-ship set), plus recorded inputs that exist. A deny-listed
/// must-ship member fails the build closed; a deny-listed
/// classification-only input (e.g. a progress save the plan reads
/// but never distributes) is excluded, never shipped.
pub fn collect_files(plan: &GamePlan) -> Result<BTreeSet<String>, GameBuildError> {
    let mut must_ship: BTreeSet<String> = BTreeSet::new();
    for scene in &plan.scenes {
        must_ship.insert(scene.path.clone());
    }
    for dep in &plan.dependencies {
        if dep.resolved {
            must_ship.insert(dep.destination.clone());
        }
    }
    if let Some(manifest) = &plan.manifest_path {
        must_ship.insert(manifest.clone());
    }
    for path in &must_ship {
        if is_forbidden(path) {
            return Err(GameBuildError::ForbiddenInclusion(format!(
                "'{path}' is deny-listed (progress, editor source, credential-shaped data, editor prefs or transfer receipts never ship in a game folder)"
            )));
        }
    }
    let mut files: BTreeSet<String> = must_ship;
    for input in &plan.inputs {
        if input.revision != "<absent>" && !is_forbidden(&input.path) {
            files.insert(input.path.clone());
        }
    }
    for path in &files {
        if path.is_empty() || Path::new(path).is_absolute() || path.split('/').any(|s| s == "..") {
            return Err(GameBuildError::ForbiddenInclusion(format!(
                "plan admitted unsafe store path '{path}'; refusing to stage it"
            )));
        }
        if is_forbidden(path) {
            return Err(GameBuildError::ForbiddenInclusion(format!(
                "'{path}' is deny-listed (progress, editor source, credential-shaped data, editor prefs or transfer receipts never ship in a game folder)"
            )));
        }
    }
    Ok(files)
}

fn io_err(context: &str, error: std::io::Error) -> GameBuildError {
    GameBuildError::Io(format!("{context}: {error}"))
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<BuiltFile, GameBuildError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| io_err(&format!("create {}", parent.display()), e))?;
    }
    fs::write(path, bytes).map_err(|e| io_err(&format!("write {}", path.display()), e))?;
    Ok(BuiltFile {
        path: String::new(),
        bytes: bytes.len() as u64,
        sha256: editor_model::revision::revision_of_bytes(bytes),
    })
}

fn set_executable(path: &Path) -> Result<(), GameBuildError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perm = fs::metadata(path)
            .map_err(|e| io_err(&format!("stat {}", path.display()), e))?
            .permissions();
        perm.set_mode(perm.mode() | 0o755);
        fs::set_permissions(path, perm)
            .map_err(|e| io_err(&format!("chmod {}", path.display()), e))?;
    }
    Ok(())
}

fn unique_sibling(out: &Path, tag: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let parent = out.parent().unwrap_or_else(|| Path::new("."));
    let name = out
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "game".to_string());
    parent.join(format!(".{name}.{tag}-{}-{n}", std::process::id()))
}

fn project_license_files(store: &dyn ProjectStore) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    if let Ok(entries) = store.list("") {
        for entry in entries {
            let path = entry.path;
            let base = path
                .rsplit('/')
                .next()
                .unwrap_or(&path)
                .to_ascii_uppercase();
            if (base.starts_with("LICENSE") || base.starts_with("COPYING") || base == "NOTICE")
                && !is_forbidden(&path)
                && let Ok(bytes) = store.read(&path)
            {
                found.push((path, bytes));
            }
        }
    }
    found.sort();
    found
}

fn licenses_text(store: &dyn ProjectStore, template: &TemplateInfo) -> String {
    let mut text = format!(
        "Player template\n\
         ---------------\n\
         The `player` binary in this folder is a precompiled play-window\n\
         binary built from this workspace (bevy-2d-editor).\n\
         Template SHA-256: {}\n\
         Workspace licence: MIT OR Apache-2.0 (see the workspace LICENSE\n\
         where you obtained the editor).\n",
        template.sha256
    );
    for (path, bytes) in project_license_files(store) {
        text.push_str(&format!("\nProject file: {path}\n---\n"));
        text.push_str(&String::from_utf8_lossy(&bytes));
        text.push('\n');
    }
    text
}

fn system_requirements_text(template: &TemplateInfo, launch: &LaunchMode) -> String {
    let headless_line = match launch {
        LaunchMode::Scene => "`./<game> --headless --inputs .`",
        LaunchMode::Campaign { .. } => "`./<game> --headless` (campaign chain)",
    };
    format!(
        "System requirements\n\
         -------------------\n\
         - Linux {} (folder built for this host architecture)\n\
         - For the windowed game: a GPU/display driver able to open a\n\
           native window (the player uses the system graphics stack;\n\
           no editor, Rust, Node or network access is needed)\n\
         - For a headless smoke run: {headless_line}\n\
         - Player template: {} bytes, SHA-256 {}\n",
        std::env::consts::ARCH,
        template.bytes,
        template.sha256
    )
}

fn readme_text(game: &str, start_scene_path: &str, launch: &LaunchMode) -> String {
    let (start_block, headless_line) = match launch {
        LaunchMode::Scene => (
            format!("Start scene: data/{start_scene_path}\n"),
            format!("Headless check: ./{game} --headless --inputs .   (prints RESULT line)\n"),
        ),
        LaunchMode::Campaign { catalog_path, .. } => (
            format!(
                "Start scene: data/{start_scene_path}\n\
                 Campaign: data/{catalog_path} — opening the game starts the campaign at its entry level (or resumes saved progress); every win advances to the next level.\n"
            ),
            format!(
                "Headless check: ./{game} --headless   (runs the campaign chain when the folder ships win scripts)\n"
            ),
        ),
    };
    format!(
        "{game}\n\
         {underline}\n\
         Run: ./{game}   (double-clicking or executing ./{game} works from any directory;\n\
         all game data resolves relative to the executable)\n\n\
         {start_block}\n\
         Controls (window): Left/Right arrows or A/D move, Space jump,\n\
         P pause/resume, R restart, Esc/Q quit.\n\n\
         {headless_line}\n\
         See BUILD-INFO.json for the exact build identity.\n",
        underline = "-".repeat(game.chars().count().max(3))
    )
}

/// How the packaged launcher must start the player
/// (TASK-598): a single resolved scene, or the campaign
/// catalog the project carries. A campaign launch lets the
/// player own the chain (entry level, resume from saved
/// progress, win-to-next transitions) instead of freezing the
/// plan's start scene into the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
enum LaunchMode {
    /// Classic single-scene startup: `--scene <resolved>`.
    Scene,
    /// Catalog startup: `--campaign <catalog>`, plus
    /// `--from <level>` only when the plan explicitly chose a
    /// non-entry level (an explicit entry choice and the
    /// default both keep resume-from-save semantics).
    Campaign {
        catalog_path: String,
        level_ids: Vec<String>,
        from_level: Option<String>,
    },
}

/// One catalog level as the launcher contract reads it:
/// `(id, next, has_next_field)`, mirroring the player catalog
/// rule (explicit `next` when present, else catalog order).
type CatalogLevelShape = (String, Option<String>, bool);

/// The campaign-catalog shape inside a JSON document:
/// a non-empty `levels` array of objects with a non-empty
/// string `id` (the same shape the player parses).
fn parse_catalog_shape(bytes: &[u8]) -> Option<Vec<CatalogLevelShape>> {
    let doc: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let levels = doc.get("levels")?.as_array()?;
    if levels.is_empty() {
        return None;
    }
    let mut shape = Vec::new();
    for level in levels {
        let id = level.get("id")?.as_str()?.trim();
        if id.is_empty() {
            return None;
        }
        let (next, has_next_field) = match level.get("next") {
            None => (None, false),
            Some(serde_json::Value::Null) => (None, true),
            Some(serde_json::Value::String(s)) => (Some(s.trim().to_string()), true),
            Some(_) => return None,
        };
        shape.push((id.to_string(), next, has_next_field));
    }
    Some(shape)
}

/// Successor of `levels[index]` under the player chain rule.
fn catalog_successor(levels: &[CatalogLevelShape], index: usize) -> Option<String> {
    let (_, next, has_next_field) = &levels[index];
    if *has_next_field {
        next.clone()
    } else {
        levels.get(index + 1).map(|(id, _, _)| id.clone())
    }
}

/// Entry levels of a catalog: ids no other level points to.
/// Exactly one is unambiguous; zero (cycle) or several are not.
fn catalog_entry_levels(levels: &[CatalogLevelShape]) -> Vec<String> {
    let targeted: BTreeSet<String> = (0..levels.len())
        .filter_map(|index| catalog_successor(levels, index))
        .collect();
    levels
        .iter()
        .map(|(id, _, _)| id.clone())
        .filter(|id| !targeted.contains(id))
        .collect()
}

/// The catalog level an explicit plan start (`--start-scene`)
/// names: a level id, its conventional store path, or a
/// `…/<id>.scene.json` scene path.
fn match_catalog_level(levels: &[CatalogLevelShape], requested: &str) -> Option<String> {
    if levels.iter().any(|(id, _, _)| id == requested) {
        return Some(requested.to_string());
    }
    let scene_file = |id: &str| format!("{id}.scene.json");
    let requested_file = requested.rsplit('/').next().unwrap_or(requested);
    levels
        .iter()
        .map(|(id, _, _)| id)
        .find(|id| {
            requested == &format!("scenes/{}", scene_file(id)) || requested_file == scene_file(id)
        })
        .cloned()
}

/// Resolve how the packaged launcher starts the player from
/// the plan's admitted inputs and the plan's explicit start
/// choice (TASK-598, AC3):
/// - no campaign catalog in the project: single-scene launch;
/// - one catalog with a unique entry: campaign launch (the
///   explicit choice of a non-entry level adds `--from`);
/// - an explicit start naming a scene outside every catalog:
///   single-scene launch, preserved as chosen;
/// - an ambiguous catalog (several catalogs, or no unique
///   entry) without a resolvable explicit choice: blocked
///   plan demanding the choice in the plan.
fn resolve_launch_mode(
    store: &dyn ProjectStore,
    plan: &GamePlan,
    requested_start: Option<&str>,
) -> Result<LaunchMode, GameBuildError> {
    let mut catalogs: Vec<(String, Vec<CatalogLevelShape>)> = Vec::new();
    for input in &plan.inputs {
        if !input.path.ends_with(".json") || input.revision == "<absent>" {
            continue;
        }
        let Ok(bytes) = store.read(&input.path) else {
            continue;
        };
        if let Some(levels) = parse_catalog_shape(&bytes) {
            catalogs.push((input.path.clone(), levels));
        }
    }
    if catalogs.is_empty() {
        return Ok(LaunchMode::Scene);
    }
    let explicit_matches: Vec<(usize, String)> = requested_start
        .map(|requested| {
            catalogs
                .iter()
                .enumerate()
                .filter_map(|(index, (_, levels))| {
                    match_catalog_level(levels, requested).map(|id| (index, id))
                })
                .collect()
        })
        .unwrap_or_default();
    if requested_start.is_some() && explicit_matches.is_empty() {
        return Ok(LaunchMode::Scene);
    }
    let ambiguous = |detail: String| GameBuildError::BlockedPlan {
        lines: vec![format!(
            "ambiguous_campaign: {detail}; pass --start-scene <level-id> in the plan to choose where the campaign starts"
        )],
    };
    if catalogs.len() == 1 {
        let (catalog_path, levels) = catalogs.into_iter().next().expect("one catalog");
        let roots = catalog_entry_levels(&levels);
        let from_level = match (roots.len(), explicit_matches.first()) {
            (1, Some((_, id))) => (id != &roots[0]).then(|| id.clone()),
            (1, None) => None,
            (_, Some((_, id))) => Some(id.clone()),
            (_, None) => {
                return Err(ambiguous(format!(
                    "catalog '{catalog_path}' has {} entry levels ({})",
                    roots.len(),
                    roots.join(", ")
                )));
            }
        };
        return Ok(LaunchMode::Campaign {
            catalog_path,
            level_ids: levels.iter().map(|(id, _, _)| id.clone()).collect(),
            from_level,
        });
    }
    match explicit_matches.len() {
        1 => {
            let (index, id) = explicit_matches.into_iter().next().expect("one match");
            let (catalog_path, levels) = catalogs.into_iter().nth(index).expect("match index");
            let roots = catalog_entry_levels(&levels);
            let from_level = if roots.len() == 1 && roots[0] == id {
                None
            } else {
                Some(id)
            };
            Ok(LaunchMode::Campaign {
                catalog_path,
                level_ids: levels.iter().map(|(id, _, _)| id.clone()).collect(),
                from_level,
            })
        }
        _ => Err(ambiguous(format!(
            "project carries {} campaign catalogs ({})",
            catalogs.len(),
            catalogs
                .iter()
                .map(|(path, _)| path.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// Admit the catalog's headless win scripts
/// (`scripts/<level>.win.txt` beside the catalog, the
/// player's convention) when the project carries them, so
/// the intact package can run its `--campaign` chain
/// headlessly without copying QA files in afterwards.
fn admit_campaign_scripts(
    store: &dyn ProjectStore,
    admitted: &mut BTreeSet<String>,
    catalog_path: &str,
    level_ids: &[String],
) -> Result<(), GameBuildError> {
    let known: BTreeSet<String> = store
        .list("")
        .map_err(|e| GameBuildError::Store(e.to_string()))?
        .iter()
        .map(|entry| entry.path.clone())
        .collect();
    let dir_prefix = match catalog_path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/"),
        None => String::new(),
    };
    for id in level_ids {
        let script_path = format!("{dir_prefix}scripts/{id}.win.txt");
        if known.contains(&script_path) && !is_forbidden(&script_path) {
            admitted.insert(script_path);
        }
    }
    Ok(())
}

fn launcher_script(slug: &str, start_scene_path: &str, launch: &LaunchMode) -> String {
    let args = match launch {
        LaunchMode::Scene => {
            format!("--scene \"$DIR/data/{start_scene_path}\" --project \"$DIR/data\" ")
        }
        LaunchMode::Campaign {
            catalog_path,
            from_level,
            ..
        } => {
            let from_clause = match from_level {
                Some(level) => format!("--from {level} "),
                None => String::new(),
            };
            format!("--campaign \"$DIR/data/{catalog_path}\" --project \"$DIR/data\" {from_clause}")
        }
    };
    format!(
        "#!/bin/sh\n\
         # {slug} — generated by editor-build-cli (TASK-580).\n\
         # Game data resolves relative to this executable, never the cwd.\n\
         DIR=$(CDPATH= cd -- \"$(dirname -- \"$0\")\" && pwd)\n\
         exec \"$DIR/{PLAYER_NAME}\" {args}\"$@\"\n"
    )
}

/// Assemble the playable folder atomically. On any error the
/// previous folder at `out_dir` (if any) is preserved untouched.
pub fn build_game(
    store: &dyn ProjectStore,
    request: &GameBuildRequest,
) -> Result<GameBuildReport, GameBuildError> {
    // 1. Template: resolve, probe capabilities, pin digest.
    let template_path = resolve_template(request.template.as_deref())?;
    let template = probe_template(&template_path)?;
    if let Some(expected) = &request.expected_template_digest
        && expected.to_ascii_lowercase() != template.sha256
    {
        return Err(GameBuildError::IncompatibleTemplate(format!(
            "template digest mismatch: expected {expected}, probed template {} has {}",
            template_path.display(),
            template.sha256
        )));
    }

    // 2. Path collisions (before anything is written).
    let out_dir = normalize_abs(&request.out_dir);
    let project_root = normalize_abs(&request.project_root);
    let template_abs = normalize_abs(&template_path);
    if paths_overlap(&out_dir, &project_root) {
        return Err(GameBuildError::PathCollision(format!(
            "output '{}' overlaps project directory '{}'; build outside the project tree",
            out_dir.display(),
            project_root.display()
        )));
    }
    if template_abs.starts_with(&out_dir) {
        return Err(GameBuildError::PathCollision(format!(
            "output '{}' contains the template '{}'; choose a folder that does not contain the player binary",
            out_dir.display(),
            template_abs.display()
        )));
    }
    if out_dir.exists() && !out_dir.is_dir() {
        return Err(GameBuildError::PathCollision(format!(
            "output '{}' exists and is not a directory",
            out_dir.display()
        )));
    }
    let parent = out_dir
        .parent()
        .ok_or_else(|| {
            GameBuildError::PathCollision(format!(
                "output '{}' has no parent directory",
                out_dir.display()
            ))
        })?
        .to_path_buf();
    fs::create_dir_all(&parent).map_err(|e| io_err(&format!("create {}", parent.display()), e))?;

    // 3. Plan (the template is declared so the plan itself checks
    //    destination/profile consistency); blocked plans build
    //    nothing.
    let plan_request = GamePlanRequest {
        profile: request.profile.clone(),
        target: request.target.clone(),
        template: Some(TemplateRequest::HostPath(template_path.clone())),
        start_scene: request.start_scene.clone(),
    };
    let plan =
        build_game_plan(store, &plan_request).map_err(|e| GameBuildError::Store(e.to_string()))?;
    if plan.is_blocked() {
        return Err(GameBuildError::BlockedPlan {
            lines: blocked_summaries(&plan),
        });
    }
    check_target_strings(
        &plan.profile.target,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )?;
    let start_scene = plan
        .start_scene
        .clone()
        .ok_or(GameBuildError::NoStartScene)?;
    // TASK-828 (D02 AC3/AC4): distribution-only export gate —
    // invalid/dangling clips, unshippable clip atlases, stale
    // instance pins and mandatory behaviour with no player
    // projection block the folder (never the save) with the
    // declaring scene, field route and reason per line.
    let gate_lines = export_gate_lines(&plan, store);
    if !gate_lines.is_empty() {
        return Err(GameBuildError::BlockedPlan { lines: gate_lines });
    }
    // TASK-598: a project carrying a campaign catalog launches
    // its catalog (entry/resume/chain owned by the player),
    // not the plan's single start scene; an explicit plan
    // choice of a non-catalog scene keeps scene startup, and
    // an ambiguous catalog without a choice blocks the build.
    let launch_mode = resolve_launch_mode(store, &plan, request.start_scene.as_deref())?;
    let mut admitted = collect_files(&plan)?;
    if let LaunchMode::Campaign {
        catalog_path,
        level_ids,
        ..
    } = &launch_mode
    {
        admit_campaign_scripts(store, &mut admitted, catalog_path, level_ids)?;
    }
    let slug = slugify(plan.project_name.as_deref().unwrap_or("game"));

    // 4. Stage everything in a private sibling directory.
    let staging = unique_sibling(&out_dir, "staging");
    let staged = assemble_staging(
        store,
        &staging,
        &template_path,
        &template,
        &plan,
        &slug,
        &start_scene.path,
        &launch_mode,
        &admitted,
    );
    let mut files = match staged {
        Ok(files) => files,
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(error);
        }
    };

    // 5. Freshness re-check immediately before the swap: a project
    //    edit during assembly aborts with the old build intact.
    let fresh_plan =
        build_game_plan(store, &plan_request).map_err(|e| GameBuildError::Store(e.to_string()));
    match fresh_plan {
        Ok(fresh) => {
            if let Err(error) = ensure_fresh(&plan, &fresh) {
                let _ = fs::remove_dir_all(&staging);
                return Err(error);
            }
            if fresh.is_blocked() {
                let _ = fs::remove_dir_all(&staging);
                return Err(GameBuildError::BlockedPlan {
                    lines: blocked_summaries(&fresh),
                });
            }
            let fresh_gate_lines = export_gate_lines(&fresh, store);
            if !fresh_gate_lines.is_empty() {
                let _ = fs::remove_dir_all(&staging);
                return Err(GameBuildError::BlockedPlan {
                    lines: fresh_gate_lines,
                });
            }
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(error);
        }
    }

    // 6. BUILD-INFO.json inside staging, then the atomic swap.
    let mut report = GameBuildReport {
        out_dir: out_dir.clone(),
        executable: slug.clone(),
        start_scene_path: start_scene.path.clone(),
        plan_fingerprint: plan.fingerprint.clone(),
        profile: plan.profile.name.clone(),
        target: plan.profile.target.clone(),
        project_name: plan.project_name.clone(),
        template: template.clone(),
        files: Vec::new(),
        total_bytes: 0,
        build_info_sha256: String::new(),
    };
    files.sort_by(|a, b| a.path.cmp(&b.path));
    report.files = files;
    let mut info_json = serde_json::json!({
        "format_version": "1",
        "task": "TASK-580",
        "project_name": report.project_name,
        "executable": report.executable,
        "start_scene": report.start_scene_path,
        // TASK-828 AC1: the project revision this folder was
        // built from, named explicitly alongside its fingerprint
        // twin; the player revision is template.sha256 below.
        "revision": report.plan_fingerprint,
        "plan_fingerprint": report.plan_fingerprint,
        "profile": report.profile,
        "target": report.target,
        "template": {
            "source_name": template.source.file_name().map(|n| n.to_string_lossy().into_owned()),
            "sha256": template.sha256,
            "bytes": template.bytes,
            "capabilities": template.capabilities,
        },
        "files": report.files,
        "total_bytes_excluding_build_info": report.files.iter().map(|f| f.bytes).sum::<u64>(),
    });
    // TASK-598 additive field: the launcher contract for
    // campaign folders is `--campaign <catalog>` instead of
    // `--scene <start_scene>`; record which catalog the folder
    // starts so consumers never guess from `start_scene` alone.
    // `start_scene` keeps its TASK-580 meaning untouched.
    if let LaunchMode::Campaign { catalog_path, .. } = &launch_mode
        && let Some(object) = info_json.as_object_mut()
    {
        object.insert(
            "campaign".to_string(),
            serde_json::Value::String(catalog_path.clone()),
        );
    }
    // TASK-618 additive fields: playable scenes are the last
    // saved store bytes (never a normalized live snapshot —
    // per-scene `source_kind` rides in the plan), and any
    // editor prefs / transfer receipts present in the project
    // were excluded from identity and from this folder. The
    // receipt itself stays beside the project (external
    // traceability); only its name is recorded here.
    if let Some(object) = info_json.as_object_mut() {
        object.insert(
            "scene_source".to_string(),
            serde_json::Value::String("saved".to_string()),
        );
        if !plan.excluded_non_playable.is_empty() {
            object.insert(
                "excluded_non_playable".to_string(),
                serde_json::json!(plan.excluded_non_playable),
            );
        }
    }
    let info_bytes = format!(
        "{}\n",
        serde_json::to_string_pretty(&info_json)
            .map_err(|e| GameBuildError::Io(format!("serialize BUILD-INFO: {e}")))?
    )
    .into_bytes();
    report.build_info_sha256 = editor_model::revision::revision_of_bytes(&info_bytes);
    report.total_bytes =
        report.files.iter().map(|f| f.bytes).sum::<u64>() + info_bytes.len() as u64;
    if let Err(error) = write_file(&staging.join("BUILD-INFO.json"), &info_bytes) {
        let _ = fs::remove_dir_all(&staging);
        return Err(error);
    }

    swap_into_place(&staging, &out_dir)?;
    Ok(report)
}

fn assemble_staging(
    store: &dyn ProjectStore,
    staging: &Path,
    template_path: &Path,
    template: &TemplateInfo,
    plan: &GamePlan,
    slug: &str,
    start_scene_path: &str,
    launch: &LaunchMode,
    admitted: &BTreeSet<String>,
) -> Result<Vec<BuiltFile>, GameBuildError> {
    fs::create_dir_all(staging)
        .map_err(|e| io_err(&format!("create staging {}", staging.display()), e))?;
    let mut files = Vec::new();

    // Renamed precompiled template (copied, never compiled here).
    let player_dest = staging.join(PLAYER_NAME);
    fs::copy(template_path, &player_dest)
        .map_err(|e| io_err(&format!("copy template to {}", player_dest.display()), e))?;
    set_executable(&player_dest)?;
    files.push(BuiltFile {
        path: PLAYER_NAME.to_string(),
        bytes: template.bytes,
        sha256: template.sha256.clone(),
    });

    // Launcher resolving data relative to the executable.
    let launcher = launcher_script(slug, start_scene_path, launch);
    let mut rec = write_file(&staging.join(slug), launcher.as_bytes())?;
    rec.path = slug.to_string();
    set_executable(&staging.join(slug))?;
    files.push(rec);

    // Admitted project data at its store-relative path.
    for store_path in admitted {
        let bytes = store
            .read(store_path)
            .map_err(|e| GameBuildError::Store(format!("read {store_path}: {e}")))?;
        let mut rec = write_file(&staging.join("data").join(store_path), &bytes)?;
        rec.path = format!("data/{store_path}");
        files.push(rec);
    }

    // Licences, system requirements, README.
    for (name, text) in [
        ("LICENSES.txt", licenses_text(store, template)),
        (
            "SYSTEM-REQUIREMENTS.txt",
            system_requirements_text(template, launch),
        ),
        (
            "README.txt",
            readme_text(
                plan.project_name.as_deref().unwrap_or(slug),
                start_scene_path,
                launch,
            ),
        ),
    ] {
        let mut rec = write_file(&staging.join(name), text.as_bytes())?;
        rec.path = name.to_string();
        files.push(rec);
    }
    Ok(files)
}

fn swap_into_place(staging: &Path, out_dir: &Path) -> Result<(), GameBuildError> {
    if out_dir.exists() {
        let backup = unique_sibling(out_dir, "old");
        fs::rename(out_dir, &backup)
            .map_err(|e| io_err(&format!("set aside current build {}", out_dir.display()), e))?;
        if let Err(error) = fs::rename(staging, out_dir) {
            let _ = fs::rename(&backup, out_dir);
            return Err(io_err(
                &format!("install staged build into {}", out_dir.display()),
                error,
            ));
        }
        let _ = fs::remove_dir_all(&backup);
        Ok(())
    } else {
        fs::rename(staging, out_dir).map_err(|e| {
            io_err(
                &format!("install staged build into {}", out_dir.display()),
                e,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::in_memory::InMemoryProjectStore;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_root(tag: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("game-build-test-{tag}-{}-{n}", std::process::id()));
        fs::create_dir_all(&root).expect("temp root");
        root
    }

    fn fake_template(dir: &Path, help_text: &str) -> PathBuf {
        let path = dir.join("play-window");
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = \"--help\" ]; then echo \"{help_text}\"; exit 0; fi\necho \"fake player $@\"\n"
        );
        fs::write(&path, script).expect("fake template");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        path
    }

    fn scene_bytes(asset: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": "0.1",
            "scene_id": "main",
            "name": "Main",
            "entities": [{
                "id": "p", "local_id": "p", "name": "Player",
                "components": [
                    {"type_id": "editor.Transform2D", "values": {"x": 0, "y": 0}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": asset}}
                ]
            }]
        }))
        .expect("scene json")
    }

    fn store_with(scene_asset: &str) -> InMemoryProjectStore {
        let store = InMemoryProjectStore::new();
        store
            .write(
                "project.json",
                br#"{"version":"0.1","name":"Test Game","scenes":["main"],"active_scene":"main"}"#,
                true,
            )
            .expect("project.json");
        store
            .write("scenes/main.scene.json", &scene_bytes(scene_asset), true)
            .expect("scene");
        store
            .write("resources/hero.png", b"png-bytes", true)
            .expect("resource");
        // Never admitted by the plan; must never reach the folder.
        store
            .write("progreso.json", br#"{"unlocked":[1]}"#, true)
            .expect("progress");
        store.write(".env", b"SECRET=hunter2", true).expect("env");
        store
    }

    fn request(project_root: &Path, out: &Path, template: &Path) -> GameBuildRequest {
        GameBuildRequest {
            project_root: project_root.to_path_buf(),
            out_dir: out.to_path_buf(),
            template: Some(template.to_path_buf()),
            profile: None,
            target: None,
            start_scene: None,
            expected_template_digest: None,
        }
    }

    fn campaign_scene_bytes(scene_id: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": "0.1",
            "scene_id": scene_id,
            "name": scene_id,
            "entities": [{
                "id": "p", "local_id": "p", "name": "Player",
                "components": [
                    {"type_id": "editor.Transform2D", "values": {"x": 0, "y": 0}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": "hero.png"}}
                ]
            }]
        }))
        .expect("scene json")
    }

    /// Campaign project (TASK-598): `project.json` plus a
    /// catalog with a unique entry, an out-of-catalog `menu`
    /// scene, and per-level win scripts beside the catalog.
    fn campaign_store() -> InMemoryProjectStore {
        let store = InMemoryProjectStore::new();
        store
            .write(
                "project.json",
                br#"{"version":"0.1","name":"Test Campaign","scenes":["nivel-1","nivel-2","menu"],"active_scene":"nivel-1"}"#,
                true,
            )
            .expect("project.json");
        for id in ["nivel-1", "nivel-2", "menu"] {
            store
                .write(
                    &format!("scenes/{id}.scene.json"),
                    &campaign_scene_bytes(id),
                    true,
                )
                .expect("scene");
        }
        store
            .write("resources/hero.png", b"png-bytes", true)
            .expect("resource");
        store
            .write(
                "campana.json",
                br#"{"campaign":"test","levels":[{"id":"nivel-1","next":"nivel-2"},{"id":"nivel-2","next":null}]}"#,
                true,
            )
            .expect("catalog");
        store
            .write("scripts/nivel-1.win.txt", b".\n", true)
            .expect("win script 1");
        store
            .write("scripts/nivel-2.win.txt", b".\n", true)
            .expect("win script 2");
        store
    }

    #[test]
    fn campaign_catalog_launcher_and_build_info() {
        let root = temp_root("campaign");
        let template = fake_template(&root, "play-window — fake test template");
        let project = root.join("project");
        let out = root.join("dist").join("game");
        let store = campaign_store();

        let report = build_game(&store, &request(&project, &out, &template)).expect("build");

        // The TASK-580 `start_scene` identity is preserved.
        assert_eq!(report.executable, "test-campaign");
        assert_eq!(report.start_scene_path, "scenes/nivel-1.scene.json");
        let launcher = fs::read_to_string(out.join("test-campaign")).expect("launcher");
        assert!(
            launcher.contains("--campaign \"$DIR/data/campana.json\""),
            "{launcher}"
        );
        assert!(launcher.contains("--project \"$DIR/data\""));
        assert!(!launcher.contains("--scene"), "{launcher}");
        assert!(
            !launcher.contains("--from"),
            "default entry keeps resume semantics: {launcher}"
        );
        let info: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join("BUILD-INFO.json")).unwrap()).unwrap();
        assert_eq!(info["campaign"], "campana.json");
        assert_eq!(info["start_scene"], "scenes/nivel-1.scene.json");
        assert!(out.join("data/scripts/nivel-1.win.txt").is_file());
        assert!(out.join("data/scripts/nivel-2.win.txt").is_file());
        let readme = fs::read_to_string(out.join("README.txt")).unwrap();
        assert!(readme.contains("Campaign: data/campana.json"), "{readme}");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn campaign_explicit_level_choice_adds_from() {
        let root = temp_root("campaign-from");
        let template = fake_template(&root, "play-window — fake test template");
        let project = root.join("project");
        let out = root.join("dist").join("game");
        let store = campaign_store();
        let mut req = request(&project, &out, &template);
        req.start_scene = Some("nivel-2".to_string());

        build_game(&store, &req).expect("build");

        let launcher = fs::read_to_string(out.join("test-campaign")).expect("launcher");
        assert!(
            launcher.contains("--campaign \"$DIR/data/campana.json\""),
            "{launcher}"
        );
        assert!(launcher.contains("--from nivel-2"), "{launcher}");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn explicit_non_catalog_scene_keeps_scene_launcher() {
        let root = temp_root("scene-choice");
        let template = fake_template(&root, "play-window — fake test template");
        let project = root.join("project");
        let out = root.join("dist").join("game");
        let store = campaign_store();
        let mut req = request(&project, &out, &template);
        req.start_scene = Some("menu".to_string());

        let report = build_game(&store, &req).expect("build");

        assert_eq!(report.start_scene_path, "scenes/menu.scene.json");
        let launcher = fs::read_to_string(out.join("test-campaign")).expect("launcher");
        assert!(
            launcher.contains("--scene \"$DIR/data/scenes/menu.scene.json\""),
            "{launcher}"
        );
        assert!(!launcher.contains("--campaign"), "{launcher}");
        let info: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join("BUILD-INFO.json")).unwrap()).unwrap();
        assert!(
            info.get("campaign").is_none(),
            "scene launch ships no campaign field"
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn ambiguous_campaign_requires_plan_choice() {
        let root = temp_root("campaign-ambiguous");
        let template = fake_template(&root, "play-window — fake test template");
        let project = root.join("project");
        let out = root.join("dist").join("game");
        let store = InMemoryProjectStore::new();
        store
            .write(
                "project.json",
                br#"{"version":"0.1","name":"Ambiguous","scenes":["a","b"],"active_scene":"a"}"#,
                true,
            )
            .expect("project.json");
        for id in ["a", "b"] {
            store
                .write(
                    &format!("scenes/{id}.scene.json"),
                    &campaign_scene_bytes(id),
                    true,
                )
                .expect("scene");
        }
        store
            .write("resources/hero.png", b"png-bytes", true)
            .expect("resource");
        store
            .write(
                "campana.json",
                br#"{"campaign":"test","levels":[{"id":"a","next":null},{"id":"b","next":null}]}"#,
                true,
            )
            .expect("catalog");

        let err = build_game(&store, &request(&project, &out, &template))
            .expect_err("two entry levels must block without a choice");
        match err {
            GameBuildError::BlockedPlan { lines } => assert!(
                lines.iter().any(|line| line.contains("ambiguous_campaign")),
                "{lines:?}"
            ),
            other => panic!("expected blocked plan, got {other:?}"),
        }

        let mut req = request(&project, &out, &template);
        req.start_scene = Some("b".to_string());
        build_game(&store, &req).expect("explicit choice resolves the ambiguity");
        let launcher = fs::read_to_string(out.join("ambiguous")).expect("launcher");
        assert!(launcher.contains("--from b"), "{launcher}");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn multiple_campaign_catalogs_require_choice() {
        let root = temp_root("campaign-multi");
        let template = fake_template(&root, "play-window — fake test template");
        let project = root.join("project");
        let out = root.join("dist").join("game");
        let store = campaign_store();
        store
            .write(
                "otra.json",
                br#"{"campaign":"other","levels":[{"id":"nivel-1","next":"nivel-2"},{"id":"nivel-2","next":null}]}"#,
                true,
            )
            .expect("second catalog");

        let err = build_game(&store, &request(&project, &out, &template))
            .expect_err("two catalogs must block without a choice");
        match err {
            GameBuildError::BlockedPlan { lines } => assert!(
                lines.iter().any(|line| line.contains("ambiguous_campaign")),
                "{lines:?}"
            ),
            other => panic!("expected blocked plan, got {other:?}"),
        }
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn builds_folder_with_renamed_player_and_relative_launcher() {
        let root = temp_root("ok");
        let template = fake_template(&root, "play-window — fake test template");
        let project = root.join("project");
        let out = root.join("dist").join("game");
        let store = store_with("hero.png");

        let report = build_game(&store, &request(&project, &out, &template)).expect("build");

        assert_eq!(report.executable, "test-game");
        assert_eq!(report.start_scene_path, "scenes/main.scene.json");
        assert!(!report.plan_fingerprint.is_empty());
        let player = out.join(PLAYER_NAME);
        assert!(player.is_file(), "renamed template present");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_ne!(
                fs::metadata(&player).unwrap().permissions().mode() & 0o111,
                0
            );
        }
        let launcher = fs::read_to_string(out.join("test-game")).expect("launcher");
        assert!(launcher.contains("--scene \"$DIR/data/scenes/main.scene.json\""));
        assert!(launcher.contains("--project \"$DIR/data\""));
        assert_eq!(
            fs::read(out.join("data/resources/hero.png")).unwrap(),
            b"png-bytes"
        );
        assert!(
            !out.join("data/progreso.json").exists(),
            "progress never ships"
        );
        assert!(!out.join("data/.env").exists(), "credentials never ship");
        let info: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join("BUILD-INFO.json")).unwrap()).unwrap();
        assert_eq!(info["plan_fingerprint"], report.plan_fingerprint);
        assert_eq!(info["template"]["sha256"], report.template.sha256);
        assert!(
            info["files"]
                .as_array()
                .is_some_and(|f| f.iter().any(|x| x["path"] == "player"))
        );
        assert!(out.join("LICENSES.txt").is_file());
        assert!(out.join("SYSTEM-REQUIREMENTS.txt").is_file());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn blocked_plan_preserves_previous_build() {
        let root = temp_root("blocked");
        let template = fake_template(&root, "play-window — fake");
        let project = root.join("project");
        let out = root.join("game");
        let store = store_with("hero.png");
        build_game(&store, &request(&project, &out, &template)).expect("v1");
        let before = fs::read(out.join("BUILD-INFO.json")).unwrap();

        // Break the project: scene now references a missing resource.
        store
            .write("scenes/main.scene.json", &scene_bytes("ghost.png"), true)
            .expect("rewrite scene");
        let error = build_game(&store, &request(&project, &out, &template))
            .expect_err("blocked plan must refuse");
        assert_eq!(error.code(), "blocked_plan");
        assert_eq!(fs::read(out.join("BUILD-INFO.json")).unwrap(), before);
        let leftovers: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains("staging"))
            .collect();
        assert!(leftovers.is_empty(), "no staging leftovers: {leftovers:?}");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn missing_and_incompatible_templates_are_named() {
        let root = temp_root("template");
        let project = root.join("project");
        let out = root.join("game");
        let store = store_with("hero.png");

        let missing = root.join("no-such-player");
        let error = build_game(&store, &request(&project, &out, &missing)).unwrap_err();
        assert_eq!(error.code(), "missing_template");
        assert!(error.to_string().contains("play-window"), "{error}");

        let impostor = fake_template(&root, "something else entirely");
        let error = build_game(&store, &request(&project, &out, &impostor)).unwrap_err();
        assert_eq!(error.code(), "incompatible_template");

        let template = fake_template(&root, "play-window — fake");
        let mut req = request(&project, &out, &template);
        req.expected_template_digest = Some("0".repeat(64));
        let error = build_game(&store, &req).unwrap_err();
        assert_eq!(error.code(), "incompatible_template");
        assert!(!out.exists(), "failed builds create no folder");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn path_collision_and_pure_guards() {
        let root = temp_root("collision");
        let template = fake_template(&root, "play-window — fake");
        let project = root.join("project");
        let store = store_with("hero.png");
        let inside = project.join("dist/game");
        let error = build_game(&store, &request(&project, &inside, &template)).unwrap_err();
        assert_eq!(error.code(), "path_collision");

        assert!(is_forbidden(".env"));
        assert!(is_forbidden("save/progreso.json"));
        assert!(is_forbidden("src/main.rs"));
        assert!(is_forbidden(".git/config"));
        assert!(!is_forbidden("resources/hero.png"));
        assert!(!is_forbidden("scenes/nivel-1.scene.json"));

        assert_eq!(slugify("Test Game"), "test-game");
        assert_eq!(slugify("Campaña Lumi"), "campana-lumi");
        assert_eq!(slugify(""), "game");
        assert_eq!(slugify("player"), "player-game");

        assert!(check_target_strings("linux", "linux", "x86_64").is_ok());
        assert!(check_target_strings("linux-x86_64", "linux", "x86_64").is_ok());
        assert_eq!(
            check_target_strings("linux-aarch64", "linux", "x86_64")
                .unwrap_err()
                .code(),
            "incompatible_template"
        );
        assert!(check_target_strings("windows", "linux", "x86_64").is_err());
        fs::remove_dir_all(&root).ok();
    }

    /// TASK-618 AC1: editor prefs and the transfer receipt
    /// never ship in `data/`, never move the plan fingerprint,
    /// and stay untouched beside the project (external
    /// traceability); BUILD-INFO names them as excluded.
    #[test]
    fn transfer_receipts_and_editor_prefs_never_ship() {
        let root = temp_root("receipt");
        let template = fake_template(&root, "play-window — fake test template");
        let project = root.join("project");
        let out = root.join("dist").join("game");

        let clean_plan = build_game_plan(
            &store_with("hero.png"),
            &GamePlanRequest {
                template: Some(TemplateRequest::HostPath(template.clone())),
                ..Default::default()
            },
        )
        .expect("clean plan");

        let store = store_with("hero.png");
        store
            .write(
                "dock-prefs.json",
                br#"{"schemaVersion":4,"left":{"width":320}}"#,
                true,
            )
            .expect("dock prefs");
        let receipt: &[u8] =
            br#"{"format":"bevy2d-build-export-handoff","excluded":[{"path":"dock-prefs.json"}]}"#;
        store
            .write("build-export-handoff.json", receipt, true)
            .expect("receipt");

        let report = build_game(&store, &request(&project, &out, &template)).expect("build");

        assert_eq!(report.plan_fingerprint, clean_plan.fingerprint);
        assert!(
            !out.join("data/dock-prefs.json").exists(),
            "prefs never ship"
        );
        assert!(
            !out.join("data/build-export-handoff.json").exists(),
            "receipt never ships inside data/"
        );
        assert!(
            report
                .files
                .iter()
                .all(|f| !f.path.ends_with("dock-prefs.json")
                    && !f.path.ends_with("build-export-handoff.json")),
            "no provenance in the file manifest: {:?}",
            report.files
        );
        // External traceability: the receipt is untouched in
        // the project and BUILD-INFO names what was excluded.
        assert_eq!(
            store
                .read("build-export-handoff.json")
                .expect("receipt read"),
            receipt
        );
        let info: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join("BUILD-INFO.json")).unwrap()).unwrap();
        assert_eq!(info["scene_source"], "saved");
        assert_eq!(
            info["excluded_non_playable"],
            serde_json::json!(["build-export-handoff.json", "dock-prefs.json"])
        );
        assert!(is_forbidden("dock-prefs.json"));
        assert!(is_forbidden("build-export-handoff.json"));
        assert!(is_forbidden("play-window-handoff.json"));
        assert!(is_forbidden("backup-manifest.json"));
        assert!(
            !is_forbidden("resources/dock-prefs.json"),
            "root-only rule, mirroring the frontend editor-UI path"
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn freshness_guard_rejects_changed_plan() {
        let template = TemplateRequest::HostPath(PathBuf::from("/anywhere/play-window"));
        let req = GamePlanRequest {
            template: Some(template),
            ..Default::default()
        };
        let a = build_game_plan(&store_with("hero.png"), &req).unwrap();
        let other = store_with("hero.png");
        // Same content: fingerprints match.
        let b = build_game_plan(&other, &req).unwrap();
        ensure_fresh(&a, &b).expect("identical plans are fresh");
        // Drifted content: stale.
        other
            .write("scenes/main.scene.json", &scene_bytes("other.png"), true)
            .expect("rewrite");
        other
            .write("resources/other.png", b"x", true)
            .expect("resource");
        let c = build_game_plan(&other, &req).unwrap();
        assert_eq!(ensure_fresh(&a, &c).unwrap_err().code(), "stale_revision");
    }

    fn chmod_exec(path: &Path) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod");
        }
    }

    #[cfg(target_os = "linux")]
    fn pid_alive(pid: u32) -> bool {
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        let Some(close) = stat.rfind(')') else {
            return true;
        };
        stat[close + 2..].split_whitespace().next() != Some("Z")
    }

    /// TASK-649 AC1: a counting template records exactly one
    /// `--help` per valid build (no hidden re-probe), and the
    /// player is reused byte-identical — copied from the probed
    /// template, which is never recompiled or modified.
    #[test]
    fn valid_build_probes_template_once_and_reuses_player() {
        assert_eq!(TEMPLATE_PROBE_TIMEOUT, Duration::from_secs(10));
        let root = temp_root("probe-once");
        let count = root.join("help-count");
        let template = root.join("play-window");
        fs::write(
            &template,
            format!(
                "#!/bin/sh\necho help >> \"{}\"\nif [ \"$1\" = \"--help\" ]; then echo \"play-window counting\"; exit 0; fi\necho \"fake player $@\"\n",
                count.display()
            ),
        )
        .expect("counting template");
        chmod_exec(&template);
        let template_bytes_before = fs::read(&template).unwrap();
        let project = root.join("project");
        let out = root.join("dist").join("game");
        let store = store_with("hero.png");

        build_game(&store, &request(&project, &out, &template)).expect("build 1");
        assert_eq!(
            fs::read_to_string(&count).unwrap().lines().count(),
            1,
            "exactly one --help per valid build"
        );
        assert_eq!(
            fs::read(out.join(PLAYER_NAME)).unwrap(),
            template_bytes_before,
            "player is the probed template, reused as-is"
        );

        build_game(&store, &request(&project, &out, &template)).expect("build 2");
        assert_eq!(
            fs::read_to_string(&count).unwrap().lines().count(),
            2,
            "second build probes exactly once more"
        );
        assert_eq!(
            fs::read(&template).unwrap(),
            template_bytes_before,
            "template file untouched: reused, never recompiled"
        );
        fs::remove_dir_all(&root).ok();
    }

    /// TASK-649 AC2: a template that never answers `--help` is
    /// cut at the probe deadline (a short one here; production
    /// uses 10 s) with a typed `incompatible_template`, and the
    /// whole probe tree — shell plus its `sleep` helper — is
    /// terminated, leaving no pending process.
    #[cfg(target_os = "linux")]
    #[test]
    fn slow_template_probe_times_out_without_pending_process() {
        let root = temp_root("probe-slow");
        let pidfile = root.join("pids");
        let template = root.join("play-window");
        fs::write(
            &template,
            format!(
                "#!/bin/sh\necho $$ >> \"{}\"\nif [ \"$1\" = \"--help\" ]; then sleep 30 & echo $! >> \"{}\"; wait; fi\necho \"play-window\"\n",
                pidfile.display(),
                pidfile.display()
            ),
        )
        .expect("slow template");
        chmod_exec(&template);

        let started = Instant::now();
        let error = probe_template_with_timeout(&template, Duration::from_millis(300))
            .expect_err("slow template must time out");
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(10),
            "probe cut near its deadline, not at sleep 30: {elapsed:?}"
        );
        assert_eq!(error.code(), "incompatible_template");
        assert!(error.to_string().contains("within 300ms"), "{error}");

        let pids: Vec<u32> = fs::read_to_string(&pidfile)
            .expect("probe tree recorded its pids")
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .collect();
        assert_eq!(pids.len(), 2, "shell + sleep helper recorded: {pids:?}");
        for pid in pids {
            let deadline = Instant::now() + Duration::from_secs(3);
            while pid_alive(pid) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(!pid_alive(pid), "probe process {pid} still pending");
        }
        fs::remove_dir_all(&root).ok();
    }

    // ── TASK-828 (Studio D02) export gate + verification ──────

    fn d02_store(scene_json: &str) -> InMemoryProjectStore {
        let store = InMemoryProjectStore::new();
        store
            .write(
                "project.json",
                br#"{"version":"0.1","name":"D02 Game","scenes":["main"],"active_scene":"main"}"#,
                true,
            )
            .expect("project.json");
        store
            .write("scenes/main.scene.json", scene_json.as_bytes(), true)
            .expect("scene");
        store
            .write("resources/hero.png", b"png-bytes", true)
            .expect("hero resource");
        store
    }

    fn d02_scene(extra: serde_json::Value) -> String {
        let mut scene = serde_json::json!({
            "version": "0.1",
            "scene_id": "main",
            "name": "Main",
            "entities": [{
                "id": "p", "local_id": "p", "name": "Player",
                "components": [
                    {"type_id": "editor.Transform2D", "values": {"x": 0, "y": 0}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": "hero.png"}}
                ]
            }]
        });
        scene
            .as_object_mut()
            .expect("scene object")
            .extend(extra.as_object().expect("extra object").clone());
        scene.to_string()
    }

    fn blocked_lines(error: &GameBuildError) -> Vec<String> {
        match error {
            GameBuildError::BlockedPlan { lines } => lines.clone(),
            other => panic!("expected blocked plan, got {other:?}"),
        }
    }

    /// AC3: an invalid clip (silent empty clip) blocks F9 with
    /// clip identity and scene route, builds nothing, and leaves
    /// the stored scene byte-identical (saving stays possible).
    #[test]
    fn d02_invalid_clip_blocks_export_and_preserves_store() {
        let root = temp_root("d02-invalid-clip");
        let template = fake_template(&root, "play-window — fake test template");
        let scene = d02_scene(serde_json::json!({
            "animation_clips": [{
                "name": "Correr", "atlas": "hero.png", "frames": [],
                "frame_duration_ms": 100, "loop": true
            }]
        }));
        let store = d02_store(&scene);
        let before = store.read("scenes/main.scene.json").expect("scene before");
        let out = root.join("dist").join("game");

        let error = build_game(&store, &request(&root.join("project"), &out, &template))
            .expect_err("empty clip must block the export");
        let lines = blocked_lines(&error);
        assert_eq!(error.code(), "blocked_plan");
        assert!(
            lines.iter().any(|line| line.contains("invalid_clip")
                && line.contains("scenes/main.scene.json")
                && line.contains("Correr")
                && line.contains("at least one frame")),
            "gate line names kind, scene, clip and reason: {lines:?}"
        );
        assert!(!out.exists(), "blocked export builds no folder");
        assert_eq!(
            store.read("scenes/main.scene.json").expect("scene after"),
            before,
            "the gate is read-only: the draft/project stays savable"
        );
        fs::remove_dir_all(&root).ok();
    }

    /// AC3/AC4: a Sprite2D clip binding naming no defined clip
    /// blocks with the entity field route; a defined clip whose
    /// atlas is absent blocks as unshippable material.
    #[test]
    fn d02_dangling_binding_and_missing_atlas_block_export() {
        let root = temp_root("d02-dangling");
        let template = fake_template(&root, "play-window — fake test template");
        let out = root.join("dist").join("game");

        let dangling = d02_scene(serde_json::json!({
            "animation_clips": [{
                "name": "idle", "atlas": "hero.png",
                "frames": [{"x": 0, "y": 0, "w": 8, "h": 8}],
                "frame_duration_ms": 100, "loop": true
            }],
            "entities": [{
                "id": "p", "local_id": "p", "name": "Player",
                "components": [
                    {"type_id": "editor.Sprite2D",
                     "values": {"asset": "hero.png", "clip": "Correr"}}
                ]
            }]
        }));
        let store = d02_store(&dangling);
        let error = build_game(&store, &request(&root.join("project"), &out, &template))
            .expect_err("dangling binding must block");
        assert!(
            blocked_lines(&error).iter().any(|line| {
                line.contains("dangling_clip_binding")
                    && line.contains("entities[p].components[editor.Sprite2D].values.clip")
                    && line.contains("Correr")
            }),
            "{:?}",
            blocked_lines(&error)
        );

        let missing_atlas = d02_scene(serde_json::json!({
            "animation_clips": [{
                "name": "idle", "atlas": "sheet.png",
                "frames": [{"x": 0, "y": 0, "w": 8, "h": 8}],
                "frame_duration_ms": 100, "loop": true
            }]
        }));
        let store = d02_store(&missing_atlas);
        let error = build_game(&store, &request(&root.join("project"), &out, &template))
            .expect_err("unshippable atlas must block");
        assert!(
            blocked_lines(&error).iter().any(|line| {
                line.contains("missing_clip_atlas")
                    && line.contains("animation_clips[0].atlas")
                    && line.contains("sheet.png")
            }),
            "{:?}",
            blocked_lines(&error)
        );
        assert!(!out.exists());
        fs::remove_dir_all(&root).ok();
    }

    /// AC4: behaviour declared on a type with no player
    /// projection (exportable schema outside the carried set)
    /// blocks with its identity; the same type marked
    /// editorial-only ships (metadata loss only).
    #[test]
    fn d02_mandatory_without_projection_blocks_export() {
        let root = temp_root("d02-mandatory");
        let template = fake_template(&root, "play-window — fake test template");
        let out = root.join("dist").join("game");
        let scene = d02_scene(serde_json::json!({
            "entities": [{
                "id": "p", "local_id": "p", "name": "Player",
                "components": [
                    {"type_id": "game.CustomWidget", "values": {}}
                ]
            }]
        }));

        let store = d02_store(&scene);
        store
            .write(
                "schemas/custom.schema.json",
                br#"{"type_id":"game.CustomWidget","display_name":"Custom Widget","fields":[],"exports_to_bevy":true}"#,
                true,
            )
            .expect("schema");
        let error = build_game(&store, &request(&root.join("project"), &out, &template))
            .expect_err("mandatory behaviour without projection must block");
        assert!(
            blocked_lines(&error).iter().any(|line| {
                line.contains("mandatory_without_projection")
                    && line.contains("game.CustomWidget")
                    && line.contains("scenes/main.scene.json")
            }),
            "{:?}",
            blocked_lines(&error)
        );
        assert!(!out.exists());

        let editorial = d02_store(&scene);
        editorial
            .write(
                "schemas/custom.schema.json",
                br#"{"type_id":"game.CustomWidget","display_name":"Custom Widget","fields":[],"exports_to_bevy":false}"#,
                true,
            )
            .expect("schema");
        build_game(&editorial, &request(&root.join("project"), &out, &template))
            .expect("editorial-only data ships without blocking");
        fs::remove_dir_all(&root).ok();
    }

    /// AC3: a placed instance pinning a stale asset version is
    /// incompatible and blocks F9 with instance identity.
    #[test]
    fn d02_stale_instance_pin_blocks_export() {
        let root = temp_root("d02-stale-instance");
        let template = fake_template(&root, "play-window — fake test template");
        let scene = d02_scene(serde_json::json!({
            "instances": {
                "inst_1": {
                    "instance_id": "inst_1",
                    "asset_ref": "actors/door",
                    "asset_version_seen": 1,
                    "id_map": {}
                }
            }
        }));
        let store = d02_store(&scene);
        store
            .write(
                "assets/actors/door.asset.json",
                br#"{"asset_id":"door","logical_path":"actors/door","role":"actor","version":2,"entities":[],"relationships":[],"exposed_properties":[],"metadata":{},"layers":[]}"#,
                true,
            )
            .expect("asset");
        let out = root.join("dist").join("game");
        let error = build_game(&store, &request(&root.join("project"), &out, &template))
            .expect_err("stale pin must block");
        assert!(
            blocked_lines(&error).iter().any(|line| {
                line.contains("incompatible_instance")
                    && line.contains("instances[inst_1].asset_ref")
                    && line.contains("actors/door")
            }),
            "{:?}",
            blocked_lines(&error)
        );
        assert!(!out.exists());
        fs::remove_dir_all(&root).ok();
    }

    /// AC1+AC2 guard: a valid bound clip ships; BUILD-INFO names
    /// revision/executable/runtime files with no absolute host
    /// path; the finished folder verifies against its manifest.
    #[test]
    fn d02_valid_clip_builds_clean_manifest_and_verifies() {
        let root = temp_root("d02-valid");
        let template = fake_template(&root, "play-window — fake test template");
        let scene = d02_scene(serde_json::json!({
            "animation_clips": [{
                "name": "idle", "atlas": "hero.png",
                "frames": [{"x": 0, "y": 0, "w": 8, "h": 8}],
                "frame_duration_ms": 100, "loop": true
            }],
            "entities": [{
                "id": "p", "local_id": "p", "name": "Player",
                "components": [
                    {"type_id": "editor.Sprite2D",
                     "values": {"asset": "hero.png", "clip": "idle"}}
                ]
            }]
        }));
        let store = d02_store(&scene);
        let out = root.join("dist").join("game");
        let report = build_game(&store, &request(&root.join("project"), &out, &template))
            .expect("valid bound clip builds");

        let info_bytes = fs::read(out.join("BUILD-INFO.json")).expect("build info");
        let info: serde_json::Value = serde_json::from_slice(&info_bytes).expect("info json");
        assert_eq!(info["revision"], report.plan_fingerprint);
        assert_eq!(info["executable"], report.executable);
        assert_eq!(info["template"]["sha256"], report.template.sha256);
        assert!(
            info["files"].as_array().is_some_and(|files| {
                files.iter().any(|f| f["path"] == "data/resources/hero.png")
                    && files.iter().any(|f| f["path"] == "player")
            }),
            "runtime dependency inventory: {info}"
        );
        let info_text = String::from_utf8_lossy(&info_bytes);
        assert!(
            !info_text.contains(&root.display().to_string()),
            "manifest carries no absolute host path: {info_text}"
        );

        let verified = verify_built_folder(&out).expect("folder verifies");
        assert_eq!(verified.len(), report.files.len());
        fs::remove_dir_all(&root).ok();
    }

    /// AC3 corruption leg: flipping one shipped byte invalidates
    /// verification and names the corrupted resource.
    #[test]
    fn d02_corrupted_resource_fails_verification() {
        let root = temp_root("d02-corrupt");
        let template = fake_template(&root, "play-window — fake test template");
        let store = store_with("hero.png");
        let out = root.join("dist").join("game");
        build_game(&store, &request(&root.join("project"), &out, &template)).expect("build");
        verify_built_folder(&out).expect("intact folder verifies");

        let shipped = out.join("data").join("resources").join("hero.png");
        let mut bytes = fs::read(&shipped).expect("shipped resource");
        bytes[0] ^= 0xFF;
        fs::write(&shipped, &bytes).expect("corrupt resource");

        let error = verify_built_folder(&out).expect_err("corruption must fail verification");
        assert_eq!(error.code(), "verification_failed");
        assert!(
            error.to_string().contains("data/resources/hero.png"),
            "names the corrupted file: {error}"
        );
        fs::remove_dir_all(&root).ok();
    }
}
