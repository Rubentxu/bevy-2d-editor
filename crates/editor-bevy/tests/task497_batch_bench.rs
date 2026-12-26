//! TASK-497 (R11-H): measurement of repeated work when applying an
//! edit batch at the processor lane (`editor_bevy::processor`).
//!
//! Hypothesis under test (audit R11-N3): applying a large batch
//! repeats work — `validate` simulates the whole batch on a cloned
//! document, `apply` revalidates and reapplies, and each child
//! resolves its entity with a linear `find_entity` scan.
//! `SetComponentFieldOnMultiple` validates through a one-pass
//! HashMap index (TASK-475) but its apply still fans out into a
//! generic `Command::Batch`, so the apply path may not share that
//! win. This bench measures each phase separately so the refactor
//! decision (plan R11-H: "no refactor si bajo impacto") rests on
//! literals, not on the validation-only HashMap claim.
//!
//! Method (release, reproducible):
//!   CARGO_TARGET_DIR=$PWD/target bld rust cargo test --release \
//!     -p editor-bevy --test task497_batch_bench -- \
//!     --ignored --nocapture bench_phases
//! Same scene per block: N entities, K destinations spread over the
//! whole scene (last position of each of K equal blocks, so linear
//! scans are representative, not best-case). `validate` rounds reuse
//! the base document; `apply` rounds start from a fresh clone built
//! outside the timed region. Reports median + p95 over rounds.
//! Clone/pass counts are by construction (see processor.rs):
//!   validate(Batch)    = 1 doc clone + per child (validate + apply on temp)
//!   apply(Batch)       = validate sim (above) + 1 snapshot clone
//!                        + per child (validate + apply on real doc)
//!   validate(Multi)    = 0 clones, HashMap O(N+K)
//!   apply(Multi)       = validate(Multi) + fan-out to apply(Batch)
//!   apply(single Set)  = 1 linear validate scan + 1 linear apply scan
//! Deliberately `#[ignore]`d like the TASK-463 bench: measurement
//! evidence, not a CI gate.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use editor_bevy::document::{ComponentInstance, Entity, LocalId, SceneDocument, StableId};
use editor_bevy::processor::{apply, validate};
use editor_bevy::schema::ComponentTypeId;
use editor_model::command::Command;
use serde_json::json;

const TYPE_ID: &str = "editor.Transform2D";
const FIELD: &str = "translation.x";

