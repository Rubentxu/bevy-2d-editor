//! TASK-559 [LUMI-05] — play and export EXACTLY the scene created in
//! each route, and compare scene vs BSN outcomes.
//!
//! Two versioned documents of "El despertar" are played through the
//! product `play-scene` binary (TASK-203):
//!
//! - SDK route (TASK-558): `examples/lumi/sdk/project/scenes/
//!   el-despertar.scene.json` (sha256 f6fb7f77...).
//! - GUI route (TASK-557 assisted repetition, captured by
//!   `frontend/tests/task559-lumi-cross.spec.ts`):
//!   `examples/lumi/gui/project/scenes/el-despertar.scene.json`
//!   (sha256 4e03dc58... at capture time).
//!
//! For each document this test plays win / lose / incomplete /
//! restart scripts over `--scene`, exports the document through the
//! public per-entity BSN codegen (`emit_bsn_source_from_document`,
//! the TASK-342 path `play_scene_bsn.rs` pins for Forest), plays the
//! same scripts over `--bsn`, and requires the same RESULT lines.
//! It also checks the other BSN dialect (`export_to_bsn_text`, the
//! editor asset-export surface) and that moving one seed changes
//! the expected trace (AC2).
//!
//! Pinned divergence (observed, not hidden): the GUI-authored
//! layout cannot WIN headlessly. Its seeds climb to y=92 while the
//! Goal sits at y=-122; the headless runtime has no gravity/descent
//! (TASK-555), so after collecting 3/3 at y=102 the player can
//! never descend to the Goal. The same script over the GUI Play
//! preview (gravity arc) is a different physics route. The test
//! pins `playing score=3/3` for the GUI scene instead of a win.

use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use editor_model::component::ComponentInstance;
use editor_model::scene_asset::{SceneAssetDocument, SceneAssetEntity, SceneAssetRole};
use serde_json::Value;

fn lumi_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lumi")
        .join(rel)
}

fn sdk_scene() -> PathBuf {
    lumi_path("sdk/project/scenes/el-despertar.scene.json")
}
fn gui_scene() -> PathBuf {
    lumi_path("gui/project/scenes/el-despertar.scene.json")
}

/// Flat editor scene JSON -> `SceneAssetDocument` (same conversion
/// `play_scene_bsn.rs` uses for Forest Level 1).
fn flat_document(path: &PathBuf, logical_path: &str) -> SceneAssetDocument {
    let raw = std::fs::read_to_string(path).expect("committed scene readable");
    let doc: Value = serde_json::from_str(&raw).expect("committed scene parses");
    let entities = doc["entities"]
        .as_array()
        .expect("scene entities array")
        .iter()
        .map(|e| {
            let components = e["components"]
                .as_array()
                .expect("entity components array")
                .iter()
                .map(|c| {
                    serde_json::from_value::<ComponentInstance>(c.clone())
                        .expect("component instance parses")
                })
                .collect();
            SceneAssetEntity {
                local_id: editor_model::ids::SceneAssetLocalId::new(
                    e["id"].as_str().expect("entity id").to_string(),
                ),
                local_path: e["id"].as_str().expect("entity id").to_string(),
                name: e["name"].as_str().expect("entity name").to_string(),
                components,
                extension_data: Default::default(),
            }
        })
        .collect();
    SceneAssetDocument {
        asset_id: doc["scene_id"].as_str().expect("scene id").to_string(),
        logical_path: logical_path.to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities,
        relationships: Vec::new(),
        exposed_properties: Vec::new(),
        metadata: Default::default(),
        layers: Vec::new(),
        extension_data: Default::default(),
    }
}

