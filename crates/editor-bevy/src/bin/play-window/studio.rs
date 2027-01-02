//! Optional native authoring tools. Scene JSON stays authoritative in Edit.
//! Play and Stop re-enter the player's own level boundary, never serialize a
//! simulated world back to disk, and never start another process.
use super::*;
use bevy::picking::hover::Hovered;
use bevy::window::{FileDragAndDrop, WindowCloseRequested};
use editor_application::adapters::filesystem::{FilesystemProjectStore, content_revision};
use editor_application::scene_service::SceneService;
use editor_bevy::PlayMode;
use editor_model::RuntimeDelta;
use editor_model::command::Command;
use editor_model::pending_change_set::PendingChangeSet;
use editor_model::ports::ChangeSetServicePort;
use editor_model::runtime_delta::RUNTIME_DELTA_BUFFER_CAP;
use editor_model::schema::ApplyBackPolicy;
use editor_model::schema::ComponentTypeId;
use editor_model::semantic_selection::{ObservedRevision, document_revision};
use editor_model::transaction::ChangeOrigin;
use editor_model::{Principal, SceneDocument};
use serde_json::{Value, json};
use std::{fs, io::Write, sync::Arc, thread::JoinHandle};

#[path = "studio_ui.rs"]
mod ui;

fn project_scenes(dir: &Path) -> Result<(Vec<PathBuf>, usize), String> {
    let file = dir.join("project.json");
    let manifest: Value =
        serde_json::from_slice(&fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?)
            .map_err(|e| e.to_string())?;
    let ids = manifest["scenes"]
        .as_array()
        .ok_or("Missing project scenes")?;
    let mut list = Vec::new();
    let mut first = 0;
    for id in ids {
        let name = id.as_str().ok_or("Expected scene id")?;
        if Path::new(name).file_name() != Some(std::ffi::OsStr::new(name)) || name.contains('\\') {
            return Err("Invalid scene id".into());
        }
        if *id == manifest["active_scene"] {
            first = list.len();
        }
        list.push(dir.join("scenes").join(format!("{name}.scene.json")));
    }
    if list.is_empty() {
        return Err("Empty project".into());
    }
    Ok((list, first))
}

pub(super) fn entry(dir: &Path) -> Result<PathBuf, String> {
    let (list, index) = project_scenes(dir)?;
    Ok(list[index].clone())
}

// ─── TASK-817 (Studio E1-01): project session ───────────────
// Create/clone a project without a terminal, recent projects,
// interruption drafts and the save/discard/cancel choice when
// changing projects with unsaved work. Everything here is data
// only: opening a project never executes its code (the scene
// and project JSON are parsed, never compiled or run).

/// Cap on remembered recent project directories (MRU first).
const RECENTS_CAP: usize = 8;

/// A project change requested while the active scene has unsaved
/// work: nothing has happened yet — the target stays unopened
/// (and, for create/clone, uncreated) until the user resolves
/// the choice with save, discard or cancel.
#[derive(Clone, Debug)]
enum PendingOpen {
    /// Open this already-resolved scene file.
    Scene(PathBuf),
    /// Create a fresh empty room in a new project directory.
    Create(PathBuf),
    /// Clone a project tree, then open the copy.
    Clone { src: PathBuf, dst: PathBuf },
}

/// How an armed project change resolves (TASK-817 AC2).
#[derive(Clone, Copy, Debug)]
enum SwitchMode {
    Save,
    Discard,
    Cancel,
}

/// An autosaved interruption draft: the working scene JSON plus
/// the content revision of the last saved scene it diverged
/// from. The draft lives beside the scene file, never in it —
/// recovering it fills the working copy only; the saved scene
/// stays byte-identical until an explicit save.
#[derive(Clone, Debug)]
struct DraftFile {
    file_revision: String,
    base_revision: String,
    saved_at_ms: u64,
    json: Value,
}

/// Where the recent-projects list persists: an explicit
/// `BEVY_STUDIO_RECENTS_FILE` wins (tests, portable installs),
/// else `$XDG_DATA_HOME/bevy-2d-editor/studio-recents.json`,
/// else `$HOME/.local/share/bevy-2d-editor/studio-recents.json`.
fn recents_file() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BEVY_STUDIO_RECENTS_FILE").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join(".local").join("share"))
        })?;
    Some(base.join("bevy-2d-editor").join("studio-recents.json"))
}

fn load_recents(path: &Path) -> Vec<PathBuf> {
    let Ok(raw) = fs::read(path) else {
        return Vec::new();
    };
    let Ok(doc) = serde_json::from_slice::<Value>(&raw) else {
        return Vec::new();
    };
    doc["recents"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

fn save_recents(path: &Path, recents: &[PathBuf]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let doc = serde_json::json!({
        "recents": recents.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>()
    });
    let mut bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    fs::write(path, bytes).map_err(|e| e.to_string())
}

/// Insert `dir` at the front of the MRU list (deduplicated,
/// capped). Pure list operation; persistence is the caller's.
fn record_recent_in(recents: &mut Vec<PathBuf>, dir: &Path) {
    recents.retain(|p| p != dir);
    recents.insert(0, dir.to_path_buf());
    recents.truncate(RECENTS_CAP);
}

/// Resolve a recent project directory to its active scene, or
/// explain — without touching anything — why it cannot open:
/// the negative control of TASK-817 offers to locate the
/// project or go back, and never disturbs the active document.
fn check_recent(dir: &Path) -> Result<PathBuf, String> {
    if !dir.join("project.json").is_file() {
        return Err(format!(
            "Recent project {} not found — locate it or go back (nothing was opened)",
            dir.display()
        ));
    }
    entry(dir).map_err(|e| {
        format!(
            "Recent project {} is invalid: {e} — locate it or go back (nothing was opened)",
            dir.display()
        )
    })
}

/// Create a new project holding one empty room at `dir`
/// (`project.json` + `scenes/main.scene.json` with no
/// entities). Refuses to overwrite an existing project. Data
/// only — nothing is compiled or executed.
fn create_project(dir: &Path, name: &str) -> Result<PathBuf, String> {
    if dir.join("project.json").exists() {
        return Err(format!("{} already contains a project", dir.display()));
    }
    let scenes = dir.join("scenes");
    fs::create_dir_all(&scenes).map_err(|e| e.to_string())?;
    let manifest = serde_json::json!({
        "version": "0.1", "name": name, "scenes": ["main"],
        "scene_assets": [], "active_scene": "main"
    });
    let mut bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    fs::write(dir.join("project.json"), bytes).map_err(|e| e.to_string())?;
    let scene = scenes.join("main.scene.json");
    let room = serde_json::json!({
        "version": "0.1", "scene_id": "main", "name": "Main", "entities": []
    });
    let mut bytes = serde_json::to_vec_pretty(&room).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    fs::write(&scene, bytes).map_err(|e| e.to_string())?;
    Ok(scene)
}

/// Clone a project tree into a new directory, leaving the
/// original byte-identical. Build output (`target/`) and VCS
/// metadata (`.git/`) are not copied; a non-empty destination
/// is refused so a clone can never overwrite existing work.
fn clone_project(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.join("project.json").is_file() {
        return Err(format!("{} is not a project", src.display()));
    }
    if dst.exists()
        && fs::read_dir(dst)
            .map(|mut d| d.next().is_some())
            .unwrap_or(true)
    {
        return Err(format!(
            "Clone destination {} already exists and is not empty",
            dst.display()
        ));
    }
    fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
        fs::create_dir_all(dst).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            if matches!(name.to_str(), Some("target") | Some(".git")) && entry.path().is_dir() {
                continue;
            }
            let to = dst.join(&name);
            if entry.path().is_dir() {
                copy_tree(&entry.path(), &to)?;
            } else {
                fs::copy(entry.path(), &to).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
    copy_tree(src, dst)
}

/// Draft file for a scene: `<scene file name>.draft.json` in
/// the same directory (e.g. `main.scene.json.draft.json`). It
/// is never listed as a scene, so the loader ignores it.
fn draft_path_for(scene: &Path) -> PathBuf {
    let mut name = scene
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".draft.json");
    scene.with_file_name(name)
}

fn checked_draft(path: &Path, expected: &str) -> Result<Vec<u8>, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    if content_revision(&bytes) != expected {
        return Err("Draft changed externally; reopen to review".into());
    }
    Ok(bytes)
}

fn remove_draft(scene: &Path, expected: &str) -> Result<(), String> {
    let path = draft_path_for(scene);
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(());
    }
    checked_draft(&path, expected)?;
    fs::remove_file(path).map_err(|e| e.to_string())
}

fn write_draft_file(
    scene: &Path,
    json: &Value,
    base_revision: &str,
    owned: Option<&str>,
) -> Result<String, String> {
    let doc = serde_json::json!({
        "base_revision": base_revision,
        "saved_at_ms": now_ms(),
        "scene": json,
    });
    let mut bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    let path = draft_path_for(scene);
    if let Some(expected) = owned
        && path.try_exists().map_err(|e| e.to_string())?
    {
        let baseline = checked_draft(&path, expected)?;
        write_checked(&path, &baseline, &bytes)?;
    } else {
        fs::File::create_new(&path)
            .and_then(|mut file| file.write_all(&bytes))
            .map_err(|e| e.to_string())?;
    }
    Ok(content_revision(&bytes))
}

fn read_draft_file(scene: &Path) -> Option<DraftFile> {
    let raw = fs::read(draft_path_for(scene)).ok()?;
    let doc = serde_json::from_slice::<Value>(&raw).ok()?;
    Some(DraftFile {
        file_revision: content_revision(&raw),
        base_revision: doc["base_revision"].as_str()?.to_owned(),
        saved_at_ms: doc["saved_at_ms"].as_u64().unwrap_or_default(),
        json: doc["scene"].clone(),
    })
}

/// `(x, y)` of one entity in a scene envelope, for draft
/// comparison lines.
fn envelope_position(scene: &Value, id: &str) -> Option<(f64, f64)> {
    let entity = scene["entities"]
        .as_array()?
        .iter()
        .find(|e| e["id"] == id)?;
    let t = translation(entity)?;
    Some((t["x"].as_f64()?, t["y"].as_f64()?))
}

/// Resolve an open target the way `switch` always has: a
/// project directory or its `project.json` names the entry
/// scene; anything else is taken as a scene file path.
fn resolve_scene_target(path: &Path) -> Result<PathBuf, String> {
    if path.is_dir() {
        entry(path)
    } else if path.ends_with("project.json") {
        entry(path.parent().ok_or("Missing project")?)
    } else {
        Ok(path.to_owned())
    }
}

pub(super) fn open(identity: PlayerIdentity, doc: SceneAssetDocument) -> Result<(), String> {
    let mut state = Studio::read(&identity.scene_path)?;
    state.record_recent(&identity.project_dir);
    let (mut app, _) = build_windowed_app(identity, doc, None, None, true);
    app.insert_resource(state).add_plugins(StudioPlugin);
    app.run();
    Ok(())
}

/// Private authoring plugin (TASK-812): registered only by
/// `open`, on the same App/World as the player. It alone
/// registers authoring resources, views and commands, and
/// marks the session present (`AuthoringActive`) so player
/// chrome yields for the app's whole life.
struct StudioPlugin;
impl Plugin for StudioPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(PlayMode::Edit);
        app.insert_resource(AuthoringActive);
        // TASK-818: manual editorial view state (zoom/pan/grid)
        // consumed by room_camera's framing system. Consumption
        // only — registration stays in this private plugin.
        app.init_resource::<super::room_camera::EditorViewState>();
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app.world_mut().resource_mut::<PlayerWindowState>().paused = true;
        app.add_systems(Startup, ui::setup);
        app.add_systems(
            Update,
            (ui::input, apply, ui::refresh, ui::outline)
                .chain()
                .after(clear_restart_suppress),
        );
    }
}

/// An in-progress pointer/keyboard gesture (TASK-813): `from` is the
/// position captured when the gesture began, `preview` the latest
/// dragged-to position. Confirming turns the whole gesture into one
/// ChangeSet transaction; cancelling restores `from` in the view and
/// records nothing (no revision advance, no history entry).
#[derive(Clone, Debug)]
struct Gesture {
    entity_id: String,
    from: Vec2,
    preview: Vec2,
    dirty_before: bool,
}

// ─── TASK-818 (Studio E1-02): place/adjust from scene, tree ──
// and inspector. Selection is addressed by stable id everywhere
// (tree rows, resource strip, canvas pick, per-document restore)
// so a rename or a draw-order swap can never move the selection
// to a different entity (REF-XJ1). Numeric edits confirm as one
// shared-history transaction per field; a drag confirms as one
// transaction for the whole gesture (TASK-813). Appearance-only
// state (editorial zoom/pan/grid) lives in
// `room_camera::EditorViewState`, never in the document.

/// One translation axis of the numeric inspector (UI-S10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

impl Axis {
    fn letter(self) -> char {
        match self {
            Axis::X => 'X',
            Axis::Y => 'Y',
        }
    }
    fn field_path(self) -> &'static str {
        match self {
            Axis::X => "translation.x",
            Axis::Y => "translation.y",
        }
    }
    /// Reference centre limits for typed edits (UI-S10: the
    /// prototype clamps the centre to ±320 × ±192). Drags and
    /// arrow nudges are not clamped — only typed values are.
    fn limit(self) -> f32 {
        match self {
            Axis::X => 320.0,
            Axis::Y => 192.0,
        }
    }
}

/// A numeric inspector edit in progress (UI-C06): typed
/// characters accumulate in `buffer` only. Committing parses and
/// confirms one field as one transaction; cancelling restores
/// nothing (nothing was applied) and records nothing. While an
/// edit is open, canvas shortcuts are inert (AC4 negative).
#[derive(Clone, Debug)]
struct FieldEdit {
    entity_id: String,
    axis: Axis,
    buffer: String,
}

/// Per-document editorial snapshot restored when the user comes
/// back to a document (AC3): selection by stable id plus the
/// manual view (pan/zoom/grid). The interruption draft is
/// TASK-817's own per-scene file and is not duplicated here.
#[derive(Clone, Debug)]
struct DocView {
    selected_id: Option<String>,
    pan: Vec2,
    zoom: f32,
    manual: bool,
    grid: bool,
}

/// PNG pixel size from the IHDR header (placement collider
/// sizing, AC1). Pure header parse: no image decoding, so a
/// corrupt header simply falls back to the default size at the
/// call site instead of failing the placement.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 24 || bytes[..8] != MAGIC || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let u32be =
        |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Some((u32be(16), u32be(20)))
}

#[derive(Resource)]
pub(super) struct Studio {
    // The full envelope, including opaque extension fields omitted in gameplay.
    json: Value,
    baseline: Vec<u8>,
    selected: usize,
    dirty: bool,
    confirm_close: bool,
    status: String,
    next: Option<Action>,
    build: Option<JoinHandle<Result<String, String>>>,
    /// Shared SDK service (TASK-813): owns the one ChangeSetService
    /// whose pending book and OperationLog are Studio's history and
    /// the SDK surfaces' history on this instance — the private
    /// position stack is gone. `doc` below is the typed projection
    /// the service applies proposals to; `json` stays the
    /// full-fidelity envelope (component-level extension keys the
    /// typed model does not carry survive only there), and the two
    /// are kept in sync on the one field Studio edits
    /// (`editor.Transform2D` translation).
    service: Arc<SceneService>,
    /// Project root the service store is rooted at.
    root: PathBuf,
    /// Logical store path of this scene (`scenes/<name>.scene.json`).
    logical_path: String,
    /// Content revision (SHA-256 of the stored bytes, the SDK rule
    /// in `FilesystemProjectStore::content_revision`) of `baseline`:
    /// the identity Studio and the SDK compare on save.
    revision: String,
    /// Typed projection of `json` the transactions apply to.
    doc: SceneDocument,
    /// Monotonic counter minting unique transaction ids.
    tx_counter: u64,
    gesture: Option<Gesture>,
    // ── TASK-817 project session state ──────────────────────
    /// This scene's own file path (draft/recents bookkeeping
    /// must not depend on the world's identity resource).
    scene_path: PathBuf,
    /// Where recents persist (`None` = memory only).
    recents_path: Option<PathBuf>,
    /// Recent project directories, most recent first.
    recents: Vec<PathBuf>,
    /// A project change awaiting save/discard/cancel (TASK-817).
    pending_switch: Option<PendingOpen>,
    /// An interruption draft found at open, awaiting an
    /// explicit recover/discard choice (TASK-817).
    pending_draft: Option<DraftFile>,
    /// Only a draft written or explicitly recovered here belongs to this edit.
    owned_draft_revision: Option<String>,
    /// Contextual help is open: canvas shortcuts are inert
    /// until it closes (UI-C05 negative).
    help: bool,
    // ── TASK-818 place/adjust state ─────────────────────────
    /// Numeric inspector edit in progress (buffer only; see
    /// [`FieldEdit`]).
    field_edit: Option<FieldEdit>,
    /// Editorial snapshots by scene path, carried across
    /// switches like the recents bookkeeping (AC3 restore).
    view_stash: std::collections::BTreeMap<PathBuf, DocView>,
    // ── TASK-819 (Studio E1-03) Play/Stop state ─────────────
    /// Play sessions started in this Studio session (AC1:
    /// one F5 in Edit starts exactly one session).
    play_sessions: u64,
    /// Authoring baselines captured at the last Play enter;
    /// empty while editing.
    play_baseline: Vec<PlayBaseline>,
    /// Runtime deltas harvested at the last Stop, awaiting
    /// the user's explicit choice (apply one eligible delta
    /// or discard the rest). Unchosen deltas never touch
    /// the document, the files or the history, and the
    /// next Play discards them.
    pending_deltas: Vec<RuntimeDelta>,
}

#[derive(Clone, Debug)]
enum Action {
    Toggle,
    Save,
    Build,
    Reload,
    Open(PathBuf),
    Scene(i32),
    Next,
    Move(Vec2),
    BeginGesture(String),
    DragTo(Vec2),
    ConfirmGesture,
    CancelGesture,
    Undo,
    Redo,
    Quit,
    // TASK-817 project session commands.
    OpenMostRecent,
    RecoverDraft,
    DiscardDraft,
    SwitchSave,
    SwitchDiscard,
    SwitchCancel,
    NewProject(PathBuf),
    CloneProject(PathBuf, PathBuf),
    ToggleHelp,
    // TASK-818 place/adjust commands (E1-02).
    Select(String),
    ToggleVisibility,
    ToggleVisibilityFor(String),
    RaiseDraw,
    LowerDraw,
    PlaceFile(PathBuf, Vec2),
    AddCollisionSelected,
    SetAxis {
        entity_id: String,
        axis: Axis,
        value: f32,
    },
    BeginFieldEdit(Axis),
    CommitFieldEdit,
    AdvanceFieldEdit,
    ZoomIn,
    ZoomOut,
    FitView,
    ToggleGrid,
    PanBy(Vec2),
    // TASK-819: Stop-time apply-back choice.
    ApplyChosenDelta,
    DiscardDeltas,
}

fn translation(entity: &Value) -> Option<&Value> {
    entity["components"]
        .as_array()?
        .iter()
        .find(|c| c["type_id"] == "editor.Transform2D")?
        .pointer("/values/translation")
}

/// Authored visibility of one envelope entity: an absent
/// `editor.Visible` component means visible (the loader's
/// default), exactly like an explicit `visible: true`.
fn envelope_visible(entity: &Value) -> bool {
    entity["components"]
        .as_array()
        .and_then(|cs| {
            cs.iter()
                .find(|c| c["type_id"] == "editor.Visible")
                .and_then(|c| c.pointer("/values/visible"))
                .and_then(|v| v.as_bool())
        })
        .unwrap_or(true)
}

/// Mutable `/values` object of one envelope component.
fn env_values_mut<'a>(components: &'a mut [Value], type_id: &str) -> Option<&'a mut Value> {
    components
        .iter_mut()
        .find(|c| c["type_id"] == type_id)
        .and_then(|c| c.pointer_mut("/values"))
}

/// Document entity ids in projection order (undo/redo live
/// re-sync iterates the same set the envelope reconciles to).
fn doc_ids_of(doc: &SceneDocument) -> Vec<String> {
    doc.entities
        .iter()
        .map(|e| e.id.as_str().to_owned())
        .collect()
}

/// One `SetComponentField` command value, the shared-history
/// op shape every TASK-818 adjustment confirms through.
fn set_field_command(entity_id: &str, type_id: &str, field_path: &str, value: Value) -> Command {
    Command::SetComponentField {
        entity_id: editor_model::ids::StableId::new(entity_id.to_owned()),
        type_id: ComponentTypeId::new(type_id),
        field_path: field_path.to_owned(),
        value,
    }
}
/// `(x, y)` of one envelope entity's `editor.Transform2D`.
fn translation_of(entity: &Value) -> Option<Vec2> {
    let t = translation(entity)?;
    Some(Vec2::new(t["x"].as_f64()? as f32, t["y"].as_f64()? as f32))
}

/// Locate the project root and logical store path for a scene file:
/// the nearest ancestor carrying `project.json` (the same rooting the
/// SDK services use), else the scene's own directory. The logical
/// path is the `/`-separated relative path the store addresses.
fn service_locator(path: &Path) -> (PathBuf, String) {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut dir = path.parent();
    while let Some(d) = dir {
        if d.join("project.json").is_file() {
            let logical = path
                .strip_prefix(d)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| file_name.clone());
            return (d.to_path_buf(), logical);
        }
        dir = d.parent();
    }
    let root = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    (root, file_name)
}

/// Typed projection of the envelope for the shared services. The
/// envelope itself is untouched (extension fields stay byte-faithful
/// in `json`); only the projection gets the loader's headline
/// defaults (missing version/scene_id/name) so legacy-but-valid
/// scenes the loader tolerates also parse for the SDK services.
fn projection(json: &Value, path: &Path) -> Result<SceneDocument, String> {
    let mut v = json.clone();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "scene".to_string());
    let obj = v.as_object_mut().ok_or("Invalid scene")?;
    if !matches!(obj.get("version"), Some(Value::String(_))) {
        obj.insert("version".into(), Value::from("0.1"));
    }
    if !matches!(obj.get("scene_id"), Some(Value::String(_))) {
        obj.insert("scene_id".into(), Value::from(stem.clone()));
    }
    if !matches!(obj.get("name"), Some(Value::String(_))) {
        obj.insert("name".into(), Value::from(stem));
    }
    serde_json::from_value(v).map_err(|e| format!("scene is not a valid editor document: {e}"))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

// ─── TASK-819 (Studio E1-03): Play/Stop apply-back ───────────
// Stop discards the whole simulation (the level is rebuilt
// from the authoring working copy, never serialized back).
// What Stop *would* keep is computed as field-level
// `RuntimeDelta`s against the baselines captured at Play
// enter, and only an explicitly chosen delta whose
// `ApplyBackPolicy` is not `Never` may be applied back — as
// one ordinary, undoable authoring ChangeSet through the
// shared service. Everything else is diagnostic only and is
// discarded by the next Play.

/// Authoring values of one entity captured at Play enter:
/// the baseline side of the Stop-time field diff.
#[derive(Clone, Debug)]
struct PlayBaseline {
    entity_id: String,
    translation: Option<Vec2>,
    speed: Option<f32>,
    jump_force: Option<f32>,
}

/// The apply-back policy governing `type_id` in this project.
///
/// The native window installs no composition-root schema
/// registry (its root is intentionally empty), so the
/// project on disk is the authority: `editor.*` built-ins
/// never apply back (every builtin schema defaults to
/// `Never`, and built-in registrations cannot be
/// overridden), game types read `<root>/schemas/
/// <type_id>.schema.json`, and anything missing or
/// unparseable falls back to the conservative `Never`
/// default (ADR-0050/D4) — never to the preview host's
/// unknown-type-eligible fallback, which would silently
/// keep runtime values the policy never permitted.
fn apply_back_policy_for(root: &Path, type_id: &str) -> ApplyBackPolicy {
    if type_id.starts_with("editor.") {
        return ApplyBackPolicy::Never;
    }
    let file = root.join("schemas").join(format!("{type_id}.schema.json"));
    let Ok(bytes) = fs::read(&file) else {
        return ApplyBackPolicy::Never;
    };
    let Ok(doc) = serde_json::from_slice::<Value>(&bytes) else {
        return ApplyBackPolicy::Never;
    };
    match doc["apply_back"].as_str() {
        Some("explicit_only") => ApplyBackPolicy::ExplicitOnly,
        Some("tunable") => ApplyBackPolicy::Tunable,
        _ => ApplyBackPolicy::Never,
    }
}

impl Studio {
    fn read(path: &Path) -> Result<Self, String> {
        Self::read_with(path, recents_file().as_deref())
    }

