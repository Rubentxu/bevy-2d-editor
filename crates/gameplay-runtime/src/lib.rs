//! Shared production gameplay simulation (TASK-190).
//!
//! One definition of the Bevy gameplay runtime — typed components,
//! systems, plugin bundle, controlled clock, per-tick inputs and
//! snapshots — consumed by every profile:
//!
//! - the **editor preview** (`editor-bevy`), which registers the same
//!   systems gated to Play mode in `start_engine` and spawns
//!   entities through [`components::GameplayComponents`],
//! - the **headless harness** (`examples-bevy-harness`), whose
//!   `HeadlessRunner` builds on [`runtime::add_gameplay_plugins`],
//!   [`runtime::apply_tick_input`], [`runtime::set_manual_clock`] and
//!   [`runtime::snapshot_scene`] with no systems of its own, and
//! - **compiled exports**, whose generated spawn code is exercised
//!   under the same bundle/clock/inputs with
//!   [`components::insert_missing_gameplay_markers`] seeding the
//!   runtime markers the generated code does not emit.
//!
//! There is deliberately no third, parallel simulator: profiles
//! differ in presentation and schedule policy only, never in
//! gameplay definitions. See [`runtime`] for tolerances and the
//! construction contract.

// TASK-392: execution vs interpretation split. The `bevy2d`
// feature (default) builds the full Bevy runtime exactly as
// before; without it, this crate exposes only the pure
// interpretation surface (replay data/validation/digests/diff/
// window planning, Lab/component data types, reachability
// planning) and compiles with no Bevy in the graph. Modules
// that exist only as Bevy systems/plugins (`enemy_patrol`,
// `movement`, `match_state` — the latter's captured-entity
// state is Bevy-typed) are gated whole; mixed modules gate
// their execution items in place.
pub mod campaign;
pub mod collision;
pub mod components;
#[cfg(feature = "bevy2d")]
pub mod enemy_patrol;
pub mod first_divergence;
pub mod jump;
pub mod lab;
#[cfg(feature = "bevy2d")]
pub mod match_state;
#[cfg(feature = "bevy2d")]
pub mod movement;
pub mod package_verification;
pub mod reachability;
pub mod replay;
pub mod runtime;

