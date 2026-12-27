//! TASK-566 (LUMI-12): minimal reduction of the procedural
//! regression carried by the platformer fragment generator.
//!
//! Chosen regression (card note, TASK-558 H3): from an empty
//! project the shipped native generator is unreachable through
//! the public discovery surface. `GeneratorRegistry::with_builtins`
//! registers the native implementor (`platformer_fragment`), but
//! no installed record exists until a package directory inside
//! the project is installed — so the exact calls the CLI/SDK
//! `generator-list` / `generator-describe` handlers make return
//! an empty list and a typed `NotFound`, and `execute_candidate`
//! has no installed record to resolve. There is also no
//! `generator-execute` CLI/SDK/MCP operation (execution is a
//! library seam by the TASK-215 inventory decision). The first
//! test pins that public sequence at the library surface the
//! handlers delegate to; it characterizes a named hole, it does
//! not assert the behavior is desired.
//!
//! The remaining tests cover the installed route (the shipped
//! kits): the encaje recipe pinned exactly (generator
//! `gen.platformer.fragment` 1.0.0, algorithm 1, seed 17,
//! `platform_count` 3, `pickup_count` 3, `level_width` 800,
//! `enemy_speed` 60) reproduced twice with the same hash and
//! once with seed 18 (different hash), geometry verified before
//! reachability, a one-parameter-at-a-time sweep from that
//! recipe, and the reduced negative case: at the schema minimum
//! `level_width` 240 the enemy patrol range necessarily leaves
//! the ground span — schema-valid input, out-of-level geometry.
//! Document boxes use kit anchor semantics (`BottomCenter`
//! ground: translation is the bottom-center point; `Center`
//! platforms/enemy/pickups: translation is the center), and the
//! vertical-reachability yardstick is the Play preview jump
//! rise (650 px/s impulse under 1400 px/s² gravity ≈ 151 px).

use std::path::{Path, PathBuf};

use editor_application::InMemoryProjectStore;
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::{
    GeneratorError, GeneratorRegistry, PermissionGrants, describe_generator, execute_candidate,
    install_generator_from_dir, list_generators,
};
use editor_application::extension::kit::install_kit;
use serde_json::{Value, json};

fn repo_kit_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/platformer")
}

fn repo_generator_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("kits/generators/platformer-native")
}

/// Fresh in-memory project with the platformer kit and the
/// native platformer generator installed from the shipped kits
/// (mirrors `setup_native_platformer` in `generators.rs`).
fn setup_installed() -> (InMemoryProjectStore, ExtensionRegistry, GeneratorRegistry) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        &store,
        &mut extensions,
        &std::fs::read(repo_kit_dir().join("kit.json")).unwrap(),
    )
    .unwrap();
    let mut registry = GeneratorRegistry::with_builtins();
    let summary = install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_generator_dir(),
        PermissionGrants::default(),
    )
    .unwrap();
    assert_eq!(summary.id, "gen.platformer.fragment");
    (store, extensions, registry)
}

/// The encaje recipe (gen 1.0.0 / algorithm 1), seed applied by
/// the caller so seed sensitivity is varied independently.
fn encaje_params() -> Value {
    json!({
        "platform_count": 3,
        "pickup_count": 3,
        "level_width": 800,
        "enemy_speed": 60,
    })
}

/// Document box of one fragment entity under kit anchor
/// semantics: `(id, left, right, bottom, top)`.
fn entity_box(entity: &Value) -> (String, i64, i64, i64, i64) {
    let id = entity["id"].as_str().unwrap().to_string();
    let mut translation = None;
    let mut scale = None;
    let mut anchor = "Center";
    for component in entity["components"].as_array().unwrap() {
        match component["type_id"].as_str().unwrap() {
            "editor.Transform2D" => {
                let values = &component["values"];
                translation = Some((
                    values["translation"]["x"].as_i64().unwrap(),
                    values["translation"]["y"].as_i64().unwrap(),
                ));
                scale = Some((
                    values["scale"]["x"].as_i64().unwrap(),
                    values["scale"]["y"].as_i64().unwrap(),
                ));
            }
            "editor.Sprite2D" => {
                anchor = component["values"]["anchor"].as_str().unwrap();
            }
            _ => {}
        }
    }
    let (tx, ty) = translation.expect("entity carries Transform2D");
    let (sx, sy) = scale.expect("entity carries Transform2D scale");
    let (left, right) = (tx - sx / 2, tx + sx / 2);
    let (bottom, top) = if anchor == "BottomCenter" {
        (ty, ty + sy)
    } else {
        (ty - sy / 2, ty + sy / 2)
    };
    (id, left, right, bottom, top)
}

