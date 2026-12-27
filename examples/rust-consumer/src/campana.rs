//! TASK-624 (RS-03 R22): LUMI level generation and the campaign
//! recorrido, ported from the frozen producers:
//!
//! - generation: `examples/lumi/campana/gravedad/generar.py`
//!   (TASK-590) — the eight gravity-profile scenes. The Rust port
//!   emits the same scene documents; equality with the committed
//!   fixtures is canonical (parsed JSON values), because the
//!   Python writer emits insertion-ordered keys while
//!   `serde_json` here emits sorted keys. Value equality (and
//!   `revision_of_json_value` equality) is the canonical
//!   comparison the store itself uses.
//! - recorrido: `examples/lumi/campana/run-campana.mjs`
//!   (TASK-569) — chain the eight levels door-to-door through the
//!   shipped `play-scene` runner, persisting `progreso.json`
//!   after every level so a failure keeps earlier wins.
//!
//! The historical TASK-569 scenes/scripts and the TASK-590
//! gravity project are fixtures: read as oracles, never written.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

/// One gravity-campaign level as declared in `generar.py` LEVELS.
#[derive(Debug, Clone, Copy)]
pub struct GravityLevel {
    pub id: &'static str,
    pub name: &'static str,
    /// Level width W (ground sprite scale x).
    pub width: i64,
    /// Floating one-way platforms: (center_x, center_y, width).
    pub platforms: &'static [(i64, i64, i64)],
    /// Pickup centers (standing origin of their surface).
    pub pickups: &'static [(i64, i64)],
    /// Enemy patrol: (x, y, speed, range) on the walking lane.
    pub enemy: (i64, i64, i64, i64),
    pub goal_x: i64,
    pub spawn_x: i64,
}

/// The eight TASK-590 gravity levels (generar.py LEVELS, verbatim).
pub const GRAVITY_LEVELS: [GravityLevel; 8] = [
    GravityLevel {
        id: "nivel-1",
        name: "El despertar (gravedad)",
        width: 800,
        platforms: &[(-180, -202, 160), (60, -162, 180), (240, -212, 140)],
        pickups: &[(-300, -244), (-180, -174), (60, -134)],
        enemy: (170, -244, 60, 110),
        goal_x: 360,
        spawn_x: -360,
    },
    GravityLevel {
        id: "nivel-2",
        name: "Cinco plataformas (gravedad)",
        width: 800,
        platforms: &[
            (-260, -212, 140),
            (-120, -182, 140),
            (20, -152, 140),
            (160, -182, 140),
            (260, -212, 120),
        ],
        pickups: &[(-120, -142), (20, -112), (160, -142)],
        enemy: (60, -244, 60, 140),
        goal_x: 360,
        spawn_x: -360,
    },
    GravityLevel {
        id: "nivel-3",
        name: "Travesía ancha (gravedad)",
        width: 1200,
        platforms: &[
            (-380, -202, 180),
            (-80, -162, 180),
            (220, -192, 180),
            (430, -222, 160),
        ],
        pickups: &[(-520, -244), (-380, -162), (-80, -122), (300, -244)],
        enemy: (120, -244, 60, 150),
        goal_x: 560,
        spawn_x: -560,
    },
    GravityLevel {
        id: "nivel-4",
        name: "Guardián veloz (gravedad)",
        width: 800,
        platforms: &[(-200, -202, 160), (40, -162, 180), (260, -202, 140)],
        pickups: &[(-320, -244), (-200, -174), (40, -134)],
        enemy: (180, -244, 120, 150),
        goal_x: 360,
        spawn_x: -360,
    },
    GravityLevel {
        id: "nivel-5",
        name: "Cosecha (gravedad)",
        width: 800,
        platforms: &[(-160, -202, 160), (90, -162, 180)],
        pickups: &[
            (-300, -244),
            (-160, -174),
            (90, -134),
            (260, -244),
            (330, -244),
        ],
        enemy: (20, -244, 60, 100),
        goal_x: 360,
        spawn_x: -360,
    },
    GravityLevel {
        id: "nivel-6",
        name: "Paso estrecho (gravedad)",
        width: 640,
        platforms: &[(-140, -202, 150), (110, -172, 150)],
        pickups: &[(-140, -162), (110, -132)],
        enemy: (30, -244, 60, 170),
        goal_x: 280,
        spawn_x: -280,
    },
    GravityLevel {
        id: "nivel-7",
        name: "Solo suelo (gravedad)",
        width: 800,
        platforms: &[],
        pickups: &[(-140, -244), (240, -244)],
        enemy: (60, -244, 60, 130),
        goal_x: 360,
        spawn_x: -360,
    },
    GravityLevel {
        id: "nivel-8",
        name: "El molino final (gravedad)",
        width: 1000,
        platforms: &[
            (-340, -212, 150),
            (-180, -182, 150),
            (-20, -152, 150),
            (140, -182, 150),
            (300, -162, 150),
            (420, -202, 130),
        ],
        pickups: &[(-180, -142), (-20, -112), (140, -142), (340, -244)],
        enemy: (60, -244, 90, 150),
        goal_x: 460,
        spawn_x: -460,
    },
];

