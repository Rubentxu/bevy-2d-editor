//! Optional native authoring tools. Scene JSON stays authoritative in Edit.
//! Play and Stop re-enter the player's own level boundary, never serialize a
//! simulated world back to disk, and never start another process.
use super::*;
use bevy::picking::hover::Hovered;
use bevy::window::{FileDragAndDrop, WindowCloseRequested};
use editor_application::adapters::filesystem::{FilesystemProjectStore, content_revision};
use editor_application::scene_service::SceneService;
use editor_bevy::PlayMode;
use editor_model::command::Command;
use editor_model::pending_change_set::PendingChangeSet;
use editor_model::ports::ChangeSetServicePort;
use editor_model::schema::ComponentTypeId;
use editor_model::semantic_selection::{ObservedRevision, document_revision};
use editor_model::transaction::ChangeOrigin;
use editor_model::{Principal, SceneDocument};
use serde_json::Value;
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

fn write_draft_file(scene: &Path, json: &Value, base_revision: &str) -> Result<(), String> {
    let doc = serde_json::json!({
        "base_revision": base_revision,
        "saved_at_ms": now_ms(),
        "scene": json,
    });
    let mut bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    fs::write(draft_path_for(scene), bytes).map_err(|e| e.to_string())
}

fn read_draft_file(scene: &Path) -> Option<DraftFile> {
    let raw = fs::read(draft_path_for(scene)).ok()?;
    let doc = serde_json::from_slice::<Value>(&raw).ok()?;
    Some(DraftFile {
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
    /// Contextual help is open: canvas shortcuts are inert
    /// until it closes (UI-C05 negative).
    help: bool,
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
}

fn translation(entity: &Value) -> Option<&Value> {
    entity["components"]
        .as_array()?
        .iter()
        .find(|c| c["type_id"] == "editor.Transform2D")?
        .pointer("/values/translation")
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
            help: false,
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
    fn position(&self) -> Option<Vec2> {
        let t = translation(self.selected_entity()?)?;
        Some(Vec2::new(t["x"].as_f64()? as f32, t["y"].as_f64()? as f32))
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
    /// Autosave the working copy as the scene's interruption
    /// draft (only while dirty). A failed draft write warns in
    /// the status but never blocks editing or saving.
    fn autosave_draft(&mut self) {
        if !self.dirty {
            return;
        }
        if let Err(e) = write_draft_file(&self.scene_path, &self.json, &self.revision) {
            self.status = format!("Draft not saved: {e}");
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
    /// explicit save replaces the last saved scene.
    fn recover_draft(&mut self) -> Result<(), String> {
        let draft = self.pending_draft.clone().ok_or("No draft to recover")?;
        let doc = projection(&draft.json, &self.scene_path)?;
        let keep_id = self
            .selected_entity()
            .and_then(|e| e["id"].as_str())
            .map(str::to_owned);
        self.json = draft.json;
        self.doc = doc;
        self.gesture = None;
        self.pending_draft = None;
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
    fn discard_draft(&mut self) {
        let _ = fs::remove_file(draft_path_for(&self.scene_path));
        self.pending_draft = None;
        self.status = "Draft discarded — saved scene unchanged".into();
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
    /// as opposed to the envelope view (preview state).
    fn doc_position(&self, id: &str) -> Option<Vec2> {
        let entity = self.doc.entities.iter().find(|e| e.id.as_str() == id)?;
        let component = entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.Transform2D")?;
        let t = component.values.pointer("/translation")?;
        Some(Vec2::new(t["x"].as_f64()? as f32, t["y"].as_f64()? as f32))
    }
    /// Copy every typed translation into the envelope (the one field
    /// Studio edits), preserving all other envelope keys verbatim.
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
            let Some(doc_component) = doc_entity
                .components
                .iter()
                .find(|c| c.type_id.as_str() == "editor.Transform2D")
            else {
                continue;
            };
            let Some(doc_translation) = doc_component.values.pointer("/translation").cloned()
            else {
                continue;
            };
            if let Some(t) = entity["components"]
                .as_array_mut()
                .and_then(|cs| cs.iter_mut().find(|c| c["type_id"] == "editor.Transform2D"))
                .and_then(|c| c.pointer_mut("/values/translation"))
            {
                if let Some(x) = doc_translation.get("x") {
                    t["x"] = x.clone();
                }
                if let Some(y) = doc_translation.get("y") {
                    t["y"] = y.clone();
                }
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
    /// Set the envelope + live transform of one entity (preview and
    /// restore path; never touches the typed projection or history).
    fn set_view_translation(
        &mut self,
        world: &mut World,
        entity_id: &str,
        pos: Vec2,
    ) -> Result<(), String> {
        let mut query = world.query::<(&SceneStableId, &mut Transform)>();
        let (_, mut transform) = query
            .iter_mut(world)
            .find(|(k, _)| k.0 == entity_id)
            .ok_or("Entity unavailable")?;
        let entity = self.json["entities"]
            .as_array_mut()
            .and_then(|es| es.iter_mut().find(|e| e["id"] == entity_id))
            .ok_or("Entity unavailable")?;
        let t = entity["components"]
            .as_array_mut()
            .and_then(|cs| cs.iter_mut().find(|c| c["type_id"] == "editor.Transform2D"))
            .and_then(|c| c.pointer_mut("/values/translation"))
            .ok_or("Missing transform")?;
        t["x"] = pos.x.into();
        t["y"] = pos.y.into();
        transform.translation.x = pos.x;
        transform.translation.y = pos.y;
        Ok(())
    }
    /// Confirm one move as a single shared transaction: one
    /// ChangeSet (translation.x + translation.y ops) applied through
    /// the shared ChangeSetService/TransactionKernel over the typed
    /// projection, recorded once in the shared history. A no-op move
    /// (from == to) records nothing. On failure the projection, the
    /// history and the envelope are all untouched.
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
        let field = |name: &str, value: f32| {
            serde_json::to_value(Command::SetComponentField {
                entity_id: editor_model::ids::StableId::new(entity_id.to_owned()),
                type_id: ComponentTypeId::new("editor.Transform2D"),
                field_path: format!("translation.{name}"),
                value: serde_json::json!(value),
            })
            .expect("a SetComponentField command always serializes")
        };
        let cs = PendingChangeSet {
            id: format!("studio-{}-{}", self.doc.scene_id, self.tx_counter + 1),
            origin: ChangeOrigin::Human,
            actor: Principal::User,
            rationale: format!("Move {entity_id} to ({}, {})", to.x, to.y),
            ops: vec![field("x", to.x), field("y", to.y)],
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
        debug_assert_eq!(applied.ops.len(), 2);
        self.tx_counter += 1;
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
        self.selected = index;
        let from = self.position().ok_or("No transform")?;
        self.gesture = Some(Gesture {
            entity_id: entity_id.to_owned(),
            from,
            preview: from,
        });
        Ok(())
    }
    fn drag_to(&mut self, world: &mut World, pos: Vec2) -> Result<(), String> {
        let entity_id = {
            let gesture = self.gesture.as_mut().ok_or("No gesture in progress")?;
            gesture.preview = pos;
            gesture.entity_id.clone()
        };
        self.set_view_translation(world, &entity_id, pos)?;
        self.refresh_dirty();
        self.autosave_draft();
        Ok(())
    }
    fn cancel_gesture(&mut self, world: &mut World) -> Result<(), String> {
        let gesture = self.gesture.take().ok_or("No gesture in progress")?;
        self.set_view_translation(world, &gesture.entity_id, gesture.from)?;
        self.refresh_dirty();
        self.status = "Gesture cancelled".into();
        Ok(())
    }
    fn confirm_gesture(&mut self, world: &mut World) -> Result<(), String> {
        let gesture = self.gesture.take().ok_or("No gesture in progress")?;
        match self.confirm_move(world, &gesture.entity_id, gesture.from, gesture.preview) {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = self.set_view_translation(world, &gesture.entity_id, gesture.from);
                self.refresh_dirty();
                Err(e)
            }
        }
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
        let _ = fs::remove_file(draft_path_for(&self.scene_path));
        self.pending_draft = None;
        self.status = "Saved".into();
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
                let _ = fs::remove_file(draft_path_for(&self.scene_path));
                self.pending_draft = None;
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
        if next.root == self.root && next.logical_path == self.logical_path {
            next.service = self.service.clone();
        }
        // The recents bookkeeping belongs to the session, not
        // to one scene: carry it (and its file) across the
        // switch, then remember the project just opened.
        next.recents_path = self.recents_path.clone();
        next.recents = self.recents.clone();
        *self = next;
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
                world.write_message(AppExit::Success);
            }
            Action::Toggle => {
                let (doc, _, _, _) = parse_scene_document(self.json.clone(), path)?;
                campaign::replace_level(world, &doc);

                world.insert_resource(PlayerWindowState {
                    paused: playing,
                    ..default()
                });
                if playing {
                    world.insert_resource(PlayMode::Edit);
                    world.resource_mut::<Time<Virtual>>().pause();
                } else {
                    world.insert_resource(PlayMode::Playing);
                    world.resource_mut::<Time<Virtual>>().unpause();
                }
                println!(
                    "studio: {} scene={} tick={} player={:?}",
                    if playing { "Edit" } else { "Play" },
                    identity.scene_id,
                    world.resource::<MatchState>().tick,
                    player_position_in_world(world)
                );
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
            Action::RecoverDraft => self.recover_draft()?,
            Action::DiscardDraft => {
                if self.pending_draft.is_none() {
                    return Err("No draft to discard".into());
                }
                self.discard_draft();
            }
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
            Action::BeginGesture(id) => self.begin_gesture(&id)?,
            Action::DragTo(pos) => self.drag_to(world, pos)?,
            Action::ConfirmGesture => self.confirm_gesture(world)?,
            Action::CancelGesture => self.cancel_gesture(world)?,
            Action::Undo => {
                self.service
                    .change_sets()
                    .undo_change_set(&mut self.doc, &editor_bevy::operation_log::ProcessorApply)
                    .map_err(|e| format!("{}: {e}", e.code().as_str()))?;
                self.sync_translations_from_doc();
                self.sync_all_transforms(world);
                self.refresh_dirty();
                if !self.dirty {
                    self.status = "Restored".into();
                } else {
                    self.status = "Unsaved   Ctrl+S to save".into();
                }
                self.autosave_draft();
            }
            Action::Redo => {
                self.service
                    .change_sets()
                    .redo_change_set(&mut self.doc, &editor_bevy::operation_log::ProcessorApply)
                    .map_err(|e| format!("{}: {e}", e.code().as_str()))?;
                self.sync_translations_from_doc();
                self.sync_all_transforms(world);
                self.refresh_dirty();
                self.status = "Unsaved   Ctrl+S to save".into();
                self.autosave_draft();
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
        assert_eq!(b02_counts(&mut app), (14, 3, 3)); // 14 tools: TASK-817 adds Recent/Recover/Discard/Help
        assert_eq!(b02_chrome_display(&mut app, false), Display::Flex);

        // First alternation: Edit -> Playing releases the edit chrome.
        b02_tap_key(&mut app, KeyCode::F5);
        assert_eq!(b02_mode(&app), PlayMode::Playing);
        assert_eq!(b02_counts(&mut app), (14, 3, 3)); // 14 tools: TASK-817 adds Recent/Recover/Discard/Help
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
        assert_eq!(b02_counts(&mut app), (14, 3, 3)); // 14 tools: TASK-817 adds Recent/Recover/Discard/Help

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
        assert_eq!(b02_counts(&mut app), (14, 3, 3)); // 14 tools: TASK-817 adds Recent/Recover/Discard/Help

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
        let (mut world, _) = studio_world(&dir, &scene, "floor", 3., 3.);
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
        state.discard_draft();
        assert_eq!(state.position(), Some(Vec2::new(3., 4.)));
        assert!(!state.dirty);
        assert!(!draft_path_for(&scene).exists());
        println!("e101-trace draft compare/recover/discard ok");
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
}