fn boxes_by_id(fragment: &Value) -> Vec<(String, i64, i64, i64, i64)> {
    fragment["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(entity_box)
        .collect()
}

/// Enemy patrol span from the fragment: entity center x ± the
/// `patrol_range` the generator emitted (150).
fn enemy_patrol_span(fragment: &Value) -> (i64, i64, i64) {
    let enemy = fragment["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "enemy")
        .expect("fragment carries the enemy");
    let (_, left, right, _, _) = entity_box(enemy);
    let center_x = (left + right) / 2;
    let patrol_range = enemy["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type_id"] == "game.EnemyPatrol")
        .expect("enemy carries EnemyPatrol")["values"]["patrol_range"]
        .as_i64()
        .unwrap();
    (center_x, center_x - patrol_range, center_x + patrol_range)
}

/// H3 minimal public sequence, library mirror of the CLI/SDK
/// handlers (`scene_cli` constructs `GeneratorRegistry::
/// with_builtins()` per command, then calls these functions):
/// implementor present, discovery empty, describe/execute
/// `NotFound` — from an empty project, with nothing installed.
#[test]
fn task566_h3_empty_project_generator_unreachable() {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::with_builtins();

    // The native implementor shipped in the binary is registered…
    assert!(registry.has_native("platformer_fragment"));

    // …but discovery reads installed records only: empty.
    let listed = list_generators(&store, &mut registry, &mut extensions).unwrap();
    assert!(
        listed.is_empty(),
        "empty project lists no generators: {listed:?}"
    );

    // Describe and execute resolve installed records: typed NotFound.
    let err = describe_generator(
        &store,
        &mut registry,
        &mut extensions,
        "gen.platformer.fragment",
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::NotFound(ref id) if id == "gen.platformer.fragment"),
        "describe from empty: {err:?}"
    );
    let err = execute_candidate(
        &registry,
        "gen.platformer.fragment",
        Some(17),
        &encaje_params(),
    )
    .unwrap_err();
    assert!(
        matches!(err, GeneratorError::NotFound(ref id) if id == "gen.platformer.fragment"),
        "execute from empty: {err:?}"
    );
}

/// Installed route, encaje recipe: same seed twice yields the
/// same candidate hash and bytes; seed 18 differs.
#[test]
fn task566_encaje_recipe_reproducible_and_seed_sensitive() {
    let (_store, _extensions, registry) = setup_installed();

    let a = execute_candidate(
        &registry,
        "gen.platformer.fragment",
        Some(17),
        &encaje_params(),
    )
    .unwrap();
    let b = execute_candidate(
        &registry,
        "gen.platformer.fragment",
        Some(17),
        &encaje_params(),
    )
    .unwrap();
    assert_eq!(a.sha256_hex, b.sha256_hex, "seed 17 twice must coincide");
    assert_eq!(a.bytes, b.bytes);
    assert_eq!(a.version, "1.0.0");

    let other = execute_candidate(
        &registry,
        "gen.platformer.fragment",
        Some(18),
        &encaje_params(),
    )
    .unwrap();
    assert_ne!(
        a.sha256_hex, other.sha256_hex,
        "seed 18 must differ from seed 17"
    );

    eprintln!(
        "task566 encaje seed17 sha256={} bytes={} seed18 sha256={}",
        a.sha256_hex,
        a.bytes.len(),
        other.sha256_hex
    );
}

