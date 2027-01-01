//! TASK-624 (RS-03 R22): "El despertar" (LUMI) built from an
//! empty project by an installed Rust consumer — the in-process
//! port of `examples/lumi/sdk/build.mjs` (TASK-558) and the
//! structural half of `verify-cli.mjs`.
//!
//! Every project file is written by a public typed operation on
//! [`SceneService`] (`import_asset_file`, `create`, `create_entity`,
//! `set_component_field`, `upsert_animation_clip`,
//! `assign_animation_clip`, `save`): no Node, no SDK server, no
//! CLI transport, no hand-written JSON. The frozen fixture in
//! `examples/lumi/sdk/project/` stays as the reference oracle and
//! is never written by this code.
//!
//! Parity contract (measured against the frozen fixture and a
//! fresh TS reference build, TASK-624):
//! - scene bytes are byte-identical when the same atlas bytes are
//!   imported (`revision_of_bytes` = `f6fb7f77…d9a9`);
//! - the map (10 entities with roles/positions/components) and
//!   the graphs (6 animation clips with their assignments) are
//!   preserved verbatim across a reopen through a fresh service.
//!
//! NOT_RUN here (declared, outside the in-process surface):
//! the persistent-runtime drive (`launchRuntime`/`stepRuntime`
//! of build.mjs — methods of the `editor-sdk-server` binary) and
//! the MCP/CodeMode routes of `compare-560.mjs`. The headless
//! `play-scene` routes over the built scene are exercised from
//! the shell (see README) and recorded there, not faked here.

use std::path::{Path, PathBuf};

use editor_application::scene_service::{SceneService, SemanticError};
use editor_model::animation_clip::{AnimationClip, AtlasRect};
use editor_model::component::ComponentInstance;
use editor_model::revision::revision_of_bytes;
use editor_model::schema::ComponentTypeId;
use serde_json::{Value, json};

/// Logical store path of the LUMI scene (same as build.mjs).
pub const LUMI_SCENE_PATH: &str = "scenes/el-despertar.scene.json";
/// Stable scene identifier (same as build.mjs).
pub const LUMI_SCENE_ID: &str = "el-despertar";
/// Scene display name (same as build.mjs).
pub const LUMI_SCENE_NAME: &str = "El despertar";
/// Atlas asset id the scene references.
pub const LUMI_ATLAS_NAME: &str = "lumi.png";

fn step(name: &str, error: SemanticError) -> String {
    format!("{name}: {} ({})", error.message(), error.code())
}

fn check(condition: bool, message: String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message) }
}

fn comp(type_id: &str, values: Value) -> ComponentInstance {
    ComponentInstance {
        type_id: ComponentTypeId::new(type_id),
        values,
    }
}

/// One line of the build.mjs level spec: role correspondence key.
struct EntitySpec {
    id: &'static str,
    name: &'static str,
    x: i64,
    y: i64,
    sx: i64,
    sy: i64,
    anchor: &'static str,
    extra: Vec<ComponentInstance>,
    clip: &'static str,
}

