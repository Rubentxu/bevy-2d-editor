//! TASK-621 (KIT-01 R22): playable platformer kit created from an
//! external Rust consumer, with the jump-control surface named,
//! queried and measured.
//!
//! No parallel engine and no generator fork: the level fragment
//! comes from the shipped native generator
//! (`editor_application::extension::generator::platformer::build_fragment`,
//! TASK-215 — same seed + declared parameters => identical bytes),
//! the scene is created through `SceneService::create` + typed
//! authoring (TASK-620 contract, unchanged), and every physics
//! probe drives the shared pure integrator
//! `gameplay_runtime::jump::platform_step` (TASK-578) — the exact
//! code the editor preview, `play-scene` and `play-window` run.
//!
//! ## What controls the jump (named surface)
//!
//! | Parameter | Unit | Default | Provenance |
//! |---|---|---|---|
//! | `game.PlatformProfile.jump_velocity` | world units/s (take-off velocity) | 650 | authored in scene, else runtime default `PlatformProfile::default()` |
//! | `game.PlatformProfile.gravity` | world units/s² | 1400 | authored, else runtime default |
//! | `game.PlatformProfile.max_fall_speed` | world units/s | 900 | authored, else runtime default |
//! | `game.PlayerController.jump_force` (legacy) | impulse units/pulse (`y += jump_force * 0.1`) | 400 (schema) | legacy-authored; **inactive** while a profile is present, never converted to `jump_velocity` |
//!
//! Apex of a profile jump is `jump_velocity² / (2 · gravity)` world
//! units (measured here with `platform_step` at the shared fixed
//! 1/60 s sub-step), so raising `jump_velocity` at fixed `gravity`
//! raises the apex quadratically — the observable this kit prints.
//!
//! ## Surface kinds (AC1)
//!
//! Assigned by this kit layer over the generator fragment:
//! `ground` is **solid** (`one_way=false`: lands on top, bonks the
//! underside), `platform_0` is **one-way** (`one_way=true`: lands
//! from above, passes through from below) and the authored
//! `decoration` entity carries **no collider at all** (visual only;
//! actors fall through it). The hero stands on the ground with
//! `game.PlatformProfile` + `game.PlatformCollider` + the legacy
//! `game.PlayerController`, so the legacy field stays visible as
//! reported-but-inactive instead of being silently converted.

use std::path::{Path, PathBuf};

use editor_application::extension::generator::platformer::build_fragment;
use editor_application::scene_service::{SceneService, SemanticError};
use editor_model::component::ComponentInstance;
use editor_model::document::SceneDocument;
use editor_model::schema::ComponentTypeId;
use gameplay_runtime::components::{
    PlatformProfile, parse_platform_collider, parse_platform_profile,
};
use gameplay_runtime::jump::{PLATFORM_FIXED_DT_SECS, PlatformRect, platform_step};
use serde_json::{Value, json};

/// Generator fragment version pinned by this kit (TASK-215 golden).
pub const KIT_FRAGMENT_VERSION: &str = "1.0.0";

/// Hero entity id in the created kit scene.
pub const HERO_ID: &str = "hero";
/// Decorative (collider-less) entity id in the created kit scene.
pub const DECORATION_ID: &str = "decoration";

fn step(name: &str, error: SemanticError) -> String {
    format!("{name}: {} ({})", error.message(), error.code())
}

fn check(condition: bool, message: String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message) }
}

/// How an authored surface interacts with a profile actor (AC1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceKind {
    /// `game.PlatformCollider` with `one_way=false`: land on top,
    /// bonk the underside while rising.
    Solid,
    /// `game.PlatformCollider` with `one_way=true`: land from
    /// above only, pass through from below/sides.
    OneWay,
    /// No `game.PlatformCollider` component: visual only, actors
    /// fall through.
    Decorative,
}

