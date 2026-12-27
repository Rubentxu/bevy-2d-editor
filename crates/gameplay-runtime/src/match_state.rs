//! Match state: score, win/lose and restart (TASK-203).
//!
//! Before TASK-203 the shared runtime shipped movement, jump,
//! patrol and pickup despawn only; win/lose/score/restart lived in
//! the Forest Adventure *test* driver (`ForestDriver` in
//! `crates/editor-application/tests/forest_adventure.rs`, DEFECTS.md
//! D2/D3). They now live here, in the production bundle every
//! profile consumes, evaluated over the real simulated state each
//! tick:
//!
//! - **Score** — pickups collected so far (`total_pickups` minus
//!   the pickups still alive in the world). Counting by component
//!   query (not by snapshot key) keeps the count exact even though
//!   same-named pickups collapse in the name-keyed `SceneSnapshot`
//!   (DEFECTS.md D6).
//! - **Lose** — player overlap with a [`Hazard`] entity
//!   (`LoseHazard`) or with a patrolling enemy (`LoseEnemy`).
//! - **Win** — player overlap with a [`Goal`] entity once every
//!   pickup is collected (`total_pickups > 0` and none remain).
//! - **Restart** — [`restore_match_state`] respawns the captured
//!   initial entity set and zeroes score/tick/outcome (the test's
//!   old "fresh runner" workaround is now a product operation).
//!
//! ## Ordering and observable ticks
//!
//! [`match_outcome_system`] is registered (in
//! [`crate::runtime::add_gameplay_systems`]) explicitly *after*
//! movement, jump, patrol and pickup collision: overlaps see
//! post-move positions, and the pickup count sees this tick's
//! despawns already flushed. The existing four systems keep their
//! relative registration untouched, which preserves the TASK-201
//! playthrough's observable ticks exactly (core pickup despawn
//! observed at ticks 4/11/19, WIN at tick 21, hazard LOSE at
//! tick 7, enemy LOSE at tick 35) — see the module docs of
//! `crates/editor-application/tests/forest_adventure.rs`.
//!
//! The outcome is observational: it never freezes movement (the
//! differential contract's position comparisons are unaffected);
//! *drivers* (headless runner consumers, the `play-scene` binary,
//! the SDK server) stop feeding ticks once it is terminal.
//!
//! ## Restart capture
//!
//! [`reset_match_state`] must run once after spawning a session's
//! entities: it captures every named entity's simulation-relevant
//! components (transform, sprite/anchor/asset, visible, gameplay
//! components and markers) as the initial state and counts the
//! pickups. [`restore_match_state`] despawns every named entity
//! and respawns the capture. Session worlds whose named entities
//! are the match (headless runner, `play-scene`) satisfy this by
//! construction; the editor preview resets on Play enter and
//! respawns the authored world on Stop (TASK-571), publishing the
//! outcome/score tuple to the HUD metrics.

use bevy::prelude::*;
use bevy::sprite::Anchor;

use crate::components::{
    EditorSpriteAsset, EnemyDirection, EnemyPatrol, Goal, Hazard, Pickup, PlayerController, Visible,
};

/// Overlap half-extent (px) for player-vs-hazard/enemy/goal contact:
/// the 32 px actors' sprite half-extent, the rule the TASK-201
/// driver evaluated per tick (|dx| < 32 ∧ |dy| < 32), now a product
/// system (DEFECTS.md D3).
pub const ACTOR_OVERLAP_HALF: f32 = 32.0;

/// Terminal/non-terminal result of a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchOutcome {
    #[default]
    Playing,
    Win,
    LoseHazard,
    LoseEnemy,
}

impl MatchOutcome {
    /// Stable wire name (SDK snapshot, `play-scene` output).
    pub fn as_str(&self) -> &'static str {
        match self {
            MatchOutcome::Playing => "playing",
            MatchOutcome::Win => "win",
            MatchOutcome::LoseHazard => "lose_hazard",
            MatchOutcome::LoseEnemy => "lose_enemy",
        }
    }

    pub fn is_terminal(&self) -> bool {
        !matches!(self, MatchOutcome::Playing)
    }
}

