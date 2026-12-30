//! Campaign runtime: level-to-level transition state and
//! per-user progress persistence (TASK-583, PG-13 R16).
//!
//! Before this module the door→next-scene transition of the Lumi
//! campaign lived in the demonstration script
//! (`examples/lumi/campana/run-campana.mjs`, TASK-569): a win in
//! level N unlocked level N+1 as a separate process and progress
//! landed in a development `progreso.json` beside the scenes.
//! That chaining now lives in the shipped runtime: this module
//! owns the *decisions* (which level follows a win, when a win is
//! applied exactly once, what a defeat preserves) and the *save
//! format*; the Player binary (`play-window`) owns the Bevy side
//! of the transition (despawn/respawn the scene, reset camera,
//! input and logic state) by consuming these decisions.
//!
//! ## Save format and locations
//!
//! Progress is persisted **outside the installation**, isolated
//! per game:
//!
//! ```text
//! <base>/<gameId>/progreso.json          primary (current)
//! <base>/<gameId>/progress-backup.json   previous valid copy
//! ```
//!
//! `<base>` is `--save-dir` when given, else `$XDG_DATA_HOME/
//! bevy-2d-editor`, else `$HOME/.local/share/bevy-2d-editor`.
//! There is deliberately no fallback to the install/current
//! directory: no resolvable base means no-write degraded mode.
//! Both file names are denied by the TASK-580 distribution
//! deny-list (`progreso.json` exact, `progress` substring), so a
//! save that lands inside a project tree in development can
//! never ship in a game folder (verified in `play-window`
//! tests against `doctor::game_build::is_forbidden`).
//!
//! Format **v2** (current): `format_version`, `game_id`,
//! `campaign`, `completed` (win records only) and a `checksum`
//! over the canonical payload, so a tampered/truncated primary
//! that still parses as JSON is detected and the previous valid
//! copy is recovered instead. Format **v1** is the TASK-569
//! script's `progreso.json` shape (`campaign` + `levels` map);
//! loading it migrates in memory and the next save writes v2
//! (rotating the v1 file verbatim into the backup slot).
//! A format newer than supported is rejected as a copy (the
//! loader falls back to the backup, then to a fresh progress)
//! rather than guessed at.
//!
//! Writes are atomic (temp file in the same directory, synced,
//! renamed over) and rotate the previous *valid* primary into
//! the backup slot first. `--no-save` / unresolvable dirs /
//! write failures degrade to in-memory progress with a one-shot
//! caller-visible warning: the run continues, only durability
//! is lost. Loading never fails the run either: corrupt copies
//! fall back primary → backup → fresh, with the source reported
//! to the caller for announcement.
//!
//! ## Victory inspection (TASK-779)
//!
//! The playable campaign chain (`next` in the catalog, resolved
//! by [`CampaignCatalog::level_after`]) and the Mundo spatial
//! topology (world links, TASK-770) are *distinct relations*:
//! a spatial edge is an editing/navigation hint, never proof of
//! a playable transition. [`CampaignCatalog::inspect_level`]
//! reports, for one selected level, the runtime win condition
//! (collect every pickup, then overlap the Goal — the
//! `match_state` rule), the effective campaign destination on
//! a win, and whether a caller-supplied spatial destination
//! agrees with it. Invalid references fail with a typed
//! [`CampaignError`] naming the origin level, before any
//! progress file is touched. The *internal* transition is this
//! module's [`CampaignRunner`] decision; external runners
//! (`run-campana.mjs`, `play-window --campaign`) only consume
//! those decisions process by process.

use std::collections::{BTreeMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Current save format version (v1 = the TASK-569 script shape).
pub const SAVE_FORMAT_VERSION: u32 = 2;
/// Primary save file name (TASK-580 deny-listed, exact match).
pub const SAVE_FILE_NAME: &str = "progreso.json";
/// Backup save file name: contains `progress`, so the TASK-580
/// deny-list excludes it from distributed folders as well.
pub const SAVE_BACKUP_FILE_NAME: &str = "progress-backup.json";
/// Application directory under the user data base.
pub const SAVE_APP_DIR: &str = "bevy-2d-editor";

/// Filesystem-safe game id: `[A-Za-z0-9._-]` kept, everything
/// else becomes `-`, trimmed and capped; empty becomes `game`.
pub fn sanitize_game_id(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            out.push(ch);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_string();
    let out: String = out.chars().take(64).collect();
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "game".to_string()
    } else {
        out
    }
}

/// Typed catalog/inspection failure (TASK-779): every variant
/// names the origin of the problem (level id and, for a bad
/// successor, the dangling reference) so a caller can point at
/// the exact catalog entry instead of a bare string. Display
/// text preserves the historical `parse` messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CampaignError {
    NotJson { message: String },
    NotObject,
    MissingLevels,
    EmptyLevels,
    MissingLevelId { index: usize },
    DuplicateLevel { id: String },
    InvalidNextType { level: String, found: String },
    InvalidPickupCount { level: String, found: String },
    UnknownNext { level: String, next: String },
    UnknownLevel { level: String },
    InvalidRulesVersion { message: String },
}

impl std::fmt::Display for CampaignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotJson { message } => write!(f, "campaign catalog is not JSON: {message}"),
            Self::NotObject => write!(f, "campaign catalog must be a JSON object"),
            Self::MissingLevels => write!(f, "campaign catalog has no levels array"),
            Self::EmptyLevels => write!(f, "campaign catalog levels array is empty"),
            Self::MissingLevelId { index } => {
                write!(f, "campaign level #{index} without a non-empty id")
            }
            Self::DuplicateLevel { id } => write!(f, "campaign level id '{id}' duplicated"),
            Self::InvalidNextType { level, found } => {
                write!(
                    f,
                    "campaign level '{level}': next must be a string or null, found {found}"
                )
            }
            Self::InvalidPickupCount { level, found } => write!(
                f,
                "campaign level '{level}': parameters.pickup_count must be a non-negative integer, found {found}"
            ),
            Self::UnknownNext { level, next } => write!(
                f,
                "campaign level '{level}' points at unknown next level '{next}'"
            ),
            Self::UnknownLevel { level } => write!(f, "unknown campaign level '{level}'"),
            Self::InvalidRulesVersion { message } => write!(f, "campaign catalog: {message}"),
        }
    }
}

impl std::error::Error for CampaignError {}

/// One level of a campaign catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignLevel {
    pub id: String,
    /// Explicit scene path from the catalog (absolute, or
    /// relative to the catalog directory); `None` resolves to
    /// `scenes/<id>.scene.json` beside the catalog.
    pub scene: Option<String>,
    /// Explicit successor when the catalog carries a `next`
    /// field (`None` there means "last level"). Absent field
    /// means "the following level in catalog order".
    pub next: Option<String>,
    pub has_next_field: bool,
    /// Declared `parameters.pickup_count` when the catalog
    /// carries one (the Lumi catalogs do); the win condition
    /// needs exactly this many pickups collected.
    pub pickup_count: Option<u32>,
}