impl SurfaceKind {
    /// Stable lowercase name for reports/README tables.
    pub fn as_str(&self) -> &'static str {
        match self {
            SurfaceKind::Solid => "solid",
            SurfaceKind::OneWay => "one-way",
            SurfaceKind::Decorative => "decorative",
        }
    }
}

/// One surface of the created kit scene, as authored.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceReport {
    /// Entity id (`ground`, `platform_0`, `platform_1`, `decoration`…).
    pub entity_id: String,
    /// Authored interaction kind.
    pub kind: SurfaceKind,
    /// `Some(one_way)` when a `game.PlatformCollider` was authored,
    /// `None` for decorative (collider-less) surfaces.
    pub one_way: Option<bool>,
}

/// Which parameter actually launches this actor's jump (AC2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpMode {
    /// `game.PlatformProfile` present: `jump_velocity` (u/s) with
    /// gravity integration; legacy `jump_force` is inactive.
    Profile,
    /// No profile: legacy `game.PlayerController.jump_force`
    /// impulse (`y += jump_force * 0.1` per pulse). Reported
    /// verbatim — never converted into a velocity.
    Legacy,
}

/// Consumer query over a scene document: the active jump value,
/// its unit and its provenance for one entity (AC2). This is the
/// inspector-equivalent surface available to an in-process Rust
/// consumer; the GUI inspector is editor-bevy scope (not touched).
#[derive(Debug, Clone, PartialEq)]
pub struct JumpControlReport {
    /// Entity queried.
    pub entity_id: String,
    /// Which parameter controls the jump.
    pub mode: JumpMode,
    /// Active take-off velocity in world units/s. `Some` only in
    /// profile mode (authored value or runtime default, see
    /// `provenance`); `None` in legacy mode — no velocity is
    /// invented from the legacy impulse.
    pub jump_velocity: Option<f64>,
    /// Gravity in world units/s² (profile mode only).
    pub gravity: Option<f64>,
    /// Terminal fall speed in world units/s (profile mode only).
    pub max_fall_speed: Option<f64>,
    /// Unit of the active control, verbatim.
    pub jump_unit: &'static str,
    /// Where the active value came from: `authored:…`,
    /// `runtime-default:…` or `legacy-authored:…`.
    pub provenance: &'static str,
    /// Legacy `game.PlayerController.jump_force` when authored.
    /// Reported verbatim, never converted.
    pub legacy_jump_force: Option<f64>,
    /// `true` only in legacy mode (no profile present).
    pub legacy_controls_jump: bool,
    /// Human-readable explanation of the active wiring.
    pub note: String,
}

/// Declared kit generation request: generator seed/parameters plus
/// the authored platform profile. Every field is explicit so two
/// runs with the same request produce the same fragment and scene.
#[derive(Debug, Clone)]
pub struct KitPlatformerRequest {
    /// Project directory holding the scene layout (created if absent).
    pub project_dir: PathBuf,
    /// Logical store path of the scene.
    pub scene_path: String,
    /// Stable identifier stored in the scene document.
    pub scene_id: String,
    /// Human-readable scene name.
    pub scene_name: String,
    /// Generator seed (TASK-215 SplitMix32 corpus).
    pub seed: u64,
    /// Floating platform count (generator parameter, default 2).
    pub platform_count: i64,
    /// Pickup count (generator parameter, default 1).
    pub pickup_count: i64,
    /// Level width in world units (generator parameter, default 800).
    pub level_width: i64,
    /// Enemy patrol speed (generator parameter, default 60; 0 freezes).
    pub enemy_speed: i64,
    /// Authored `game.PlatformProfile.jump_velocity` (world units/s).
    /// Applied through a revision-guarded authoring edit (and its
    /// undo) on top of the 650 u/s starting value the hero is
    /// created with.
    pub jump_velocity: f64,
    /// Authored `game.PlatformProfile.gravity` (world units/s²).
    pub gravity: f64,
    /// Authored `game.PlatformProfile.max_fall_speed` (world units/s).
    pub max_fall_speed: f64,
    /// Legacy `game.PlayerController.jump_force` authored on the
    /// hero (impulse units/pulse). Visible in reports; inactive
    /// while the profile is present; never converted.
    pub hero_jump_force: f64,
    /// Legacy `game.PlayerController.speed` (world units/s).
    pub hero_speed: f64,
}

