//! External in-process Rust consumer (TASK-620, RS-01 R22).
//!
//! Creates, edits, guards, undoes and reopens one scene through the
//! public typed surface only: [`SceneService`] lifecycle
//! (`create`/`open`/`get`/`list`/`save`) plus authoring operations
//! (`create_entity`, `set_component_field`). No Node, no child
//! process, no rendering, and no CLI/JSON invocation transport: the
//! caller links `editor-application` (pure configuration) and
//! `editor-model` types directly. The canonical scene JSON on disk
//! is the project format, never the invocation channel.
//!
//! No public API of `editor-model`/`editor-application` was changed
//! for this consumer: scene creation never required a command —
//! `SceneService::create` is already the shared typed route behind
//! the CLI/MCP surfaces, and authoring operations already carry the
//! GUI-parity semantics (schema defaults, field validation,
//! revision-guarded read-modify-write). See README.md for the
//! minimal contract and for the operations that still need a
//! facade (runtime.*, most of GameSdk, store-backed ChangeSets).

/// TASK-621 (KIT-01 R22): playable platformer kit on the same
/// in-process contract — see the module docs for the named
/// jump-control surface and surface kinds.
pub mod kit;

/// TASK-624 (RS-03 R22): procedural LUMI atlas ported from
/// `examples/lumi/arte/generar.py` — see the module docs.
pub mod arte;

/// TASK-624 (RS-03 R22): "El despertar" generated in-process —
/// the Rust port of `examples/lumi/sdk/build.mjs` — see the
/// module docs for the parity contract and NOT_RUN surface.
pub mod lumi;

/// TASK-624 (RS-03 R22): gravity-campaign level generation
/// (port of `campana/gravedad/generar.py`) and the campaign
/// recorrido (port of `campana/run-campana.mjs`).
pub mod campana;

/// TASK-622 (KIT-03 R22): parametrized editable-level blueprint
/// (hero/arte/recorrido/objetivo slots) composing the shipped
/// recipes — see the module docs.
pub mod nivel;

/// TASK-631 (KIT-04): segundo juego sobre el mismo kit —
/// entrenamiento con cronómetro/checkpoint/menú y copia derivada
/// migrada, sin depender del nombre del primer juego.
pub mod segundo_juego;

use std::path::{Path, PathBuf};

use editor_application::scene_service::{SceneService, SemanticError};
use editor_model::component::ComponentInstance;
use editor_model::schema::ComponentTypeId;
use serde_json::json;

/// One consumer run request. All paths come from the caller; the
/// scenario never depends on the editor checkout as working dir.
#[derive(Debug, Clone)]
pub struct ScenarioRequest {
    /// Project directory holding the scene layout (created if absent).
    pub project_dir: PathBuf,
    /// Logical store path of the scene, e.g. `scenes/rs01.scene.json`.
    pub scene_path: String,
    /// Stable identifier stored in the scene document.
    pub scene_id: String,
    /// Human-readable scene name.
    pub scene_name: String,
}

impl ScenarioRequest {
    /// Request with the RS-01 defaults for path/id/name.
    pub fn new(project_dir: PathBuf) -> Self {
        Self {
            project_dir,
            scene_path: "scenes/rs01.scene.json".to_string(),
            scene_id: "rs01-main".to_string(),
            scene_name: "RS01 consumer scene".to_string(),
        }
    }
}

/// Observable result of one successful scenario run.
#[derive(Debug, Clone, PartialEq)]
pub struct ScenarioReport {
    /// Logical store path of the scene.
    pub scene_path: String,
    /// Stable scene identifier, identical before and after reopen.
    pub scene_id: String,
    /// Content revision right after creation.
    pub created_revision: String,
    /// Content revision at the end (after edit, stale tries, undo, save).
    pub final_revision: String,
    /// Entities in the reopened document.
    pub entity_count: usize,
    /// Entity created and edited by the scenario.
    pub entity_id: String,
    /// `editor.Transform2D.translation.x` after reopen (undo restored it).
    pub hero_translation_x: f64,
    /// Stored byte length of the scene file on disk.
    pub stored_bytes: usize,
    /// A stale-revision authoring edit was refused writing nothing.
    pub stale_authoring_rejected: bool,
    /// A stale-revision explicit save was refused writing nothing.
    pub stale_save_rejected: bool,
    /// Undo (inverse edit) restored the pre-edit canonical bytes exactly.
    pub undo_restored_bytes: bool,
}