/// Geometry first (AC1): the encaje recipe stays inside its own
/// `level_width`, pickups sit over a surface, the enemy patrol
/// stays on the ground, and every upward step in x order fits
/// the preview jump rise. A violation here separates a
/// generator defect from an impossible-but-honest scene.
#[test]
fn task566_encaje_recipe_geometry_within_level() {
    let (_store, _extensions, registry) = setup_installed();
    let candidate = execute_candidate(
        &registry,
        "gen.platformer.fragment",
        Some(17),
        &encaje_params(),
    )
    .unwrap();
    let fragment: Value = serde_json::from_slice(&candidate.bytes).unwrap();
    assert_eq!(fragment["seed"], 17);
    assert_eq!(fragment["version"], "1.0.0");

    let boxes = boxes_by_id(&fragment);
    let ids: Vec<&str> = boxes.iter().map(|(id, ..)| id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "ground",
            "platform_0",
            "platform_1",
            "platform_2",
            "enemy",
            "pickup_0",
            "pickup_1",
            "pickup_2"
        ]
    );

    let ground = &boxes[0];
    let (g_left, g_right, g_top) = (ground.1, ground.2, ground.4);
    assert_eq!((g_left, g_right), (-400, 400), "800-wide ground span");

    // Floating platforms inside the ground span.
    let mut platforms: Vec<&(String, i64, i64, i64, i64)> = boxes[1..4].iter().collect();
    for platform in &platforms {
        assert!(
            platform.1 >= g_left && platform.2 <= g_right,
            "{} outside ground span: {:?}",
            platform.0,
            platform
        );
    }

    // Enemy patrol inside the ground span.
    let (enemy_x, patrol_left, patrol_right) = enemy_patrol_span(&fragment);
    assert!(
        patrol_left >= g_left && patrol_right <= g_right,
        "enemy patrol [{patrol_left},{patrol_right}] (x={enemy_x}) leaves ground [{g_left},{g_right}]"
    );

    // Each pickup center-x over some surface (ground included).
    let surfaces: Vec<&(String, i64, i64, i64, i64)> = std::iter::once(ground)
        .chain(platforms.iter().copied())
        .collect();
    for pickup in boxes.iter().filter(|b| b.0.starts_with("pickup_")) {
        let pickup_x = (pickup.1 + pickup.2) / 2;
        assert!(
            surfaces.iter().any(|s| pickup_x >= s.1 && pickup_x <= s.2),
            "{} at x={pickup_x} is over no surface",
            pickup.0
        );
    }

    // Upward steps in x order within the ≈151 px preview jump rise.
    platforms.sort_by_key(|p| (p.1 + p.2) / 2);
    let mut prev_top = g_top;
    for platform in &platforms {
        let rise = platform.3 - prev_top;
        assert!(
            rise <= 151,
            "{} bottom {} is {rise}px above previous top {prev_top} (jump rise ≈151)",
            platform.0,
            platform.3
        );
        prev_top = platform.4;
    }

    eprintln!(
        "task566 encaje geometry: ground=[{g_left},{g_right}] top={g_top} enemy_x={enemy_x} patrol=[{patrol_left},{patrol_right}] boxes={boxes:?}"
    );
}

/// Reduced negative case (AC2): schema minima everywhere except
/// the seed — `platform_count` 0, `pickup_count` 0,
/// `level_width` 240 (schema minimum), `enemy_speed` 0, seed 0.
/// The fragment is just ground + enemy, and the patrol range
/// (150 each side of an enemy placed at `level_width/4` ± 40)
/// necessarily crosses the ground edge at ±120: schema-valid
/// parameters produce out-of-level geometry for every seed.
/// Characterizes the observed defect; not a desired behavior.
#[test]
fn task566_minimal_negative_enemy_patrol_leaves_ground() {
    let (_store, _extensions, registry) = setup_installed();
    let params = json!({
        "platform_count": 0,
        "pickup_count": 0,
        "level_width": 240,
        "enemy_speed": 0,
    });
    let candidate = execute_candidate(&registry, "gen.platformer.fragment", Some(0), &params)
        .expect("schema minima must execute");
    let fragment: Value = serde_json::from_slice(&candidate.bytes).unwrap();
    let boxes = boxes_by_id(&fragment);
    assert_eq!(boxes.len(), 2, "ground + enemy only: {boxes:?}");

    let ground = &boxes[0];
    let (enemy_x, patrol_left, patrol_right) = enemy_patrol_span(&fragment);
    eprintln!(
        "task566 minimal negative: ground=[{},{}] enemy_x={enemy_x} patrol=[{patrol_left},{patrol_right}] sha256={}",
        ground.1, ground.2, candidate.sha256_hex
    );
    assert!(
        patrol_right > ground.2 || patrol_left < ground.1,
        "expected patrol to leave the 240-wide ground (enemy_x={enemy_x}, patrol=[{patrol_left},{patrol_right}], ground=[{g_left},{g_right}])",
        g_left = ground.1,
        g_right = ground.2
    );
}

