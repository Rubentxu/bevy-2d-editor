//! Distributed-package verification report (TASK-792).
//!
//! Pure domain for the question the Linux package must answer
//! after a level resource was edited: *for every campaign level,
//! which aspects were actually observed in the packaged player,
//! which are absent by authoring, and which were never exercised?*
//! Adapters (the `package-verification` binary's callers, e.g.
//! `scripts/validar-campana-792.mjs`) collect the observed facts —
//! packaged traces, campaign saves, scene load snapshots — and
//! this module decides statuses. It performs no IO except the
//! campaign save load ([`load_save_checkpoint`], which delegates
//! checksum validation to [`crate::campaign::SaveStore`]).
//!
//! Rules (fail-closed, TASK-792 AC2–AC4):
//! - An aspect with no evidence entry is `not_run`, never a pass:
//!   a case without evidence does not pass.
//! - `absent` records a feature the level does not author at all
//!   (no animation components, no audio assets, a ground-only
//!   level's missing platforms). Absence is reported per level;
//!   it is neither a pass nor a failure of what was authored.
//! - Any `fail` aspect in any level makes the global verdict
//!   `fail`, even when every other level recorded an observed
//!   victory (AC4): a local win never papers over a failed check.
//! - Otherwise any `not_run`/`absent` cell makes the affected
//!   level and the global verdict `partial`, never `pass`.
//! - Duplicate evidence for one aspect keeps the worst status
//!   (`fail` > `not_run` > `absent` > `pass`).
//!
//! Checkpoint identity (AC3) compares two checkpoints field by
//! field — level identity, scene bytes, load snapshot, score and
//! outcome — so a restore after a process restart is credited
//! only when the resumed checkpoint is *the same* checkpoint,
//! not merely a plausible one. A missing side is `not_run`.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::campaign::{SaveSource, SaveStore};

/// One verifiable aspect of a level inside the distributed package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aspect {
    /// Door transition to the next level (or campaign completion
    /// on the last level) inside the packaged player.
    Transition,
    /// Jump observed in the packaged trace (apex above the lane).
    Jump,
    /// Landing on authored floating platforms.
    Platforms,
    /// Enemy present in the scene and contact-capable.
    EnemyContact,
    /// Collectibles contacted (score increments to full).
    Collectibles,
    /// Camera pose observed in the packaged run.
    Camera,
    /// Animation playback observed.
    Animation,
    /// Sound cues present and observed.
    Sound,
    /// Rendered HUD observed.
    Hud,
    /// Pause/resume observed.
    Pause,
    /// Defeat observed (enemy contact ends the match).
    Defeat,
    /// Restart restores spawn position and score marker.
    Restart,
    /// Victory observed (declared RESULT corroborated by trace).
    Victory,
    /// Campaign save persisted and reloadable after a restart.
    Save,
}

impl Aspect {
    /// Every aspect a level report must carry, in report order.
    pub const ALL: [Aspect; 14] = [
        Aspect::Transition,
        Aspect::Jump,
        Aspect::Platforms,
        Aspect::EnemyContact,
        Aspect::Collectibles,
        Aspect::Camera,
        Aspect::Animation,
        Aspect::Sound,
        Aspect::Hud,
        Aspect::Pause,
        Aspect::Defeat,
        Aspect::Restart,
        Aspect::Victory,
        Aspect::Save,
    ];

    /// Stable snake-case id used in reports and JSON.
    pub fn as_str(&self) -> &'static str {
        match self {
            Aspect::Transition => "transition",
            Aspect::Jump => "jump",
            Aspect::Platforms => "platforms",
            Aspect::EnemyContact => "enemy_contact",
            Aspect::Collectibles => "collectibles",
            Aspect::Camera => "camera",
            Aspect::Animation => "animation",
            Aspect::Sound => "sound",
            Aspect::Hud => "hud",
            Aspect::Pause => "pause",
            Aspect::Defeat => "defeat",
            Aspect::Restart => "restart",
            Aspect::Victory => "victory",
            Aspect::Save => "save",
        }
    }
}

/// What one check of one aspect earned. `not_run` and `absent`
/// are never folded into `pass`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectStatus {
    /// Executed evidence observed the aspect working.
    Pass,
    /// Executed evidence observed the aspect failing.
    Fail,
    /// The aspect exists (or its observation route does) but this
    /// run did not exercise it: no evidence, no credit.
    NotRun,
    /// The level does not author the feature at all.
    Absent,
}