/// Runtime win condition of one level (TASK-779): the
/// `match_state` rule — the match is won only when every pickup
/// is collected (`total_pickups > 0` and none remain) and the
/// player overlaps a Goal in the same precedence chain where
/// defeats win ties. `expected_pickups` is the catalog's
/// declared count when present; the runtime counts the scene's
/// actual pickups, so a catalog/scene mismatch surfaces as a
/// score the inspection cannot promise. A declared count of
/// zero can never win under the runtime rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelWinCondition {
    pub expected_pickups: Option<u32>,
    pub requires_all_pickups: bool,
    pub requires_goal_overlap: bool,
    pub winnable: bool,
}

impl CampaignLevel {
    pub fn win_condition(&self) -> LevelWinCondition {
        LevelWinCondition {
            expected_pickups: self.pickup_count,
            requires_all_pickups: true,
            requires_goal_overlap: true,
            winnable: self.pickup_count != Some(0),
        }
    }
}

/// Effective campaign destination of a win (TASK-779).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CampaignDestination {
    Advance(String),
    Finished,
}

impl CampaignDestination {
    pub fn as_level(&self) -> Option<&str> {
        match self {
            Self::Advance(to) => Some(to),
            Self::Finished => None,
        }
    }
}

/// How a Mundo spatial destination relates to the playable
/// campaign destination (TASK-779). The two relations are
/// independent on purpose: spatial links describe where levels
/// sit/open in the world editor, campaign `next` decides
/// where a win actually goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpatialDivergence {
    /// Spatial destination equals the campaign destination
    /// (including: campaign finished and no spatial link).
    Agree,
    /// The campaign advances (or the level is not last) but
    /// Mundo declares no spatial link from this level.
    NoSpatialLink,
    /// Both exist but point at different levels.
    SpatialMismatch { spatial: String, campaign: String },
    /// Campaign is finished here, yet a spatial link departs.
    CampaignFinishedSpatialLink { spatial: String },
}

impl SpatialDivergence {
    pub fn diverges(&self) -> bool {
        !matches!(self, Self::Agree)
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Agree => "agree",
            Self::NoSpatialLink => "no-spatial-link",
            Self::SpatialMismatch { .. } => "spatial-mismatch",
            Self::CampaignFinishedSpatialLink { .. } => "campaign-finished-spatial-link",
        }
    }
}

/// Inspection report for one Mundo-selected level (TASK-779).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelInspection {
    pub level_id: String,
    /// 1-based catalog position.
    pub level_index: usize,
    pub level_total: usize,
    pub win: LevelWinCondition,
    pub destination: CampaignDestination,
    /// Spatial (Mundo) destination supplied by the caller.
    pub spatial_next: Option<String>,
    pub divergence: SpatialDivergence,
}

impl LevelInspection {
    pub fn diverges(&self) -> bool {
        self.divergence.diverges()
    }
}

/// Ordered campaign catalog (the `campana.json` shape): a game
/// id plus the level chain. The successor of a level is its
/// `next` field when present, else the next entry in order.
///
/// TASK-633: the catalog also declares the campaign's
/// simulation rules version (`simulation_rules_version`,
/// [`crate::runtime::SimulationRulesVersion`]). An absent field
/// reads as the historical version (the declared absence rule
/// for pre-versioning catalogs); an unknown id fails the load
/// with its diagnostic before any level runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignCatalog {
    pub game_id: String,
    pub levels: Vec<CampaignLevel>,
    pub simulation_rules_version: crate::runtime::SimulationRulesVersion,
}

impl CampaignCatalog {
    /// Parse a catalog document. `game_id_override` (the
    /// Player's `--game-id`) wins over the document's
    /// `game_id`/`gameId`/`campaign`/`id` field.
    pub fn parse(text: &str, game_id_override: Option<&str>) -> Result<Self, String> {
        Self::parse_typed(text, game_id_override).map_err(|e| e.to_string())
    }

    /// Typed variant of [`Self::parse`] (TASK-779): failures
    /// carry the origin level/reference structurally.
    pub fn parse_typed(text: &str, game_id_override: Option<&str>) -> Result<Self, CampaignError> {
        let doc: serde_json::Value =
            serde_json::from_str(text).map_err(|e| CampaignError::NotJson {
                message: e.to_string(),
            })?;
        Self::from_value_typed(&doc, game_id_override)
    }

    pub fn from_value(
        doc: &serde_json::Value,
        game_id_override: Option<&str>,
    ) -> Result<Self, String> {
        Self::from_value_typed(doc, game_id_override).map_err(|e| e.to_string())
    }

    fn from_value_typed(
        doc: &serde_json::Value,
        game_id_override: Option<&str>,
    ) -> Result<Self, CampaignError> {
        let obj = doc.as_object().ok_or(CampaignError::NotObject)?;
        let levels_value = obj
            .get("levels")
            .and_then(serde_json::Value::as_array)
            .ok_or(CampaignError::MissingLevels)?;
        if levels_value.is_empty() {
            return Err(CampaignError::EmptyLevels);
        }
        let mut levels = Vec::new();
        let mut seen = HashSet::new();
        for (index, raw) in levels_value.iter().enumerate() {
            let id = raw
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or(CampaignError::MissingLevelId { index })?
                .to_string();
            if !seen.insert(id.clone()) {
                return Err(CampaignError::DuplicateLevel { id });
            }
            let scene = raw
                .get("scene")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let (next, has_next_field) = match raw.get("next") {
                None => (None, false),
                Some(serde_json::Value::Null) => (None, true),
                Some(serde_json::Value::String(s)) => (Some(s.trim().to_string()), true),
                Some(other) => {
                    return Err(CampaignError::InvalidNextType {
                        level: id.clone(),
                        found: other.to_string(),
                    });
                }
            };
            let pickup_count = match raw.get("parameters").and_then(|p| p.get("pickup_count")) {
                None => None,
                Some(serde_json::Value::Number(n)) => {
                    match n.as_u64().and_then(|v| u32::try_from(v).ok()) {
                        Some(count) => Some(count),
                        None => {
                            return Err(CampaignError::InvalidPickupCount {
                                level: id.clone(),
                                found: n.to_string(),
                            });
                        }
                    }
                }
                Some(other) => {
                    return Err(CampaignError::InvalidPickupCount {
                        level: id.clone(),
                        found: other.to_string(),
                    });
                }
            };
            levels.push(CampaignLevel {
                id,
                scene,
                next,
                has_next_field,
                pickup_count,
            });
        }
        for level in &levels {
            if let Some(next) = &level.next
                && !seen.contains(next)
            {
                return Err(CampaignError::UnknownNext {
                    level: level.id.clone(),
                    next: next.clone(),
                });
            }
        }
        let game_id = game_id_override.map(sanitize_game_id).unwrap_or_else(|| {
            ["game_id", "gameId", "campaign", "id"]
                .iter()
                .find_map(|key| obj.get(*key).and_then(serde_json::Value::as_str))
                .map(sanitize_game_id)
                .unwrap_or_else(|| "game".to_string())
        });
        let simulation_rules_version = match obj.get("simulation_rules_version") {
            None => crate::runtime::DEFAULT_SIMULATION_RULES_VERSION,
            Some(serde_json::Value::String(id)) => {
                crate::runtime::SimulationRulesVersion::parse(id)
                    .map_err(|message| CampaignError::InvalidRulesVersion { message })?
            }
            Some(other) => {
                return Err(CampaignError::InvalidRulesVersion {
                    message: format!("simulation_rules_version must be a string id, found {other}"),
                });
            }
        };
        Ok(Self {
            game_id,
            levels,
            simulation_rules_version,
        })
    }

