//! `game_plan` — dry-run distribution plan for a real project
//! (TASK-577, PG-04 R16): the first `game.plan` from CLI.
//!
//! Given a read-only snapshot of a project store, the service
//! resolves the distribution profile, the start scene, the ordered
//! scene list, the declared transitions and the transitive
//! dependency closure (scene instances, bound scene assets, logic
//! graphs, declared static and dynamic resources), and reports
//! every dependency with its reference string, origin (file +
//! in-file reference) and resolved destination. Problems are
//! navigable diagnostics: unsupported controller / graphic /
//! plugin, missing file, incompatible format, duplicate id,
//! semantic loss, destination without template and invalid start
//! scene. Each diagnostic is either a blocking error or a
//! cosmetic warning; the plan summary counts both.
//!
//! On top of the diagnostics, `omissions` classifies every field
//! the productive routes cannot fully carry, per destination —
//! Play window, headless harness, exported player — as editorial
//! metadata, visual degradation or mandatory behaviour
//! (TASK-814, Studio B04). The plan stays a dry run: an incomplete
//! project still resolves into a full plan (blocking diagnostics
//! included) and no store file is ever written, so unfinished work
//! remains guardable without discarding data.
//!
//! The plan is a pure function of the snapshot files it read:
//! `inputs` records the content revision of every file consulted
//! and `fingerprint` hashes that map, so changing any dependency
//! (or the manifest, a scene, an asset or a resource) yields a
//! different fingerprint and invalidates the previous plan.
//! [`fingerprint_is_current`] re-resolves and compares.
//!
//! Playable identity only (TASK-618): editor panel preferences
//! (`dock-prefs.json`) and transfer receipts (handoff/backup
//! manifests) are provenance, never playable data. They are
//! excluded from `inputs`/`fingerprint` and listed in
//! `excluded_non_playable` instead, so the same scenes with or
//! without them share one fingerprint; the receipt files remain
//! on disk beside the project as external traceability.
//!
//! Dry run by construction: the only store operations are
//! `list` / `read` / `exists`. Nothing is written, no output
//! directory is created and no window/App is started.
//!
//! Discovery is shape-based, never path-based: documents are
//! classified by their JSON shape anywhere in the store, so a
//! project is not required to keep scenes under `scenes/` or
//! assets under `assets/`. The canonical store spellings
//! (`assets/<logical>.asset.json`, `logic_graphs/<logical>.logic.json`,
//! `resources/<file>`) are the resolution targets for bare
//! references, with a unique-suffix fallback.
//!
//! Template semantics: a distribution profile needs a player
//! template to land on. The template reference comes from the
//! manifest `distribution.template` (a store path) or from the
//! request (CLI `--template`, a host path). When neither is
//! declared — or the declared path does not exist — the plan
//! carries a blocking `missing_template` diagnostic: that is
//! exactly what is missing to distribute.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use editor_model::document::SceneDocument;
use editor_model::logic_graph::LogicGraphAsset;
use editor_model::logic_registry::{DestinationSupport, LogicDestination, node_type_support};
use editor_model::ports::UserSchemaRegistryPort;
use editor_model::project_metadata::ProjectMetadata;
use editor_model::revision::{revision_of_bytes, revision_of_json_value};
use editor_model::scene_asset::SceneAssetDocument;
use editor_model::schema::{ComponentSchema, FieldType, SchemaKind};
use editor_model::world::WorldDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ports::project_store::{ProjectStore, StoreError};

/// Supported scene document format versions.
const SUPPORTED_SCENE_VERSIONS: &[&str] = &["0.1"];

/// Resource extensions the distribution template can consume as
/// graphics.
const SUPPORTED_GRAPHIC_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp"];

/// Resource extensions the distribution template can consume as
/// audio.
const SUPPORTED_AUDIO_EXTS: &[&str] = &["wav", "ogg", "mp3", "flac"];

/// Known graphic/audio extensions the template cannot consume.
const UNSUPPORTED_MEDIA_EXTS: &[&str] = &[
    "gif", "svg", "bmp", "tiff", "tif", "ico", "mid", "midi", "aiff", "aif",
];

/// Value keys whose array/string payloads declare dynamic
/// resources (in addition to schema-typed asset fields).
const DYNAMIC_RESOURCE_KEYS: &[&str] = &["assets", "resources", "files", "dynamic_resources"];

/// Root store paths that are editor/transfer provenance, never
/// playable data (TASK-618): panel preferences (`dock-prefs.json`,
/// the OPFS editor-UI namespace) and transfer receipts
/// (build/play handoff manifests, stale backup manifest). They
/// stay outside plan inputs, the playable fingerprint and the
/// shipped package; the receipt files themselves remain on disk
/// beside the project as external traceability.
pub const NON_PLAYABLE_ROOT_PATHS: &[&str] = &[
    "dock-prefs.json",
    "build-export-handoff.json",
    "play-window-handoff.json",
    "backup-manifest.json",
];

/// Whether a store path is non-playable provenance (exact root
/// match, mirroring the frontend `isEditorUiOpfsFile` rule).
pub fn is_non_playable_store_path(path: &str) -> bool {
    NON_PLAYABLE_ROOT_PATHS.contains(&path)
}

/// Serde default for `PlanScene::source_kind` on pre-TASK-618
/// plan payloads: they were also resolved from saved bytes.
fn default_saved_source_kind() -> String {
    "saved".to_string()
}

/// Caller request for one plan resolution.
#[derive(Debug, Clone, Default)]
pub struct GamePlanRequest {
    /// Distribution profile name (manifest `distribution.profile`
    /// wins over the default; the request wins over both).
    pub profile: Option<String>,
    /// Distribution target (manifest `distribution.target`, then
    /// the request, then `"linux"`).
    pub target: Option<String>,
    /// Player template declaration (manifest wins when the
    /// request does not declare one).
    pub template: Option<TemplateRequest>,
    /// Start scene override: a scene id or a store path.
    pub start_scene: Option<String>,
}

/// Where the player template for the profile lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateRequest {
    /// Logical path inside the project store (manifest form).
    StorePath(String),
    /// Host filesystem path (CLI `--template` form).
    HostPath(std::path::PathBuf),
}

/// Failure to resolve a plan at all (store failures only; every
/// project-level problem is a diagnostic inside the plan).
#[derive(Debug, thiserror::Error)]
pub enum GamePlanError {
    /// The backing project store failed.
    #[error("game plan store failure: {0}")]
    Store(#[from] StoreError),
}

/// Resolved distribution profile recorded in the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanProfile {
    /// Profile name.
    pub name: String,
    /// Distribution target.
    pub target: String,
    /// Template declaration, when one was resolved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<PlanTemplate>,
}

/// Template state recorded in the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanTemplate {
    /// `"store_path"` (manifest) or `"host_path"` (request).
    pub kind: String,
    /// Declared reference (store logical path or host path).
    #[serde(rename = "ref")]
    pub reference: String,
    /// Whether the declared template exists.
    pub resolved: bool,
}

/// One ordered scene entry of the plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanScene {
    /// Scene id stored in the document.
    pub scene_id: String,
    /// Human-readable scene name.
    pub name: String,
    /// Store logical path of the scene body.
    pub path: String,
    /// Content revision (SHA-256 hex) of the stored bytes.
    pub revision: String,
    /// Provenance of the bytes behind `revision` (TASK-618 AC3):
    /// always `"saved"` in a plan — last saved store bytes. A
    /// plan never consumes a normalized live snapshot; the Play
    /// handoff reports that choice in its own manifest
    /// (`revision: saved|snapshot|saved-after-save`).
    #[serde(default = "default_saved_source_kind")]
    pub source_kind: String,
    /// Number of entities in the document.
    pub entity_count: usize,
}

/// One declared scene transition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanTransition {
    /// Origin scene id.
    pub from_scene_id: String,
    /// Destination scene id (world links carry level ids here).
    pub to_scene_id: String,
    /// Resolved origin store path, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_path: Option<String>,
    /// Resolved destination store path, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_path: Option<String>,
    /// Declaration kind: `"campaign_next"` or `"world_link"`.
    pub via: String,
    /// Store path of the file declaring the transition.
    pub origin_path: String,
}

/// Where one dependency occurrence is declared.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DepOrigin {
    /// Store path of the declaring file.
    pub path: String,
    /// In-file reference, e.g.
    /// `entities[Player].components[editor.Sprite2D].values.asset`.
    pub reference: String,
}

/// One aggregated dependency record: every declaration of the
/// same destination collapses into one record carrying all of
/// its origins (shared resources appear once).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DepRecord {
    /// Dependency kind: `"scene"`, `"scene_asset"`, `"logic_graph"`,
    /// `"resource"`, `"schema"` or `"world"`.
    pub kind: String,
    /// Declared reference string (first, sorted).
    pub reference: String,
    /// Resolved destination store path; the attempted logical
    /// path when unresolved.
    pub destination: String,
    /// Whether the destination exists in the snapshot.
    pub resolved: bool,
    /// Variant pin, e.g. an instance `asset_version_seen=<n>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Every declaring origin, sorted and deduplicated.
    pub origins: Vec<DepOrigin>,
}

/// `game.plan` diagnostic vocabulary, re-exported from its
/// single target-neutral home in `editor_model::plan_diagnostic`
/// (TASK-704): the definitions used to live here behind
/// `cfg(not(target_arch = "wasm32"))`, which forced a duplicate
/// mirror into the wasm32 build of `editor-bevy`. The types are
/// byte-identical; this re-export keeps every existing
/// `doctor::game_plan::PlanDiagnostic*` path working.
pub use editor_model::plan_diagnostic::{
    PlanDiagnostic, PlanDiagnosticKind, PlanDiagnosticSeverity,
};

/// One snapshot input the plan was resolved from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanInput {
    /// Store logical path.
    pub path: String,
    /// Content revision, or `"<absent>"` for an attempted path
    /// that did not exist (so its later appearance invalidates).
    pub revision: String,
}

/// Plan counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanSummary {
    /// Blocking (error) diagnostic count.
    pub blocking_errors: usize,
    /// Cosmetic (warning) diagnostic count.
    pub warnings: usize,
    /// Ordered scene count.
    pub scene_count: usize,
    /// Aggregated dependency record count.
    pub dependency_count: usize,
    /// Unresolved dependency record count.
    pub unresolved_count: usize,
}

/// How one destination route makes of a document field it cannot
/// fully carry (TASK-814, Studio B04). The three loss classes are
/// the report vocabulary of the acceptance criteria — editorial
/// metadata, visual degradation, mandatory behaviour — plus
/// `Carried` for "this destination loses nothing here" (a record
/// exists because at least one other destination does).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OmissionImpact {
    /// The destination carries the field fully; no loss there.
    Carried,
    /// Authoring-only data with no runtime effect on this route.
    EditorialMetadata,
    /// The game still runs; visuals differ on this route (hidden
    /// element rendered by the BSN export, undeformed rig, tile
    /// layer or clip playback absent).
    VisualDegradation,
    /// Behaviour or structure the document declares does not exist
    /// on this route; that content is incompletely delivered.
    MandatoryBehavior,
}

/// Component `type_id`s the shared flat loader translates
/// (`examples_bevy_harness::loader::LOADER_SUPPORTED_TYPE_IDS`,
/// TASK-814). Spelled here because the plan must stay
/// target-neutral (the harness crate is Bevy-bound and cannot be
/// imported from the wasm32 build); the loader-side tests pin the
/// harness list against real spawn behaviour.
const LOADER_ROUTE_TYPE_IDS: &[&str] = &[
    "editor.Name",
    "editor.Transform2D",
    "editor.Sprite2D",
    "editor.Visible",
    "game.PlayerController",
    "game.EnemyPatrol",
    "game.PlatformProfile",
    "game.PlatformCollider",
];

