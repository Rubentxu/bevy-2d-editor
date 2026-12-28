//! TASK-634 (AF-04): GUI and Rust API open the same bounded
//! temporal window over the first replay divergence.
//! `contrast_replay_text` and `verify_replay_text` return the
//! identical `temporal_window` (tick + status per tick), the
//! unified `contrast` names tick/entity/field for input,
//! collider-shaped and revision incompatibilities, and the
//! three verification layers (package / simulation /
//! interactive) stay separate — the interactive layer is
//! `not_run`: no live session is opened or transferred.
//! Events and result stay exact; coordinates carry the
//! documented `POSITION_TOLERANCE`; cross-platform binary
//! equality is never required.
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test task634_contrast`

use std::time::Duration;

use editor_application::playtest::{
    contrast_replay_text, default_window_radius, verify_replay_text,
};
use gameplay_runtime::{
    DEFAULT_TICK_DT_SECS, ReplayRecorder, ShotRequest, TickInput, build_reference_lab_app,
};
use serde_json::{Value, json};

fn record_lab_text() -> String {
    let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
    let mut app = build_reference_lab_app();
    let mut recorder =
        ReplayRecorder::new(gameplay_runtime::REFERENCE_LAB_FINGERPRINT, tick_dt);
    let script = [
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput {
            left: false,
            right: true,
            jump: true,
        },
        TickInput::RIGHT,
        TickInput::LEFT,
        TickInput::NONE,
    ];
    for (i, input) in script.iter().enumerate() {
        if i == 2 {
            recorder.queue_shot(
                &mut app,
                ShotRequest {
                    behavior: "gun".to_string(),
                    from: [0.0, 26.0],
                    velocity: [300.0, 0.0],
                    life_ticks: 20,
                    half: 4.0,
                },
            );
        }
        recorder.record_tick(&mut app, *input);
    }
    recorder
        .finish_with_app(&app)
        .expect("lab recording finishes")
        .to_json()
}

fn window_tick_status(envelope: &Value) -> Vec<(u64, String)> {
    envelope["temporal_window"]
        .as_array()
        .expect("temporal_window array")
        .iter()
        .map(|tick| {
            (
                tick["tick"].as_u64().expect("tick number"),
                tick["status"].as_str().expect("status string").to_string(),
            )
        })
        .collect()
}

#[test]
fn input_incompatibility_opens_same_window_in_gui_envelope_and_rust_api() {
    let radius = default_window_radius();
    let mut replay: Value = serde_json::from_str(&record_lab_text()).expect("recorded JSON");
    replay["ticks"][1]["input"] = json!({ "left": true, "right": false, "jump": false });
    let text = replay.to_string();

    let contrast_env = contrast_replay_text(&text, radius).expect("contrast envelope");
    assert_eq!(contrast_env["outcome"], json!("diverged"));
    let contrast = &contrast_env["contrast"];
    assert_eq!(contrast["layer"], json!("simulation"));
    assert_eq!(contrast["kind"], json!("entity_axis"));
    assert_eq!(contrast["tick"], json!(1));
    assert_eq!(contrast["entity_name"], json!("Player"));
    assert_eq!(contrast["field"], json!("translation.x"));
    assert_eq!(contrast["expected"], json!(40.0));
    assert_ne!(contrast["actual"], contrast["expected"]);

    // The same bounded window from the verify API: GUI and
    // Rust API open identical ticks with identical statuses,
    // and only the window — never the whole session.
    let verify_env = verify_replay_text(&text, radius).expect("verify envelope");
    assert_eq!(
        window_tick_status(&contrast_env),
        window_tick_status(&verify_env),
        "GUI envelope and Rust API envelope carry the same temporal window"
    );
    assert_eq!(
        window_tick_status(&contrast_env),
        vec![
            (0, "verified".to_string()),
            (1, "divergent".to_string()),
            (2, "not_reached".to_string()),
            (3, "not_reached".to_string()),
        ]
    );
    assert!(
        contrast_env["temporal_window"]
            .as_array()
            .unwrap()
            .len() as u64
            <= 2 * radius + 1,
        "window bounded by the radius, whole session not transferred"
    );
    assert!(
        contrast_env.as_object().unwrap().contains_key("session") == false,
        "no live session payload in a replay contrast"
    );

    // Separated layers + declared comparison contract.
    let layers = &contrast_env["verification_layers"];
    assert_eq!(layers["package"]["status"], json!("passed"));
    assert_eq!(layers["simulation"]["status"], json!("diverged"));
    assert_eq!(layers["simulation"]["first_divergent_tick"], json!(1));
    assert_eq!(layers["interactive"]["status"], json!("not_run"));
    let tolerance = &contrast_env["coordinate_tolerance"];
    let position_tolerance = tolerance["position_tolerance"]
        .as_f64()
        .expect("position_tolerance number");
    assert!(
        (position_tolerance - 1e-4).abs() < 1e-9,
        "documented POSITION_TOLERANCE 1e-4, got {position_tolerance}"
    );
    assert_eq!(tolerance["events"], json!("exact"));
    assert_eq!(tolerance["result"], json!("exact"));
    assert_eq!(tolerance["cross_platform_binary_equality"], json!(false));
}

#[test]
fn revision_incompatibility_opens_package_window_at_tick_zero() {
    let radius = default_window_radius();

    // Unknown declared revision.
    let mut replay: Value = serde_json::from_str(&record_lab_text()).expect("recorded JSON");
    replay["header"]["simulation_rules_version"] = json!("sim-rules-v9-999hz");
    let text = replay.to_string();
    // The typed verify contract is unchanged...
    let typed = verify_replay_text(&text, radius).expect_err("verify still refuses typed");
    assert_eq!(typed.code.to_string(), "unsupported_version");
    // ...while the contrast envelope explains it in-window.
    let env = contrast_replay_text(&text, radius).expect("contrast envelope");
    assert_eq!(env["outcome"], json!("incompatible"));
    let contrast = &env["contrast"];
    assert_eq!(contrast["layer"], json!("package"));
    assert_eq!(contrast["kind"], json!("simulation_rules"));
    assert_eq!(contrast["tick"], json!(0));
    assert_eq!(contrast["entity_name"], Value::Null);
    assert_eq!(contrast["field"], json!("header.simulation_rules_version"));
    assert_eq!(contrast["actual"], json!("sim-rules-v9-999hz"));
    assert_eq!(
        window_tick_status(&env),
        vec![
            (0, "not_reached".to_string()),
            (1, "not_reached".to_string()),
            (2, "not_reached".to_string()),
        ],
        "package window is bounded and no tick was reached"
    );
    let layers = &env["verification_layers"];
    assert_eq!(layers["package"]["status"], json!("failed"));
    assert_eq!(layers["package"]["field"], json!("header.simulation_rules_version"));
    assert_eq!(layers["simulation"]["status"], json!("not_run"));
    assert_eq!(layers["interactive"]["status"], json!("not_run"));

    // Declared revision contradicting the recorded tick.
    let mut replay: Value = serde_json::from_str(&record_lab_text()).expect("recorded JSON");
    replay["header"]["simulation_rules_version"] = json!("sim-rules-v2-60hz");
    let env = contrast_replay_text(&replay.to_string(), radius).expect("contrast envelope");
    assert_eq!(env["outcome"], json!("incompatible"));
    assert_eq!(env["contrast"]["field"], json!("header.tick_dt_nanos"));
    assert_eq!(env["contrast"]["tick"], json!(0));

    // Foreign world fingerprint: same package window shape.
    let mut replay: Value = serde_json::from_str(&record_lab_text()).expect("recorded JSON");
    replay["header"]["world_fingerprint"] = json!("someone-elses-world-v1");
    let env = contrast_replay_text(&replay.to_string(), radius).expect("contrast envelope");
    assert_eq!(env["outcome"], json!("incompatible"));
    assert_eq!(env["contrast"]["kind"], json!("world_fingerprint"));
    assert_eq!(env["contrast"]["field"], json!("header.world_fingerprint"));
    assert_eq!(env["contrast"]["actual"], json!("lab-scenario-world-v1"));
}

#[test]
fn intact_replay_contrast_is_verified_with_layers_separated() {
    let env = contrast_replay_text(&record_lab_text(), default_window_radius())
        .expect("intact contrast envelope");
    assert_eq!(env["outcome"], json!("verified"));
    assert_eq!(env["contrast"], Value::Null);
    let layers = &env["verification_layers"];
    assert_eq!(layers["package"]["status"], json!("passed"));
    assert_eq!(layers["package"]["simulation_rules_version"], json!("sim-rules-v1-10hz"));
    assert_eq!(layers["simulation"]["status"], json!("verified"));
    assert_eq!(layers["simulation"]["ticks_verified"], json!(18));
    assert_eq!(layers["interactive"]["status"], json!("not_run"));
    assert!(
        window_tick_status(&env)
            .iter()
            .all(|(_, status)| status == "verified"),
        "verified window statuses: {:?}",
        window_tick_status(&env)
    );
    // Exact result carried verbatim.
    assert_eq!(
        env["final_digest"],
        env["verdict"]["final_digest"],
        "final digest exact"
    );
}