    pub fn level_ids(&self) -> Vec<&str> {
        self.levels.iter().map(|l| l.id.as_str()).collect()
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.levels.iter().position(|l| l.id == id)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.index_of(id).is_some()
    }

    pub fn first_level(&self) -> &str {
        &self.levels[0].id
    }

    /// Successor of `id` under the chain rule (explicit `next`
    /// when the catalog carries the field, else catalog order).
    /// `None` for the last level (or an unknown id).
    pub fn level_after(&self, id: &str) -> Option<String> {
        let idx = self.index_of(id)?;
        let level = &self.levels[idx];
        if level.has_next_field {
            level.next.clone()
        } else {
            self.levels.get(idx + 1).map(|l| l.id.clone())
        }
    }

    /// Scene file for a level: its explicit `scene` (absolute,
    /// or relative to the catalog directory), else the
    /// conventional `scenes/<id>.scene.json` beside the catalog
    /// (the TASK-569 package layout).
    pub fn scene_path(&self, catalog_dir: &Path, id: &str) -> PathBuf {
        let Some(level) = self.levels.iter().find(|l| l.id == id) else {
            return catalog_dir.join("scenes").join(format!("{id}.scene.json"));
        };
        match &level.scene {
            Some(scene) => {
                let path = PathBuf::from(scene);
                if path.is_absolute() {
                    path
                } else {
                    catalog_dir.join(path)
                }
            }
            None => catalog_dir.join("scenes").join(format!("{id}.scene.json")),
        }
    }

    /// Win script for headless campaign runs, by the TASK-569
    /// package convention: `scripts/<id>.win.txt` beside the
    /// catalog.
    pub fn script_path(&self, catalog_dir: &Path, id: &str) -> PathBuf {
        catalog_dir.join("scripts").join(format!("{id}.win.txt"))
    }

    /// Inspect one selected level (TASK-779): its win
    /// condition, the effective campaign destination on a win,
    /// and how `spatial_next` (the Mundo link destination from
    /// this level, when one exists) relates to it. An unknown
    /// `level_id` is a typed [`CampaignError::UnknownLevel`],
    /// distinct from the last level's legitimate `Finished`.
    pub fn inspect_level(
        &self,
        level_id: &str,
        spatial_next: Option<&str>,
    ) -> Result<LevelInspection, CampaignError> {
        let idx = self
            .index_of(level_id)
            .ok_or_else(|| CampaignError::UnknownLevel {
                level: level_id.to_string(),
            })?;
        let level = &self.levels[idx];
        let destination = match self.level_after(level_id) {
            Some(to) => CampaignDestination::Advance(to),
            None => CampaignDestination::Finished,
        };
        let divergence = match (&destination, spatial_next) {
            (CampaignDestination::Advance(to), Some(spatial)) if spatial == to => {
                SpatialDivergence::Agree
            }
            (CampaignDestination::Advance(to), Some(spatial)) => {
                SpatialDivergence::SpatialMismatch {
                    spatial: spatial.to_string(),
                    campaign: to.clone(),
                }
            }
            (CampaignDestination::Advance(_), None) => SpatialDivergence::NoSpatialLink,
            (CampaignDestination::Finished, Some(spatial)) => {
                SpatialDivergence::CampaignFinishedSpatialLink {
                    spatial: spatial.to_string(),
                }
            }
            (CampaignDestination::Finished, None) => SpatialDivergence::Agree,
        };
        Ok(LevelInspection {
            level_id: level_id.to_string(),
            level_index: idx + 1,
            level_total: self.levels.len(),
            win: level.win_condition(),
            destination,
            spatial_next: spatial_next.map(str::to_string),
            divergence,
        })
    }
}

/// One completed level's record (wins only; a defeat records
/// nothing and never erases an earlier win).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelRecord {
    pub outcome: String,
    /// Score as recorded by the driver (`"3/3"`), when known.
    pub score: Option<String>,
    pub ticks: Option<u64>,
}

/// Persisted campaign progress for one game id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CampaignProgress {
    pub game_id: String,
    pub campaign: String,
    pub completed: BTreeMap<String, LevelRecord>,
}

impl CampaignProgress {
    pub fn new(game_id: &str, campaign: &str) -> Self {
        Self {
            game_id: sanitize_game_id(game_id),
            campaign: campaign.to_string(),
            completed: BTreeMap::new(),
        }
    }

    pub fn is_completed(&self, level_id: &str) -> bool {
        self.completed
            .get(level_id)
            .map(|r| r.outcome == "win")
            .unwrap_or(false)
    }

    /// Completed count restricted to catalog levels (stale ids
    /// from an older catalog never inflate the HUD).
    pub fn completed_count(&self, catalog: &CampaignCatalog) -> usize {
        catalog
            .levels
            .iter()
            .filter(|l| self.is_completed(&l.id))
            .count()
    }

    /// First incomplete level in catalog order: where a resumed
    /// run starts. `None` when the campaign is complete.
    pub fn resume_level(&self, catalog: &CampaignCatalog) -> Option<String> {
        catalog
            .levels
            .iter()
            .find(|l| !self.is_completed(&l.id))
            .map(|l| l.id.clone())
    }

    pub fn is_campaign_complete(&self, catalog: &CampaignCatalog) -> bool {
        self.resume_level(catalog).is_none()
    }

    pub fn record_win(&mut self, level_id: &str, score: Option<String>, ticks: Option<u64>) {
        self.completed.insert(
            level_id.to_string(),
            LevelRecord {
                outcome: "win".to_string(),
                score,
                ticks,
            },
        );
    }

    /// New game: forget every completion (the caller persists).
    pub fn clear(&mut self) {
        self.completed.clear();
    }
}