fn comp(type_id: &str, values: Value) -> Value {
    json!({"type_id": type_id, "values": values})
}

/// Sprite blocks of generar.py (verbatim values).
fn plat_sprite() -> Value {
    json!({"anchor": "Center", "color": {"a": 1, "b": 0.3, "g": 0.6, "r": 0.3}})
}
fn ground_sprite() -> Value {
    json!({"anchor": "BottomCenter", "color": {"a": 1, "b": 0.3, "g": 0.6, "r": 0.3}})
}
fn player_sprite() -> Value {
    json!({"anchor": "Center", "asset": "lumi.png", "color": {"a": 1.0, "b": 1.0, "g": 1.0, "r": 1.0}})
}
fn pickup_sprite() -> Value {
    json!({"anchor": "Center", "color": {"a": 1, "b": 0.2, "g": 0.85, "r": 0.95}})
}
fn enemy_sprite() -> Value {
    json!({"anchor": "Center", "color": {"a": 1, "b": 0.2, "g": 0.2, "r": 0.9}})
}
fn goal_sprite() -> Value {
    json!({"anchor": "Center", "asset": "lumi.png", "color": {"a": 1.0, "b": 0.4, "g": 0.9, "r": 0.2}})
}

/// `game.PlatformCollider` as in generar.py `pc(hw, hh, ow)`.
fn platform_collider(half_width: Value, half_height: Value, one_way: bool) -> Value {
    comp(
        "game.PlatformCollider",
        json!({
            "half_width": half_width,
            "half_height": half_height,
            "anchor_x": 0,
            "anchor_y": 0,
            "one_way": one_way,
        }),
    )
}

/// Mirrors generar.py `ent(...)`: Name + Transform, optional
/// Sprite, Visible only when `visible`, then extras. `local_id`
/// is authored only for `player`/`goal`.
#[allow(clippy::too_many_arguments)]
fn entity(
    id: &str,
    name: &str,
    x: i64,
    y: i64,
    sx: i64,
    sy: i64,
    sprite: Option<Value>,
    visible: bool,
    extra: Vec<Value>,
) -> Value {
    let mut components = vec![
        comp("editor.Name", json!({"name": name})),
        comp(
            "editor.Transform2D",
            json!({
                "rotation": 0,
                "scale": {"x": sx, "y": sy},
                "translation": {"x": x, "y": y},
            }),
        ),
    ];
    if let Some(sprite) = sprite {
        components.push(comp("editor.Sprite2D", sprite));
    }
    if visible {
        components.push(comp("editor.Visible", json!({"visible": true})));
    }
    components.extend(extra);
    let mut e = json!({"components": components, "id": id, "name": name});
    if id == "player" || id == "goal" {
        e["local_id"] = json!(id);
    }
    e
}