/// Per-entity BSN export (TASK-342/TASK-275 path): one `spawn_*`
/// function per entity concatenated under a header. Warnings are
/// returned to the caller instead of asserted away so a lossy
/// entity shows up in the test output, not as a silent skip.
fn emit_bsn_per_entity(doc: &SceneAssetDocument, tag: &str) -> (String, Vec<String>) {
    let mut bodies: Vec<String> = Vec::new();
    let mut needs_anchor = false;
    let mut all_warnings: Vec<String> = Vec::new();
    for entity in &doc.entities {
        let mut one = doc.clone();
        one.entities = vec![entity.clone()];
        let scene_name = format!("task559_{tag}_{}", entity.local_id.0);
        let result = editor_bevy::bsn_codegen::emit_bsn_source_from_document(&one, &scene_name);
        for w in &result.warnings {
            all_warnings.push(format!("{}: {w:?}", entity.local_id.0));
        }
        let start = result
            .source
            .find("pub fn spawn_")
            .expect("emitter produces a spawn function");
        let body = result.source[start..].trim_end().to_string();
        if body.contains("Anchor(") {
            needs_anchor = true;
        }
        bodies.push(body);
    }
    let mut out = String::from(
        "// Generated by task559_lumi_cross test via \
         emit_bsn_source_from_document (TASK-559).\n\
         use bevy::prelude::*;\n",
    );
    if needs_anchor {
        out.push_str("use bevy::sprite::Anchor;\n");
    }
    out.push('\n');
    out.push_str(&bodies.join("\n\n"));
    out.push('\n');
    (out, all_warnings)
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-task559-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run_play_scene(args: &[String]) -> (i32, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_play-scene"))
        .args(args)
        .output()
        .expect("play-scene binary launches");
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    (
        output.status.code().expect("exit code"),
        format!("{stdout}{stderr}"),
    )
}

fn repeat(tok: &str, n: usize) -> String {
    std::iter::repeat_n(tok, n).collect::<Vec<_>>().join(",")
}

/// Tolerancia numérica al comparar `player=(x,y)`: la posición se
/// acumula en `f32` tick a tick (p. ej. `300.00003` en lugar de `300`),
/// así que la comparación literal del texto es frágil (TASK-752).
const PLAYER_POS_TOLERANCE: f32 = 1e-2;

/// Línea `RESULT outcome=... score=X/Y ticks=N player=(x,y)` parseada.
struct PlayResult<'a> {
    outcome: &'a str,
    score: &'a str,
    ticks: &'a str,
    player: (f32, f32),
}

fn parse_result_line(line: &str) -> Option<PlayResult<'_>> {
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "RESULT" {
        return None;
    }
    let mut outcome = None;
    let mut score = None;
    let mut ticks = None;
    let mut player = None;
    for token in tokens {
        let (key, value) = token.split_once('=')?;
        match key {
            "outcome" => outcome = Some(value),
            "score" => score = Some(value),
            "ticks" => ticks = Some(value),
            "player" => {
                let inner = value.strip_prefix('(')?.strip_suffix(')')?;
                let (x, y) = inner.split_once(',')?;
                player = Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?));
            }
            // El CLI añade campos informativos extra (p. ej. `scene=...`).
            _ => {}
        }
    }
    Some(PlayResult {
        outcome: outcome?,
        score: score?,
        ticks: ticks?,
        player: player?,
    })
}

fn check_play(
    label: &str,
    mode_args: &[String],
    inputs: &str,
    expect_exit: i32,
    expect_result: &str,
    trace: bool,
) -> String {
    let mut args: Vec<String> = mode_args.to_vec();
    args.push("--inputs".into());
    args.push(inputs.into());
    if trace {
        args.push("--trace".into());
    }
    let (code, out) = run_play_scene(&args);
    assert_eq!(
        code, expect_exit,
        "{label}: exit {expect_exit} expected, got {code}; output:\n{out}"
    );
    let expected = parse_result_line(expect_result).unwrap_or_else(|| {
        panic!("{label}: expected RESULT unparseable: `{expect_result}`; output:\n{out}")
    });
    let actual_line = out
        .lines()
        .find(|line| line.starts_with("RESULT "))
        .unwrap_or_else(|| {
            panic!("{label}: no RESULT line in output; expected `{expect_result}`; output:\n{out}")
        });
    let actual = parse_result_line(actual_line).unwrap_or_else(|| {
        panic!(
            "{label}: RESULT line unparseable: `{actual_line}`; expected `{expect_result}`; output:\n{out}"
        )
    });
    let (expect_x, expect_y) = expected.player;
    let (actual_x, actual_y) = actual.player;
    let position_matches = (expect_x - actual_x).abs() <= PLAYER_POS_TOLERANCE
        && (expect_y - actual_y).abs() <= PLAYER_POS_TOLERANCE;
    assert!(
        actual.outcome == expected.outcome
            && actual.score == expected.score
            && actual.ticks == expected.ticks
            && position_matches,
        "{label}: expected `{expect_result}`, got `{actual_line}`; output:\n{out}"
    );
    out
}