/// What a finished level asks the runtime to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutcomeAction {
    /// Win applied (once): open this level next.
    Advance { to: String },
    /// Win applied (once) on the last level: campaign finished.
    Finished,
    /// Defeat: replay the same level; progress untouched.
    RetrySameLevel,
    /// This win was already applied (duplicate terminal event):
    /// nothing recorded, nothing advanced a second time.
    AlreadyApplied,
    /// Match still playing; no decision yet.
    StillPlaying,
}

/// Campaign state machine over a catalog + progress. Owns the
/// exactly-once rule: a level's win is recorded and advances
/// the chain at most once per campaign lifetime, however many
/// times the terminal outcome is re-observed.
#[derive(Debug, Clone)]
pub struct CampaignRunner {
    pub catalog: CampaignCatalog,
    pub progress: CampaignProgress,
    applied_wins: HashSet<String>,
}

impl CampaignRunner {
    /// Start from persisted progress (already-applied wins are
    /// seeded from it, so a resumed run never re-applies them).
    pub fn new(catalog: CampaignCatalog, progress: CampaignProgress) -> Self {
        let applied_wins = progress
            .completed
            .iter()
            .filter(|(_, r)| r.outcome == "win")
            .map(|(id, _)| id.clone())
            .collect();
        Self {
            catalog,
            progress,
            applied_wins,
        }
    }

    pub fn resume_level(&self) -> Option<String> {
        self.progress.resume_level(&self.catalog)
    }

    pub fn is_complete(&self) -> bool {
        self.progress.is_campaign_complete(&self.catalog)
    }

    /// Fold one level's outcome into the campaign. A win
    /// records the level and yields `Advance`/`Finished` —
    /// exactly once; re-observing the same win yields
    /// `AlreadyApplied`. A defeat yields `RetrySameLevel` and
    /// preserves all prior progress. `playing` decides nothing.
    pub fn on_outcome(
        &mut self,
        level_id: &str,
        outcome: &str,
        score: u32,
        total_pickups: u32,
        ticks: u64,
    ) -> OutcomeAction {
        match outcome {
            "playing" => OutcomeAction::StillPlaying,
            "win" => {
                if !self.applied_wins.insert(level_id.to_string()) {
                    return OutcomeAction::AlreadyApplied;
                }
                let score = (total_pickups > 0).then(|| format!("{score}/{total_pickups}"));
                self.progress.record_win(level_id, score, Some(ticks));
                match self.catalog.level_after(level_id) {
                    Some(to) => OutcomeAction::Advance { to },
                    None => OutcomeAction::Finished,
                }
            }
            _ => OutcomeAction::RetrySameLevel,
        }
    }

    /// New game: clears progress and the applied set, so the
    /// campaign can be won (and advanced) afresh.
    pub fn new_game(&mut self) {
        self.progress.clear();
        self.applied_wins.clear();
    }
}

/// Comparable HUD state (AC2): the same snapshot shape in the
/// editor Play preview and the Player window. The preview
/// publishes the outcome/score half (TASK-568); the Player
/// renders this whole line (window title + console), built
/// from the same `MatchState` fields plus campaign progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudSnapshot {
    pub level_id: String,
    /// 1-based position in the catalog (0 when unknown).
    pub level_index: usize,
    pub level_total: usize,
    pub score: u32,
    pub total_pickups: u32,
    pub outcome: String,
    pub completed: usize,
}

impl HudSnapshot {
    pub fn from_match(
        catalog: &CampaignCatalog,
        progress: &CampaignProgress,
        level_id: &str,
        score: u32,
        total_pickups: u32,
        outcome: &str,
    ) -> Self {
        Self {
            level_id: level_id.to_string(),
            level_index: catalog.index_of(level_id).map(|i| i + 1).unwrap_or(0),
            level_total: catalog.levels.len(),
            score,
            total_pickups,
            outcome: outcome.to_string(),
            completed: progress.completed_count(catalog),
        }
    }

    /// One-line rendering shared by console and window title.
    pub fn line(&self) -> String {
        format!(
            "HUD level={} ({}/{}) score={}/{} outcome={} completed={}/{}",
            self.level_id,
            self.level_index,
            self.level_total,
            self.score,
            self.total_pickups,
            self.outcome,
            self.completed,
            self.level_total,
        )
    }
}

/// Resolve the per-game save directory under an explicit base,
/// `$XDG_DATA_HOME`, or `$HOME/.local/share` (in that order),
/// always appending `bevy-2d-editor/<gameId>` so two games
/// sharing a base never share progress. `None` when no base is
/// resolvable — the caller degrades to in-memory progress.
pub fn resolve_save_dir(
    game_id: &str,
    explicit_base: Option<&Path>,
    xdg_data_home: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    let base = explicit_base
        .map(Path::to_path_buf)
        .or_else(|| xdg_data_home.map(|x| x.join(SAVE_APP_DIR)))
        .or_else(|| home.map(|h| h.join(".local/share").join(SAVE_APP_DIR)))?;
    Some(base.join(sanitize_game_id(game_id)))
}

/// [`resolve_save_dir`] over the process environment
/// (`XDG_DATA_HOME`, then `HOME`; empty values count as unset).
pub fn default_save_dir(game_id: &str, explicit_base: Option<&Path>) -> Option<PathBuf> {
    let env_dir = |key: &str| {
        std::env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    resolve_save_dir(
        game_id,
        explicit_base,
        env_dir("XDG_DATA_HOME").as_deref(),
        env_dir("HOME").as_deref(),
    )
}

/// Where a loaded progress came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveSource {
    /// No valid copy existed; started fresh.
    Fresh,
    /// The primary copy.
    Primary,
    /// The primary was unusable; the backup copy.
    Backup,
    /// A v1 (TASK-569 script) document, migrated in memory.
    MigratedV1,
}

impl SaveSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            SaveSource::Fresh => "fresh",
            SaveSource::Primary => "primary",
            SaveSource::Backup => "backup",
            SaveSource::MigratedV1 => "migrated-v1",
        }
    }
}

/// Outcome of [`LoadResult`]: the progress plus its provenance
/// and an optional degradation diagnostic for the caller to
/// announce (loading itself never fails the run).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSave {
    pub progress: CampaignProgress,
    pub source: SaveSource,
    pub diagnostic: Option<String>,
}

/// Result of a [`SaveStore::save`] attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    /// No-write mode (flag, or no resolvable directory): the
    /// caller keeps playing on in-memory progress.
    SkippedNoWrite,
}

fn save_checksum(
    game_id: &str,
    campaign: &str,
    completed: &BTreeMap<String, LevelRecord>,
) -> String {
    // FNV-1a 64 over the canonical payload: detects any edit of
    // the recorded wins, even one that keeps the JSON valid.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
    };
    feed(format!("v{SAVE_FORMAT_VERSION}|{game_id}|{campaign}|").as_bytes());
    for (id, record) in completed {
        feed(
            format!(
                "{id}={}/{}/{};",
                record.outcome,
                record.score.as_deref().unwrap_or(""),
                record.ticks.map(|t| t.to_string()).unwrap_or_default()
            )
            .as_bytes(),
        );
    }
    format!("{hash:016x}")
}

