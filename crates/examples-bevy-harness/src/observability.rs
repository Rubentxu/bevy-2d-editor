//! Causal observability over headless runs (TASK-178, proposal A08).
//!
//! The windowed preview exposes runtime causality through
//! `editor-bevy`'s `preview_runtime` / `preview_inspector`
//! (`PreviewMetrics`, rebuild causes, causality edges — TASK-124,
//! TASK-153) consumed by `RuntimeCausalityPanel`. That surface is
//! wasm/preview-only and is not reused here. This module is the
//! headless equivalent for agents/tests: a per-run causal event log
//! recorded by [`crate::HeadlessRunner`] from the *same* inputs and
//! snapshots the gameplay systems already produce. No event kind is
//! invented: every recorded kind is derived from a real system
//! effect observable in the before/after [`crate::SceneSnapshot`]
//! diff of a tick (movement, jump impulse, patrol step/reflection,
//! pickup despawn) or from the input the runner itself applied.
//!
//! - **Events** carry tick, run correlation id, scene revision
//!   (SHA-256 content hash, TASK-172 style) and stable entity name.
//! - **Queries** are selective and bounded (`offset` + clamped
//!   `limit`); the full stream is never required to ask a question.
//! - **Metrics** are derived from the same recorded log, so counts
//!   reconcile with queried events by construction.
//! - **Receipts** bind a validation outcome to the artefact identity
//!   (scene revision + input-sequence hash + tolerances). A receipt
//!   whose identity no longer matches is stale and must not be
//!   reused as evidence.
//!
//! ## TASK-197: provenance and environment-bound evidence
//!
//! - **Provenance is explicit.** The inputs the runner applied and
//!   the [`crate::SceneSnapshot`] states are *observed* directly.
//!   Every causal event except `InputApplied` is *inferred*: it is
//!   derived by diffing two observed snapshots of a tick, so a
//!   `JumpImpulse` event means "the observed snapshots differ in y
//!   as a jump impulse would", not "an impulse was directly
//!   observed". [`EventKind::provenance`] and
//!   [`JumpDiagnosis`] carry this labelling; no inferred event may
//!   be presented as an observed fact.
//! - **Receipts also bind artefact and environment** (TASK-197):
//!   the executable artefact that ran (SHA-256 of the current
//!   executable file, see [`current_artefact_id`]) and the runtime
//!   environment (runtime/stack version, protocol version, tick
//!   dt, tolerances, hashed input sequence). A receipt issued by
//!   another artefact or under another environment is stale and
//!   [`ValidationReceipt::verify_bound`] rejects it explicitly —
//!   never as PASS.
//! - **Verification happens in a clock context** (TASK-674):
//!   [`ValidationReceipt::verify_bound_with_context`] additionally
//!   contrasts the receipt's tick dt against the canonical
//!   duration of the [`ReceiptVerificationContext`]'s simulation
//!   rules version, and its tick/input counters against the
//!   presented input history. Receipts issued at another
//!   cadence — identical inputs, different tick — are stale
//!   under a foreign clock, never interchangeable.

use std::collections::BTreeMap;
use std::time::Duration;

use editor_model::scene_asset::SceneAssetDocument;
use gameplay_runtime::SimulationRulesVersion;
use sha2::{Digest, Sha256};

use crate::headless::{ANALYTIC_TOLERANCE, POSITION_TOLERANCE, TickInput};

/// Hard cap on recorded events per run. Beyond it, recording stops
/// and [`RunMetrics::truncated`] flags the loss instead of growing
/// memory without bound on a long run.
pub const MAX_RECORDED_EVENTS: usize = 100_000;

/// Default page size for selective queries when `limit == 0`.
pub const DEFAULT_QUERY_LIMIT: usize = 100;

/// Hard cap on one query page, whatever the caller asks for.
pub const MAX_QUERY_LIMIT: usize = 1_000;

/// Version of the persistent-SDK runtime protocol (the `protocol`
/// field of the SDK server `ping` reply, TASK-194). Bound into
/// receipts (TASK-197) so evidence issued under another protocol
/// version is stale.
pub const RUNTIME_PROTOCOL_VERSION: u32 = 1;

/// Version of this runtime stack, bound into receipts (TASK-197).
pub const RUNTIME_STACK_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Provenance of a recorded fact (TASK-197): whether it was
/// observed directly or inferred from observed states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceProvenance {
    /// Observed directly: an input the runner applied, or a
    /// snapshot state read from the world.
    Observed,
    /// Inferred: derived by diffing two observed snapshots of a
    /// tick. The underlying states are observed; the event class
    /// attribution (movement / impulse / collection / transition)
    /// is an inference and must never be reported as observed.
    Inferred,
}

impl EvidenceProvenance {
    /// Stable lowercase name used in wire responses and summaries.
    pub fn name(&self) -> &'static str {
        match self {
            EvidenceProvenance::Observed => "observed",
            EvidenceProvenance::Inferred => "inferred",
        }
    }
}