/// Generate the scene document of one gravity level — the Rust
/// port of generar.py `scene()` (same entities, components and
/// numeric types; key order is canonicalized by `serde_json`).
pub fn gravity_scene_json(level: &GravityLevel) -> Value {
    let w = level.width;
    let mut entities: Vec<Value> = Vec::new();
    entities.push(entity(
        "player",
        "Player",
        level.spawn_x,
        -240,
        1,
        1,
        Some(player_sprite()),
        true,
        vec![
            comp(
                "game.PlayerController",
                json!({"speed": 200, "jump_force": 400}),
            ),
            comp(
                "game.PlatformProfile",
                json!({"gravity": 1400, "max_fall_speed": 900, "jump_velocity": 650}),
            ),
            platform_collider(json!(16), json!(16), false),
        ],
    ));
    entities.push(entity(
        "ground",
        "Ground",
        0,
        -280,
        w,
        40,
        Some(ground_sprite()),
        true,
        vec![platform_collider(json!(w as f64 / 2.0), json!(20), false)],
    ));
    for (i, &(cx, cy, pw)) in level.platforms.iter().enumerate() {
        entities.push(entity(
            &format!("platform_{i}"),
            "Platform",
            cx,
            cy,
            pw,
            24,
            Some(plat_sprite()),
            true,
            vec![platform_collider(json!(pw as f64 / 2.0), json!(12), true)],
        ));
    }
    let (ex, ey, espeed, erange) = level.enemy;
    entities.push(entity(
        "enemy",
        "Enemy",
        ex,
        ey,
        1,
        1,
        Some(enemy_sprite()),
        false,
        vec![comp(
            "game.EnemyPatrol",
            json!({"speed": espeed, "patrol_range": erange}),
        )],
    ));
    for (i, &(px, py)) in level.pickups.iter().enumerate() {
        entities.push(entity(
            &format!("pickup_{i}"),
            "Pickup",
            px,
            py,
            1,
            1,
            Some(pickup_sprite()),
            false,
            vec![],
        ));
    }
    entities.push(entity(
        "goal",
        "Goal",
        level.goal_x,
        -244,
        1,
        1,
        Some(goal_sprite()),
        true,
        vec![],
    ));
    json!({
        "entities": entities,
        "name": level.name,
        "scene_id": level.id,
        "version": "0.1",
    })
}

/// Canonical scene equality used against the Python fixtures:
/// both documents parsed as `serde_json::Value` (sorted keys)
/// must serialize identically.
pub fn canonical_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

// ── Campaign recorrido (run-campana.mjs port) ─────────────────────

/// Campaign chaining request: explicit runner binary and dirs,
/// `--out` progress file, `--force` replay semantics.
#[derive(Debug, Clone)]
pub struct CampaignRequest {
    /// Shipped `play-scene` runner binary (workspace artifact).
    pub play_scene: PathBuf,
    /// Directory holding `<nivel>.scene.json` files.
    pub scenes_dir: PathBuf,
    /// Directory holding `<nivel>.win.txt` scripts.
    pub scripts_dir: PathBuf,
    /// `progreso.json` output path (written after every level).
    pub out: PathBuf,
    /// Replay even already-completed levels.
    pub force: bool,
    /// Campaign label persisted in progreso (`lumi` in 569).
    pub campaign: String,
}

/// Per-level outcome recorded in `progreso.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelOutcome {
    pub level_id: String,
    pub completed: bool,
    pub outcome: String,
    pub score: String,
    pub ticks: u64,
    pub result_line: String,
}

/// Result of a full (or stopped) campaign chain.
#[derive(Debug, Clone, PartialEq)]
pub struct CampaignReport {
    pub outcomes: Vec<LevelOutcome>,
    /// Levels skipped because already completed in progreso.
    pub skipped: Vec<String>,
    pub completed_count: usize,
}