fn sdk_scripts() -> Vec<String> {
    vec![
        format!("{},{},{}", repeat("R", 12), "RJ", repeat("R", 18)),
        repeat("R", 45),
        format!("{},{},{}", repeat("R", 25), "RJ", repeat("R", 8)),
        format!("{},RESTART,{}", repeat("R", 45), {
            format!("{},{},{}", repeat("R", 12), "RJ", repeat("R", 18))
        }),
    ]
}

#[test]
fn sdk_scene_plays_win_lose_incomplete_restart() {
    let scene = sdk_scene().to_string_lossy().to_string();
    let scripts = sdk_scripts();
    check_play(
        "sdk-scene win",
        &["--scene".into(), scene.clone()],
        &scripts[0],
        0,
        "RESULT outcome=win score=3/3 ticks=31 player=(300,40)",
        false,
    );
    check_play(
        "sdk-scene lose",
        &["--scene".into(), scene.clone()],
        &scripts[1],
        1,
        "RESULT outcome=lose_enemy score=1/3 ticks=30 player=(280,0)",
        false,
    );
    check_play(
        "sdk-scene incomplete",
        &["--scene".into(), scene.clone()],
        &scripts[2],
        2,
        "RESULT outcome=playing score=1/3 ticks=34 player=(360,40)",
        false,
    );
    let out = check_play(
        "sdk-scene restart",
        &["--scene".into(), scene.clone()],
        &scripts[3],
        0,
        "RESULT outcome=win score=3/3 ticks=31 player=(300,40)",
        true,
    );
    assert!(
        out.contains("restart score=0 outcome=playing"),
        "restart trace line; output:\n{out}"
    );
}

/// GUI-scene scripts derived from the captured document by trace
/// (step 22/tick: speed 220 x dt 0.1; jump +40 per fresh RJ edge;
/// pickup half-extent 16, match overlap half 32).
/// Collect order: s1 (-200,-58) tick5, s2 (-40,22) tick12,
/// s3 (130,92) tick19 -> score 3/3 at (118,102); the Goal
/// (315,-122) is then unreachable (no descent headless).
const GUI_COLLECT3_TO_GOAL_X: &str =
    "R,R,RJ,R,RJ,R,RJ,R,RJ,R,R,R,RJ,R,RJ,R,R,R,R,R,R,R,R,R,R,R,R,R";
const GUI_INCOMPLETE_2OF3: &str = "R,R,RJ,R,RJ,R,RJ,R,RJ,R,R,R";

fn gui_scripts() -> Vec<String> {
    vec![
        GUI_COLLECT3_TO_GOAL_X.to_string(),
        repeat("R", 35),
        GUI_INCOMPLETE_2OF3.to_string(),
        format!("{},RESTART,{}", repeat("R", 35), GUI_INCOMPLETE_2OF3),
    ]
}