fn entity_specs() -> Vec<EntitySpec> {
    let pc = |jump_force: i64| {
        vec![comp(
            "game.PlayerController",
            json!({"speed": 200, "jump_force": jump_force}),
        )]
    };
    let patrol = vec![comp(
        "game.EnemyPatrol",
        json!({"speed": 60, "patrol_range": 120}),
    )];
    vec![
        EntitySpec {
            id: "lumi",
            name: "Player",
            x: -320,
            y: 0,
            sx: 1,
            sy: 1,
            anchor: "Center",
            extra: pc(300),
            clip: "reposo",
        },
        EntitySpec {
            id: "suelo",
            name: "Ground",
            x: 0,
            y: -40,
            sx: 800,
            sy: 40,
            anchor: "BottomCenter",
            extra: vec![],
            clip: "tierra",
        },
        EntitySpec {
            id: "plataforma_1",
            name: "PlatformA",
            x: -180,
            y: 80,
            sx: 160,
            sy: 24,
            anchor: "Center",
            extra: vec![],
            clip: "plataforma",
        },
        EntitySpec {
            id: "plataforma_2",
            name: "PlatformB",
            x: 0,
            y: 120,
            sx: 160,
            sy: 24,
            anchor: "Center",
            extra: vec![],
            clip: "plataforma",
        },
        EntitySpec {
            id: "plataforma_3",
            name: "PlatformC",
            x: 180,
            y: 80,
            sx: 160,
            sy: 24,
            anchor: "Center",
            extra: vec![],
            clip: "plataforma",
        },
        EntitySpec {
            id: "semilla_1",
            name: "Pickup",
            x: -160,
            y: 0,
            sx: 1,
            sy: 1,
            anchor: "Center",
            extra: vec![],
            clip: "semilla",
        },
        EntitySpec {
            id: "semilla_2",
            name: "Pickup",
            x: -40,
            y: 40,
            sx: 1,
            sy: 1,
            anchor: "Center",
            extra: vec![],
            clip: "semilla",
        },
        EntitySpec {
            id: "semilla_3",
            name: "Pickup",
            x: 120,
            y: 40,
            sx: 1,
            sy: 1,
            anchor: "Center",
            extra: vec![],
            clip: "semilla",
        },
        EntitySpec {
            id: "guardian",
            name: "Enemy",
            x: 240,
            y: 0,
            sx: 1,
            sy: 1,
            anchor: "Center",
            extra: patrol,
            clip: "enemigo",
        },
        EntitySpec {
            id: "puerta",
            name: "Goal",
            x: 320,
            y: 40,
            sx: 1,
            sy: 1,
            anchor: "Center",
            extra: vec![],
            clip: "puerta",
        },
    ]
}

/// Animation clips of build.mjs: one 32x32 atlas cell each,
/// 120 ms frames, looping. Order matters (stored list order).
fn clip_specs() -> Vec<AnimationClip> {
    let cell = |name: &str, cell_index: u32| AnimationClip {
        name: name.to_string(),
        atlas: LUMI_ATLAS_NAME.to_string(),
        frames: vec![AtlasRect {
            x: cell_index * 32,
            y: 0,
            w: 32,
            h: 32,
        }],
        frame_duration_ms: 120,
        loop_: true,
        markers: Vec::new(),
        frame_durations_ms: Vec::new(),
    };
    vec![
        cell("reposo", 0),
        cell("semilla", 3),
        cell("enemigo", 4),
        cell("tierra", 5),
        cell("puerta", 6),
        cell("plataforma", 7),
    ]
}

/// Build request: everything arrives by argument; the atlas PNG
/// bytes are supplied by the caller (fixture bytes, or the Rust
/// procedural atlas of [`crate::arte`]).
#[derive(Debug, Clone)]
pub struct LumiRequest {
    /// Project directory for the generated LUMI project.
    pub project_dir: PathBuf,
    /// Atlas PNG bytes to import as `lumi.png`.
    pub atlas_png: Vec<u8>,
}

impl LumiRequest {
    pub fn new(project_dir: PathBuf, atlas_png: Vec<u8>) -> Self {
        Self {
            project_dir,
            atlas_png,
        }
    }
}

/// Observable result of a successful LUMI build + reopen verify.
#[derive(Debug, Clone, PartialEq)]
pub struct LumiReport {
    pub scene_path: String,
    pub scene_id: String,
    /// `revision_of_bytes` of the stored scene file (its SHA-256).
    pub scene_sha256: String,
    /// `revision_of_bytes` of the imported atlas bytes.
    pub atlas_sha256: String,
    pub atlas_bytes: usize,
    pub entity_count: usize,
    pub clip_count: usize,
    /// Reopen through a fresh service returned identical bytes twice.
    pub reopen_identical: bool,
    /// Stored sidecar matches the imported atlas (mime + size).
    pub sidecar_consistent: bool,
    /// Wrong-typed field probe: the service refused `"abc"`.
    pub wrong_type_rejected: bool,
    /// Stale-revision save probe was refused writing nothing.
    pub stale_rejected: bool,
    /// Duplicate-entity probe was refused writing nothing.
    pub duplicate_rejected: bool,
    /// Undo (inverse edit) + re-apply restored the built bytes.
    pub undo_restored_bytes: bool,
    /// `lumi` final `jump_force` after correction (400).
    pub lumi_jump_force: f64,
    /// `lumi` final `speed` after the wrong-type probe (200).
    pub lumi_speed: f64,
}