/// One captured entity of the initial match state (see
/// [`reset_match_state`]). `EnemyOrigin` is deliberately not
/// captured: a restored enemy is respawned at its initial
/// transform and the patrol system re-seeds the origin from there.
#[derive(Debug, Clone)]
pub struct InitialEntity {
    pub name: String,
    pub transform: Transform,
    pub sprite: Option<Sprite>,
    pub anchor: Option<Anchor>,
    pub sprite_asset: Option<EditorSpriteAsset>,
    pub visible: Option<Visible>,
    pub player: Option<PlayerController>,
    pub patrol: Option<EnemyPatrol>,
    pub direction: Option<EnemyDirection>,
    pub pickup: bool,
    pub hazard: bool,
    pub goal: bool,
}

/// Match progress resource. `tick` counts outcome-system runs since
/// the last [`reset_match_state`] (one per gameplay tick in every
/// manual-clock profile); `outcome_tick` is the tick at which the
/// outcome became terminal.
#[derive(Debug, Clone, Default, Resource)]
pub struct MatchState {
    pub score: u32,
    pub total_pickups: u32,
    pub outcome: MatchOutcome,
    pub tick: u64,
    pub outcome_tick: Option<u64>,
    initial: Vec<InitialEntity>,
}

impl MatchState {
    /// Captured initial entities (empty until [`reset_match_state`]).
    pub fn initial(&self) -> &[InitialEntity] {
        &self.initial
    }
}

fn overlaps(a: &Vec3, b: &Vec3) -> bool {
    (a.x - b.x).abs() < ACTOR_OVERLAP_HALF && (a.y - b.y).abs() < ACTOR_OVERLAP_HALF
}

/// Bevy plugin that wires `match_outcome_system` (with its ordering
/// constraints) into the `Update` schedule.
pub struct MatchStatePlugin;

impl Plugin for MatchStatePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MatchState>();
        app.add_systems(
            Update,
            match_outcome_system
                .after(crate::movement::player_movement_system)
                .after(crate::jump::jump_system)
                .after(crate::enemy_patrol::enemy_patrol_system)
                .after(crate::collision::pickup_collision_system),
        );
    }
}

/// Evaluate score and outcome for this tick (see module docs).
/// Advances `MatchState::tick` once per run, then — while the match
/// is still `Playing` — recomputes the score from the live pickup
/// count and checks, in order, hazard contact, enemy contact and
/// goal contact (the TASK-201 driver's precedence). Tolerates zero
/// or multiple players (`single()`), like the pickup system: with
/// no unique player only the tick advances.
pub fn match_outcome_system(
    mut state: ResMut<MatchState>,
    q_player: Query<&Transform, With<PlayerController>>,
    q_pickups: Query<(), With<Pickup>>,
    q_hazards: Query<&Transform, With<Hazard>>,
    q_goals: Query<&Transform, With<Goal>>,
    q_enemies: Query<&Transform, With<EnemyPatrol>>,
) {
    state.tick += 1;
    if state.outcome.is_terminal() {
        return;
    }
    let Ok(player_t) = q_player.single() else {
        return;
    };
    let player = player_t.translation;
    let remaining = q_pickups.iter().count() as u32;
    state.score = state.total_pickups.saturating_sub(remaining);

    let mut outcome = MatchOutcome::Playing;
    if q_hazards.iter().any(|t| overlaps(&player, &t.translation)) {
        outcome = MatchOutcome::LoseHazard;
    } else if q_enemies.iter().any(|t| overlaps(&player, &t.translation)) {
        outcome = MatchOutcome::LoseEnemy;
    } else if state.total_pickups > 0 && remaining == 0 {
        if q_goals.iter().any(|t| overlaps(&player, &t.translation)) {
            outcome = MatchOutcome::Win;
        }
    }
    if outcome.is_terminal() {
        state.outcome = outcome;
        state.outcome_tick = Some(state.tick);
    }
}

