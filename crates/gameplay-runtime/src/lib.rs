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

pub mod collision;
pub mod components;
pub mod enemy_patrol;
pub mod jump;
pub mod lab;
pub mod match_state;
pub mod movement;
pub mod reachability;
pub mod replay;
pub mod runtime;

pub use collision::{PICKUP_HITBOX_HALF, PickupCollisionPlugin, pickup_collision_system};
pub use components::{
    EditorSpriteAsset, EnemyDirection, EnemyOrigin, EnemyPatrol, GameplayComponents, Goal, Hazard,
    Pickup, PlayerController, Visible, insert_missing_gameplay_markers, is_enemy_entity_name,
    is_goal_entity_name, is_hazard_entity_name, is_pickup_entity_name, parse_enemy_patrol,
    parse_player_controller,
};
pub use enemy_patrol::{EnemyPatrolPlugin, enemy_patrol_system};
pub use jump::{JUMP_FRAME_DT, JumpPlugin, JumpState, jump_system};
pub use lab::{
    Door, ImpactTarget, Inventory, LAB_EVENT_CAPACITY, LabBehaviorDiagnostic, LabEvent,
    LabEventKind, LabPlugin, LabRule, LabState, MovingPlatform, Projectile, ResourcePickup,
    RIDER_HALF, SUPPORT_TOLERANCE, SeekMover, ShotRequest, WaypointMover, lab_carry_system,
    lab_mover_system, lab_platform_system, lab_projectile_system, lab_sensing_system,
    lab_tick_system,
};
pub use match_state::{
    ACTOR_OVERLAP_HALF, InitialEntity, MatchOutcome, MatchState, MatchStatePlugin,
    match_outcome_system, reset_match_state, restore_match_state,
};
pub use movement::{PlayerMovementPlugin, player_movement_system};
pub use reachability::{
    CELL_PX, ControllerConfig, ExecutionReport, GridWorld, ReachabilityError, ReachabilityParams,
    assert_no_teleport, execute_route, plan_route,
};
pub use replay::{
    DEFAULT_DIVERGENCE_WINDOW_RADIUS, DivergenceReport, FirstDifference, InspectionOutcome,
    REFERENCE_LAB_FINGERPRINT, REPLAY_DETERMINISM_LIMITS, REPLAY_DIGEST_ALGO,
    REPLAY_FORMAT_VERSION, REPLAY_RUNTIME_VERSION, RenderWindow, RenderWindowTick, Replay,
    ReplayError, ReplayHeader, ReplayRecorder, ReplayTick, ReplayVerdict, WindowStatus, WindowTick,
    build_reference_lab_app, inspect_replay, inspect_replay_with_window, reference_tick_dt,
    render_window, verify_replay,
};
pub use runtime::{
    ANALYTIC_TOLERANCE, DEFAULT_TICK_DT_SECS, EntitySnapshot, POSITION_TOLERANCE, SceneSnapshot,
    SharedGameplayPlugin, TickInput, add_gameplay_plugins, add_gameplay_systems,
    add_manual_update_stack, apply_tick_input, init_gameplay_resources, set_manual_clock,
    snapshot_scene,
};
