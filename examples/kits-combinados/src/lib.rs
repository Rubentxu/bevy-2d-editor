//! TASK-597 (KIT-02 R22): two kits reusing one built-in recipe,
//! combined in a single project and played per tick.
//!
//! Defold pattern (R22 README): a recipe generates content, a
//! prefab materializes it; two instances share the recipe
//! without sharing state. Here the shared recipe is the built-in
//! `platformer_jump` (published only by `builtin.logic-recipes`)
//! and the generator is the shipped native platformer fragment
//! (`build_fragment`, TASK-215). Two distinct kits
//! (`kit.combinados.uno`, `kit.combinados.dos`, see `kits/`) both
//! *consume* that recipe; consumption is not publication, so
//! they compose (AC1). Two scene *instances* are materialized
//! from the same generator with different seeds/profiles, jump
//! and land under the shared `platform_step` integrator (the
//! exact code `play-scene` runs), and mutating one instance
//! leaves the other's stored bytes, revision and jump apex
//! byte-identical.
//!
//! Everything runs in-process through the public surfaces only:
//! `SceneService::create` + typed authoring (TASK-620 contract),
//! `install_kit_checked`/`find_kit_conflicts` (TASK-232),
//! `uninstall_kit`/`read_installed_kits` (TASK-182) and
//! `SceneService::gallery_preview` (TASK-255). No parallel
//! engine, no Node, no child process, no rendering.
//!
//! AC map (ficha TASK-597):
//! - AC1 compatibles: both kits install checked, share
//!   `platformer_jump`, and both instances play (jump + landing
//!   per tick). Incompatibles: a clash kit claiming uno's asset
//!   path is refused with a typed conflict and the store stays
//!   byte-identical.
//! - AC2 históricas: a stored 0.9.0 kit manifest still reads
//!   back through `read_installed_kits`. Galería sin
//!   dependencias: preview of `gallery.combinados-dos` blocks
//!   naming the missing `kit.fantasma` and writes nothing.
//! - AC3 retiro: uninstalling `kit.combinados.uno` leaves the
//!   hand-edited scene byte-identical and kit-dos (whose
//!   dependency is the builtin recipe) installed and playable;
//!   uninstalling a kit with a live dependent (`kit-combinados.tres`
//!   -> dos) is refused naming the dependent.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use editor_application::design_lens::{ComposeError, install_kit_checked};
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::platformer::build_fragment;
use editor_application::extension::kit::{read_installed_kits, uninstall_kit};
use editor_application::gallery::GalleryPreviewRequest;
use editor_application::scene_service::{SceneService, SemanticError};
use editor_model::component::ComponentInstance;
use editor_model::document::SceneDocument;
use editor_model::ports::ExtensionRegistryPort;
use editor_model::schema::ComponentTypeId;
use gameplay_runtime::components::{
    PlatformProfile, parse_platform_collider, parse_platform_profile,
};
use gameplay_runtime::jump::{PLATFORM_FIXED_DT_SECS, PlatformRect, platform_step};
use serde_json::{Value, json};

/// Generator fragment version pinned by this scenario (TASK-215).
pub const FRAGMENT_VERSION: &str = "1.0.0";
/// Hero entity id in both materialized instances.
pub const HERO_ID: &str = "hero";
/// Kit ids of the combined pair.
pub const KIT_UNO: &str = "kit.combinados.uno";
/// Second kit id.
pub const KIT_DOS: &str = "kit.combinados.dos";
/// Historical kit id used for the AC2 read-back probe.
pub const KIT_HISTORICO: &str = "kit.combinados.historico";
/// Historical version that must still read back from the store.
pub const HISTORICO_VERSION: &str = "0.9.0";

fn step(name: &str, error: SemanticError) -> String {
    format!("{name}: {} ({})", error.message(), error.code())
}

fn check(condition: bool, message: String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message) }
}

/// One combination run: project directory plus the example root
/// holding `kits/` and `gallery/` fixtures.
#[derive(Debug, Clone)]
pub struct CombineRequest {
    /// Project directory created if absent; receives installed
    /// kit manifests (`kits/<id>.kit.json`) and both scenes.
    pub project_dir: PathBuf,
    /// Directory containing `kits/kit-uno|kit-dos/kit.json` and
    /// `gallery/*.gallery.json` (this crate's directory).
    pub example_root: PathBuf,
}