/// One classified omission: a field that at least one destination
/// route cannot fully carry (TASK-814). `play`/`harness`/`player`
/// name the Play window, the headless harness and the exported
/// player routes respectively; `origin_ref` is the in-file field
/// route (e.g. `entities[Player].components[editor.Visible]`,
/// `instances[<id>].asset_ref`, `rig_studio`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanOmission {
    /// Store path of the declaring file.
    pub origin_path: String,
    /// In-file field route of the omitted content.
    pub origin_ref: String,
    /// Declared reference (component `type_id`, asset reference,
    /// or extension key such as `rig_studio`).
    pub reference: String,
    /// Impact on the Play window route.
    pub play: OmissionImpact,
    /// Impact on the headless harness route.
    pub harness: OmissionImpact,
    /// Impact on the exported player route.
    pub player: OmissionImpact,
}

/// The complete dry-run distribution plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GamePlan {
    /// Plan format version (`"1"`).
    pub plan_version: String,
    /// Resolved distribution profile.
    pub profile: PlanProfile,
    /// Project name from the manifest, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// Manifest kind: `"project"`, `"campaign"` or `"bare"`.
    pub manifest_kind: String,
    /// Manifest store path, when one was found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_path: Option<String>,
    /// Start scene as declared (id or path), when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_start: Option<String>,
    /// Resolved start scene, when one resolves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_scene: Option<PlanScene>,
    /// Scenes in distribution order.
    pub scenes: Vec<PlanScene>,
    /// Declared transitions between scenes.
    pub transitions: Vec<PlanTransition>,
    /// Transitive dependency closure, aggregated by destination.
    pub dependencies: Vec<DepRecord>,
    /// Navigable diagnostics, deterministically ordered.
    pub diagnostics: Vec<PlanDiagnostic>,
    /// Per-destination omission classification (TASK-814):
    /// fields at least one route (Play / harness / player) cannot
    /// fully carry, differentiated as editorial metadata, visual
    /// degradation or mandatory behaviour. Empty when every route
    /// carries everything.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub omissions: Vec<PlanOmission>,
    /// Snapshot inputs the plan was resolved from.
    pub inputs: Vec<PlanInput>,
    /// Non-playable provenance paths present in the snapshot
    /// and excluded from `inputs`/`fingerprint`/package
    /// (TASK-618): editor panel prefs and transfer receipts.
    /// Names only — their content never enters playable
    /// identity; the files stay beside the project as external
    /// traceability.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_non_playable: Vec<String>,
    /// Hash of the sorted input revision map.
    pub fingerprint: String,
    /// Counters.
    pub summary: PlanSummary,
}

impl GamePlan {
    /// Whether any blocking diagnostic forbids distribution.
    pub fn is_blocked(&self) -> bool {
        self.summary.blocking_errors > 0
    }
}

/// One classified scene body in the snapshot.
#[derive(Debug, Clone)]
struct SceneRecord {
    /// Store logical path.
    path: String,
    /// Parsed document.
    doc: SceneDocument,
    /// Content revision of the stored bytes.
    revision: String,
}

/// Read-only snapshot of the project store: entry set plus the
/// bytes of every JSON document that was classified. Resource
/// files are read on demand (and recorded as inputs) during the
/// dependency walk.
struct Snapshot {
    /// Every store entry path, sorted.
    paths: BTreeSet<String>,
    /// path -> revision for files read (inputs being built).
    inputs: BTreeMap<String, String>,
    /// Parsed scenes by store path.
    scenes: BTreeMap<String, SceneRecord>,
    /// Scene assets by logical_path and by asset_id.
    assets_by_logical: BTreeMap<String, (String, SceneAssetDocument)>,
    /// Logic graphs by logical_path and by asset_id.
    logic_by_logical: BTreeMap<String, (String, LogicGraphAsset)>,
    /// Project schemas by type_id.
    project_schemas: BTreeMap<String, (String, ComponentSchema)>,
    /// World documents by store path.
    worlds: BTreeMap<String, WorldDocument>,
    /// Non-playable provenance paths seen and excluded
    /// (TASK-618), in store-list order.
    excluded_non_playable: Vec<String>,
    /// Raw `project.json` value, when present and parseable.
    project_raw: Option<Value>,
    /// Parsed `project.json`, when present and valid.
    project: Option<ProjectMetadata>,
    /// Campaign manifest (path, raw value), when detected.
    campaign: Option<(String, Value)>,
    /// Diagnostics raised while loading/classifying.
    diagnostics: Vec<PlanDiagnostic>,
}

impl Snapshot {
    fn load(store: &dyn ProjectStore) -> Result<Self, GamePlanError> {
        let mut snapshot = Self {
            paths: BTreeSet::new(),
            inputs: BTreeMap::new(),
            scenes: BTreeMap::new(),
            assets_by_logical: BTreeMap::new(),
            logic_by_logical: BTreeMap::new(),
            project_schemas: BTreeMap::new(),
            worlds: BTreeMap::new(),
            excluded_non_playable: Vec::new(),
            project_raw: None,
            project: None,
            campaign: None,
            diagnostics: Vec::new(),
        };
        let mut entries = store.list("")?;
        // TASK-750: a directory with its own `project.json` at depth
        // > 0 is a nested subproject (e.g. `gravedad/project/`,
        // TASK-590), a separate project root rather than part of the
        // container project. Everything under it is outside this
        // project's snapshot: it is neither classified nor recorded
        // as an input, so scene ids/assets from a nested project
        // cannot collide with or shadow the container's own files.
        // The root manifest (`project.json` at depth 0) defines the
        // container itself and never creates a boundary; the same
        // project opened as its own root still sees its files.
        let nested_prefixes: Vec<String> = entries
            .iter()
            .filter_map(|entry| {
                let path = entry.path.as_str();
                if path == "project.json" {
                    return None;
                }
                path.strip_suffix("/project.json")
                    .map(|dir| format!("{dir}/"))
            })
            .collect();
        if !nested_prefixes.is_empty() {
            entries.retain(|entry| {
                !nested_prefixes
                    .iter()
                    .any(|prefix| entry.path.starts_with(prefix.as_str()))
            });
        }
        snapshot.paths = entries.iter().map(|e| e.path.clone()).collect();
        for entry in &entries {
            if !entry.path.ends_with(".json") {
                continue;
            }
            // TASK-618: editor prefs / transfer receipts never
            // become plan inputs (nor playable identity).
            if is_non_playable_store_path(&entry.path) {
                snapshot.excluded_non_playable.push(entry.path.clone());
                continue;
            }
            let bytes = store.read(&entry.path)?;
            snapshot
                .inputs
                .insert(entry.path.clone(), revision_of_bytes(&bytes));
            snapshot.classify(store, &entry.path, &bytes);
        }
        snapshot.detect_duplicates();
        Ok(snapshot)
    }

    /// Record a lazily-read resource as an input; returns its
    /// revision, or the `"<absent>"` marker when missing.
    fn input_revision(&mut self, store: &dyn ProjectStore, path: &str) -> String {
        // TASK-618: lazily-read provenance must not re-enter
        // the input map through a stray reference.
        if is_non_playable_store_path(path) {
            return "<absent>".to_string();
        }
        if let Some(revision) = self.inputs.get(path) {
            return revision.clone();
        }
        let revision = match store.read(path) {
            Ok(bytes) => revision_of_bytes(&bytes),
            Err(_) => "<absent>".to_string(),
        };
        self.inputs.insert(path.to_string(), revision.clone());
        revision
    }

    fn classify(&mut self, _store: &dyn ProjectStore, path: &str, bytes: &[u8]) {
        let value: Value = match serde_json::from_slice(bytes) {
            Ok(value) => value,
            Err(error) => {
                if path.ends_with(".scene.json") || path == "project.json" {
                    self.diagnostics.push(diagnostic(
                        PlanDiagnosticKind::IncompatibleFormat,
                        Some(path),
                        None,
                        Some(path.to_string()),
                        format!("{path} is not valid JSON: {error}"),
                        Some("replace the file with a document in the editor JSON format".into()),
                    ));
                }
                return;
            }
        };
        if path == "project.json" {
            self.project_raw = Some(value.clone());
            match serde_json::from_slice::<ProjectMetadata>(bytes) {
                Ok(project) => self.project = Some(project),
                Err(error) => self.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::IncompatibleFormat,
                    Some(path),
                    None,
                    Some(path.to_string()),
                    format!("project.json does not match the project metadata schema: {error}"),
                    Some("fix project.json against the ProjectMetadata shape".into()),
                )),
            }
            return;
        }
        let Some(obj) = value.as_object() else {
            return;
        };
        let has = |key: &str| obj.contains_key(key);
        if has("scene_id") && has("entities") {
            match serde_json::from_slice::<SceneDocument>(bytes) {
                Ok(doc) => {
                    let revision = revision_of_bytes(bytes);
                    self.scenes.insert(
                        path.to_string(),
                        SceneRecord {
                            path: path.to_string(),
                            doc,
                            revision,
                        },
                    );
                }
                Err(error) if path.ends_with(".scene.json") => {
                    self.diagnostics.push(diagnostic(
                        PlanDiagnosticKind::IncompatibleFormat,
                        Some(path),
                        None,
                        Some(path.to_string()),
                        format!("{path} does not match the scene document schema: {error}"),
                        Some("re-save the scene from the editor in the current format".into()),
                    ));
                }
                Err(_) => {}
            }
            return;
        }
        if has("asset_id") && has("logical_path") && has("entities") {
            match serde_json::from_slice::<SceneAssetDocument>(bytes) {
                Ok(doc) => {
                    self.assets_by_logical
                        .insert(doc.logical_path.clone(), (path.to_string(), doc));
                }
                Err(error)
                    if path.ends_with(".asset.json")
                        || path.ends_with(".actor.json")
                        || path.ends_with(".fragment.json") =>
                {
                    self.diagnostics.push(diagnostic(
                        PlanDiagnosticKind::IncompatibleFormat,
                        Some(path),
                        None,
                        Some(path.to_string()),
                        format!("{path} does not match the scene asset schema: {error}"),
                        Some("re-save the asset from the editor in the current format".into()),
                    ));
                }
                Err(_) => {}
            }
            return;
        }
        if has("asset_id") && has("nodes") {
            if let Ok(doc) = serde_json::from_slice::<LogicGraphAsset>(bytes) {
                self.logic_by_logical
                    .insert(doc.logical_path.clone(), (path.to_string(), doc));
            }
            return;
        }
        if has("type_id") && has("display_name") && has("fields") {
            if let Ok(schema) = serde_json::from_slice::<ComponentSchema>(bytes) {
                self.project_schemas
                    .insert(schema.type_id.to_string(), (path.to_string(), schema));
            } else if path.ends_with(".schema.json") {
                self.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::IncompatibleFormat,
                    Some(path),
                    None,
                    Some(path.to_string()),
                    format!("{path} does not match the component schema schema"),
                    Some("fix the schema file against the ComponentSchema shape".into()),
                ));
            }
            return;
        }
        if has("layout_policy") && has("levels") && has("links") {
            if let Ok(world) = serde_json::from_slice::<WorldDocument>(bytes) {
                self.worlds.insert(path.to_string(), world);
            }
            return;
        }
        // Campaign manifest: a root-level JSON object whose
        // `levels` array carries `{id, next}` entries.
        if !path.contains('/')
            && value
                .get("levels")
                .and_then(Value::as_array)
                .is_some_and(|levels| {
                    levels
                        .iter()
                        .any(|level| level.get("id").and_then(Value::as_str).is_some())
                })
            && self.campaign.is_none()
        {
            self.campaign = Some((path.to_string(), value));
        }
    }

    /// Duplicate identity diagnostics across the classified sets.
    fn detect_duplicates(&mut self) {
        let mut by_scene_id: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for record in self.scenes.values() {
            by_scene_id
                .entry(record.doc.scene_id.as_str())
                .or_default()
                .push(record.path.as_str());
        }
        for (scene_id, mut paths) in by_scene_id {
            if paths.len() > 1 {
                paths.sort_unstable();
                for extra in &paths[1..] {
                    self.diagnostics.push(diagnostic(
                        PlanDiagnosticKind::DuplicateId,
                        Some(extra),
                        None,
                        Some(scene_id.to_string()),
                        format!(
                            "scene id '{scene_id}' is declared by {} and {extra}",
                            paths[0]
                        ),
                        Some("give one of the scenes a distinct scene_id".into()),
                    ));
                }
            }
        }
        // Duplicate identity inside one scene: entity ids.
        let scene_paths: Vec<String> = self.scenes.keys().cloned().collect();
        for path in scene_paths {
            let doc = &self.scenes[&path].doc;
            let mut seen: BTreeMap<&str, u32> = BTreeMap::new();
            for entity in &doc.entities {
                *seen.entry(entity.id.as_str()).or_default() += 1;
            }
            for (id, count) in seen {
                if count > 1 {
                    self.diagnostics.push(diagnostic(
                        PlanDiagnosticKind::DuplicateId,
                        Some(&path),
                        None,
                        Some(id.to_string()),
                        format!("entity id '{id}' appears {count} times in {path}"),
                        Some("assign distinct stable ids to the entities".into()),
                    ));
                }
            }
            if !SUPPORTED_SCENE_VERSIONS.contains(&doc.version.as_str()) {
                self.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::IncompatibleFormat,
                    Some(&path),
                    None,
                    Some(doc.version.clone()),
                    format!(
                        "scene '{}' uses format version '{}' (supported: {})",
                        doc.scene_id,
                        doc.version,
                        SUPPORTED_SCENE_VERSIONS.join(", ")
                    ),
                    Some("migrate or re-save the scene in a supported format version".into()),
                ));
            }
        }
    }
}