/// Capture every named entity's simulation-relevant components.
fn capture_initial(world: &World) -> Vec<InitialEntity> {
    let mut captured = Vec::new();
    for entity in world.iter_entities() {
        let entity = entity.id();
        let (Some(name), Some(transform)) =
            (world.get::<Name>(entity), world.get::<Transform>(entity))
        else {
            continue;
        };
        captured.push(InitialEntity {
            name: name.as_str().to_string(),
            transform: *transform,
            sprite: world.get::<Sprite>(entity).cloned(),
            anchor: world.get::<Anchor>(entity).copied(),
            sprite_asset: world.get::<EditorSpriteAsset>(entity).cloned(),
            visible: world.get::<Visible>(entity).copied(),
            player: world.get::<PlayerController>(entity).copied(),
            patrol: world.get::<EnemyPatrol>(entity).copied(),
            direction: world.get::<EnemyDirection>(entity).copied(),
            pickup: world.get::<Pickup>(entity).is_some(),
            hazard: world.get::<Hazard>(entity).is_some(),
            goal: world.get::<Goal>(entity).is_some(),
        });
    }
    captured
}

fn reset_jump_edge(world: &mut World) {
    // TASK-576: restart clears the shared action inputs and the
    // fixed-step accumulator together with the jump edge memory.
    crate::runtime::clear_movement_inputs(world);
}

/// Begin (or restart) a match over the world's current named
/// entities: capture them as the initial state, count the pickups
/// and zero score/tick/outcome. Call once after spawning a
/// session (markers must already be attached — loader /
/// [`crate::components::insert_missing_gameplay_markers`]).
pub fn reset_match_state(world: &mut World) {
    let initial = capture_initial(world);
    let total_pickups = initial.iter().filter(|e| e.pickup).count() as u32;
    world.insert_resource(MatchState {
        score: 0,
        total_pickups,
        outcome: MatchOutcome::Playing,
        tick: 0,
        outcome_tick: None,
        initial,
    });
    reset_jump_edge(world);
}