impl KitPlatformerRequest {
    /// Request with the TASK-621 defaults (seed 42, shipped profile
    /// 650/1400/900, legacy jump_force 400 kept visible).
    pub fn new(project_dir: PathBuf) -> Self {
        Self {
            project_dir,
            scene_path: "scenes/kit621.scene.json".to_string(),
            scene_id: "kit621-main".to_string(),
            scene_name: "KIT-01 platformer kit".to_string(),
            seed: 42,
            platform_count: 2,
            pickup_count: 1,
            level_width: 800,
            enemy_speed: 60,
            jump_velocity: 650.0,
            gravity: 1400.0,
            max_fall_speed: 900.0,
            hero_jump_force: 400.0,
            hero_speed: 200.0,
        }
    }
}

/// Observable result of one successful kit creation run.
#[derive(Debug, Clone, PartialEq)]
pub struct KitPlatformerReport {
    /// Logical store path of the scene.
    pub scene_path: String,
    /// Stable scene identifier, identical before and after reopen.
    pub scene_id: String,
    /// Generator seed used.
    pub seed: u64,
    /// `revision_of_bytes` of the native generator fragment —
    /// the frozen-corpus fingerprint for `(seed, parameters)`.
    pub fragment_revision: String,
    /// Content revision at the end (after reopen).
    pub final_revision: String,
    /// Entities in the reopened document (fragment + decoration + hero).
    pub entity_count: usize,
    /// Authored surfaces with their kinds.
    pub surfaces: Vec<SurfaceReport>,
    /// Active jump-control query over the reopened hero.
    pub jump: JumpControlReport,
    /// Guarded inverse edit restored the pre-apply jump value.
    pub undo_verified: bool,
    /// Jump velocity persisted after apply → undo → re-apply → reopen.
    pub applied_jump_velocity: f64,
}

/// Surface kind this kit assigns to a fragment entity id: ground
/// solid, first floating platform one-way, further floating
/// platforms solid. Non-platform entities get no collider.
pub fn surface_kind_for(entity_id: &str) -> SurfaceKind {
    match entity_id {
        "ground" => SurfaceKind::Solid,
        "platform_0" => SurfaceKind::OneWay,
        id if id.starts_with("platform_") => SurfaceKind::Solid,
        _ => SurfaceKind::Decorative,
    }
}