#[test]
fn gui_scene_headless_collects_3of3_without_winning_and_loses() {
    let scene = gui_scene().to_string_lossy().to_string();
    let scripts = gui_scripts();
    // 3/3 collected (tick 19) and standing at the Goal's x (316)
    // at y=102: still `playing` — the Goal is 224 below and the
    // headless runtime cannot descend (TASK-555). This is the
    // pinned cross-route divergence, not a script error.
    check_play(
        "gui-scene collect3-no-win",
        &["--scene".into(), scene.clone()],
        &scripts[0],
        2,
        "RESULT outcome=playing score=3/3 ticks=28 player=(316,102)",
        false,
    );
    check_play(
        "gui-scene lose",
        &["--scene".into(), scene.clone()],
        &scripts[1],
        1,
        "RESULT outcome=lose_enemy score=0/3 ticks=25 player=(250,-138)",
        false,
    );
    check_play(
        "gui-scene incomplete",
        &["--scene".into(), scene.clone()],
        &scripts[2],
        2,
        "RESULT outcome=playing score=2/3 ticks=12 player=(-36,22)",
        false,
    );
    let out = check_play(
        "gui-scene restart",
        &["--scene".into(), scene.clone()],
        &scripts[3],
        2,
        "RESULT outcome=playing score=2/3 ticks=12 player=(-36,22)",
        true,
    );
    assert!(
        out.contains("restart score=0 outcome=playing"),
        "restart trace line; output:\n{out}"
    );
}

#[test]
fn sdk_bsn_export_plays_identically_to_scene() {
    let temp = TempDir::new("sdk-bsn");
    let doc = flat_document(&sdk_scene(), "scenes/el-despertar.scene.json");
    let (bsn, warnings) = emit_bsn_per_entity(&doc, "sdk");
    eprintln!("sdk bsn warnings: {warnings:?}");
    assert_eq!(
        bsn.matches("pub fn spawn_").count(),
        10,
        "one spawn fn per entity"
    );
    let bsn_path = temp.0.join("el-despertar-sdk.bsn");
    std::fs::write(&bsn_path, &bsn).expect("write generated BSN");
    let bsn_arg = bsn_path.to_string_lossy().to_string();
    let scripts = sdk_scripts();
    check_play(
        "sdk-bsn win",
        &["--bsn".into(), bsn_arg.clone()],
        &scripts[0],
        0,
        "RESULT outcome=win score=3/3 ticks=31 player=(300,40)",
        false,
    );
    check_play(
        "sdk-bsn lose",
        &["--bsn".into(), bsn_arg.clone()],
        &scripts[1],
        1,
        "RESULT outcome=lose_enemy score=1/3 ticks=30 player=(280,0)",
        false,
    );
    check_play(
        "sdk-bsn incomplete",
        &["--bsn".into(), bsn_arg.clone()],
        &scripts[2],
        2,
        "RESULT outcome=playing score=1/3 ticks=34 player=(360,40)",
        false,
    );
    let out = check_play(
        "sdk-bsn restart",
        &["--bsn".into(), bsn_arg.clone()],
        &scripts[3],
        0,
        "RESULT outcome=win score=3/3 ticks=31 player=(300,40)",
        true,
    );
    assert!(
        out.contains("restart score=0 outcome=playing"),
        "restart trace line; output:\n{out}"
    );
}