fn serialize_save(progress: &CampaignProgress) -> String {
    let mut completed = serde_json::Map::new();
    for (id, record) in &progress.completed {
        let mut entry = serde_json::Map::new();
        entry.insert(
            "outcome".to_string(),
            serde_json::Value::String(record.outcome.clone()),
        );
        if let Some(score) = &record.score {
            entry.insert(
                "score".to_string(),
                serde_json::Value::String(score.clone()),
            );
        }
        if let Some(ticks) = record.ticks {
            entry.insert("ticks".to_string(), serde_json::Value::Number(ticks.into()));
        }
        completed.insert(id.clone(), serde_json::Value::Object(entry));
    }
    let doc = serde_json::json!({
        "format_version": SAVE_FORMAT_VERSION,
        "game_id": progress.game_id,
        "campaign": progress.campaign,
        "completed": completed,
        "checksum": save_checksum(&progress.game_id, &progress.campaign, &progress.completed),
    });
    format!("{doc}\n")
}

/// Parse one save document (either copy). Returns the progress
/// and whether it was a v1 document needing migration. The
/// expected `game_id` isolates games sharing a base directory:
/// a document for another game is rejected, never adopted.
fn parse_save(
    text: &str,
    expected_game_id: &str,
    expected_campaign: &str,
) -> Result<(CampaignProgress, bool), String> {
    let doc: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let obj = doc
        .as_object()
        .ok_or_else(|| "save document is not an object".to_string())?;
    let version = obj
        .get("format_version")
        .and_then(serde_json::Value::as_u64);
    match version {
        None | Some(1) => parse_save_v1(obj, expected_game_id, expected_campaign),
        Some(v) if v == u64::from(SAVE_FORMAT_VERSION) => {
            parse_save_v2(obj, expected_game_id, expected_campaign)
        }
        Some(v) => Err(format!(
            "save format v{v} is newer than supported v{SAVE_FORMAT_VERSION}"
        )),
    }
}

fn parse_save_v2(
    obj: &serde_json::Map<String, serde_json::Value>,
    expected_game_id: &str,
    expected_campaign: &str,
) -> Result<(CampaignProgress, bool), String> {
    let game_id = obj
        .get("game_id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "v2 save without game_id".to_string())?;
    let campaign = obj
        .get("campaign")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(expected_campaign);
    let completed_obj = obj
        .get("completed")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "v2 save without a completed object".to_string())?;
    let mut completed = BTreeMap::new();
    for (id, raw) in completed_obj {
        let outcome = raw
            .get("outcome")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if outcome != "win" {
            return Err(format!("v2 save record '{id}' is not a win"));
        }
        completed.insert(
            id.clone(),
            LevelRecord {
                outcome: outcome.to_string(),
                score: raw
                    .get("score")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string),
                ticks: raw.get("ticks").and_then(serde_json::Value::as_u64),
            },
        );
    }
    if let Some(checksum) = obj.get("checksum").and_then(serde_json::Value::as_str)
        && checksum != save_checksum(game_id, campaign, &completed)
    {
        return Err("v2 save checksum mismatch (corrupt copy)".to_string());
    }
    if sanitize_game_id(game_id) != sanitize_game_id(expected_game_id) {
        return Err(format!(
            "save belongs to game '{game_id}', not '{expected_game_id}'"
        ));
    }
    let mut progress = CampaignProgress::new(expected_game_id, expected_campaign);
    progress.completed = completed;
    Ok((progress, false))
}

fn parse_save_v1(
    obj: &serde_json::Map<String, serde_json::Value>,
    expected_game_id: &str,
    expected_campaign: &str,
) -> Result<(CampaignProgress, bool), String> {
    // TASK-569 shape: {"campaign": "...", "levels": {"<id>":
    // {"completed": true, "outcome": "win", "score": "3/3",
    // "ticks": 35, "result": "RESULT ..."}}}. Only wins count;
    // a recorded defeat never becomes progress.
    let campaign = obj.get("campaign").and_then(serde_json::Value::as_str);
    if let Some(campaign) = campaign
        && campaign != expected_campaign
        && sanitize_game_id(campaign) != sanitize_game_id(expected_game_id)
    {
        return Err(format!(
            "v1 save belongs to campaign '{campaign}', not '{expected_campaign}'"
        ));
    }
    let levels = obj
        .get("levels")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| "v1 save without a levels object".to_string())?;
    let mut progress = CampaignProgress::new(expected_game_id, expected_campaign);
    for (id, raw) in levels {
        let completed = raw
            .get("completed")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let outcome = raw.get("outcome").and_then(serde_json::Value::as_str);
        if completed && outcome != Some("lose_hazard") && outcome != Some("lose_enemy") {
            progress.record_win(
                id,
                raw.get("score")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string),
                raw.get("ticks").and_then(serde_json::Value::as_u64),
            );
        }
    }
    Ok((progress, true))
}

fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp_name = format!(
        "{}.tmp-{}",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "progreso.json".to_string()),
        std::process::id()
    );
    let tmp = dir.join(tmp_name);
    let write = (|| -> Result<(), String> {
        let mut file = std::fs::File::create(&tmp)
            .map_err(|e| format!("cannot create {}: {e}", tmp.display()))?;
        file.write_all(text.as_bytes())
            .map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        file.sync_all()
            .map_err(|e| format!("cannot sync {}: {e}", tmp.display()))?;
        drop(file);
        std::fs::rename(&tmp, path).map_err(|e| format!("cannot install {}: {e}", path.display()))
    })();
    if write.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write
}

/// Per-game progress store bound to one save directory.
///
/// `no_write` (the Player's `--no-save`) degrades persistence:
/// saves are skipped, in-memory progress still advances, and
/// the caller announces it once via [`SaveStore::take_warning`].
pub struct SaveStore {
    dir: Option<PathBuf>,
    no_write: bool,
    pending_warning: Option<String>,
}