/// `game.PlatformCollider` values matching the fragment sprite box
/// of `entity_id`: half extents are half the authored `scale`;
/// the ground sprite is `BottomCenter`-anchored, so its collider
/// centre sits half its height above the translation.
fn collider_values_for(entity_id: &str, transform_values: &Value) -> Value {
    let scale_x = transform_values["scale"]["x"].as_f64().unwrap_or(0.0);
    let scale_y = transform_values["scale"]["y"].as_f64().unwrap_or(0.0);
    let anchor_y = if entity_id == "ground" {
        scale_y / 2.0
    } else {
        0.0
    };
    json!({
        "half_width": scale_x / 2.0,
        "half_height": scale_y / 2.0,
        "anchor_x": 0.0,
        "anchor_y": anchor_y,
        "one_way": surface_kind_for(entity_id) == SurfaceKind::OneWay,
    })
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

/// AC2 query: resolve the active jump control for one entity in a
/// scene document. The legacy `jump_force` is reported verbatim
/// when authored and is **never** converted into a velocity; with
/// a profile present it is flagged inactive, without one the
/// velocity fields stay `None` and the impulse semantics are
/// named instead.
pub fn jump_control_report(
    doc: &SceneDocument,
    entity_id: &str,
) -> Result<JumpControlReport, String> {
    let entity = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == entity_id)
        .ok_or_else(|| format!("jump_control_report: entity {entity_id} missing"))?;
    let component = |type_id: &str| {
        entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == type_id)
            .map(|c| &c.values)
    };
    let legacy_jump_force = component("game.PlayerController")
        .and_then(|v| v.get("jump_force"))
        .and_then(Value::as_f64);
    match component("game.PlatformProfile") {
        Some(values) => {
            // Same resolution the runtime applies
            // (`parse_platform_profile`): per-field fallback to
            // `PlatformProfile::default()` for missing,
            // non-finite or non-positive values. Provenance names
            // which branch produced the active velocity.
            let profile = parse_platform_profile(values);
            let default = PlatformProfile::default();
            let authored = values
                .get("jump_velocity")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v > 0.0);
            let (provenance, note) = match authored {
                Some(_) => (
                    "authored:game.PlatformProfile.jump_velocity",
                    format!(
                        "game.PlatformProfile.jump_velocity={} u/s launches the jump \
                         (gravity {} u/s², terminal {} u/s); \
                         game.PlayerController.jump_force={} is legacy impulse and \
                         does NOT control this jump — no conversion applied",
                        profile.jump_velocity,
                        profile.gravity,
                        profile.max_fall_speed,
                        legacy_jump_force
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "absent".to_string())
                    ),
                ),
                None => (
                    "runtime-default:PlatformProfile::default()",
                    format!(
                        "no authored jump_velocity: runtime default {} u/s applies \
                         (gravity {} u/s², terminal {} u/s); \
                         game.PlayerController.jump_force={} is legacy impulse and \
                         does NOT control this jump — no conversion applied",
                        profile.jump_velocity,
                        profile.gravity,
                        profile.max_fall_speed,
                        legacy_jump_force
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "absent".to_string())
                    ),
                ),
            };
            let _ = default;
            Ok(JumpControlReport {
                entity_id: entity_id.to_string(),
                mode: JumpMode::Profile,
                jump_velocity: Some(profile.jump_velocity as f64),
                gravity: Some(profile.gravity as f64),
                max_fall_speed: Some(profile.max_fall_speed as f64),
                jump_unit: "world units/s (take-off velocity)",
                provenance,
                legacy_jump_force,
                legacy_controls_jump: false,
                note,
            })
        }
        None => Ok(JumpControlReport {
            entity_id: entity_id.to_string(),
            mode: JumpMode::Legacy,
            jump_velocity: None,
            gravity: None,
            max_fall_speed: None,
            jump_unit: "legacy impulse units/pulse (y += jump_force * 0.1)",
            provenance: "legacy-authored:game.PlayerController.jump_force",
            legacy_jump_force,
            legacy_controls_jump: true,
            note: format!(
                "no game.PlatformProfile: legacy jump_force={} applies one impulse \
                 step per pulse (jump_force * 0.1 world units); no jump_velocity \
                 exists and none is derived from it",
                legacy_jump_force
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "absent".to_string())
            ),
        }),
    }
}

/// Static rects of a scene document: entities carrying a
/// `game.PlatformCollider` and no `game.PlatformProfile` (the
/// same static set `platform_profile_system` integrates against).
/// Returns `(entity_id, rect)` in document order.
pub fn platform_rects_from_doc(doc: &SceneDocument) -> Result<Vec<(String, PlatformRect)>, String> {
    let mut rects = Vec::new();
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
                format!(
                    "entity {} has collider but no translation",
                    entity.id.as_str()
                )
            })?;
            let parsed = parse_platform_collider(&collider.values);
            rects.push((
                entity.id.as_str().to_string(),
                PlatformRect::from_collider(&parsed, [x, y, 0.0]),
            ));
        }
    }
    Ok(rects)
}

/// One integrator step of a probe trace (post-step state).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceStep {
    /// Actor translation y after the step (world units).
    pub y: f32,
    /// Vertical velocity after the step (world units/s).
    pub velocity_y: f32,
    /// Grounded flag returned by `platform_step`.
    pub grounded: bool,
}