pub use campaign::{
    CampaignCatalog, CampaignDestination, CampaignError, CampaignLevel, CampaignProgress,
    CampaignRunner, HudSnapshot, LevelInspection, LevelRecord, LevelWinCondition, LoadedSave,
    OutcomeAction, SAVE_APP_DIR, SAVE_BACKUP_FILE_NAME, SAVE_FILE_NAME, SAVE_FORMAT_VERSION,
    SaveOutcome, SaveSource, SaveStore, SpatialDivergence, default_save_dir, resolve_save_dir,
    sanitize_game_id,
};
pub use collision::PICKUP_HITBOX_HALF;
#[cfg(feature = "bevy2d")]
pub use collision::{
    BURST_FRAGMENT_SIZE, BURST_FRAGMENTS, BURST_LIFE_SECS, PickupBurst, PickupCollisionPlugin,
    pickup_burst_system, pickup_collision_system,
};
#[cfg(feature = "bevy2d")]
pub use components::insert_missing_gameplay_markers;
pub use components::{
    EditorSpriteAsset, EnemyDirection, EnemyOrigin, EnemyPatrol, GameplayComponents, Goal, Hazard,
    Health, LogicBindingData, MovementAmbiguity, MovementOwner, Pickup, PlayerController, Visible,
    effective_movement_owner, is_enemy_entity_name, is_goal_entity_name, is_hazard_entity_name,
    is_pickup_entity_name, parse_enemy_patrol, parse_health, parse_player_controller,
    resolve_movement_owner,
};
#[cfg(feature = "bevy2d")]
pub use enemy_patrol::{EnemyPatrolPlugin, enemy_patrol_system};
pub use first_divergence::{
    ActorFrame, AnimationFrame, DECLARED_TOLERANCES, DivergenceVerdict, FieldTolerance,
    FirstDivergence, NotRunField, RunDeclaration, TickFrame, compare_runs, tolerance_for,
};
pub use jump::{JUMP_FRAME_DT, JumpState};
#[cfg(feature = "bevy2d")]
pub use jump::{JumpPlugin, jump_system};
pub use lab::{
    Door, ImpactTarget, Inventory, LAB_EVENT_CAPACITY, LabBehaviorDiagnostic, LabEvent,
    LabEventKind, LabRule, LabState, MovingPlatform, Projectile, RIDER_HALF, ResourcePickup,
    SUPPORT_TOLERANCE, SeekMover, ShotRequest, WaypointMover,
};
#[cfg(feature = "bevy2d")]
pub use lab::{
    LabPlugin, lab_carry_system, lab_mover_system, lab_platform_system, lab_projectile_system,
    lab_sensing_system, lab_tick_system,
};
#[cfg(feature = "bevy2d")]
pub use match_state::{
    ACTOR_OVERLAP_HALF, FALL_MARGIN_BELOW_SURFACE, InitialEntity, MatchOutcome, MatchState,
    MatchStatePlugin, match_outcome_system, reset_match_state, restore_match_state,
};
#[cfg(feature = "bevy2d")]
pub use movement::{
    MOVEMENT_FIXED_DT_SECS, MovementClock, PlayerMovementPlugin, player_movement_system,
};
pub use package_verification::{
    Aspect, AspectEvidence, AspectStatus, Checkpoint, CheckpointComparison, LevelReport,
    LevelVerificationInput, ReportCounts, SaveCheckpoint, Verdict, VerificationReport,
    compare_checkpoint_identity, compare_save_checkpoint_identity, evaluate_report,
    load_save_checkpoint,
};
#[cfg(feature = "bevy2d")]
pub use reachability::execute_route;
pub use reachability::{
    CELL_PX, ControllerConfig, ExecutionReport, GridWorld, ReachabilityError, ReachabilityParams,
    assert_no_teleport, plan_route,
};
pub use replay::{
    DEFAULT_DIVERGENCE_WINDOW_RADIUS, DivergenceReport, FirstDifference, InspectionOutcome,
    PICKUP_EFFECT_OBSERVATION_SCOPE, PackageContrast, PickupEffectObservation, PickupEffectReport,
    REFERENCE_LAB_FINGERPRINT, REPLAY_DETERMINISM_LIMITS, REPLAY_DIGEST_ALGO,
    REPLAY_FORMAT_VERSION, REPLAY_RUNTIME_VERSION, RenderWindow, RenderWindowTick, Replay,
    ReplayError, ReplayHeader, ReplayTick, ReplayVerdict, WindowStatus, WindowTick,
    reference_tick_dt, render_window,
};
#[cfg(feature = "bevy2d")]
pub use replay::{
    ReplayRecorder, build_reference_lab_app, inspect_replay, inspect_replay_with_window,
    observe_pickup_effects, verify_replay,
};
pub use runtime::{
    ANALYTIC_TOLERANCE, DEFAULT_SIMULATION_RULES_VERSION, DEFAULT_TICK_DT_SECS, EntitySnapshot,
    POSITION_TOLERANCE, SceneSnapshot, SimulationRulesVersion, TickInput,
};
#[cfg(feature = "bevy2d")]
pub use runtime::{
    NoStepAnchor, SharedGameplayPlugin, WorldStepClock, add_gameplay_plugins, add_gameplay_systems,
    add_gameplay_systems_in, add_manual_update_stack, advance_world_step_clock, apply_tick_input,
    clear_movement_inputs, init_gameplay_resources, set_manual_clock, set_world_step_tick_dt,
    snapshot_scene, world_step_tick_active,
};