impl CombineRequest {
    /// Request over `project_dir` with fixtures derived from
    /// `example_root`.
    pub fn new(project_dir: PathBuf, example_root: PathBuf) -> Self {
        Self {
            project_dir,
            example_root,
        }
    }
}

/// Per-tick jump trace of one materialized instance: settle on
/// the ground, take off at the authored `jump_velocity`, land.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayTrace {
    /// Authored take-off velocity that launched the jump (u/s).
    pub jump_velocity: f64,
    /// Feet height at take-off (world units).
    pub takeoff_feet_y: f64,
    /// Measured apex of the feet above take-off (world units).
    pub apex_height: f64,
    /// Integrator sub-steps from take-off to the landing step.
    pub air_steps: usize,
    /// Whether the actor landed back on a surface.
    pub landed: bool,
    /// Hero translation y at the end of the trace.
    pub final_y: f32,
}

/// One materialized instance scene plus its play trace.
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceReport {
    /// Logical store path of the scene.
    pub scene_path: String,
    /// Stable scene identifier stored in the document.
    pub scene_id: String,
    /// Content revision after creation.
    pub revision: String,
    /// Entities in the stored document.
    pub entity_count: usize,
    /// Per-tick jump trace over the reopened document.
    pub play: PlayTrace,
}

/// Observable verdicts of one full combination run, one field
/// group per acceptance criterion.
#[derive(Debug, Clone, PartialEq)]
pub struct CombinationReport {
    /// AC2: gallery preview blocker naming the missing dependency.
    pub gallery_missing_dep_blocker: String,
    /// AC2: preview wrote nothing (installed-kit snapshot equal).
    pub gallery_preview_wrote_nothing: bool,
    /// AC1: installed kit ids after the compatible pair install.
    pub installed_pair: Vec<String>,
    /// AC1: typed conflict explanation for the incompatible kit.
    pub clash_conflict: String,
    /// AC1: clash attempt left the store byte-identical.
    pub clash_store_unchanged: bool,
    /// AC2: historical kit version read back from the store.
    pub historico_version_read: String,
    /// Instance A (seed 42, jump 650 u/s).
    pub instance_a: InstanceReport,
    /// Instance B (seed 7, jump 900 u/s).
    pub instance_b: InstanceReport,
    /// AC1 independence: A jump velocity after mutation (1100).
    pub mutated_a_jump_velocity: f64,
    /// AC1 independence: A apex after mutation (must grow).
    pub mutated_a_apex: f64,
    /// AC1 independence: B stored bytes unchanged by A's mutation.
    pub b_bytes_unchanged_by_mutation: bool,
    /// AC1 independence: B apex unchanged by A's mutation.
    pub b_apex_unchanged_by_mutation: bool,
    /// AC3: hand-edited scene A bytes identical after uninstall.
    pub manual_edit_preserved_on_uninstall: bool,
    /// AC3: typed refusal when uninstalling a kit with dependents.
    pub dependent_refusal: String,
    /// AC3: kits still installed at the end (kit-dos remains).
    pub final_kit_ids: Vec<String>,
}

fn read_fixture(root: &Path, rel: &str) -> Result<Vec<u8>, String> {
    std::fs::read(root.join(rel)).map_err(|e| format!("read fixture {rel}: {e}"))
}

/// Byte snapshot of every installed-kit manifest in the store,
/// sorted by path: equality means "nothing was written".
fn kits_snapshot(
    store: &Arc<dyn editor_application::ports::project_store::ProjectStore>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for entry in store
        .list(editor_application::extension::kit::INSTALLED_KITS_PREFIX)
        .map_err(|e| format!("list kits: {e}"))?
    {
        let bytes = store
            .read(&entry.path)
            .map_err(|e| format!("read {}: {e}", entry.path))?;
        entries.push((entry.path, bytes));
    }
    entries.sort();
    Ok(entries)
}

/// Minimal valid kit manifest JSON with the given identity,
/// dependencies, functions, recipes and asset logical paths.
fn kit_json(
    id: &str,
    version: &str,
    dependencies: Value,
    functions: &[&str],
    recipes: &[&str],
    asset_paths: &[&str],
) -> Vec<u8> {
    let assets: Vec<Value> = asset_paths
        .iter()
        .map(|p| json!({ "logical_path": p, "path": "assets/asset.json" }))
        .collect();
    serde_json::to_vec(&json!({
        "format_version": 1,
        "id": id,
        "version": version,
        "required_domain_version": "0.1",
        "dependencies": dependencies,
        "capabilities": [
            { "kind": "commands", "description": "TASK-597 probe kit" }
        ],
        "permissions": [
            { "area": "commands", "scope": "write" },
            { "area": "recipes", "scope": "read" },
            { "area": "project", "scope": "read" }
        ],
        "content": {
            "functions": functions,
            "recipes": recipes,
            "assets": assets
        }
    }))
    .expect("probe manifest serializes")
}