    /// Open a scene with an explicit recents file (tests pass
    /// a scratch path; production passes [`recents_file`]).
    /// Detects an interruption draft for this scene: a draft
    /// whose base is the current saved revision and whose
    /// content differs arms `pending_draft` — the saved scene
    /// itself is never modified by detection.
    fn read_with(path: &Path, recents_path: Option<&Path>) -> Result<Self, String> {
        let baseline = fs::read(path).map_err(|e| e.to_string())?;
        let json: Value = serde_json::from_slice(&baseline).map_err(|e| e.to_string())?;
        let entities = json["entities"].as_array().ok_or("Invalid scene")?;
        let selected = entities
            .iter()
            .position(|e| {
                e["components"]
                    .as_array()
                    .is_some_and(|cs| cs.iter().any(|c| c["type_id"] == "game.PlayerController"))
            })
            .unwrap_or_default();
        let (root, logical_path) = service_locator(path);
        let store = FilesystemProjectStore::new(&root).map_err(|e| e.to_string())?;
        let service = Arc::new(SceneService::new(Arc::new(store)).map_err(|e| e.to_string())?);
        let doc = projection(&json, path)?;
        let revision = content_revision(&baseline);
        let pending_draft =
            read_draft_file(path).filter(|d| d.base_revision == revision && d.json != json);
        let status = if pending_draft.is_some() {
            "Draft from an interruption found — Recover draft or Discard draft (saved scene unchanged)"
                .into()
        } else {
            "Drop project.json or a scene to open".into()
        };
        Ok(Self {
            json,
            baseline: baseline.clone(),
            selected,
            dirty: false,
            confirm_close: false,
            status,
            next: None,
            build: None,
            service,
            root,
            logical_path,
            revision,
            doc,
            tx_counter: 0,
            gesture: None,
            scene_path: path.to_path_buf(),
            recents: recents_path.map(load_recents).unwrap_or_default(),
            recents_path: recents_path.map(Path::to_path_buf),
            pending_switch: None,
            pending_draft,
            owned_draft_revision: None,
            help: false,
            field_edit: None,
            view_stash: std::collections::BTreeMap::new(),
            play_sessions: 0,
            play_baseline: Vec::new(),
            pending_deltas: Vec::new(),
        })
    }
    /// The selected entity, if the scene has any (an empty
    /// room is a valid scene with no selection).
    fn selected_entity(&self) -> Option<&Value> {
        self.json["entities"].as_array()?.get(self.selected)
    }
    fn entity(&self) -> &Value {
        static NULL: Value = Value::Null;
        self.selected_entity().unwrap_or(&NULL)
    }
    /// Both inspector and id-based consumers see the live preview.
    fn displayed_position(&self, entity: &Value) -> Option<Vec2> {
        if let Some(gesture) = &self.gesture
            && entity["id"] == gesture.entity_id
        {
            return Some(gesture.preview);
        }
        translation_of(entity)
    }
    fn position(&self) -> Option<Vec2> {
        self.displayed_position(self.selected_entity()?)
    }
    fn position_of(&self, entity_id: &str) -> Option<Vec2> {
        let entity = self.json["entities"]
            .as_array()?
            .iter()
            .find(|e| e["id"] == entity_id)?;
        self.displayed_position(entity)
    }
    /// Stable id of the selection (TASK-818): tree, canvas,
    /// inspector and restore all address entities by id, never
    /// by list position or visible name (REF-XJ1).
    fn selected_id(&self) -> Option<String> {
        self.selected_entity()
            .and_then(|e| e["id"].as_str())
            .map(str::to_owned)
    }
    /// Select by stable id. Changing the selection cancels a
    /// pending typed edit (its buffer belongs to the old entity).
    fn select_by_id(&mut self, id: &str) -> Result<(), String> {
        let index = self.json["entities"]
            .as_array()
            .and_then(|es| es.iter().position(|e| e["id"] == id))
            .ok_or_else(|| format!("Entity {id} unavailable"))?;
        if index != self.selected {
            self.field_edit = None;
        }
        self.selected = index;
        Ok(())
    }
    /// Typed-projection visibility of `id` (absent component =
    /// visible, the loader default).
    fn doc_visible(&self, id: &str) -> bool {
        self.doc
            .entities
            .iter()
            .find(|e| e.id.as_str() == id)
            .and_then(|e| {
                e.components
                    .iter()
                    .find(|c| c.type_id.as_str() == "editor.Visible")
                    .and_then(|c| c.values.pointer("/visible"))
                    .and_then(|v| v.as_bool())
            })
            .unwrap_or(true)
    }
    fn can_raise(&self) -> bool {
        self.selected > 0
    }
    fn can_lower(&self) -> bool {
        let n = self.json["entities"].as_array().map_or(0, |a| a.len());
        n > 0 && self.selected + 1 < n
    }
    /// The inspector line (UI-S10/S11): identity first, then the
    /// editable transform numbers, draw-order position, and the
    /// read-only origin facts (texture file name, anchor,
    /// visibility) of the same entity — never a previous
    /// selection's data. A pending typed edit appends its raw
    /// buffer so typing is visible before it commits.
    fn inspector_text(&self) -> String {
        let Some(entity) = self.selected_entity() else {
            return "Empty room".into();
        };
        let id = entity["id"].as_str().unwrap_or("?");
        let name = entity["name"].as_str().unwrap_or(id);
        let components = entity["components"].as_array();
        let comp =
            |type_id: &str| components.and_then(|cs| cs.iter().find(|c| c["type_id"] == type_id));
        let transform = comp("editor.Transform2D");
        let num = |c: Option<&Value>, path: &str, fallback: f64| {
            c.and_then(|c| c.pointer(path))
                .and_then(|v| v.as_f64())
                .unwrap_or(fallback)
        };
        let (x, y) = match self.position() {
            Some(p) => (p.x, p.y),
            None => (0.0, 0.0),
        };
        let rotation = num(transform, "/values/rotation", 0.0);
        let scale_x = num(transform, "/values/scale/x", 1.0);
        let scale_y = num(transform, "/values/scale/y", 1.0);
        let sprite = comp("editor.Sprite2D");
        let asset = sprite
            .and_then(|c| c.pointer("/values/asset"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("—");
        let anchor = sprite
            .and_then(|c| c.pointer("/values/anchor"))
            .and_then(|v| v.as_str())
            .unwrap_or("Center");
        let has_clip = sprite
            .and_then(|c| c.pointer("/values/clip"))
            .is_some_and(|v| !v.is_null());
        let mut text = format!(
            "{name} ({id})  X {x:.1} Y {y:.1}  Rot {rotation:.0}°  Scale {scale_x:.2}×{scale_y:.2}  Orden {}  {asset} · {anchor} · {}",
            self.selected + 1,
            if envelope_visible(entity) {
                "Visible"
            } else {
                "Hidden"
            },
        );
        if id == "player" && !has_clip && asset != "—" {
            text.push_str(" · Sin clip vinculado");
        }
        if let Some(edit) = &self.field_edit
            && edit.entity_id == id
        {
            text.push_str(&format!("  EDIT {}: {}_", edit.axis.letter(), edit.buffer));
        }
        text
    }
    /// Remember `project_dir` as the most recent project and
    /// persist best-effort (a read-only home disables recents
    /// silently; editing never depends on it).
    fn record_recent(&mut self, project_dir: &Path) {
        record_recent_in(&mut self.recents, project_dir);
        if let Some(path) = &self.recents_path
            && let Err(e) = save_recents(path, &self.recents)
        {
            eprintln!("studio: recents not saved: {e}");
        }
    }
    fn clear_owned_draft(&mut self) -> Result<(), String> {
        if let Some(revision) = &self.owned_draft_revision {
            remove_draft(&self.scene_path, revision)?;
            self.owned_draft_revision = None;
        }
        Ok(())
    }
    /// Mirror committed edits only. Returning to the saved scene via
    /// Undo or Redo must also retire this edit's interruption draft.
    fn autosave_draft(&mut self) {
        if !self.dirty {
            if let Err(e) = self.clear_owned_draft() {
                self.status = format!("Draft not cleared: {e}");
            }
            return;
        }
        match write_draft_file(
            &self.scene_path,
            &self.json,
            &self.revision,
            self.owned_draft_revision.as_deref(),
        ) {
            Ok(revision) => self.owned_draft_revision = Some(revision),
            Err(e) => self.status = format!("Draft not saved: {e}"),
        }
    }
    /// Compare the pending draft against the last saved scene:
    /// one line per entity whose position differs.
    fn draft_diffs(&self) -> Vec<String> {
        let Some(draft) = &self.pending_draft else {
            return Vec::new();
        };
        let Ok(saved) = serde_json::from_slice::<Value>(&self.baseline) else {
            return Vec::new();
        };
        let fmt = |p: Option<(f64, f64)>| match p {
            Some((x, y)) => format!("({x}, {y})"),
            None => "—".into(),
        };
        let mut lines = Vec::new();
        let ids: Vec<&str> = draft.json["entities"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e["id"].as_str())
            .collect();
        for id in ids {
            let before = envelope_position(&saved, id);
            let after = envelope_position(&draft.json, id);
            if before != after {
                lines.push(format!(
                    "{id}: saved {} → draft {}",
                    fmt(before),
                    fmt(after)
                ));
            }
        }
        lines
    }
    /// Recover the pending draft into the working copy. The
    /// saved scene file and the baseline revision identity are
    /// untouched — the recovery stays unsaved (dirty) until an
    /// explicit save replaces the last saved scene. The live
    /// world follows the recovered document (entity set,
    /// visibility and transforms), so inspector and canvas
    /// never disagree after a recovery.
    fn recover_draft(&mut self, world: &mut World) -> Result<(), String> {
        if self.dirty {
            return Err("Undo current edits before recovering a draft".into());
        }
        let draft = self.pending_draft.as_ref().ok_or("No draft to recover")?;
        checked_draft(&draft_path_for(&self.scene_path), &draft.file_revision)?;
        let doc = projection(&draft.json, &self.scene_path)?;
        let keep_id = self
            .selected_entity()
            .and_then(|e| e["id"].as_str())
            .map(str::to_owned);
        let draft = self.pending_draft.take().expect("draft validated above");
        self.json = draft.json;
        self.doc = doc;
        self.sync_live_entities(world);
        for entity in doc_ids_of(&self.doc) {
            self.sync_live_visibility(world, &entity, self.doc_visible(&entity));
        }
        self.sync_all_transforms(world);
        self.owned_draft_revision = Some(draft.file_revision);
        let len = self.json["entities"].as_array().map_or(0, |a| a.len());
        self.selected = keep_id
            .and_then(|id| {
                self.json["entities"]
                    .as_array()
                    .and_then(|a| a.iter().position(|e| e["id"] == id))
            })
            .unwrap_or(0)
            .min(len.saturating_sub(1));
        self.refresh_dirty();
        self.status = "Recovered unsaved draft — Ctrl+S saves it over the last saved scene".into();
        println!("studio: recovered draft for {}", self.scene_path.display());
        Ok(())
    }
    /// Discard the pending draft file only; the working copy
    /// (the saved scene, as opened) is unchanged.
    fn discard_draft(&mut self) -> Result<(), String> {
        let draft = self.pending_draft.as_ref().ok_or("No draft to discard")?;
        remove_draft(&self.scene_path, &draft.file_revision)?;
        self.pending_draft = None;
        self.status = "Draft discarded — saved scene unchanged".into();
        Ok(())
    }
    fn sync_after_history_change(&mut self, world: &mut World) {
        // TASK-818: undoing a placement/visibility also
        // reconciles the envelope set and the live world.
        self.reconcile_envelope_entities();
        self.sync_translations_from_doc();
        self.sync_live_entities(world);
        for entity in doc_ids_of(&self.doc) {
            self.sync_live_visibility(world, &entity, self.doc_visible(&entity));
        }
        // TASK-819: generic fields (apply-back tweaks)
        // mirror the same way translations do.
        self.sync_component_fields_from_doc();
        self.sync_all_transforms(world);
        self.refresh_dirty();
        if !self.dirty {
            self.status = "Restored".into();
        } else {
            self.status = "Unsaved   Ctrl+S to save".into();
        }
        self.autosave_draft();
    }
    /// Whether the shared history can undo (top entry not yet undone).
    fn can_undo(&self) -> bool {
        self.service.change_sets().history().can_undo()
    }
    /// Whether the shared history can redo (an undone unit awaits).
    fn can_redo(&self) -> bool {
        self.service.change_sets().history().can_redo()
    }
    fn refresh_dirty(&mut self) {
        self.dirty = serde_json::from_slice::<Value>(&self.baseline)
            .ok()
            .as_ref()
            != Some(&self.json);
    }
    /// Position of `id` in the typed projection (transaction state),
    /// independent of the current gesture preview.
    fn doc_position(&self, id: &str) -> Option<Vec2> {
        let entity = self.doc.entities.iter().find(|e| e.id.as_str() == id)?;
        let component = entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.Transform2D")?;
        let t = component.values.pointer("/translation")?;
        Some(Vec2::new(t["x"].as_f64()? as f32, t["y"].as_f64()? as f32))
    }
    /// Copy every typed editable field into the envelope:
    /// translation (TASK-813), rotation/scale when authored, and
    /// `editor.Visible.visible` (TASK-818). Envelope-only keys
    /// (extension data, translation customs) survive verbatim —
    /// only keys the typed projection owns are overwritten, and
    /// only where the envelope already carries the component.
    fn sync_translations_from_doc(&mut self) {
        let Some(entities) = self.json["entities"].as_array_mut() else {
            return;
        };
        for entity in entities {
            let Some(id) = entity["id"].as_str().map(str::to_owned) else {
                continue;
            };
            let Some(doc_entity) = self.doc.entities.iter().find(|e| e.id.as_str() == id) else {
                continue;
            };
            if !doc_entity.name.is_empty() {
                entity["name"] = json!(doc_entity.name);
            }
            let doc_values = |type_id: &str| {
                doc_entity
                    .components
                    .iter()
                    .find(|c| c.type_id.as_str() == type_id)
                    .map(|c| c.values.clone())
            };
            let Some(components) = entity["components"].as_array_mut() else {
                continue;
            };
            if let (Some(doc), Some(env)) = (
                doc_values("editor.Transform2D"),
                env_values_mut(components, "editor.Transform2D"),
            ) {
                if let (Some(dt), Some(et)) =
                    (doc.pointer("/translation"), env.pointer_mut("/translation"))
                {
                    if let Some(x) = dt.get("x") {
                        et["x"] = x.clone();
                    }
                    if let Some(y) = dt.get("y") {
                        et["y"] = y.clone();
                    }
                }
                if doc.get("rotation").is_some()
                    && let Some(r) = env.pointer_mut("/rotation")
                {
                    *r = doc["rotation"].clone();
                }
                if let (Some(ds), Some(es)) = (doc.pointer("/scale"), env.pointer_mut("/scale")) {
                    if let Some(x) = ds.get("x") {
                        es["x"] = x.clone();
                    }
                    if let Some(y) = ds.get("y") {
                        es["y"] = y.clone();
                    }
                }
            }
            if let Some(doc) = doc_values("editor.Visible")
                && let Some(visible) = doc.get("visible").cloned()
            {
                match env_values_mut(components, "editor.Visible") {
                    Some(env) => env["visible"] = visible,
                    None => components.push(json!({
                        "type_id": "editor.Visible",
                        "values": {"visible": visible}
                    })),
                }
            }
        }
    }
    /// Reconcile the envelope entity set/order with the typed
    /// projection (TASK-818): matched entities keep their
    /// envelope verbatim (extension fields survive), entities
    /// the projection gained (placement, redo after undo) are
    /// synthesized from their components, and entities it lost
    /// (undo placement) drop out — so the saved scene always
    /// describes exactly the document the history holds.
    fn reconcile_envelope_entities(&mut self) {
        let Some(entities) = self.json["entities"].as_array().cloned() else {
            return;
        };
        let mut next: Vec<Value> = Vec::with_capacity(self.doc.entities.len());
        for doc_entity in &self.doc.entities {
            let id = doc_entity.id.as_str();
            if let Some(existing) = entities.iter().find(|e| e["id"] == id) {
                next.push(existing.clone());
            } else {
                next.push(json!({
                    "id": id,
                    "name": doc_entity.name,
                    "components": doc_entity.components.iter().map(|c| json!({
                        "type_id": c.type_id.as_str(),
                        "values": c.values
                    })).collect::<Vec<_>>()
                }));
            }
        }
        self.json["entities"] = Value::Array(next);
        // Undoing a placement of the selected (last) entity
        // must not leave the selection index out of range.
        let len = self.doc.entities.len();
        self.selected = self.selected.min(len.saturating_sub(1));
    }
    /// Bring the live world in line with the typed projection's
    /// entity set (TASK-818): despawn entities the document no
    /// longer holds (undo a placement), spawn ones it gained
    /// (placement, redo). Existing entities are untouched here —
    /// transform/visibility syncs own their fields.
    fn sync_live_entities(&self, world: &mut World) {
        let keep: std::collections::HashSet<String> = self
            .doc
            .entities
            .iter()
            .map(|e| e.id.as_str().to_owned())
            .collect();
        let stale: Vec<Entity> = {
            let mut query = world.query::<(Entity, &SceneStableId)>();
            query
                .iter(world)
                .filter(|(_, id)| !keep.contains(&id.0))
                .map(|(e, _)| e)
                .collect()
        };
        for entity in stale {
            world.despawn(entity);
        }
        for doc_entity in &self.doc.entities {
            let id = doc_entity.id.as_str();
            let present = {
                let mut query = world.query::<&SceneStableId>();
                query.iter(world).any(|s| s.0 == id)
            };
            if !present {
                self.spawn_live_entity(world, id);
            }
        }
    }
    /// Spawn one document entity into the live world through the
    /// same loader route a scene switch uses (`spawn_window_scene`
    /// on a one-entity asset document), then stamp the stable id
    /// the loader-only fallback does not carry.
    fn spawn_live_entity(&self, world: &mut World, id: &str) {
        let Some(envelope_entity) = self.json["entities"]
            .as_array()
            .and_then(|es| es.iter().find(|e| e["id"] == id).cloned())
        else {
            return;
        };
        let single = json!({
            "version": "0.1",
            "scene_id": self.doc.scene_id,
            "name": self.doc.name,
            "entities": [envelope_entity],
        });
        let Ok((asset_doc, _, _, _)) = parse_scene_document(single, &self.scene_path) else {
            return;
        };
        spawn_window_scene(world, &asset_doc);
        let stamped = {
            let mut query = world.query::<&SceneStableId>();
            query.iter(world).any(|s| s.0 == id)
        };
        if !stamped {
            let found = {
                let mut query = world.query::<(Entity, &examples_bevy_harness::loader::OriginId)>();
                query
                    .iter(world)
                    .find(|(_, origin)| origin.0 == id)
                    .map(|(e, _)| e)
            };
            if let Some(entity) = found {
                world
                    .entity_mut(entity)
                    .insert(SceneStableId(id.to_owned()));
            }
        }
    }
    /// Push every typed translation into the live Bevy transforms.
    fn sync_all_transforms(&self, world: &mut World) {
        let mut query = world.query::<(&SceneStableId, &mut Transform)>();
        for (id, mut transform) in query.iter_mut(world) {
            if let Some(pos) = self.doc_position(&id.0) {
                transform.translation.x = pos.x;
                transform.translation.y = pos.y;
            }
        }
    }
    /// Preview only on the canvas. A round trip through f32 would
    /// otherwise rewrite integer or high-precision JSON coordinates.
    fn set_view_translation(world: &mut World, entity_id: &str, pos: Vec2) -> Result<(), String> {
        let mut query = world.query::<(&SceneStableId, &mut Transform)>();
        let (_, mut transform) = query
            .iter_mut(world)
            .find(|(k, _)| k.0 == entity_id)
            .ok_or("Entity unavailable")?;
        transform.translation.x = pos.x;
        transform.translation.y = pos.y;
        Ok(())
    }
    /// Confirm a batch of commands as ONE shared-history
    /// transaction (TASK-813 core, generalized for TASK-818):
    /// applied through the shared ChangeSetService over the
    /// typed projection and recorded once. On failure the
    /// projection and the history are untouched (the service
    /// validates before applying). Envelope/live sync stays
    /// with the caller, as in `confirm_move`'s original tail.
    fn confirm_commands(&mut self, rationale: &str, ops: Vec<Command>) -> Result<(), String> {
        if ops.is_empty() {
            return Ok(());
        }
        let cs = PendingChangeSet {
            id: format!("studio-{}-{}", self.doc.scene_id, self.tx_counter + 1),
            origin: ChangeOrigin::Human,
            actor: Principal::User,
            rationale: rationale.to_owned(),
            ops: ops
                .into_iter()
                .map(|c| serde_json::to_value(c).expect("an editor command always serializes"))
                .collect(),
            submitted_at_ms: now_ms(),
            base_revision: Some(ObservedRevision::new(document_revision(&self.doc))),
            selection: None,
        };
        ChangeSetServicePort::apply_change_set(
            self.service.change_sets(),
            &mut self.doc,
            None,
            &cs,
            &editor_bevy::operation_log::ProcessorApply,
        )
        .map_err(|e| format!("{}: {e}", e.code().as_str()))?;
        self.tx_counter += 1;
        Ok(())
    }
    /// Apply field writes to one entity as a single shared
    /// transaction: one ChangeSet of `SetComponentField` ops
    /// through the shared ChangeSetService/TransactionKernel
    /// over the typed projection, recorded once in the
    /// shared history, then envelope/view sync. On failure
    /// the projection, the history and the envelope are all
    /// untouched. Callers own status/draft messaging.
    #[allow(clippy::too_many_arguments)]
    fn apply_authoring_fields(
        &mut self,
        world: &mut World,
        entity_id: &str,
        type_id: &str,
        fields: &[(String, Value)],
        origin: ChangeOrigin,
        actor: Principal,
        rationale: String,
    ) -> Result<usize, String> {
        let ops: Vec<Value> = fields
            .iter()
            .map(|(field_path, value)| {
                serde_json::to_value(Command::SetComponentField {
                    entity_id: editor_model::ids::StableId::new(entity_id.to_owned()),
                    type_id: ComponentTypeId::new(type_id),
                    field_path: field_path.clone(),
                    value: value.clone(),
                })
                .expect("a SetComponentField command always serializes")
            })
            .collect();
        let cs = PendingChangeSet {
            id: format!("studio-{}-{}", self.doc.scene_id, self.tx_counter + 1),
            origin,
            actor,
            rationale,
            ops,
            submitted_at_ms: now_ms(),
            base_revision: Some(ObservedRevision::new(document_revision(&self.doc))),
            selection: None,
        };
        let applied = ChangeSetServicePort::apply_change_set(
            self.service.change_sets(),
            &mut self.doc,
            None,
            &cs,
            &editor_bevy::operation_log::ProcessorApply,
        )
        .map_err(|e| format!("{}: {e}", e.code().as_str()))?;
        self.tx_counter += 1;
        self.sync_translations_from_doc();
        self.sync_all_transforms(world);
        self.refresh_dirty();
        Ok(applied.ops.len())
    }

    /// Confirm one move as a single shared transaction: one
    /// ChangeSet (translation.x + translation.y ops). A no-op
    /// move (from == to) records nothing.
    fn confirm_move(
        &mut self,
        world: &mut World,
        entity_id: &str,
        from: Vec2,
        to: Vec2,
    ) -> Result<(), String> {
        if from == to {
            return Ok(());
        }
        self.confirm_commands(
            &format!("Move {entity_id} to ({}, {})", to.x, to.y),
            vec![
                set_field_command(
                    entity_id,
                    "editor.Transform2D",
                    "translation.x",
                    json!(to.x),
                ),
                set_field_command(
                    entity_id,
                    "editor.Transform2D",
                    "translation.y",
                    json!(to.y),
                ),
            ],
        )?;
        self.sync_translations_from_doc();
        self.sync_all_transforms(world);
        self.refresh_dirty();
        self.status = "Unsaved   Ctrl+S to save".into();
        self.autosave_draft();
        println!("studio: moved {entity_id} x={} y={}", to.x, to.y);
        Ok(())
    }
    fn begin_gesture(&mut self, entity_id: &str) -> Result<(), String> {
        if self.gesture.is_some() {
            return Err("Gesture already in progress".into());
        }
        let index = self.json["entities"]
            .as_array()
            .and_then(|es| es.iter().position(|e| e["id"] == entity_id))
            .ok_or("Entity unavailable")?;
        // TASK-818 (UI-S05): a hidden entity cannot be grabbed
        // on the canvas — the eye toggle brings it back first.
        // (The canvas pick already filters `Visibility::Hidden`;
        // this guard keeps direct dispatch honest too.)
        if !self.doc_visible(entity_id) {
            return Err(format!("{entity_id} is hidden — show it before moving"));
        }
        self.selected = index;
        let from = self.position().ok_or("No transform")?;
        self.gesture = Some(Gesture {
            entity_id: entity_id.to_owned(),
            from,
            preview: from,
            dirty_before: self.dirty,
        });
        Ok(())
    }
    fn drag_to(&mut self, world: &mut World, pos: Vec2) -> Result<(), String> {
        let gesture = self.gesture.as_mut().ok_or("No gesture in progress")?;
        Self::set_view_translation(world, &gesture.entity_id, pos)?;
        gesture.preview = pos;
        self.dirty = gesture.dirty_before || pos != gesture.from;
        Ok(())
    }
    fn cancel_gesture(&mut self, world: &mut World) -> Result<(), String> {
        let gesture = self.gesture.take().ok_or("No gesture in progress")?;
        self.dirty = gesture.dirty_before;
        Self::set_view_translation(world, &gesture.entity_id, gesture.from)?;
        self.status = "Gesture cancelled".into();
        Ok(())
    }
    fn confirm_gesture(&mut self, world: &mut World) -> Result<(), String> {
        let gesture = self.gesture.take().ok_or("No gesture in progress")?;
        match self.confirm_move(world, &gesture.entity_id, gesture.from, gesture.preview) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.dirty = gesture.dirty_before;
                let _ = Self::set_view_translation(world, &gesture.entity_id, gesture.from);
                Err(e)
            }
        }
    }
    // ── TASK-818 place/adjust operations ────────────────────
    /// Set one translation axis as one shared transaction
    /// (UI-S10). Only that axis moves — the other coordinate is
    /// not written (the negative that row must detect). Typed
    /// values clamp to the reference centre range; a no-op
    /// records nothing.
    fn set_axis(
        &mut self,
        world: &mut World,
        entity_id: &str,
        axis: Axis,
        raw_value: f32,
    ) -> Result<(), String> {
        let limit = axis.limit();
        let value = raw_value.clamp(-limit, limit);
        if let Some(pos) = self.doc_position(entity_id) {
            let current = match axis {
                Axis::X => pos.x,
                Axis::Y => pos.y,
            };
            if current == value {
                self.status = "Unchanged".into();
                return Ok(());
            }
        }
        self.confirm_commands(
            &format!("Set {entity_id} {}={value}", axis.field_path()),
            vec![set_field_command(
                entity_id,
                "editor.Transform2D",
                axis.field_path(),
                json!(value),
            )],
        )?;
        self.sync_translations_from_doc();
        self.sync_all_transforms(world);
        self.refresh_dirty();
        self.status = if value != raw_value {
            format!("Clamped {} to ±{limit} (inspector range)", axis.letter())
        } else {
            "Unsaved   Ctrl+S to save".into()
        };
        self.autosave_draft();
        println!("studio: set {entity_id} {}={value}", axis.field_path());
        Ok(())
    }
    fn begin_field_edit(&mut self, axis: Axis) -> Result<(), String> {
        let entity_id = self.selected_id().ok_or("Select an entity")?;
        self.position().ok_or("No transform")?;
        self.field_edit = Some(FieldEdit {
            entity_id,
            axis,
            buffer: String::new(),
        });
        self.status = format!(
            "Editing {} — type a number, Enter commits, Esc cancels",
            axis.letter()
        );
        Ok(())
    }
    /// Commit the pending typed edit as one transaction. An
    /// unparsable buffer keeps the edit open with an error
    /// status (typing continues); an empty buffer cancels.
    fn commit_field_edit(&mut self, world: &mut World) -> Result<(), String> {
        let edit = self.field_edit.take().ok_or("No field edit in progress")?;
        if edit.buffer.trim().is_empty() {
            self.status = "Field edit cancelled (empty)".into();
            return Err("Field edit cancelled".into());
        }
        let value: f32 = match edit.buffer.trim().parse() {
            Ok(v) => v,
            Err(_) => {
                self.status = format!("Invalid number '{}' — still editing", edit.buffer);
                self.field_edit = Some(edit);
                return Err("Invalid number".into());
            }
        };
        // Route through dispatch so the typed commit is the
        // same public action a test/agent would send.
        self.dispatch(
            world,
            Action::SetAxis {
                entity_id: edit.entity_id.clone(),
                axis: edit.axis,
                value,
            },
        )
    }
    /// Tab inside the numeric editor (UI-C06 partial): commit
    /// the current axis, then open the other axis on the same
    /// entity. A failed commit stays on the current axis.
    fn advance_field_edit(&mut self, world: &mut World) -> Result<(), String> {
        let next = self
            .field_edit
            .as_ref()
            .map(|e| match e.axis {
                Axis::X => Axis::Y,
                Axis::Y => Axis::X,
            })
            .ok_or("No field edit in progress")?;
        self.commit_field_edit(world)?;
        // The commit may have closed the edit (empty buffer);
        // reopening on the same selection is the Tab contract.
        if self.field_edit.is_none() {
            self.begin_field_edit(next)?;
        }
        Ok(())
    }
    fn cancel_field_edit(&mut self) {
        self.field_edit = None;
        self.status = "Field edit cancelled".into();
    }
    /// Flip `editor.Visible.visible` for one entity (UI-S05).
    /// With the component authored this is one shared-history
    /// field transaction; without it the component is appended
    /// to projection + envelope directly (the bin composition
    /// installs no schema registry, so `AddComponent` would
    /// fail typed there) and the flip itself is still synced
    /// live. Either way the loader replays the saved value.
    fn toggle_visibility(&mut self, world: &mut World, entity_id: &str) -> Result<(), String> {
        let target = !self.doc_visible(entity_id);
        let doc_entity = self
            .doc
            .entities
            .iter_mut()
            .find(|e| e.id.as_str() == entity_id)
            .ok_or("Entity unavailable")?;
        let has_component = doc_entity
            .components
            .iter()
            .any(|c| c.type_id.as_str() == "editor.Visible");
        if has_component {
            self.confirm_commands(
                &format!("Visibility {entity_id}={target}"),
                vec![set_field_command(
                    entity_id,
                    "editor.Visible",
                    "visible",
                    json!(target),
                )],
            )?;
        } else {
            doc_entity
                .components
                .push(editor_model::component::ComponentInstance {
                    type_id: ComponentTypeId::new("editor.Visible"),
                    values: json!({ "visible": target }),
                });
            if let Some(entity) = self.json["entities"]
                .as_array_mut()
                .and_then(|es| es.iter_mut().find(|e| e["id"] == entity_id))
                && let Some(components) = entity["components"].as_array_mut()
            {
                components.push(json!({
                    "type_id": "editor.Visible",
                    "values": {"visible": target}
                }));
            }
        }
        self.sync_translations_from_doc();
        self.sync_live_visibility(world, entity_id, target);
        self.refresh_dirty();
        self.status = if target {
            "Shown   Ctrl+S to save".into()
        } else {
            "Hidden   Ctrl+S to save".into()
        };
        self.autosave_draft();
        println!("studio: {entity_id} visible={target}");
        Ok(())
    }
    fn sync_live_visibility(&self, world: &mut World, entity_id: &str, visible: bool) {
        let mut query = world.query::<(&SceneStableId, &mut Visibility)>();
        for (id, mut visibility) in query.iter_mut(world) {
            if id.0 == entity_id {
                *visibility = if visible {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
        }
    }
    /// Add the basic existing collision (`game.PlatformCollider`,
    /// AC1) to the selected entity. The bin composition installs
    /// no schema registry, where `AddComponent` is rejected
    /// typed (and `game.PlatformCollider` has no seeded schema),
    /// so when no registry is present the component is appended
    /// to projection + envelope directly and inserted live; with
    /// a registry it confirms as one shared transaction. The
    /// half extents come from the live sprite quad (the same
    /// fallback the scenery seeding uses), never from a texture.
    fn add_collision_selected(&mut self, world: &mut World) -> Result<(), String> {
        let entity_id = self.selected_id().ok_or("Select an entity")?;
        let doc_entity = self
            .doc
            .entities
            .iter()
            .find(|e| e.id.as_str() == entity_id)
            .ok_or("Entity unavailable")?;
        if doc_entity
            .components
            .iter()
            .any(|c| c.type_id.as_str() == "game.PlatformCollider")
        {
            return Err("Basic collision already present".into());
        }
        let mut half = Vec2::splat(16.0);
        {
            let mut query = world.query::<(&SceneStableId, &Transform, &Sprite)>();
            if let Some((_, transform, sprite)) =
                query.iter(world).find(|(id, ..)| id.0 == entity_id)
            {
                let size = sprite
                    .custom_size
                    .or_else(|| sprite.rect.map(|r| r.size()))
                    .unwrap_or(Vec2::splat(32.0))
                    * transform.scale.truncate().abs();
                if size.x > 0.0 && size.y > 0.0 {
                    half = size * 0.5;
                }
            }
        }
        let values = json!({
            "half_width": half.x,
            "half_height": half.y,
            "anchor_x": 0.0,
            "anchor_y": 0.0,
            "one_way": false
        });
        let registry_present = editor_bevy::ports_bridge::with_user_schema_registry().is_some();
        if registry_present {
            self.confirm_commands(
                &format!("Add basic collision to {entity_id}"),
                vec![Command::AddComponent {
                    entity_id: editor_model::ids::StableId::new(entity_id.clone()),
                    type_id: ComponentTypeId::new("game.PlatformCollider"),
                    values: values.clone(),
                }],
            )?;
        } else {
            if let Some(doc_entity) = self
                .doc
                .entities
                .iter_mut()
                .find(|e| e.id.as_str() == entity_id)
            {
                doc_entity
                    .components
                    .push(editor_model::component::ComponentInstance {
                        type_id: ComponentTypeId::new("game.PlatformCollider"),
                        values: values.clone(),
                    });
            }
            if let Some(entity) = self.json["entities"]
                .as_array_mut()
                .and_then(|es| es.iter_mut().find(|e| e["id"] == entity_id))
                && let Some(components) = entity["components"].as_array_mut()
            {
                components.push(json!({
                    "type_id": "game.PlatformCollider",
                    "values": values
                }));
            }
        }
        self.sync_translations_from_doc();
        let collider =
            PlatformCollider::new([half.x, half.y], [0.0, 0.0], false).unwrap_or_default();
        {
            let target = {
                let mut query = world.query::<(Entity, &SceneStableId)>();
                query
                    .iter(world)
                    .find(|(_, id)| id.0 == entity_id)
                    .map(|(e, _)| e)
            };
            if let Some(entity) = target {
                world.entity_mut(entity).insert(collider);
            }
        }
        self.refresh_dirty();
        self.status = "Basic collision added   Ctrl+S to save".into();
        self.autosave_draft();
        println!("studio: basic collision on {entity_id}");
        Ok(())
    }
    /// Place a dropped PNG as a new selected entity with the
    /// basic collision born attached (AC1). A file already under
    /// the project's `resources/` is referenced in place; a file
    /// dropped from elsewhere is copied into `resources/` first
    /// (refusing to overwrite different content). The creation
    /// is one shared-history transaction, so undo removes the
    /// entity from document, envelope and live world together.
    fn place_file(&mut self, world: &mut World, path: &Path, pos: Vec2) -> Result<(), String> {
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        if !extension.eq_ignore_ascii_case("png") {
            return Err(format!(
                "{} is not a PNG — only PNG drops place entities",
                path.display()
            ));
        }
        if !path.is_file() {
            return Err(format!("{} not found", path.display()));
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        let (width, height) = png_size(&bytes).unwrap_or((64, 64));
        let resources = self.root.join("resources");
        let asset: String = if let Ok(relative) = path.strip_prefix(&resources) {
            relative.to_string_lossy().replace('\\', "/")
        } else {
            let name = path
                .file_name()
                .ok_or("Dropped file has no name")?
                .to_string_lossy()
                .into_owned();
            fs::create_dir_all(&resources).map_err(|e| e.to_string())?;
            let destination = resources.join(&name);
            if destination.exists() {
                if fs::read(&destination).map_err(|e| e.to_string())? != bytes {
                    return Err(format!(
                        "{} already exists with different content — rename the dropped file",
                        destination.display()
                    ));
                }
            } else {
                fs::write(&destination, &bytes).map_err(|e| e.to_string())?;
            }
            name
        };
        let stem = Path::new(&asset)
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("sprite")
            .to_owned();
        let mut counter = 0;
        let entity_id = loop {
            let candidate = if counter == 0 {
                format!("drop_{stem}")
            } else {
                format!("drop_{stem}_{counter}")
            };
            if !self.doc.entities.iter().any(|e| e.id.as_str() == candidate) {
                break candidate;
            }
            counter += 1;
        };
        let component = |type_id: &str, values: Value| editor_model::component::ComponentInstance {
            type_id: ComponentTypeId::new(type_id),
            values,
        };
        let components = vec![
            component(
                "editor.Transform2D",
                json!({
                    "translation": {"x": pos.x, "y": pos.y},
                    "rotation": 0.0,
                    "scale": {"x": 1.0, "y": 1.0}
                }),
            ),
            component(
                "editor.Sprite2D",
                json!({
                    "asset": asset,
                    "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0},
                    "anchor": "Center"
                }),
            ),
            component("editor.Visible", json!({ "visible": true })),
            component(
                "game.PlatformCollider",
                json!({
                    "half_width": (width as f32 * 0.5).max(1.0),
                    "half_height": (height as f32 * 0.5).max(1.0),
                    "anchor_x": 0.0,
                    "anchor_y": 0.0,
                    "one_way": false
                }),
            ),
        ];
        self.confirm_commands(
            &format!("Place {asset} at ({}, {})", pos.x, pos.y),
            vec![Command::CreateEntity {
                id: editor_model::ids::StableId::new(entity_id.clone()),
                name: stem,
                components,
            }],
        )?;
        self.reconcile_envelope_entities();
        self.sync_translations_from_doc();
        self.select_by_id(&entity_id)?;
        self.sync_live_entities(world);
        self.refresh_dirty();
        self.status = format!("Placed {entity_id}   Ctrl+S to save");
        self.autosave_draft();
        println!(
            "studio: placed {entity_id} asset={asset} at ({}, {})",
            pos.x, pos.y
        );
        Ok(())
    }
    /// Move the selection one step toward the front (`forward`,
    /// UI-S06 "Subir") or back ("Bajar") in draw order. Draw
    /// order IS the document entity order in this projection
    /// (the loader derives each sprite's Z from its index), so
    /// the swap is applied to projection + envelope together
    /// and the live Z values are recomputed with the same
    /// formula; coordinates and identities never change. The
    /// kernel has no reorder command, so this swap is not a
    /// history entry (declared): it persists through save and
    /// survives undo/redo of field edits, which sync by id.
    fn move_draw_order(&mut self, world: &mut World, forward: bool) -> Result<(), String> {
        let entity_id = self.selected_id().ok_or("Select an entity")?;
        let index = self
            .doc
            .entities
            .iter()
            .position(|e| e.id.as_str() == entity_id)
            .ok_or("Entity unavailable")?;
        let count = self.doc.entities.len();
        if forward && index == 0 {
            return Err("Already frontmost".into());
        }
        if !forward && index + 1 >= count {
            return Err("Already backmost".into());
        }
        let other = if forward { index - 1 } else { index + 1 };
        let other_id = self.doc.entities[other].id.as_str().to_owned();
        self.doc.entities.swap(index, other);
        let env_index = self.json["entities"]
            .as_array()
            .and_then(|es| es.iter().position(|e| e["id"] == entity_id))
            .ok_or("Entity unavailable")?;
        let env_other = self.json["entities"]
            .as_array()
            .and_then(|es| es.iter().position(|e| e["id"] == other_id))
            .ok_or("Entity unavailable")?;
        if let Some(entities) = self.json["entities"].as_array_mut() {
            entities.swap(env_index, env_other);
        }
        // Selection follows the id, whatever index it lands on.
        let _ = self.select_by_id(&entity_id);
        self.recompute_live_z(world);
        self.refresh_dirty();
        self.status = "Draw order updated   Ctrl+S to save".into();
        self.autosave_draft();
        println!("studio: draw order {entity_id} -> index {}", self.selected);
        Ok(())
    }
    /// Recompute live sprite Z from document order with the
    /// projection's own formula (`-(index)/count`, frontmost
    /// first), touching only entities carrying a Sprite2D —
    /// exactly the set the loader stamps.
    fn recompute_live_z(&self, world: &mut World) {
        let count = self.doc.entities.len().max(1) as f32;
        let order: std::collections::HashMap<String, usize> = self
            .doc
            .entities
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e.components
                    .iter()
                    .any(|c| c.type_id.as_str() == "editor.Sprite2D")
            })
            .map(|(i, e)| (e.id.as_str().to_owned(), i))
            .collect();
        let mut query = world.query::<(&SceneStableId, &mut Transform)>();
        for (id, mut transform) in query.iter_mut(world) {
            if let Some(index) = order.get(&id.0) {
                transform.translation.z = -(*index as f32) / count;
            }
        }
    }
    /// Mutable editorial view state, inserting the default in
    /// worlds that never registered the plugin resource (direct
    /// dispatch tests).
    fn view_mut<'a>(world: &'a mut World) -> Mut<'a, super::room_camera::EditorViewState> {
        if world
            .get_resource::<super::room_camera::EditorViewState>()
            .is_none()
        {
            world.insert_resource(super::room_camera::EditorViewState::default());
        }
        world.resource_mut::<super::room_camera::EditorViewState>()
    }
    fn save(&mut self, path: &Path) -> Result<(), String> {
        if self.gesture.is_some() {
            return Err(
                "Finish the current gesture before saving (Enter confirms, Esc cancels)".into(),
            );
        }
        self.refresh_dirty();
        if !self.dirty {
            return Ok(());
        }
        // Keep write_checked's guards (writable regular file,
        // baseline-checked atomic rename); the revision identity it
        // protects is now the shared content revision, named in the
        // conflict error so a stale writer is identifiable (AC3).
        let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.permissions().readonly() {
            return Err("Not a writable scene file".into());
        }
        let mut bytes = serde_json::to_vec_pretty(&self.json).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        write_checked(path, &self.baseline, &bytes)?;
        self.baseline = bytes;
        self.revision = content_revision(&self.baseline);
        self.dirty = false;
        // The saved scene now holds the work: the interruption
        // draft is obsolete (TASK-817 recovery lifecycle).
        self.pending_draft = None;
        self.status = match self.clear_owned_draft() {
            Ok(()) => "Saved".into(),
            Err(e) => format!("Saved, draft not cleared: {e}"),
        };
        println!("studio: saved {} rev={}", path.display(), self.revision);
        Ok(())
    }
    /// Open a new project/scene, or arm the save/discard/cancel
    /// choice when the active scene has unsaved work (TASK-817
    /// AC2). Clean state opens immediately; dirty state changes
    /// nothing yet — the active document, its revision and the
    /// selection stay exactly as they were until resolution.
    fn request_open(&mut self, world: &mut World, target: PendingOpen) -> Result<(), String> {
        // Resolve/validate the target syntax now so a missing
        // or invalid project fails before any choice is armed
        // and before the active document is touched (AC3).
        let target = match &target {
            PendingOpen::Scene(p) => {
                if !p.exists() {
                    return Err(format!(
                        "{} not found — locate it or go back (nothing was opened)",
                        p.display()
                    ));
                }
                // A project-shaped target that does not resolve
                // gets the locate-or-go-back offer (AC3); a
                // bare scene path keeps its load diagnostic.
                let scene = resolve_scene_target(p).map_err(|e| {
                    if p.is_dir() || p.ends_with("project.json") {
                        format!("{e} — locate it or go back (nothing was opened)")
                    } else {
                        e
                    }
                })?;
                PendingOpen::Scene(scene)
            }
            PendingOpen::Create(dir) => {
                if dir.join("project.json").exists() {
                    return Err(format!("{} already contains a project", dir.display()));
                }
                target
            }
            PendingOpen::Clone { src, dst } => {
                if !src.join("project.json").is_file() {
                    return Err(format!(
                        "Recent project {} not found — locate it or go back (nothing was opened)",
                        src.display()
                    ));
                }
                if dst.exists()
                    && fs::read_dir(dst)
                        .map(|mut d| d.next().is_some())
                        .unwrap_or(true)
                {
                    return Err(format!(
                        "Clone destination {} already exists and is not empty",
                        dst.display()
                    ));
                }
                target
            }
        };
        if self.dirty {
            self.pending_switch = Some(target);
            self.status = "Unsaved changes: F2 save & open · F3 discard & open · F4 cancel".into();
            println!("studio: open deferred — unsaved changes pending choice");
            return Ok(());
        }
        self.execute_open(world, target)
    }

    /// Carry out a resolved project change: create/clone when
    /// asked, then switch to the target's entry scene.
    fn execute_open(&mut self, world: &mut World, target: PendingOpen) -> Result<(), String> {
        let scene = match target {
            PendingOpen::Scene(p) => p,
            PendingOpen::Create(dir) => {
                let name = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "New room".into());
                create_project(&dir, &name)?;
                entry(&dir)?
            }
            PendingOpen::Clone { src, dst } => {
                clone_project(&src, &dst)?;
                entry(&dst)?
            }
        };
        self.do_switch(world, &scene)
    }

    /// Resolve the armed project change (TASK-817 AC2):
    /// save first, discard the working copy (and its draft),
    /// or cancel without touching the active document, its
    /// revision or the editing focus.
    fn resolve_switch(&mut self, world: &mut World, mode: SwitchMode) -> Result<(), String> {
        let target = self
            .pending_switch
            .take()
            .ok_or("No project change pending")?;
        match mode {
            SwitchMode::Save => {
                let path = world.resource::<PlayerIdentity>().scene_path.clone();
                self.save(&path)?;
                self.execute_open(world, target)
            }
            SwitchMode::Discard => {
                self.clear_owned_draft()?;
                self.execute_open(world, target)
            }
            SwitchMode::Cancel => {
                self.status = "Open cancelled — still editing".into();
                println!(
                    "studio: open cancelled, still editing {}",
                    self.scene_path.display()
                );
                Ok(())
            }
        }
    }

    /// Capture the authoring baselines for the next Play
    /// session (TASK-819 AC1/AC2): one entry per entity
    /// carrying a transform and/or a player controller, read
    /// from the working-copy envelope — the same values the
    /// level is about to be spawned from. Starting Play
    /// discards any unchosen deltas from the previous Stop.
    fn capture_play_baseline(&mut self) {
        let mut baseline = Vec::new();
        if let Some(entities) = self.json["entities"].as_array() {
            for entity in entities {
                let Some(entity_id) = entity["id"].as_str().map(str::to_owned) else {
                    continue;
                };
                let translation = translation_of(entity);
                let player = entity["components"]
                    .as_array()
                    .and_then(|cs| cs.iter().find(|c| c["type_id"] == "game.PlayerController"))
                    .and_then(|c| c.get("values"));
                let speed = player
                    .and_then(|v| v.get("speed"))
                    .and_then(Value::as_f64)
                    .map(|v| v as f32);
                let jump_force = player
                    .and_then(|v| v.get("jump_force"))
                    .and_then(Value::as_f64)
                    .map(|v| v as f32);
                if translation.is_some() || speed.is_some() || jump_force.is_some() {
                    baseline.push(PlayBaseline {
                        entity_id,
                        translation,
                        speed,
                        jump_force,
                    });
                }
            }
        }
        self.play_baseline = baseline;
        self.pending_deltas.clear();
    }

    /// Harvest the runtime deltas at Stop (TASK-819 AC2):
    /// live transform/controller values against the
    /// Play-enter baselines, one `RuntimeDelta` per changed
    /// field, capped at the runtime-delta buffer cap.
    /// Entities despawned during play (collected pickups)
    /// have no live value and emit nothing; entities spawned
    /// mid-play (bursts) were never baselined and emit
    /// nothing. Eligibility is the project's
    /// `ApplyBackPolicy` at harvest time; the apply path
    /// re-checks it, so a policy narrowed after Stop still
    /// refuses. Pure read of the live world: Stop itself
    /// writes no file, history or draft.
    fn compute_stop_deltas(&self, world: &mut World) -> Vec<RuntimeDelta> {
        let mut live: std::collections::HashMap<String, (Vec2, Option<f32>, Option<f32>)> =
            std::collections::HashMap::new();
        {
            let mut query =
                world.query::<(&SceneStableId, &Transform, Option<&PlayerController>)>();
            for (id, transform, player) in query.iter(world) {
                live.insert(
                    id.0.clone(),
                    (
                        transform.translation.truncate(),
                        player.map(|p| p.speed),
                        player.map(|p| p.jump_force),
                    ),
                );
            }
        }
        let now = now_ms();
        let mut deltas = Vec::new();
        let mut push = |entity_id: &str,
                        component_type_id: &str,
                        field_path: &str,
                        baseline: Value,
                        runtime: Value| {
            deltas.push(RuntimeDelta {
                instance_id: entity_id.to_owned(),
                target_local_id: String::new(),
                component_type_id: ComponentTypeId::new(component_type_id),
                field_path: field_path.to_owned(),
                baseline_value: baseline,
                runtime_value: runtime,
                captured_at_ms: now,
                apply_back_eligible: apply_back_policy_for(&self.root, component_type_id)
                    != ApplyBackPolicy::Never,
            });
        };
        for base in &self.play_baseline {
            let Some(&(live_pos, live_speed, live_jump)) = live.get(&base.entity_id) else {
                continue;
            };
            if let Some(base_pos) = base.translation {
                if live_pos.x != base_pos.x {
                    push(
                        &base.entity_id,
                        "editor.Transform2D",
                        "translation.x",
                        serde_json::json!(base_pos.x),
                        serde_json::json!(live_pos.x),
                    );
                }
                if live_pos.y != base_pos.y {
                    push(
                        &base.entity_id,
                        "editor.Transform2D",
                        "translation.y",
                        serde_json::json!(base_pos.y),
                        serde_json::json!(live_pos.y),
                    );
                }
            }
            if let (Some(base_speed), Some(runtime_speed)) = (base.speed, live_speed)
                && runtime_speed != base_speed
            {
                push(
                    &base.entity_id,
                    "game.PlayerController",
                    "speed",
                    serde_json::json!(base_speed),
                    serde_json::json!(runtime_speed),
                );
            }
            if let (Some(base_jump), Some(runtime_jump)) = (base.jump_force, live_jump)
                && runtime_jump != base_jump
            {
                push(
                    &base.entity_id,
                    "game.PlayerController",
                    "jump_force",
                    serde_json::json!(base_jump),
                    serde_json::json!(runtime_jump),
                );
            }
        }
        deltas.truncate(RUNTIME_DELTA_BUFFER_CAP);
        deltas
    }

    /// Whether any pending delta was eligible at harvest
    /// (TASK-819). This only drives button dimming (read
    /// every frame, so no per-frame schema-file IO); the
    /// apply path itself re-checks the policy live and
    /// refuses if it narrowed after Stop.
    fn has_eligible_pending_delta(&self) -> bool {
        self.pending_deltas.iter().any(|d| d.apply_back_eligible)
    }

    /// Mirror every typed component field (except the
    /// already-synced `translation`) into the envelope, so
    /// generic apply-back fields stay consistent across
    /// apply, undo and redo. Envelope-only keys survive:
    /// only keys the typed projection carries are copied.
    fn sync_component_fields_from_doc(&mut self) {
        let Some(entities) = self.json["entities"].as_array_mut() else {
            return;
        };
        for entity in entities.iter_mut() {
            let Some(entity_id) = entity["id"].as_str().map(str::to_owned) else {
                continue;
            };
            let Some(doc_entity) = self
                .doc
                .entities
                .iter()
                .find(|e| e.id.as_str() == entity_id)
            else {
                continue;
            };
            let Some(components) = entity["components"].as_array_mut() else {
                continue;
            };
            for doc_component in &doc_entity.components {
                let Some(values) = components
                    .iter_mut()
                    .find(|c| c["type_id"] == doc_component.type_id.as_str())
                    .and_then(|c| c.get_mut("values"))
                    .and_then(Value::as_object_mut)
                else {
                    continue;
                };
                if let Some(doc_values) = doc_component.values.as_object() {
                    for (key, value) in doc_values {
                        if key != "translation" {
                            values.insert(key.clone(), value.clone());
                        }
                    }
                }
            }
        }
    }

    /// Apply the first policy-eligible pending delta as one
    /// undoable authoring ChangeSet (TASK-819 title: Stop
    /// keeps only the chosen adjustment). A translation
    /// delta applies both axes of that entity as one move;
    /// any other field applies alone. Ineligible (`Never`)
    /// deltas are diagnostic only: with none eligible this
    /// refuses and changes nothing — document, files and
    /// history stay exactly as Stop left them.
    fn apply_chosen_delta(&mut self, world: &mut World) -> Result<(), String> {
        if self.pending_deltas.is_empty() {
            return Err("No runtime adjustments pending".into());
        }
        let chosen = self
            .pending_deltas
            .iter()
            .find(|d| {
                apply_back_policy_for(&self.root, d.component_type_id.as_str())
                    != ApplyBackPolicy::Never
            })
            .cloned()
            .ok_or_else(|| {
                "Runtime adjustments are not eligible to keep \
                 (apply-back policy Never); Stop discarded them"
                    .to_string()
            })?;
        let entity_id = chosen.instance_id.clone();
        let type_id = chosen.component_type_id.as_str().to_owned();
        if type_id == "editor.Transform2D" {
            let runtime_pos = |axis: &str, fallback: f32| {
                self.pending_deltas
                    .iter()
                    .find(|d| {
                        d.instance_id == entity_id
                            && d.component_type_id.as_str() == "editor.Transform2D"
                            && d.field_path == format!("translation.{axis}")
                    })
                    .and_then(|d| d.runtime_value.as_f64())
                    .map(|v| v as f32)
                    .unwrap_or(fallback)
            };
            let from = self
                .doc_position(&entity_id)
                .or_else(|| self.position_of(&entity_id))
                .ok_or("Entity unavailable")?;
            let to = Vec2::new(runtime_pos("x", from.x), runtime_pos("y", from.y));
            self.apply_authoring_fields(
                world,
                &entity_id,
                "editor.Transform2D",
                &[
                    ("translation.x".to_owned(), serde_json::json!(to.x)),
                    ("translation.y".to_owned(), serde_json::json!(to.y)),
                ],
                // The choice is the user's (F7/button), so
                // the kept tweak enters history as a Human
                // edit — the RuntimeApplyBack adapter pair is
                // refused by the direct service apply path.
                ChangeOrigin::Human,
                Principal::User,
                format!(
                    "Keep runtime position of {entity_id} at ({}, {})",
                    to.x, to.y
                ),
            )?;
            self.pending_deltas.retain(|d| {
                !(d.instance_id == entity_id
                    && d.component_type_id.as_str() == "editor.Transform2D")
            });
            self.status =
                format!("Kept runtime position of {entity_id} — Ctrl+S saves, Ctrl+Z undoes");
            self.autosave_draft();
            println!(
                "studio: kept runtime position {entity_id} = ({}, {})",
                to.x, to.y
            );
            return Ok(());
        }
        let applied_ops = self.apply_authoring_fields(
            world,
            &entity_id,
            &type_id,
            &[(chosen.field_path.clone(), chosen.runtime_value.clone())],
            ChangeOrigin::Human,
            Principal::User,
            format!(
                "Keep runtime {} {} = {}",
                type_id, chosen.field_path, chosen.runtime_value
            ),
        )?;
        debug_assert_eq!(applied_ops, 1);
        self.sync_component_fields_from_doc();
        self.refresh_dirty();
        self.pending_deltas.retain(|d| {
            !(d.instance_id == entity_id
                && d.component_type_id.as_str() == type_id
                && d.field_path == chosen.field_path)
        });
        self.status = format!(
            "Kept runtime {} {} — Ctrl+S saves, Ctrl+Z undoes",
            type_id, chosen.field_path
        );
        self.autosave_draft();
        println!(
            "studio: kept runtime {} {} {} = {}",
            entity_id, type_id, chosen.field_path, chosen.runtime_value
        );
        Ok(())
    }

    /// Discard every pending runtime delta without applying
    /// any of them (TASK-819): the authoring document was
    /// never touched by the harvested deltas, so dropping
    /// the list is the whole discard.
    fn discard_deltas(&mut self) {
        let dropped = self.pending_deltas.len();
        self.pending_deltas.clear();
        self.status = "Runtime adjustments discarded — authoring unchanged".into();
        println!("studio: discarded {dropped} runtime adjustment(s)");
    }

    /// Reload the current scene (F6): a conscious reload, so
    /// unsaved work is still refused outright here — the
    /// save/discard/cancel choice belongs to project changes.
    fn reload(&mut self, world: &mut World, path: &Path) -> Result<(), String> {
        if self.dirty {
            return Err("Save your changes before reloading".into());
        }
        self.do_switch(world, path)
    }

    fn do_switch(&mut self, world: &mut World, path: &Path) -> Result<(), String> {
        let path = path.to_owned();
        let (doc, id, name, declared) = load_scene_document(&path)?;
        let mut identity = resolve_identity(&path, None, &name, &id);
        let opened_project = identity.project_dir.clone();
        let version = declared_project_rules_version(&identity.project_dir)?;
        if declared.is_some() && version.is_some() && declared != version {
            return Err("Inconsistent simulation rules".into());
        }
        identity.simulation_rules_version = declared
            .or(version)
            .unwrap_or(SimulationRulesVersion::Historical10Hz);
        identity.profile = profile_label_for_doc(&doc).into();
        let mut next = Self::read(&path)?;
        let store = editor_application::adapters::filesystem::FilesystemProjectStore::new(
            &identity.project_dir,
        )
        .map_err(|e| e.to_string())?;
        let issues = prepare_logic_graphs(&identity.project_dir, &doc);
        if !issues.is_empty() {
            return Err(issues.join(", "));
        }
        editor_model::ports::register_project_store(Arc::new(store));
        world.insert_resource(editor_bevy::preview_runtime::SpriteDiagnostics::default());
        world.insert_resource(editor_bevy::preview_runtime::SpriteImageCache::default());
        let tick = identity.simulation_rules_version.tick_dt();
        world.insert_resource(Time::<Fixed>::from_duration(tick));
        gameplay_runtime::set_world_step_tick_dt(world, tick);
        world.insert_resource(identity);
        campaign::replace_level(world, &doc);

        // Reloading the same scene keeps the shared service (and its
        // history cursor) alive; switching scenes/projects starts a
        // fresh one, as the old private stack was dropped on switch.
        let same_scene = next.root == self.root && next.logical_path == self.logical_path;
        if same_scene {
            next.service = self.service.clone();
        }
        // TASK-819: the session counter belongs to the Studio
        // session; unchosen Stop deltas (and their baselines)
        // belong to this scene's last Play, so only a same-scene
        // reload carries them — switching scene discards them.
        next.play_sessions = self.play_sessions;
        if same_scene {
            next.pending_deltas = self.pending_deltas.clone();
            next.play_baseline = self.play_baseline.clone();
        }
        // The recents bookkeeping belongs to the session, not
        // to one scene: carry it (and its file) across the
        // switch, then remember the project just opened.
        next.recents_path = self.recents_path.clone();
        next.recents = self.recents.clone();
        // TASK-818 (AC3): stash this document's editorial view
        // (selection by id + manual zoom/pan/grid) and restore
        // the target document's snapshot when one exists, so
        // leaving and returning finds the same context (REF-XD1).
        let outgoing = DocView {
            selected_id: self.selected_id(),
            pan: world
                .get_resource::<super::room_camera::EditorViewState>()
                .map(|v| v.pan)
                .unwrap_or_default(),
            zoom: world
                .get_resource::<super::room_camera::EditorViewState>()
                .map(|v| v.zoom)
                .unwrap_or(1.0),
            manual: world
                .get_resource::<super::room_camera::EditorViewState>()
                .is_some_and(|v| v.manual),
            grid: world
                .get_resource::<super::room_camera::EditorViewState>()
                .is_some_and(|v| v.grid),
        };
        let mut stash = self.view_stash.clone();
        stash.insert(self.scene_path.clone(), outgoing);
        next.view_stash = stash;
        *self = next;
        if let Some(saved) = self.view_stash.get(&self.scene_path).cloned() {
            if let Some(id) = &saved.selected_id {
                let _ = self.select_by_id(id);
            }
            world.insert_resource(super::room_camera::EditorViewState {
                pan: saved.pan,
                zoom: saved.zoom,
                manual: saved.manual,
                grid: saved.grid,
            });
        } else {
            // First visit to this document: the auto-fit
            // framing, never another document's manual view.
            world.insert_resource(super::room_camera::EditorViewState::default());
        }
        self.record_recent(&opened_project);
        println!("studio: opened {}", path.display());
        Ok(())
    }
    fn dispatch(&mut self, world: &mut World, a: Action) -> Result<(), String> {
        let playing = world.resource::<PlayMode>() == &PlayMode::Playing;
        let identity = world.resource::<PlayerIdentity>().clone();
        let path = &identity.scene_path;
        if !matches!(a, Action::Quit) {
            self.confirm_close = false;
        }
        if self.build.is_some() {
            return Err("Building game...".into());
        }
        if self.gesture.is_some()
            && !matches!(
                a,
                Action::DragTo(_) | Action::ConfirmGesture | Action::CancelGesture | Action::Quit
            )
        {
            return Err("Finish the current gesture first (Enter confirms, Esc cancels)".into());
        }
        // TASK-818 (AC4/UI-C06): while typing a numeric value,
        // canvas shortcuts never reach their actions — only
        // committing, advancing (Tab) or cancelling the edit
        // (or starting another edit) may proceed.
        if self.field_edit.is_some()
            && !matches!(
                a,
                Action::CommitFieldEdit
                    | Action::AdvanceFieldEdit
                    | Action::BeginFieldEdit(_)
                    | Action::Quit
            )
        {
            return Err("Finish the field edit first (Enter commits, Esc cancels)".into());
        }
        // TASK-817: contextual help (UI-C05) makes canvas
        // shortcuts inert — only closing help (or switching
        // the Play/Stop transport via its own key path, which
        // the input layer also gates) may proceed.
        if self.help && !matches!(a, Action::ToggleHelp | Action::Quit) {
            return Err("Close help first (F1 or Esc)".into());
        }
        // TASK-817: an armed project change admits only its
        // resolution (or Quit, which cancels it first).
        if self.pending_switch.is_some()
            && !matches!(
                a,
                Action::SwitchSave | Action::SwitchDiscard | Action::SwitchCancel | Action::Quit
            )
        {
            return Err("Unsaved changes: F2 save & open · F3 discard & open · F4 cancel".into());
        }
        match a {
            Action::Quit => {
                // TASK-818: Escape during a typed edit cancels
                // the edit only (buffer discarded, nothing was
                // applied, focus returns to the canvas).
                if self.field_edit.is_some() {
                    self.cancel_field_edit();
                    return Err("Field edit cancelled".into());
                }
                // Escape/close during a gesture cancels the gesture
                // only (UI-C15): the view returns to the gesture
                // start, no revision advances, no history is created,
                // and Studio stays open.
                if self.gesture.is_some() {
                    self.dispatch(world, Action::CancelGesture)?;
                    return Err("Gesture cancelled".into());
                }
                // TASK-817: Escape first cancels an armed
                // project change (AC4 focus restore: document,
                // revision and selection are untouched), then
                // closes help, then arms the unsaved-exit ask.
                if self.pending_switch.is_some() {
                    self.pending_switch = None;
                    self.status = "Open cancelled — still editing".into();
                    return Err("Open cancelled".into());
                }
                if self.help {
                    self.help = false;
                    self.status = "Editing".into();
                    return Err("Help closed".into());
                }
                if self.dirty && !self.confirm_close {
                    if playing {
                        self.dispatch(world, Action::Toggle)?;
                    }
                    self.confirm_close = true;
                    return Err("Unsaved: Ctrl+S or Esc again to discard".into());
                }
                // Exit (clean, or discard confirmed above):
                // retire this session's own draft so discarded
                // edits never resurrect as an interruption
                // draft. A foreign pending draft (owned is
                // None) is preserved; a checked-remove failure
                // (draft changed externally) keeps the editor
                // open instead of claiming the discard happened.
                if let Err(e) = self.clear_owned_draft() {
                    self.status = format!("Draft not cleared: {e}");
                    return Err("Draft not cleared".into());
                }
                world.write_message(AppExit::Success);
            }
            Action::Toggle => {
                let (doc, _, _, _) = parse_scene_document(self.json.clone(), path)?;
                if playing {
                    // Stop (TASK-819 AC2): harvest the runtime
                    // deltas BEFORE the level rebuild destroys
                    // the live world, then discard the whole
                    // simulation — position, score and pickups
                    // come back from the authoring working
                    // copy, and no file, history entry or
                    // draft is written by stopping. Selection,
                    // dirty/draft state and the editor camera
                    // framing are Studio/world state the
                    // rebuild does not touch.
                    let deltas = self.compute_stop_deltas(world);
                    let eligible = deltas.iter().filter(|d| d.apply_back_eligible).count();
                    self.pending_deltas = deltas;
                    self.play_baseline.clear();
                    campaign::replace_level(world, &doc);
                    world.insert_resource(PlayMode::Edit);
                    world.resource_mut::<Time<Virtual>>().pause();
                    self.status = if self.pending_deltas.is_empty() {
                        "Stopped — simulation discarded".into()
                    } else {
                        format!(
                            "Stopped: {} runtime tweak(s), {eligible} eligible — \
                             F7 keep eligible, Shift+F7 discard",
                            self.pending_deltas.len()
                        )
                    };
                    println!(
                        "studio: stop deltas={} eligible={} tick={} player={:?}",
                        self.pending_deltas.len(),
                        eligible,
                        world.resource::<MatchState>().tick,
                        player_position_in_world(world)
                    );
                } else {
                    // Play (TASK-819 AC1): capture baselines
                    // from the working copy, then rebuild the
                    // level fresh — exactly one new session.
                    self.capture_play_baseline();
                    self.play_sessions += 1;
                    campaign::replace_level(world, &doc);
                    world.insert_resource(PlayMode::Playing);
                    world.resource_mut::<Time<Virtual>>().unpause();
                    println!(
                        "studio: Play session={} scene={} tick={} player={:?}",
                        self.play_sessions,
                        identity.scene_id,
                        world.resource::<MatchState>().tick,
                        player_position_in_world(world)
                    );
                }
                world.insert_resource(PlayerWindowState {
                    paused: playing,
                    ..default()
                });
            }
            _ if playing => return Err("F5 to stop before editing".into()),
            Action::Save => self.save(path)?,
            Action::Reload => self.reload(world, path)?,
            Action::Open(path) => self.request_open(world, PendingOpen::Scene(path))?,
            Action::OpenMostRecent => {
                // Newest recent that still resolves; if none
                // does, the first failure explains (locate it
                // or go back) and the active document is
                // untouched (AC3 negative control).
                let mut failure = None;
                let mut opened = false;
                for dir in self.recents.clone() {
                    match check_recent(&dir) {
                        Ok(scene) => {
                            self.request_open(world, PendingOpen::Scene(scene))?;
                            opened = true;
                            break;
                        }
                        Err(e) => failure = failure.or(Some(e)),
                    }
                }
                if !opened {
                    return Err(failure
                        .unwrap_or_else(|| "No recent projects — open a project first".into()));
                }
            }
            Action::NewProject(dir) => self.request_open(world, PendingOpen::Create(dir))?,
            Action::CloneProject(src, dst) => {
                self.request_open(world, PendingOpen::Clone { src, dst })?
            }
            Action::SwitchSave => self.resolve_switch(world, SwitchMode::Save)?,
            Action::SwitchDiscard => self.resolve_switch(world, SwitchMode::Discard)?,
            Action::SwitchCancel => self.resolve_switch(world, SwitchMode::Cancel)?,
            Action::RecoverDraft => self.recover_draft(world)?,
            Action::DiscardDraft => self.discard_draft()?,
            Action::ToggleHelp => {
                self.help = !self.help;
                self.status = if self.help {
                    "Help: F1 close · F5 Play/Stop · Ctrl+S save · F2/F3/F4 project \
                     switch · Tab select · arrows move · Esc close"
                        .into()
                } else {
                    "Editing".into()
                };
            }
            Action::ApplyChosenDelta => self.apply_chosen_delta(world)?,
            Action::DiscardDeltas => self.discard_deltas(),
            Action::Scene(step) => {
                let (list, _) = project_scenes(&identity.project_dir)?;
                let idx = list
                    .iter()
                    .position(|p| p.file_name() == path.file_name())
                    .ok_or("Scene outside project")?;
                let next = (idx as i32 + step).rem_euclid(list.len() as i32) as usize;
                let target = list[next].clone();
                self.request_open(world, PendingOpen::Scene(target))?;
            }
            Action::Next => {
                self.selected = (self.selected + 1)
                    % self.json["entities"]
                        .as_array()
                        .map_or(1, |a| a.len().max(1));
            }
            Action::Move(delta) => {
                let id = self
                    .selected_entity()
                    .and_then(|e| e["id"].as_str())
                    .ok_or("Select an entity")?
                    .to_owned();
                let original = self.position().ok_or("No transform")?;
                self.confirm_move(world, &id, original, original + delta)?;
            }
            // TASK-818 place/adjust arms (E1-02). While Playing
            // the `_ if playing` arm above rejects them before
            // they can reach these handlers.
            Action::Select(id) => self.select_by_id(&id)?,
            Action::ToggleVisibility => {
                let id = self.selected_id().ok_or("Select an entity")?;
                self.toggle_visibility(world, &id)?;
            }
            Action::ToggleVisibilityFor(id) => {
                self.select_by_id(&id)?;
                self.toggle_visibility(world, &id)?;
            }
            Action::RaiseDraw => self.move_draw_order(world, true)?,
            Action::LowerDraw => self.move_draw_order(world, false)?,
            Action::PlaceFile(place_path, pos) => self.place_file(world, &place_path, pos)?,
            Action::AddCollisionSelected => self.add_collision_selected(world)?,
            Action::SetAxis {
                entity_id,
                axis,
                value,
            } => self.set_axis(world, &entity_id, axis, value)?,
            Action::BeginFieldEdit(axis) => self.begin_field_edit(axis)?,
            Action::CommitFieldEdit => self.commit_field_edit(world)?,
            Action::AdvanceFieldEdit => self.advance_field_edit(world)?,
            Action::ZoomIn => Self::view_mut(world).zoom_by(1.25),
            Action::ZoomOut => Self::view_mut(world).zoom_by(1.0 / 1.25),
            Action::FitView => Self::view_mut(world).fit_again(),
            Action::ToggleGrid => {
                let mut view = Self::view_mut(world);
                view.grid = !view.grid;
            }
            Action::PanBy(delta) => Self::view_mut(world).pan_by(delta),
            Action::BeginGesture(id) => self.begin_gesture(&id)?,
            Action::DragTo(pos) => self.drag_to(world, pos)?,
            Action::ConfirmGesture => self.confirm_gesture(world)?,
            Action::CancelGesture => self.cancel_gesture(world)?,
            Action::Undo => {
                self.service
                    .change_sets()
                    .undo_change_set(&mut self.doc, &editor_bevy::operation_log::ProcessorApply)
                    .map_err(|e| format!("{}: {e}", e.code().as_str()))?;
                self.sync_after_history_change(world);
            }
            Action::Redo => {
                self.service
                    .change_sets()
                    .redo_change_set(&mut self.doc, &editor_bevy::operation_log::ProcessorApply)
                    .map_err(|e| format!("{}: {e}", e.code().as_str()))?;
                self.sync_after_history_change(world);
            }
            Action::Build => {
                if self.dirty {
                    return Err("Save before building".into());
                }
                if fs::read(path).map_err(|e| e.to_string())? != self.baseline {
                    return Err("Scene changed on disk. Reload first".into());
                }
                self.status = "Building game...".into();
                self.build = Some(std::thread::spawn(move || {
                    export::export(&identity.project_dir, &identity.scene_path)
                }));
            }
        }
        Ok(())
    }
}

