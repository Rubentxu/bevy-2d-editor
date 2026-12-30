//! TASK-807 — Rust-service lane of the cross-channel repeat edit.
//!
//! Applies the measured edit (one painted cell + one movement rule
//! bound to the `guardian` actor) by calling
//! [`editor_application::SceneService`] directly in-process: no
//! subprocess, no transport framing. The staging pre-state (level
//! asset with an empty tile layer, empty user graph) must already
//! exist in `--project-dir`; the harness
//! (`examples/lumi/compare-807.mjs`) stages it byte-identically on
//! every channel copy.
//!
//! Prints one `TASK807SVC[op]` JSON line per semantic operation
//! with wall milliseconds and the resulting document revision,
//! then a summary line. Exit 0 = every op applied; 1 = a service
//! call was refused (message on stderr and in the line).

use std::path::PathBuf;
use std::time::Instant;

use editor_application::SceneService;
use serde_json::json;

const ASSET: &str = "levels/nivel807";
const LAYER: &str = "ground";
const TILESET: &str = "tiles/main";
const CELL_X: i32 = 2;
const CELL_Y: i32 = 0;
const CELL_INDEX: u32 = 1;
const GRAPH: &str = "logic/movimiento807";
const SENSOR_ID: &str = "sensor_right";
const ACTUATOR_ID: &str = "act_right";
const SCENE: &str = "scenes/el-despertar.scene.json";
const ACTOR: &str = "guardian";

fn log(step: &str, data: serde_json::Value) {
    println!("TASK807SVC[{step}] {data}");
}

/// Run one timed service op and emit its line; on refusal emit the
/// error line and exit nonzero (the harness records the refusal
/// verbatim instead of guessing).
fn op<T>(
    name: &str,
    f: impl FnOnce() -> Result<T, editor_application::SemanticError>,
    describe: impl Fn(&T) -> serde_json::Value,
) -> T {
    let t0 = Instant::now();
    match f() {
        Ok(v) => {
            let mut line = json!({ "op": name, "ms": t0.elapsed().as_millis() });
            if let serde_json::Value::Object(map) = describe(&v) {
                line.as_object_mut().expect("object").extend(map);
            }
            log("op", line);
            v
        }
        Err(e) => {
            log(
                "error",
                json!({ "op": name, "ms": t0.elapsed().as_millis(), "error": e.to_string() }),
            );
            std::process::exit(1);
        }
    }
}

fn main() {
    let mut project_dir: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--project-dir" => project_dir = args.next().map(PathBuf::from),
            other => {
                eprintln!("unexpected argument {other}");
                std::process::exit(2);
            }
        }
    }
    let Some(project_dir) = project_dir else {
        eprintln!("--project-dir <dir> is required");
        std::process::exit(2);
    };
    let t_start = Instant::now();
    let service = match SceneService::open_project(&project_dir) {
        Ok(s) => s,
        Err(e) => {
            log(
                "error",
                json!({ "op": "open_project", "error": e.to_string() }),
            );
            std::process::exit(1);
        }
    };
    let mut ops = 0usize;

    // Read the staged revisions first: every mutation below carries
    // its expected_revision CAS, exactly as the channel harnesses do.
    let (asset_info, _) = op(
        "asset.open",
        || service.open_scene_asset(ASSET),
        |v| json!({ "revision": v.0.revision }),
    );
    ops += 1;
    let painted = op(
        "asset.paint_tile",
        || {
            service.paint_tile(
                ASSET,
                LAYER,
                CELL_X,
                CELL_Y,
                TILESET,
                CELL_INDEX,
                Some(&asset_info.revision),
            )
        },
        |v| json!({ "revision": v.revision }),
    );
    ops += 1;

    let (graph_info, _) = op(
        "logic.open",
        || service.open_logic_graph(GRAPH),
        |v| json!({ "revision": v.0.revision }),
    );
    ops += 1;
    let (graph_info, _, _) = op(
        "logic.add_node.sensor",
        || {
            service.add_logic_node(
                GRAPH,
                SENSOR_ID,
                "sensor.key_pressed",
                json!({ "key": "ArrowRight" }),
                None,
                Some(&graph_info.revision),
            )
        },
        |v| json!({ "revision": v.0.revision }),
    );
    ops += 1;
    let (graph_info, _, _) = op(
        "logic.add_node.actuator",
        || {
            service.add_logic_node(
                GRAPH,
                ACTUATOR_ID,
                "actuator.set_velocity",
                json!({ "direction": "right", "speed": 220 }),
                None,
                Some(&graph_info.revision),
            )
        },
        |v| json!({ "revision": v.0.revision }),
    );
    ops += 1;
    let (graph_info, _) = op(
        "logic.connect",
        || {
            service.connect_logic_ports(
                GRAPH,
                SENSOR_ID,
                "pressed",
                ACTUATOR_ID,
                "trigger",
                Some(&graph_info.revision),
            )
        },
        |v| json!({ "revision": v.0.revision }),
    );
    ops += 1;
    let _validated = op(
        "logic.validate",
        || service.validate_logic_graph(GRAPH),
        |v| json!({ "issues": v.len() }),
    );
    ops += 1;

    let scene_info = op(
        "scene.get",
        || service.get(SCENE),
        |v| json!({ "revision": v.revision }),
    );
    ops += 1;
    op(
        "logic.bind",
        || service.bind_logic_to_entity(SCENE, ACTOR, GRAPH, Some(&scene_info.revision)),
        |v| json!({ "revision": v.0.revision }),
    );
    ops += 1;

    log(
        "summary",
        json!({
            "lane": "rust-service",
            "ops": ops,
            "ms": t_start.elapsed().as_millis(),
            "asset_revision": painted.revision,
            "graph_revision": graph_info.revision,
        }),
    );
}
