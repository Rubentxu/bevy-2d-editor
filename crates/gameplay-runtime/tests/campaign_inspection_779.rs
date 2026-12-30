//! TASK-779: inspect LUMI's victory route and resumption.
//!
//! The playable campaign chain (catalog `next`, resolved by
//! `CampaignCatalog::level_after` / `CampaignRunner`) and the
//! Mundo spatial topology are distinct relations. These tests
//! pin, over the two real eight-level catalogs shipped in
//! `examples/lumi` (historical TASK-569 + gravity TASK-590):
//!
//! - AC1: per selected level, the win condition (all declared
//!   pickups + Goal overlap, the `match_state` rule) and the
//!   effective campaign destination, plus when a spatial
//!   destination diverges from it.
//! - AC2: the Rust-resolved destination per level matches the
//!   progress an external reader loads back after a restart —
//!   here a fresh `SaveStore`/`CampaignRunner` over the same
//!   files (the restarted-reader pattern), including the
//!   committed external-runner `progreso.json` (TASK-569 shape)
//!   and the final victory.
//! - AC3: a defeat never unlocks the next level; an invalid
//!   catalog reference fails typed naming its origin level and
//!   leaves the persisted progress file byte-identical.
//!   External runners (`run-campana.mjs`, `play-window
//!   --campaign`) only consume `CampaignRunner` decisions;
//!   the internal transition itself is exercised directly.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use gameplay_runtime::{
    CampaignCatalog, CampaignDestination, CampaignError, CampaignProgress, CampaignRunner,
    OutcomeAction, SAVE_FILE_NAME, SaveSource, SaveStore, SpatialDivergence,
};

