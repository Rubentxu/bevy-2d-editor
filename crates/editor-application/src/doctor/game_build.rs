//! `game_build` — assemble a playable Linux folder from a resolved
//! distribution plan plus a precompiled player template (TASK-580,
//! PG-06 R16).
//!
//! The template is the already-built native `play-window` binary
//! (TASK-575): this module copies it into the output folder under
//! the name `player`, never compiles anything per project, and
//! pairs it with exactly the project data [`crate::doctor::game_plan`]
//! admits (the plan's recorded inputs, scenes and resolved
//! dependencies). A blocked plan builds nothing.
//!
//! Output layout (every path relative to the folder itself):
//!
//! ```text
//! <out>/
//!   <game-slug>              launcher script (executable); resolves
//!                            its own directory and execs the player
//!                            with --scene/--project under data/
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
//!   dependencies, manifest).
//! - **Path collisions refused**: the output may not overlap the
//!   project root or contain the template file, and may not be an
//!   existing file.
//!
//! Template selection (AC#1, by destination/profile/capabilities/
//! digest): explicit path, else `$BEVY2D_PLAYER_TEMPLATE`, else
//! `$CARGO_TARGET_DIR/release/play-window`, else
//! `./target/release/play-window`. The candidate must be an
//! executable file that answers `--help` as `play-window`
//! (capability probe), its SHA-256 must match
//! `expected_template_digest` when given, the plan target must be
//! a Linux target compatible with this host, and the plan itself
//! (which already refuses unsupported capabilities with blocking
//! diagnostics) must be unblocked.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::doctor::game_plan::{GamePlan, GamePlanRequest, TemplateRequest, build_game_plan};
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

/// Probe a template candidate: executable file answering `--help`
/// as `play-window`, with recorded digest/size/capabilities.
pub fn probe_template(path: &Path) -> Result<TemplateInfo, GameBuildError> {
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
    let output = Command::new(path).arg("--help").output().map_err(|e| {
        GameBuildError::IncompatibleTemplate(format!(
            "player template '{}' cannot be executed: {e}",
            path.display()
        ))
    })?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() || !text.contains("play-window") {
        return Err(GameBuildError::IncompatibleTemplate(format!(
            "player template '{}' does not identify as play-window on --help (exit {}); refusing an unverified binary as game template",
            path.display(),
            output.status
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
/// never ship in a game folder (fail closed).
pub fn is_forbidden(store_path: &str) -> bool {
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
                "'{path}' is deny-listed (progress, editor source or credential-shaped data never ships in a game folder)"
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
                "'{path}' is deny-listed (progress, editor source or credential-shaped data never ships in a game folder)"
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

fn system_requirements_text(template: &TemplateInfo) -> String {
    format!(
        "System requirements\n\
         -------------------\n\
         - Linux {} (folder built for this host architecture)\n\
         - For the windowed game: a GPU/display driver able to open a\n\
           native window (the player uses the system graphics stack;\n\
           no editor, Rust, Node or network access is needed)\n\
         - For a headless smoke run: `./<game> --headless --inputs .`\n\
         - Player template: {} bytes, SHA-256 {}\n",
        std::env::consts::ARCH,
        template.bytes,
        template.sha256
    )
}

fn readme_text(game: &str, start_scene_path: &str) -> String {
    format!(
        "{game}\n\
         {underline}\n\
         Run: ./{game}   (double-clicking or executing ./{game} works from any directory;\n\
         all game data resolves relative to the executable)\n\n\
         Start scene: data/{start_scene_path}\n\n\
         Controls (window): Left/Right arrows or A/D move, Space jump,\n\
         P pause/resume, R restart, Esc/Q quit.\n\n\
         Headless check: ./{game} --headless --inputs .   (prints RESULT line)\n\n\
         See BUILD-INFO.json for the exact build identity.\n",
        underline = "-".repeat(game.chars().count().max(3))
    )
}

fn launcher_script(slug: &str, start_scene_path: &str) -> String {
    format!(
        "#!/bin/sh\n\
         # {slug} — generated by editor-build-cli (TASK-580).\n\
         # Game data resolves relative to this executable, never the cwd.\n\
         DIR=$(CDPATH= cd -- \"$(dirname -- \"$0\")\" && pwd)\n\
         exec \"$DIR/{PLAYER_NAME}\" --scene \"$DIR/data/{start_scene_path}\" --project \"$DIR/data\" \"$@\"\n"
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
    let admitted = collect_files(&plan)?;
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
    let info_json = serde_json::json!({
        "format_version": "1",
        "task": "TASK-580",
        "project_name": report.project_name,
        "executable": report.executable,
        "start_scene": report.start_scene_path,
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
    let launcher = launcher_script(slug, start_scene_path);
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
            system_requirements_text(template),
        ),
        (
            "README.txt",
            readme_text(
                plan.project_name.as_deref().unwrap_or(slug),
                start_scene_path,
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
}