/// AC1 sweep: from the encaje recipe, vary one parameter at a
/// time to its schema extremes (seed fixed at 17) and report
/// level-bound violations. Prints the row table as evidence;
/// asserts the baseline row is clean and the `level_width`
/// minimum row breaks the patrol bound (the reduced case
/// above isolates the same defect with every other parameter
/// at its minimum).
#[test]
fn task566_one_param_sweep_from_encaje_recipe() {
    let (_store, _extensions, registry) = setup_installed();

    fn violations(registry: &GeneratorRegistry, params: &Value) -> (bool, bool, usize) {
        let candidate =
            execute_candidate(registry, "gen.platformer.fragment", Some(17), params).unwrap();
        let fragment: Value = serde_json::from_slice(&candidate.bytes).unwrap();
        let boxes = boxes_by_id(&fragment);
        let ground = &boxes[0];
        let platforms_out = boxes[1..]
            .iter()
            .filter(|b| b.0.starts_with("platform_"))
            .filter(|b| b.1 < ground.1 || b.2 > ground.2)
            .count();
        let (_, patrol_left, patrol_right) = enemy_patrol_span(&fragment);
        let patrol_out = patrol_left < ground.1 || patrol_right > ground.2;
        (platforms_out > 0, patrol_out, boxes.len())
    }

    let rows: [(&str, Value); 9] = [
        ("baseline pc3 uc3 W800 es60", encaje_params()),
        (
            "platform_count=0",
            json!({"platform_count": 0, "pickup_count": 3, "level_width": 800, "enemy_speed": 60}),
        ),
        (
            "platform_count=8",
            json!({"platform_count": 8, "pickup_count": 3, "level_width": 800, "enemy_speed": 60}),
        ),
        (
            "pickup_count=0",
            json!({"platform_count": 3, "pickup_count": 0, "level_width": 800, "enemy_speed": 60}),
        ),
        (
            "pickup_count=8",
            json!({"platform_count": 3, "pickup_count": 8, "level_width": 800, "enemy_speed": 60}),
        ),
        (
            "level_width=240",
            json!({"platform_count": 3, "pickup_count": 3, "level_width": 240, "enemy_speed": 60}),
        ),
        (
            "level_width=2000",
            json!({"platform_count": 3, "pickup_count": 3, "level_width": 2000, "enemy_speed": 60}),
        ),
        (
            "enemy_speed=0",
            json!({"platform_count": 3, "pickup_count": 3, "level_width": 800, "enemy_speed": 0}),
        ),
        (
            "enemy_speed=500",
            json!({"platform_count": 3, "pickup_count": 3, "level_width": 800, "enemy_speed": 500}),
        ),
    ];

    let mut results = Vec::new();
    for (label, params) in &rows {
        let (platforms_out, patrol_out, entities) = violations(&registry, params);
        eprintln!(
            "task566 sweep seed=17 {label}: entities={entities} platforms_out={platforms_out} patrol_out={patrol_out}"
        );
        results.push((label, platforms_out, patrol_out));
    }

    let baseline = results[0];
    assert!(
        !baseline.1 && !baseline.2,
        "encaje baseline must stay inside the level: {baseline:?}"
    );
    let min_width = results
        .iter()
        .find(|r| r.0.starts_with("level_width=240"))
        .unwrap();
    assert!(
        min_width.2,
        "level_width=240 alone must break the patrol bound at seed 17: {min_width:?}"
    );
}