fn builtin_dep() -> Value {
    json!([{ "id": "builtin.logic-recipes", "min_version": "0.92.0" }])
}

/// Incompatible probe (AC1 negative): claims uno's hero asset
/// path, so composition must refuse it before any write.
fn clash_manifest() -> Vec<u8> {
    kit_json(
        "kit.combinados.clash",
        "1.0.0",
        builtin_dep(),
        &["clashFn"],
        &["platformer_jump"],
        &["combinados/uno/hero"],
    )
}

/// Historical probe (AC2): an older kit version with the same
/// manifest format must still read back from the store.
fn historico_manifest() -> Vec<u8> {
    kit_json(
        KIT_HISTORICO,
        HISTORICO_VERSION,
        builtin_dep(),
        &["historicoFn"],
        &["platformer_jump"],
        &["combinados/historico/hero"],
    )
}

/// Dependent probe (AC3): declares a dependency on kit-dos, so
/// kit-dos cannot be uninstalled while this kit is installed.
fn tres_manifest() -> Vec<u8> {
    kit_json(
        "kit.combinados.tres",
        "1.0.0",
        json!([
            { "id": "builtin.logic-recipes", "min_version": "0.92.0" },
            { "id": KIT_DOS, "min_version": "1.0.0" }
        ]),
        &["tresFn"],
        &["platformer_jump"],
        &["combinados/tres/hero"],
    )
}

fn translation_of(entity: &editor_model::document::Entity) -> Option<(f32, f32)> {
    let transform = entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "editor.Transform2D")?;
    Some((
        transform.values["translation"]["x"].as_f64()? as f32,
        transform.values["translation"]["y"].as_f64()? as f32,
    ))
}

/// `game.PlatformCollider` values matching a fragment sprite
/// box: half extents are half the authored `scale`; the ground
/// sprite is `BottomCenter`-anchored (centre half a height up).
/// Surface kinds mirror the shipped kit layer (TASK-621):
/// ground solid, `platform_0` one-way, other platforms solid.
fn collider_values_for(entity_id: &str, transform_values: &Value) -> Value {
    let scale_x = transform_values["scale"]["x"].as_f64().unwrap_or(0.0);
    let scale_y = transform_values["scale"]["y"].as_f64().unwrap_or(0.0);
    let anchor_y = if entity_id == "ground" {
        scale_y / 2.0
    } else {
        0.0
    };
    let one_way = entity_id == "platform_0";
    json!({
        "half_width": scale_x / 2.0,
        "half_height": scale_y / 2.0,
        "anchor_x": 0.0,
        "anchor_y": anchor_y,
        "one_way": one_way,
    })
}