/// Build one diagnostic with its severity/blocking derived from
/// the kind. The mapping itself lives in
/// [`PlanDiagnostic::new`] (TASK-704), shared with every other
/// producer, so plan and presentation diagnostics cannot drift.
fn diagnostic(
    kind: PlanDiagnosticKind,
    origin_path: Option<&str>,
    origin_ref: Option<&str>,
    reference: Option<String>,
    message: impl Into<String>,
    hint: Option<String>,
) -> PlanDiagnostic {
    PlanDiagnostic::new(kind, origin_path, origin_ref, reference, message, hint)
}

/// Aggregation key for dependency records.
type DepKey = (String, String, Option<String>);

/// One `editor.LogicBinding` occurrence that uses a logic graph:
/// the scene (or scene asset) and actor declaring it (TASK-593).
/// Kept per graph destination so node diagnostics can name the
/// scene, actor, node and destination instead of only the graph.
#[derive(Debug, Clone)]
struct LogicBindingSite {
    /// Scene id (or scene-asset logical path) declaring the binding.
    scene_label: String,
    /// Store path of the scene/asset body declaring the binding.
    scene_path: String,
    /// Entity label (scene entity id or asset local id) holding it.
    actor_label: String,
}

/// Resolution context: owns the snapshot and accumulates
/// dependencies and diagnostics while walking the closure.
struct Resolver<'a> {
    /// Read-only store (resources are read through it on demand).
    store: &'a dyn ProjectStore,
    /// Classified snapshot.
    snapshot: Snapshot,
    /// Effective component schemas: built-ins overlaid by the
    /// project schemas found in the store.
    schemas: HashMap<String, ComponentSchema>,
    /// Built-in logic node type ids (from the descriptor catalog).
    node_types: BTreeSet<String>,
    /// Aggregated dependency records by key.
    deps: BTreeMap<DepKey, DepRecord>,
    /// Origins per dependency key (kept apart so records stay
    /// plain data until assembly).
    dep_origins: BTreeMap<DepKey, BTreeSet<DepOrigin>>,
    /// Diagnostics accumulated during resolution.
    diagnostics: Vec<PlanDiagnostic>,
    /// Semantic-loss occurrences keyed by (origin path, type id).
    semantic_loss: BTreeMap<(String, String), usize>,
    /// Scene asset bodies waiting to be walked.
    asset_queue: VecDeque<String>,
    /// Logic graph bodies waiting to be walked.
    logic_queue: VecDeque<String>,
    /// Scene asset bodies already walked.
    assets_done: BTreeSet<String>,
    /// Logic graph bodies already walked.
    logic_done: BTreeSet<String>,
    /// Binding sites per logic graph destination (TASK-593): every
    /// actor/scene that uses the graph, in scan order.
    logic_bindings: BTreeMap<String, Vec<LogicBindingSite>>,
    /// Destination label for logic diagnostics (set by
    /// `resolve_profile`): `export (profile '…', target '…')`.
    plan_destination: String,
    /// Per-destination omissions keyed by
    /// (origin path, origin ref, reference) (TASK-814).
    omissions: BTreeMap<(String, String, String), PlanOmission>,
}