fn doc_with(n: usize) -> SceneDocument {
    let entities = (0..n)
        .map(|i| Entity {
            id: StableId::new(format!("ent-{i}")),
            local_id: LocalId::new(format!("ent-{i}")),
            name: format!("E{i}"),
            parent: None,
            components: vec![ComponentInstance {
                type_id: ComponentTypeId::new(TYPE_ID),
                values: json!({"translation": {"x": i as f64, "y": 0.0}, "rotation": 0.0}),
            }],
            extension_data: BTreeMap::new(),
        })
        .collect();
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "task497_bench".to_string(),
        name: "TASK-497 bench".to_string(),
        entities,
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

/// Indices of K destinations: last position of each equal block.
fn dest_indices(n: usize, k: usize) -> Vec<usize> {
    let step = n / k;
    (0..k).map(|i| (i + 1) * step - 1).collect()
}

fn batch_cmd(n: usize, k: usize) -> Command {
    Command::Batch {
        label: "bench".to_string(),
        commands: dest_indices(n, k)
            .into_iter()
            .map(|idx| Command::SetComponentField {
                entity_id: StableId::new(format!("ent-{idx}")),
                type_id: ComponentTypeId::new(TYPE_ID),
                field_path: FIELD.to_string(),
                value: json!(999.0),
            })
            .collect(),
    }
}

fn multi_cmd(n: usize, k: usize) -> Command {
    Command::SetComponentFieldOnMultiple {
        entity_ids: dest_indices(n, k)
            .into_iter()
            .map(|idx| StableId::new(format!("ent-{idx}")))
            .collect(),
        type_id: ComponentTypeId::new(TYPE_ID),
        field_path: FIELD.to_string(),
        value: json!(999.0),
    }
}

fn stats(rounds: &mut [Duration]) -> (Duration, Duration) {
    rounds.sort();
    let median = rounds[rounds.len() / 2];
    let p95 = rounds[((rounds.len() as f64 * 0.95).ceil() as usize).max(1) - 1];
    (median, p95)
}

fn report(op: &str, n: usize, k: usize, rounds: &mut [Duration]) {
    let (median, p95) = stats(rounds);
    let all = rounds
        .iter()
        .map(|d| format!("{:.3}", d.as_secs_f64() * 1e3))
        .collect::<Vec<_>>()
        .join(",");
    println!(
        "TASK-497 bench scene={n} dest={k} op={op} median_ms={:.3} p95_ms={:.3} rounds_ms=[{all}]",
        median.as_secs_f64() * 1e3,
        p95.as_secs_f64() * 1e3,
    );
}

/// Timed `validate` over the shared base doc (validate never mutates).
fn bench_validate(op: &str, n: usize, k: usize, cmd: &Command, rounds_n: usize) {
    let doc = doc_with(n);
    validate(&doc, cmd).expect("bench command must validate");
    let mut rounds = Vec::with_capacity(rounds_n);
    for _ in 0..rounds_n {
        let t0 = Instant::now();
        std::hint::black_box(validate(&doc, cmd).expect("validate"));
        rounds.push(t0.elapsed());
    }
    report(op, n, k, &mut rounds);
}

/// Timed full `apply` (validate + apply) from a fresh doc per round,
/// plus a one-off correctness check: inverse restores the first
/// destination, exactly once.
fn bench_apply(op: &str, n: usize, k: usize, cmd: &Command, rounds_n: usize) {
    let base = doc_with(n);
    {
        let mut doc = base.clone();
        let inverse = apply(&mut doc, cmd).expect("bench apply");
        let first = dest_indices(n, k)[0];
        let x_of =
            |d: &SceneDocument| d.entities[first].components[0].values["translation"]["x"].clone();
        assert_eq!(x_of(&doc), json!(999.0), "{op}: apply must write");
        apply(&mut doc, &inverse).expect("inverse must apply");
        assert_eq!(
            x_of(&doc),
            json!(first as f64),
            "{op}: inverse must restore"
        );
    }
    let mut rounds = Vec::with_capacity(rounds_n);
    for _ in 0..rounds_n {
        let mut doc = base.clone();
        let t0 = Instant::now();
        std::hint::black_box(apply(&mut doc, cmd).expect("apply"));
        rounds.push(t0.elapsed());
    }
    report(op, n, k, &mut rounds);
}

fn bench_clone(n: usize, rounds_n: usize) {
    let doc = doc_with(n);
    let mut rounds = Vec::with_capacity(rounds_n);
    for _ in 0..rounds_n {
        let t0 = Instant::now();
        std::hint::black_box(doc.clone());
        rounds.push(t0.elapsed());
    }
    report("clone_doc", n, 0, &mut rounds);
}

fn bench_single(n: usize, rounds_n: usize) {
    let cmd = Command::SetComponentField {
        entity_id: StableId::new(format!("ent-{}", n - 1)),
        type_id: ComponentTypeId::new(TYPE_ID),
        field_path: FIELD.to_string(),
        value: json!(999.0),
    };
    bench_validate("validate_single_last", n, 1, &cmd, rounds_n);
    bench_apply("apply_single_last", n, 1, &cmd, rounds_n);
}

/// AC#1 (+ objective's large-document size): phases for Batch and
/// SetComponentFieldOnMultiple at 1/100/1000 destinations on one
/// 2000-entity scene, plus dest=1000 on a 10000-entity scene, plus
/// single-op and raw-clone baselines. Run in release; ignored in
/// the normal suite (TASK-463 pattern).
#[test]
#[ignore = "release bench (TASK-497): run explicitly with --release --ignored --nocapture"]
fn bench_phases() {
    let scene = 2000usize;
    bench_clone(scene, 9);
    bench_single(scene, 9);
    for k in [1usize, 100, 1000] {
        bench_validate("validate_batch", scene, k, &batch_cmd(scene, k), 7);
        bench_validate("validate_multi", scene, k, &multi_cmd(scene, k), 7);
        bench_apply("apply_batch", scene, k, &batch_cmd(scene, k), 7);
        bench_apply("apply_multi", scene, k, &multi_cmd(scene, k), 7);
    }

    let large = 10000usize;
    bench_clone(large, 9);
    bench_single(large, 9);
    bench_validate("validate_batch", large, 1000, &batch_cmd(large, 1000), 5);
    bench_validate("validate_multi", large, 1000, &multi_cmd(large, 1000), 5);
    bench_apply("apply_batch", large, 1000, &batch_cmd(large, 1000), 5);
    bench_apply("apply_multi", large, 1000, &multi_cmd(large, 1000), 5);
}