fn stored_bytes(project_dir: &Path, rel: &str) -> Result<Vec<u8>, String> {
    std::fs::read(project_dir.join(rel)).map_err(|e| format!("read stored {rel}: {e}"))
}

fn base_components(spec: &EntitySpec) -> Vec<ComponentInstance> {
    let mut components = vec![
        comp("editor.Name", json!({"name": spec.name})),
        comp(
            "editor.Transform2D",
            json!({
                "translation": {"x": spec.x, "y": spec.y},
                "rotation": 0,
                "scale": {"x": spec.sx, "y": spec.sy},
            }),
        ),
        comp(
            "editor.Sprite2D",
            json!({
                "asset": LUMI_ATLAS_NAME,
                "color": {"r": 1, "g": 1, "b": 1, "a": 1},
                "anchor": spec.anchor,
            }),
        ),
        comp("editor.Visible", json!({"visible": true})),
    ];
    components.extend(spec.extra.iter().cloned());
    components
}

/// Build "El despertar" in-process and verify it by reopening.
/// Mirrors build.mjs operation-for-operation (minus the
/// NDJSON-only discovery/runtime phases, declared NOT_RUN).
pub fn run_lumi(request: &LumiRequest) -> Result<LumiReport, String> {
    let dir = &request.project_dir;
    let path = LUMI_SCENE_PATH;
    let service = SceneService::open_project(dir).map_err(|e| step("open_project", e))?;

    // Arte: import the atlas through the public import route.
    let imported = service
        .import_asset_file(LUMI_ATLAS_NAME, "image/png", &request.atlas_png)
        .map_err(|e| step("import_asset_file(lumi.png)", e))?;
    check(
        imported.id == LUMI_ATLAS_NAME && imported.kind == "Texture",
        format!("import: unexpected info {imported:?}"),
    )?;
    check(
        stored_bytes(dir, "resources/lumi.png")? == request.atlas_png,
        "import: stored lumi.png bytes differ from supplied atlas".to_string(),
    )?;

    // Escena + entities (lumi starts at jump_force 300 on purpose:
    // the correction below is load-bearing, as in build.mjs).
    let created = service
        .create(path, LUMI_SCENE_ID, Some(LUMI_SCENE_NAME.to_string()))
        .map_err(|e| step("create(el-despertar)", e))?;
    let mut revision = created.revision.clone();
    let specs = entity_specs();
    for spec in &specs {
        let (info, _) = service
            .create_entity(
                path,
                spec.id,
                spec.name,
                base_components(spec),
                Some(&revision),
            )
            .map_err(|e| step(&format!("create_entity({})", spec.id), e))?;
        revision = info.revision;
    }

    // Corrección load-bearing: jump_force 300 -> 400.
    let pc_type = ComponentTypeId::new("game.PlayerController");
    let (info, old_jump) = service
        .set_component_field(
            path,
            "lumi",
            &pc_type,
            "jump_force",
            json!(400),
            Some(&revision),
        )
        .map_err(|e| step("set_component_field(lumi.jump_force=400)", e))?;
    revision = info.revision;
    check(
        old_jump == json!(300),
        format!("correction: expected previous jump_force 300, got {old_jump}"),
    )?;

    // Clips + assignments (same upsert/assign route as build.mjs).
    for clip in clip_specs() {
        let (info, _, _) = service
            .upsert_animation_clip(path, clip.clone(), Some(&revision))
            .map_err(|e| step(&format!("upsert_animation_clip({})", clip.name), e))?;
        revision = info.revision;
    }
    for spec in &specs {
        let (info, _) = service
            .assign_animation_clip(path, spec.id, Some(spec.clip), true, Some(&revision))
            .map_err(|e| {
                step(
                    &format!("assign_animation_clip({}={})", spec.id, spec.clip),
                    e,
                )
            })?;
        revision = info.revision;
    }
    let built_bytes = stored_bytes(dir, path)?;
    check(
        revision_of_bytes(&built_bytes) == revision,
        "built scene file hash disagrees with service revision".to_string(),
    )?;

    // Undo recorrido: inverse edit (previous value) + re-apply
    // must restore the built bytes exactly.
    let (info, _) = service
        .set_component_field(
            path,
            "lumi",
            &pc_type,
            "jump_force",
            old_jump.clone(),
            Some(&revision),
        )
        .map_err(|e| step("undo jump_force", e))?;
    let (info, _) = service
        .set_component_field(
            path,
            "lumi",
            &pc_type,
            "jump_force",
            json!(400),
            Some(&info.revision),
        )
        .map_err(|e| step("redo jump_force", e))?;
    revision = info.revision;
    let undo_restored_bytes = stored_bytes(dir, path)? == built_bytes;
    check(
        undo_restored_bytes,
        "undo+redo did not restore the built scene bytes".to_string(),
    )?;

    // Sonda 1 (build.mjs H4, current behaviour): wrong-typed
    // field. The service now validates and refuses; if a future
    // build accepts it, restore 200 through the same op (the
    // build.mjs tolerance) and verify.
    let wrong_type = service.set_component_field(
        path,
        "lumi",
        &pc_type,
        "speed",
        json!("abc"),
        Some(&revision),
    );
    let wrong_type_rejected = match wrong_type {
        Ok((info, _previous)) => {
            let (info, _) = service
                .set_component_field(
                    path,
                    "lumi",
                    &pc_type,
                    "speed",
                    json!(200),
                    Some(&info.revision),
                )
                .map_err(|e| step("restore speed=200", e))?;
            check(
                stored_bytes(dir, path)? == built_bytes,
                "speed restore did not return to the built bytes".to_string(),
            )?;
            revision = info.revision;
            false
        }
        Err(SemanticError::InvalidInput { .. }) => true,
        Err(other) => return Err(format!("wrong-type probe: unexpected error {other:?}")),
    };
    let lumi_now = service
        .get_entity(path, "lumi")
        .map_err(|e| step("get_entity(lumi)", e))?;
    let pc_values = lumi_now
        .components
        .iter()
        .find(|c| c.type_id == pc_type)
        .map(|c| &c.values)
        .ok_or_else(|| "lumi PlayerController missing after probes".to_string())?;
    let lumi_speed = pc_values["speed"]
        .as_f64()
        .ok_or_else(|| "lumi speed not numeric after probes".to_string())?;
    let lumi_jump_force = pc_values["jump_force"]
        .as_f64()
        .ok_or_else(|| "lumi jump_force not numeric after probes".to_string())?;
    check(
        lumi_speed == 200.0 && lumi_jump_force == 400.0,
        format!("lumi drifted after probes: speed={lumi_speed} jump_force={lumi_jump_force}"),
    )?;
    check(
        stored_bytes(dir, path)? == built_bytes,
        "probes changed the built scene bytes".to_string(),
    )?;

    // Sonda 2: stale-revision save refused, bytes intact.
    let (_, doc) = service.open(path).map_err(|e| step("open(pre-stale)", e))?;
    let stale = service.save(path, &doc, Some(&"0".repeat(64)));
    let stale_rejected = matches!(stale, Err(SemanticError::RevisionConflict { .. }));
    check(
        stale_rejected,
        format!("stale save: expected RevisionConflict, got {stale:?}"),
    )?;
    check(
        stored_bytes(dir, path)? == built_bytes,
        "stale save wrote over the built scene".to_string(),
    )?;

    // Sonda 3: duplicate entity id refused, bytes intact.
    let dup_spec = &specs[0];
    let dup = service.create_entity(
        path,
        dup_spec.id,
        dup_spec.name,
        base_components(dup_spec),
        Some(&revision),
    );
    let duplicate_rejected = matches!(dup, Err(SemanticError::AlreadyExists(_)));
    check(
        duplicate_rejected,
        format!("duplicate create_entity: expected AlreadyExists, got {dup:?}"),
    )?;
    check(
        stored_bytes(dir, path)? == built_bytes,
        "duplicate create_entity wrote over the built scene".to_string(),
    )?;

    // Reapertura (verify-cli.mjs structurally): fresh service,
    // open twice, get/list, roles, clips, sidecar.
    let fresh = SceneService::open_project(dir).map_err(|e| step("open_project(reopen)", e))?;
    let (info1, doc1) = fresh.open(path).map_err(|e| step("open(reopen#1)", e))?;
    let (_, doc2) = fresh.open(path).map_err(|e| step("open(reopen#2)", e))?;
    let reopen_identical =
        doc1.canonical_bytes() == doc2.canonical_bytes() && doc1.canonical_bytes() == built_bytes;
    check(
        reopen_identical,
        "reopen: documents differ between opens or vs built bytes".to_string(),
    )?;
    let summary = fresh.get(path).map_err(|e| step("get(reopen)", e))?;
    check(
        summary.revision == revision_of_bytes(&built_bytes) && summary.entity_count == specs.len(),
        format!("reopen get disagrees: {summary:?}"),
    )?;
    check(
        info1.scene_id == LUMI_SCENE_ID && doc1.scene_id == LUMI_SCENE_ID,
        "reopen: scene_id drifted".to_string(),
    )?;
    for spec in &specs {
        let entity = doc1
            .entities
            .iter()
            .find(|e| e.id.as_str() == spec.id)
            .ok_or_else(|| format!("reopen: entity {} missing", spec.id))?;
        let value_of = |type_id: &str| {
            entity
                .components
                .iter()
                .find(|c| c.type_id.as_str() == type_id)
                .map(|c| &c.values)
        };
        let t =
            value_of("editor.Transform2D").ok_or_else(|| format!("{}: no Transform2D", spec.id))?;
        let sprite =
            value_of("editor.Sprite2D").ok_or_else(|| format!("{}: no Sprite2D", spec.id))?;
        check(
            entity.name == spec.name
                && t["translation"]["x"] == json!(spec.x)
                && t["translation"]["y"] == json!(spec.y)
                && sprite["asset"] == json!(LUMI_ATLAS_NAME)
                && sprite["clip"] == json!(spec.clip),
            format!(
                "reopen: role {} drifted (name={}, t={})",
                spec.id, entity.name, t["translation"]
            ),
        )?;
    }
    let clips = fresh
        .list_animation_clips(path)
        .map_err(|e| step("list_animation_clips(reopen)", e))?;
    check(
        clips == clip_specs(),
        format!("reopen: clip graph drifted: {clips:?}"),
    )?;
    let sidecar: Value =
        serde_json::from_slice(&stored_bytes(dir, "resources/lumi.png.meta.json")?)
            .map_err(|e| format!("sidecar parse: {e}"))?;
    let sidecar_consistent = sidecar["mime_type"] == json!("image/png")
        && sidecar["size_bytes"] == json!(request.atlas_png.len() as u64);

    Ok(LumiReport {
        scene_path: path.to_string(),
        scene_id: info1.scene_id.clone(),
        scene_sha256: revision_of_bytes(&built_bytes),
        atlas_sha256: revision_of_bytes(&request.atlas_png),
        atlas_bytes: request.atlas_png.len(),
        entity_count: doc1.entities.len(),
        clip_count: clips.len(),
        reopen_identical,
        sidecar_consistent,
        wrong_type_rejected,
        stale_rejected,
        duplicate_rejected,
        undo_restored_bytes,
        lumi_jump_force,
        lumi_speed,
    })
}