impl<'a> Resolver<'a> {
    fn new(store: &'a dyn ProjectStore) -> Result<Self, GamePlanError> {
        let mut snapshot = Snapshot::load(store)?;
        let diagnostics = std::mem::take(&mut snapshot.diagnostics);
        let mut schemas: HashMap<String, ComponentSchema> = HashMap::new();
        match crate::registry::UserSchemaRegistry::with_builtins() {
            Ok(registry) => {
                for schema in registry.combined_view() {
                    schemas.insert(schema.type_id.to_string(), schema);
                }
            }
            Err(error) => {
                snapshot.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::SemanticLoss,
                    None,
                    None,
                    None,
                    format!("built-in component schemas failed to initialize: {error}"),
                    Some("rebuild the editor application; built-in schemas are mandatory".into()),
                ));
            }
        }
        for (type_id, (_path, schema)) in &snapshot.project_schemas {
            schemas.insert(type_id.clone(), schema.clone());
        }
        let node_types: BTreeSet<String> = crate::logic_animation::builtin_node_descriptors()
            .iter()
            .map(|d| d.node_type_id.as_str().to_string())
            .collect();
        let mut all_diagnostics = diagnostics;
        all_diagnostics.extend(snapshot.diagnostics.iter().cloned());
        Ok(Self {
            store,
            snapshot,
            schemas,
            node_types,
            deps: BTreeMap::new(),
            dep_origins: BTreeMap::new(),
            diagnostics: all_diagnostics,
            semantic_loss: BTreeMap::new(),
            asset_queue: VecDeque::new(),
            logic_queue: VecDeque::new(),
            assets_done: BTreeSet::new(),
            logic_done: BTreeSet::new(),
            logic_bindings: BTreeMap::new(),
            plan_destination: LogicDestination::Export.as_str().to_string(),
            omissions: BTreeMap::new(),
        })
    }

    /// Record one dependency occurrence (aggregated by
    /// kind + destination + variant).
    #[allow(clippy::too_many_arguments)]
    fn add_dep(
        &mut self,
        kind: &str,
        reference: &str,
        destination: &str,
        resolved: bool,
        variant: Option<String>,
        origin_path: &str,
        origin_ref: &str,
    ) {
        let key = (kind.to_string(), destination.to_string(), variant.clone());
        self.deps.entry(key.clone()).or_insert_with(|| DepRecord {
            kind: kind.to_string(),
            reference: reference.to_string(),
            destination: destination.to_string(),
            resolved,
            variant,
            origins: Vec::new(),
        });
        self.dep_origins.entry(key).or_default().insert(DepOrigin {
            path: origin_path.to_string(),
            reference: origin_ref.to_string(),
        });
    }

    /// Record one per-destination omission (TASK-814), deduplicated
    /// by (origin path, origin ref, reference). Records where every
    /// destination carries the field are not omissions and are
    /// dropped.
    #[allow(clippy::too_many_arguments)]
    fn add_omission(
        &mut self,
        origin_path: &str,
        origin_ref: &str,
        reference: &str,
        play: OmissionImpact,
        harness: OmissionImpact,
        player: OmissionImpact,
    ) {
        use OmissionImpact::Carried;
        if play == Carried && harness == Carried && player == Carried {
            return;
        }
        let key = (
            origin_path.to_string(),
            origin_ref.to_string(),
            reference.to_string(),
        );
        self.omissions.entry(key).or_insert_with(|| PlanOmission {
            origin_path: origin_path.to_string(),
            origin_ref: origin_ref.to_string(),
            reference: reference.to_string(),
            play,
            harness,
            player,
        });
    }

    /// Classify one component occurrence per destination
    /// (TASK-814) and record its omission, when any. Special cases
    /// first (their schemas alone do not describe the routes):
    /// `editor.Locked` is editorial everywhere; `editor.Visible` is
    /// carried by the loader routes (hidden spawns hidden) but the
    /// BSN export skips it, so a hidden element renders in the
    /// player; `editor.LogicBinding` runs in Play and in the export
    /// template (per-node support is diagnosed separately in
    /// `scan_logic_body`) but the flat loader drops it and the
    /// headless bundle has no logic executor. Otherwise:
    /// schema-less components lose mandatory behaviour everywhere,
    /// editorial-only schemas lose metadata only, and
    /// exportable-but-loader-unsupported types lose behaviour on
    /// the flat route (their BSN-route support is per-type and not
    /// certified here).
    fn add_component_omission(
        &mut self,
        origin_path: &str,
        base_ref: &str,
        type_id: &str,
        schema: Option<&ComponentSchema>,
    ) {
        use OmissionImpact::{Carried, EditorialMetadata, MandatoryBehavior, VisualDegradation};
        let (play, harness, player) = match type_id {
            "editor.Locked" => (EditorialMetadata, EditorialMetadata, EditorialMetadata),
            "editor.Visible" => (Carried, Carried, VisualDegradation),
            "editor.LogicBinding" => (Carried, MandatoryBehavior, Carried),
            _ => match schema {
                None => (MandatoryBehavior, MandatoryBehavior, MandatoryBehavior),
                Some(schema) if !schema.exports_to_bevy => {
                    (EditorialMetadata, EditorialMetadata, EditorialMetadata)
                }
                Some(_) if !LOADER_ROUTE_TYPE_IDS.contains(&type_id) => {
                    (MandatoryBehavior, MandatoryBehavior, MandatoryBehavior)
                }
                Some(_) => (Carried, Carried, Carried),
            },
        };
        self.add_omission(origin_path, base_ref, type_id, play, harness, player);
    }

    /// Classify document-extension omissions shared by scenes and
    /// scene assets (TASK-814): authored rig state is preserved in
    /// the document but no runtime route deforms through it yet
    /// (visual degradation everywhere); animation clips are bound
    /// by the Play native projection but start no playback on the
    /// flat-loader routes (carried in Play, visual elsewhere).
    fn add_extension_omissions(
        &mut self,
        origin_path: &str,
        extension_data: &BTreeMap<String, Value>,
    ) {
        use OmissionImpact::{Carried, VisualDegradation};
        if extension_data.contains_key(editor_model::rig_studio::RIG_STUDIO_KEY) {
            self.add_omission(
                origin_path,
                editor_model::rig_studio::RIG_STUDIO_KEY,
                editor_model::rig_studio::RIG_STUDIO_KEY,
                VisualDegradation,
                VisualDegradation,
                VisualDegradation,
            );
        }
        if extension_data.contains_key(editor_model::animation_clip::ANIMATION_CLIPS_KEY) {
            self.add_omission(
                origin_path,
                editor_model::animation_clip::ANIMATION_CLIPS_KEY,
                editor_model::animation_clip::ANIMATION_CLIPS_KEY,
                Carried,
                VisualDegradation,
                VisualDegradation,
            );
        }
    }

    /// Resolve a resource reference to a store destination:
    /// `resources/<ref>` first, then the reference as a logical
    /// path, then a unique `/<ref>` suffix. Records the chosen
    /// (or attempted) file as a plan input.
    fn resolve_resource(&mut self, reference: &str) -> (String, bool) {
        let mut candidates: Vec<String> = Vec::new();
        if reference.contains('/') {
            candidates.push(reference.to_string());
        } else {
            candidates.push(format!("resources/{reference}"));
            candidates.push(reference.to_string());
            let suffix = format!("/{reference}");
            if let Some(found) = self.snapshot.paths.iter().find(|p| p.ends_with(&suffix)) {
                candidates.push(found.clone());
            }
        }
        let attempted = candidates.first().cloned().unwrap_or_default();
        for candidate in &candidates {
            if self.snapshot.paths.contains(candidate) {
                self.snapshot.input_revision(self.store, candidate);
                return (candidate.clone(), true);
            }
        }
        self.snapshot.input_revision(self.store, &attempted);
        (attempted, false)
    }

    /// Find a scene asset body by logical path or asset id.
    fn find_asset(&self, reference: &str) -> Option<(String, SceneAssetDocument)> {
        if let Some(found) = self.snapshot.assets_by_logical.get(reference) {
            return Some(found.clone());
        }
        self.snapshot
            .assets_by_logical
            .values()
            .find(|(_path, doc)| doc.asset_id == reference)
            .cloned()
    }

    /// Find a logic graph body by logical path or asset id.
    fn find_logic(&self, reference: &str) -> Option<(String, LogicGraphAsset)> {
        if let Some(found) = self.snapshot.logic_by_logical.get(reference) {
            return Some(found.clone());
        }
        self.snapshot
            .logic_by_logical
            .values()
            .find(|(_path, doc)| doc.asset_id == reference)
            .cloned()
    }

    /// Report a resource extension the template cannot consume.
    fn check_media_format(&mut self, reference: &str, origin_path: &str, origin_ref: &str) {
        let ext = reference
            .rsplit('.')
            .next()
            .filter(|e| !e.is_empty() && *e != reference)
            .unwrap_or("")
            .to_ascii_lowercase();
        if SUPPORTED_GRAPHIC_EXTS.contains(&ext.as_str())
            || SUPPORTED_AUDIO_EXTS.contains(&ext.as_str())
            || ext == "json"
        {
            return;
        }
        if UNSUPPORTED_MEDIA_EXTS.contains(&ext.as_str()) {
            self.diagnostics.push(diagnostic(
                PlanDiagnosticKind::UnsupportedGraphic,
                Some(origin_path),
                Some(origin_ref),
                Some(reference.to_string()),
                format!(
                    "resource '{reference}' uses unsupported format '.{ext}' for the distribution template"
                ),
                Some("convert the resource to png/jpg/webp (graphics) or wav/ogg/mp3 (audio)".into()),
            ));
        } else {
            self.diagnostics.push(diagnostic(
                PlanDiagnosticKind::UnsupportedGraphic,
                Some(origin_path),
                Some(origin_ref),
                Some(reference.to_string()),
                format!("resource '{reference}' has no recognised media format"),
                Some(
                    "declare the resource with a supported extension (png/jpg/webp/wav/ogg/mp3)"
                        .into(),
                ),
            ));
        }
    }

    /// Register one resource dependency and its diagnostics.
    fn add_resource_dep(&mut self, reference: &str, origin_path: &str, origin_ref: &str) {
        self.check_media_format(reference, origin_path, origin_ref);
        let (destination, resolved) = self.resolve_resource(reference);
        if !resolved {
            self.diagnostics.push(diagnostic(
                PlanDiagnosticKind::MissingFile,
                Some(origin_path),
                Some(origin_ref),
                Some(reference.to_string()),
                format!(
                    "resource '{reference}' referenced from {origin_path} ({origin_ref}) does not exist in the project (attempted '{destination}')"
                ),
                Some("import the file into the project resources or fix the reference".into()),
            ));
        }
        self.add_dep(
            "resource",
            reference,
            &destination,
            resolved,
            None,
            origin_path,
            origin_ref,
        );
    }

    /// Resolve the ordered scene list. Returns the ordered store
    /// paths, the declared start (id or path), the manifest kind,
    /// the manifest path and the project name.
    fn resolve_order(
        &mut self,
    ) -> (
        Vec<String>,
        Option<String>,
        String,
        Option<String>,
        Option<String>,
    ) {
        let scene_paths_sorted: Vec<String> = self.snapshot.scenes.keys().cloned().collect();
        let path_for_id = |snapshot: &Snapshot, id: &str| -> Option<String> {
            snapshot
                .scenes
                .values()
                .filter(|r| r.doc.scene_id == id)
                .map(|r| r.path.clone())
                .min()
        };
        if let Some(project) = self.snapshot.project.clone() {
            let mut ordered: Vec<String> = Vec::new();
            let mut seen: BTreeSet<String> = BTreeSet::new();
            if !project.scenes.is_empty() {
                for (index, scene_id) in project.scenes.iter().enumerate() {
                    match path_for_id(&self.snapshot, scene_id) {
                        Some(path) => {
                            if seen.insert(path.clone()) {
                                ordered.push(path);
                            }
                        }
                        None => self.diagnostics.push(diagnostic(
                            PlanDiagnosticKind::MissingFile,
                            Some("project.json"),
                            Some(&format!("scenes[{index}]")),
                            Some(scene_id.clone()),
                            format!(
                                "project.json lists scene '{scene_id}' but no scene document with that id exists"
                            ),
                            Some("restore the scene file or remove it from project.json scenes".into()),
                        )),
                    }
                }
                for path in &scene_paths_sorted {
                    if !seen.contains(path) {
                        let scene_id = self.snapshot.scenes[path].doc.scene_id.clone();
                        self.diagnostics.push(diagnostic(
                            PlanDiagnosticKind::UnreachableScene,
                            Some(path),
                            None,
                            Some(scene_id.clone()),
                            format!("scene '{scene_id}' ({path}) is not listed in project.json and is not on the distribution path"),
                            Some("add the scene to project.json scenes to ship it".into()),
                        ));
                        ordered.push(path.clone());
                    }
                }
            } else {
                ordered = scene_paths_sorted;
            }
            return (
                ordered,
                project.active_scene.clone(),
                "project".to_string(),
                Some("project.json".to_string()),
                Some(project.name.clone()),
            );
        }
        if let Some((manifest_path, manifest)) = self.snapshot.campaign.clone() {
            let levels = campaign_levels(&manifest);
            let nexts: BTreeSet<&str> = levels
                .iter()
                .filter_map(|(_, next)| next.as_deref())
                .collect();
            let entry = levels
                .iter()
                .find(|(id, _)| !nexts.contains(id.as_str()))
                .map(|(id, _)| id.clone())
                .or_else(|| levels.first().map(|(id, _)| id.clone()));
            let mut ordered: Vec<String> = Vec::new();
            let mut seen: BTreeSet<String> = BTreeSet::new();
            let mut current = entry.clone();
            let mut visited_ids: BTreeSet<String> = BTreeSet::new();
            while let Some(id) = current.clone() {
                if !visited_ids.insert(id.clone()) {
                    self.diagnostics.push(diagnostic(
                        PlanDiagnosticKind::SemanticLoss,
                        Some(&manifest_path),
                        None,
                        Some(id.clone()),
                        format!(
                            "campaign 'next' chain cycles back to '{id}'; ordering stops there"
                        ),
                        Some("break the cycle in the campaign manifest".into()),
                    ));
                    break;
                }
                match path_for_id(&self.snapshot, &id) {
                    Some(path) => {
                        if seen.insert(path.clone()) {
                            ordered.push(path);
                        }
                    }
                    None => self.diagnostics.push(diagnostic(
                        PlanDiagnosticKind::MissingFile,
                        Some(&manifest_path),
                        None,
                        Some(id.clone()),
                        format!("campaign manifest lists level '{id}' but no scene document with that id exists"),
                        Some("restore the level scene file or fix the manifest".into()),
                    )),
                }
                current = levels
                    .iter()
                    .find(|(level_id, _)| *level_id == id)
                    .and_then(|(_, next)| next.clone());
            }
            for (id, _) in &levels {
                if !visited_ids.contains(id) {
                    if let Some(path) = path_for_id(&self.snapshot, id) {
                        if seen.insert(path.clone()) {
                            self.diagnostics.push(diagnostic(
                                PlanDiagnosticKind::UnreachableScene,
                                Some(&path),
                                None,
                                Some(id.clone()),
                                format!("level '{id}' ({path}) is not reachable from the campaign entry"),
                                Some("link the level into the campaign 'next' chain to ship it in order".into()),
                            ));
                            ordered.push(path);
                        }
                    }
                }
            }
            for path in &scene_paths_sorted {
                if !seen.contains(path) {
                    let scene_id = self.snapshot.scenes[path].doc.scene_id.clone();
                    self.diagnostics.push(diagnostic(
                        PlanDiagnosticKind::UnreachableScene,
                        Some(path),
                        None,
                        Some(scene_id.clone()),
                        format!("scene '{scene_id}' ({path}) is not part of the campaign"),
                        Some("add the scene to the campaign manifest to ship it".into()),
                    ));
                    ordered.push(path.clone());
                }
            }
            let project_name = manifest
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| {
                    manifest
                        .get("campaign")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
            return (
                ordered,
                entry,
                "campaign".to_string(),
                Some(manifest_path),
                project_name,
            );
        }
        (scene_paths_sorted, None, "bare".to_string(), None, None)
    }

    /// Declared transitions: campaign `next` edges and world links.
    fn resolve_transitions(&mut self) -> Vec<PlanTransition> {
        let mut transitions: Vec<PlanTransition> = Vec::new();
        let path_by_id: HashMap<String, String> = self
            .snapshot
            .scenes
            .values()
            .map(|r| (r.doc.scene_id.clone(), r.path.clone()))
            .collect();
        if let Some((manifest_path, manifest)) = self.snapshot.campaign.clone() {
            for (index, (id, next)) in campaign_levels(&manifest).into_iter().enumerate() {
                if let Some(next) = next {
                    let to_path = path_by_id.get(&next).cloned();
                    if to_path.is_none() {
                        self.diagnostics.push(diagnostic(
                            PlanDiagnosticKind::MissingFile,
                            Some(&manifest_path),
                            Some(&format!("levels[{index}].next")),
                            Some(next.clone()),
                            format!("campaign level '{id}' transitions to '{next}', which has no scene document"),
                            Some("restore the destination scene or fix the 'next' link".into()),
                        ));
                    }
                    transitions.push(PlanTransition {
                        from_scene_id: id.clone(),
                        to_scene_id: next,
                        from_path: path_by_id.get(&id).cloned(),
                        to_path,
                        via: "campaign_next".to_string(),
                        origin_path: manifest_path.clone(),
                    });
                }
            }
        }
        let worlds: Vec<(String, WorldDocument)> = self
            .snapshot
            .worlds
            .iter()
            .map(|(path, world)| (path.clone(), world.clone()))
            .collect();
        for (world_path, world) in worlds {
            let mut level_destination: HashMap<String, String> = HashMap::new();
            for level in &world.levels {
                let reference = document_path_str(&level.asset_ref);
                let found = self.find_asset(&reference);
                let (destination, resolved) = match &found {
                    Some((path, _)) => (path.clone(), true),
                    None => {
                        let attempted = reference.clone();
                        self.snapshot.input_revision(self.store, &attempted);
                        (attempted, self.snapshot.paths.contains(&reference))
                    }
                };
                if !resolved {
                    self.diagnostics.push(diagnostic(
                        PlanDiagnosticKind::MissingFile,
                        Some(&world_path),
                        Some(&format!("levels[{}].asset_ref", level.level_id)),
                        Some(reference.clone()),
                        format!(
                            "world '{}' references missing level asset '{reference}'",
                            world.id.as_str()
                        ),
                        Some("restore the level asset or fix the world link".into()),
                    ));
                }
                self.add_dep(
                    "scene_asset",
                    &reference,
                    &destination,
                    resolved,
                    None,
                    &world_path,
                    &format!("levels[{}].asset_ref", level.level_id),
                );
                if let Some((path, _)) = found {
                    self.asset_queue.push_back(path);
                }
                level_destination.insert(level.level_id.clone(), destination);
            }
            for link in &world.links {
                transitions.push(PlanTransition {
                    from_scene_id: link.from.clone(),
                    to_scene_id: link.to.clone(),
                    from_path: level_destination.get(&link.from).cloned(),
                    to_path: level_destination.get(&link.to).cloned(),
                    via: "world_link".to_string(),
                    origin_path: world_path.clone(),
                });
            }
            self.add_dep(
                "world",
                world.id.as_str(),
                &world_path,
                true,
                None,
                &world_path,
                "id",
            );
        }
        transitions.sort_by(|a, b| {
            (&a.origin_path, &a.from_scene_id, &a.to_scene_id, &a.via).cmp(&(
                &b.origin_path,
                &b.from_scene_id,
                &b.to_scene_id,
                &b.via,
            ))
        });
        transitions
    }

    /// The manifest `distribution` block, when present:
    /// `(profile, target, template store path)`.
    fn manifest_distribution(&self) -> (Option<String>, Option<String>, Option<String>) {
        let raw = match (&self.snapshot.project_raw, &self.snapshot.campaign) {
            (Some(project), None) => Some(project.clone()),
            (None, Some((_, campaign))) => Some(campaign.clone()),
            (Some(project), Some(_)) => Some(project.clone()),
            (None, None) => None,
        };
        let Some(distribution) = raw.and_then(|v| v.get("distribution").cloned()) else {
            return (None, None, None);
        };
        let pick = |key: &str| {
            distribution
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        (pick("profile"), pick("target"), pick("template"))
    }

    /// Resolve the distribution profile and its template,
    /// raising `missing_template` when the destination has none.
    fn resolve_profile(&mut self, request: &GamePlanRequest) -> PlanProfile {
        let (manifest_profile, manifest_target, manifest_template) = self.manifest_distribution();
        let name = request
            .profile
            .clone()
            .or(manifest_profile)
            .unwrap_or_else(|| "desktop".to_string());
        let target = request
            .target
            .clone()
            .or(manifest_target)
            .unwrap_or_else(|| "linux".to_string());
        self.plan_destination = format!(
            "{} (profile '{name}', target '{target}')",
            LogicDestination::Export.as_str()
        );
        let declaration = request
            .template
            .clone()
            .or_else(|| manifest_template.map(TemplateRequest::StorePath));
        let template = match &declaration {
            Some(TemplateRequest::StorePath(path)) => {
                let resolved = self.snapshot.paths.contains(path);
                if !resolved {
                    self.snapshot.input_revision(self.store, path);
                }
                Some(PlanTemplate {
                    kind: "store_path".to_string(),
                    reference: path.clone(),
                    resolved,
                })
            }
            Some(TemplateRequest::HostPath(path)) => Some(PlanTemplate {
                kind: "host_path".to_string(),
                reference: path.to_string_lossy().into_owned(),
                resolved: path.exists(),
            }),
            None => None,
        };
        match &template {
            None => self.diagnostics.push(diagnostic(
                PlanDiagnosticKind::MissingTemplate,
                self.snapshot
                    .project_raw
                    .as_ref()
                    .map(|_| "project.json")
                    .or_else(|| self.snapshot.campaign.as_ref().map(|(p, _)| p.as_str())),
                None,
                Some(target.clone()),
                format!("distribution profile '{name}' (target '{target}') has no player template"),
                Some(
                    "pass --template <player-template> or set distribution.template in the project manifest"
                        .into(),
                ),
            )),
            Some(declared) if !declared.resolved => self.diagnostics.push(diagnostic(
                PlanDiagnosticKind::MissingTemplate,
                None,
                None,
                Some(declared.reference.clone()),
                format!(
                    "distribution profile '{name}' (target '{target}') declares template '{}' but it does not exist",
                    declared.reference
                ),
                Some("point the template at an existing precompiled player template".into()),
            )),
            Some(_) => {}
        }
        PlanProfile {
            name,
            target,
            template,
        }
    }

    /// Queue a scene asset body for walking (once).
    fn enqueue_asset(&mut self, path: String) {
        if !self.assets_done.contains(&path) && !self.asset_queue.contains(&path) {
            self.asset_queue.push_back(path);
        }
    }

    /// Queue a logic graph body for walking (once).
    fn enqueue_logic(&mut self, path: String) {
        if !self.logic_done.contains(&path) && !self.logic_queue.contains(&path) {
            self.logic_queue.push_back(path);
        }
    }

    /// Link a scene-asset reference: dependency record plus a
    /// walk enqueue, or a `missing_file` diagnostic.
    fn link_asset(
        &mut self,
        reference: &str,
        variant: Option<String>,
        origin_path: &str,
        origin_ref: &str,
    ) {
        match self.find_asset(reference) {
            Some((destination, _)) => {
                self.add_dep(
                    "scene_asset",
                    reference,
                    &destination,
                    true,
                    variant,
                    origin_path,
                    origin_ref,
                );
                self.enqueue_asset(destination);
            }
            None => {
                let attempted = format!("assets/{reference}.asset.json");
                self.snapshot.input_revision(self.store, &attempted);
                self.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::MissingFile,
                    Some(origin_path),
                    Some(origin_ref),
                    Some(reference.to_string()),
                    format!("scene asset '{reference}' referenced from {origin_path} ({origin_ref}) does not exist in the project (attempted '{attempted}')"),
                    Some("restore the scene asset or fix the reference".into()),
                ));
                self.add_dep(
                    "scene_asset",
                    reference,
                    &attempted,
                    false,
                    variant,
                    origin_path,
                    origin_ref,
                );
            }
        }
    }

    /// Link a logic-graph reference: dependency record plus a
    /// walk enqueue, or a `missing_file` diagnostic.
    fn link_logic(
        &mut self,
        reference: &str,
        origin_path: &str,
        origin_ref: &str,
        scene_label: &str,
        actor_label: &str,
    ) {
        match self.find_logic(reference) {
            Some((destination, _)) => {
                self.logic_bindings
                    .entry(destination.clone())
                    .or_default()
                    .push(LogicBindingSite {
                        scene_label: scene_label.to_string(),
                        scene_path: origin_path.to_string(),
                        actor_label: actor_label.to_string(),
                    });
                self.add_dep(
                    "logic_graph",
                    reference,
                    &destination,
                    true,
                    None,
                    origin_path,
                    origin_ref,
                );
                self.enqueue_logic(destination);
            }
            None => {
                let attempted = format!("logic_graphs/{reference}.logic.json");
                self.snapshot.input_revision(self.store, &attempted);
                self.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::MissingFile,
                    Some(origin_path),
                    Some(origin_ref),
                    Some(reference.to_string()),
                    format!("logic graph '{reference}' referenced from {origin_path} ({origin_ref}) does not exist in the project (attempted '{attempted}')"),
                    Some("restore the logic graph or fix the binding".into()),
                ));
                self.add_dep(
                    "logic_graph",
                    reference,
                    &attempted,
                    false,
                    None,
                    origin_path,
                    origin_ref,
                );
            }
        }
    }

    /// Scan every component of one entity list (scene or asset
    /// body) for schema support, asset references and declared
    /// dynamic resources.
    fn scan_components(
        &mut self,
        components: &[editor_model::component::ComponentInstance],
        origin_path: &str,
        entity_label: &str,
        scene_label: &str,
    ) {
        for component in components {
            let type_id = component.type_id.as_str().to_string();
            let base_ref = format!("entities[{entity_label}].components[{type_id}]");
            let Some(schema) = self.schemas.get(&type_id).cloned() else {
                self.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::UnsupportedPlugin,
                    Some(origin_path),
                    Some(&base_ref),
                    Some(type_id.clone()),
                    format!("component '{type_id}' has no schema in this project (plugin not installed?)"),
                    Some(format!(
                        "install the kit/plugin providing '{type_id}' or remove the component"
                    )),
                ));
                self.add_component_omission(origin_path, &base_ref, &type_id, None);
                let mut refs: Vec<(String, String)> = Vec::new();
                collect_unknown_resource_refs(&component.values, &base_ref, &mut refs);
                for (reference, origin_ref) in refs {
                    self.add_resource_dep(&reference, origin_path, &origin_ref);
                }
                continue;
            };
            if let Some((schema_path, _)) = self.snapshot.project_schemas.get(&type_id) {
                let schema_path = schema_path.clone();
                self.add_dep(
                    "schema",
                    &type_id,
                    &schema_path,
                    true,
                    None,
                    origin_path,
                    &base_ref,
                );
            }
            if !schema.exports_to_bevy {
                *self
                    .semantic_loss
                    .entry((origin_path.to_string(), type_id.clone()))
                    .or_default() += 1;
            }
            self.add_component_omission(origin_path, &base_ref, &type_id, Some(&schema));
            if schema.kind == SchemaKind::SceneComponent
                && let Some(bound) = &schema.bound_scene_asset_ref
            {
                let bound = bound.clone();
                let origin_ref = format!("{base_ref}.bound_scene_asset_ref");
                self.link_asset(&bound, None, origin_path, &origin_ref);
            }
            for field in &schema.fields {
                if field.field_type != FieldType::AssetReference {
                    continue;
                }
                if let Some(reference) = component
                    .values
                    .get(&field.name)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    let reference = reference.to_string();
                    let origin_ref = format!("{base_ref}.values.{}", field.name);
                    if type_id == "editor.LogicBinding" {
                        self.link_logic(
                            &reference,
                            origin_path,
                            &origin_ref,
                            scene_label,
                            entity_label,
                        );
                    } else {
                        self.add_resource_dep(&reference, origin_path, &origin_ref);
                    }
                }
            }
            let mut refs: Vec<(String, String)> = Vec::new();
            collect_dynamic_refs(&component.values, &base_ref, &mut refs);
            for (reference, origin_ref) in refs {
                self.add_resource_dep(&reference, origin_path, &origin_ref);
            }
        }
    }

    /// Walk one scene document: instances, declared dynamic
    /// resources and every entity's components.
    fn scan_scene(&mut self, path: &str) {
        let Some(record) = self.snapshot.scenes.get(path) else {
            return;
        };
        let doc = record.doc.clone();
        for (instance_id, instance) in &doc.instances {
            let origin_ref = format!("instances[{}].asset_ref", instance_id.as_str());
            let variant = format!("asset_version_seen={}", instance.asset_version_seen);
            match self.find_asset(instance.asset_ref.as_str()) {
                Some((destination, asset)) => {
                    // TASK-814 AC3 (negative control): a mandatory
                    // instance whose asset cannot be composed blocks
                    // execution/delivery with its route and field —
                    // `logic`-role assets are not instance-composable
                    // (TASK-782), so placing one is unsupported, not
                    // merely missing.
                    if asset.role == editor_model::scene_asset::SceneAssetRole::Logic {
                        self.diagnostics.push(diagnostic(
                            PlanDiagnosticKind::UnsupportedPlugin,
                            Some(path),
                            Some(&origin_ref),
                            Some(instance.asset_ref.as_str().to_string()),
                            format!(
                                "instance {} references '{}' whose role is 'logic', which is not instance-composable; the mandatory instance cannot be executed or delivered",
                                instance_id.as_str(),
                                instance.asset_ref.as_str()
                            ),
                            Some(
                                "place a composable scene asset (actor, fragment, level, screen, ui or effect) instead"
                                    .into(),
                            ),
                        ));
                    }
                    // TASK-814: a resolvable placed instance is
                    // preserved verbatim by conversion, but no
                    // runtime route composes it today (the preview's
                    // `effective_values` is the only composition), so
                    // its behaviour is a mandatory omission on every
                    // destination until runtime composition lands.
                    self.add_omission(
                        path,
                        &origin_ref,
                        instance.asset_ref.as_str(),
                        OmissionImpact::MandatoryBehavior,
                        OmissionImpact::MandatoryBehavior,
                        OmissionImpact::MandatoryBehavior,
                    );
                    if asset.version != instance.asset_version_seen {
                        self.diagnostics.push(diagnostic(
                            PlanDiagnosticKind::SemanticLoss,
                            Some(path),
                            Some(&origin_ref),
                            Some(instance.asset_ref.as_str().to_string()),
                            format!(
                                "instance {} pins asset '{}' v{} but the asset is v{}; overrides may be stale on export",
                                instance_id.as_str(),
                                instance.asset_ref.as_str(),
                                instance.asset_version_seen,
                                asset.version
                            ),
                            Some("re-place the instance to refresh the pinned asset version".into()),
                        ));
                    }
                    self.add_dep(
                        "scene_asset",
                        instance.asset_ref.as_str(),
                        &destination,
                        true,
                        Some(variant),
                        path,
                        &origin_ref,
                    );
                    self.enqueue_asset(destination);
                }
                None => {
                    self.link_asset(
                        instance.asset_ref.as_str(),
                        Some(variant),
                        path,
                        &origin_ref,
                    );
                    // The missing-asset diagnostic above already
                    // blocks; record the same route as a mandatory
                    // omission so the per-destination report names it.
                    self.add_omission(
                        path,
                        &origin_ref,
                        instance.asset_ref.as_str(),
                        OmissionImpact::MandatoryBehavior,
                        OmissionImpact::MandatoryBehavior,
                        OmissionImpact::MandatoryBehavior,
                    );
                }
            }
            if !instance.orphaned_component_overrides.is_empty() {
                self.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::SemanticLoss,
                    Some(path),
                    Some(&format!(
                        "instances[{}].orphaned_component_overrides",
                        instance_id.as_str()
                    )),
                    Some(instance.asset_ref.as_str().to_string()),
                    format!(
                        "instance {} carries {} orphaned override(s) whose targets no longer exist; they will be dropped on export",
                        instance_id.as_str(),
                        instance.orphaned_component_overrides.len()
                    ),
                    Some("remove the orphaned overrides or restore their targets".into()),
                ));
            }
        }
        // TASK-814 AC3: an entity list emptied by upstream data
        // loss must not read as success — name the field route.
        // (A project with no scenes at all already blocks via
        // `invalid_start_scene`; this covers the per-scene case.)
        if doc.entities.is_empty() {
            self.diagnostics.push(diagnostic(
                PlanDiagnosticKind::SemanticLoss,
                Some(path),
                Some("entities"),
                Some(doc.scene_id.clone()),
                format!(
                    "scene '{}' ({path}) declares no entities; an empty entity list does not count as shipped content and may indicate upstream data loss",
                    doc.scene_id
                ),
                Some("restore the scene entities or remove the scene from the distribution".into()),
            ));
        }
        self.add_extension_omissions(path, &doc.extension_data);
        if let Some(Value::Array(items)) = doc.extension_data.get("dynamic_resources") {
            for (index, item) in items.iter().enumerate() {
                if let Some(reference) = item.as_str().filter(|s| !s.is_empty()) {
                    let reference = reference.to_string();
                    let origin_ref = format!("dynamic_resources[{index}]");
                    self.add_resource_dep(&reference, path, &origin_ref);
                }
            }
        }
        for entity in &doc.entities {
            let label = entity.id.as_str().to_string();
            self.scan_components(&entity.components, path, &label, &doc.scene_id);
        }
    }

    /// Walk one scene asset body: every entity's components.
    fn scan_asset_body(&mut self, path: &str) {
        let found = self
            .snapshot
            .assets_by_logical
            .values()
            .find(|(candidate, _)| candidate == path)
            .map(|(_, doc)| doc.clone());
        let Some(doc) = found else {
            return;
        };
        // TASK-814: asset-level fields the routes cannot fully
        // carry — layer kinds the entity loader does not spawn,
        // placed-instance layers it does not compose, dangling or
        // custom relationships, and rig/clip extensions.
        {
            use OmissionImpact::{MandatoryBehavior, VisualDegradation};
            use editor_model::scene_asset::{LevelLayer, RelationshipKind};
            for (index, layer) in doc.layers.iter().enumerate() {
                let (reference, impact) = match layer {
                    LevelLayer::SceneInstance(inner) => (
                        format!("layers.scene_instance:{}", inner.name),
                        MandatoryBehavior,
                    ),
                    LevelLayer::Tile(inner) => {
                        (format!("layers.tile:{}", inner.name), VisualDegradation)
                    }
                    LevelLayer::Auto(inner) => {
                        (format!("layers.auto:{}", inner.name), VisualDegradation)
                    }
                    LevelLayer::IntGrid(inner) => {
                        (format!("layers.int_grid:{}", inner.name), VisualDegradation)
                    }
                };
                let origin_ref = format!("layers[{index}]");
                self.add_omission(path, &origin_ref, &reference, impact, impact, impact);
            }
            let known: BTreeSet<&str> = doc.entities.iter().map(|e| e.local_id.as_str()).collect();
            for relationship in &doc.relationships {
                let from = relationship.from_local_id.as_str();
                let to = relationship.to_local_id.as_str();
                let (origin_ref, reference) = match &relationship.kind {
                    RelationshipKind::Child => {
                        if known.contains(from) && known.contains(to) {
                            continue;
                        }
                        (
                            format!("relationships.child:{from}->{to}"),
                            format!("relationships.child.dangling:{from}->{to}"),
                        )
                    }
                    RelationshipKind::Custom(name) => (
                        format!("relationships.custom:{from}->{to}"),
                        format!("relationships.custom:{name}:{from}->{to}"),
                    ),
                };
                self.add_omission(
                    path,
                    &origin_ref,
                    &reference,
                    MandatoryBehavior,
                    MandatoryBehavior,
                    MandatoryBehavior,
                );
            }
        }
        self.add_extension_omissions(path, &doc.extension_data);
        for entity in &doc.entities {
            let label = entity.local_id.as_str().to_string();
            self.scan_components(&entity.components, path, &label, &doc.logical_path);
        }
    }

    /// Walk one logic graph body: per-node support in the export
    /// destination, derived from the real executor (TASK-593).
    ///
    /// A graph is only walked when a binding uses it, so an unused
    /// graph never blocks another scene. Each unsupported node is
    /// reported once per binding site, naming the scene, actor,
    /// node and destination, before any package is assembled. The
    /// diagnostic kind/code stay `unsupported_controller` (TASK-577):
    /// rust-controller nodes, node types with no seeded executor,
    /// actuators whose output the template never applies, and
    /// sensors whose input is inert outside the preview all share
    /// it, distinguished by the message detail.
    fn scan_logic_body(&mut self, path: &str) {
        let found = self
            .snapshot
            .logic_by_logical
            .values()
            .find(|(candidate, _)| candidate == path)
            .map(|(_, doc)| doc.clone());
        let Some(doc) = found else {
            return;
        };
        let mut sites: Vec<LogicBindingSite> =
            self.logic_bindings.get(path).cloned().unwrap_or_default();
        if sites.is_empty() {
            sites.push(LogicBindingSite {
                scene_label: path.to_string(),
                scene_path: path.to_string(),
                actor_label: "<unknown actor>".to_string(),
            });
        }
        sites.sort_by(|a, b| {
            (&a.scene_path, &a.scene_label, &a.actor_label).cmp(&(
                &b.scene_path,
                &b.scene_label,
                &b.actor_label,
            ))
        });
        for node in &doc.nodes {
            let node_type = node.node_type_id.as_str();
            let origin_ref = format!("nodes[{}]", node.node_id.as_str());
            // Classify the export problem, if any: (reference, detail, hint).
            let (reference, detail, hint): (String, String, String) = if node_type
                == "rust-controller"
            {
                let controller = node
                    .controller_id
                    .clone()
                    .unwrap_or_else(|| "<missing controller_id>".to_string());
                (
                    controller.clone(),
                    format!("rust-controller node '{}' needs compiled controller '{controller}', which the distribution template does not provide yet", node.node_id.as_str()),
                    "replace the node with a supported logic node or ship the controller with the template".to_string(),
                )
            } else {
                match node_type_support(node_type) {
                    Some(support) if support.export == DestinationSupport::Works => continue,
                    Some(support) => {
                        let (detail, hint) = match support.export {
                            DestinationSupport::EvaluatesNotApplied => (
                                format!("node type '{node_type}' evaluates but its actuator output is not applied by the distribution template (play-window consumes only impulse and velocity outputs)"),
                                "replace the node with an actuator the template applies or extend the player template before shipping".to_string(),
                            ),
                            DestinationSupport::EvaluatesInert => (
                                format!("node type '{node_type}' evaluates on an inert sensor input outside the editor preview, so it can never fire in the exported game"),
                                "drive the graph from a sensor with a live template input or extend the player template before shipping".to_string(),
                            ),
                            DestinationSupport::Works => unreachable!("guarded above"),
                        };
                        (node_type.to_string(), detail, hint)
                    }
                    None => {
                        let detail = if self.node_types.contains(node_type) {
                            format!(
                                "logic node type '{node_type}' has an authoring descriptor but no executor in the supported node catalog"
                            )
                        } else {
                            format!(
                                "logic node type '{node_type}' is not in the supported node catalog"
                            )
                        };
                        (
                            node_type.to_string(),
                            detail,
                            "use a built-in node type or register the plugin node with the template"
                                .to_string(),
                        )
                    }
                }
            };
            for site in &sites {
                self.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::UnsupportedController,
                    Some(path),
                    Some(&origin_ref),
                    Some(reference.clone()),
                    format!(
                        "logic node '{}' (type '{node_type}') bound to actor '{}' in scene '{}' ({}) via graph '{path}' is not supported in destination '{}': {detail}",
                        node.node_id.as_str(),
                        site.actor_label,
                        site.scene_label,
                        site.scene_path,
                        self.plan_destination,
                    ),
                    Some(hint.clone()),
                ));
            }
        }
    }

    /// Drain the asset/logic worklists transitively.
    fn walk(&mut self) {
        loop {
            let mut progressed = false;
            while let Some(path) = self.asset_queue.pop_front() {
                if self.assets_done.insert(path.clone()) {
                    self.scan_asset_body(&path);
                    progressed = true;
                }
            }
            while let Some(path) = self.logic_queue.pop_front() {
                if self.logic_done.insert(path.clone()) {
                    self.scan_logic_body(&path);
                    progressed = true;
                }
            }
            if !progressed || (self.asset_queue.is_empty() && self.logic_queue.is_empty()) {
                break;
            }
        }
    }

    /// Campaign-manifest declared resources (audio sounds).
    fn add_campaign_resources(&mut self) {
        let Some((manifest_path, manifest)) = self.snapshot.campaign.clone() else {
            return;
        };
        let Some(sounds) = manifest
            .get("audio")
            .and_then(|audio| audio.get("sounds"))
            .and_then(Value::as_object)
        else {
            return;
        };
        for (name, sound) in sounds {
            if let Some(file) = sound.get("file").and_then(Value::as_str) {
                let origin_ref = format!("audio.sounds.{name}.file");
                self.add_resource_dep(file, &manifest_path, &origin_ref);
            }
        }
    }

    /// Flush aggregated semantic-loss occurrences as warnings.
    fn flush_semantic_loss(&mut self) {
        let aggregated: Vec<((String, String), usize)> = self
            .semantic_loss
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        for ((path, type_id), count) in aggregated {
            self.diagnostics.push(diagnostic(
                PlanDiagnosticKind::SemanticLoss,
                Some(&path),
                None,
                Some(type_id.clone()),
                format!("{count} occurrence(s) of editorial-only component '{type_id}' in {path} export without semantics (dropped on distribution)"),
                Some("no action needed; noted for export fidelity".into()),
            ));
        }
    }
}