/// GAP-PIN (TASK-559 observed conversion loss): the per-entity
/// BSN codegen emits no `Name(...)` for the GUI document, because
/// GUI snapshot entities carry their name only in `entity.name`
/// (no `editor.Name` component, unlike the SDK document). The
/// name-derived markers (Pickup/Goal) therefore vanish in the BSN
/// world: score stays 0/0 even though positions, movement and the
/// EnemyPatrol component survive. Lose still fires (it keys on
/// the EnemyPatrol component) but at tick 22 instead of the
/// scene's tick 25 (patrol-direction marker also name-derived).
/// If the emitter learns `entity.name`, these pins fail and the
/// LUMI-05 report must be updated.
#[test]
fn gui_bsn_export_loses_name_markers_but_keeps_motion() {
    let temp = TempDir::new("gui-bsn");
    let doc = flat_document(&gui_scene(), "scenes/el-despertar.scene.json");
    let (bsn, warnings) = emit_bsn_per_entity(&doc, "gui");
    eprintln!("gui bsn warnings: {warnings:?}");
    assert_eq!(
        bsn.matches("pub fn spawn_").count(),
        10,
        "one spawn fn per entity"
    );
    assert!(
        !bsn.contains("Name(\"Pickup\")"),
        "GAP-PIN: codegen BSN currently emits no Pickup names for the GUI document"
    );
    let bsn_path = temp.0.join("el-despertar-gui.bsn");
    std::fs::write(&bsn_path, &bsn).expect("write generated BSN");
    let bsn_arg = bsn_path.to_string_lossy().to_string();
    let scripts = gui_scripts();
    check_play(
        "gui-bsn collect3-markerless",
        &["--bsn".into(), bsn_arg.clone()],
        &scripts[0],
        2,
        "RESULT outcome=playing score=0/0 ticks=28 player=(316,102)",
        false,
    );
    check_play(
        "gui-bsn lose",
        &["--bsn".into(), bsn_arg.clone()],
        &scripts[1],
        1,
        "RESULT outcome=lose_enemy score=0/0 ticks=22 player=(184,-138)",
        false,
    );
    check_play(
        "gui-bsn incomplete",
        &["--bsn".into(), bsn_arg.clone()],
        &scripts[2],
        2,
        "RESULT outcome=playing score=0/0 ticks=12 player=(-36,22)",
        false,
    );
    let out = check_play(
        "gui-bsn restart",
        &["--bsn".into(), bsn_arg.clone()],
        &scripts[3],
        2,
        "RESULT outcome=playing score=0/0 ticks=12 player=(-36,22)",
        true,
    );
    assert!(
        out.contains("restart score=0 outcome=playing"),
        "restart trace line; output:\n{out}"
    );
}

/// AC2 sensitivity: moving one seed must change the expected trace.
/// The SDK win script over a copy with semilla_3 lifted out of
/// reach no longer wins (2/3, exit 2); the GUI collect-3 script
/// over a copy with the third Pickup lifted likewise stalls at 2/3.
#[test]
fn moving_one_seed_changes_the_expected_trace() {
    let temp = TempDir::new("seed-moved");

    let mut sdk_doc: Value =
        serde_json::from_str(&std::fs::read_to_string(sdk_scene()).expect("sdk scene readable"))
            .expect("sdk scene parses");
    for e in sdk_doc["entities"].as_array_mut().expect("entities") {
        if e["id"] == "semilla_3" {
            for c in e["components"].as_array_mut().expect("components") {
                if c["type_id"] == "editor.Transform2D" {
                    c["values"]["translation"]["y"] = Value::from(400);
                }
            }
        }
    }
    let sdk_moved = temp.0.join("sdk-seed3-moved.scene.json");
    std::fs::write(
        &sdk_moved,
        serde_json::to_string_pretty(&sdk_doc).expect("serialize moved sdk scene"),
    )
    .expect("write moved sdk scene");
    let scripts = sdk_scripts();
    check_play(
        "sdk seed3-moved win-script",
        &["--scene".into(), sdk_moved.to_string_lossy().to_string()],
        &scripts[0],
        2,
        "RESULT outcome=playing score=2/3 ticks=31 player=(300,40)",
        false,
    );

    let mut gui_doc: Value =
        serde_json::from_str(&std::fs::read_to_string(gui_scene()).expect("gui scene readable"))
            .expect("gui scene parses");
    let mut moved = false;
    for e in gui_doc["entities"].as_array_mut().expect("entities") {
        // The third Pickup in the GUI layout is the one authored
        // at (130, 92) (seed_rect s3 in the 557 spec).
        if e["name"] == "Pickup" {
            for c in e["components"].as_array_mut().expect("components") {
                if c["type_id"] == "editor.Transform2D"
                    && c["values"]["translation"]["x"] == Value::from(130)
                    && c["values"]["translation"]["y"] == Value::from(92)
                {
                    c["values"]["translation"]["y"] = Value::from(500);
                    moved = true;
                }
            }
        }
    }
    assert!(moved, "GUI seed at (130,92) located for the move probe");
    let gui_moved = temp.0.join("gui-seed3-moved.scene.json");
    std::fs::write(
        &gui_moved,
        serde_json::to_string_pretty(&gui_doc).expect("serialize moved gui scene"),
    )
    .expect("write moved gui scene");
    let gscripts = gui_scripts();
    check_play(
        "gui seed3-moved collect-script",
        &["--scene".into(), gui_moved.to_string_lossy().to_string()],
        &gscripts[0],
        2,
        "RESULT outcome=playing score=2/3 ticks=28 player=(316,102)",
        false,
    );
}