fn save_progress(
    out: &Path,
    campaign: &str,
    levels: &BTreeMap<String, Value>,
) -> Result<(), String> {
    let doc = json!({"campaign": campaign, "levels": levels});
    let text =
        serde_json::to_string_pretty(&doc).map_err(|e| format!("progreso serialize: {e}"))?;
    std::fs::write(out, format!("{text}\n"))
        .map_err(|e| format!("progreso write {}: {e}", out.display()))
}

fn load_progress(out: &Path) -> BTreeMap<String, Value> {
    let Ok(text) = std::fs::read_to_string(out) else {
        return BTreeMap::new();
    };
    let Ok(doc) = serde_json::from_str::<Value>(&text) else {
        return BTreeMap::new();
    };
    let mut levels = BTreeMap::new();
    if let Some(obj) = doc["levels"].as_object() {
        for (k, v) in obj {
            levels.insert(k.clone(), v.clone());
        }
    }
    levels
}

/// Parse one `RESULT ...` line into fields (run-campana.mjs).
fn parse_result_line(line: &str) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::new();
    for part in line.strip_prefix("RESULT ").unwrap_or(line).split(' ') {
        if let Some((k, v)) = part.split_once('=') {
            fields.insert(k.to_string(), v.to_string());
        }
    }
    fields
}

/// Run the eight-level chain through `play-scene`, persisting
/// progress after each level and stopping at the first level
/// that does not win (completed wins are kept, as in the TS
/// runner). Level ids are `nivel-1`..=`nivel-8`.
pub fn run_campaign(request: &CampaignRequest) -> Result<CampaignReport, String> {
    let mut levels = if request.force {
        BTreeMap::new()
    } else {
        load_progress(&request.out)
    };
    let mut outcomes = Vec::new();
    let mut skipped = Vec::new();
    for n in 1..=8 {
        let level_id = format!("nivel-{n}");
        if levels.get(&level_id).map(|prev| &prev["completed"]) == Some(&json!(true)) {
            skipped.push(level_id);
            continue;
        }
        let scene = request.scenes_dir.join(format!("{level_id}.scene.json"));
        let script = request.scripts_dir.join(format!("{level_id}.win.txt"));
        let output = Command::new(&request.play_scene)
            .arg("--scene")
            .arg(&scene)
            .arg("--script")
            .arg(&script)
            .output()
            .map_err(|e| format!("spawn play-scene for {level_id}: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let result_line = stdout
            .lines()
            .find(|l| l.starts_with("RESULT"))
            .map(str::to_string);
        let Some(result_line) = result_line else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            levels.insert(
                level_id.clone(),
                json!({"completed": false, "error": format!("play-scene exit {:?}: {}", output.status.code(), stderr.trim())}),
            );
            save_progress(&request.out, &request.campaign, &levels)?;
            return Err(format!(
                "{level_id}: play-scene produced no RESULT (exit {:?})",
                output.status.code()
            ));
        };
        let fields = parse_result_line(&result_line);
        let completed =
            fields.get("outcome").map(String::as_str) == Some("win") && output.status.success();
        let ticks: u64 = fields
            .get("ticks")
            .and_then(|t| t.parse().ok())
            .unwrap_or(0);
        levels.insert(
            level_id.clone(),
            json!({
                "completed": completed,
                "outcome": fields.get("outcome").cloned().unwrap_or_default(),
                "score": fields.get("score").cloned().unwrap_or_default(),
                "ticks": ticks,
                "result": result_line,
            }),
        );
        save_progress(&request.out, &request.campaign, &levels)?;
        outcomes.push(LevelOutcome {
            level_id: level_id.clone(),
            completed,
            outcome: fields.get("outcome").cloned().unwrap_or_default(),
            score: fields.get("score").cloned().unwrap_or_default(),
            ticks,
            result_line,
        });
        if !completed {
            return Err(format!(
                "{level_id}: chain stops (not a win); progress saved"
            ));
        }
    }
    let completed_count = levels
        .values()
        .filter(|v| v["completed"] == json!(true))
        .count();
    Ok(CampaignReport {
        outcomes,
        skipped,
        completed_count,
    })
}