impl AspectStatus {
    /// Severity rank for duplicate-evidence resolution:
    /// `fail` > `not_run` > `absent` > `pass`.
    fn rank(&self) -> u8 {
        match self {
            AspectStatus::Pass => 0,
            AspectStatus::Absent => 1,
            AspectStatus::NotRun => 2,
            AspectStatus::Fail => 3,
        }
    }
}

/// One observed (or explicitly missing) aspect check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AspectEvidence {
    pub aspect: Aspect,
    pub status: AspectStatus,
    /// Human/agent-readable provenance: route, command summary,
    /// counts. Required even for `pass` — a bare status is not
    /// evidence.
    pub detail: String,
}

impl AspectEvidence {
    pub fn new(aspect: Aspect, status: AspectStatus, detail: impl Into<String>) -> Self {
        Self {
            aspect,
            status,
            detail: detail.into(),
        }
    }
}

/// Facts collected by an adapter for one level: the evidence
/// entries it actually gathered. Aspects without an entry are
/// filled as `not_run` by [`evaluate_report`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelVerificationInput {
    pub level_id: String,
    pub evidence: Vec<AspectEvidence>,
}

/// Aggregated verdict: `pass` only when every cell passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Fail,
    /// Nothing failed, but something was not exercised or is
    /// absent: never presented as success.
    Partial,
}

/// Per-level report: every aspect present exactly once, in
/// [`Aspect::ALL`] order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelReport {
    pub level_id: String,
    pub verdict: Verdict,
    pub aspects: Vec<AspectEvidence>,
}

/// Cell counts over the whole report (level × aspect).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportCounts {
    pub pass: usize,
    pub fail: usize,
    pub not_run: usize,
    pub absent: usize,
}

/// The full verification verdict over all levels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationReport {
    pub verdict: Verdict,
    pub levels: Vec<LevelReport>,
    /// Per-aspect verdict across levels (same fail-closed rules).
    pub aspect_verdicts: BTreeMap<String, Verdict>,
    pub counts: ReportCounts,
}

fn rollup(statuses: impl Iterator<Item = AspectStatus>) -> Verdict {
    let mut verdict = Verdict::Pass;
    let mut saw_any = false;
    for status in statuses {
        saw_any = true;
        match status {
            AspectStatus::Fail => return Verdict::Fail,
            AspectStatus::NotRun | AspectStatus::Absent => verdict = Verdict::Partial,
            AspectStatus::Pass => {}
        }
    }
    if saw_any { verdict } else { Verdict::Partial }
}

/// Decide the report from adapter-collected facts. Pure and
/// deterministic: same facts in, same verdict out.
pub fn evaluate_report(levels: Vec<LevelVerificationInput>) -> VerificationReport {
    let mut counts = ReportCounts::default();
    let mut level_reports = Vec::with_capacity(levels.len());
    let mut per_aspect: BTreeMap<Aspect, Vec<AspectStatus>> = BTreeMap::new();
    for level in levels {
        let mut by_aspect: BTreeMap<Aspect, AspectEvidence> = BTreeMap::new();
        for evidence in level.evidence {
            match by_aspect.get(&evidence.aspect) {
                Some(existing) if existing.status.rank() >= evidence.status.rank() => {}
                _ => {
                    by_aspect.insert(evidence.aspect, evidence);
                }
            }
        }
        let mut aspects = Vec::with_capacity(Aspect::ALL.len());
        for aspect in Aspect::ALL {
            let evidence = by_aspect.remove(&aspect).unwrap_or_else(|| {
                AspectEvidence::new(
                    aspect,
                    AspectStatus::NotRun,
                    "sin evidencia registrada para este aspecto en este nivel",
                )
            });
            match evidence.status {
                AspectStatus::Pass => counts.pass += 1,
                AspectStatus::Fail => counts.fail += 1,
                AspectStatus::NotRun => counts.not_run += 1,
                AspectStatus::Absent => counts.absent += 1,
            }
            per_aspect.entry(aspect).or_default().push(evidence.status);
            aspects.push(evidence);
        }
        let verdict = rollup(aspects.iter().map(|e| e.status));
        level_reports.push(LevelReport {
            level_id: level.level_id,
            verdict,
            aspects,
        });
    }
    let verdict = rollup(level_reports.iter().map(|l| l.verdict).map(|v| match v {
        Verdict::Pass => AspectStatus::Pass,
        Verdict::Fail => AspectStatus::Fail,
        Verdict::Partial => AspectStatus::NotRun,
    }));
    let aspect_verdicts = per_aspect
        .into_iter()
        .map(|(aspect, statuses)| (aspect.as_str().to_string(), rollup(statuses.into_iter())))
        .collect();
    VerificationReport {
        verdict,
        levels: level_reports,
        aspect_verdicts,
        counts,
    }
}