/// One causal event observed during a headless run.
#[derive(Debug, Clone, PartialEq)]
pub struct CausalEvent {
    /// Monotone sequence within the run (0-based, recording order).
    pub seq: u64,
    /// 0-based tick index at which the event was observed.
    pub tick: u64,
    /// Correlation id of the run that produced the event.
    pub run_id: String,
    /// SHA-256 hex revision of the executed scene (TASK-172 style).
    pub scene_revision: String,
    /// Stable entity name (`Name` component), when attributable.
    pub entity: Option<String>,
    pub kind: EventKind,
}

impl CausalEvent {
    /// Provenance of this event (TASK-197): see
    /// [`EventKind::provenance`].
    pub fn provenance(&self) -> EvidenceProvenance {
        self.kind.provenance()
    }
}

/// What a real system did on a tick. Variants mirror the harness
/// gameplay systems (`movement`, `jump`, `enemy_patrol`,
/// `collision`) plus the input application itself; grounded /
/// airborne are state transitions of the controlled entity derived
/// from its `y` relative to its spawn height.
#[derive(Debug, Clone, PartialEq)]
pub enum EventKind {
    /// The runner applied this `TickInput` to `ButtonInput` at the
    /// start of the tick (attributed to the controlled entity when
    /// one exists, else unassigned).
    InputApplied { left: bool, right: bool, jump: bool },
    /// Controlled entity translated along x (`player_movement_system`).
    Movement { delta_x: f32 },
    /// Controlled entity gained height (`jump_system` impulse);
    /// `resulting_y` is its y after the tick.
    JumpImpulse { delta_y: f32, resulting_y: f32 },
    /// Patrolling entity translated (`enemy_patrol_system`).
    PatrolStep { delta_x: f32, direction: f32 },
    /// Patrol direction flipped at a boundary (`EnemyDirection`).
    PatrolReflected { new_direction: f32 },
    /// A `Pickup` entity despawned (`pickup_collision_system`).
    PickupCollected,
    /// Controlled entity transitioned airborne → ground height.
    Grounded { y: f32 },
    /// Controlled entity transitioned ground → above ground height.
    Airborne { y: f32 },
}

impl EventKind {
    /// Provenance of this event class (TASK-197). `InputApplied`
    /// is observed directly (the runner applied it); every other
    /// kind is inferred from the before/after snapshot diff.
    pub fn provenance(&self) -> EvidenceProvenance {
        match self {
            EventKind::InputApplied { .. } => EvidenceProvenance::Observed,
            _ => EvidenceProvenance::Inferred,
        }
    }

    /// Discriminant usable as a query filter / metrics key.
    pub fn filter(&self) -> EventKindFilter {
        match self {
            EventKind::InputApplied { .. } => EventKindFilter::InputApplied,
            EventKind::Movement { .. } => EventKindFilter::Movement,
            EventKind::JumpImpulse { .. } => EventKindFilter::JumpImpulse,
            EventKind::PatrolStep { .. } => EventKindFilter::PatrolStep,
            EventKind::PatrolReflected { .. } => EventKindFilter::PatrolReflected,
            EventKind::PickupCollected => EventKindFilter::PickupCollected,
            EventKind::Grounded { .. } => EventKindFilter::Grounded,
            EventKind::Airborne { .. } => EventKindFilter::Airborne,
        }
    }
}

/// Payload-free event kind, for filters and metric keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EventKindFilter {
    InputApplied,
    Movement,
    JumpImpulse,
    PatrolStep,
    PatrolReflected,
    PickupCollected,
    Grounded,
    Airborne,
}

impl EventKindFilter {
    /// Stable lowercase name used in summaries and metric keys.
    pub fn name(&self) -> &'static str {
        match self {
            EventKindFilter::InputApplied => "input_applied",
            EventKindFilter::Movement => "movement",
            EventKindFilter::JumpImpulse => "jump_impulse",
            EventKindFilter::PatrolStep => "patrol_step",
            EventKindFilter::PatrolReflected => "patrol_reflected",
            EventKindFilter::PickupCollected => "pickup_collected",
            EventKindFilter::Grounded => "grounded",
            EventKindFilter::Airborne => "airborne",
        }
    }

    /// Parse a stable kind name ([`Self::name`]); `None` for
    /// unknown names (TASK-197 wire surfaces).
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "input_applied" => EventKindFilter::InputApplied,
            "movement" => EventKindFilter::Movement,
            "jump_impulse" => EventKindFilter::JumpImpulse,
            "patrol_step" => EventKindFilter::PatrolStep,
            "patrol_reflected" => EventKindFilter::PatrolReflected,
            "pickup_collected" => EventKindFilter::PickupCollected,
            "grounded" => EventKindFilter::Grounded,
            "airborne" => EventKindFilter::Airborne,
            _ => return None,
        })
    }
}

/// Selective, bounded query over a recorded event log. All present
/// filters are ANDed. `limit == 0` means [`DEFAULT_QUERY_LIMIT`];
/// any higher limit is clamped to [`MAX_QUERY_LIMIT`], so a query
/// never has to materialise the whole stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventQuery {
    /// Only events attributed to this entity name.
    pub entity: Option<String>,
    /// Only events of this kind.
    pub kind: Option<EventKindFilter>,
    /// Inclusive lower tick bound.
    pub tick_from: Option<u64>,
    /// Inclusive upper tick bound.
    pub tick_to: Option<u64>,
    /// Events to skip before the page (pagination).
    pub offset: usize,
    /// Page size; 0 = default, clamped to [`MAX_QUERY_LIMIT`].
    pub limit: usize,
}

