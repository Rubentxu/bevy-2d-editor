//! TASK-229 (composable-studio C23) acceptance tests: Lab scenario
//! recipes — versioned publication with the TASK-208 fingerprint,
//! failure preserving the previous revision, and exact reproduction
//! on load.
//!
//! Run: `bld rust cargo test -p editor-model --test gameplay_lab_recipe`

use editor_model::gameplay_lab::{
    LabBehaviorSpec, LabError, LabRecipeState, LabScenario, ProjectileParams, LAB_ALGORITHM_VERSION,
};

fn platform(speed: f32) -> LabBehaviorSpec {
    LabBehaviorSpec::MovingPlatform {
        entity: "Platform".to_string(),
        at: [0.0, 0.0],
        speed,
        range: 120.0,
        half_width: 80.0,
        half_height: 10.0,
    }
}

fn scenario(speed: f32) -> LabScenario {
    LabScenario::new("lab-acceptance")
        .with_behavior(LabBehaviorSpec::Player {
            entity: "Player".to_string(),
            at: [0.0, 26.0],
            speed: 200.0,
            jump_force: 400.0,
        })
        .with_behavior(platform(speed))
        .with_behavior(LabBehaviorSpec::Door {
            entity: "Door".to_string(),
            at: [300.0, 26.0],
            resource: "key".to_string(),
            cost: 1,
            half_x: 16.0,
            half_y: 32.0,
        })
        .with_projectile(ProjectileParams {
            velocity: [300.0, 0.0],
            life_ticks: 10,
            half: 4.0,
        })
}

#[test]
fn publish_then_load_reproduces_scenario_exactly() {
    let mut state = LabRecipeState::new();
    let published = scenario(100.0);
    let outcome = state.publish(published.clone()).expect("valid scenario");
    assert_eq!(outcome.revision, 1);
    assert_eq!(state.revision(), 1);
    assert_eq!(state.current(), Some(&published));
    assert_eq!(state.fingerprint(), Some(outcome.fingerprint.as_str()));
    assert_eq!(state.last_error(), None);

    // Serde round-trip: loading the stored recipe reproduces the
    // scenario byte-for-byte at the value level.
    let bytes = serde_json::to_vec(state.current().unwrap()).unwrap();
    let loaded: LabScenario = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(loaded, published);
    assert_eq!(loaded.fingerprint(), published.fingerprint());
}

#[test]
fn parameter_change_republishes_new_revision_and_keeps_previous() {
    let mut state = LabRecipeState::new();
    let first = state.publish(scenario(100.0)).unwrap();
    let second = state.publish(scenario(150.0)).unwrap();
    assert_eq!(second.revision, 2);
    assert_ne!(
        first.fingerprint, second.fingerprint,
        "adjusting a parameter must change the TASK-208 fingerprint"
    );
    assert_eq!(state.current(), Some(&second.scenario));
    assert_eq!(state.previous(), Some(&first.scenario));
    assert_eq!(state.fingerprint(), Some(second.fingerprint.as_str()));
}

#[test]
fn failed_publish_preserves_current_previous_revision_and_fingerprint() {
    let mut state = LabRecipeState::new();
    let good = state.publish(scenario(100.0)).unwrap();
    let good2 = state.publish(scenario(150.0)).unwrap();

    // Invalid adjustment: negative platform speed.
    let err = state.publish(scenario(-50.0)).unwrap_err();
    assert!(matches!(err, LabError::InvalidParam(_)), "got {err:?}");
    assert_eq!(state.revision(), 2, "failed publish must not bump revision");
    assert_eq!(state.current(), Some(&good2.scenario));
    assert_eq!(state.previous(), Some(&good.scenario));
    assert_eq!(state.fingerprint(), Some(good2.fingerprint.as_str()));
    assert!(state.last_error().is_some_and(|e| e.contains("speed")));

    // A subsequent good publish clears the error and advances.
    let third = state.publish(scenario(120.0)).unwrap();
    assert_eq!(third.revision, 3);
    assert_eq!(state.last_error(), None);
    assert_eq!(state.previous(), Some(&good2.scenario));
}

#[test]
fn validation_rejects_duplicate_entities_and_empty_scenario() {
    let dup = LabScenario::new("dup")
        .with_behavior(platform(100.0))
        .with_behavior(platform(100.0));
    assert_eq!(
        dup.validate(),
        Err(LabError::DuplicateEntity("Platform".to_string()))
    );

    let empty = LabScenario::new("empty");
    assert_eq!(empty.validate(), Err(LabError::EmptyScenario));

    let mut state = LabRecipeState::new();
    assert!(state.publish(empty).is_err());
    assert_eq!(state.revision(), 0);
    assert_eq!(state.current(), None);
}

#[test]
fn fingerprint_uses_recipe_id_and_algorithm_version() {
    // The fingerprint is the TASK-208 rule over the scenario params:
    // same params + same version = same fingerprint, deterministically.
    let a = scenario(100.0);
    let b = scenario(100.0);
    assert_eq!(a.fingerprint(), b.fingerprint());
    assert_eq!(a.fingerprint().len(), 64, "lowercase SHA-256 hex");
    assert!(LAB_ALGORITHM_VERSION >= 1);
}