impl SaveStore {
    pub fn new(dir: Option<PathBuf>, no_write: bool) -> Self {
        Self {
            dir,
            no_write,
            pending_warning: None,
        }
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn no_write(&self) -> bool {
        self.no_write || self.dir.is_none()
    }

    /// One-shot human warning queued by the last skipped/failed
    /// save (drained by the caller to announce degradation).
    pub fn take_warning(&mut self) -> Option<String> {
        self.pending_warning.take()
    }

    /// Load the last valid copy: primary → backup → fresh.
    /// Never fails: every rejection becomes a diagnostic so a
    /// corrupt save costs progress hints, never the run.
    pub fn load(&self, expected_game_id: &str, expected_campaign: &str) -> LoadedSave {
        let fresh = |diagnostic: Option<String>| LoadedSave {
            progress: CampaignProgress::new(expected_game_id, expected_campaign),
            source: SaveSource::Fresh,
            diagnostic,
        };
        let Some(dir) = &self.dir else {
            return fresh(Some(
                "no save directory resolvable; progress is in-memory only".to_string(),
            ));
        };
        let mut failures: Vec<String> = Vec::new();
        for (path, source) in [
            (dir.join(SAVE_FILE_NAME), SaveSource::Primary),
            (dir.join(SAVE_BACKUP_FILE_NAME), SaveSource::Backup),
        ] {
            match std::fs::read_to_string(&path) {
                Ok(text) => match parse_save(&text, expected_game_id, expected_campaign) {
                    Ok((progress, migrated)) => {
                        return LoadedSave {
                            progress,
                            source: if migrated {
                                SaveSource::MigratedV1
                            } else {
                                source
                            },
                            diagnostic: (!failures.is_empty()).then(|| failures.join("; ")),
                        };
                    }
                    Err(error) => failures.push(format!("{}: {error}", path.display())),
                },
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => failures.push(format!("{}: cannot read: {error}", path.display())),
            }
        }
        fresh((!failures.is_empty()).then(|| failures.join("; ")))
    }

    /// Persist `progress` atomically, rotating the previous
    /// valid primary into the backup slot first. Failures are
    /// returned (and queued as a one-shot warning) so the
    /// caller can degrade visibly without breaking the run.
    pub fn save(&mut self, progress: &CampaignProgress) -> Result<SaveOutcome, String> {
        if self.no_write() {
            if self.pending_warning.is_none() {
                let why = if self.dir.is_none() {
                    "no save directory"
                } else {
                    "no-write mode"
                };
                self.pending_warning = Some(format!(
                    "{why}: progress kept in memory only (this run still advances)"
                ));
            }
            return Ok(SaveOutcome::SkippedNoWrite);
        }
        let dir = self.dir.clone().expect("writable store has a dir");
        let attempt = (|| -> Result<(), String> {
            std::fs::create_dir_all(&dir)
                .map_err(|e| format!("cannot create save dir {}: {e}", dir.display()))?;
            let primary = dir.join(SAVE_FILE_NAME);
            let backup = dir.join(SAVE_BACKUP_FILE_NAME);
            if let Ok(raw) = std::fs::read_to_string(&primary)
                && parse_save(&raw, &progress.game_id, &progress.campaign).is_ok()
            {
                write_atomic(&backup, &raw)?;
            }
            write_atomic(&primary, &serialize_save(progress))
        })();
        match attempt {
            Ok(()) => Ok(SaveOutcome::Saved),
            Err(error) => {
                if self.pending_warning.is_none() {
                    self.pending_warning = Some(format!(
                        "save failed ({error}); progress kept in memory only"
                    ));
                }
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("bevy2d-campaign-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn catalog() -> CampaignCatalog {
        CampaignCatalog::parse(
            r#"{"campaign":"lumi","levels":[
                {"id":"nivel-1","next":"nivel-2"},
                {"id":"nivel-2","next":"nivel-3"},
                {"id":"nivel-3","next":null}]}"#,
            None,
        )
        .unwrap()
    }

    #[test]
    fn catalog_parse_chain_and_validation() {
        let cat = catalog();
        assert_eq!(cat.game_id, "lumi");
        assert_eq!(cat.level_after("nivel-1").as_deref(), Some("nivel-2"));
        assert_eq!(
            cat.level_after("nivel-3"),
            None,
            "last level has no successor"
        );
        // Order fallback when `next` is absent.
        let ordered = CampaignCatalog::parse(
            r#"{"game_id":"x y/z","levels":[{"id":"a"},{"id":"b"}]}"#,
            None,
        )
        .unwrap();
        assert_eq!(ordered.game_id, "x-y-z");
        assert_eq!(ordered.level_after("a").as_deref(), Some("b"));
        assert_eq!(ordered.level_after("b"), None);
        // Explicit override wins and is sanitized.
        let overridden = CampaignCatalog::parse(
            r#"{"campaign":"lumi","levels":[{"id":"a"}]}"#,
            Some("Mi Juego!"),
        )
        .unwrap();
        assert_eq!(overridden.game_id, "Mi-Juego");
        // Validation: duplicates, dangling next, empty levels.
        assert!(
            CampaignCatalog::parse(r#"{"levels":[{"id":"a"},{"id":"a"}]}"#, None)
                .unwrap_err()
                .contains("duplicated")
        );
        assert!(
            CampaignCatalog::parse(r#"{"levels":[{"id":"a","next":"ghost"}]}"#, None)
                .unwrap_err()
                .contains("unknown next")
        );
        assert!(CampaignCatalog::parse(r#"{"levels":[]}"#, None).is_err());
        assert!(CampaignCatalog::parse(r#"{"campaign":"x"}"#, None).is_err());
    }

    #[test]
    fn scene_path_convention_and_explicit_override() {
        let cat = CampaignCatalog::parse(
            r#"{"campaign":"lumi","levels":[
                {"id":"nivel-1"},
                {"id":"custom","scene":"elsewhere/custom.scene.json"}]}"#,
            None,
        )
        .unwrap();
        let base = Path::new("/pkg");
        assert_eq!(
            cat.scene_path(base, "nivel-1"),
            PathBuf::from("/pkg/scenes/nivel-1.scene.json")
        );
        assert_eq!(
            cat.scene_path(base, "custom"),
            PathBuf::from("/pkg/elsewhere/custom.scene.json")
        );
        assert_eq!(
            cat.script_path(base, "nivel-1"),
            PathBuf::from("/pkg/scripts/nivel-1.win.txt")
        );
    }

    #[test]
    fn win_advances_once_defeat_preserves_and_last_finishes() {
        let mut runner = CampaignRunner::new(catalog(), CampaignProgress::new("lumi", "lumi"));
        assert_eq!(runner.resume_level().as_deref(), Some("nivel-1"));
        // Defeat first: nothing recorded, same level retried.
        assert_eq!(
            runner.on_outcome("nivel-1", "lose_hazard", 0, 3, 7),
            OutcomeAction::RetrySameLevel
        );
        assert!(!runner.progress.is_completed("nivel-1"));
        // Win advances exactly once; re-observation is a no-op.
        assert_eq!(
            runner.on_outcome("nivel-1", "win", 3, 3, 35),
            OutcomeAction::Advance {
                to: "nivel-2".to_string()
            }
        );
        assert_eq!(
            runner.on_outcome("nivel-1", "win", 3, 3, 35),
            OutcomeAction::AlreadyApplied
        );
        assert_eq!(runner.progress.completed_count(&runner.catalog), 1);
        assert_eq!(
            runner.progress.completed["nivel-1"].score.as_deref(),
            Some("3/3")
        );
        // A later defeat on nivel-2 preserves the nivel-1 win.
        assert_eq!(
            runner.on_outcome("nivel-2", "lose_enemy", 1, 3, 9),
            OutcomeAction::RetrySameLevel
        );
        assert!(runner.progress.is_completed("nivel-1"));
        assert_eq!(runner.resume_level().as_deref(), Some("nivel-2"));
        // Last level win finishes; new game resets the machine.
        runner.on_outcome("nivel-2", "win", 3, 3, 40);
        assert_eq!(
            runner.on_outcome("nivel-3", "win", 2, 2, 30),
            OutcomeAction::Finished
        );
        assert!(runner.is_complete());
        assert_eq!(runner.resume_level(), None);
        runner.new_game();
        assert!(!runner.is_complete());
        assert_eq!(runner.resume_level().as_deref(), Some("nivel-1"));
        assert_eq!(
            runner.on_outcome("nivel-1", "win", 3, 3, 35),
            OutcomeAction::Advance {
                to: "nivel-2".to_string()
            },
            "after new game the same win advances again (fresh lifetime)"
        );
    }

    #[test]
    fn resume_skips_completed_levels() {
        let mut progress = CampaignProgress::new("lumi", "lumi");
        progress.record_win("nivel-1", Some("3/3".into()), Some(35));
        progress.record_win("nivel-2", Some("3/3".into()), Some(57));
        let runner = CampaignRunner::new(catalog(), progress);
        assert_eq!(runner.resume_level().as_deref(), Some("nivel-3"));
        // Seeded applied set: re-winning nivel-1 does not re-advance.
        let mut runner = runner;
        assert_eq!(
            runner.on_outcome("nivel-1", "win", 3, 3, 35),
            OutcomeAction::AlreadyApplied
        );
        let hud = HudSnapshot::from_match(
            &runner.catalog,
            &runner.progress,
            "nivel-3",
            1,
            4,
            "playing",
        );
        assert_eq!(
            hud.line(),
            "HUD level=nivel-3 (3/3) score=1/4 outcome=playing completed=2/3"
        );
    }

    #[test]
    fn save_dir_resolution_is_per_game_and_never_cwd() {
        let explicit = Path::new("/tmp/base");
        let a = resolve_save_dir("lumi", Some(explicit), None, None).unwrap();
        let b = resolve_save_dir("otro-juego", Some(explicit), None, None).unwrap();
        assert_eq!(a, PathBuf::from("/tmp/base/lumi"));
        assert_ne!(a, b, "two games never share a save directory");
        let xdg = resolve_save_dir("lumi", None, Some(Path::new("/xdg")), Some(Path::new("/h")));
        assert_eq!(xdg.unwrap(), PathBuf::from("/xdg/bevy-2d-editor/lumi"));
        let home = resolve_save_dir("lumi", None, None, Some(Path::new("/h"))).unwrap();
        assert_eq!(home, PathBuf::from("/h/.local/share/bevy-2d-editor/lumi"));
        assert_eq!(resolve_save_dir("lumi", None, None, None), None);
        assert!(a.is_absolute());
    }

    #[test]
    fn save_load_roundtrip_and_backup_fallback_on_corruption() {
        let base = temp_dir("roundtrip");
        let dir = base.join("lumi");
        let mut store = SaveStore::new(Some(dir.clone()), false);
        let mut progress = CampaignProgress::new("lumi", "lumi");
        progress.record_win("nivel-1", Some("3/3".into()), Some(35));
        assert_eq!(store.save(&progress).unwrap(), SaveOutcome::Saved);
        progress.record_win("nivel-2", Some("3/3".into()), Some(57));
        assert_eq!(store.save(&progress).unwrap(), SaveOutcome::Saved);

        let loaded = store.load("lumi", "lumi");
        assert_eq!(loaded.source, SaveSource::Primary);
        assert!(loaded.progress.is_completed("nivel-2"));
        assert_eq!(loaded.progress.completed["nivel-1"].ticks, Some(35));

        // Corrupt the primary in a way that stays valid JSON
        // (flip a recorded tick count): the checksum must catch
        // it and recovery must come from the previous valid copy.
        let primary = dir.join(SAVE_FILE_NAME);
        let raw = std::fs::read_to_string(&primary).unwrap();
        let corrupted = raw.replace("\"ticks\":57", "\"ticks\":58");
        assert_ne!(raw, corrupted, "fixture actually corrupts a digit");
        std::fs::write(&primary, corrupted).unwrap();
        let recovered = store.load("lumi", "lumi");
        assert_eq!(recovered.source, SaveSource::Backup);
        assert!(recovered.progress.is_completed("nivel-1"));
        assert!(!recovered.progress.is_completed("nivel-2"));
        assert!(recovered.diagnostic.is_some(), "fallback is announced");

        // Truncated primary behaves the same way.
        std::fs::write(&primary, "{\"format_version\":2,\"gam").unwrap();
        let recovered = store.load("lumi", "lumi");
        assert_eq!(recovered.source, SaveSource::Backup);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn v1_script_save_migrates_to_v2() {
        let base = temp_dir("migrate");
        let dir = base.join("lumi");
        std::fs::create_dir_all(&dir).unwrap();
        // The TASK-569 runner's progreso.json shape, mid-campaign
        // with one recorded defeat that must not become progress.
        std::fs::write(
            dir.join(SAVE_FILE_NAME),
            r#"{"campaign":"lumi","levels":{
                "nivel-1":{"completed":true,"outcome":"win","score":"3/3","ticks":35,"result":"RESULT outcome=win score=3/3 ticks=35"},
                "nivel-2":{"completed":false,"outcome":"lose_hazard","score":"1/3","ticks":7}}}"#,
        )
        .unwrap();
        let mut store = SaveStore::new(Some(dir.clone()), false);
        let loaded = store.load("lumi", "lumi");
        assert_eq!(loaded.source, SaveSource::MigratedV1);
        assert!(loaded.progress.is_completed("nivel-1"));
        assert!(!loaded.progress.is_completed("nivel-2"));
        // Next save writes v2 and rotates the v1 file to backup.
        assert_eq!(store.save(&loaded.progress).unwrap(), SaveOutcome::Saved);
        let raw = std::fs::read_to_string(dir.join(SAVE_FILE_NAME)).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(doc["format_version"], 2);
        let backup = std::fs::read_to_string(dir.join(SAVE_BACKUP_FILE_NAME)).unwrap();
        assert!(
            backup.contains("\"levels\""),
            "backup keeps the v1 verbatim"
        );
        let reloaded = store.load("lumi", "lumi");
        assert_eq!(reloaded.source, SaveSource::Primary);
        assert!(reloaded.progress.is_completed("nivel-1"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn other_games_save_is_rejected_not_adopted() {
        let base = temp_dir("isolation");
        let dir = base.join("lumi");
        let mut store = SaveStore::new(Some(dir), false);
        let mut progress = CampaignProgress::new("lumi", "lumi");
        progress.record_win("nivel-1", Some("3/3".into()), Some(35));
        store.save(&progress).unwrap();
        // Same directory, another game id: the copy is refused.
        let loaded = store.load("otro-juego", "otro-juego");
        assert_eq!(loaded.source, SaveSource::Fresh);
        assert!(loaded.progress.completed.is_empty());
        assert!(loaded.diagnostic.unwrap().contains("otro-juego"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn no_write_mode_degrades_without_touching_disk() {
        let base = temp_dir("nowrite");
        let dir = base.join("lumi");
        let mut store = SaveStore::new(Some(dir.clone()), true);
        let mut runner = CampaignRunner::new(catalog(), CampaignProgress::new("lumi", "lumi"));
        let action = runner.on_outcome("nivel-1", "win", 3, 3, 35);
        assert_eq!(
            action,
            OutcomeAction::Advance {
                to: "nivel-2".to_string()
            }
        );
        assert_eq!(
            store.save(&runner.progress).unwrap(),
            SaveOutcome::SkippedNoWrite
        );
        assert!(!dir.exists(), "no-write mode creates nothing on disk");
        let warning = store.take_warning().expect("one-shot warning queued");
        assert!(warning.contains("in memory"), "warning: {warning}");
        assert!(store.take_warning().is_none(), "warning fires once");
        // Unresolvable directory degrades identically.
        let mut homeless = SaveStore::new(None, false);
        assert_eq!(
            homeless.save(&runner.progress).unwrap(),
            SaveOutcome::SkippedNoWrite
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sanitize_and_corrupt_both_copies_start_fresh() {
        assert_eq!(sanitize_game_id("  Mi Juego!  "), "Mi-Juego");
        assert_eq!(sanitize_game_id(""), "game");
        assert_eq!(sanitize_game_id("!!!"), "game");
        let base = temp_dir("corrupt");
        let dir = base.join("lumi");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(SAVE_FILE_NAME), "not json at all").unwrap();
        std::fs::write(dir.join(SAVE_BACKUP_FILE_NAME), "{\"format_version\":99}").unwrap();
        let store = SaveStore::new(Some(dir), false);
        let loaded = store.load("lumi", "lumi");
        assert_eq!(loaded.source, SaveSource::Fresh);
        assert!(loaded.diagnostic.is_some());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn save_file_names_are_distribution_denied() {
        // Mirrors doctor::game_build::is_forbidden's rules for
        // these basenames (asserted against the real denylist
        // in play-window tests, which can depend on it).
        for name in [SAVE_FILE_NAME, SAVE_BACKUP_FILE_NAME] {
            let lower = name.to_ascii_lowercase();
            assert!(
                lower == "progreso.json" || lower.contains("progress"),
                "{name} must be denied by TASK-580 rules"
            );
        }
        assert!(format!("{SAVE_FILE_NAME}.tmp-123").contains(".tmp-"));
    }

    #[test]
    fn typed_unknown_next_names_origin_and_inspection_matrix() {
        // TASK-779: a dangling successor is typed and names its
        // origin level and the bad reference.
        let err = CampaignCatalog::parse_typed(
            r#"{"campaign":"lumi","levels":[{"id":"nivel-1","next":"ghost"}]}"#,
            None,
        )
        .unwrap_err();
        assert_eq!(
            err,
            CampaignError::UnknownNext {
                level: "nivel-1".to_string(),
                next: "ghost".to_string()
            }
        );
        assert!(err.to_string().contains("nivel-1"));
        assert!(err.to_string().contains("ghost"));
        // The historical String API keeps the same wording.
        assert_eq!(
            CampaignCatalog::parse(
                r#"{"campaign":"lumi","levels":[{"id":"nivel-1","next":"ghost"}]}"#,
                None,
            )
            .unwrap_err(),
            err.to_string()
        );

        let cat = CampaignCatalog::parse(
            r#"{"campaign":"lumi","levels":[
                {"id":"nivel-1","next":"nivel-2","parameters":{"pickup_count":3}},
                {"id":"nivel-2","next":"nivel-3","parameters":{"pickup_count":0}},
                {"id":"nivel-3","next":null}]}"#,
            None,
        )
        .unwrap();
        assert_eq!(cat.levels[0].pickup_count, Some(3));
        // Agreeing spatial link.
        let ok = cat.inspect_level("nivel-1", Some("nivel-2")).unwrap();
        assert_eq!(
            ok.destination,
            CampaignDestination::Advance("nivel-2".into())
        );
        assert_eq!(ok.divergence, SpatialDivergence::Agree);
        assert!(!ok.diverges());
        assert_eq!(ok.win.expected_pickups, Some(3));
        assert!(ok.win.winnable);
        assert_eq!((ok.level_index, ok.level_total), (1, 3));
        // No spatial link while the campaign advances.
        let missing = cat.inspect_level("nivel-1", None).unwrap();
        assert_eq!(missing.divergence, SpatialDivergence::NoSpatialLink);
        // Spatial link to a different level.
        let mismatch = cat.inspect_level("nivel-1", Some("nivel-3")).unwrap();
        assert_eq!(
            mismatch.divergence,
            SpatialDivergence::SpatialMismatch {
                spatial: "nivel-3".into(),
                campaign: "nivel-2".into()
            }
        );
        // Declared zero pickups can never satisfy the runtime win.
        let zero = cat.inspect_level("nivel-2", Some("nivel-3")).unwrap();
        assert!(!zero.win.winnable);
        // Last level: finished, and a departing spatial link is
        // a divergence of its own kind.
        let last = cat.inspect_level("nivel-3", None).unwrap();
        assert_eq!(last.destination, CampaignDestination::Finished);
        assert_eq!(last.divergence, SpatialDivergence::Agree);
        let last_spatial = cat.inspect_level("nivel-3", Some("nivel-1")).unwrap();
        assert_eq!(
            last_spatial.divergence,
            SpatialDivergence::CampaignFinishedSpatialLink {
                spatial: "nivel-1".into()
            }
        );
        // Unknown selected level is typed, not "finished".
        assert_eq!(
            cat.inspect_level("ghost", None).unwrap_err(),
            CampaignError::UnknownLevel {
                level: "ghost".to_string()
            }
        );
        // Bad declared pickup count is typed with its origin.
        assert!(matches!(
            CampaignCatalog::parse_typed(
                r#"{"levels":[{"id":"a","parameters":{"pickup_count":"three"}}]}"#,
                None,
            )
            .unwrap_err(),
            CampaignError::InvalidPickupCount { level, .. } if level == "a"
        ));
    }
}