impl EventQuery {
    /// Effective page size after defaulting/clamping.
    pub fn effective_limit(&self) -> usize {
        let limit = if self.limit == 0 {
            DEFAULT_QUERY_LIMIT
        } else {
            self.limit
        };
        limit.min(MAX_QUERY_LIMIT)
    }

    fn matches(&self, event: &CausalEvent) -> bool {
        if let Some(entity) = &self.entity {
            if event.entity.as_deref() != Some(entity.as_str()) {
                return false;
            }
        }
        if let Some(kind) = self.kind {
            if event.kind.filter() != kind {
                return false;
            }
        }
        if let Some(from) = self.tick_from {
            if event.tick < from {
                return false;
            }
        }
        if let Some(to) = self.tick_to {
            if event.tick > to {
                return false;
            }
        }
        true
    }
}

/// One bounded page of query results plus the full match count, so
/// callers can paginate without re-deriving totals.
#[derive(Debug, Clone, PartialEq)]
pub struct EventPage {
    pub events: Vec<CausalEvent>,
    /// Total events matching the filters (ignoring pagination).
    pub total_matching: usize,
    pub offset: usize,
    pub limit: usize,
}

/// Run `query` over `log`. Returns at most the effective limit of
/// events, starting at `offset`; `total_matching` counts every
/// match regardless of the page window.
pub fn query_event_log(log: &[CausalEvent], query: &EventQuery) -> EventPage {
    let limit = query.effective_limit();
    let mut total_matching = 0usize;
    let mut page = Vec::new();
    for event in log {
        if !query.matches(event) {
            continue;
        }
        let index = total_matching;
        total_matching += 1;
        if index >= query.offset && page.len() < limit {
            page.push(event.clone());
        }
    }
    EventPage {
        events: page,
        total_matching,
        offset: query.offset,
        limit,
    }
}

/// Counters derived from one recorded run log. Every field is a
/// pure function of the log (plus the tick/input counters the
/// runner keeps), so metrics reconcile with queried events.
#[derive(Debug, Clone, PartialEq)]
pub struct RunMetrics {
    pub run_id: String,
    pub scene_revision: String,
    /// Ticks executed by the runner (`App::update` calls post-spawn).
    pub ticks_executed: u64,
    /// Inputs applied (one per tick).
    pub inputs_applied: u64,
    /// Recorded events in the log.
    pub total_events: usize,
    /// Events per kind, keyed by [`EventKindFilter::name`].
    pub events_by_kind: BTreeMap<String, usize>,
    /// Entities despawned during the run (pickup collections).
    pub entities_despawned: usize,
    /// True when recording hit [`MAX_RECORDED_EVENTS`] and stopped.
    pub truncated: bool,
}

/// Derive [`RunMetrics`] from a recorded log and its counters.
pub fn metrics_for(
    log: &[CausalEvent],
    run_id: &str,
    scene_revision: &str,
    ticks_executed: u64,
    inputs_applied: u64,
    truncated: bool,
) -> RunMetrics {
    let mut events_by_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut entities_despawned = 0usize;
    for event in log {
        *events_by_kind
            .entry(event.kind.filter().name().to_string())
            .or_insert(0) += 1;
        if event.kind.filter() == EventKindFilter::PickupCollected {
            entities_despawned += 1;
        }
    }
    RunMetrics {
        run_id: run_id.to_string(),
        scene_revision: scene_revision.to_string(),
        ticks_executed,
        inputs_applied,
        total_events: log.len(),
        events_by_kind,
        entities_despawned,
        truncated,
    }
}

/// Scene revision: SHA-256 hex of the canonical bytes of every
/// asset (logical path + serialized document, map order). Same
/// algorithm as `editor_application::content_revision` (TASK-172) —
/// a content hash, so any scene edit changes the revision and
/// identifies the executed artefact unambiguously.
pub fn scene_revision(assets_by_path: &BTreeMap<String, SceneAssetDocument>) -> String {
    let mut hasher = Sha256::new();
    for (path, doc) in assets_by_path {
        hasher.update(path.as_bytes());
        hasher.update(b"\0");
        let bytes = serde_json::to_vec(doc).expect("scene document serializes");
        hasher.update(bytes);
        hasher.update(b"\0");
    }
    hex::encode(hasher.finalize())
}

/// Hash of an input sequence: SHA-256 hex over one byte per tick
/// (bit0=left, bit1=right, bit2=jump) plus the tick count frame.
/// Two runs share an inputs hash only if every tick's input matches.
pub fn inputs_hash(inputs: &[TickInput]) -> String {
    let mut hasher = Sha256::new();
    hasher.update((inputs.len() as u64).to_le_bytes());
    for input in inputs {
        let byte = (input.left as u8) | ((input.right as u8) << 1) | ((input.jump as u8) << 2);
        hasher.update([byte]);
    }
    hex::encode(hasher.finalize())
}