/// Restore the initial match state captured by
/// [`reset_match_state`]: despawn every named entity, respawn the
/// capture at its initial transforms/components, and zero
/// score/tick/outcome. If no capture exists yet, the current state
/// becomes the capture (a no-op restore).
pub fn restore_match_state(world: &mut World) {
    let needs_capture = world
        .get_resource::<MatchState>()
        .map(|s| s.initial.is_empty())
        .unwrap_or(true);
    if needs_capture {
        reset_match_state(world);
        return;
    }
    let initial = world.resource::<MatchState>().initial.clone();
    let current: Vec<Entity> = world
        .iter_entities()
        .map(|e| e.id())
        .filter(|e| world.get::<Name>(*e).is_some())
        .collect();
    for entity in current {
        world.despawn(entity);
    }
    for init in &initial {
        let mut entity = world.spawn((Name::new(init.name.clone()), init.transform));
        if let Some(sprite) = &init.sprite {
            entity.insert(sprite.clone());
        }
        if let Some(anchor) = &init.anchor {
            entity.insert(*anchor);
        }
        if let Some(asset) = &init.sprite_asset {
            entity.insert(asset.clone());
        }
        if let Some(visible) = &init.visible {
            entity.insert(*visible);
        }
        if let Some(player) = &init.player {
            entity.insert(*player);
        }
        if let Some(patrol) = &init.patrol {
            entity.insert(*patrol);
        }
        if let Some(direction) = &init.direction {
            entity.insert(*direction);
        }
        if init.pickup {
            entity.insert(Pickup);
        }
        if init.hazard {
            entity.insert(Hazard);
        }
        if init.goal {
            entity.insert(Goal);
        }
    }
    let mut state = world.resource_mut::<MatchState>();
    state.score = 0;
    state.outcome = MatchOutcome::Playing;
    state.tick = 0;
    state.outcome_tick = None;
    drop(state);
    reset_jump_edge(world);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::EnemyDirection;
    use crate::runtime::{
        DEFAULT_TICK_DT_SECS, TickInput, add_manual_update_stack, apply_tick_input,
        set_manual_clock,
    };
    use std::time::Duration;

    fn test_app() -> App {
        let mut app = App::new();
        add_manual_update_stack(
            &mut app,
            Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
            true,
        );
        app.update(); // warm-up on the empty world
        app
    }

    fn spawn_player(world: &mut World, x: f32, y: f32) -> Entity {
        world
            .spawn((
                Name::new("Player"),
                Transform::from_translation(Vec3::new(x, y, 0.0)),
                PlayerController::default(),
            ))
            .id()
    }

    fn tick(app: &mut App) {
        apply_tick_input(app.world_mut(), &TickInput::NONE);
        set_manual_clock(
            app.world_mut(),
            Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
        );
        app.update();
    }

    #[test]
    fn reset_captures_initial_and_counts_pickups() {
        let mut app = test_app();
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            Pickup,
        ));
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(20.0, 0.0, 0.0)),
            Pickup,
        ));
        reset_match_state(world);
        let state = world.resource::<MatchState>();
        assert_eq!(state.total_pickups, 2);
        assert_eq!(state.initial().len(), 3);
        assert_eq!(state.score, 0);
        assert_eq!(state.outcome, MatchOutcome::Playing);
    }

    #[test]
    fn restore_respawns_despawned_pickup_and_zeroes_state() {
        let mut app = test_app();
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        let pickup = world
            .spawn((
                Name::new("Pickup"),
                Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
                Pickup,
            ))
            .id();
        reset_match_state(world);
        world.despawn(pickup);
        {
            let mut state = world.resource_mut::<MatchState>();
            state.score = 1;
            state.tick = 9;
            state.outcome = MatchOutcome::LoseHazard;
            state.outcome_tick = Some(9);
        }
        restore_match_state(world);
        let state = world.resource::<MatchState>();
        assert_eq!(state.score, 0);
        assert_eq!(state.tick, 0);
        assert_eq!(state.outcome, MatchOutcome::Playing);
        assert_eq!(state.outcome_tick, None);
        let mut remaining = 0;
        for e in world.iter_entities() {
            if world.get::<Pickup>(e.id()).is_some() {
                remaining += 1;
                let t = world.get::<Transform>(e.id()).unwrap().translation.x;
                assert_eq!(t, 10.0, "pickup restored at its initial x");
            }
        }
        assert_eq!(remaining, 1, "despawned pickup respawned by restore");
    }

    #[test]
    fn outcome_system_loses_on_hazard_contact() {
        let mut app = test_app();
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        world.spawn((
            Name::new("Hazard"),
            Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            Hazard,
        ));
        reset_match_state(world);
        tick(&mut app);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.outcome, MatchOutcome::LoseHazard);
        assert_eq!(state.outcome_tick, Some(1));
    }

    #[test]
    fn outcome_system_wins_on_goal_after_collecting_all_pickups() {
        let mut app = test_app();
        let world = app.world_mut();
        // Player stands on the only pickup and on the goal: the
        // pickup system despawns it this tick, the outcome system
        // (ordered after) sees remaining == 0 and wins.
        spawn_player(world, 0.0, 0.0);
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::ZERO),
            Pickup,
        ));
        world.spawn((
            Name::new("Goal"),
            Transform::from_translation(Vec3::new(5.0, 0.0, 0.0)),
            Goal,
        ));
        world.spawn((
            Name::new("Enemy"),
            Transform::from_translation(Vec3::new(-240.0, 0.0, 0.0)),
            EnemyPatrol {
                speed: 60.0,
                patrol_range: 240.0,
            },
            EnemyDirection::default(),
        ));
        reset_match_state(world);
        tick(&mut app);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.outcome, MatchOutcome::Win);
        assert_eq!(state.score, 1);
        assert_eq!(state.outcome_tick, Some(1));
    }
}