/// Campaign levels as `(id, next)` pairs in file order.
fn campaign_levels(manifest: &Value) -> Vec<(String, Option<String>)> {
    manifest
        .get("levels")
        .and_then(Value::as_array)
        .map(|levels| {
            levels
                .iter()
                .filter_map(|level| {
                    level.get("id").and_then(Value::as_str).map(|id| {
                        (
                            id.to_string(),
                            level
                                .get("next")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        )
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Render a `DocumentPath` reference string.
fn document_path_str(path: &editor_model::ids::DocumentPath) -> String {
    serde_json::to_value(path)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Collect declared dynamic resource references: string or
/// string-array payloads under the dynamic container keys.
fn collect_dynamic_refs(value: &Value, base_ref: &str, out: &mut Vec<(String, String)>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                let inner_ref = format!("{base_ref}.{key}");
                if DYNAMIC_RESOURCE_KEYS.contains(&key.as_str()) {
                    match inner {
                        Value::String(reference) if !reference.is_empty() => {
                            out.push((reference.clone(), inner_ref));
                        }
                        Value::Array(items) => {
                            for (index, item) in items.iter().enumerate() {
                                if let Some(reference) = item.as_str().filter(|s| !s.is_empty()) {
                                    out.push((
                                        reference.to_string(),
                                        format!("{inner_ref}[{index}]"),
                                    ));
                                }
                            }
                        }
                        _ => {}
                    }
                } else {
                    collect_dynamic_refs(inner, &inner_ref, out);
                }
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                collect_dynamic_refs(item, &format!("{base_ref}[{index}]"), out);
            }
        }
        _ => {}
    }
}

/// Best-effort resource references inside an unsupported
/// component's values: singular asset-ish keys holding media
/// paths.
fn collect_unknown_resource_refs(value: &Value, base_ref: &str, out: &mut Vec<(String, String)>) {
    const SINGULAR_KEYS: &[&str] = &[
        "asset", "file", "path", "resource", "image", "sprite", "audio", "sound",
    ];
    fn has_media_ext(reference: &str) -> bool {
        let ext = reference
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        SUPPORTED_GRAPHIC_EXTS.contains(&ext.as_str())
            || SUPPORTED_AUDIO_EXTS.contains(&ext.as_str())
            || UNSUPPORTED_MEDIA_EXTS.contains(&ext.as_str())
    }
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                let inner_ref = format!("{base_ref}.{key}");
                if SINGULAR_KEYS.contains(&key.as_str()) {
                    match inner {
                        Value::String(reference)
                            if !reference.is_empty() && has_media_ext(reference) =>
                        {
                            out.push((reference.clone(), inner_ref));
                        }
                        Value::Array(items) => {
                            for (index, item) in items.iter().enumerate() {
                                if let Some(reference) =
                                    item.as_str().filter(|s| !s.is_empty() && has_media_ext(s))
                                {
                                    out.push((
                                        reference.to_string(),
                                        format!("{inner_ref}[{index}]"),
                                    ));
                                }
                            }
                        }
                        _ => {}
                    }
                } else {
                    collect_unknown_resource_refs(inner, &inner_ref, out);
                }
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                collect_unknown_resource_refs(item, &format!("{base_ref}[{index}]"), out);
            }
        }
        _ => {}
    }
}

/// Resolve a dry-run distribution plan from a snapshot of the
/// project store. Read-only: only `list`/`read`/`exists` are
/// issued against the store.
pub fn build_game_plan(
    store: &dyn ProjectStore,
    request: &GamePlanRequest,
) -> Result<GamePlan, GamePlanError> {
    let mut resolver = Resolver::new(store)?;
    let (ordered_paths, manifest_declared_start, manifest_kind, manifest_path, project_name) =
        resolver.resolve_order();

    let mut scenes: Vec<PlanScene> = Vec::new();
    for path in &ordered_paths {
        let scene_info = resolver.snapshot.scenes.get(path).map(|record| {
            (
                record.doc.scene_id.clone(),
                PlanScene {
                    scene_id: record.doc.scene_id.clone(),
                    name: record.doc.name.clone(),
                    path: path.clone(),
                    revision: record.revision.clone(),
                    source_kind: default_saved_source_kind(),
                    entity_count: record.doc.entities.len(),
                },
            )
        });
        if let Some((scene_id, plan_scene)) = scene_info {
            scenes.push(plan_scene);
            let (origin_path, origin_ref) = match &manifest_path {
                Some(manifest) => (manifest.clone(), "scenes".to_string()),
                None => (path.clone(), "scene_id".to_string()),
            };
            resolver.add_dep(
                "scene",
                &scene_id,
                path,
                true,
                None,
                &origin_path,
                &origin_ref,
            );
        }
    }

    let transitions = resolver.resolve_transitions();
    let profile = resolver.resolve_profile(request);

    let declared_start = request.start_scene.clone().or(manifest_declared_start);
    let mut start_scene: Option<PlanScene> = None;
    match &declared_start {
        Some(declared) => {
            start_scene = scenes
                .iter()
                .find(|scene| scene.scene_id == *declared || scene.path == *declared)
                .cloned();
            if start_scene.is_none() {
                let (origin_ref, hint) = if request.start_scene.is_some() {
                    (
                        None,
                        "pass an existing scene id or store path as the start scene".to_string(),
                    )
                } else if manifest_kind == "project" {
                    (
                        Some("active_scene".to_string()),
                        "fix active_scene in project.json to name an existing scene".to_string(),
                    )
                } else {
                    (
                        Some("levels".to_string()),
                        "fix the campaign entry level to name an existing scene".to_string(),
                    )
                };
                resolver.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::InvalidStartScene,
                    manifest_path.as_deref(),
                    origin_ref.as_deref(),
                    Some(declared.clone()),
                    format!(
                        "start scene '{declared}' does not resolve to any scene in the project"
                    ),
                    Some(hint),
                ));
            }
        }
        None => {
            if scenes.is_empty() {
                resolver.diagnostics.push(diagnostic(
                    PlanDiagnosticKind::InvalidStartScene,
                    manifest_path.as_deref(),
                    None,
                    None,
                    "the project has no scenes to start from".to_string(),
                    Some("add at least one scene document to the project".into()),
                ));
            }
        }
    }
    if start_scene.is_none() {
        start_scene = scenes.first().cloned();
    }

    resolver.add_campaign_resources();
    for path in &ordered_paths {
        resolver.scan_scene(path);
    }
    resolver.walk();
    resolver.flush_semantic_loss();

    let mut dependencies: Vec<DepRecord> = Vec::new();
    for (key, mut record) in resolver.deps {
        record.origins = resolver
            .dep_origins
            .get(&key)
            .map(|set| set.iter().cloned().collect())
            .unwrap_or_default();
        dependencies.push(record);
    }
    dependencies.sort_by(|a, b| {
        (&a.kind, &a.destination, &a.variant, &a.reference).cmp(&(
            &b.kind,
            &b.destination,
            &b.variant,
            &b.reference,
        ))
    });

    let mut diagnostics = resolver.diagnostics;
    diagnostics.sort_by(|a, b| {
        (
            a.code.as_str(),
            a.origin_path.as_deref().unwrap_or(""),
            a.origin_ref.as_deref().unwrap_or(""),
            a.reference.as_deref().unwrap_or(""),
            a.message.as_str(),
        )
            .cmp(&(
                b.code.as_str(),
                b.origin_path.as_deref().unwrap_or(""),
                b.origin_ref.as_deref().unwrap_or(""),
                b.reference.as_deref().unwrap_or(""),
                b.message.as_str(),
            ))
    });
    diagnostics.dedup_by(|a, b| {
        a.kind == b.kind
            && a.origin_path == b.origin_path
            && a.origin_ref == b.origin_ref
            && a.reference == b.reference
            && a.message == b.message
    });

    let inputs: Vec<PlanInput> = resolver
        .snapshot
        .inputs
        .iter()
        .map(|(path, revision)| PlanInput {
            path: path.clone(),
            revision: revision.clone(),
        })
        .collect();
    // TASK-618 belt-and-braces: provenance never enters the
    // playable fingerprint even if a lazy read recorded it.
    let fingerprint_value = Value::Object(
        resolver
            .snapshot
            .inputs
            .iter()
            .filter(|(path, _)| !is_non_playable_store_path(path))
            .map(|(path, revision)| (path.clone(), Value::String(revision.clone())))
            .collect(),
    );
    let fingerprint = revision_of_json_value(&fingerprint_value);
    let mut excluded_non_playable = resolver.snapshot.excluded_non_playable.clone();
    excluded_non_playable.sort();
    excluded_non_playable.dedup();

    // TASK-814: the omission map is keyed by
    // (origin path, origin ref, reference), so iteration is already
    // in the report's deterministic order.
    let omissions: Vec<PlanOmission> = resolver.omissions.into_values().collect();

    let blocking_errors = diagnostics
        .iter()
        .filter(|d| matches!(d.severity, PlanDiagnosticSeverity::Error))
        .count();
    let warnings = diagnostics
        .iter()
        .filter(|d| matches!(d.severity, PlanDiagnosticSeverity::Warning))
        .count();
    let unresolved_count = dependencies.iter().filter(|d| !d.resolved).count();
    let summary = PlanSummary {
        blocking_errors,
        warnings,
        scene_count: scenes.len(),
        dependency_count: dependencies.len(),
        unresolved_count,
    };

    Ok(GamePlan {
        plan_version: "1".to_string(),
        profile,
        project_name,
        manifest_kind,
        manifest_path,
        declared_start,
        start_scene,
        scenes,
        transitions,
        dependencies,
        diagnostics,
        omissions,
        inputs,
        excluded_non_playable,
        fingerprint,
        summary,
    })
}