/// Identity of one level checkpoint: what a restore must
/// reproduce exactly after a process restart (AC3). SHA-256 hex
/// digests are taken over the stored scene bytes and over the
/// load snapshot (stable entity ids with transform/collider),
/// as recorded by the adapter before the first tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub level_id: String,
    pub scene_sha256: String,
    pub load_snapshot_sha256: String,
    pub score: Option<String>,
    pub outcome: String,
}

/// Result of comparing two checkpoints by identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointComparison {
    pub status: AspectStatus,
    /// Field names that differ (or `missing_evidence`).
    pub differing_fields: Vec<String>,
}

impl CheckpointComparison {
    fn missing() -> Self {
        Self {
            status: AspectStatus::NotRun,
            differing_fields: vec!["missing_evidence".to_string()],
        }
    }
}

/// Compare expected vs actual checkpoint identity. A missing
/// side is `not_run` (a case without evidence does not pass);
/// any differing field is `fail` naming that field.
pub fn compare_checkpoint_identity(
    expected: Option<&Checkpoint>,
    actual: Option<&Checkpoint>,
) -> CheckpointComparison {
    let (Some(expected), Some(actual)) = (expected, actual) else {
        return CheckpointComparison::missing();
    };
    let mut differing = Vec::new();
    if expected.level_id != actual.level_id {
        differing.push("level_id".to_string());
    }
    if expected.scene_sha256 != actual.scene_sha256 {
        differing.push("scene_sha256".to_string());
    }
    if expected.load_snapshot_sha256 != actual.load_snapshot_sha256 {
        differing.push("load_snapshot_sha256".to_string());
    }
    if expected.score != actual.score {
        differing.push("score".to_string());
    }
    if expected.outcome != actual.outcome {
        differing.push("outcome".to_string());
    }
    let status = if differing.is_empty() {
        AspectStatus::Pass
    } else {
        AspectStatus::Fail
    };
    CheckpointComparison {
        status,
        differing_fields: differing,
    }
}

/// Identity of a campaign save checkpoint: which levels the
/// saved progress records as won, under which campaign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveCheckpoint {
    pub campaign: String,
    pub completed_level_ids: Vec<String>,
}

/// Compare save checkpoints as sets of completed level ids.
pub fn compare_save_checkpoint_identity(
    expected: Option<&SaveCheckpoint>,
    actual: Option<&SaveCheckpoint>,
) -> CheckpointComparison {
    let (Some(expected), Some(actual)) = (expected, actual) else {
        return CheckpointComparison::missing();
    };
    let mut differing = Vec::new();
    if expected.campaign != actual.campaign {
        differing.push("campaign".to_string());
    }
    let expected_set: std::collections::BTreeSet<&str> = expected
        .completed_level_ids
        .iter()
        .map(String::as_str)
        .collect();
    let actual_set: std::collections::BTreeSet<&str> = actual
        .completed_level_ids
        .iter()
        .map(String::as_str)
        .collect();
    if expected_set != actual_set {
        differing.push("completed_level_ids".to_string());
    }
    let status = if differing.is_empty() {
        AspectStatus::Pass
    } else {
        AspectStatus::Fail
    };
    CheckpointComparison {
        status,
        differing_fields: differing,
    }
}