/// Stage-by-stage diagnosis of a jump attempt at one tick. Each
/// stage is independently observed or missing, so a failed jump
/// names the stage that broke instead of a bare "failed".
#[derive(Debug, Clone, PartialEq)]
pub struct JumpDiagnosis {
    /// An `InputApplied` with `jump = true` was recorded at the tick.
    /// The input itself is an observed fact (see
    /// [`Self::input_provenance`]).
    pub input_observed: bool,
    /// A `JumpImpulse` event for the entity was recorded at the
    /// tick. Despite the field name (kept for TASK-178 callers),
    /// this is an *inferred* event: the observed snapshots differ
    /// in y as a jump impulse would (see
    /// [`Self::impulse_provenance`]).
    pub impulse_observed: bool,
    /// An inferred airborne fact was recorded at/after the tick:
    /// an `Airborne` transition, or a `JumpImpulse` whose resulting
    /// height is above `ground_y`. Inferred, like the impulse.
    pub airborne_observed: bool,
    /// Provenance of the input stage: always
    /// [`EvidenceProvenance::Observed`].
    pub input_provenance: EvidenceProvenance,
    /// Provenance of the impulse stage: always
    /// [`EvidenceProvenance::Inferred`] (TASK-197).
    pub impulse_provenance: EvidenceProvenance,
    /// Provenance of the airborne stage: always
    /// [`EvidenceProvenance::Inferred`] (TASK-197).
    pub airborne_provenance: EvidenceProvenance,
    /// Name of the first missing stage (`"input"`, `"impulse"`,
    /// `"airborne"`), or `None` when every stage was observed.
    pub first_missing_stage: Option<&'static str>,
    /// Human-readable stage summary for assertions/reports.
    pub summary: String,
}

/// Diagnose the jump attempt recorded at `tick` for `entity`
/// (ground height `ground_y`) from an event log (typically a
/// queried page or the runner's log via its `diagnose_jump`).
pub fn diagnose_jump(log: &[CausalEvent], tick: u64, entity: &str, ground_y: f32) -> JumpDiagnosis {
    let mut input_observed = false;
    let mut impulse_observed = false;
    let mut airborne_observed = false;
    for event in log {
        if event.tick != tick || event.entity.as_deref() != Some(entity) {
            continue;
        }
        match &event.kind {
            EventKind::InputApplied { jump: true, .. } => input_observed = true,
            EventKind::JumpImpulse { resulting_y, .. } => {
                impulse_observed = true;
                if *resulting_y > ground_y + POSITION_TOLERANCE {
                    airborne_observed = true;
                }
            }
            EventKind::Airborne { .. } => airborne_observed = true,
            _ => {}
        }
    }
    let first_missing_stage = if !input_observed {
        Some("input")
    } else if !impulse_observed {
        Some("impulse")
    } else if !airborne_observed {
        Some("airborne")
    } else {
        None
    };
    let input_provenance = EvidenceProvenance::Observed;
    let impulse_provenance = EvidenceProvenance::Inferred;
    let airborne_provenance = EvidenceProvenance::Inferred;
    let stage = |ok: bool, name: &str, prov: EvidenceProvenance| {
        format!(
            "{name}={}({})",
            if ok { "present" } else { "MISSING" },
            prov.name()
        )
    };
    let summary = format!(
        "jump diagnosis for '{entity}' at tick {tick}: {} | {} | {}; first missing stage: {}",
        stage(input_observed, "input", input_provenance),
        stage(impulse_observed, "impulse", impulse_provenance),
        stage(airborne_observed, "airborne", airborne_provenance),
        first_missing_stage.unwrap_or("none")
    );
    JumpDiagnosis {
        input_observed,
        impulse_observed,
        airborne_observed,
        input_provenance,
        impulse_provenance,
        airborne_provenance,
        first_missing_stage,
        summary,
    }
}

/// Tolerances bound into a validation receipt, so evidence issued
/// under one tolerance regime is not silently reused under another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReceiptTolerances {
    pub position: f32,
    pub analytic: f32,
}

impl Default for ReceiptTolerances {
    fn default() -> Self {
        Self {
            position: POSITION_TOLERANCE,
            analytic: ANALYTIC_TOLERANCE,
        }
    }
}

/// Outcome recorded in a validation receipt.
#[derive(Debug, Clone, PartialEq)]
pub enum ReceiptOutcome {
    Passed,
    /// Validation failed; payload names the failing stage/entity.
    Failed(String),
}

/// Identity of the executable artefact that ran, derived on this
/// machine (TASK-197): SHA-256 hex of the current executable file
/// (`std::env::current_exe`), computed once per process. If the
/// executable cannot be read, the identity is the explicit string
/// `unavailable:<reason>` — declared, never fabricated. Binaries
/// are identical across rebuilds only when their bytes are, so
/// this binds evidence to the artefact that actually executed,
/// not to a version label.
pub fn current_artefact_id() -> String {
    use std::sync::OnceLock;
    static ARTEFACT: OnceLock<String> = OnceLock::new();
    ARTEFACT
        .get_or_init(|| {
            let exe = std::env::current_exe();
            match exe {
                Ok(path) => match std::fs::read(&path) {
                    Ok(bytes) => hex::encode(Sha256::digest(&bytes)),
                    Err(error) => format!("unavailable:cannot-read-current-exe:{error}"),
                },
                Err(error) => format!("unavailable:no-current-exe:{error}"),
            }
        })
        .clone()
}