/// Materialize one instance: native fragment for `(seed,
/// parameters)` -> entities with kit colliders through
/// `SceneService` authoring -> hero standing on the ground with
/// the instance's own authored `game.PlatformProfile`. This is
/// the Defold prefab step: same recipe, independent document.
#[allow(clippy::too_many_arguments)]
pub fn build_instance(
    service: &SceneService,
    scene_path: &str,
    scene_id: &str,
    seed: u64,
    jump_velocity: f64,
    platform_count: i64,
    pickup_count: i64,
) -> Result<(String, String, usize), String> {
    let created = service
        .create(
            scene_path,
            scene_id,
            Some(format!("Combinados instance {scene_id}")),
        )
        .map_err(|e| step("create", e))?;
    check(
        created.scene_id == scene_id && created.entity_count == 0,
        format!("create: unexpected summary {created:?}"),
    )?;
    let parameters = json!({
        "platform_count": platform_count,
        "pickup_count": pickup_count,
        "level_width": 800,
        "enemy_speed": 60,
    });
    let fragment = build_fragment(seed, FRAGMENT_VERSION, &parameters);
    let fragment_entities = fragment["entities"]
        .as_array()
        .ok_or_else(|| "fragment: entities array missing".to_string())?;
    let mut revision = created.revision.clone();
    let mut ground_top: Option<f64> = None;
    for entry in fragment_entities {
        let id = entry["id"].as_str().unwrap_or_default().to_string();
        let name = entry["name"].as_str().unwrap_or_default().to_string();
        let raw_components = entry["components"]
            .as_array()
            .ok_or_else(|| format!("fragment entity {id}: components missing"))?;
        let mut components: Vec<ComponentInstance> = Vec::new();
        let mut transform_values: Option<Value> = None;
        for raw in raw_components {
            let type_id = raw["type_id"]
                .as_str()
                .ok_or_else(|| format!("fragment entity {id}: type_id missing"))?
                .to_string();
            if type_id == "editor.Transform2D" {
                transform_values = Some(raw["values"].clone());
            }
            components.push(ComponentInstance {
                type_id: ComponentTypeId::new(&type_id),
                values: raw["values"].clone(),
            });
        }
        if id == "ground" || id.starts_with("platform_") {
            let values = transform_values
                .as_ref()
                .ok_or_else(|| format!("fragment entity {id}: Transform2D missing"))?;
            let collider = collider_values_for(&id, values);
            if id == "ground" {
                let y = values["translation"]["y"].as_f64().unwrap_or(0.0);
                ground_top = Some(
                    y + collider["anchor_y"].as_f64().unwrap_or(0.0)
                        + collider["half_height"].as_f64().unwrap_or(0.0),
                );
            }
            components.push(ComponentInstance {
                type_id: ComponentTypeId::new("game.PlatformCollider"),
                values: collider,
            });
        }
        let (info, _) = service
            .create_entity(scene_path, &id, &name, components, Some(&revision))
            .map_err(|e| step(&format!("create_entity({id})"), e))?;
        revision = info.revision;
    }
    let ground_top = ground_top.ok_or_else(|| "fragment: ground entity missing".to_string())?;
    let hero_components = vec![
        ComponentInstance {
            type_id: ComponentTypeId::new("editor.Transform2D"),
            values: json!({
                "rotation": 0,
                "scale": { "x": 32, "y": 32 },
                "translation": { "x": 0, "y": ground_top + 16.0 },
            }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("editor.Sprite2D"),
            values: json!({
                "anchor": "Center",
                "color": { "a": 1, "b": 0.4, "g": 0.6, "r": 0.95 },
            }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("editor.Visible"),
            values: json!({ "visible": true }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("game.PlayerController"),
            values: json!({ "speed": 200.0, "jump_force": 400.0 }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("game.PlatformProfile"),
            values: json!({
                "gravity": 1400.0,
                "max_fall_speed": 900.0,
                "jump_velocity": jump_velocity,
            }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("game.PlatformCollider"),
            values: json!({
                "half_width": 16.0,
                "half_height": 16.0,
                "anchor_x": 0.0,
                "anchor_y": 0.0,
                "one_way": false,
            }),
        },
    ];
    let (info, _) = service
        .create_entity(
            scene_path,
            HERO_ID,
            "Player",
            hero_components,
            Some(&revision),
        )
        .map_err(|e| step("create_entity(hero)", e))?;
    revision = info.revision;
    let (_, doc) = service
        .open(scene_path)
        .map_err(|e| step("open(instance)", e))?;
    Ok((revision, scene_id.to_string(), doc.entities.len()))
}

/// Play one tick trace over a stored document with the shared
/// integrator: rects are the document's static colliders
/// (entities with `game.PlatformCollider` and no profile, the
/// same set Play integrates against), the actor settles, takes
/// off at its authored `jump_velocity` and must land again.
pub fn play_trace(doc: &SceneDocument) -> Result<PlayTrace, String> {
    let hero = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == HERO_ID)
        .ok_or_else(|| format!("play: hero {HERO_ID} missing"))?;
    let profile_values = hero
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "game.PlatformProfile")
        .map(|c| &c.values)
        .ok_or_else(|| "play: hero PlatformProfile missing".to_string())?;
    let profile: PlatformProfile = parse_platform_profile(profile_values);
    let mut rects: Vec<PlatformRect> = Vec::new();
    for entity in &doc.entities {
        let has_profile = entity
            .components
            .iter()
            .any(|c| c.type_id.as_str() == "game.PlatformProfile");
        let collider = entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "game.PlatformCollider");
        if let (Some(collider), false) = (collider, has_profile) {
            let (x, y) = translation_of(entity).ok_or_else(|| {
                format!("entity {} collider without translation", entity.id.as_str())
            })?;
            let parsed = parse_platform_collider(&collider.values);
            rects.push(PlatformRect::from_collider(&parsed, [x, y, 0.0]));
        }
    }
    check(
        !rects.is_empty(),
        "play: no static rects in document".to_string(),
    )?;
    let (start_x, start_y) =
        translation_of(hero).ok_or_else(|| "play: hero translation missing".to_string())?;
    let mut translation = [start_x, start_y, 0.0];
    let mut velocity = [0.0f32, 0.0f32];
    // Settle onto the ground before take-off.
    for _ in 0..5 {
        platform_step(
            &mut translation,
            &mut velocity,
            [16.0, 16.0],
            [0.0, 0.0],
            PLATFORM_FIXED_DT_SECS,
            profile.gravity,
            profile.max_fall_speed,
            &rects,
        );
    }
    let takeoff_feet_y = (translation[1] - 16.0) as f64;
    velocity[1] = profile.jump_velocity;
    let mut apex_height = 0.0f64;
    let mut air_steps = 0usize;
    let mut landed = false;
    for _ in 0..600 {
        let grounded = platform_step(
            &mut translation,
            &mut velocity,
            [16.0, 16.0],
            [0.0, 0.0],
            PLATFORM_FIXED_DT_SECS,
            profile.gravity,
            profile.max_fall_speed,
            &rects,
        );
        air_steps += 1;
        apex_height = apex_height.max((translation[1] - 16.0) as f64 - takeoff_feet_y);
        if grounded && air_steps > 2 {
            landed = true;
            break;
        }
    }
    Ok(PlayTrace {
        jump_velocity: profile.jump_velocity as f64,
        takeoff_feet_y,
        apex_height,
        air_steps,
        landed,
        final_y: translation[1],
    })
}

/// Run the full TASK-597 combination over a fresh project dir:
/// gallery missing-dependency probe, compatible pair install,
/// incompatible clash refusal, historical read-back, two
/// instances built and played per tick, mutation independence,
/// manual-edit-preserving uninstall and the dependent guard.
pub fn run_combination(request: &CombineRequest) -> Result<CombinationReport, String> {
    let service =
        SceneService::open_project(&request.project_dir).map_err(|e| step("open_project", e))?;
    let store: Arc<dyn editor_application::ports::project_store::ProjectStore> =
        service.store().clone();
    let mut registry = ExtensionRegistry::with_builtins();

    // --- AC2 gallery: missing dependency named, nothing written.
    let kits_before_gallery = kits_snapshot(&store)?;
    let preview = service
        .gallery_preview(
            &request.example_root,
            "gallery.combinados-dos",
            &GalleryPreviewRequest {
                params: None,
                seed: None,
                target_path: None,
            },
        )
        .map_err(|e| format!("gallery_preview: {e}"))?;
    check(
        !preview.ready,
        format!("gallery preview unexpectedly ready: {:?}", preview.blockers),
    )?;
    let gallery_blocker = preview
        .blockers
        .iter()
        .find(|b| b.contains("kit.fantasma"))
        .cloned()
        .ok_or_else(|| {
            format!(
                "gallery blockers do not name kit.fantasma: {:?}",
                preview.blockers
            )
        })?;
    let gallery_wrote_nothing = kits_snapshot(&store)? == kits_before_gallery;

    // --- AC1 compatible: both kits reuse platformer_jump, both
    // install checked (consumption of the builtin, no conflict).
    let uno_bytes = read_fixture(&request.example_root, "kits/kit-uno/kit.json")?;
    let dos_bytes = read_fixture(&request.example_root, "kits/kit-dos/kit.json")?;
    install_kit_checked(store.as_ref(), &mut registry, &uno_bytes)
        .map_err(|e| format!("install kit-uno: {e}"))?;
    install_kit_checked(store.as_ref(), &mut registry, &dos_bytes)
        .map_err(|e| format!("install kit-dos (shared platformer_jump must compose): {e}"))?;
    let installed_pair: Vec<String> = read_installed_kits(store.as_ref())
        .map_err(|e| format!("read_installed_kits: {e}"))?
        .iter()
        .map(|k| k.id.clone())
        .collect();
    check(
        installed_pair.contains(&KIT_UNO.to_string())
            && installed_pair.contains(&KIT_DOS.to_string()),
        format!("compatible pair not installed: {installed_pair:?}"),
    )?;

    // --- AC1 incompatible: clash kit refused, store byte-identical.
    let kits_before_clash = kits_snapshot(&store)?;
    let clash_err = install_kit_checked(store.as_ref(), &mut registry, &clash_manifest())
        .expect_err("clash kit must be refused");
    let clash_conflict = match clash_err {
        ComposeError::Conflicts(conflicts) => {
            check(
                conflicts.len() == 1
                    && conflicts[0].id == "combinados/uno/hero"
                    && conflicts[0]
                        .kits
                        .contains(&"kit.combinados.clash".to_string()),
                format!("unexpected conflicts: {conflicts:?}"),
            )?;
            format!(
                "{:?} {} shared by {:?}",
                conflicts[0].kind, conflicts[0].id, conflicts[0].kits
            )
        }
        other => return Err(format!("clash: expected typed Conflicts, got {other:?}")),
    };
    let clash_store_unchanged = kits_snapshot(&store)? == kits_before_clash
        && registry.get("kit.combinados.clash").is_none();
    check(
        clash_store_unchanged,
        "clash attempt wrote partial state".to_string(),
    )?;

    // --- AC2 historical: old kit version still reads from store.
    install_kit_checked(store.as_ref(), &mut registry, &historico_manifest())
        .map_err(|e| format!("install historico: {e}"))?;
    let historico_version_read = read_installed_kits(store.as_ref())
        .map_err(|e| format!("read historico: {e}"))?
        .iter()
        .find(|k| k.id == KIT_HISTORICO)
        .map(|k| k.version.clone())
        .ok_or_else(|| format!("historical kit {KIT_HISTORICO} missing after install"))?;
    check(
        historico_version_read == HISTORICO_VERSION,
        format!("historical version drifted: {historico_version_read}"),
    )?;
    uninstall_kit(store.as_ref(), &mut registry, KIT_HISTORICO)
        .map_err(|e| format!("uninstall historico: {e}"))?;

    // --- AC1 instances: same generator recipe, two prefabs,
    // different seeds and jump profiles; both must play.
    let path_a = "scenes/instancia-a.scene.json";
    let path_b = "scenes/instancia-b.scene.json";
    let (rev_a, _, count_a) = build_instance(&service, path_a, "combinados-a", 42, 650.0, 2, 1)?;
    // B keeps a single one-way platform: with a second (solid)
    // platform over the jump column the hero would bonk its
    // underside and the apex would measure the ceiling, not the
    // jump (seed 7 solid platform sits over x=0).
    let (rev_b, _, count_b) = build_instance(&service, path_b, "combinados-b", 7, 900.0, 1, 2)?;
    let (_, doc_a) = service.open(path_a).map_err(|e| step("open A", e))?;
    let (_, doc_b) = service.open(path_b).map_err(|e| step("open B", e))?;
    let play_a = play_trace(&doc_a)?;
    let play_b = play_trace(&doc_b)?;
    for (label, trace) in [("A", &play_a), ("B", &play_b)] {
        check(
            trace.landed && trace.apex_height > 1.0,
            format!("instance {label} did not jump and land: {trace:?}"),
        )?;
    }

    // --- AC1 independence: mutate A's jump_velocity; B's stored
    // bytes, revision and apex must not move, A's apex must grow.
    let b_bytes_before = store
        .read(path_b)
        .map_err(|e| format!("read B before mutation: {e}"))?;
    let profile_type = ComponentTypeId::new("game.PlatformProfile");
    let (info_mut, old_value) = service
        .set_component_field(
            path_a,
            HERO_ID,
            &profile_type,
            "jump_velocity",
            json!(1100.0),
            Some(&rev_a),
        )
        .map_err(|e| step("mutate A jump_velocity", e))?;
    check(
        old_value == json!(650.0),
        format!("mutate A: expected old 650.0, got {old_value}"),
    )?;
    let b_bytes_after = store
        .read(path_b)
        .map_err(|e| format!("read B after mutation: {e}"))?;
    let b_bytes_unchanged = b_bytes_after == b_bytes_before;
    let (info_b_after, doc_b_after) = service
        .open(path_b)
        .map_err(|e| step("open B after mutation", e))?;
    let play_b_after = play_trace(&doc_b_after)?;
    let b_apex_unchanged = info_b_after.revision == rev_b
        && (play_b_after.apex_height - play_b.apex_height).abs() < 0.01;
    let (_, doc_a_after) = service
        .open(path_a)
        .map_err(|e| step("open A after mutation", e))?;
    let play_a_after = play_trace(&doc_a_after)?;
    check(
        b_bytes_unchanged && b_apex_unchanged,
        format!(
            "mutation leaked into B: bytes_unchanged={b_bytes_unchanged} apex_unchanged={b_apex_unchanged} \
             ({} -> {})",
            play_b.apex_height, play_b_after.apex_height
        ),
    )?;
    check(
        play_a_after.apex_height > play_a.apex_height + 1.0,
        format!(
            "mutated A apex did not grow: {} -> {}",
            play_a.apex_height, play_a_after.apex_height
        ),
    )?;

    // --- AC3 manual edits + uninstall: hand-edit A's hero x,
    // retire kit-uno; scene bytes and kit-dos must survive.
    let transform_type = ComponentTypeId::new("editor.Transform2D");
    let (info_manual, _) = service
        .set_component_field(
            path_a,
            HERO_ID,
            &transform_type,
            "translation.x",
            json!(5.0),
            Some(&info_mut.revision),
        )
        .map_err(|e| step("manual edit A", e))?;
    let _ = info_manual;
    let a_bytes_before_uninstall = store
        .read(path_a)
        .map_err(|e| format!("read A before uninstall: {e}"))?;
    uninstall_kit(store.as_ref(), &mut registry, KIT_UNO)
        .map_err(|e| format!("uninstall kit-uno: {e}"))?;
    let a_bytes_after_uninstall = store
        .read(path_a)
        .map_err(|e| format!("read A after uninstall: {e}"))?;
    let manual_edit_preserved = a_bytes_after_uninstall == a_bytes_before_uninstall;
    // Scene A still opens and plays after its kit left; kit-dos
    // (dependency: builtin recipe only) is still installed.
    let (_, doc_a_final) = service
        .open(path_a)
        .map_err(|e| step("open A after uninstall", e))?;
    check(
        manual_edit_preserved && play_trace(&doc_a_final)?.landed,
        "scene A damaged by kit-uno uninstall".to_string(),
    )?;

    // --- AC3 dependent guard: kit-tres depends on kit-dos, so
    // retiring kit-dos is refused naming the dependent.
    install_kit_checked(store.as_ref(), &mut registry, &tres_manifest())
        .map_err(|e| format!("install kit-tres: {e}"))?;
    let refusal = uninstall_kit(store.as_ref(), &mut registry, KIT_DOS)
        .expect_err("uninstalling a depended-upon kit must be refused");
    let dependent_refusal = refusal.to_string();
    check(
        dependent_refusal.contains("kit.combinados.tres"),
        format!("refusal does not name dependent: {dependent_refusal}"),
    )?;
    uninstall_kit(store.as_ref(), &mut registry, "kit.combinados.tres")
        .map_err(|e| format!("uninstall kit-tres cleanup: {e}"))?;

    let final_kit_ids: Vec<String> = read_installed_kits(store.as_ref())
        .map_err(|e| format!("read final kits: {e}"))?
        .iter()
        .map(|k| k.id.clone())
        .collect();
    check(
        final_kit_ids == vec![KIT_DOS.to_string()],
        format!("unexpected final kits: {final_kit_ids:?}"),
    )?;

    Ok(CombinationReport {
        gallery_missing_dep_blocker: gallery_blocker,
        gallery_preview_wrote_nothing: gallery_wrote_nothing,
        installed_pair,
        clash_conflict,
        clash_store_unchanged,
        historico_version_read,
        instance_a: InstanceReport {
            scene_path: path_a.to_string(),
            scene_id: "combinados-a".to_string(),
            revision: rev_a,
            entity_count: count_a,
            play: play_a,
        },
        instance_b: InstanceReport {
            scene_path: path_b.to_string(),
            scene_id: "combinados-b".to_string(),
            revision: rev_b,
            entity_count: count_b,
            play: play_b,
        },
        mutated_a_jump_velocity: play_a_after.jump_velocity,
        mutated_a_apex: play_a_after.apex_height,
        b_bytes_unchanged_by_mutation: b_bytes_unchanged,
        b_apex_unchanged_by_mutation: b_apex_unchanged,
        manual_edit_preserved_on_uninstall: manual_edit_preserved,
        dependent_refusal,
        final_kit_ids,
    })
}