/// Load a campaign save checkpoint from a per-game save
/// directory through [`SaveStore`] (checksum-validated; a
/// tampered primary falls back or reports `fresh`). Returns the
/// checkpoint, its provenance and any degradation diagnostic.
pub fn load_save_checkpoint(
    dir: &Path,
    game_id: &str,
    campaign: &str,
) -> (SaveCheckpoint, SaveSource, Option<String>) {
    let store = SaveStore::new(Some(dir.to_path_buf()), false);
    let loaded = store.load(game_id, campaign);
    let completed_level_ids = loaded
        .progress
        .completed
        .iter()
        .filter(|(_id, record)| record.outcome == "win")
        .map(|(id, _record)| id.clone())
        .collect();
    (
        SaveCheckpoint {
            campaign: loaded.progress.campaign.clone(),
            completed_level_ids,
        },
        loaded.source,
        loaded.diagnostic,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(id: &str, overrides: &[(Aspect, AspectStatus)]) -> LevelVerificationInput {
        let mut evidence: Vec<AspectEvidence> = Aspect::ALL
            .iter()
            .map(|&aspect| AspectEvidence::new(aspect, AspectStatus::Pass, "observed"))
            .collect();
        for &(aspect, status) in overrides {
            if let Some(entry) = evidence.iter_mut().find(|e| e.aspect == aspect) {
                entry.status = status;
            }
        }
        LevelVerificationInput {
            level_id: id.to_string(),
            evidence,
        }
    }

    fn eight_levels() -> Vec<LevelVerificationInput> {
        (1..=8).map(|i| level(&format!("nivel-{i}"), &[])).collect()
    }

    #[test]
    fn all_pass_everywhere_is_global_pass() {
        let report = evaluate_report(eight_levels());
        assert_eq!(report.verdict, Verdict::Pass);
        assert_eq!(report.counts.pass, 8 * Aspect::ALL.len());
        assert_eq!(report.counts.fail, 0);
        assert_eq!(report.counts.not_run, 0);
        assert_eq!(report.counts.absent, 0);
        for level_report in &report.levels {
            assert_eq!(level_report.verdict, Verdict::Pass);
            assert_eq!(level_report.aspects.len(), Aspect::ALL.len());
        }
    }

    #[test]
    fn one_deliberate_failure_blocks_global_despite_local_wins() {
        // AC4: seven levels pass outright (victory observed) and
        // nivel-5 fails one check — the global verdict is fail.
        let mut levels = eight_levels();
        levels[4] = level("nivel-5", &[(Aspect::Collectibles, AspectStatus::Fail)]);
        let report = evaluate_report(levels);
        assert_eq!(report.verdict, Verdict::Fail);
        assert_eq!(report.levels[4].verdict, Verdict::Fail);
        assert_eq!(
            report.aspect_verdicts["collectibles"],
            Verdict::Fail,
            "the failed aspect fails its rollup too"
        );
        assert_eq!(report.counts.fail, 1);
        assert!(
            report.levels[..4]
                .iter()
                .all(|l| l.verdict == Verdict::Pass)
        );
    }

    #[test]
    fn missing_evidence_is_not_run_never_pass() {
        // AC3: a level input without evidence for an aspect gets
        // an explicit not_run cell; global can only be partial.
        let mut levels = eight_levels();
        levels[0].evidence.retain(|e| e.aspect != Aspect::Camera);
        let report = evaluate_report(levels);
        assert_eq!(report.verdict, Verdict::Partial);
        let camera = report.levels[0]
            .aspects
            .iter()
            .find(|e| e.aspect == Aspect::Camera)
            .expect("camera cell present");
        assert_eq!(camera.status, AspectStatus::NotRun);
        assert_eq!(report.counts.not_run, 1);
    }

    #[test]
    fn absent_aspect_is_partial_not_pass() {
        let mut levels = eight_levels();
        levels[6] = level("nivel-7", &[(Aspect::Platforms, AspectStatus::Absent)]);
        let report = evaluate_report(levels);
        assert_eq!(report.verdict, Verdict::Partial);
        assert_eq!(report.levels[6].verdict, Verdict::Partial);
        assert_eq!(report.counts.absent, 1);
        assert_eq!(report.aspect_verdicts["platforms"], Verdict::Partial);
    }

    #[test]
    fn duplicate_evidence_keeps_worst_status() {
        let mut input = level("nivel-1", &[]);
        input.evidence.push(AspectEvidence::new(
            Aspect::Victory,
            AspectStatus::Fail,
            "second contradicting observation",
        ));
        input.evidence.push(AspectEvidence::new(
            Aspect::Jump,
            AspectStatus::Absent,
            "weaker duplicate after pass",
        ));
        let report = evaluate_report(vec![input]);
        let by_aspect: BTreeMap<Aspect, AspectStatus> = report.levels[0]
            .aspects
            .iter()
            .map(|e| (e.aspect, e.status))
            .collect();
        assert_eq!(by_aspect[&Aspect::Victory], AspectStatus::Fail);
        // pass (rank 0) then absent (rank 1): worst kept.
        assert_eq!(by_aspect[&Aspect::Jump], AspectStatus::Absent);
    }

    #[test]
    fn empty_report_is_partial_not_pass() {
        let report = evaluate_report(Vec::new());
        assert_eq!(report.verdict, Verdict::Partial);
        assert!(report.levels.is_empty());
    }

    fn checkpoint(score: Option<&str>) -> Checkpoint {
        Checkpoint {
            level_id: "nivel-5".to_string(),
            scene_sha256: "aa".repeat(32),
            load_snapshot_sha256: "bb".repeat(32),
            score: score.map(str::to_string),
            outcome: "win".to_string(),
        }
    }

    #[test]
    fn checkpoint_identity_equal_passes_and_difference_names_field() {
        let expected = checkpoint(Some("5/5"));
        let same = compare_checkpoint_identity(Some(&expected), Some(&checkpoint(Some("5/5"))));
        assert_eq!(same.status, AspectStatus::Pass);
        assert!(same.differing_fields.is_empty());

        let different = checkpoint(Some("4/5"));
        let cmp = compare_checkpoint_identity(Some(&expected), Some(&different));
        assert_eq!(cmp.status, AspectStatus::Fail);
        assert_eq!(cmp.differing_fields, vec!["score".to_string()]);
    }

    #[test]
    fn checkpoint_without_evidence_never_passes() {
        let expected = checkpoint(Some("5/5"));
        assert_eq!(
            compare_checkpoint_identity(Some(&expected), None).status,
            AspectStatus::NotRun
        );
        assert_eq!(
            compare_checkpoint_identity(None, Some(&expected)).status,
            AspectStatus::NotRun
        );
        assert_eq!(
            compare_checkpoint_identity(None, None).status,
            AspectStatus::NotRun
        );
    }

    #[test]
    fn save_checkpoint_compares_by_completed_set() {
        let expected = SaveCheckpoint {
            campaign: "lumi-gravedad".to_string(),
            completed_level_ids: vec!["nivel-1".into(), "nivel-2".into()],
        };
        let reordered = SaveCheckpoint {
            campaign: "lumi-gravedad".to_string(),
            completed_level_ids: vec!["nivel-2".into(), "nivel-1".into()],
        };
        assert_eq!(
            compare_save_checkpoint_identity(Some(&expected), Some(&reordered)).status,
            AspectStatus::Pass
        );
        let missing_one = SaveCheckpoint {
            completed_level_ids: vec!["nivel-1".into()],
            ..reordered.clone()
        };
        let cmp = compare_save_checkpoint_identity(Some(&expected), Some(&missing_one));
        assert_eq!(cmp.status, AspectStatus::Fail);
        assert_eq!(
            cmp.differing_fields,
            vec!["completed_level_ids".to_string()]
        );
        assert_eq!(
            compare_save_checkpoint_identity(Some(&expected), None).status,
            AspectStatus::NotRun
        );
    }

    #[test]
    fn save_checkpoint_loads_through_store_and_detects_tamper() {
        let dir = std::env::temp_dir().join(format!(
            "pkg-verif-{}-{}",
            std::process::id(),
            "save-checkpoint"
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut store = SaveStore::new(Some(dir.clone()), false);
        let mut progress = crate::campaign::CampaignProgress::new("lumi-gravedad", "lumi-gravedad");
        progress.record_win("nivel-1", Some("3/3".into()), Some(37));
        progress.record_win("nivel-2", Some("3/3".into()), Some(36));
        store.save(&progress).expect("save succeeds");

        let (checkpoint, source, diagnostic) =
            load_save_checkpoint(&dir, "lumi-gravedad", "lumi-gravedad");
        assert_eq!(source, SaveSource::Primary);
        assert_eq!(diagnostic, None);
        assert_eq!(
            checkpoint.completed_level_ids,
            vec!["nivel-1".to_string(), "nivel-2".to_string()]
        );

        // Tamper the primary keeping valid JSON (flip a score
        // digit): the checksum must reject it and the loader
        // falls back (backup holds the pre-tamper copy only after
        // a second save, so here it lands on fresh).
        let primary = dir.join(crate::campaign::SAVE_FILE_NAME);
        let mut text = std::fs::read_to_string(&primary).expect("primary readable");
        text = text.replace("\"3/3\"", "\"9/9\"");
        std::fs::write(&primary, text).expect("tamper written");
        let (after, _source, _diagnostic) =
            load_save_checkpoint(&dir, "lumi-gravedad", "lumi-gravedad");
        assert_ne!(
            after.completed_level_ids, checkpoint.completed_level_ids,
            "tampered save must not load as the original checkpoint"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