/// Reusable validation evidence bound to an artefact identity:
/// scene revision + input-sequence hash + tolerances + metrics of
/// the run that produced it. Reuse is only valid while the identity
/// still matches the artefact about to be trusted.
///
/// TASK-197 extends the binding with the executable artefact
/// (`artefact_id`, see [`current_artefact_id`]) and the runtime
/// environment (`runtime_version` + `protocol_version`; tick dt,
/// tolerances and the hashed input sequence were already bound).
#[derive(Debug, Clone, PartialEq)]
pub struct ValidationReceipt {
    pub run_id: String,
    pub scene_revision: String,
    pub inputs_hash: String,
    /// SHA-256 of the executable that produced this evidence, or
    /// an explicit `unavailable:<reason>` (TASK-197).
    pub artefact_id: String,
    /// Runtime stack version under which the run executed
    /// ([`RUNTIME_STACK_VERSION`], TASK-197).
    pub runtime_version: String,
    /// Persistent-SDK runtime protocol version
    /// ([`RUNTIME_PROTOCOL_VERSION`], TASK-197).
    pub protocol_version: u32,
    pub tick_dt_secs: f32,
    pub tolerances: ReceiptTolerances,
    pub ticks_executed: u64,
    pub metrics: RunMetrics,
    pub outcome: ReceiptOutcome,
}

/// TASK-674: the clock a receipt is verified under — a
/// simulation rules version plus its canonical tick duration.
/// The duration is always derived from the version
/// ([`SimulationRulesVersion::tick_dt`]), never supplied
/// separately, so a context cannot pair a version with a
/// foreign cadence. Callers contrast `tick_dt` against the
/// live runner's tick before trusting a verdict under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceiptVerificationContext {
    pub simulation_rules_version: SimulationRulesVersion,
    pub tick_dt: Duration,
}

impl ReceiptVerificationContext {
    /// Context for `simulation_rules_version` at its canonical
    /// tick duration.
    pub fn new(simulation_rules_version: SimulationRulesVersion) -> Self {
        Self {
            tick_dt: simulation_rules_version.tick_dt(),
            simulation_rules_version,
        }
    }

    /// Context for an exact tick duration, when it is the
    /// canonical duration of a supported version. Non-canonical
    /// durations have no context: they cannot accredit receipts
    /// issued under a declared rules version.
    pub fn from_tick_dt(tick_dt: Duration) -> Option<Self> {
        SimulationRulesVersion::from_tick_dt(tick_dt).map(Self::new)
    }
}

impl ValidationReceipt {
    /// Verify this receipt still describes `scene_revision` fed
    /// with `inputs` under `tolerances`. Any mismatch is an
    /// explicit stale-evidence rejection (never a PASS): the error
    /// names which identity component diverged.
    pub fn verify(
        &self,
        scene_revision: &str,
        inputs: &[TickInput],
        tolerances: ReceiptTolerances,
    ) -> Result<(), String> {
        if self.scene_revision != scene_revision {
            return Err(format!(
                "stale receipt: scene revision mismatch \
                 (receipt {}, current {scene_revision}); \
                 evidence from another scene revision must not be reused",
                self.scene_revision
            ));
        }
        let current_inputs_hash = inputs_hash(inputs);
        if self.inputs_hash != current_inputs_hash {
            return Err(format!(
                "stale receipt: inputs hash mismatch \
                 (receipt {}, current {current_inputs_hash}); \
                 evidence from another input sequence must not be reused",
                self.inputs_hash
            ));
        }
        if self.tolerances != tolerances {
            return Err(format!(
                "stale receipt: tolerances mismatch \
                 (receipt {:?}, current {:?}); \
                 evidence issued under other tolerances must not be reused",
                self.tolerances, tolerances
            ));
        }
        Ok(())
    }

    /// Full TASK-197 verification: [`Self::verify`] plus the
    /// executable artefact and the runtime environment. Any
    /// mismatch — scene revision, input sequence, tolerances,
    /// artefact, runtime version or protocol version — is an
    /// explicit stale rejection, never a PASS.
    #[allow(clippy::too_many_arguments)]
    pub fn verify_bound(
        &self,
        scene_revision: &str,
        inputs: &[TickInput],
        tolerances: ReceiptTolerances,
        artefact_id: &str,
        runtime_version: &str,
        protocol_version: u32,
    ) -> Result<(), String> {
        self.verify(scene_revision, inputs, tolerances)?;
        if self.artefact_id != artefact_id {
            return Err(format!(
                "stale receipt: artefact mismatch \
                 (receipt {}, current {artefact_id}); \
                 evidence from another executable artefact must not be reused",
                self.artefact_id
            ));
        }
        if self.runtime_version != runtime_version {
            return Err(format!(
                "stale receipt: runtime version mismatch \
                 (receipt {}, current {runtime_version}); \
                 evidence from another runtime environment must not be reused",
                self.runtime_version
            ));
        }
        if self.protocol_version != protocol_version {
            return Err(format!(
                "stale receipt: protocol version mismatch \
                 (receipt {}, current {protocol_version}); \
                 evidence from another runtime environment must not be reused",
                self.protocol_version
            ));
        }
        Ok(())
    }