const LEVELS: [&str; 8] = [
    "nivel-1", "nivel-2", "nivel-3", "nivel-4", "nivel-5", "nivel-6", "nivel-7", "nivel-8",
];
/// Declared `parameters.pickup_count` per level (both catalogs).
const PICKUPS: [u32; 8] = [3, 3, 4, 3, 5, 2, 2, 4];
/// Committed winning ticks of the historical campaign (README).
const TICKS: [u64; 8] = [35, 57, 55, 35, 47, 30, 36, 99];

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn workspace_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn load_catalog(rel: &str) -> CampaignCatalog {
    let text =
        std::fs::read_to_string(workspace_path(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"));
    CampaignCatalog::parse(&text, None).unwrap_or_else(|e| panic!("parse {rel}: {e}"))
}

fn historical_catalog() -> CampaignCatalog {
    load_catalog("examples/lumi/campana/campana.json")
}

fn gravity_catalog() -> CampaignCatalog {
    load_catalog("examples/lumi/campana/gravedad/project/campana.json")
}

fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "bevy2d-campaign779-{tag}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fresh_runner(catalog: &CampaignCatalog) -> CampaignRunner {
    CampaignRunner::new(
        catalog.clone(),
        CampaignProgress::new(&catalog.game_id, &catalog.game_id),
    )
}

#[test]
fn both_real_catalogs_resolve_the_same_eight_level_destinations() {
    for catalog in [historical_catalog(), gravity_catalog()] {
        assert_eq!(catalog.levels.len(), 8, "{}", catalog.game_id);
        assert_eq!(catalog.level_ids(), LEVELS.to_vec());
        for (i, level) in catalog.levels.iter().enumerate() {
            assert_eq!(level.pickup_count, Some(PICKUPS[i]), "{level:?}");
            let expected = LEVELS.get(i + 1).map(|s| s.to_string());
            assert_eq!(catalog.level_after(&level.id), expected, "{level:?}");
        }
    }
}

#[test]
fn inspection_reports_win_condition_destination_and_divergence() {
    let catalog = gravity_catalog();
    for (i, level_id) in LEVELS.iter().enumerate() {
        // No spatial link (the gravity project declares no
        // worlds/links): playable advances diverge, the final
        // level agrees (finished + no link).
        let bare = catalog.inspect_level(level_id, None).unwrap();
        assert_eq!(bare.level_index, i + 1);
        assert_eq!(bare.level_total, 8);
        assert_eq!(bare.win.expected_pickups, Some(PICKUPS[i]));
        assert!(bare.win.requires_all_pickups && bare.win.requires_goal_overlap);
        assert!(bare.win.winnable);
        if let Some(next) = LEVELS.get(i + 1) {
            assert_eq!(
                bare.destination,
                CampaignDestination::Advance(next.to_string())
            );
            assert_eq!(bare.divergence, SpatialDivergence::NoSpatialLink);
            // The agreeing spatial link.
            let agree = catalog.inspect_level(level_id, Some(next)).unwrap();
            assert_eq!(agree.divergence, SpatialDivergence::Agree);
            // A spatial shortcut past the playable successor
            // diverges (wrapping to nivel-1 from nivel-7, whose
            // successor already is nivel-8).
            let shortcut_to = if i + 2 < 8 { LEVELS[i + 2] } else { "nivel-1" };
            let shortcut = catalog.inspect_level(level_id, Some(shortcut_to)).unwrap();
            assert_eq!(
                shortcut.divergence,
                SpatialDivergence::SpatialMismatch {
                    spatial: shortcut_to.into(),
                    campaign: next.to_string(),
                }
            );
        } else {
            assert_eq!(bare.destination, CampaignDestination::Finished);
            assert_eq!(bare.divergence, SpatialDivergence::Agree);
            let departing = catalog.inspect_level(level_id, Some("nivel-1")).unwrap();
            assert_eq!(
                departing.divergence,
                SpatialDivergence::CampaignFinishedSpatialLink {
                    spatial: "nivel-1".into()
                }
            );
        }
    }
    // Unknown selection: typed error, never confused with Finished.
    assert_eq!(
        catalog.inspect_level("nivel-9", None).unwrap_err(),
        CampaignError::UnknownLevel {
            level: "nivel-9".into()
        }
    );
}

#[test]
fn defeat_on_any_level_unlocks_nothing_and_preserves_prior_wins() {
    let catalog = historical_catalog();
    for (i, level_id) in LEVELS.iter().enumerate() {
        for defeat in ["lose_hazard", "lose_enemy", "lose_fall", "lose_health"] {
            // Bank every earlier win so the resume point IS the
            // defeated level: a defeat there must not move it.
            let mut runner = fresh_runner(&catalog);
            for j in 0..i {
                runner.on_outcome(LEVELS[j], "win", PICKUPS[j], PICKUPS[j], TICKS[j]);
            }
            assert_eq!(
                runner.on_outcome(level_id, defeat, 1, PICKUPS[i], 9),
                OutcomeAction::RetrySameLevel,
                "{level_id} {defeat}"
            );
            assert!(!runner.progress.is_completed(level_id));
            assert_eq!(runner.progress.completed_count(&catalog), i);
            if let Some(next) = LEVELS.get(i + 1) {
                assert!(
                    !runner.progress.is_completed(next),
                    "{level_id} {defeat} unlocked {next}"
                );
            }
            assert_eq!(runner.resume_level().as_deref(), Some(*level_id));
        }
    }
    // Mid-campaign: three wins banked, a defeat on nivel-4 keeps
    // them and still resumes at nivel-4; the eventual win then
    // advances exactly once.
    let mut runner = fresh_runner(&catalog);
    for i in 0..3 {
        runner.on_outcome(LEVELS[i], "win", PICKUPS[i], PICKUPS[i], TICKS[i]);
    }
    assert_eq!(
        runner.on_outcome("nivel-4", "lose_enemy", 1, 3, 12),
        OutcomeAction::RetrySameLevel
    );
    assert_eq!(runner.progress.completed_count(&catalog), 3);
    assert_eq!(runner.resume_level().as_deref(), Some("nivel-4"));
    assert!(!runner.progress.is_completed("nivel-5"));
    assert_eq!(
        runner.on_outcome("nivel-4", "win", 3, 3, TICKS[3]),
        OutcomeAction::Advance {
            to: "nivel-5".into()
        }
    );
}

#[test]
fn full_victory_chain_advances_once_per_level_and_finishes() {
    let catalog = gravity_catalog();
    let mut runner = fresh_runner(&catalog);
    for (i, level_id) in LEVELS.iter().enumerate() {
        let action = runner.on_outcome(level_id, "win", PICKUPS[i], PICKUPS[i], TICKS[i]);
        match LEVELS.get(i + 1) {
            Some(next) => assert_eq!(
                action,
                OutcomeAction::Advance {
                    to: next.to_string()
                },
                "{level_id}"
            ),
            None => assert_eq!(action, OutcomeAction::Finished),
        }
        // Re-observing the same win never advances twice.
        assert_eq!(
            runner.on_outcome(level_id, "win", PICKUPS[i], PICKUPS[i], TICKS[i]),
            OutcomeAction::AlreadyApplied,
            "{level_id} re-win"
        );
    }
    assert!(runner.is_complete());
    assert_eq!(runner.resume_level(), None);
    assert_eq!(runner.progress.completed_count(&catalog), 8);
    for (i, level_id) in LEVELS.iter().enumerate() {
        let record = &runner.progress.completed[*level_id];
        assert_eq!(record.score, Some(format!("{}/{}", PICKUPS[i], PICKUPS[i])));
        assert_eq!(record.ticks, Some(TICKS[i]));
    }
}

#[test]
fn persisted_progress_survives_a_restarted_reader() {
    let catalog = gravity_catalog();
    let base = temp_dir("restart");
    let dir = base.join("lumi-gravedad");
    // First "process": win three levels, persist after each,
    // then drop every in-memory handle.
    {
        let mut store = SaveStore::new(Some(dir.clone()), false);
        let mut runner = fresh_runner(&catalog);
        for i in 0..3 {
            runner.on_outcome(LEVELS[i], "win", PICKUPS[i], PICKUPS[i], TICKS[i]);
            store.save(&runner.progress).unwrap();
        }
    }
    // Restarted reader: a brand-new store + runner over the same
    // files must resume exactly where the chain stopped.
    {
        let store = SaveStore::new(Some(dir.clone()), false);
        let loaded = store.load("lumi-gravedad", "lumi-gravedad");
        assert_eq!(loaded.source, SaveSource::Primary);
        let mut runner = CampaignRunner::new(catalog.clone(), loaded.progress);
        assert_eq!(runner.resume_level().as_deref(), Some("nivel-4"));
        assert_eq!(runner.progress.completed_count(&catalog), 3);
        // Seeded applied set: replaying nivel-3 does not re-advance.
        assert_eq!(
            runner.on_outcome("nivel-3", "win", 4, 4, TICKS[2]),
            OutcomeAction::AlreadyApplied
        );
        let mut store = store;
        for i in 3..8 {
            runner.on_outcome(LEVELS[i], "win", PICKUPS[i], PICKUPS[i], TICKS[i]);
            store.save(&runner.progress).unwrap();
        }
        assert!(runner.is_complete());
    }
    // Second restart: the final victory is durable and complete.
    let store = SaveStore::new(Some(dir), false);
    let loaded = store.load("lumi-gravedad", "lumi-gravedad");
    assert_eq!(loaded.source, SaveSource::Primary);
    let runner = CampaignRunner::new(catalog.clone(), loaded.progress);
    assert!(runner.is_complete());
    assert_eq!(runner.resume_level(), None);
    assert_eq!(runner.progress.completed_count(&catalog), 8);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn invalid_reference_is_typed_and_never_touches_saved_progress() {
    let catalog = historical_catalog();
    let base = temp_dir("invalid-ref");
    let dir = base.join("lumi");
    let save_path = dir.join(SAVE_FILE_NAME);
    {
        let mut store = SaveStore::new(Some(dir.clone()), false);
        let mut runner = fresh_runner(&catalog);
        runner.on_outcome("nivel-1", "win", 3, 3, TICKS[0]);
        store.save(&runner.progress).unwrap();
    }
    let bytes_before = std::fs::read(&save_path).unwrap();

    // Same real catalog with nivel-3's successor dangling.
    let text =
        std::fs::read_to_string(workspace_path("examples/lumi/campana/campana.json")).unwrap();
    let mut doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    doc["levels"][2]["next"] = serde_json::json!("ghost-level");
    let broken = serde_json::to_string(&doc).unwrap();
    let err = CampaignCatalog::parse_typed(&broken, None).unwrap_err();
    assert_eq!(
        err,
        CampaignError::UnknownNext {
            level: "nivel-3".into(),
            next: "ghost-level".into()
        }
    );
    // The origin is named for the user opening the catalog.
    let shown = err.to_string();
    assert!(
        shown.contains("nivel-3") && shown.contains("ghost-level"),
        "{shown}"
    );

    // The failed load wrote nothing: progress is byte-identical
    // and still loads with the banked win.
    assert_eq!(std::fs::read(&save_path).unwrap(), bytes_before);
    let store = SaveStore::new(Some(dir), false);
    let loaded = store.load("lumi", "lumi");
    assert!(loaded.progress.is_completed("nivel-1"));
    assert_eq!(
        loaded.progress.resume_level(&catalog).as_deref(),
        Some("nivel-2")
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn committed_external_runner_progress_reads_back_as_complete() {
    // The TASK-569 external runner (`run-campana.mjs`) wrote
    // this v1 `progreso.json` in its own process; the internal
    // Rust transition must read it back without loss and agree
    // with the catalog's destinations (no re-advance).
    let catalog = historical_catalog();
    let base = temp_dir("external-reader");
    let dir = base.join("lumi");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        workspace_path("examples/lumi/campana/progreso.json"),
        dir.join(SAVE_FILE_NAME),
    )
    .unwrap();
    let store = SaveStore::new(Some(dir), false);
    let loaded = store.load("lumi", "lumi");
    assert_eq!(loaded.source, SaveSource::MigratedV1);
    assert_eq!(loaded.progress.completed_count(&catalog), 8);
    let mut runner = CampaignRunner::new(catalog.clone(), loaded.progress);
    assert!(runner.is_complete());
    assert_eq!(runner.resume_level(), None);
    assert_eq!(
        runner.on_outcome("nivel-8", "win", 4, 4, TICKS[7]),
        OutcomeAction::AlreadyApplied
    );
    // Every recorded score matches the catalog's declared count.
    for (i, level_id) in LEVELS.iter().enumerate() {
        let record = &runner.progress.completed[*level_id];
        assert_eq!(
            record.score,
            Some(format!("{}/{}", PICKUPS[i], PICKUPS[i])),
            "{level_id}"
        );
    }
    let _: &Path = &base;
    let _ = std::fs::remove_dir_all(&base);
}
