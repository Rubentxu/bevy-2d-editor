//! Integration test (TASK-178): causal observability over the real
//! headless platformer run.
//!
//! Marked `#[ignore]` like the other harness tests. Run explicitly:
//!
//! ```text
//! bld rust cargo test -p examples-bevy-harness --test causal_observability -- --ignored
//! ```
//!
//! What this proves (AC1):
//!
//! - **Causal events from real systems**: pickup collection, player
//!   movement, the jump impulse + airborne transition and enemy
//!   patrol steps are recorded with tick, run correlation id, scene
//!   revision and entity — derived from the actual
//!   `movement`/`jump`/`enemy_patrol`/`collision` systems, nothing
//!   invented.
//! - **Selective bounded queries**: entity/kind/tick-range filters
//!   with offset+limit pagination; totals count all matches.
//! - **Metrics coherent with the run**: every `events_by_kind`
//!   counter equals the total obtained by querying the same log.
//! - **Failed-jump diagnosis by stage**: with `JumpPlugin` disabled
//!   (test-only option, production untouched) the jump input is
//!   recorded but no impulse/airborne follows, and the diagnosis
//!   names `impulse` as the first missing stage.
//! - **Receipts with artefact identity**: a Passed receipt verifies
//!   against the same scene revision + inputs, and is rejected as
//!   stale (explicit error, never PASS) for another scene revision
//!   or another input sequence.
//! - **Patrol reflection** is recorded when the enemy reaches its
//!   range boundary.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use editor_model::scene_asset::SceneAssetDocument;
use examples_bevy_harness::{
    ANALYTIC_TOLERANCE, EventKindFilter, EventQuery, EvidenceProvenance, HeadlessOptions,
    HeadlessRunner, RUNTIME_PROTOCOL_VERSION, RUNTIME_STACK_VERSION, ReceiptOutcome,
    ReceiptTolerances, TickInput, assert_grounded, current_artefact_id, scene_revision,
};

const GROUND_Y: f32 = 0.0;

fn load_sample_assets() -> BTreeMap<String, SceneAssetDocument> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("examples")
        .join("platformer-minimal");
    let mut assets_by_path: BTreeMap<String, SceneAssetDocument> = BTreeMap::new();
    for (logical_path, rel) in [
        (
            "characters/player",
            "scene-assets/characters/player.actor.json",
        ),
        (
            "characters/enemy",
            "scene-assets/characters/enemy.actor.json",
        ),
        (
            "environment/ground",
            "scene-assets/environment/ground.fragment.json",
        ),
        ("effects/pickup", "scene-assets/effects/pickup.actor.json"),
    ] {
        let abs = dir.join(rel);
        let raw =
            fs::read_to_string(&abs).unwrap_or_else(|e| panic!("read {}: {}", abs.display(), e));
        let doc: SceneAssetDocument =
            serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {}: {}", abs.display(), e));
        assets_by_path.insert(logical_path.to_string(), doc);
    }
    assets_by_path
}

/// t0 NONE (pickup despawns at origin), t1–t2 RIGHT, t3 RIGHT+JUMP,
/// t4 NONE. Same shape as the TASK-173/175 scenarios.
const SCENARIO: [TickInput; 5] = [
    TickInput::NONE,
    TickInput::RIGHT,
    TickInput::RIGHT,
    TickInput {
        left: false,
        right: true,
        jump: true,
    },
    TickInput::NONE,
];

fn count(runner: &HeadlessRunner, query: &EventQuery) -> usize {
    runner.query_events(query).total_matching
}