fn apply(world: &mut World) {
    world.resource_scope(|world, mut s: Mut<Studio>| {
        if s.build.as_ref().is_some_and(|b| b.is_finished())
            && let Some(b) = s.build.take()
        {
            s.status = match b.join() {
                Ok(Ok(path)) => format!("Built {path}"),
                Ok(Err(err)) => format!("Build error: {err}"),
                Err(_) => "Build failed".into(),
            };
            println!("studio: {}", s.status);
        }
        if let Some(a) = s.next.take()
            && let Err(e) = s.dispatch(world, a)
        {
            eprintln!("studio: {e}");
            s.status = e;
        }
    });
}

fn write_checked(path: &Path, baseline: &[u8], bytes: &[u8]) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.permissions().readonly() {
        return Err("Not a writable scene file".into());
    }
    let tmp = path.with_extension(format!("{}.studio-tmp", std::process::id()));
    let mut out = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let result = (|| -> Result<(), String> {
        out.set_permissions(meta.permissions())
            .map_err(|e| e.to_string())?;
        out.write_all(bytes)
            .and_then(|_| out.sync_all())
            .map_err(|e| e.to_string())?;
        let current = fs::read(path).map_err(|e| e.to_string())?;
        if current != baseline {
            return Err(format!(
                "revision_conflict: expected revision {} but the scene is at {} \
                 (scene changed externally; save cancelled, reload to review)",
                content_revision(baseline),
                content_revision(&current)
            ));
        }
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "studio-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn editor_accepts_project_or_scene_and_rejects_mixed_modes() {
        let parse = |a: &str| {
            cli::parse_cli_args(&a.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        };
        assert!(parse("--editor --project folder").unwrap().unwrap().editor);
        assert!(parse("--editor --scene one.json").unwrap().unwrap().editor);
        assert!(parse("--editor --headless --scene a --inputs J").is_err());
        assert!(parse("--editor --campaign campana.json").is_err());
        assert!(parse("--editor").is_err());
    }
    #[test]
    fn entry_uses_active_scene_and_rejects_traversal() {
        let dir = scratch("entry");
        let p = dir.join("project.json");
        fs::write(&p, r#"{"scenes":["a","b"],"active_scene":"b"}"#).unwrap();
        assert_eq!(entry(&dir).unwrap(), dir.join("scenes/b.scene.json"));
        fs::write(&p, r#"{"scenes":["../x"]}"#).unwrap();
        assert!(entry(&dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn checked_save_does_not_replace_a_concurrent_edit() {
        let dir = scratch("conflict");
        let p = dir.join("test.scene.json");
        fs::write(&p, b"first").unwrap();
        write_checked(&p, b"first", b"second").unwrap();
        assert!(write_checked(&p, b"first", b"third").is_err());
        assert_eq!(fs::read(&p).unwrap(), b"second");
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn edit_undo_and_save_preserve_unknown_fields_and_integer_values() {
        let dir = scratch("undo");
        let path = dir.join("test.scene.json");
        let original = json!({"name":"Room","version":"0.1","custom":[1,2],"entities":[{"name":"Object","id":"obj","components":[{"type_id":"editor.Transform2D","values":{"translation":{"x":2,"y":3,"custom":99}}}]}]});
        fs::write(&path, original.to_string()).unwrap();
        let mut state = Studio::read(&path).unwrap();
        let mut world = World::new();
        world.insert_resource(PlayMode::Edit);
        world.insert_resource(resolve_identity(&path, Some(&dir), "Room", "test"));
        let id = world
            .spawn((SceneStableId("obj".into()), Transform::from_xyz(2., 3., 1.)))
            .id();
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        assert!(state.dirty);
        assert_eq!(
            world.get::<Transform>(id).unwrap().translation,
            Vec3::new(3., 3., 1.)
        );
        assert!(state.dispatch(&mut world, Action::Reload).is_err());
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert!(!state.dirty);
        assert_eq!(state.json, original);
        state.dispatch(&mut world, Action::Move(Vec2::Y)).unwrap();
        state.dispatch(&mut world, Action::Save).unwrap();
        let persisted = Studio::read(&path).unwrap();
        assert_eq!(persisted.position(), Some(Vec2::new(2., 4.)));
        assert_eq!(persisted.json["custom"], original["custom"]);
        assert_eq!(translation(persisted.entity()).unwrap()["custom"], 99);
        fs::remove_dir_all(&dir).unwrap();
    }
    // ---- TASK-813: shared Studio/SDK history and revision ----

    fn write_scene(dir: &Path, name: &str, scene_id: &str, x: i64, y: i64) -> PathBuf {
        let scenes = dir.join("scenes");
        fs::create_dir_all(&scenes).unwrap();
        let doc = json!({
            "version": "0.1", "scene_id": scene_id, "name": name, "custom": [1, 2],
            "entities": [{
                "id": "floor", "name": "Floor",
                "components": [{
                    "type_id": "editor.Transform2D",
                    "values": {"translation": {"x": x, "y": y, "custom": 99}}
                }]
            }]
        });
        let path = scenes.join(format!("{scene_id}.scene.json"));
        fs::write(&path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
        path
    }

    fn project_fixture(label: &str) -> (PathBuf, PathBuf) {
        let dir = scratch(label);
        fs::write(
            dir.join("project.json"),
            r#"{"version":"0.1","name":"b03-fixture","scenes":["main"],"scene_assets":[],"active_scene":"main"}"#,
        )
        .unwrap();
        let scene = write_scene(&dir, "Room", "main", 2, 3);
        (dir, scene)
    }

    fn studio_world(dir: &Path, scene: &Path, id: &str, x: f32, y: f32) -> (World, Entity) {
        let mut world = World::new();
        world.insert_resource(PlayMode::Edit);
        world.insert_resource(resolve_identity(scene, Some(dir), "Room", "main"));
        let entity = world
            .spawn((SceneStableId(id.into()), Transform::from_xyz(x, y, 1.)))
            .id();
        (world, entity)
    }

    fn view_position(world: &World, entity: Entity) -> (f32, f32) {
        let t = world.get::<Transform>(entity).unwrap().translation;
        (t.x, t.y)
    }

    fn doc_floor(doc: &SceneDocument) -> (f64, f64) {
        let entity = doc
            .entities
            .iter()
            .find(|e| e.id.as_str() == "floor")
            .unwrap();
        let component = entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.Transform2D")
            .unwrap();
        let t = &component.values["translation"];
        (t["x"].as_f64().unwrap(), t["y"].as_f64().unwrap())
    }

    fn file_hashes(dir: &Path) -> Vec<String> {
        let mut found = Vec::new();
        fn walk(dir: &Path, out: &mut Vec<String>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.push(path.display().to_string());
                }
            }
        }
        walk(dir, &mut found);
        found.sort();
        found
    }

    /// AC1 + UI-C13/C14 + AC4 rehearsal: one drag is one transaction;
    /// the SDK reads the saved value, undoes/redoes on the shared
    /// service, and Studio reflects each state after reload.
    #[test]
    fn drag_is_one_shared_transaction_sdk_undo_redo_studio_reflects() {
        let (dir, scene) = project_fixture("b03-cross");
        let mut state = Studio::read(&scene).unwrap();
        let (mut world, floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        assert_eq!(state.logical_path, "scenes/main.scene.json");
        let rev0 = state.revision.clone();
        assert_eq!(rev0, content_revision(&fs::read(&scene).unwrap()));
        assert!(!state.can_undo() && !state.can_redo());

        // One drag (two preview samples) confirmed: a single group.
        state
            .dispatch(&mut world, Action::BeginGesture("floor".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(5., 3.)))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(5., 7.)))
            .unwrap();
        // Preview isolation: the typed projection (and thus revision
        // and history) has not moved yet.
        assert_eq!(state.doc_position("floor"), Some(Vec2::new(2., 3.)));
        assert_eq!(state.position(), Some(Vec2::new(5., 7.)));
        state.dispatch(&mut world, Action::ConfirmGesture).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(5., 7.)));
        assert_eq!(view_position(&world, floor), (5., 7.));
        let history = state.service.change_sets().history();
        assert_eq!(history.get_log_size(), 2, "one group of two field ops");
        assert!(state.can_undo() && !state.can_redo());

        state.dispatch(&mut world, Action::Save).unwrap();
        let rev1 = state.revision.clone();
        assert_ne!(rev1, rev0);
        assert_eq!(rev1, content_revision(&fs::read(&scene).unwrap()));

        // SDK surface (a second service instance = another process):
        // same revision identity, reads the new value.
        let sdk = SceneService::open_project(&dir).unwrap();
        let info = sdk.get("scenes/main.scene.json").unwrap();
        assert_eq!(info.revision, rev1);
        let (_, sdk_doc) = sdk.open("scenes/main.scene.json").unwrap();
        assert_eq!(doc_floor(&sdk_doc), (5., 7.));
        assert_eq!(document_revision(&sdk_doc), document_revision(&state.doc));

        // AC4 rehearsal: preview + reject against the current
        // revision changes no byte and records no history.
        let bytes_before = fs::read(&scene).unwrap();
        let rehearsal = PendingChangeSet {
            id: "studio-rehearsal".into(),
            origin: ChangeOrigin::Human,
            actor: Principal::User,
            rationale: "rehearsal that must not land".into(),
            ops: vec![
                serde_json::to_value(Command::SetComponentField {
                    entity_id: editor_model::ids::StableId::new("floor"),
                    type_id: ComponentTypeId::new("editor.Transform2D"),
                    field_path: "translation.x".into(),
                    value: json!(99),
                })
                .unwrap(),
            ],
            submitted_at_ms: 1,
            base_revision: Some(ObservedRevision::new(document_revision(&sdk_doc))),
            selection: None,
        };
        let preview = sdk
            .preview_change_set_at(
                "scenes/main.scene.json",
                &rehearsal,
                &editor_bevy::operation_log::ProcessorApply,
            )
            .unwrap();
        assert_eq!(
            preview.preview_revision,
            document_revision(&preview.preview)
        );
        assert_eq!(doc_floor(&preview.preview), (99., 7.));
        let (rejected_info, _) = sdk
            .reject_change_set_at("scenes/main.scene.json", &rehearsal)
            .unwrap();
        assert_eq!(rejected_info.revision, rev1);
        assert_eq!(fs::read(&scene).unwrap(), bytes_before);
        assert_eq!(sdk.change_set_history().get_log_size(), 0);

        // SDK undo on the shared service: Studio reflects on reload.
        let shared = state.service.clone();
        let (info2, mut sdk_doc2) = shared.open("scenes/main.scene.json").unwrap();
        let receipt = shared
            .change_sets()
            .undo_change_set(&mut sdk_doc2, &editor_bevy::operation_log::ProcessorApply)
            .unwrap();
        assert_eq!(receipt.op_count, 2, "the drag undoes as one unit");
        shared
            .save("scenes/main.scene.json", &sdk_doc2, Some(&info2.revision))
            .unwrap();
        state.dispatch(&mut world, Action::Reload).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(2., 3.)));
        assert_eq!(state.json["custom"], json!([1, 2]));
        assert_eq!(translation(state.entity()).unwrap()["custom"], 99);
        assert!(state.can_redo());

        // SDK redo, Studio reloads and shows the moved value again.
        let (info3, mut sdk_doc3) = shared.open("scenes/main.scene.json").unwrap();
        shared
            .change_sets()
            .redo_change_set(&mut sdk_doc3, &editor_bevy::operation_log::ProcessorApply)
            .unwrap();
        let saved3 = shared
            .save("scenes/main.scene.json", &sdk_doc3, Some(&info3.revision))
            .unwrap();
        assert_eq!(
            saved3.revision,
            content_revision(&fs::read(&scene).unwrap())
        );
        assert_eq!(doc_floor(&sdk_doc3), (5., 7.));
        state.dispatch(&mut world, Action::Reload).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(5., 7.)));
        assert_eq!(document_revision(&state.doc), document_revision(&sdk_doc3));

        // UI-C14: undo, then a fresh edit invalidates the redo branch.
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(2., 3.)));
        assert!(state.can_redo());
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(3., 3.)));
        assert!(!state.can_redo());
        assert!(state.dispatch(&mut world, Action::Redo).is_err());
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(2., 3.)));
        assert!(state.dispatch(&mut world, Action::Undo).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// AC2 + UI-C15: cancelling a gesture restores the view without
    /// advancing the revision, creating history, or changing bytes;
    /// confirming creates exactly one group.
    #[test]
    fn gesture_cancel_restores_without_revision_history_or_bytes() {
        let (dir, scene) = project_fixture("b03-cancel");
        let mut state = Studio::read(&scene).unwrap();
        let (mut world, floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        state.dispatch(&mut world, Action::Save).unwrap();
        let bytes_before = fs::read(&scene).unwrap();
        let revision_before = state.revision.clone();
        let history_before = state.service.change_sets().history().get_log_size();
        assert_eq!(history_before, 2);

        // Escape (Quit) during a drag cancels only the gesture.
        state
            .dispatch(&mut world, Action::BeginGesture("floor".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(9., 9.)))
            .unwrap();
        assert_eq!(state.position(), Some(Vec2::new(9., 9.)));
        assert_eq!(view_position(&world, floor), (9., 9.));
        assert!(state.dirty);
        assert!(state.dispatch(&mut world, Action::Save).is_err());
        assert!(state.dispatch(&mut world, Action::Move(Vec2::X)).is_err());
        let err = state.dispatch(&mut world, Action::Quit).unwrap_err();
        assert!(err.contains("Gesture cancelled"), "{err}");
        assert!(state.gesture.is_none());
        assert_eq!(state.position(), Some(Vec2::new(3., 3.)));
        assert_eq!(view_position(&world, floor), (3., 3.));
        assert!(!state.dirty);
        assert_eq!(state.revision, revision_before);
        assert_eq!(fs::read(&scene).unwrap(), bytes_before);
        assert_eq!(
            state.service.change_sets().history().get_log_size(),
            history_before
        );

        // Explicit cancel action: same guarantees.
        state
            .dispatch(&mut world, Action::BeginGesture("floor".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(8., 8.)))
            .unwrap();
        state.dispatch(&mut world, Action::CancelGesture).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(3., 3.)));
        assert!(!state.dirty);
        assert_eq!(fs::read(&scene).unwrap(), bytes_before);
        assert_eq!(
            state.service.change_sets().history().get_log_size(),
            history_before
        );

        // Confirm: exactly one new group, undone in one step.
        state
            .dispatch(&mut world, Action::BeginGesture("floor".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(4., 3.)))
            .unwrap();
        state.dispatch(&mut world, Action::ConfirmGesture).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(4., 3.)));
        assert_eq!(
            state.service.change_sets().history().get_log_size(),
            history_before + 2
        );
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(3., 3.)));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// AC3 negative control: a stale writer on either surface gets an
    /// identifiable revision conflict; the external file and every
    /// derived file stay untouched; conscious reload + repeat works.
    #[test]
    fn stale_writer_conflict_leaves_file_and_derived_untouched() {
        use editor_application::scene_service::SemanticError;
        let (dir, scene) = project_fixture("b03-conflict");
        let mut state = Studio::read(&scene).unwrap();
        let (mut world, _) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        state.dispatch(&mut world, Action::Save).unwrap();
        let rev1 = state.revision.clone();

        // External surface moves the scene first.
        let sdk = SceneService::open_project(&dir).unwrap();
        let (info, mut external) = sdk.open("scenes/main.scene.json").unwrap();
        assert_eq!(info.revision, rev1);
        let floor = external
            .entities
            .iter_mut()
            .find(|e| e.id.as_str() == "floor")
            .unwrap();
        floor.components[0]
            .values
            .pointer_mut("/translation/x")
            .unwrap()
            .clone_from(&json!(42));
        let rev2 = sdk
            .save("scenes/main.scene.json", &external, Some(&rev1))
            .unwrap()
            .revision;
        let external_bytes = fs::read(&scene).unwrap();
        let files_before = file_hashes(&dir);

        // Studio, still holding rev1-based state, edits and saves.
        state.dispatch(&mut world, Action::Move(Vec2::Y)).unwrap();
        let err = state.dispatch(&mut world, Action::Save).unwrap_err();
        assert!(err.contains("revision_conflict"), "{err}");
        assert!(err.contains(&rev1), "{err}");
        assert!(err.contains(&rev2), "{err}");
        assert_eq!(fs::read(&scene).unwrap(), external_bytes);
        // TASK-817: the edit's interruption draft is a Studio
        // sidecar, not a derived project file — excluding it
        // keeps this assertion's claim (scene + derived files
        // unwritten by the refused save) exact.
        let without_drafts = |files: Vec<String>| -> Vec<String> {
            files
                .into_iter()
                .filter(|p| !p.ends_with(".draft.json"))
                .collect()
        };
        assert_eq!(
            without_drafts(file_hashes(&dir)),
            without_drafts(files_before),
            "no derived file written"
        );

        // The SDK stale writer is refused typed, same identity.
        let mut stale_doc = external.clone();
        stale_doc.entities[0].components[0]
            .values
            .pointer_mut("/translation/y")
            .unwrap()
            .clone_from(&json!(77));
        match sdk.save("scenes/main.scene.json", &stale_doc, Some(&rev1)) {
            Err(SemanticError::RevisionConflict {
                expected, actual, ..
            }) => {
                assert_eq!(expected, rev1);
                assert_eq!(actual.as_deref(), Some(rev2.as_str()));
            }
            other => panic!("expected typed RevisionConflict, got {other:?}"),
        }
        assert_eq!(fs::read(&scene).unwrap(), external_bytes);

        // Conscious reload (discard the stale working copy) + repeat.
        let mut reloaded = Studio::read(&scene).unwrap();
        assert_eq!(reloaded.revision, rev2);
        assert_eq!(reloaded.position(), Some(Vec2::new(42., 3.)));
        let (mut world2, _) = studio_world(&dir, &scene, "floor", 42., 3.);
        reloaded
            .dispatch(&mut world2, Action::Move(Vec2::Y))
            .unwrap();
        reloaded.dispatch(&mut world2, Action::Save).unwrap();
        assert_eq!(
            reloaded.revision,
            content_revision(&fs::read(&scene).unwrap())
        );
        assert_eq!(
            sdk.get("scenes/main.scene.json").unwrap().revision,
            reloaded.revision
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// AC2 second half: two independent resources keep their own
    /// changes and revisions; neither save disturbs the other file.
    #[test]
    fn two_independent_resources_keep_their_changes() {
        let (dir, scene) = project_fixture("b03-two");
        let second = write_scene(&dir, "Second", "second", 10, 20);
        let mut main = Studio::read(&scene).unwrap();
        let (mut world_main, _) = studio_world(&dir, &scene, "floor", 2., 3.);
        main.dispatch(&mut world_main, Action::Move(Vec2::X))
            .unwrap();
        main.dispatch(&mut world_main, Action::Save).unwrap();
        let main_bytes = fs::read(&scene).unwrap();
        let main_rev = main.revision.clone();

        let mut other = Studio::read(&second).unwrap();
        assert_eq!(other.logical_path, "scenes/second.scene.json");
        let (mut world_other, _) = studio_world(&dir, &second, "floor", 10., 20.);
        other
            .dispatch(&mut world_other, Action::Move(Vec2::Y))
            .unwrap();
        other.dispatch(&mut world_other, Action::Save).unwrap();
        assert_ne!(other.revision, main_rev);
        assert_eq!(fs::read(&scene).unwrap(), main_bytes, "main file untouched");
        assert_eq!(other.position(), Some(Vec2::new(10., 21.)));

        let sdk = SceneService::open_project(&dir).unwrap();
        assert_eq!(
            sdk.get("scenes/main.scene.json").unwrap().revision,
            main_rev
        );
        assert_eq!(
            sdk.get("scenes/second.scene.json").unwrap().revision,
            other.revision
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// UI-C15 gesto A (R07): closing Studio mid-stroke from a
    /// clean scene (no cancel dispatch at all, as under SIGTERM)
    /// leaves no draft behind; reopening offers nothing and
    /// shows the exact initial value.
    #[test]
    fn b03_r07_gesto_a_close_midstroke_clean_reopens_without_draft() {
        let (dir, scene) = project_fixture("b03-r07-gesto-a");
        let mut state = Studio::read(&scene).unwrap();
        let (mut world, floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        let saved_bytes = fs::read(&scene).unwrap();
        state
            .dispatch(&mut world, Action::BeginGesture("floor".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(9., 9.)))
            .unwrap();
        assert_eq!(view_position(&world, floor), (9., 9.), "preview only");
        assert_eq!(state.doc_position("floor"), Some(Vec2::new(2., 3.)));
        assert!(state.dirty, "preview marks the working copy only");
        assert!(
            !draft_path_for(&scene).exists(),
            "preview is never autosaved"
        );
        drop(state);
        drop(world);

        let reopened = Studio::read(&scene).unwrap();
        assert!(
            reopened.pending_draft.is_none(),
            "no draft after mid-stroke close"
        );
        assert_eq!(
            reopened.json["entities"][0]["components"][0]["values"]["translation"]["x"],
            json!(2)
        );
        assert!(!reopened.can_undo() && !reopened.can_redo());
        drop(reopened);
        let state = Studio::read(&scene).unwrap();
        let (world, floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        assert_eq!(view_position(&world, floor), (2., 3.));
        assert_eq!(fs::read(&scene).unwrap(), saved_bytes);
        drop(state);
        drop(world);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// UI-C15 gesto B (R07): a cancelled drag over a prior
    /// confirmed edit restores that edit everywhere (doc, live
    /// view, draft file), and the Esc-Esc discard-exit after
    /// the cancel retires the draft so nothing resurrects.
    #[test]
    fn b03_r07_gesto_b_cancel_then_discard_exit_never_resurrects() {
        let (dir, scene) = project_fixture("b03-r07-gesto-b");
        let mut state = Studio::read(&scene).unwrap();
        let (mut world, floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        let draft = draft_path_for(&scene);
        let confirmed_draft = fs::read(&draft).unwrap();
        state
            .dispatch(&mut world, Action::BeginGesture("floor".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(9., 9.)))
            .unwrap();
        let err = state.dispatch(&mut world, Action::Quit).unwrap_err();
        assert!(err.contains("Gesture cancelled"), "{err}");
        assert_eq!(state.position(), Some(Vec2::new(3., 3.)));
        assert_eq!(view_position(&world, floor), (3., 3.));
        assert!(state.dirty, "prior confirmed edit survives the cancel");
        assert_eq!(fs::read(&draft).unwrap(), confirmed_draft);

        // Esc arms the unsaved ask; Esc again discards and exits.
        let err = state.dispatch(&mut world, Action::Quit).unwrap_err();
        assert!(err.contains("Unsaved"), "{err}");
        assert!(draft.exists());
        state.dispatch(&mut world, Action::Quit).unwrap();
        assert!(!draft.exists(), "discarded draft must not resurrect");
        drop(state);
        drop(world);

        let reopened = Studio::read(&scene).unwrap();
        assert!(reopened.pending_draft.is_none());
        assert_eq!(reopened.position(), Some(Vec2::new(2., 3.)));
        drop(reopened);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// UI-C15 + gesto.md recovery criterion: after a cancelled
    /// drag, reopening offers the pre-gesture confirmed draft
    /// (never the preview), and recovering it puts inspector
    /// and live canvas on the same recovered value.
    #[test]
    fn b03_r07_cancelled_gesture_recovers_prior_confirmed_draft() {
        let (dir, scene) = project_fixture("b03-r07-recover-prior");
        let mut state = Studio::read(&scene).unwrap();
        let (mut world, _floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        state
            .dispatch(&mut world, Action::BeginGesture("floor".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(9., 9.)))
            .unwrap();
        state.dispatch(&mut world, Action::CancelGesture).unwrap();
        drop(state);
        drop(world);

        let mut state = Studio::read(&scene).unwrap();
        let (mut world, floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        let offered = state.pending_draft.as_ref().expect("prior draft offered");
        assert_eq!(envelope_position(&offered.json, "floor"), Some((3., 3.)));
        state.dispatch(&mut world, Action::RecoverDraft).unwrap();
        assert_eq!(
            state.position(),
            Some(Vec2::new(3., 3.)),
            "inspector recovered"
        );
        assert_eq!(view_position(&world, floor), (3., 3.), "canvas recovered");
        assert!(state.dirty);
        assert_eq!(doc_floor(&state.doc), (3., 3.));
        drop(state);
        drop(world);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// UI-C13 (position half) + UI-C15 repeat leg: two shared
    /// transactions undo twice from the SDK surface (Studio
    /// reloads and reflects each step), redo twice in Studio,
    /// and a fresh drag confirm still reverts in one step.
    /// The paint-stroke half stays NOT_RUN: Studio has no
    /// native painting yet, so it needs the native surface.
    #[test]
    fn b03_r07_shared_undo_twice_across_surfaces_and_repeat_confirm_revert() {
        let (dir, scene) = project_fixture("b03-r07-undo-twice");
        let mut state = Studio::read(&scene).unwrap();
        let (mut world, _floor) = studio_world(&dir, &scene, "floor", 2., 3.);

        // tx1: one drag, several preview samples, one transaction.
        state
            .dispatch(&mut world, Action::BeginGesture("floor".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(4., 3.)))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(5., 3.)))
            .unwrap();
        state.dispatch(&mut world, Action::ConfirmGesture).unwrap();
        // tx2: an independent nudge.
        state.dispatch(&mut world, Action::Move(Vec2::Y)).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(5., 4.)));
        assert_eq!(state.service.change_sets().history().get_log_size(), 4);
        state.dispatch(&mut world, Action::Save).unwrap();

        // SDK surface (same shared service, another view):
        // undo twice, saving each step; Studio reloads.
        let shared = state.service.clone();
        for expected in [(5f32, 3f32), (2f32, 3f32)] {
            let (info, mut sdk_doc) = shared.open("scenes/main.scene.json").unwrap();
            let receipt = shared
                .change_sets()
                .undo_change_set(&mut sdk_doc, &editor_bevy::operation_log::ProcessorApply)
                .unwrap();
            assert_eq!(receipt.op_count, 2, "each transaction undoes as one unit");
            assert_eq!(
                doc_floor(&sdk_doc),
                (f64::from(expected.0), f64::from(expected.1))
            );
            shared
                .save("scenes/main.scene.json", &sdk_doc, Some(&info.revision))
                .unwrap();
            state.dispatch(&mut world, Action::Reload).unwrap();
            assert_eq!(state.position(), Some(Vec2::new(expected.0, expected.1)));
            assert_eq!(
                document_revision(&state.doc),
                document_revision(&sdk_doc),
                "revisions coherent after reload"
            );
        }
        assert!(!state.can_undo() && state.can_redo());

        // Studio redo replays both transactions in order.
        state.dispatch(&mut world, Action::Redo).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(5., 3.)));
        state.dispatch(&mut world, Action::Redo).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(5., 4.)));
        assert!(!state.can_redo());

        // UI-C15 repeat leg: confirm a new drag, revert in one
        // step (both axes together), then one cross-surface undo.
        state
            .dispatch(&mut world, Action::BeginGesture("floor".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(7., 7.)))
            .unwrap();
        state.dispatch(&mut world, Action::ConfirmGesture).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(7., 7.)));
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert_eq!(
            state.position(),
            Some(Vec2::new(5., 4.)),
            "one step reverts the drag"
        );
        state.dispatch(&mut world, Action::Save).unwrap();
        let (info, mut sdk_doc) = shared.open("scenes/main.scene.json").unwrap();
        shared
            .change_sets()
            .undo_change_set(&mut sdk_doc, &editor_bevy::operation_log::ProcessorApply)
            .unwrap();
        assert_eq!(doc_floor(&sdk_doc), (5., 3.));
        shared
            .save("scenes/main.scene.json", &sdk_doc, Some(&info.revision))
            .unwrap();
        state.dispatch(&mut world, Action::Reload).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(5., 3.)));
        assert!(state.can_redo());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn invalid_components_return_error_and_legacy_id_defaults_to_stem() {
        let p = Path::new("one.json");
        let (_, id, _, _) = parse_scene_document(json!({"entities":[]}), p).unwrap();
        assert_eq!(id, "one");
        assert!(
            parse_scene_document(
                json!({"entities":[{"id":"a","name":"A","components":[false]}]}),
                p
            )
            .is_err()
        );
    }

    // ─── TASK-812 (Studio B02) composition tests ─────────────
    // INT-B02: the same scene runs with and without optional
    // authoring on one World/App, the step counter exposes a
    // double registration, inactive controls receive no keys,
    // and toggling Edit/Playing twice keeps exactly one instance
    // of the controls. Dispatch-level (headless twin) evidence;
    // a live Wayland window keyboard is declared NOT_RUN at
    // delivery, never inferred from these tests.

    fn b02_scratch(label: &str) -> (PathBuf, PathBuf) {
        let dir = scratch(label);
        let path = dir.join("room.scene.json");
        let actor = |id: &str, name: &str, x: f64, y: f64, extra: Value| {
            let mut entity = json!({"id": id, "name": name, "components": [
                {"type_id": "editor.Transform2D", "values": {"translation": {"x": x, "y": y}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0}, "anchor": "Center"}},
            ]});
            if !extra.is_null() {
                entity["components"].as_array_mut().unwrap().push(extra);
            }
            entity
        };
        let player = json!({"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}});
        let scene = json!({
            "version": "0.1", "scene_id": "room", "name": "Room",
            "entities": [
                actor("p", "Player", 0.0, 0.0, player),
                actor("d1", "Decoy1", 400.0, 300.0, Value::Null),
                actor("d2", "Decoy2", 500.0, 100.0, Value::Null),
            ]
        });
        fs::write(&path, scene.to_string()).unwrap();
        (dir, path)
    }

    fn b02_doc(path: &Path) -> SceneAssetDocument {
        load_scene_document(path).unwrap().0
    }

    /// Studio composition on the headless twin (the `open` route
    /// minus the window): same player registration, then the
    /// private `StudioPlugin` on the same App/World.
    fn b02_studio_app(doc: &SceneAssetDocument, scene_path: &Path) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(InputPlugin);
        app.add_message::<WindowFocused>();
        app.add_message::<bevy::window::WindowCloseRequested>();
        app.add_message::<bevy::window::FileDragAndDrop>();
        app.init_resource::<Assets<Image>>();
        // The windowed app gets gizmos from DefaultPlugins; the
        // headless twin registers only the config store/group
        // and buffer `ui::outline`'s `Gizmos` param fetches (the
        // full GizmoPlugin drags render-asset systems that need
        // a renderer this twin does not have).
        app.init_resource::<bevy::gizmos::config::GizmoConfigStore>();
        app.world_mut()
            .resource_mut::<bevy::gizmos::config::GizmoConfigStore>()
            .insert(
                bevy::gizmos::config::GizmoConfig::default(),
                bevy::gizmos::config::DefaultGizmoConfigGroup,
            );
        app.init_resource::<bevy::gizmos::gizmos::GizmoStorage<
            bevy::gizmos::config::DefaultGizmoConfigGroup,
            (),
        >>();
        ensure_logic_session();
        app.insert_resource(resolve_identity(
            scene_path,
            Some(scene_path.parent().unwrap()),
            "Room",
            "room",
        ));
        app.insert_resource(Studio::read(scene_path).unwrap());
        app.init_resource::<frame_rate::WindowRate>()
            .add_systems(PreUpdate, frame_rate::sample);
        register_player_systems(
            &mut app,
            false,
            std::time::Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
        );
        app.add_plugins(StudioPlugin);
        *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::FixedTimesteps(1);
        spawn_scene_asset(app.world_mut(), doc);
        presentation_fixup(app.world_mut(), Some(doc));
        for problem in seed_platform_bodies_from_doc(app.world_mut(), doc) {
            eprintln!("play-window: {problem}");
        }
        reset_match_state(app.world_mut());
        app.update();
        app
    }

    // Keys/clicks are injected as device messages (the winit
    // path the root tests use): a direct `press()` would lose
    // `just_pressed` to the engine clear before `ui::input`
    // (Update) reads it, while the real backend re-latches it
    // from messages in the same pass.
    fn b02_key_event(app: &mut App, key: KeyCode, pressed: bool) {
        use bevy::input::ButtonState;
        use bevy::input::keyboard::{Key, KeyboardInput};
        app.world_mut().write_message(KeyboardInput {
            key_code: key,
            logical_key: Key::Character(" ".into()),
            state: if pressed {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    fn b02_tap_key(app: &mut App, key: KeyCode) {
        b02_key_event(app, key, true);
        app.update();
        b02_key_event(app, key, false);
    }

    fn b02_click(app: &mut App, entity: Entity) {
        use bevy::input::ButtonState;
        use bevy::input::mouse::MouseButtonInput;
        app.world_mut().entity_mut(entity).insert(Hovered(true));
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Released,
            window: Entity::PLACEHOLDER,
        });
        app.world_mut().entity_mut(entity).insert(Hovered(false));
    }

    fn b02_mode(app: &App) -> PlayMode {
        *app.world().resource::<PlayMode>()
    }
    fn b02_tick(app: &App) -> u64 {
        app.world().resource::<MatchState>().tick
    }
    fn b02_player_x(app: &App) -> f32 {
        player_position_in_world(app.world()).unwrap().0
    }
    fn b02_counts(app: &mut App) -> (usize, usize, usize) {
        let world = app.world_mut();
        let tools = world.query::<&ui::Tool>().iter(world).count();
        let chrome = world.query::<&ui::Chrome>().iter(world).count();
        let labels = world.query::<&ui::Label>().iter(world).count();
        (tools, chrome, labels)
    }
    fn b02_chrome_display(app: &mut App, edit_bar: bool) -> Display {
        let world = app.world_mut();
        let mut query = world.query::<(&ui::Chrome, &Node)>();
        query
            .iter(world)
            .find(|(chrome, _)| chrome.0 == edit_bar)
            .unwrap()
            .1
            .display
    }
    fn b02_tool_entity(app: &mut App, want: &Action) -> Entity {
        let world = app.world_mut();
        let mut query = world.query::<(&ui::Tool, Entity)>();
        query
            .iter(world)
            .find(|(tool, _)| std::mem::discriminant(&tool.0) == std::mem::discriminant(want))
            .unwrap()
            .1
    }

    #[test]
    fn b02_player_only_composition_has_no_authoring_controls_or_mode() {
        let (dir, path) = b02_scratch("b02-player");
        let doc = b02_doc(&path);
        let mut app = build_headless_player_app(&doc, None);
        assert!(!app.world().contains_resource::<PlayMode>());
        assert!(!app.world().contains_resource::<Studio>());
        assert_eq!(b02_counts(&mut app), (0, 0, 0));
        for _ in 0..4 {
            drive_headless_tick(
                &mut app,
                TickInput {
                    left: false,
                    right: true,
                    jump: false,
                },
            );
        }
        assert_eq!(b02_tick(&app), 4);
        assert!(b02_player_x(&app) > 0.0);
        println!(
            "b02-trace player-only tick={} x={}",
            b02_tick(&app),
            b02_player_x(&app)
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn b02_same_game_steps_identically_with_and_without_authoring() {
        let (dir, path) = b02_scratch("b02-parity");
        let doc = b02_doc(&path);
        let script = [false, true, false, true, false, true];
        let mut player = build_headless_player_app(&doc, None);
        let mut studio = b02_studio_app(&doc, &path);
        assert_eq!(b02_mode(&studio), PlayMode::Edit);
        assert_eq!(b02_tick(&studio), 0, "authoring opens paused in Edit");
        b02_tap_key(&mut studio, KeyCode::F5);
        assert_eq!(b02_mode(&studio), PlayMode::Playing);
        for right in script {
            let input = TickInput {
                left: false,
                right,
                jump: false,
            };
            drive_headless_tick(&mut player, input);
            drive_headless_tick(&mut studio, input);
        }
        let player_state = player.world().resource::<MatchState>().clone();
        let studio_state = studio.world().resource::<MatchState>().clone();
        println!(
            "b02-trace parity player tick={} score={} x={} studio tick={} score={} x={}",
            player_state.tick,
            player_state.score,
            b02_player_x(&player),
            studio_state.tick,
            studio_state.score,
            b02_player_x(&studio)
        );
        assert_eq!(player_state.tick, script.len() as u64);
        assert_eq!(studio_state.tick, player_state.tick);
        assert_eq!(studio_state.score, player_state.score);
        assert_eq!(b02_player_x(&studio), b02_player_x(&player));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn b02_double_registration_alters_the_step_counter_and_the_test_detects_it() {
        let (dir, path) = b02_scratch("b02-double");
        let doc = b02_doc(&path);
        let right = TickInput {
            left: false,
            right: true,
            jump: false,
        };
        let mut single = build_headless_player_app(&doc, None);
        let mut doubled = build_headless_player_app(&doc, None);
        // Negative control: inscribing the tick system a second
        // time must show up in the step counter. (Re-registering
        // the whole bundle is not runnable: Bevy rejects the
        // ambiguous schedule sets it creates, so the duplicate
        // inscription is the step system itself.)
        doubled.add_systems(
            FixedUpdate,
            gameplay_runtime::match_outcome_system.run_if(fixed_step_allowed),
        );
        for _ in 0..4 {
            drive_headless_tick(&mut single, right);
            drive_headless_tick(&mut doubled, right);
        }
        println!(
            "b02-trace double-registration single tick={} doubled tick={}",
            b02_tick(&single),
            b02_tick(&doubled)
        );
        assert_eq!(b02_tick(&single), 4);
        assert_eq!(
            b02_tick(&doubled),
            8,
            "the counter must expose the double inscription"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn b02_toggling_workspaces_twice_keeps_one_instance_and_inactive_controls_get_no_keys() {
        let (dir, path) = b02_scratch("b02-toggle");
        let doc = b02_doc(&path);
        let mut app = b02_studio_app(&doc, &path);
        assert_eq!(b02_mode(&app), PlayMode::Edit);
        assert_eq!(b02_counts(&mut app), (35, 5, 3)); // 35 tools: TASK-818 (33) + TASK-819 Keep/Discard tweaks
        assert_eq!(b02_chrome_display(&mut app, false), Display::Flex);

        // First alternation: Edit -> Playing releases the edit chrome.
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Playing);
        assert_eq!(b02_counts(&mut app), (35, 5, 3)); // 35 tools: TASK-818 (33) + TASK-819 Keep/Discard tweaks
        assert_eq!(b02_chrome_display(&mut app, false), Display::None);
        assert_eq!(b02_chrome_display(&mut app, true), Display::Flex);

        // Inactive edit controls receive no keys while Playing.
        let selected = app.world().resource::<Studio>().selected;
        let pos = app.world().resource::<Studio>().position();
        let status = app.world().resource::<Studio>().status.clone();
        for key in [KeyCode::Tab, KeyCode::ArrowRight, KeyCode::F9] {
            b02_tap_key(&mut app, key);
        }
        {
            let studio = app.world().resource::<Studio>();
            assert_eq!(studio.selected, selected);
            assert_eq!(studio.position(), pos);
            assert!(!studio.dirty);
            assert_eq!(studio.status, status);
            assert!(studio.build.is_none());
        }
        assert_eq!(b02_mode(&app), PlayMode::Playing);

        // A clicked but inactive edit button is dropped in Play;
        // the active Stop control still works (positive control).
        let save = b02_tool_entity(&mut app, &Action::Save);
        b02_click(&mut app, save);
        assert_eq!(b02_mode(&app), PlayMode::Playing);
        assert!(!app.world().resource::<Studio>().dirty);
        assert_eq!(app.world().resource::<Studio>().status, status);
        let stop = b02_tool_entity(&mut app, &Action::Toggle);
        b02_click(&mut app, stop);
        assert_eq!(b02_mode(&app), PlayMode::Edit);
        assert_eq!(b02_counts(&mut app), (35, 5, 3)); // 35 tools: TASK-818 (33) + TASK-819 Keep/Discard tweaks

        // Second alternation round-trip; simulation stays
        // single-stepped (exactly one tick per driven step).
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Playing);
        let before = b02_tick(&app);
        for _ in 0..3 {
            drive_headless_tick(
                &mut app,
                TickInput {
                    left: false,
                    right: true,
                    jump: false,
                },
            );
        }
        assert_eq!(b02_tick(&app), before + 3);
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Edit);
        assert_eq!(b02_counts(&mut app), (35, 5, 3)); // 35 tools: TASK-818 (33) + TASK-819 Keep/Discard tweaks

        // One Tab press in Edit advances the selection exactly once.
        let selected = app.world().resource::<Studio>().selected;
        b02_tap_key(&mut app, KeyCode::Tab);
        assert_eq!(app.world().resource::<Studio>().selected, selected + 1);
        println!(
            "b02-trace toggle counts={:?} tick={}",
            b02_counts(&mut app),
            b02_tick(&app)
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    // ─── TASK-817 (Studio E1-01) project-session tests ───────
    // INT-E1-01 at dispatch level: create an empty room in a
    // new path, save, reopen from recents; clone keeps the
    // original; dirty project changes offer save/discard/
    // cancel; an interruption draft recovers without touching
    // the saved scene; missing/invalid recents offer locate-
    // or-go-back and never disturb the active document. The
    // live Wayland window (real keyboard/pointer, first-open
    // recording) stays NOT_RUN — dispatch-level KeyboardInput
    // messages and direct dispatch calls are the evidence.

    fn e101_tree_digest(dir: &Path) -> Vec<(String, String)> {
        fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
            let mut entries: Vec<_> = fs::read_dir(dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            entries.sort();
            for path in entries {
                if path.is_dir() {
                    walk(base, &path, out);
                } else {
                    let rel = path
                        .strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned();
                    out.push((rel, content_revision(&fs::read(&path).unwrap())));
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, dir, &mut out);
        out
    }

    /// AC1: create an empty room in a new path without a
    /// terminal, author + save, close, reopen from recents.
    #[test]
    fn e101_create_empty_room_save_close_reopen_from_recents() {
        let base = scratch("e101-create");
        let dir = base.join("sala nueva");
        let scene = create_project(&dir, "Sala nueva").unwrap();
        assert!(create_project(&dir, "otra").is_err(), "overwrite refused");
        let recents_path = base.join("recents.json");
        let mut state = Studio::read_with(&scene, Some(&recents_path)).unwrap();
        assert!(
            state.selected_entity().is_none(),
            "empty room, no selection"
        );
        assert_eq!(state.position(), None);
        state.record_recent(&dir);
        assert_eq!(load_recents(&recents_path), vec![dir.clone()]);

        // Author one entity (the empty room has none to move).
        state.json["entities"] = json!([{
            "id": "floor", "name": "Floor",
            "components": [{
                "type_id": "editor.Transform2D",
                "values": {"translation": {"x": 2, "y": 3}}
            }]
        }]);
        state.doc = projection(&state.json, &scene).unwrap();
        state.selected = 0;
        let (mut world, _) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(3., 3.)));
        state.dispatch(&mut world, Action::Save).unwrap();
        assert!(!state.dirty);
        assert!(!draft_path_for(&scene).exists(), "save clears the draft");
        let rev = state.revision.clone();

        // Close and reopen from the recents entry.
        let resolved = check_recent(&dir).unwrap();
        assert_eq!(resolved, scene);
        let reopened = Studio::read_with(&resolved, Some(&recents_path)).unwrap();
        assert_eq!(reopened.revision, rev);
        assert_eq!(reopened.position(), Some(Vec2::new(3., 3.)));
        assert_eq!(reopened.recents[0], dir);
        println!(
            "e101-trace create-reopen rev={} pos={:?}",
            &rev[..8],
            reopened.position()
        );
        fs::remove_dir_all(&base).unwrap();
    }

    /// AC1: cloning an example preserves the original intact.
    #[test]
    fn e101_clone_example_preserves_original() {
        let (dir, scene) = project_fixture("e101-clone-src");
        fs::write(dir.join("notes.txt"), b"hola").unwrap();
        let original_bytes = fs::read(&scene).unwrap();
        let digest_before = e101_tree_digest(&dir);
        let holder = scratch("e101-clone-holder");
        let dst = holder.join("copia");
        clone_project(&dir, &dst).unwrap();
        assert_eq!(e101_tree_digest(&dst), digest_before);
        assert!(
            clone_project(&dir, &dst).is_err(),
            "non-empty destination refused"
        );

        let copy_scene = entry(&dst).unwrap();
        let mut copy = Studio::read_with(&copy_scene, None).unwrap();
        let (mut world, _) = studio_world(&dst, &copy_scene, "floor", 2., 3.);
        copy.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        copy.dispatch(&mut world, Action::Save).unwrap();
        assert_eq!(copy.position(), Some(Vec2::new(3., 3.)));
        assert_eq!(fs::read(&scene).unwrap(), original_bytes);
        let original = Studio::read_with(&scene, None).unwrap();
        assert_eq!(original.position(), Some(Vec2::new(2., 3.)));
        assert_ne!(copy.revision, original.revision);
        println!("e101-trace clone intact-and-edited-copy revs differ");
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&holder).unwrap();
    }

    /// AC2: with unsaved work, changing project offers save,
    /// discard or cancel — and cancel changes nothing.
    #[test]
    fn e101_pending_switch_offers_save_discard_cancel() {
        let (dir_a, scene_a) = project_fixture("e101-switch-a");
        let (dir_b, scene_b) = project_fixture("e101-switch-b");
        let recents_path = dir_a.join("recents.json");
        let mut state = Studio::read_with(&scene_a, Some(&recents_path)).unwrap();
        let (mut world, _) = studio_world(&dir_a, &scene_a, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        assert!(state.dirty);

        // Arm, then cancel: still editing A, work intact.
        state
            .dispatch(&mut world, Action::Open(dir_b.clone()))
            .unwrap();
        assert!(state.pending_switch.is_some());
        assert_eq!(state.scene_path, scene_a);
        assert_eq!(state.position(), Some(Vec2::new(3., 3.)));
        assert!(state.status.contains("F2"), "{}", state.status);
        state.dispatch(&mut world, Action::SwitchCancel).unwrap();
        assert!(state.pending_switch.is_none());
        assert_eq!(state.scene_path, scene_a);
        assert_eq!(state.position(), Some(Vec2::new(3., 3.)));
        assert!(state.dirty);

        // Arm again, save & switch: A is saved, B is active.
        state
            .dispatch(&mut world, Action::Open(dir_b.clone()))
            .unwrap();
        state.dispatch(&mut world, Action::SwitchSave).unwrap();
        assert_eq!(state.scene_path, scene_b);
        let a_saved = Studio::read_with(&scene_a, None).unwrap();
        assert_eq!(a_saved.position(), Some(Vec2::new(3., 3.)));

        // Back on clean A, dirty again, discard & switch.
        state
            .dispatch(&mut world, Action::Open(dir_a.clone()))
            .unwrap();
        assert_eq!(state.scene_path, scene_a);
        state.dispatch(&mut world, Action::Move(Vec2::Y)).unwrap();
        assert!(draft_path_for(&scene_a).exists());
        state
            .dispatch(&mut world, Action::Open(dir_b.clone()))
            .unwrap();
        state.dispatch(&mut world, Action::SwitchDiscard).unwrap();
        assert_eq!(state.scene_path, scene_b);
        let a_kept = Studio::read_with(&scene_a, None).unwrap();
        assert_eq!(
            a_kept.position(),
            Some(Vec2::new(3., 3.)),
            "discard lost only the unsaved edit"
        );
        assert!(!draft_path_for(&scene_a).exists());
        println!("e101-trace pending-switch save/discard/cancel ok");
        fs::remove_dir_all(&dir_a).unwrap();
        fs::remove_dir_all(&dir_b).unwrap();
    }

    /// AC2/AC4: after an interruption the draft compares and
    /// recovers without replacing the last saved scene.
    #[test]
    fn e101_draft_recovery_after_interruption() {
        let (dir, scene) = project_fixture("e101-draft");
        let recents_path = dir.join("recents.json");
        let mut state = Studio::read_with(&scene, Some(&recents_path)).unwrap();
        let (mut world, _) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        state.dispatch(&mut world, Action::Save).unwrap();
        let rev1 = state.revision.clone();
        assert!(!draft_path_for(&scene).exists());

        // Unsaved work, then the session simply ends (crash).
        state.dispatch(&mut world, Action::Move(Vec2::Y)).unwrap();
        assert!(draft_path_for(&scene).exists(), "draft autosaved");
        assert_eq!(content_revision(&fs::read(&scene).unwrap()), rev1);
        drop(state);

        // Reopen: draft detected, saved scene untouched.
        let mut state = Studio::read_with(&scene, Some(&recents_path)).unwrap();
        let (mut world, floor) = studio_world(&dir, &scene, "floor", 3., 3.);
        let draft = state.pending_draft.clone().expect("draft detected");
        assert_eq!(draft.base_revision, rev1);
        let diffs = state.draft_diffs();
        assert_eq!(diffs.len(), 1, "{diffs:?}");
        assert!(diffs[0].contains("floor"), "{}", diffs[0]);
        assert!(diffs[0].contains("(3, 3)"), "{}", diffs[0]);
        assert!(diffs[0].contains("(3, 4)"), "{}", diffs[0]);
        assert_eq!(content_revision(&fs::read(&scene).unwrap()), rev1);

        // Recover into the working copy only; save publishes.
        state.dispatch(&mut world, Action::RecoverDraft).unwrap();
        assert_eq!(view_position(&world, floor), (3., 4.));
        assert_eq!(state.position(), Some(Vec2::new(3., 4.)));
        assert!(state.dirty);
        assert_eq!(state.revision, rev1, "recovery does not move the baseline");
        assert_eq!(content_revision(&fs::read(&scene).unwrap()), rev1);
        state.dispatch(&mut world, Action::Save).unwrap();
        assert_ne!(state.revision, rev1);
        assert!(!draft_path_for(&scene).exists());

        // Discard path: a fresh interruption, then discard.
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        drop(state);
        let mut state = Studio::read_with(&scene, Some(&recents_path)).unwrap();
        assert!(state.pending_draft.is_some());
        state.discard_draft().unwrap();
        assert_eq!(state.position(), Some(Vec2::new(3., 4.)));
        assert!(!state.dirty);
        assert!(!draft_path_for(&scene).exists());
        println!("e101-trace draft compare/recover/discard ok");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// R07-B4: recovering a draft must sync the live ECS Transform
    /// to the recovered document position (inspector == drawing).
    #[test]
    fn r07_recover_draft_syncs_live_transform() {
        let (dir, scene) = project_fixture("r07-recover-sync");
        let recents_path = dir.join("recents.json");
        let mut state = Studio::read_with(&scene, Some(&recents_path)).unwrap();
        let (mut world0, _floor0) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world0, Action::Move(Vec2::X)).unwrap();
        state.dispatch(&mut world0, Action::Save).unwrap();
        state.dispatch(&mut world0, Action::Move(Vec2::Y)).unwrap();
        assert!(draft_path_for(&scene).exists(), "draft autosaved");
        drop(state);
        drop(world0);

        let mut state = Studio::read_with(&scene, Some(&recents_path)).unwrap();
        let (mut world, floor) = studio_world(&dir, &scene, "floor", 3., 3.);
        state.dispatch(&mut world, Action::RecoverDraft).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(3., 4.)), "doc recovered");
        assert_eq!(
            view_position(&world, floor),
            (3., 4.),
            "live ECS Transform must equal recovered doc"
        );
        drop(state);
        drop(world);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// R07-B4: cancelling a gesture must not leave a draft of the
    /// preview: doc, live Transform and draft file all stay at the
    /// last confirmed position, and reopening never offers the preview.
    #[test]
    fn r07_cancel_gesture_leaves_no_preview_draft() {
        let (dir, scene) = project_fixture("r07-cancel-draft");
        let mut state = Studio::read(&scene).unwrap();
        let (mut world, floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        assert!(draft_path_for(&scene).exists(), "confirmed draft autosaved");
        state
            .dispatch(&mut world, Action::BeginGesture("floor".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(9., 9.)))
            .unwrap();
        state.dispatch(&mut world, Action::CancelGesture).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(3., 3.)));
        assert_eq!(view_position(&world, floor), (3., 3.));
        let draft = read_draft_file(&scene).expect("confirmed draft remains");
        assert_eq!(
            envelope_position(&draft.json, "floor"),
            Some((3., 3.)),
            "draft file must not hold the cancelled preview"
        );
        drop(state);
        drop(world);
        let state = Studio::read(&scene).unwrap();
        if let Some(offered) = &state.pending_draft {
            assert_ne!(
                envelope_position(&offered.json, "floor"),
                Some((9., 9.)),
                "reopening must not resurrect the cancelled preview"
            );
        }
        drop(state);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// R07 (gesto B): confirming the discard on exit (Esc
    /// again) must retire this session's own draft, so the
    /// discarded edits never resurrect as an interruption
    /// draft. A pending draft from a previous interruption
    /// (never recovered, never owned) survives a clean close,
    /// and an externally changed own draft blocks the
    /// discard-exit instead of letting it claim success.
    #[test]
    fn r07_discard_exit_clears_own_draft() {
        let (dir, scene) = project_fixture("r07-discard-exit");
        let mut state = Studio::read(&scene).unwrap();
        let (mut world, _floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        let draft = draft_path_for(&scene);
        assert!(draft.exists(), "confirmed draft autosaved");
        // First Esc only arms the ask; nothing is discarded yet.
        let err = state.dispatch(&mut world, Action::Quit).unwrap_err();
        assert!(err.contains("Unsaved"), "{err}");
        assert!(draft.exists());
        // Second Esc confirms the discard: exit, draft retired.
        state.dispatch(&mut world, Action::Quit).unwrap();
        assert!(!draft.exists(), "discarded draft must not resurrect");
        drop(state);
        drop(world);
        let reopened = Studio::read(&scene).unwrap();
        assert!(reopened.pending_draft.is_none());
        drop(reopened);

        // Control: a foreign interruption draft (previous
        // session, never recovered here) survives a clean close.
        let mut state = Studio::read(&scene).unwrap();
        let (mut world, _floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::Y)).unwrap();
        assert!(draft.exists());
        drop(state);
        drop(world);
        let mut state = Studio::read(&scene).unwrap();
        assert!(state.pending_draft.is_some());
        let (mut world, _floor) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Quit).unwrap();
        assert!(draft.exists(), "foreign draft survives clean close");
        drop(state);
        drop(world);
        let reopened = Studio::read(&scene).unwrap();
        assert!(reopened.pending_draft.is_some());
        drop(reopened);
        fs::remove_dir_all(&dir).unwrap();

        // Negative: an externally changed own draft fails the
        // checked remove, so the discard-exit stays open.
        let (dir2, scene2) = project_fixture("r07-discard-blocked");
        let mut state = Studio::read(&scene2).unwrap();
        let (mut world, _floor) = studio_world(&dir2, &scene2, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        let draft2 = draft_path_for(&scene2);
        let mut bytes = fs::read(&draft2).unwrap();
        bytes.push(b' ');
        fs::write(&draft2, &bytes).unwrap();
        state.dispatch(&mut world, Action::Quit).unwrap_err();
        assert!(
            state.dispatch(&mut world, Action::Quit).is_err(),
            "blocked discard-exit must stay open"
        );
        assert!(state.dirty);
        assert_eq!(fs::read(&draft2).unwrap(), bytes);
        drop(state);
        drop(world);
        fs::remove_dir_all(&dir2).unwrap();
    }

    /// R07: recovering a draft must also sync the live
    /// entity set and visibility, not only transforms —
    /// a drafted hide stays hidden on the canvas.
    #[test]
    fn r07_recover_draft_syncs_live_visibility() {
        let (dir, scene) = e102_muelle("r07-recover-visibility");
        let mut state = Studio::read_with(&scene, None).unwrap();
        let mut world0 = e102_world(&dir, &scene, &state);
        state
            .dispatch(&mut world0, Action::Select("player".into()))
            .unwrap();
        state
            .dispatch(&mut world0, Action::ToggleVisibility)
            .unwrap();
        assert!(!state.doc_visible("player"));
        assert!(draft_path_for(&scene).exists(), "draft autosaved");
        drop(state);
        drop(world0);

        let mut state = Studio::read_with(&scene, None).unwrap();
        let mut world = e102_world(&dir, &scene, &state);
        assert_eq!(
            e102_live_visible(&mut world, "player"),
            Some(Visibility::Inherited),
            "live player visible before recover"
        );
        state.dispatch(&mut world, Action::RecoverDraft).unwrap();
        assert!(!state.doc_visible("player"), "doc recovered hidden");
        assert_eq!(
            e102_live_visible(&mut world, "player"),
            Some(Visibility::Hidden),
            "live Visibility must equal recovered doc"
        );
        drop(state);
        drop(world);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// AC3 negative control: a missing recent or an invalid
    /// project.json offers locate-or-go-back; cancelling loses
    /// neither the active document nor its revision.
    #[test]
    fn e101_negative_recent_missing_or_invalid_keeps_active() {
        let (dir, scene) = project_fixture("e101-negative");
        let recents_path = dir.join("recents.json");
        let mut state = Studio::read_with(&scene, Some(&recents_path)).unwrap();
        let (mut world, _) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        let (json0, rev0, sel0) = (state.json.clone(), state.revision.clone(), state.selected);
        let unchanged =
            |s: &Studio| s.json == json0 && s.revision == rev0 && s.selected == sel0 && s.dirty;

        // Missing recent path.
        let missing = dir.join("no-existe");
        let err = state
            .dispatch(&mut world, Action::Open(missing))
            .unwrap_err();
        assert!(err.contains("locate it or go back"), "{err}");
        assert!(unchanged(&state));
        assert!(state.pending_switch.is_none());

        // Invalid project.json (not JSON at all).
        let bad = scratch("e101-badproj");
        fs::write(bad.join("project.json"), b"not json{{").unwrap();
        let err = state
            .dispatch(&mut world, Action::Open(bad.clone()))
            .unwrap_err();
        assert!(err.contains("locate it or go back"), "{err}");
        assert!(unchanged(&state));

        // Invalid project.json (valid JSON, no scenes).
        fs::write(bad.join("project.json"), b"{}").unwrap();
        let err = state
            .dispatch(&mut world, Action::Open(bad.clone()))
            .unwrap_err();
        assert!(err.contains("locate it or go back"), "{err}");
        assert!(unchanged(&state));

        // Recents list poisoned with the same failures.
        state.recents = vec![dir.join("fantasma"), bad.clone()];
        let err = state
            .dispatch(&mut world, Action::OpenMostRecent)
            .unwrap_err();
        assert!(err.contains("locate it or go back"), "{err}");
        assert!(unchanged(&state));

        // Cancelling (a resolution with nothing armed) and
        // continuing to edit both leave the document intact.
        assert!(state.dispatch(&mut world, Action::SwitchCancel).is_err());
        assert!(unchanged(&state));
        state.dispatch(&mut world, Action::Move(Vec2::Y)).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(3., 4.)));
        println!("e101-trace negative recent locate-or-go-back ok");
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&bad).unwrap();
    }

    /// AC4: the same room opens through two user routes (one
    /// with accented characters); cancelling the exit with
    /// pending work keeps the draft and restores editing focus.
    #[test]
    fn e101_same_room_two_routes_accented_cancel_restores_focus() {
        let base = scratch("e101-accent");
        let dir = base.join("sala áéí ñandú");
        fs::create_dir_all(dir.join("scenes")).unwrap();
        fs::write(
            dir.join("project.json"),
            r#"{"version":"0.1","name":"Área","scenes":["main"],"scene_assets":[],"active_scene":"main"}"#,
        )
        .unwrap();
        let scene = write_scene(&dir, "Sala", "main", 2, 3);
        // A second entity so selection/focus is observable.
        let mut doc: Value = serde_json::from_slice(&fs::read(&scene).unwrap()).unwrap();
        doc["entities"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"gem","name":"Gem","components":[{"type_id":"editor.Transform2D","values":{"translation":{"x":10,"y":20}}}]}));
        fs::write(&scene, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();

        let (_other_dir, other_scene) = project_fixture("e101-accent-other");
        let recents_path = base.join("recents.json");
        // Route 1: project directory. Route 2: the scene file.
        let by_dir = Studio::read_with(&entry(&dir).unwrap(), Some(&recents_path)).unwrap();
        let by_scene = Studio::read_with(&scene, None).unwrap();
        assert_eq!(by_dir.revision, by_scene.revision);
        assert_eq!(by_dir.logical_path, "scenes/main.scene.json");
        assert_eq!(by_scene.logical_path, by_dir.logical_path);
        assert_eq!(by_scene.root, dir);

        let mut state = by_dir;
        state.record_recent(&dir);
        assert_eq!(load_recents(&recents_path), vec![dir.clone()]);
        let (mut world, _) = studio_world(&dir, &scene, "floor", 2., 3.);
        world.spawn((
            SceneStableId("gem".into()),
            Transform::from_xyz(10., 20., 1.),
        ));
        state.dispatch(&mut world, Action::Next).unwrap();
        assert_eq!(state.selected, 1);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(11., 20.)));
        let rev0 = state.revision.clone();

        // Cancel the exit with pending work: first Esc arms
        // the ask and changes nothing.
        let err = state.dispatch(&mut world, Action::Quit).unwrap_err();
        assert!(err.contains("Unsaved"), "{err}");
        assert!(state.confirm_close);
        assert_eq!(state.selected, 1);
        assert_eq!(state.revision, rev0);
        assert!(draft_path_for(&scene).exists(), "draft checkable on disk");

        // Arm an open, cancel it: focus returns to the gem.
        state
            .dispatch(&mut world, Action::Open(_other_dir.clone()))
            .unwrap();
        assert!(state.pending_switch.is_some());
        state.dispatch(&mut world, Action::SwitchCancel).unwrap();
        assert_eq!(state.selected, 1);
        assert_eq!(state.position(), Some(Vec2::new(11., 20.)));
        assert_eq!(state.revision, rev0);
        // Editing continues on the restored selection.
        state.dispatch(&mut world, Action::Move(Vec2::Y)).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(11., 21.)));
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(11., 20.)));
        println!("e101-trace accented two-routes + cancel-focus ok");
        fs::remove_dir_all(&base).unwrap();
        fs::remove_dir_all(&_other_dir).unwrap();
        let _ = other_scene;
    }

    /// UI-C05 negative + INT-E1-01 focus: while help is open,
    /// canvas shortcuts (F5, arrows) never dispatch; closing
    /// help restores them (positive control).
    #[test]
    fn e101_help_blocks_canvas_shortcuts() {
        let (dir, scene) = project_fixture("e101-help");
        let mut state = Studio::read_with(&scene, None).unwrap();
        let (mut world, _) = studio_world(&dir, &scene, "floor", 2., 3.);
        state.dispatch(&mut world, Action::ToggleHelp).unwrap();
        assert!(state.help);
        let err = state
            .dispatch(&mut world, Action::Move(Vec2::X))
            .unwrap_err();
        assert!(err.contains("Close help"), "{err}");
        assert_eq!(state.position(), Some(Vec2::new(2., 3.)));
        assert!(!state.dirty);
        assert!(state.dispatch(&mut world, Action::Toggle).is_err());
        let err = state.dispatch(&mut world, Action::Quit).unwrap_err();
        assert_eq!(err, "Help closed");
        assert!(!state.help);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(3., 3.)));
        fs::remove_dir_all(&dir).unwrap();

        // Same gate through real key messages in the twin app.
        let (dir2, path2) = b02_scratch("e101-help-keys");
        let doc = b02_doc(&path2);
        let mut app = b02_studio_app(&doc, &path2);
        b02_tap_key(&mut app, KeyCode::F1);
        assert!(app.world().resource::<Studio>().help);
        let pos = app.world().resource::<Studio>().position();
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Edit, "F5 inert under help");
        b02_tap_key(&mut app, KeyCode::ArrowRight);
        assert_eq!(app.world().resource::<Studio>().position(), pos);
        b02_tap_key(&mut app, KeyCode::F1);
        assert!(!app.world().resource::<Studio>().help);
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Playing, "positive control");
        println!("e101-trace help gate ok");
        fs::remove_dir_all(&dir2).unwrap();
    }

    /// AC3 boundary: saving the outgoing scene and then
    /// failing to open a corrupt target leaves the (saved)
    /// active document cleanly in place, pending resolved.
    #[test]
    fn e101_switch_save_to_corrupt_scene_fails_cleanly() {
        let (dir_a, scene_a) = project_fixture("e101-corrupt-a");
        let (dir_b, scene_b) = project_fixture("e101-corrupt-b");
        fs::write(&scene_b, b"garbage{").unwrap();
        let mut state = Studio::read_with(&scene_a, None).unwrap();
        let (mut world, _) = studio_world(&dir_a, &scene_a, "floor", 2., 3.);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        state
            .dispatch(&mut world, Action::Open(dir_b.clone()))
            .unwrap();
        assert!(state.pending_switch.is_some());
        assert!(state.dispatch(&mut world, Action::SwitchSave).is_err());
        assert!(state.pending_switch.is_none(), "choice consumed");
        assert_eq!(state.scene_path, scene_a);
        assert!(!state.dirty, "outgoing scene was saved first");
        let a_saved = Studio::read_with(&scene_a, None).unwrap();
        assert_eq!(a_saved.position(), Some(Vec2::new(3., 3.)));
        println!("e101-trace corrupt-target switch-save clean failure ok");
        fs::remove_dir_all(&dir_a).unwrap();
        fs::remove_dir_all(&dir_b).unwrap();
    }

    // ─── TASK-818 (Studio E1-02) place/adjust tests ──────────
    // INT-E1-02 at dispatch level on the six-entity muelle
    // (player (-270,-116) stanley.png, goal, pickup_0, platform_0,
    // ground, fondo — prototype `source` order, frontmost first).
    // Live Wayland keyboard/pointer gestures, resolution/theme/
    // scale captures and a real screen reader stay NOT_RUN; the
    // dispatch twins (direct dispatch calls + device messages in
    // the headless app, the B02/E1-01 standard) are the evidence.

    fn e102_muelle(label: &str) -> (PathBuf, PathBuf) {
        let dir = scratch(label);
        fs::create_dir_all(dir.join("scenes")).unwrap();
        fs::create_dir_all(dir.join("resources")).unwrap();
        fs::write(
            dir.join("project.json"),
            r#"{"version":"0.1","name":"muelle","scenes":["main"],"scene_assets":[],"active_scene":"main"}"#,
        )
        .unwrap();
        let actor = |id: &str,
                     name: &str,
                     asset: &str,
                     x: f64,
                     y: f64,
                     visible: Option<bool>,
                     extra: Value| {
            let mut components = vec![
                json!({"type_id": "editor.Transform2D", "values": {"translation": {"x": x, "y": y}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}}),
                json!({"type_id": "editor.Sprite2D", "values": {"asset": asset, "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "anchor": "Center"}}),
            ];
            if let Some(v) = visible {
                components.push(json!({"type_id": "editor.Visible", "values": {"visible": v}}));
            }
            if !extra.is_null() {
                components.push(extra);
            }
            json!({"id": id, "name": name, "components": components})
        };
        let player = json!({"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}});
        let scene = json!({
            "version": "0.1", "scene_id": "main", "name": "El muelle de las boyas",
            "entities": [
                actor("player", "Stanley", "stanley.png", -270.0, -116.0, Some(true), player),
                actor("goal", "Puerta", "puerta.png", 270.0, -102.0, Some(true), Value::Null),
                actor("pickup_0", "Gema", "gema.png", -108.0, -56.0, Some(true), Value::Null),
                actor("platform_0", "Plataforma", "plataforma.png", -108.0, -96.0, Some(true), Value::Null),
                actor("ground", "Suelo", "suelo.png", 0.0, -160.0, Some(true), Value::Null),
                // No Visible component on purpose: exercises the
                // append path of the visibility toggle (UI-S05).
                actor("fondo", "Fondo", "fondo1.png", 0.0, 0.0, None, Value::Null),
            ]
        });
        let path = dir.join("scenes/main.scene.json");
        fs::write(&path, serde_json::to_vec_pretty(&scene).unwrap()).unwrap();
        (dir, path)
    }

    /// Minimal live world for muelle dispatch tests: one stamped
    /// sprite per envelope entity at its authored place/Z.
    fn e102_world(dir: &Path, scene: &Path, state: &Studio) -> World {
        let mut world = World::new();
        world.insert_resource(PlayMode::Edit);
        world.insert_resource(resolve_identity(scene, Some(dir), "Room", "main"));
        world.insert_resource(crate::room_camera::EditorViewState::default());
        let entities = state.json["entities"].as_array().unwrap();
        let count = entities.len().max(1) as f32;
        for (index, entity) in entities.iter().enumerate() {
            let id = entity["id"].as_str().unwrap().to_owned();
            let t = translation(entity).unwrap();
            let (x, y) = (
                t["x"].as_f64().unwrap() as f32,
                t["y"].as_f64().unwrap() as f32,
            );
            world.spawn((
                SceneStableId(id),
                Transform::from_xyz(x, y, -(index as f32) / count),
                Sprite::default(),
                Visibility::Inherited,
            ));
        }
        world
    }

    fn e102_live_z(world: &mut World, id: &str) -> f32 {
        let mut query = world.query::<(&SceneStableId, &Transform)>();
        query
            .iter(world)
            .find(|(s, _)| s.0 == id)
            .map(|(_, t)| t.translation.z)
            .unwrap_or(f32::NAN)
    }

    fn e102_live_visible(world: &mut World, id: &str) -> Option<Visibility> {
        let mut query = world.query::<(&SceneStableId, &Visibility)>();
        query.iter(world).find(|(s, _)| s.0 == id).map(|(_, v)| *v)
    }

    fn e102_doc_ids(state: &Studio) -> Vec<String> {
        state
            .doc
            .entities
            .iter()
            .map(|e| e.id.as_str().to_owned())
            .collect()
    }

    fn e102_env_ids(state: &Studio) -> Vec<String> {
        state.json["entities"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["id"].as_str().map(str::to_owned))
            .collect()
    }

    /// Type text into the native input path as device messages
    /// (one KeyboardInput per character, carrying `text` — the
    /// winit shape the editor buffer reads).
    fn e102_type(app: &mut App, text: &str) {
        use bevy::input::ButtonState;
        use bevy::input::keyboard::{Key, KeyboardInput};
        for ch in text.chars() {
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::KeyA,
                logical_key: Key::Character(ch.to_string().into()),
                state: ButtonState::Pressed,
                text: Some(ch.to_string().into()),
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        app.update();
    }

    #[test]
    fn e102_muelle_selection_numeric_undo_redo_reopen() {
        let (dir, scene) = e102_muelle("e102-muelle-select");
        let mut state = Studio::read_with(&scene, None).unwrap();
        let mut world = e102_world(&dir, &scene, &state);
        assert_eq!(e102_doc_ids(&state).len(), 6);
        assert_eq!(state.selected_id().as_deref(), Some("player"));

        // UI-S02/S03/S04/S11 at dispatch: every surface selects
        // by stable id; the inspector then shows that same
        // entity's id, texture, anchor and visibility.
        for (id, asset) in [
            ("player", "stanley.png"),
            ("goal", "puerta.png"),
            ("pickup_0", "gema.png"),
            ("platform_0", "plataforma.png"),
            ("ground", "suelo.png"),
            ("fondo", "fondo1.png"),
        ] {
            state
                .dispatch(&mut world, Action::Select(id.into()))
                .unwrap();
            assert_eq!(state.selected_id().as_deref(), Some(id));
            let text = state.inspector_text();
            assert!(text.contains(&format!("({id})")), "{text}");
            assert!(text.contains(asset), "{text}");
            assert!(text.contains("Center"), "{text}");
        }

        // AC2 + UI-S10: typed X -270 -> -254 keeps Y, one
        // transaction, undo/redo restore BOTH coordinates.
        state
            .dispatch(&mut world, Action::Select("player".into()))
            .unwrap();
        assert_eq!(state.position(), Some(Vec2::new(-270.0, -116.0)));
        let inspector = state.inspector_text();
        assert!(inspector.contains("X -270.0 Y -116.0"), "{inspector}");
        assert!(inspector.contains("Sin clip vinculado"), "{inspector}");
        let log_before = state.service.change_sets().history().get_log_size();
        state
            .dispatch(
                &mut world,
                Action::SetAxis {
                    entity_id: "player".into(),
                    axis: Axis::X,
                    value: -254.0,
                },
            )
            .unwrap();
        assert_eq!(state.position(), Some(Vec2::new(-254.0, -116.0)));
        assert_eq!(
            state.doc_position("player"),
            Some(Vec2::new(-254.0, -116.0))
        );
        assert_eq!(
            state.service.change_sets().history().get_log_size(),
            log_before + 1,
            "one typed field = one history unit"
        );

        // REF-XJ1: give pickup_0 the player's visible name; the
        // selection still follows ids, never the label.
        state
            .confirm_commands(
                "rename pickup_0 to Stanley",
                vec![Command::RenameEntity {
                    entity_id: editor_model::ids::StableId::new("pickup_0".to_owned()),
                    old_name: None,
                    new_name: "Stanley".into(),
                }],
            )
            .unwrap();
        state.sync_translations_from_doc();
        state
            .dispatch(&mut world, Action::Select("player".into()))
            .unwrap();
        assert!(state.inspector_text().contains("(player)"));
        state
            .dispatch(&mut world, Action::Select("pickup_0".into()))
            .unwrap();
        let renamed = state.inspector_text();
        assert!(renamed.contains("Stanley (pickup_0)"), "{renamed}");

        // Undo rename, undo typed X, redo typed X (both coords
        // verified at every step), then save + reopen (AC2).
        state.dispatch(&mut world, Action::Undo).unwrap();
        state
            .dispatch(&mut world, Action::Select("player".into()))
            .unwrap();
        assert_eq!(state.position(), Some(Vec2::new(-254.0, -116.0)));
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(-270.0, -116.0)), "undo X");
        assert_eq!(
            state.doc_position("player"),
            Some(Vec2::new(-270.0, -116.0))
        );
        state.dispatch(&mut world, Action::Redo).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(-254.0, -116.0)), "redo X");
        state.dispatch(&mut world, Action::Save).unwrap();
        let reopened = Studio::read_with(&scene, None).unwrap();
        assert_eq!(reopened.position(), Some(Vec2::new(-254.0, -116.0)));
        assert_eq!(
            reopened.doc_position("player"),
            Some(Vec2::new(-254.0, -116.0))
        );
        println!("e102-trace muelle select+X undo/redo/reopen ok");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn e102_stanley_preview_preserves_clean_scene_and_prior_draft() {
        let (dir, scene) = e102_muelle("e102-preview");
        // Imported scenes may spell coordinates as integers, not f32 values.
        let mut saved: Value = serde_json::from_slice(&fs::read(&scene).unwrap()).unwrap();
        saved["entities"][0]["components"][0]["values"]["translation"] =
            json!({"x": -270, "y": -116, "custom": true});
        let bytes = serde_json::to_vec(&saved).unwrap();
        fs::write(&scene, &bytes).unwrap();
        let mut state = Studio::read_with(&scene, None).unwrap();
        let (mut world, player) = studio_world(&dir, &scene, "player", -270., -116.);
        let draft = draft_path_for(&scene);
        let preview = |state: &mut Studio, world: &mut World| {
            state
                .dispatch(world, Action::BeginGesture("player".into()))
                .unwrap();
            state.dispatch(world, Action::DragTo(Vec2::ZERO)).unwrap();
            assert_eq!(view_position(world, player), (0., 0.));
        };

        preview(&mut state, &mut world);
        assert!(!draft.exists());
        state.dispatch(&mut world, Action::Quit).unwrap_err();
        assert_eq!(view_position(&world, player), (-270., -116.));
        assert_eq!(state.json, saved);
        assert!(!state.dirty && !state.can_undo() && !draft.exists());

        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        let before = fs::read(&draft).unwrap();
        let edited = state.json.clone();
        preview(&mut state, &mut world);
        state.dispatch(&mut world, Action::CancelGesture).unwrap();
        assert_eq!(state.json, edited);
        assert!(state.dirty);
        assert_eq!(view_position(&world, player), (-269., -116.));
        assert_eq!(fs::read(&draft).unwrap(), before);
        assert_eq!(fs::read(&scene).unwrap(), bytes);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn e102_clean_undo_removes_only_own_draft() {
        let (dir, scene) = e102_muelle("e102-clean-undo");
        let mut state = Studio::read_with(&scene, None).unwrap();
        let mut world = e102_world(&dir, &scene, &state);
        let draft = draft_path_for(&scene);
        let bytes = fs::read(&scene).unwrap();
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        assert!(draft.exists());
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert!(!state.dirty);
        assert!(!draft.exists());
        let reopened = Studio::read_with(&scene, None).unwrap();
        assert!(reopened.pending_draft.is_none());

        state.dispatch(&mut world, Action::Redo).unwrap();
        let mut external = fs::read(&draft).unwrap();
        external.push(b' ');
        fs::write(&draft, &external).unwrap();
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert!(!state.dirty);
        assert_eq!(fs::read(&draft).unwrap(), external);
        assert_eq!(fs::read(&scene).unwrap(), bytes);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn e102_pending_draft_survives_local_edits_and_rejects_stale_actions() {
        let (dir, scene) = e102_muelle("e102-pending-draft");
        let mut state = Studio::read_with(&scene, None).unwrap();
        let mut world = e102_world(&dir, &scene, &state);
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        let draft = draft_path_for(&scene);
        let mut original = fs::read(&draft).unwrap();
        let mut reopened = Studio::read_with(&scene, None).unwrap();
        let mut world = e102_world(&dir, &scene, &reopened);

        reopened
            .dispatch(&mut world, Action::Move(Vec2::Y))
            .unwrap();
        assert!(reopened.dispatch(&mut world, Action::RecoverDraft).is_err());
        assert_eq!(reopened.position(), Some(Vec2::new(-270., -115.)));
        reopened.dispatch(&mut world, Action::Undo).unwrap();
        assert_eq!(fs::read(&draft).unwrap(), original);

        original.push(b' ');
        fs::write(&draft, &original).unwrap();
        assert!(reopened.dispatch(&mut world, Action::RecoverDraft).is_err());
        assert!(reopened.dispatch(&mut world, Action::DiscardDraft).is_err());
        assert_eq!(reopened.position(), Some(Vec2::new(-270., -116.)));
        assert_eq!(fs::read(&draft).unwrap(), original);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn e102_arrows_and_drag_are_reversible() {
        let (dir, scene) = e102_muelle("e102-muelle-move");
        let mut state = Studio::read_with(&scene, None).unwrap();
        let mut world = e102_world(&dir, &scene, &state);
        state
            .dispatch(&mut world, Action::Select("player".into()))
            .unwrap();

        // UI-S09 from (-270,-116): Right (+1), Shift+Right (+10),
        // Up (+1) lands exactly on (-259,-115).
        state.dispatch(&mut world, Action::Move(Vec2::X)).unwrap();
        state
            .dispatch(&mut world, Action::Move(Vec2::new(10.0, 0.0)))
            .unwrap();
        state.dispatch(&mut world, Action::Move(Vec2::Y)).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(-259.0, -115.0)));
        // Undos replay in reverse: Up, then Shift+Right, then Right.
        for expected in [(-259.0, -116.0), (-269.0, -116.0), (-270.0, -116.0)] {
            state.dispatch(&mut world, Action::Undo).unwrap();
            assert_eq!(state.position(), Some(Vec2::new(expected.0, expected.1)));
        }

        // UI-S08/AC5: a cancelled drag restores the start and
        // records nothing; a confirmed drag is ONE undo step.
        let log_before = state.service.change_sets().history().get_log_size();
        state
            .dispatch(&mut world, Action::BeginGesture("player".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(-200.0, -50.0)))
            .unwrap();
        assert_eq!(state.position(), Some(Vec2::new(-200.0, -50.0)), "preview");
        assert_eq!(
            state.doc_position("player"),
            Some(Vec2::new(-270.0, -116.0))
        );
        state.dispatch(&mut world, Action::CancelGesture).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(-270.0, -116.0)));
        assert_eq!(
            state.service.change_sets().history().get_log_size(),
            log_before
        );

        state
            .dispatch(&mut world, Action::BeginGesture("player".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::DragTo(Vec2::new(-254.0, -116.0)))
            .unwrap();
        state.dispatch(&mut world, Action::ConfirmGesture).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(-254.0, -116.0)));
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert_eq!(
            state.position(),
            Some(Vec2::new(-270.0, -116.0)),
            "one undo reverts whole drag"
        );
        state.dispatch(&mut world, Action::Redo).unwrap();
        assert_eq!(state.position(), Some(Vec2::new(-254.0, -116.0)));
        println!("e102-trace arrows+drag reversible ok");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn e102_drop_png_places_with_basic_collision() {
        use base64::Engine;
        let (dir, scene) = e102_muelle("e102-muelle-drop");
        let mut state = Studio::read_with(&scene, None).unwrap();
        let mut world = e102_world(&dir, &scene, &state);
        // Tiny PNG fixture (same bytes as the room_camera
        // native-sprite tests): its IHDR size gives the
        // placement collider halves.
        let png = base64::engine::general_purpose::STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAYAAAB/qH1jAAAAFUlEQVR4nGP4z8DwHxkzQMB/GIMBAN5DCfe54cERAAAAAElFTkSuQmCC")
            .unwrap();
        let (expected_w, expected_h) = png_size(&png).expect("fixture PNG has an IHDR");
        let dropped = dir.join("resources/nueva.png");
        fs::write(&dropped, &png).unwrap();

        // Non-PNG drops never place (open behavior is input's).
        let err = state
            .dispatch(
                &mut world,
                Action::PlaceFile(dir.join("project.json"), Vec2::ZERO),
            )
            .unwrap_err();
        assert!(err.contains("not a PNG"), "{err}");
        assert_eq!(e102_doc_ids(&state).len(), 6);

        state
            .dispatch(
                &mut world,
                Action::PlaceFile(dropped.clone(), Vec2::new(10.0, 20.0)),
            )
            .unwrap();
        assert_eq!(state.selected_id().as_deref(), Some("drop_nueva"));
        assert_eq!(e102_doc_ids(&state).len(), 7);
        assert_eq!(e102_env_ids(&state).len(), 7);
        assert_eq!(
            state.doc_position("drop_nueva"),
            Some(Vec2::new(10.0, 20.0))
        );
        let collider = state
            .doc
            .entities
            .iter()
            .find(|e| e.id.as_str() == "drop_nueva")
            .and_then(|e| {
                e.components
                    .iter()
                    .find(|c| c.type_id.as_str() == "game.PlatformCollider")
            })
            .expect("basic collision born with the placement");
        assert_eq!(
            collider.values["half_width"],
            json!(expected_w as f32 * 0.5)
        );
        assert_eq!(
            collider.values["half_height"],
            json!(expected_h as f32 * 0.5)
        );
        // Live world: spawned through the loader route with its
        // collider component attached.
        let mut query = world.query::<(&SceneStableId, &PlatformCollider)>();
        assert!(query.iter(&world).any(|(id, _)| id.0 == "drop_nueva"));

        state.dispatch(&mut world, Action::Save).unwrap();
        let reopened = Studio::read_with(&scene, None).unwrap();
        assert_eq!(e102_env_ids(&reopened).len(), 7);
        assert!(e102_doc_ids(&reopened).contains(&"drop_nueva".to_owned()));
        let saved = reopened.json["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == "drop_nueva")
            .expect("placed entity persisted");
        assert_eq!(
            saved.pointer("/components/1/values/asset"),
            Some(&json!("nueva.png"))
        );
        assert!(
            saved["components"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["type_id"] == "game.PlatformCollider")
        );

        // Undo placement removes it everywhere; redo restores.
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert_eq!(e102_doc_ids(&state).len(), 6);
        assert_eq!(e102_env_ids(&state).len(), 6);
        assert!(e102_live_z(&mut world, "drop_nueva").is_nan());
        state.dispatch(&mut world, Action::Redo).unwrap();
        assert!(e102_doc_ids(&state).contains(&"drop_nueva".to_owned()));
        assert!(e102_env_ids(&state).contains(&"drop_nueva".to_owned()));

        // AddCollisionSelected on an entity without one (the
        // collider half comes from its live quad), then refused.
        state
            .dispatch(&mut world, Action::Select("ground".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::AddCollisionSelected)
            .unwrap();
        let ground = state
            .doc
            .entities
            .iter()
            .find(|e| e.id.as_str() == "ground")
            .unwrap();
        assert!(
            ground
                .components
                .iter()
                .any(|c| c.type_id.as_str() == "game.PlatformCollider")
        );
        let err = state
            .dispatch(&mut world, Action::AddCollisionSelected)
            .unwrap_err();
        assert!(err.contains("already present"), "{err}");
        println!("e102-trace drop png + collision ok");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn e102_visibility_toggle_and_hidden_pick_guard() {
        let (dir, scene) = e102_muelle("e102-muelle-vis");
        let mut state = Studio::read_with(&scene, None).unwrap();
        let mut world = e102_world(&dir, &scene, &state);

        // Authored-component path: one shared transaction.
        state
            .dispatch(&mut world, Action::Select("player".into()))
            .unwrap();
        assert!(state.inspector_text().contains("Visible"));
        state
            .dispatch(&mut world, Action::ToggleVisibility)
            .unwrap();
        assert!(!state.doc_visible("player"));
        assert!(!envelope_visible(state.selected_entity().unwrap()));
        assert_eq!(
            e102_live_visible(&mut world, "player"),
            Some(Visibility::Hidden)
        );
        assert!(state.inspector_text().contains("Hidden"));
        // UI-S05: hidden cannot be grabbed; showing restores.
        let err = state
            .dispatch(&mut world, Action::BeginGesture("player".into()))
            .unwrap_err();
        assert!(err.contains("hidden"), "{err}");
        state.dispatch(&mut world, Action::Undo).unwrap();
        assert!(state.doc_visible("player"));
        assert_eq!(
            e102_live_visible(&mut world, "player"),
            Some(Visibility::Inherited)
        );
        state
            .dispatch(&mut world, Action::BeginGesture("player".into()))
            .unwrap();
        state.dispatch(&mut world, Action::CancelGesture).unwrap();

        // Component-less path (fondo): appended directly, the
        // history log does not grow for this flip.
        let log_before = state.service.change_sets().history().get_log_size();
        state
            .dispatch(&mut world, Action::Select("fondo".into()))
            .unwrap();
        state
            .dispatch(&mut world, Action::ToggleVisibility)
            .unwrap();
        assert!(!state.doc_visible("fondo"));
        assert_eq!(
            state.service.change_sets().history().get_log_size(),
            log_before
        );
        let fondo = state.json["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == "fondo")
            .unwrap();
        assert!(!envelope_visible(fondo));
        assert_eq!(
            e102_live_visible(&mut world, "fondo"),
            Some(Visibility::Hidden)
        );
        state
            .dispatch(&mut world, Action::ToggleVisibility)
            .unwrap();
        assert!(state.doc_visible("fondo"));
        println!("e102-trace visibility ok");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn e102_draw_order_raise_lower_and_bounds() {
        let (dir, scene) = e102_muelle("e102-muelle-order");
        let mut state = Studio::read_with(&scene, None).unwrap();
        let mut world = e102_world(&dir, &scene, &state);

        state
            .dispatch(&mut world, Action::Select("pickup_0".into()))
            .unwrap();
        state.dispatch(&mut world, Action::RaiseDraw).unwrap();
        assert_eq!(e102_doc_ids(&state)[..3], ["player", "pickup_0", "goal"]);
        assert_eq!(e102_env_ids(&state)[..3], ["player", "pickup_0", "goal"]);
        assert_eq!(state.selected_id().as_deref(), Some("pickup_0"));
        assert!((e102_live_z(&mut world, "pickup_0") - (-1.0 / 6.0)).abs() < 1e-6);
        assert!((e102_live_z(&mut world, "goal") - (-2.0 / 6.0)).abs() < 1e-6);
        // AC4 negative (interpretation recorded in the task
        // evidence): raising the gem in front does not hide or
        // lose the player — still visible and selectable by id.
        assert!(state.doc_visible("player"));
        state
            .dispatch(&mut world, Action::Select("player".into()))
            .unwrap();
        assert_eq!(state.selected_id().as_deref(), Some("player"));

        // Bounds are refused, never wrapped or clamped silently.
        let err = state.dispatch(&mut world, Action::RaiseDraw).unwrap_err();
        assert!(err.contains("frontmost"), "{err}");
        state
            .dispatch(&mut world, Action::Select("fondo".into()))
            .unwrap();
        let err = state.dispatch(&mut world, Action::LowerDraw).unwrap_err();
        assert!(err.contains("backmost"), "{err}");

        state
            .dispatch(&mut world, Action::Select("pickup_0".into()))
            .unwrap();
        state.dispatch(&mut world, Action::LowerDraw).unwrap();
        state.dispatch(&mut world, Action::LowerDraw).unwrap();
        assert_eq!(e102_doc_ids(&state)[3], "pickup_0");
        state.dispatch(&mut world, Action::Save).unwrap();
        let reopened = Studio::read_with(&scene, None).unwrap();
        assert_eq!(e102_doc_ids(&reopened), e102_doc_ids(&state));
        assert_eq!(e102_env_ids(&reopened), e102_env_ids(&state));
        println!("e102-trace draw order ok");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn e102_field_edit_gate_clamp_and_cancel_twin() {
        let (dir, path) = b02_scratch("e102-edit-twin");
        let doc = b02_doc(&path);
        let mut app = b02_studio_app(&doc, &path);
        assert_eq!(b02_counts(&mut app), (35, 5, 3)); // 35 = TASK-818's 33 + TASK-819 Keep/Discard tweaks

        // F7 opens the X edit; typed text goes only to the
        // buffer; arrows are inert while it is open (AC4).
        b02_tap_key(&mut app, KeyCode::F7);
        assert!(app.world().resource::<Studio>().field_edit.is_some());
        e102_type(&mut app, "-254");
        {
            let studio = app.world().resource::<Studio>();
            assert_eq!(studio.field_edit.as_ref().unwrap().buffer, "-254");
            assert_eq!(studio.position(), Some(Vec2::ZERO));
        }
        b02_tap_key(&mut app, KeyCode::ArrowRight);
        assert_eq!(
            app.world().resource::<Studio>().position(),
            Some(Vec2::ZERO)
        );
        b02_tap_key(&mut app, KeyCode::Enter);
        {
            let studio = app.world().resource::<Studio>();
            assert!(studio.field_edit.is_none());
            assert_eq!(studio.position(), Some(Vec2::new(-254.0, 0.0)));
        }
        // AC5: committing changed no chrome counts (the tree is
        // not rebuilt by a typed commit).
        assert_eq!(b02_counts(&mut app), (35, 5, 3));

        // Tab commits X and advances to Y (UI-C06 partial); a
        // typed 999 clamps to the ±192 reference limit.
        b02_tap_key(&mut app, KeyCode::F7);
        e102_type(&mut app, "10");
        b02_tap_key(&mut app, KeyCode::Tab);
        {
            let studio = app.world().resource::<Studio>();
            assert_eq!(studio.position(), Some(Vec2::new(10.0, 0.0)));
            assert_eq!(studio.field_edit.as_ref().map(|e| e.axis), Some(Axis::Y));
        }
        e102_type(&mut app, "999");
        b02_tap_key(&mut app, KeyCode::Enter);
        {
            let studio = app.world().resource::<Studio>();
            assert_eq!(studio.position(), Some(Vec2::new(10.0, 192.0)));
            assert!(studio.status.contains("Clamped"), "{}", studio.status);
        }

        // Invalid input stays in the edit; Esc cancels cleanly.
        b02_tap_key(&mut app, KeyCode::F7);
        e102_type(&mut app, "x");
        b02_tap_key(&mut app, KeyCode::Enter);
        {
            let studio = app.world().resource::<Studio>();
            assert!(studio.field_edit.is_some(), "invalid keeps editing");
            assert!(studio.status.contains("Invalid"), "{}", studio.status);
        }
        b02_tap_key(&mut app, KeyCode::Escape);
        {
            let studio = app.world().resource::<Studio>();
            assert!(studio.field_edit.is_none());
            assert_eq!(studio.position(), Some(Vec2::new(10.0, 192.0)));
        }

        // View keys (UI-C09/C10/C11 dispatch): G grid, F fit,
        // + zoom relative to the fit.
        b02_tap_key(&mut app, KeyCode::KeyG);
        assert!(
            app.world()
                .resource::<crate::room_camera::EditorViewState>()
                .grid
        );
        b02_tap_key(&mut app, KeyCode::Equal);
        {
            let view = app
                .world()
                .resource::<crate::room_camera::EditorViewState>();
            assert!(view.manual && (view.zoom - 1.25).abs() < 1e-6);
        }
        b02_tap_key(&mut app, KeyCode::KeyF);
        {
            let view = app
                .world()
                .resource::<crate::room_camera::EditorViewState>();
            assert!(
                !view.manual && view.grid,
                "fit restores framing, keeps grid pref"
            );
        }
        // Alt+ArrowRight pans the view (UI-C09 dispatch path)
        // without moving the entity.
        let pos_before_pan = app.world().resource::<Studio>().position();
        b02_key_event(&mut app, KeyCode::AltLeft, true);
        b02_key_event(&mut app, KeyCode::ArrowRight, true);
        app.update();
        b02_key_event(&mut app, KeyCode::ArrowRight, false);
        b02_key_event(&mut app, KeyCode::AltLeft, false);
        {
            let view = app
                .world()
                .resource::<crate::room_camera::EditorViewState>();
            assert!(view.manual && view.pan == Vec2::new(10.0, 0.0), "{view:?}");
            assert_eq!(app.world().resource::<Studio>().position(), pos_before_pan);
        }
        println!("e102-trace field edit twin ok");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn e102_view_and_selection_restore_across_documents() {
        let dir = scratch("e102-restore");
        fs::create_dir_all(dir.join("scenes")).unwrap();
        fs::write(
            dir.join("project.json"),
            r#"{"version":"0.1","name":"restore","scenes":["a","b"],"scene_assets":[],"active_scene":"a"}"#,
        )
        .unwrap();
        let actor = |id: &str, name: &str, x: f64, y: f64, extra: Value| {
            let mut components = vec![
                json!({"type_id": "editor.Transform2D", "values": {"translation": {"x": x, "y": y}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}}),
            ];
            if !extra.is_null() {
                components.push(extra);
            }
            json!({"id": id, "name": name, "components": components})
        };
        let player = json!({"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}});
        let scene_a = dir.join("scenes/a.scene.json");
        let scene_b = dir.join("scenes/b.scene.json");
        fs::write(&scene_a, serde_json::to_vec_pretty(&json!({
            "version": "0.1", "scene_id": "a", "name": "A",
            "entities": [actor("player", "Stanley", -270.0, -116.0, player.clone()), actor("pickup_0", "Gema", -108.0, -56.0, Value::Null)]
        })).unwrap()).unwrap();
        fs::write(&scene_b, serde_json::to_vec_pretty(&json!({
            "version": "0.1", "scene_id": "b", "name": "B",
            "entities": [actor("player", "Stanley", 0.0, 0.0, player), actor("goal", "Puerta", 270.0, -102.0, Value::Null)]
        })).unwrap()).unwrap();

        let mut state = Studio::read_with(&scene_a, None).unwrap();
        let mut world = e102_world(&dir, &scene_a, &state);
        state
            .dispatch(&mut world, Action::Select("pickup_0".into()))
            .unwrap();
        state.dispatch(&mut world, Action::ZoomIn).unwrap();
        state
            .dispatch(&mut world, Action::PanBy(Vec2::new(5.0, -3.0)))
            .unwrap();
        state.dispatch(&mut world, Action::ToggleGrid).unwrap();

        // First visit to B starts from the auto-fit default.
        // (Opening the project dir names its active scene A, so
        // the switch targets B's scene file directly.)
        state
            .dispatch(&mut world, Action::Open(scene_b.clone()))
            .unwrap();
        assert_eq!(state.scene_path, scene_b);
        assert_eq!(state.selected_id().as_deref(), Some("player"));
        {
            let view = world.resource::<crate::room_camera::EditorViewState>();
            assert!(
                !view.manual && !view.grid && view.zoom == 1.0,
                "first visit B: {view:?}"
            );
        }
        state.dispatch(&mut world, Action::ZoomOut).unwrap();

        // Back in A: selection (by id), zoom, pan and grid are
        // exactly where they were left (AC3/REF-XD1/UI-C08).
        state
            .dispatch(&mut world, Action::Open(scene_a.clone()))
            .unwrap();
        assert_eq!(state.scene_path, scene_a);
        assert_eq!(state.selected_id().as_deref(), Some("pickup_0"));
        {
            let view = world.resource::<crate::room_camera::EditorViewState>();
            assert!(view.manual && view.grid, "{view:?}");
            assert_eq!(view.pan, Vec2::new(5.0, -3.0));
            assert!((view.zoom - 1.25).abs() < 1e-6, "zoom {}", view.zoom);
        }
        println!("e102-trace view restore ok");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn e102_panel_block_and_png_size_helpers() {
        // AC4 negative, pure half (the input wiring is covered
        // by the twin field-edit test's blocked arrows).
        assert!(ui::canvas_blocked_by_panel(true, false));
        assert!(
            !ui::canvas_blocked_by_panel(true, true),
            "active drag keeps capture"
        );
        assert!(!ui::canvas_blocked_by_panel(false, false));
        // Placement sizing parses only a real IHDR header.
        assert_eq!(
            png_size(&[
                0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D',
                b'R', 0, 0, 0, 4, 0, 0, 0, 2
            ]),
            Some((4, 2))
        );
        assert_eq!(png_size(b"not a png at all........"), None);
        assert_eq!(png_size(&[0x89, b'P', b'N', b'G']), None);
        println!("e102-trace helpers ok");
    }
    // ─── TASK-819 (Studio E1-03) Play/Stop tests ─────────────
    // INT-E1-03 at dispatch level on the B02 headless twin:
    // F5 starts exactly one session and the same tape
    // reproduces the same first steps; Stop restores
    // position/score/pickups while selection, camera framing
    // and the interruption draft survive, and Undo touches
    // only authoring; a dialog/gesture/pending-switch blocks
    // F5 and held/repeated F5 never duplicates the toggle;
    // only a policy-eligible runtime tweak explicitly chosen
    // after Stop is kept, as one undoable authoring op. Live
    // Wayland keyboard/pointer/focus stays NOT_RUN.

    fn e103_scratch(label: &str, tunable_speed: bool) -> (PathBuf, PathBuf) {
        let dir = scratch(label);
        let actor = |id: &str, name: &str, x: f64, y: f64, extra: Value| {
            let mut entity = json!({"id": id, "name": name, "components": [
                {"type_id": "editor.Transform2D", "values": {"translation": {"x": x, "y": y}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0}, "anchor": "Center"}},
            ]});
            if !extra.is_null() {
                entity["components"].as_array_mut().unwrap().push(extra);
            }
            entity
        };
        let player = json!({"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}});
        let scene = json!({
            "version": "0.1", "scene_id": "room", "name": "Room",
            "entities": [
                actor("p", "Player", 0.0, 0.0, player),
                actor("c", "Pickup", 12.0, 0.0, Value::Null),
                actor("d1", "Decoy1", 400.0, 300.0, Value::Null),
            ]
        });
        let path = dir.join("room.scene.json");
        fs::write(&path, scene.to_string()).unwrap();
        if tunable_speed {
            fs::create_dir_all(dir.join("schemas")).unwrap();
            fs::write(
                dir.join("schemas/game.PlayerController.schema.json"),
                r#"{"type_id":"game.PlayerController","display_name":"Player Controller","apply_back":"tunable","fields":[]}"#,
            )
            .unwrap();
        }
        (dir, path)
    }

    fn e103_studio(app: &App) -> &Studio {
        app.world().resource::<Studio>()
    }

    fn e103_dispatch(app: &mut App, action: Action) {
        app.world_mut().resource_mut::<Studio>().next = Some(action);
        app.update();
    }

    fn e103_pickups(app: &mut App) -> usize {
        app.world_mut()
            .query::<&gameplay_runtime::Pickup>()
            .iter(app.world())
            .count()
    }

    fn e103_set_speed(app: &mut App, id: &str, speed: f32) {
        let world = app.world_mut();
        let mut query = world.query::<(&SceneStableId, &mut PlayerController)>();
        for (stable, mut player) in query.iter_mut(world) {
            if stable.0 == id {
                player.speed = speed;
            }
        }
    }

    fn e103_speed(app: &App) -> f32 {
        let studio = e103_studio(app);
        let entity = studio.json["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == "p")
            .unwrap();
        entity["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["type_id"] == "game.PlayerController")
            .unwrap()["values"]["speed"]
            .as_f64()
            .unwrap() as f32
    }

    fn e103_camera(app: &mut App) -> Vec3 {
        let world = app.world_mut();
        let mut query = world.query::<(&Camera2d, &Transform)>();
        query.iter(world).next().unwrap().1.translation
    }

    /// The headless twin spawns this platform-less fixture
    /// without the `SceneStableId` stamp the production
    /// spawner inserts after the first Play rebuild (the
    /// platform-body seeding that stamps early-returns here).
    /// Stamp the player the way production does so gesture
    /// preview paths run; this is setup, not the act tested.
    fn e103_stamp_player(app: &mut App) {
        let world = app.world_mut();
        let mut query = world.query_filtered::<Entity, With<PlayerController>>();
        let player = query.iter(world).next().expect("player entity");
        world
            .entity_mut(player)
            .insert(SceneStableId("p".to_owned()));
    }

    fn e103_tape() -> Vec<TickInput> {
        let right = |r: bool| TickInput {
            left: false,
            right: r,
            jump: false,
        };
        vec![
            right(true),
            right(true),
            TickInput {
                left: false,
                right: false,
                jump: true,
            },
            right(false),
            right(true),
            right(true),
        ]
    }

    fn e103_drive_tape(app: &mut App) -> Vec<(u64, f32, f32, u32)> {
        e103_tape()
            .into_iter()
            .map(|input| {
                drive_headless_tick(app, input);
                let state = app.world().resource::<MatchState>();
                let (x, y) = player_position_in_world(app.world()).unwrap();
                (state.tick, x, y, state.score)
            })
            .collect()
    }

    /// AC1: one F5 starts one session (tick still 0, session
    /// counter +1), and replaying the same tape after Stop
    /// reproduces the same first steps tick by tick.
    #[test]
    fn e103_f5_starts_one_session_and_replays_same_tape() {
        let (dir, path) = e103_scratch("e103-replay", false);
        let doc = b02_doc(&path);
        let mut app = b02_studio_app(&doc, &path);
        assert_eq!(b02_mode(&app), PlayMode::Edit);
        assert_eq!(e103_studio(&app).play_sessions, 0);

        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Playing);
        assert_eq!(e103_studio(&app).play_sessions, 1, "exactly one session");
        assert_eq!(b02_tick(&app), 0, "no phantom tick on enter");
        let first = e103_drive_tape(&mut app);
        assert!(
            first.iter().any(|(_, _, _, score)| *score == 1),
            "{first:?}"
        );
        let tape_len = e103_tape().len() as u64;
        assert_eq!(first.last().unwrap().0, tape_len);

        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Edit);
        assert_eq!(b02_tick(&app), 0, "Stop reset the run");
        assert_eq!(app.world().resource::<MatchState>().score, 0);

        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(e103_studio(&app).play_sessions, 2);
        let second = e103_drive_tape(&mut app);
        assert_eq!(first, second, "same tape, same first steps");
        println!("e103-trace replay identical {second:?}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// AC2: Stop restores position, score and pickups;
    /// selection, camera framing, dirty draft and history
    /// survive untouched; Undo afterwards affects only the
    /// last authoring operation. AC3 (second half): a
    /// mid-play world mutation alters no file or history.
    #[test]
    fn e103_stop_restores_and_keeps_authoring_selection_draft_camera() {
        let (dir, path) = e103_scratch("e103-stop", false);
        let doc = b02_doc(&path);
        let mut app = b02_studio_app(&doc, &path);
        // The twin spawns no camera; add the minimal one the
        // follow system frames (setup, not the act tested).
        app.world_mut()
            .spawn((Camera2d, Transform::from_xyz(7., 8., 0.)));
        let scene_file = path.clone();
        let file_before = fs::read(&scene_file).unwrap();

        // One authoring move (dirty + draft + one history group).
        b02_tap_key(&mut app, KeyCode::ArrowRight);
        assert_eq!(e103_studio(&app).position(), Some(Vec2::new(1., 0.)));
        assert!(e103_studio(&app).dirty);
        assert!(draft_path_for(&scene_file).exists(), "draft autosaved");
        let draft_before = fs::read(draft_path_for(&scene_file)).unwrap();
        let history_before = e103_studio(&app)
            .service
            .change_sets()
            .history()
            .get_log_size();
        assert_eq!(history_before, 2, "one move group of two ops");
        // Selection onto the second entity, camera framed in Edit.
        b02_tap_key(&mut app, KeyCode::Tab);
        app.update();
        let (selected_before, json_before, revision_before) = {
            let s = e103_studio(&app);
            (s.selected, s.json.clone(), s.revision.clone())
        };
        let camera_before = e103_camera(&mut app);

        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Playing);
        let _ = e103_drive_tape(&mut app);
        assert_ne!(
            e103_camera(&mut app),
            camera_before,
            "camera followed the play session"
        );
        assert_eq!(
            app.world().resource::<MatchState>().score,
            1,
            "pickup taken"
        );
        assert_eq!(e103_pickups(&mut app), 0);
        // A modification in execution: shove the player in the
        // live world only, and retune its controller live.
        {
            let world = app.world_mut();
            let mut query = world.query::<(&SceneStableId, &mut Transform)>();
            for (stable, mut transform) in query.iter_mut(world) {
                if stable.0 == "p" {
                    transform.translation.x += 500.0;
                }
            }
        }
        e103_set_speed(&mut app, "p", 999.0);
        assert!(player_position_in_world(app.world()).unwrap().0 > 400.0);

        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Edit);
        app.update();
        app.update();

        let state = app.world().resource::<MatchState>();
        assert_eq!(state.tick, 0, "tick restored");
        assert_eq!(state.score, 0, "score restored");
        assert_eq!(e103_pickups(&mut app), 1, "pickup (inventory) restored");
        assert_eq!(
            player_position_in_world(app.world()),
            Some((1.0, 0.0)),
            "position restored to the authoring working copy"
        );
        assert_eq!(e103_camera(&mut app), camera_before, "editor framing kept");
        {
            let s = e103_studio(&app);
            assert_eq!(s.selected, selected_before, "selection kept");
            assert_eq!(s.json, json_before, "authoring envelope kept");
            assert_eq!(s.revision, revision_before);
            assert!(s.dirty, "unsaved authoring work kept");
            assert_eq!(
                s.service.change_sets().history().get_log_size(),
                history_before,
                "play + stop recorded no history"
            );
            assert!(!s.pending_deltas.is_empty(), "runtime deltas harvested");
        }
        assert_eq!(
            fs::read(&scene_file).unwrap(),
            file_before,
            "no file written"
        );
        assert_eq!(
            fs::read(draft_path_for(&scene_file)).unwrap(),
            draft_before,
            "draft untouched by play/stop"
        );

        // Undo affects only the last authoring operation.
        e103_dispatch(&mut app, Action::Undo);
        assert_eq!(e103_studio(&app).position_of("p"), Some(Vec2::new(0., 0.)));
        assert!(!e103_studio(&app).dirty);
        let status_after_undo = e103_studio(&app).status.clone();
        e103_dispatch(&mut app, Action::Undo);
        assert_eq!(
            e103_studio(&app).position_of("p"),
            Some(Vec2::new(0., 0.)),
            "second undo is a refusal, not a play-state rewind"
        );
        assert_ne!(e103_studio(&app).status, status_after_undo);
        assert!(
            !e103_studio(&app).can_undo(),
            "history exhausted by the one undo"
        );
        assert!(
            e103_studio(&app).status.contains("nothing to undo"),
            "{}",
            e103_studio(&app).status
        );
        println!("e103-trace stop restored; undo authoring-only status={status_after_undo:?}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Title/AC2/AC3: Stop keeps only the chosen adjustment —
    /// and only when the project's apply-back policy permits
    /// it. `Never` refuses without touching document, files
    /// or history; `Tunable` applies as one undoable op.
    #[test]
    fn e103_chosen_delta_applies_only_when_policy_eligible() {
        // Part A: no schema file → policy Never (conservative).
        let (dir, path) = e103_scratch("e103-never", false);
        let doc = b02_doc(&path);
        let mut app = b02_studio_app(&doc, &path);
        b02_tap_key(&mut app, KeyCode::F5);
        e103_set_speed(&mut app, "p", 260.0);
        let _ = e103_drive_tape(&mut app);
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Edit);
        {
            let s = e103_studio(&app);
            let speed_delta = s
                .pending_deltas
                .iter()
                .find(|d| d.component_type_id.as_str() == "game.PlayerController")
                .expect("speed delta harvested");
            assert!(!speed_delta.apply_back_eligible, "Never policy");
            assert_eq!(speed_delta.runtime_value, serde_json::json!(260.0));
            assert_eq!(s.service.change_sets().history().get_log_size(), 0);
        }
        let file_before = fs::read(&path).unwrap();
        e103_dispatch(&mut app, Action::ApplyChosenDelta);
        {
            let s = e103_studio(&app);
            assert!(s.status.contains("not eligible"), "{}", s.status);
            assert_eq!(e103_speed(&app), 200.0, "authoring speed untouched");
            assert_eq!(s.position_of("p"), Some(Vec2::new(0., 0.)));
            assert_eq!(s.service.change_sets().history().get_log_size(), 0);
            assert!(!s.pending_deltas.is_empty(), "diagnostic deltas remain");
            assert!(!s.dirty);
        }
        assert_eq!(fs::read(&path).unwrap(), file_before);
        // Shift+F7 at key level discards (TASK-818 arbitration:
        // it must win over the plain-F7 field-edit branch).
        b02_key_event(&mut app, KeyCode::ShiftLeft, true);
        b02_tap_key(&mut app, KeyCode::F7);
        b02_key_event(&mut app, KeyCode::ShiftLeft, false);
        app.update();
        assert!(e103_studio(&app).pending_deltas.is_empty());
        fs::remove_dir_all(&dir).unwrap();

        // Part B: project schema says Tunable → the chosen
        // speed tweak is kept as one undoable adjustment;
        // the (Never-policy) translation deltas are not.
        let (dir, path) = e103_scratch("e103-tunable", true);
        let doc = b02_doc(&path);
        let mut app = b02_studio_app(&doc, &path);
        b02_tap_key(&mut app, KeyCode::F5);
        e103_set_speed(&mut app, "p", 260.0);
        let _ = e103_drive_tape(&mut app);
        b02_tap_key(&mut app, KeyCode::F5);
        {
            let s = e103_studio(&app);
            assert!(s.has_eligible_pending_delta(), "tunable speed eligible");
            assert!(
                s.pending_deltas
                    .iter()
                    .filter(|d| d.component_type_id.as_str() == "editor.Transform2D")
                    .all(|d| !d.apply_back_eligible)
            );
        }
        // F7 at key level keeps the eligible tweak (TASK-818
        // arbitration: no eligible delta -> F7 opens Edit X,
        // covered by e102_field_edit_gate_clamp_and_cancel_twin).
        b02_tap_key(&mut app, KeyCode::F7);
        {
            let s = e103_studio(&app);
            assert!(s.status.contains("Kept runtime"), "{}", s.status);
            assert_eq!(e103_speed(&app), 260.0, "chosen tweak kept");
            assert_eq!(
                s.position_of("p"),
                Some(Vec2::new(0., 0.)),
                "position not kept"
            );
            assert!(s.dirty);
            assert_eq!(s.service.change_sets().history().get_log_size(), 1);
            assert!(
                s.pending_deltas
                    .iter()
                    .all(|d| d.component_type_id.as_str() != "game.PlayerController")
            );
        }
        assert!(draft_path_for(&path).exists(), "kept tweak autosaves draft");
        // Undo reverts only the kept tweak; redo reapplies it.
        e103_dispatch(&mut app, Action::Undo);
        assert_eq!(e103_speed(&app), 200.0);
        e103_dispatch(&mut app, Action::Redo);
        assert_eq!(e103_speed(&app), 260.0);
        // Save publishes exactly the kept tweak.
        e103_dispatch(&mut app, Action::Save);
        assert!(!e103_studio(&app).dirty);
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let saved_speed = saved["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == "p")
            .unwrap()["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["type_id"] == "game.PlayerController")
            .unwrap()["values"]["speed"]
            .as_f64()
            .unwrap();
        assert_eq!(saved_speed, 260.0);
        println!("e103-trace tunable keep/undo/redo/save ok");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// AC3/AC4 negatives: an active dialog (help, armed
    /// project switch) or an in-progress gesture blocks F5;
    /// canvas-focused double/repeat presses never duplicate
    /// the toggle; F9 stays Build (never Play/fullscreen).
    #[test]
    fn e103_dialog_gesture_and_field_block_f5_without_duplication() {
        let (dir, path) = e103_scratch("e103-dialogs", false);
        let (other_dir, _other_scene) = project_fixture("e103-dialogs-other");
        let doc = b02_doc(&path);
        let mut app = b02_studio_app(&doc, &path);

        // Help dialog active: F5 inert; closing restores it.
        b02_tap_key(&mut app, KeyCode::F1);
        assert!(e103_studio(&app).help);
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Edit, "F5 inert under help");
        assert_eq!(e103_studio(&app).play_sessions, 0);
        b02_tap_key(&mut app, KeyCode::F1);
        assert!(!e103_studio(&app).help);

        // Armed project switch (dialog): F5 cannot start Play.
        b02_tap_key(&mut app, KeyCode::ArrowRight);
        assert!(e103_studio(&app).dirty);
        e103_dispatch(&mut app, Action::Open(other_dir.clone()));
        assert!(e103_studio(&app).pending_switch.is_some());
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(
            b02_mode(&app),
            PlayMode::Edit,
            "F5 inert under switch dialog"
        );
        assert_eq!(e103_studio(&app).play_sessions, 0);
        assert!(
            e103_studio(&app).pending_switch.is_some(),
            "dialog still armed"
        );
        e103_dispatch(&mut app, Action::SwitchCancel);
        assert!(e103_studio(&app).pending_switch.is_none());
        assert!(e103_studio(&app).dirty, "cancel kept the work");

        // Gesture in progress is modality too: F5 refused,
        // gesture intact; cancelling restores and F5 works.
        e103_stamp_player(&mut app);
        e103_dispatch(&mut app, Action::BeginGesture("p".into()));
        e103_dispatch(&mut app, Action::DragTo(Vec2::new(9., 9.)));
        assert_eq!(e103_studio(&app).position_of("p"), Some(Vec2::new(9., 9.)));
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Edit, "F5 refused mid-gesture");
        assert_eq!(e103_studio(&app).play_sessions, 0);
        assert!(
            e103_studio(&app).gesture.is_some(),
            "gesture survives refused F5"
        );
        e103_dispatch(&mut app, Action::CancelGesture);
        assert_eq!(e103_studio(&app).position_of("p"), Some(Vec2::new(1., 0.)));

        // Canvas-focused double press + autorepeat: one toggle.
        use bevy::input::ButtonState;
        use bevy::input::keyboard::{Key, KeyboardInput};
        let press = |app: &mut App, repeat: bool| {
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::F5,
                logical_key: Key::Character(" ".into()),
                state: ButtonState::Pressed,
                text: None,
                repeat,
                window: Entity::PLACEHOLDER,
            });
        };
        press(&mut app, false);
        press(&mut app, false);
        app.update();
        assert_eq!(
            b02_mode(&app),
            PlayMode::Playing,
            "double press toggles once"
        );
        assert_eq!(e103_studio(&app).play_sessions, 1);
        press(&mut app, true);
        app.update();
        assert_eq!(
            b02_mode(&app),
            PlayMode::Playing,
            "autorepeat does not toggle back"
        );
        assert_eq!(e103_studio(&app).play_sessions, 1);
        b02_key_event(&mut app, KeyCode::F5, false);
        app.update();
        assert_eq!(
            b02_mode(&app),
            PlayMode::Playing,
            "release alone never toggles"
        );
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Edit);

        // F9 resolved to Build in native (DECISION.md): it
        // never starts/stops Play and never fires while
        // Playing; dirty work refuses it before any build.
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Playing);
        b02_tap_key(&mut app, KeyCode::F9);
        assert_eq!(b02_mode(&app), PlayMode::Playing, "F9 inert in Play");
        assert!(e103_studio(&app).build.is_none());
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Edit);
        assert!(e103_studio(&app).dirty, "authoring move still unsaved here");
        b02_tap_key(&mut app, KeyCode::F9);
        assert_eq!(b02_mode(&app), PlayMode::Edit, "F9 never starts Play");
        assert!(e103_studio(&app).build.is_none(), "dirty F9 refuses build");
        assert!(
            e103_studio(&app).status.contains("Save before building"),
            "{}",
            e103_studio(&app).status
        );
        println!("e103-trace dialogs/gesture/dupe/F9 gates ok");
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&other_dir).unwrap();
    }
}