/// Drive the shared `platform_step` integrator for one probe actor
/// and return the per-sub-step trace. This is a measurement
/// harness over production physics, not a second simulator.
#[allow(clippy::too_many_arguments)]
pub fn simulate_actor(
    start: [f32; 3],
    velocity: [f32; 2],
    half_size: [f32; 2],
    anchor_offset: [f32; 2],
    profile: &PlatformProfile,
    rects: &[PlatformRect],
    max_steps: usize,
) -> Vec<TraceStep> {
    let mut translation = start;
    let mut velocity = velocity;
    let mut trace = Vec::new();
    for _ in 0..max_steps {
        let grounded = platform_step(
            &mut translation,
            &mut velocity,
            half_size,
            anchor_offset,
            PLATFORM_FIXED_DT_SECS,
            profile.gravity,
            profile.max_fall_speed,
            rects,
        );
        trace.push(TraceStep {
            y: translation[1],
            velocity_y: velocity[1],
            grounded,
        });
        if grounded && velocity[1] == 0.0 && trace.len() > 1 {
            // Landed and at rest on the first landing after motion;
            // callers that need post-landing steps can inspect the
            // final state. Stop so traces stay short and stable.
            let moved = trace.iter().rev().skip(1).take(4).any(|s| !s.grounded);
            if moved {
                break;
            }
        }
    }
    trace
}

/// Measured jump on an infinite solid floor (top at y=0):
/// launches at `jump_velocity` under `gravity` and reports the
/// apex height above take-off plus the air sub-steps until the
/// landing step. Theory: `apex ≈ jump_velocity² / (2·gravity)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JumpMeasurement {
    /// Take-off velocity used (world units/s).
    pub jump_velocity: f64,
    /// Gravity used (world units/s²).
    pub gravity: f64,
    /// Measured apex of the feet above the floor (world units).
    pub apex_height: f64,
    /// Sub-steps from launch to the landing step (inclusive).
    pub air_steps: usize,
    /// Whether the actor landed back on the floor.
    pub landed: bool,
}

/// Shared-profile jump measurement (`measure_jump` in README ACs):
/// half size 16×16 centred on the origin, so feet start at y=0.
pub fn measure_jump(jump_velocity: f64, gravity: f64, max_fall_speed: f64) -> JumpMeasurement {
    let floor = PlatformRect {
        left: -100_000.0,
        right: 100_000.0,
        top: 0.0,
        bottom: -40.0,
        one_way: false,
    };
    let profile = PlatformProfile {
        gravity: gravity as f32,
        max_fall_speed: max_fall_speed as f32,
        jump_velocity: jump_velocity as f32,
    };
    let trace = simulate_actor(
        [0.0, 16.0, 0.0],
        [0.0, jump_velocity as f32],
        [16.0, 16.0],
        [0.0, 0.0],
        &profile,
        &[floor],
        1200,
    );
    let apex_height = trace
        .iter()
        .map(|s| (s.y - 16.0) as f64)
        .fold(0.0f64, f64::max);
    JumpMeasurement {
        jump_velocity,
        gravity,
        apex_height,
        air_steps: trace.len(),
        landed: trace.last().is_some_and(|s| s.grounded),
    }
}

fn stored_scene_text(project_dir: &Path, scene_path: &str) -> Result<String, String> {
    std::fs::read_to_string(project_dir.join(scene_path))
        .map_err(|e| format!("read stored scene {scene_path}: {e}"))
}