/// Whether `plan` is still current for the store snapshot: the
/// plan is re-resolved from scratch and the fingerprints are
/// compared, so changing any dependency file (or manifest,
/// scene, asset, logic graph or schema) invalidates it.
pub fn fingerprint_is_current(
    store: &dyn ProjectStore,
    request: &GamePlanRequest,
    plan: &GamePlan,
) -> Result<bool, GamePlanError> {
    let fresh = build_game_plan(store, request)?;
    Ok(fresh.fingerprint == plan.fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::in_memory::InMemoryProjectStore;

    fn scene_bytes(x: f64) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "version": "0.1",
            "scene_id": "main",
            "name": "Main",
            "entities": [{
                "id": "p", "local_id": "p", "name": "Player",
                "components": [
                    {"type_id": "editor.Transform2D", "values": {"x": x, "y": -3}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": "hero.png"}}
                ]
            }]
        }))
        .expect("scene json")
    }

    fn base_store() -> InMemoryProjectStore {
        let store = InMemoryProjectStore::new();
        store
            .write(
                "project.json",
                br#"{"version":"0.1","name":"Test","scenes":["main"],"active_scene":"main"}"#,
                true,
            )
            .expect("project.json");
        store
            .write("scenes/main.scene.json", &scene_bytes(12.5), true)
            .expect("scene");
        store
            .write("resources/hero.png", b"png-bytes", true)
            .expect("resource");
        store
            .write("tpl/player", b"player", true)
            .expect("template");
        store
    }

    fn plan_request() -> GamePlanRequest {
        GamePlanRequest {
            template: Some(TemplateRequest::StorePath("tpl/player".to_string())),
            ..Default::default()
        }
    }

    /// TASK-618 (L17-17): editor panel preferences and transfer
    /// receipts are provenance, never playable data. Adding or
    /// changing them must not move the playable identity.
    #[test]
    fn playable_identity_ignores_editor_prefs_and_transfer_receipts() {
        let clean = build_game_plan(&base_store(), &plan_request()).expect("clean plan");

        let store = base_store();
        store
            .write(
                "dock-prefs.json",
                br#"{"schemaVersion":4,"left":{"width":999}}"#,
                true,
            )
            .expect("dock prefs");
        store
            .write(
                "build-export-handoff.json",
                br#"{"format":"bevy2d-build-export-handoff","excluded":[{"path":"dock-prefs.json","reason":"editor UI"}]}"#,
                true,
            )
            .expect("build receipt");
        store
            .write(
                "play-window-handoff.json",
                br#"{"format":"bevy2d-play-window-handoff","excluded":[]}"#,
                true,
            )
            .expect("play receipt");
        store
            .write(
                "backup-manifest.json",
                br#"{"format":"bevy2d-project-backup","files":[]}"#,
                true,
            )
            .expect("backup manifest");
        let dressed = build_game_plan(&store, &plan_request()).expect("dressed plan");

        assert_eq!(
            dressed.fingerprint, clean.fingerprint,
            "editor prefs/receipts must not move the playable fingerprint"
        );
        for input in &dressed.inputs {
            assert!(
                !is_non_playable_store_path(&input.path),
                "non-playable provenance leaked into plan inputs: {}",
                input.path
            );
        }
        // External traceability: excluded provenance is named
        // (names only), clean plans name nothing.
        assert!(clean.excluded_non_playable.is_empty());
        assert_eq!(
            dressed.excluded_non_playable,
            vec![
                "backup-manifest.json",
                "build-export-handoff.json",
                "dock-prefs.json",
                "play-window-handoff.json"
            ]
        );

        // Content-only drift in prefs/receipts (the R17 case:
        // the receipt's `excluded` mention changes) keeps the
        // same playable identity.
        store
            .write("dock-prefs.json", br#"{"schemaVersion":4}"#, true)
            .expect("rewrite prefs");
        store
            .write(
                "build-export-handoff.json",
                br#"{"format":"bevy2d-build-export-handoff","excluded":[]}"#,
                true,
            )
            .expect("rewrite receipt");
        let redressed = build_game_plan(&store, &plan_request()).expect("redressed plan");
        assert_eq!(redressed.fingerprint, clean.fingerprint);
    }

    /// TASK-618 AC3 (Rust plan side): a plan always reports the
    /// last saved scene bytes (`source_kind: "saved"`, revision
    /// over the stored bytes), never a normalized live snapshot;
    /// physical values survive typed parsing unchanged.
    #[test]
    fn plan_reports_saved_source_and_physical_values_survive_parsing() {
        let store = base_store();
        let plan = build_game_plan(&store, &plan_request()).expect("plan");
        assert_eq!(plan.scenes.len(), 1);
        assert_eq!(plan.scenes[0].source_kind, "saved");
        assert_eq!(
            plan.scenes[0].revision,
            revision_of_bytes(&scene_bytes(12.5)),
            "scene revision is over the last saved bytes"
        );

        let snapshot = Snapshot::load(&store).expect("snapshot");
        let record = &snapshot.scenes["scenes/main.scene.json"];
        let transform = record.doc.entities[0]
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.Transform2D")
            .expect("transform component");
        assert_eq!(transform.values["x"].as_f64(), Some(12.5));
        assert_eq!(transform.values["y"].as_f64(), Some(-3.0));
    }

    /// TASK-618 AC2: changing a scene (a physical value) still
    /// invalidates the playable identity.
    #[test]
    fn changing_a_scene_physical_value_invalidates_identity() {
        let before = build_game_plan(&base_store(), &plan_request()).expect("plan");
        let store = base_store();
        store
            .write("scenes/main.scene.json", &scene_bytes(13.0), true)
            .expect("rewrite scene");
        let after = build_game_plan(&store, &plan_request()).expect("plan after edit");
        assert_ne!(before.fingerprint, after.fingerprint);
        assert_ne!(before.scenes[0].revision, after.scenes[0].revision);
    }

    fn store_with_scene(scene_json: &str) -> InMemoryProjectStore {
        let store = InMemoryProjectStore::new();
        store
            .write(
                "project.json",
                br#"{"version":"0.1","name":"Test","scenes":["main"],"active_scene":"main"}"#,
                true,
            )
            .expect("project.json");
        store
            .write("scenes/main.scene.json", scene_json.as_bytes(), true)
            .expect("scene");
        store
            .write("tpl/player", b"player", true)
            .expect("template");
        store
    }

    fn omission<'a>(plan: &'a GamePlan, reference: &str) -> Option<&'a PlanOmission> {
        plan.omissions.iter().find(|o| o.reference == reference)
    }

    /// TASK-814 AC2: the per-destination report differentiates
    /// editorial metadata (Locked), visual degradation (rig,
    /// clips outside Play, Visible in the player export) and
    /// carried fields (Visible/loader routes, clips in Play).
    #[test]
    fn omissions_classify_per_destination() {
        let store = store_with_scene(
            r#"{
                "version": "0.1",
                "scene_id": "main",
                "name": "Main",
                "rig_studio": {"skeleton": {}},
                "animation_clips": [{"clip_id": "run"}],
                "entities": [{
                    "id": "p", "local_id": "p", "name": "Player",
                    "components": [
                        {"type_id": "editor.Name", "values": {"name": "Player"}},
                        {"type_id": "editor.Visible", "values": {"visible": false}},
                        {"type_id": "editor.Locked", "values": {"locked": true}}
                    ]
                }]
            }"#,
        );
        let plan = build_game_plan(&store, &plan_request()).expect("plan");
        assert!(
            !plan.is_blocked(),
            "editorial/visual losses do not block: {:?}",
            plan.diagnostics
        );

        let locked = omission(&plan, "editor.Locked").expect("Locked omission");
        assert_eq!(
            (locked.play, locked.harness, locked.player),
            (
                OmissionImpact::EditorialMetadata,
                OmissionImpact::EditorialMetadata,
                OmissionImpact::EditorialMetadata
            )
        );

        let visible = omission(&plan, "editor.Visible").expect("Visible omission");
        assert_eq!(
            (visible.play, visible.harness, visible.player),
            (
                OmissionImpact::Carried,
                OmissionImpact::Carried,
                OmissionImpact::VisualDegradation
            ),
            "loader routes carry hidden state; the BSN player export does not"
        );

        let rig = omission(&plan, "rig_studio").expect("rig omission");
        assert_eq!(
            (rig.play, rig.harness, rig.player),
            (
                OmissionImpact::VisualDegradation,
                OmissionImpact::VisualDegradation,
                OmissionImpact::VisualDegradation
            )
        );
        assert_eq!(rig.origin_ref, "rig_studio");

        let clips = omission(&plan, "animation_clips").expect("clips omission");
        assert_eq!(
            (clips.play, clips.harness, clips.player),
            (
                OmissionImpact::Carried,
                OmissionImpact::VisualDegradation,
                OmissionImpact::VisualDegradation
            ),
            "Play binds clips natively; flat routes do not start playback"
        );
    }

    /// TASK-814 AC3 (negative control): a mandatory instance whose
    /// asset is missing blocks with route and field, records a
    /// mandatory omission, and leaves the store byte-identical —
    /// the incomplete project stays guardable, data intact.
    #[test]
    fn missing_mandatory_instance_blocks_with_route_and_preserves_store() {
        let scene = r#"{
            "version": "0.1",
            "scene_id": "main",
            "name": "Main",
            "instances": {
                "inst_1": {
                    "instance_id": "inst_1",
                    "asset_ref": "actors/missing",
                    "asset_version_seen": 1,
                    "id_map": {}
                }
            },
            "entities": [{
                "id": "p", "local_id": "p", "name": "Player",
                "components": [{"type_id": "editor.Name", "values": {"name": "Player"}}]
            }]
        }"#;
        let store = store_with_scene(scene);
        let plan = build_game_plan(&store, &plan_request()).expect("plan");

        assert!(plan.is_blocked(), "missing mandatory instance must block");
        let diagnostic = plan
            .diagnostics
            .iter()
            .find(|d| d.origin_ref.as_deref() == Some("instances[inst_1].asset_ref"))
            .expect("blocking diagnostic names the instance field route");
        assert_eq!(diagnostic.severity, PlanDiagnosticSeverity::Error);
        assert_eq!(
            diagnostic.origin_path.as_deref(),
            Some("scenes/main.scene.json")
        );

        let omission = omission(&plan, "actors/missing").expect("instance omission");
        assert_eq!(omission.play, OmissionImpact::MandatoryBehavior);
        assert_eq!(omission.origin_ref, "instances[inst_1].asset_ref");

        let preserved = store
            .read("scenes/main.scene.json")
            .expect("scene still readable after planning");
        assert_eq!(
            preserved,
            scene.as_bytes(),
            "dry run never rewrites the project"
        );
    }

    /// TASK-814 AC3 (negative control): an instance of a
    /// non-composable (`logic`-role) asset is unsupported and
    /// blocks with route and field, even though the file exists.
    #[test]
    fn logic_role_instance_blocks_with_route_and_field() {
        let store = store_with_scene(
            r#"{
                "version": "0.1",
                "scene_id": "main",
                "name": "Main",
                "instances": {
                    "inst_2": {
                        "instance_id": "inst_2",
                        "asset_ref": "actors/badlogic",
                        "asset_version_seen": 1,
                        "id_map": {}
                    }
                },
                "entities": [{
                    "id": "p", "local_id": "p", "name": "Player",
                    "components": [{"type_id": "editor.Name", "values": {"name": "Player"}}]
                }]
            }"#,
        );
        store
            .write(
                "assets/actors/badlogic.asset.json",
                br#"{"asset_id":"badlogic","logical_path":"actors/badlogic","role":"logic","version":1,"entities":[],"relationships":[],"exposed_properties":[],"metadata":{},"layers":[]}"#,
                true,
            )
            .expect("logic asset");
        let plan = build_game_plan(&store, &plan_request()).expect("plan");

        assert!(
            plan.is_blocked(),
            "non-composable mandatory instance must block"
        );
        let diagnostic = plan
            .diagnostics
            .iter()
            .find(|d| d.code == "unsupported_plugin")
            .expect("unsupported diagnostic for the logic-role instance");
        assert_eq!(
            diagnostic.origin_ref.as_deref(),
            Some("instances[inst_2].asset_ref")
        );
        assert!(
            diagnostic.message.contains("not instance-composable"),
            "message names the cause: {}",
            diagnostic.message
        );
    }

    /// TASK-814 AC1/AC2: a resolvable placed instance does not
    /// block, but is reported as a mandatory omission (preserved,
    /// not composed by runtime routes today).
    #[test]
    fn resolvable_instance_is_mandatory_omission_without_block() {
        let store = store_with_scene(
            r#"{
                "version": "0.1",
                "scene_id": "main",
                "name": "Main",
                "instances": {
                    "inst_3": {
                        "instance_id": "inst_3",
                        "asset_ref": "actors/hero",
                        "asset_version_seen": 2,
                        "id_map": {"hero_root": "inst_3_hero_root"}
                    }
                },
                "entities": [{
                    "id": "p", "local_id": "p", "name": "Player",
                    "components": [{"type_id": "editor.Name", "values": {"name": "Player"}}]
                }]
            }"#,
        );
        store
            .write(
                "assets/actors/hero.asset.json",
                br#"{"asset_id":"hero","logical_path":"actors/hero","role":"actor","version":2,"entities":[{"local_id":"hero_root","local_path":"hero_root","name":"Hero","components":[{"type_id":"editor.Name","values":{"name":"Hero"}}],"extension_data":{}}],"relationships":[],"exposed_properties":[],"metadata":{},"layers":[]}"#,
                true,
            )
            .expect("hero asset");
        let plan = build_game_plan(&store, &plan_request()).expect("plan");

        assert!(
            !plan.diagnostics.iter().any(|d| d.origin_ref.as_deref()
                == Some("instances[inst_3].asset_ref")
                && d.severity == PlanDiagnosticSeverity::Error),
            "resolvable instance must not block: {:?}",
            plan.diagnostics
        );
        let omission = omission(&plan, "actors/hero").expect("instance omission");
        assert_eq!(
            (omission.play, omission.harness, omission.player),
            (
                OmissionImpact::MandatoryBehavior,
                OmissionImpact::MandatoryBehavior,
                OmissionImpact::MandatoryBehavior
            )
        );
    }

    /// TASK-814 AC3: a scene whose entity list is empty (data-loss
    /// shape) is named at its `entities` route, never silently
    /// counted as shipped content.
    #[test]
    fn empty_entity_list_is_reported_not_success() {
        let store = store_with_scene(
            r#"{"version": "0.1", "scene_id": "main", "name": "Main", "entities": []}"#,
        );
        let plan = build_game_plan(&store, &plan_request()).expect("plan");
        let diagnostic = plan
            .diagnostics
            .iter()
            .find(|d| d.origin_ref.as_deref() == Some("entities"))
            .expect("empty entity list is diagnosed at its field route");
        assert_eq!(diagnostic.kind, PlanDiagnosticKind::SemanticLoss);
        assert!(
            diagnostic
                .message
                .contains("does not count as shipped content"),
            "{}",
            diagnostic.message
        );
    }

    /// TASK-814: the additive `omissions` field round-trips, and
    /// pre-B04 plan payloads (no `omissions` key) still parse with
    /// an empty report.
    #[test]
    fn omissions_field_roundtrips_and_old_payloads_parse() {
        let store = store_with_scene(
            r#"{
                "version": "0.1",
                "scene_id": "main",
                "name": "Main",
                "entities": [{
                    "id": "p", "local_id": "p", "name": "Player",
                    "components": [{"type_id": "editor.Locked", "values": {"locked": true}}]
                }]
            }"#,
        );
        let plan = build_game_plan(&store, &plan_request()).expect("plan");
        assert_eq!(plan.omissions.len(), 1);

        let mut value = serde_json::to_value(&plan).expect("plan serializes");
        assert!(value.get("omissions").is_some(), "omissions are reported");
        value
            .as_object_mut()
            .expect("plan object")
            .remove("omissions");
        let legacy: GamePlan = serde_json::from_value(value).expect("legacy payload parses");
        assert!(
            legacy.omissions.is_empty(),
            "absent omissions default to empty"
        );
    }
}