/// Map a typed service failure onto the scenario error string.
fn step(name: &str, error: SemanticError) -> String {
    format!("{name}: {} ({})", error.message(), error.code())
}

/// Fail the scenario with context when `condition` does not hold.
fn check(condition: bool, message: String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message) }
}

/// Read the stored scene bytes straight from the project tree; the
/// on-disk canonical JSON is the project format under test.
fn stored_bytes(project_dir: &Path, scene_path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(project_dir.join(scene_path))
        .map_err(|e| format!("read stored scene {scene_path}: {e}"))
}

/// Run the full RS-01 roundtrip inside `request.project_dir`.
///
/// Sequence: create → create entity (schema defaults materialized
/// by the service) → edit one field → stale-revision authoring
/// edit (refused, writes nothing) → stale-revision save (refused,
/// writes nothing) → undo by inverse edit restoring the exact
/// pre-edit bytes → explicit guarded save → reopen through a fresh
/// service instance and verify stable identity plus roundtrip.
pub fn run_scenario(request: &ScenarioRequest) -> Result<ScenarioReport, String> {
    let path = request.scene_path.as_str();
    let service =
        SceneService::open_project(&request.project_dir).map_err(|e| step("open_project", e))?;

    // Crear (typed, sin comando serializado).
    let created = service
        .create(path, &request.scene_id, Some(request.scene_name.clone()))
        .map_err(|e| step("create", e))?;
    check(
        created.scene_id == request.scene_id && created.entity_count == 0,
        format!("create: unexpected summary {created:?}"),
    )?;

    // Editar: entidad con Transform2D vacío; el servicio
    // materializa los defaults del schema (translation 0,0).
    let transform = ComponentTypeId::new("editor.Transform2D");
    let (info_entity, entity) = service
        .create_entity(
            path,
            "hero",
            "Hero",
            vec![ComponentInstance {
                type_id: transform.clone(),
                values: json!({}),
            }],
            Some(&created.revision),
        )
        .map_err(|e| step("create_entity", e))?;
    let component = entity
        .components
        .iter()
        .find(|c| c.type_id == transform)
        .ok_or_else(|| "create_entity: Transform2D missing".to_string())?;
    check(
        component.values["translation"] == json!({"x": 0.0, "y": 0.0}),
        format!(
            "create_entity: defaults not materialized: {}",
            component.values
        ),
    )?;

    // Pre-edit snapshot (bytes canónicos + revisión) para undo/stale.
    let (info_pre, doc_pre) = service.open(path).map_err(|e| step("open(pre-edit)", e))?;
    check(
        info_pre.revision == info_entity.revision,
        "open(pre-edit): revision drifted from create_entity".to_string(),
    )?;
    let bytes_pre = doc_pre.canonical_bytes();

    // Editar un campo; el servicio devuelve el valor anterior
    // (payload de undo del mismo modo que la GUI captura inversos).
    let (info_edit, old_value) = service
        .set_component_field(
            path,
            "hero",
            &transform,
            "translation.x",
            json!(42.0),
            Some(&info_pre.revision),
        )
        .map_err(|e| step("set_component_field", e))?;
    check(
        old_value == json!(0.0),
        format!("set_component_field: expected old 0.0, got {old_value}"),
    )?;
    let bytes_edited = stored_bytes(&request.project_dir, path)?;
    check(
        bytes_edited != bytes_pre,
        "set_component_field: stored bytes unchanged after edit".to_string(),
    )?;

    // AC2 (store): edición con revisión antigua no escribe nada.
    let stale_authoring = service.set_component_field(
        path,
        "hero",
        &transform,
        "translation.x",
        json!(99.0),
        Some(&info_pre.revision),
    );
    let stale_authoring_rejected = match &stale_authoring {
        Err(SemanticError::RevisionConflict { actual, .. }) => {
            actual.as_deref() == Some(info_edit.revision.as_str())
        }
        other => {
            return Err(format!(
                "stale set_component_field: expected RevisionConflict at {}, got {other:?}",
                info_edit.revision
            ));
        }
    };
    check(
        stale_authoring_rejected,
        "stale set_component_field conflicted at the wrong revision".to_string(),
    )?;
    check(
        stored_bytes(&request.project_dir, path)? == bytes_edited,
        "stale set_component_field wrote over the stored scene".to_string(),
    )?;

    // AC2 (store): guardar con revisión antigua tampoco escribe.
    let stale_save = service.save(path, &doc_pre, Some(&info_pre.revision));
    let stale_save_rejected = match &stale_save {
        Err(SemanticError::RevisionConflict { actual, .. }) => {
            actual.as_deref() == Some(info_edit.revision.as_str())
        }
        other => {
            return Err(format!(
                "stale save: expected RevisionConflict at {}, got {other:?}",
                info_edit.revision
            ));
        }
    };
    check(
        stale_save_rejected,
        "stale save conflicted at the wrong revision".to_string(),
    )?;
    check(
        stored_bytes(&request.project_dir, path)? == bytes_edited,
        "stale save wrote over the stored scene".to_string(),
    )?;

    // Undo de sesión persistido: la edición inversa (valor anterior
    // devuelto por la operación) restaura los bytes pre-editación
    // exactos, guardada por la revisión vigente. Es la semántica
    // store-backed que la GUI usa al persistir su undo en memoria.
    let (info_undo, _) = service
        .set_component_field(
            path,
            "hero",
            &transform,
            "translation.x",
            old_value.clone(),
            Some(&info_edit.revision),
        )
        .map_err(|e| step("undo set_component_field", e))?;
    let undo_restored_bytes = stored_bytes(&request.project_dir, path)? == bytes_pre;
    check(
        undo_restored_bytes,
        "undo: stored bytes differ from the pre-edit canonical bytes".to_string(),
    )?;

    // Guardar explícito guardado (mismo contenido: revisión estable).
    let saved = service
        .save(path, &doc_pre, Some(&info_undo.revision))
        .map_err(|e| step("save", e))?;
    check(
        saved.revision == info_undo.revision,
        format!(
            "save: identical content moved revision {} -> {}",
            info_undo.revision, saved.revision
        ),
    )?;

    // Reabrir con una instancia NUEVA del servicio (persistencia real,
    // identidad estable, sin proceso hijo ni render).
    let reopened_service = SceneService::open_project(&request.project_dir)
        .map_err(|e| step("open_project(reopen)", e))?;
    let (info_re, doc_re) = reopened_service
        .open(path)
        .map_err(|e| step("open(reopen)", e))?;
    let summary = reopened_service
        .get(path)
        .map_err(|e| step("get(reopen)", e))?;
    let listed = reopened_service
        .list("scenes")
        .map_err(|e| step("list(reopen)", e))?;
    check(
        info_re.scene_id == request.scene_id && doc_re.scene_id == request.scene_id,
        format!(
            "reopen: scene_id drifted: {} / {}",
            info_re.scene_id, doc_re.scene_id
        ),
    )?;
    check(
        summary == info_re && listed.iter().any(|e| e.path == path),
        "reopen: get/list disagree with open".to_string(),
    )?;
    check(
        doc_re.canonical_bytes() == bytes_pre,
        "reopen: roundtrip bytes differ from pre-edit canonical bytes".to_string(),
    )?;
    let hero = doc_re
        .entities
        .iter()
        .find(|e| e.id.as_str() == "hero")
        .ok_or_else(|| "reopen: hero entity missing".to_string())?;
    let hero_component = hero
        .components
        .iter()
        .find(|c| c.type_id == transform)
        .ok_or_else(|| "reopen: hero Transform2D missing".to_string())?;
    let hero_translation_x = hero_component.values["translation"]["x"]
        .as_f64()
        .ok_or_else(|| "reopen: translation.x is not numeric".to_string())?;
    check(
        hero_translation_x == 0.0 && hero.name == "Hero",
        format!(
            "reopen: hero drifted x={hero_translation_x} name={}",
            hero.name
        ),
    )?;

    Ok(ScenarioReport {
        scene_path: path.to_string(),
        scene_id: info_re.scene_id.clone(),
        created_revision: created.revision.clone(),
        final_revision: info_re.revision.clone(),
        entity_count: doc_re.entities.len(),
        entity_id: hero.id.as_str().to_string(),
        hero_translation_x,
        stored_bytes: bytes_pre.len(),
        stale_authoring_rejected,
        stale_save_rejected,
        undo_restored_bytes,
    })
}