/// Create the playable kit scene in `request.project_dir`.
///
/// Sequence: native fragment (`build_fragment` with the declared
/// seed/parameters) → entities through `SceneService` authoring
/// with kit colliders (ground solid, `platform_0` one-way, other
/// platforms solid) → collider-less decoration → hero standing on
/// the ground (`PlayerController` legacy fields + authored
/// `PlatformProfile` starting at the 650 u/s default +
/// `PlatformCollider`) → revision-guarded edit of
/// `jump_velocity` to the requested value → undo by inverse edit
/// (restores the starting value, verified by read-back) → re-apply
/// → reopen through a fresh service and verify identity, surfaces
/// and the active jump query.
///
/// Undo here is the store-backed inverse edit TASK-620 verified
/// (the operation returns the old value, exactly the payload the
/// GUI captures): a store-backed ChangeSet apply needs the
/// `ApplyCommandFn` edge from `editor-bevy`, which a render-free
/// consumer cannot provide — declared in README, not faked.
pub fn run_kit_platformer(request: &KitPlatformerRequest) -> Result<KitPlatformerReport, String> {
    let path = request.scene_path.as_str();
    let service =
        SceneService::open_project(&request.project_dir).map_err(|e| step("open_project", e))?;
    let created = service
        .create(path, &request.scene_id, Some(request.scene_name.clone()))
        .map_err(|e| step("create", e))?;
    check(
        created.scene_id == request.scene_id && created.entity_count == 0,
        format!("create: unexpected summary {created:?}"),
    )?;

    // Native generator fragment for the declared seed/parameters.
    let parameters = json!({
        "platform_count": request.platform_count,
        "pickup_count": request.pickup_count,
        "level_width": request.level_width,
        "enemy_speed": request.enemy_speed,
    });
    let fragment = build_fragment(request.seed, KIT_FRAGMENT_VERSION, &parameters);
    let fragment_bytes =
        serde_json::to_vec(&fragment).map_err(|e| format!("fragment serialize: {e}"))?;
    let fragment_revision = editor_model::revision::revision_of_bytes(&fragment_bytes);
    let fragment_entities = fragment["entities"]
        .as_array()
        .ok_or_else(|| "fragment: entities array missing".to_string())?;

    let mut revision = created.revision.clone();
    let mut surfaces: Vec<SurfaceReport> = Vec::new();
    let mut ground_top: Option<f64> = None;

    // Fragment entities + kit colliders (AC1 surface kinds).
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
        let kind = surface_kind_for(&id);
        let is_platform = id == "ground" || id.starts_with("platform_");
        if is_platform {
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
            surfaces.push(SurfaceReport {
                entity_id: id.clone(),
                kind,
                one_way: Some(kind == SurfaceKind::OneWay),
            });
        }
        let (info, _) = service
            .create_entity(path, &id, &name, components, Some(&revision))
            .map_err(|e| step(&format!("create_entity({id})"), e))?;
        revision = info.revision;
    }
    let ground_top = ground_top.ok_or_else(|| "fragment: ground entity missing".to_string())?;

    // Decoration: visual band (x in [-100, 100], y in [-160, -80])
    // with NO collider (falls through); the hero's jump arc at x=0
    // crosses it on the way up and down.
    let decoration_components = vec![
        ComponentInstance {
            type_id: ComponentTypeId::new("editor.Transform2D"),
            values: json!({
                "rotation": 0,
                "scale": {"x": 200, "y": 80},
                "translation": {"x": 0, "y": -120},
            }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("editor.Sprite2D"),
            values: json!({
                "anchor": "Center",
                "color": {"a": 1, "b": 0.9, "g": 0.5, "r": 0.5},
            }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("editor.Visible"),
            values: json!({"visible": true}),
        },
    ];
    let (info, _) = service
        .create_entity(
            path,
            DECORATION_ID,
            "Decoration",
            decoration_components,
            Some(&revision),
        )
        .map_err(|e| step("create_entity(decoration)", e))?;
    revision = info.revision;
    surfaces.push(SurfaceReport {
        entity_id: DECORATION_ID.to_string(),
        kind: SurfaceKind::Decorative,
        one_way: None,
    });

    // Hero standing on the ground: feet exactly on the ground top
    // (half height 16, centred collider => y = top + 16). Legacy
    // PlayerController fields stay authored and visible; the
    // profile starts at the shared 650 u/s default and is edited
    // to the requested value below.
    let hero_y = ground_top + 16.0;
    let default_jump = PlatformProfile::default().jump_velocity as f64;
    let hero_components = vec![
        ComponentInstance {
            type_id: ComponentTypeId::new("editor.Transform2D"),
            values: json!({
                "rotation": 0,
                "scale": {"x": 32, "y": 32},
                "translation": {"x": 0, "y": hero_y},
            }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("editor.Sprite2D"),
            values: json!({
                "anchor": "Center",
                "color": {"a": 1, "b": 0.4, "g": 0.6, "r": 0.95},
            }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("editor.Visible"),
            values: json!({"visible": true}),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("game.PlayerController"),
            values: json!({
                "speed": request.hero_speed,
                "jump_force": request.hero_jump_force,
            }),
        },
        ComponentInstance {
            type_id: ComponentTypeId::new("game.PlatformProfile"),
            values: json!({
                "gravity": request.gravity,
                "max_fall_speed": request.max_fall_speed,
                "jump_velocity": default_jump,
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
        .create_entity(path, HERO_ID, "Player", hero_components, Some(&revision))
        .map_err(|e| step("create_entity(hero)", e))?;
    revision = info.revision;

    // Apply the declared jump_velocity (guarded edit), undo it by
    // inverse edit (old value returned by the apply), verify by
    // read-back, then re-apply as the persisted final state.
    let profile_type = ComponentTypeId::new("game.PlatformProfile");
    let (info_apply, old_value) = service
        .set_component_field(
            path,
            HERO_ID,
            &profile_type,
            "jump_velocity",
            json!(request.jump_velocity),
            Some(&revision),
        )
        .map_err(|e| step("apply jump_velocity", e))?;
    check(
        old_value == json!(default_jump),
        format!("apply jump_velocity: expected old {default_jump}, got {old_value}"),
    )?;
    let (info_undo, _) = service
        .set_component_field(
            path,
            HERO_ID,
            &profile_type,
            "jump_velocity",
            old_value,
            Some(&info_apply.revision),
        )
        .map_err(|e| step("undo jump_velocity", e))?;
    let (_, doc_undone) = service
        .open(path)
        .map_err(|e| step("open(after undo)", e))?;
    let undone = jump_control_report(&doc_undone, HERO_ID)?;
    let undo_verified = undone.jump_velocity == Some(default_jump);
    check(
        undo_verified,
        format!(
            "undo jump_velocity: expected restored {default_jump}, got {:?}",
            undone.jump_velocity
        ),
    )?;
    let (info_final, _) = service
        .set_component_field(
            path,
            HERO_ID,
            &profile_type,
            "jump_velocity",
            json!(request.jump_velocity),
            Some(&info_undo.revision),
        )
        .map_err(|e| step("re-apply jump_velocity", e))?;

    // Reopen through a fresh service: stable identity + query.
    let reopened = SceneService::open_project(&request.project_dir)
        .map_err(|e| step("open_project(reopen)", e))?;
    let (info_re, doc_re) = reopened.open(path).map_err(|e| step("open(reopen)", e))?;
    check(
        info_re.scene_id == request.scene_id && info_re.revision == info_final.revision,
        format!(
            "reopen: identity/revision drifted: {} / {} vs {}",
            info_re.scene_id, info_re.revision, info_final.revision
        ),
    )?;
    let jump = jump_control_report(&doc_re, HERO_ID)?;
    check(
        jump.jump_velocity == Some(request.jump_velocity)
            && jump.provenance == "authored:game.PlatformProfile.jump_velocity",
        format!("reopen: jump query drifted: {jump:?}"),
    )?;
    let _ = stored_scene_text(&request.project_dir, path)?;

    Ok(KitPlatformerReport {
        scene_path: path.to_string(),
        scene_id: info_re.scene_id.clone(),
        seed: request.seed,
        fragment_revision,
        final_revision: info_re.revision.clone(),
        entity_count: doc_re.entities.len(),
        surfaces,
        jump,
        undo_verified,
        applied_jump_velocity: request.jump_velocity,
    })
}