    /// TASK-674: [`Self::verify_bound`] under a verification
    /// clock context. Before the bound-identity checks, the
    /// receipt's tick dt is contrasted against the context's
    /// canonical duration — a receipt issued at another
    /// cadence is stale even over an identical input sequence
    /// — and its tick/input counters are contrasted against
    /// the presented input history (`inputs.len()`, one input
    /// per executed tick). Any mismatch is an explicit stale
    /// rejection naming the diverged component, never a PASS.
    #[allow(clippy::too_many_arguments)]
    pub fn verify_bound_with_context(
        &self,
        scene_revision: &str,
        inputs: &[TickInput],
        tolerances: ReceiptTolerances,
        artefact_id: &str,
        runtime_version: &str,
        protocol_version: u32,
        context: &ReceiptVerificationContext,
    ) -> Result<(), String> {
        let canonical_secs = context.tick_dt.as_secs_f32();
        if self.tick_dt_secs != canonical_secs {
            return Err(format!(
                "stale receipt: tick dt mismatch \
                 (receipt {}s, current {canonical_secs}s canonical for {}); \
                 evidence issued at another cadence must not be reused",
                self.tick_dt_secs,
                context.simulation_rules_version.id()
            ));
        }
        let history_inputs = inputs.len() as u64;
        if self.ticks_executed != history_inputs {
            return Err(format!(
                "stale receipt: ticks counter mismatch \
                 (receipt ticks_executed {}, history {history_inputs}); \
                 evidence whose counters do not match its input history must not be reused",
                self.ticks_executed
            ));
        }
        if self.metrics.ticks_executed != history_inputs {
            return Err(format!(
                "stale receipt: ticks counter mismatch \
                 (receipt metrics.ticks_executed {}, history {history_inputs}); \
                 evidence whose counters do not match its input history must not be reused",
                self.metrics.ticks_executed
            ));
        }
        if self.metrics.inputs_applied != history_inputs {
            return Err(format!(
                "stale receipt: inputs counter mismatch \
                 (receipt inputs_applied {}, history {history_inputs}); \
                 evidence whose counters do not match its input history must not be reused",
                self.metrics.inputs_applied
            ));
        }
        self.verify_bound(
            scene_revision,
            inputs,
            tolerances,
            artefact_id,
            runtime_version,
            protocol_version,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(seq: u64, tick: u64, entity: Option<&str>, kind: EventKind) -> CausalEvent {
        CausalEvent {
            seq,
            tick,
            run_id: "run-test".to_string(),
            scene_revision: "rev-test".to_string(),
            entity: entity.map(str::to_string),
            kind,
        }
    }

    fn sample_log() -> Vec<CausalEvent> {
        vec![
            event(
                0,
                0,
                Some("Player"),
                EventKind::InputApplied {
                    left: false,
                    right: true,
                    jump: false,
                },
            ),
            event(1, 0, Some("Player"), EventKind::Movement { delta_x: 20.0 }),
            event(
                2,
                0,
                Some("Enemy"),
                EventKind::PatrolStep {
                    delta_x: 6.0,
                    direction: 1.0,
                },
            ),
            event(
                3,
                1,
                Some("Player"),
                EventKind::InputApplied {
                    left: false,
                    right: false,
                    jump: true,
                },
            ),
            event(
                4,
                1,
                Some("Player"),
                EventKind::JumpImpulse {
                    delta_y: 40.0,
                    resulting_y: 40.0,
                },
            ),
            event(5, 1, Some("Player"), EventKind::Airborne { y: 40.0 }),
            event(6, 1, Some("Pickup"), EventKind::PickupCollected),
            event(
                7,
                2,
                Some("Enemy"),
                EventKind::PatrolReflected {
                    new_direction: -1.0,
                },
            ),
            event(
                8,
                2,
                Some("Enemy"),
                EventKind::PatrolStep {
                    delta_x: -6.0,
                    direction: -1.0,
                },
            ),
        ]
    }

    #[test]
    fn query_filters_and_paginates_within_bounds() {
        let log = sample_log();
        let page = query_event_log(
            &log,
            &EventQuery {
                entity: Some("Enemy".to_string()),
                kind: Some(EventKindFilter::PatrolStep),
                ..Default::default()
            },
        );
        assert_eq!(page.total_matching, 2);
        assert_eq!(page.events.len(), 2);

        // Pagination: second page of one, total still counts all.
        let page2 = query_event_log(
            &log,
            &EventQuery {
                entity: Some("Enemy".to_string()),
                kind: Some(EventKindFilter::PatrolStep),
                offset: 1,
                limit: 1,
                ..Default::default()
            },
        );
        assert_eq!(page2.total_matching, 2);
        assert_eq!(page2.events.len(), 1);
        assert_eq!(page2.events[0].seq, 8);

        // Tick range is inclusive on both ends.
        let ranged = query_event_log(
            &log,
            &EventQuery {
                tick_from: Some(1),
                tick_to: Some(1),
                ..Default::default()
            },
        );
        assert_eq!(ranged.total_matching, 4); // seq 3..=6 are all at tick 1

        // Oversized limits clamp instead of dumping the stream.
        let clamped = query_event_log(
            &log,
            &EventQuery {
                limit: usize::MAX,
                ..Default::default()
            },
        );
        assert_eq!(clamped.limit, MAX_QUERY_LIMIT);
        assert!(clamped.events.len() <= MAX_QUERY_LIMIT);
    }

    #[test]
    fn metrics_reconcile_with_queried_events() {
        let log = sample_log();
        let metrics = metrics_for(&log, "run-test", "rev-test", 3, 3, false);
        assert_eq!(metrics.total_events, log.len());
        assert_eq!(metrics.entities_despawned, 1);
        for kind in [
            EventKindFilter::InputApplied,
            EventKindFilter::Movement,
            EventKindFilter::JumpImpulse,
            EventKindFilter::PatrolStep,
            EventKindFilter::PatrolReflected,
            EventKindFilter::PickupCollected,
            EventKindFilter::Airborne,
        ] {
            let queried = query_event_log(
                &log,
                &EventQuery {
                    kind: Some(kind),
                    limit: MAX_QUERY_LIMIT,
                    ..Default::default()
                },
            );
            assert_eq!(
                metrics
                    .events_by_kind
                    .get(kind.name())
                    .copied()
                    .unwrap_or(0),
                queried.total_matching,
                "metric for {} must equal queried events",
                kind.name()
            );
        }
    }

    #[test]
    fn jump_diagnosis_names_each_stage() {
        let log = sample_log();
        // Full success at tick 1.
        let ok = diagnose_jump(&log, 1, "Player", 0.0);
        assert!(ok.input_observed && ok.impulse_observed && ok.airborne_observed);
        assert_eq!(ok.first_missing_stage, None);
        // No jump input at tick 0 (only RIGHT): first missing = input.
        let no_input = diagnose_jump(&log, 0, "Player", 0.0);
        assert!(!no_input.input_observed);
        assert_eq!(no_input.first_missing_stage, Some("input"));
        assert!(
            no_input.summary.contains("input=MISSING"),
            "{}",
            no_input.summary
        );
        // Input present, impulse absent (log without the jump events).
        let truncated: Vec<_> = log
            .iter()
            .filter(|e| e.seq != 4 && e.seq != 5)
            .cloned()
            .collect();
        let no_impulse = diagnose_jump(&truncated, 1, "Player", 0.0);
        assert!(no_impulse.input_observed && !no_impulse.impulse_observed);
        assert_eq!(no_impulse.first_missing_stage, Some("impulse"));
        assert!(
            no_impulse.summary.contains("impulse=MISSING"),
            "{}",
            no_impulse.summary
        );
    }

    #[test]
    fn inputs_hash_is_sensitive_to_sequence() {
        let a = [TickInput::NONE, TickInput::RIGHT, TickInput::JUMP];
        let b = [TickInput::NONE, TickInput::RIGHT, TickInput::NONE];
        assert_eq!(inputs_hash(&a), inputs_hash(&a));
        assert_ne!(inputs_hash(&a), inputs_hash(&b));
        assert_ne!(inputs_hash(&a), inputs_hash(&a[..2]));
    }

    #[test]
    fn receipt_rejects_stale_identity() {
        let inputs = [TickInput::RIGHT, TickInput::JUMP];
        let receipt = ValidationReceipt {
            run_id: "run-test".to_string(),
            scene_revision: "rev-a".to_string(),
            inputs_hash: inputs_hash(&inputs),
            artefact_id: "artefact-a".to_string(),
            runtime_version: RUNTIME_STACK_VERSION.to_string(),
            protocol_version: RUNTIME_PROTOCOL_VERSION,
            tick_dt_secs: 0.1,
            tolerances: ReceiptTolerances::default(),
            ticks_executed: 2,
            metrics: metrics_for(&[], "run-test", "rev-a", 2, 2, false),
            outcome: ReceiptOutcome::Passed,
        };
        // Fresh identity verifies.
        assert!(
            receipt
                .verify("rev-a", &inputs, ReceiptTolerances::default())
                .is_ok()
        );
        // Another scene revision: explicit stale rejection, not PASS.
        let err = receipt
            .verify("rev-b", &inputs, ReceiptTolerances::default())
            .unwrap_err();
        assert!(
            err.contains("stale") && err.contains("scene revision"),
            "{err}"
        );
        // Another input sequence: stale rejection.
        let err = receipt
            .verify("rev-a", &[TickInput::NONE], ReceiptTolerances::default())
            .unwrap_err();
        assert!(err.contains("stale") && err.contains("inputs"), "{err}");
        // Another tolerance regime: stale rejection.
        let other = ReceiptTolerances {
            position: 1.0,
            analytic: 0.5,
        };
        let err = receipt.verify("rev-a", &inputs, other).unwrap_err();
        assert!(err.contains("stale") && err.contains("tolerances"), "{err}");
    }

    #[test]
    fn provenance_marks_only_input_applied_observed() {
        let log = sample_log();
        for event in &log {
            match &event.kind {
                EventKind::InputApplied { .. } => {
                    assert_eq!(event.provenance(), EvidenceProvenance::Observed);
                }
                _ => assert_eq!(
                    event.provenance(),
                    EvidenceProvenance::Inferred,
                    "{event:?}"
                ),
            }
        }
        // Every filter name round-trips through parse.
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
            assert_eq!(EventKindFilter::parse(kind.name()), Some(kind));
        }
        assert_eq!(EventKindFilter::parse("bogus"), None);
    }

    #[test]
    fn jump_diagnosis_labels_stage_provenance() {
        let ok = diagnose_jump(&sample_log(), 1, "Player", 0.0);
        assert_eq!(ok.input_provenance, EvidenceProvenance::Observed);
        assert_eq!(ok.impulse_provenance, EvidenceProvenance::Inferred);
        assert_eq!(ok.airborne_provenance, EvidenceProvenance::Inferred);
        assert!(
            ok.summary.contains("impulse=present(inferred)"),
            "{}",
            ok.summary
        );
        assert!(
            ok.summary.contains("input=present(observed)"),
            "{}",
            ok.summary
        );
    }

    #[test]
    fn receipt_verify_bound_rejects_other_artefact_and_environment() {
        let inputs = [TickInput::RIGHT];
        let receipt = ValidationReceipt {
            run_id: "run-test".to_string(),
            scene_revision: "rev-a".to_string(),
            inputs_hash: inputs_hash(&inputs),
            artefact_id: "artefact-a".to_string(),
            runtime_version: "0.1.0".to_string(),
            protocol_version: 1,
            tick_dt_secs: 0.1,
            tolerances: ReceiptTolerances::default(),
            ticks_executed: 1,
            metrics: metrics_for(&[], "run-test", "rev-a", 1, 1, false),
            outcome: ReceiptOutcome::Passed,
        };
        receipt
            .verify_bound(
                "rev-a",
                &inputs,
                ReceiptTolerances::default(),
                "artefact-a",
                "0.1.0",
                1,
            )
            .expect("bound identity verifies");
        let err = receipt
            .verify_bound(
                "rev-a",
                &inputs,
                ReceiptTolerances::default(),
                "artefact-b",
                "0.1.0",
                1,
            )
            .unwrap_err();
        assert!(err.contains("stale") && err.contains("artefact"), "{err}");
        let err = receipt
            .verify_bound(
                "rev-a",
                &inputs,
                ReceiptTolerances::default(),
                "artefact-a",
                "9.9.9",
                1,
            )
            .unwrap_err();
        assert!(
            err.contains("stale") && err.contains("runtime version"),
            "{err}"
        );
        let err = receipt
            .verify_bound(
                "rev-a",
                &inputs,
                ReceiptTolerances::default(),
                "artefact-a",
                "0.1.0",
                2,
            )
            .unwrap_err();
        assert!(
            err.contains("stale") && err.contains("protocol version"),
            "{err}"
        );
    }

    #[test]
    fn receipt_verify_bound_with_context_binds_clock_and_counters() {
        let inputs = [TickInput::RIGHT, TickInput::NONE];
        let mut receipt = ValidationReceipt {
            run_id: "run-test".to_string(),
            scene_revision: "rev-a".to_string(),
            inputs_hash: inputs_hash(&inputs),
            artefact_id: "artefact-a".to_string(),
            runtime_version: "0.1.0".to_string(),
            protocol_version: 1,
            tick_dt_secs: SimulationRulesVersion::Historical10Hz.tick_dt_secs(),
            tolerances: ReceiptTolerances::default(),
            ticks_executed: 2,
            metrics: metrics_for(&[], "run-test", "rev-a", 2, 2, false),
            outcome: ReceiptOutcome::Passed,
        };
        let historical = ReceiptVerificationContext::new(SimulationRulesVersion::Historical10Hz);
        receipt
            .verify_bound_with_context(
                "rev-a",
                &inputs,
                ReceiptTolerances::default(),
                "artefact-a",
                "0.1.0",
                1,
                &historical,
            )
            .expect("own cadence verifies under its context");
        // Same inputs, foreign cadence: stale on the tick dt.
        let current = ReceiptVerificationContext::new(SimulationRulesVersion::Current60Hz);
        let err = receipt
            .verify_bound_with_context(
                "rev-a",
                &inputs,
                ReceiptTolerances::default(),
                "artefact-a",
                "0.1.0",
                1,
                &current,
            )
            .unwrap_err();
        assert!(err.contains("stale") && err.contains("tick dt"), "{err}");
        // Counter diverging from the input history: stale.
        receipt.metrics.inputs_applied = 99;
        let err = receipt
            .verify_bound_with_context(
                "rev-a",
                &inputs,
                ReceiptTolerances::default(),
                "artefact-a",
                "0.1.0",
                1,
                &historical,
            )
            .unwrap_err();
        assert!(
            err.contains("stale") && err.contains("counter mismatch"),
            "{err}"
        );
        // The context carries only canonical durations.
        assert_eq!(
            ReceiptVerificationContext::from_tick_dt(Duration::from_secs_f32(0.05)),
            None
        );
        assert_eq!(
            ReceiptVerificationContext::from_tick_dt(SimulationRulesVersion::Current60Hz.tick_dt()),
            Some(current)
        );
    }
}