/// The editor asset-export dialect (`export_to_bsn_text`, behind
/// the ProjectAssetBrowser BSN button) is a different surface from
/// the playable codegen dialect. Observed TASK-559 behavior: it
/// exports both documents without error, and `play-scene --bsn`
/// PARSES it — but the resulting world has no name markers
/// (score stays 0/0): the player still moves one tick
/// (SDK (-320,0)->(-300,0)), yet no pickup can ever be collected
/// and no win/lose-by-marker can fire. Exporting through this
/// dialect therefore loses the match rules even where the
/// codegen dialect (SDK document) preserves them. If a future
/// change carries markers through this dialect, these pins fail
/// and the report must be updated.
#[test]
fn asset_bsn_dialect_exports_but_loses_gameplay() {
    let temp = TempDir::new("asset-bsn");
    // The SDK document's asset BSN carries `Name("Player")`
    // (editor.Name present); the GUI document's carries only the
    // entity-id anchor (no editor.Name component to emit).
    for (tag, scene, logical, needle, spawn) in [
        (
            "sdk",
            sdk_scene(),
            "scenes/el-despertar.scene.json",
            "Player",
            "player=(-300,0)",
        ),
        (
            "gui",
            gui_scene(),
            "scenes/el-despertar.scene.json",
            "ent_1798367432144_30r3",
            "player=(-278,-138)",
        ),
    ] {
        let doc = flat_document(&scene, logical);
        let text = editor_bevy::export_to_bsn_text(&doc)
            .unwrap_or_else(|e| panic!("{tag} asset-dialect export must succeed: {e}"));
        assert!(
            text.contains(needle),
            "{tag} asset BSN names entity `{needle}`; export head:\n{}",
            &text[..text.len().min(800)]
        );
        let path = temp.0.join(format!("{tag}-asset.bsn"));
        std::fs::write(&path, &text).expect("write asset-dialect BSN");
        let (code, out) = run_play_scene(&[
            "--bsn".to_string(),
            path.to_string_lossy().to_string(),
            "--inputs".to_string(),
            "R".to_string(),
        ]);
        assert_eq!(
            code, 2,
            "{tag} asset-dialect BSN parses but cannot finish a match; output:\n{out}"
        );
        assert!(
            out.contains(&format!("RESULT outcome=playing score=0/0 ticks=1 {spawn}")),
            "{tag} asset-dialect world must stay at spawn with no gameplay; output:\n{out}"
        );
    }
}

/// Regenerate the versioned BSN exports under
/// `examples/lumi/export/` (Forest `regenerate_level1_bsn` pattern).
/// Run explicitly:
///   bld rust cargo test -p editor-bevy --test task559_lumi_cross \
///     -- --ignored regenerate_task559_bsn
#[test]
#[ignore = "regenerates committed BSN exports; run explicitly"]
fn regenerate_task559_bsn() {
    let out_dir = lumi_path("export");
    std::fs::create_dir_all(&out_dir).expect("create export dir");
    for (tag, scene, logical, file) in [
        (
            "sdk",
            sdk_scene(),
            "scenes/el-despertar.scene.json",
            "el-despertar-sdk.bsn",
        ),
        (
            "gui",
            gui_scene(),
            "scenes/el-despertar.scene.json",
            "el-despertar-gui.bsn",
        ),
    ] {
        let doc = flat_document(&scene, logical);
        let (bsn, warnings) = emit_bsn_per_entity(&doc, tag);
        eprintln!("{tag} bsn warnings: {warnings:?}");
        std::fs::write(out_dir.join(file), bsn).expect("write versioned BSN");
    }
}
