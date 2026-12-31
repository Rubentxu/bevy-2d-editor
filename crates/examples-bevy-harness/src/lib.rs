//! Bevy 2D runtime harness that consumes editor-authored scene asset
//! JSON as a witness for the v1.0 canonical sample game (G1).
//!
//! See `docs/v1.0-stabilization-evidence-map.md` §6.1 / §7-P1 and
//! `docs/sddk/v1-g1-bevy-harness/{explore-report,spec}.md` for the
//! design rationale and scope.

pub mod bsn_generated;
pub mod collision;
pub mod components;
pub mod enemy_patrol;
pub mod headless;
pub mod jump;
pub mod loader;
pub mod movement;
pub mod observability;
pub mod offscreen;
pub mod scene_character_generated;
pub mod scene_generated;
pub mod testing;

pub use bsn_generated::{
    spawn_platformer_minimal_enemy, spawn_platformer_minimal_ground,
    spawn_platformer_minimal_pickup, spawn_platformer_minimal_player,
};
pub use collision::{PICKUP_HITBOX_HALF, PickupCollisionPlugin, pickup_collision_system};
pub use components::{
    EditorSpriteAsset, EnemyDirection, EnemyOrigin, EnemyPatrol, Goal, Hazard, Pickup,
    PlayerController, Visible,
};
pub use enemy_patrol::{EnemyPatrolPlugin, enemy_patrol_system};
pub use headless::{
    ANALYTIC_TOLERANCE, DEFAULT_TICK_DT_SECS, EntitySnapshot, HeadlessOptions, HeadlessRunner,
    POSITION_TOLERANCE, SceneSnapshot, TickInput,
};
pub use jump::{JUMP_FRAME_DT, JumpPlugin, JumpState, jump_system};
pub use loader::{
    FieldLoss, LOADER_SUPPORTED_TYPE_IDS, LossImpact, OriginId, SpawnReport,
    audit_editor_scene_json_losses, audit_scene_asset_losses, scene_asset_from_editor_scene_json,
};
pub use movement::{PlayerMovementPlugin, player_movement_system};
pub use observability::{
    CausalEvent, EventKind, EventKindFilter, EventPage, EventQuery, EvidenceProvenance,
    JumpDiagnosis, RUNTIME_PROTOCOL_VERSION, RUNTIME_STACK_VERSION, ReceiptOutcome,
    ReceiptTolerances, RunMetrics, ValidationReceipt, current_artefact_id, diagnose_jump,
    inputs_hash, metrics_for, query_event_log, scene_revision,
};
pub use offscreen::{
    CaptureReport, DEFAULT_CAPTURE_HEIGHT, DEFAULT_CAPTURE_WIDTH, MAX_CAPTURE_FRAMES,
    OffscreenOptions, OffscreenRunner, PixelRegion, ProductionAnimation,
};
pub use testing::{
    assert_airborne, assert_delta_near, assert_entity_absent, assert_entity_present,
    assert_grounded, assert_position_near, implied_velocity,
};
// TASK-190: shared-runtime construction entry points, re-exported so
// profiles built on this harness (export equivalence, offscreen)
// consume the same definitions as the headless runner and preview.
pub use gameplay_runtime::{
    GameplayComponents, MatchOutcome, MatchState, SharedGameplayPlugin, add_gameplay_plugins,
    add_manual_update_stack, apply_tick_input, insert_missing_gameplay_markers, reset_match_state,
    restore_match_state, set_manual_clock, snapshot_scene,
};

use bevy::prelude::*;
use editor_model::scene_asset::SceneAssetDocument;
use std::collections::BTreeMap;

/// Spawn every asset in `assets_by_path` into `world`. Returns the
/// total entity count across all spawned assets.
///
/// `assets_by_path` is keyed by `SceneAssetDocument.logical_path`,
/// matching the `asset_ref` values used in `SceneInstance.asset_ref`.
pub fn spawn_all_assets(
    world: &mut World,
    assets_by_path: &BTreeMap<String, SceneAssetDocument>,
) -> usize {
    let mut total = 0;
    for doc in assets_by_path.values() {
        let report = loader::spawn_scene_asset(world, doc);
        total += report.entity_count;
    }
    total
}