fn by_kind(kind: EventKindFilter) -> EventQuery {
    EventQuery {
        kind: Some(kind),
        limit: 1_000,
        ..Default::default()
    }
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test causal_observability -- --ignored"]
fn causal_events_record_real_system_effects() {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    runner.run(&SCENARIO);

    // Correlation + revision stamp every recorded event.
    assert_eq!(runner.tick_count(), 5);
    assert_eq!(runner.scene_revision().len(), 64, "SHA-256 hex revision");
    assert_eq!(runner.scene_revision(), scene_revision(&assets).as_str());
    for event in runner.events() {
        assert_eq!(event.run_id, runner.run_id());
        assert_eq!(event.scene_revision, runner.scene_revision());
    }

    // Inputs: one per tick, jump flag only at t3, attributed to Player.
    let inputs = runner.query_events(&by_kind(EventKindFilter::InputApplied));
    assert_eq!(inputs.total_matching, 5);
    let jump_tick = inputs.events.iter().find(|e| {
        matches!(
            e.kind,
            examples_bevy_harness::EventKind::InputApplied { jump: true, .. }
        )
    });
    assert_eq!(jump_tick.expect("jump input recorded").tick, 3);
    assert_eq!(jump_tick.unwrap().entity.as_deref(), Some("Player"));

    // Movement: RIGHT ticks t1..t3 only (delta +20 each = 200 * 0.1).
    let movement = runner.query_events(&EventQuery {
        entity: Some("Player".to_string()),
        kind: Some(EventKindFilter::Movement),
        limit: 1_000,
        ..Default::default()
    });
    assert_eq!(movement.total_matching, 3);
    for event in &movement.events {
        match &event.kind {
            examples_bevy_harness::EventKind::Movement { delta_x } => {
                assert!(
                    (*delta_x - 20.0).abs() < ANALYTIC_TOLERANCE,
                    "delta_x {delta_x}"
                )
            }
            other => panic!("unexpected kind {other:?}"),
        }
    }

    // Jump impulse + airborne transition at t3 (400 * 0.1 = 40).
    let impulse = runner.query_events(&EventQuery {
        entity: Some("Player".to_string()),
        kind: Some(EventKindFilter::JumpImpulse),
        ..Default::default()
    });
    assert_eq!(impulse.total_matching, 1);
    assert_eq!(impulse.events[0].tick, 3);
    match &impulse.events[0].kind {
        examples_bevy_harness::EventKind::JumpImpulse {
            delta_y,
            resulting_y,
        } => {
            assert!(
                (*delta_y - 40.0).abs() < ANALYTIC_TOLERANCE,
                "delta_y {delta_y}"
            );
            assert!(
                (*resulting_y - 40.0).abs() < ANALYTIC_TOLERANCE,
                "resulting_y {resulting_y}"
            );
        }
        other => panic!("unexpected kind {other:?}"),
    }
    assert_eq!(
        count(
            &runner,
            &EventQuery {
                entity: Some("Player".to_string()),
                kind: Some(EventKindFilter::Airborne),
                tick_from: Some(3),
                tick_to: Some(3),
                ..Default::default()
            }
        ),
        1
    );

    // Pickup collected on the idle t0; patrol steps every tick.
    let pickup = runner.query_events(&by_kind(EventKindFilter::PickupCollected));
    assert_eq!(pickup.total_matching, 1);
    assert_eq!(pickup.events[0].tick, 0);
    assert_eq!(pickup.events[0].entity.as_deref(), Some("Pickup"));
    assert_eq!(
        count(
            &runner,
            &EventQuery {
                entity: Some("Enemy".to_string()),
                kind: Some(EventKindFilter::PatrolStep),
                ..Default::default()
            }
        ),
        5
    );
    // Ground is never attributed any gameplay event.
    assert_eq!(
        count(
            &runner,
            &EventQuery {
                entity: Some("Ground".to_string()),
                ..Default::default()
            }
        ),
        0
    );

    // Bounded pagination: page of 2 over 3 movements, totals intact.
    let page = runner.query_events(&EventQuery {
        kind: Some(EventKindFilter::Movement),
        offset: 0,
        limit: 2,
        ..Default::default()
    });
    assert_eq!(page.events.len(), 2);
    assert_eq!(page.total_matching, 3);
    let page2 = runner.query_events(&EventQuery {
        kind: Some(EventKindFilter::Movement),
        offset: 2,
        limit: 2,
        ..Default::default()
    });
    assert_eq!(page2.events.len(), 1);
    assert_eq!(page2.events[0].tick, 3);
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test causal_observability -- --ignored"]
fn metrics_match_queried_events() {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    runner.run(&SCENARIO);

    let metrics = runner.metrics();
    assert_eq!(metrics.ticks_executed, 5);
    assert_eq!(metrics.inputs_applied, 5);
    assert_eq!(metrics.entities_despawned, 1);
    assert!(!metrics.truncated);
    assert_eq!(metrics.total_events, runner.events().len());
    let by_kind_sum: usize = metrics.events_by_kind.values().sum();
    assert_eq!(by_kind_sum, metrics.total_events);
    for kind in [
        EventKindFilter::InputApplied,
        EventKindFilter::Movement,
        EventKindFilter::JumpImpulse,
        EventKindFilter::PatrolStep,
        EventKindFilter::PatrolReflected,
        EventKindFilter::PickupCollected,
        EventKindFilter::Grounded,
        EventKindFilter::Airborne,
    ] {
        assert_eq!(
            metrics
                .events_by_kind
                .get(kind.name())
                .copied()
                .unwrap_or(0),
            count(&runner, &by_kind(kind)),
            "metric for {} must equal queried events",
            kind.name()
        );
    }
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test causal_observability -- --ignored"]
fn failed_jump_is_diagnosed_by_stage() {
    let assets = load_sample_assets();
    // JumpPlugin disabled (test-only option): the jump input is
    // applied and recorded, but no system turns it into an impulse.
    let mut runner = HeadlessRunner::with_options(
        &assets,
        HeadlessOptions {
            jump_enabled: false,
            run_id: Some("run-no-jump".to_string()),
            ..HeadlessOptions::default()
        },
    );
    runner.run(&[TickInput::NONE, TickInput::JUMP]);

    // The failure is real in state too: the player never left ground.
    let settled = runner.snapshot();
    assert_grounded(&settled, "Player", GROUND_Y, ANALYTIC_TOLERANCE)
        .expect("player remains grounded without JumpPlugin");

    // Diagnosis names the stage: input observed, impulse missing.
    let diagnosis = runner.diagnose_jump(1, "Player");
    assert!(diagnosis.input_observed, "{}", diagnosis.summary);
    assert!(!diagnosis.impulse_observed, "{}", diagnosis.summary);
    assert!(!diagnosis.airborne_observed, "{}", diagnosis.summary);
    assert_eq!(diagnosis.first_missing_stage, Some("impulse"));
    assert!(
        diagnosis.summary.contains("impulse=MISSING"),
        "{}",
        diagnosis.summary
    );
    assert_eq!(runner.run_id(), "run-no-jump");

    // Contrast: the enabled runner observes every stage on the same
    // inputs, so the diagnosis is selective, not always-failing.
    let mut enabled = HeadlessRunner::new(&assets);
    enabled.run(&[TickInput::NONE, TickInput::JUMP]);
    let ok = enabled.diagnose_jump(1, "Player");
    assert!(
        ok.input_observed && ok.impulse_observed && ok.airborne_observed,
        "{}",
        ok.summary
    );
    assert_eq!(ok.first_missing_stage, None);
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test causal_observability -- --ignored"]
fn receipt_binds_artefact_identity_and_rejects_stale() {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    runner.run(&SCENARIO);

    let receipt = runner.receipt(ReceiptOutcome::Passed);
    assert_eq!(receipt.outcome, ReceiptOutcome::Passed);
    assert_eq!(receipt.scene_revision, runner.scene_revision());
    assert_eq!(receipt.ticks_executed, 5);
    assert_eq!(receipt.metrics.ticks_executed, 5);
    assert_eq!(receipt.metrics.entities_despawned, 1);
    assert_eq!(receipt.run_id, runner.run_id());

    // Fresh identity verifies.
    receipt
        .verify(
            runner.scene_revision(),
            &SCENARIO,
            ReceiptTolerances::default(),
        )
        .expect("receipt must verify against its own artefact identity");

    // Another scene revision (pickup asset removed): stale, not PASS.
    let mut mutated = assets.clone();
    mutated.remove("effects/pickup");
    let err = receipt
        .verify(
            &scene_revision(&mutated),
            &SCENARIO,
            ReceiptTolerances::default(),
        )
        .expect_err("receipt from another scene revision must be rejected");
    assert!(
        err.contains("stale") && err.contains("scene revision"),
        "{err}"
    );

    // Another input sequence: stale, not PASS.
    let other_inputs = [TickInput::NONE, TickInput::NONE];
    let err = receipt
        .verify(
            runner.scene_revision(),
            &other_inputs,
            ReceiptTolerances::default(),
        )
        .expect_err("receipt from another input sequence must be rejected");
    assert!(err.contains("stale") && err.contains("inputs"), "{err}");

    // A Failed receipt for the no-jump run carries the stage summary
    // and still verifies against its own identity.
    let mut no_jump = HeadlessRunner::with_options(
        &assets,
        HeadlessOptions {
            jump_enabled: false,
            ..HeadlessOptions::default()
        },
    );
    no_jump.run(&[TickInput::JUMP]);
    let diagnosis = no_jump.diagnose_jump(0, "Player");
    let failed = no_jump.receipt(ReceiptOutcome::Failed(diagnosis.summary.clone()));
    assert_eq!(failed.outcome, ReceiptOutcome::Failed(diagnosis.summary));
    failed
        .verify(
            no_jump.scene_revision(),
            &[TickInput::JUMP],
            ReceiptTolerances::default(),
        )
        .expect("failed receipt verifies against its own identity");
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test causal_observability -- --ignored"]
fn patrol_reflection_is_recorded() {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    // Enemy: 60 * 0.1 = 6/tick toward +150, so it reflects around
    // tick 25; 32 idle ticks cover the reflection comfortably.
    runner.run(&[TickInput::NONE; 32]);

    let reflected = runner.query_events(&EventQuery {
        entity: Some("Enemy".to_string()),
        kind: Some(EventKindFilter::PatrolReflected),
        ..Default::default()
    });
    assert_eq!(reflected.total_matching, 1, "events: {:?}", runner.events());
    match &reflected.events[0].kind {
        examples_bevy_harness::EventKind::PatrolReflected { new_direction } => {
            assert_eq!(*new_direction, -1.0);
        }
        other => panic!("unexpected kind {other:?}"),
    }
    assert_eq!(
        count(
            &runner,
            &EventQuery {
                entity: Some("Enemy".to_string()),
                kind: Some(EventKindFilter::PatrolStep),
                ..Default::default()
            }
        ),
        32
    );
}

// ---- TASK-197: provenance, artefact/environment binding, measurement ----

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test causal_observability -- --ignored"]
fn provenance_separates_observed_inputs_from_inferred_diffs() {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    runner.run(&SCENARIO);
    for event in runner.events() {
        match &event.kind {
            examples_bevy_harness::EventKind::InputApplied { .. } => {
                assert_eq!(event.provenance(), EvidenceProvenance::Observed);
            }
            other => {
                assert_eq!(
                    event.provenance(),
                    EvidenceProvenance::Inferred,
                    "diff-derived kind {other:?} must be inferred, never observed"
                );
            }
        }
    }
    // Diagnosis: input stage observed, impulse/airborne inferred.
    let ok = runner.diagnose_jump(3, "Player");
    assert_eq!(ok.input_provenance, EvidenceProvenance::Observed);
    assert_eq!(ok.impulse_provenance, EvidenceProvenance::Inferred);
    assert_eq!(ok.airborne_provenance, EvidenceProvenance::Inferred);
    assert!(
        ok.summary.contains("impulse=present(inferred)"),
        "{}",
        ok.summary
    );
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test causal_observability -- --ignored"]
fn receipt_binds_artefact_and_environment_and_rejects_stale() {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    runner.run(&SCENARIO);

    let receipt = runner.receipt(ReceiptOutcome::Passed);
    // Artefact derived on this machine: SHA-256 of the running
    // test binary (or an explicit unavailable: marker).
    let artefact = current_artefact_id();
    assert_eq!(receipt.artefact_id, artefact);
    assert!(
        artefact.len() == 64 || artefact.starts_with("unavailable:"),
        "artefact id must be a real hash or a declared unavailable marker, got {artefact}"
    );
    assert_eq!(receipt.runtime_version, RUNTIME_STACK_VERSION);
    assert_eq!(receipt.protocol_version, RUNTIME_PROTOCOL_VERSION);

    receipt
        .verify_bound(
            runner.scene_revision(),
            &SCENARIO,
            ReceiptTolerances::default(),
            &artefact,
            RUNTIME_STACK_VERSION,
            RUNTIME_PROTOCOL_VERSION,
        )
        .expect("receipt verifies against its own revision/artefact/environment");

    // Another artefact: stale, not PASS.
    let err = receipt
        .verify_bound(
            runner.scene_revision(),
            &SCENARIO,
            ReceiptTolerances::default(),
            "deadbeef-other-artefact",
            RUNTIME_STACK_VERSION,
            RUNTIME_PROTOCOL_VERSION,
        )
        .expect_err("receipt from another artefact must be rejected");
    assert!(err.contains("stale") && err.contains("artefact"), "{err}");

    // Another environment (protocol): stale, not PASS.
    let err = receipt
        .verify_bound(
            runner.scene_revision(),
            &SCENARIO,
            ReceiptTolerances::default(),
            &artefact,
            RUNTIME_STACK_VERSION,
            RUNTIME_PROTOCOL_VERSION + 1,
        )
        .expect_err("receipt from another environment must be rejected");
    assert!(
        err.contains("stale") && err.contains("protocol version"),
        "{err}"
    );
}

/// TASK-197 measurement: incremental bounded query vs full dump,
/// same run. Method (declared): one 500-tick idle run on the
/// sample scene; `full` = Debug bytes of the entire recorded log
/// plus the final snapshot Debug bytes (the "bring everything"
/// baseline an agent would pay via a full-log dump / snapshot
/// fetch); `incremental` = Debug bytes of one bounded page asking
/// only for the last tick (`tick_from = last`, default limit) —
/// the representative agent question "what happened at the
/// failing tick?". Timing reported for the page query. Numbers
/// are printed (`--nocapture`) and the byte ratio asserted.
#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test causal_observability -- --ignored --nocapture"]
fn incremental_query_is_far_smaller_than_full_dump() {
    use std::time::Instant;
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    let ticks = 500usize;
    runner.run(&vec![TickInput::NONE; ticks]);

    let full_bytes =
        format!("{:?}", runner.events()).len() + format!("{:?}", runner.snapshot()).len();
    let total_events = runner.events().len();

    let started = Instant::now();
    let page = runner.query_events(&EventQuery {
        tick_from: Some((ticks - 1) as u64),
        ..Default::default()
    });
    let query_us = started.elapsed().as_micros();
    let incremental_bytes = format!("{:?}", page.events).len();

    println!(
        "TASK-197 measurement: ticks={ticks} total_events={total_events} \
         full_dump_bytes={full_bytes} incremental_page_bytes={incremental_bytes} \
         page_events={} total_matching={} query_us={query_us}",
        page.events.len(),
        page.total_matching,
    );
    assert!(
        !page.events.is_empty(),
        "last tick must have events to diagnose"
    );
    assert!(
        incremental_bytes * 10 < full_bytes,
        "incremental page ({incremental_bytes} B) must be at least 10x \
         smaller than the full dump ({full_bytes} B)"
    );
}
