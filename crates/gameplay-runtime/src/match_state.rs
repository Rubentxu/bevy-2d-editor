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
//! - **Lose by health** — player `Health` pool at/below its floor
//!   (`LoseHealth`, TASK-614): the damage phase's single outcome,
//!   resolved in the same precedence chain (hazard → enemy →
//!   fall → health → goal), so zero health defeats even when the
//!   goal is touched the same tick and never duplicates a
//!   hazard/enemy/fall defeat. No pool, no health defeat.
//! - **Lose by falling** — player below the scene's fall limit
//!   (`LoseFall`, TASK-616): [`reset_match_state`] derives the
//!   limit from the captured scene as the lowest authored static
//!   surface bottom minus [`FALL_MARGIN_BELOW_SURFACE`], so a
//!   player who falls out of the world defeats instead of falling
//!   forever (the eight gravity campaign levels kept `playing`
//!   past y < -6900). Scenes with no static surface have no limit
//!   (`fall_limit_y: None`) and keep their previous behaviour; a
//!   valid jump arc or a landing on a low platform never crosses
//!   the limit, which sits well below every surface the player
//!   can stand on.
//! - **Swept contact** (TASK-636): under every tick version
//!   except the historical 0.1 s one, hazard/enemy/goal contact
//!   also registers when the pair's relative motion crossed the
//!   contact box completely between steps; near passes outside
//!   the box activate nothing. Swept arrivals keep the same
//!   precedence chain, and the historical version keeps the
//!   endpoint-only rule (see [`match_outcome_system`]). TASK-646:
//!   the point rule and the sweep share the strict
//!   `CONTACT_EDGE_POLICY`, so exact-face rest is stable from
//!   the first tick and no longer flips to contact on tick 2.
//! - **Win** — player overlap with a [`Goal`] entity once every
//!   pickup is collected (`total_pickups > 0` and none remain).
//! - **Restart** — [`restore_match_state`] respawns the captured
//!   initial entity set and zeroes score/tick/outcome (the test's
//!   old "fresh runner" workaround is now a product operation).
//!   Restart and begin also despawn pickup-burst remnants
//!   (TASK-806): burst fragments are unnamed presentation, so
//!   the named-entity sweep alone left a live burst behind.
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

use crate::collision::PickupBurst;
use crate::components::{
    EditorSpriteAsset, EnemyDirection, EnemyOrigin, EnemyPatrol, Goal, Hazard, Health,
    LogicBindingData, MovementOwner, Pickup, PlatformBody, PlatformCollider, PlatformProfile,
    PlayerController, Visible,
};

/// Overlap half-extent (px) for player-vs-hazard/enemy/goal contact:
/// the 32 px actors' sprite half-extent, the rule the TASK-201
/// driver evaluated per tick (|dx| < 32 ∧ |dy| < 32), now a product
/// system (DEFECTS.md D3).
pub const ACTOR_OVERLAP_HALF: f32 = 32.0;

/// How far below the lowest authored static surface a player may
/// fall before the fall defeat latches (world units, TASK-616).
/// The margin exceeds three times the default profile jump rise
/// (650² / (2·1400) ≈ 151), so no jump arc from any surface — and
/// no landing on a low platform — can cross the limit, while a
/// player who has truly left the world (past every surface)
/// crosses it in about half a second at terminal fall speed.
pub const FALL_MARGIN_BELOW_SURFACE: f32 = 480.0;

/// Terminal/non-terminal result of a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchOutcome {
    #[default]
    Playing,
    Win,
    LoseHazard,
    LoseEnemy,
    LoseFall,
    /// Player health pool depleted (TASK-614): the one defeat the
    /// shared damage phase emits; precedence sits after fall and
    /// before goal in `match_outcome_system`.
    LoseHealth,
}

impl MatchOutcome {
    /// Stable wire name (SDK snapshot, `play-scene` output).
    pub fn as_str(&self) -> &'static str {
        match self {
            MatchOutcome::Playing => "playing",
            MatchOutcome::Win => "win",
            MatchOutcome::LoseHazard => "lose_hazard",
            MatchOutcome::LoseEnemy => "lose_enemy",
            MatchOutcome::LoseFall => "lose_fall",
            MatchOutcome::LoseHealth => "lose_health",
        }
    }

    pub fn is_terminal(&self) -> bool {
        !matches!(self, MatchOutcome::Playing)
    }
}

/// One captured entity of the initial match state (see
/// [`reset_match_state`]). The capture is a faithful copy of every
/// simulation-relevant component present at capture time,
/// including the TASK-578 platform physics (profile, body seed,
/// collider with its anchor — on actors *and* on static surfaces),
/// the explicit movement owner and the enemy origin seed
/// (TASK-610): omitting any of them made a restored gravity scene
/// play under the legacy profile (no gravity, no landing surfaces)
/// while the from-zero run won.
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
    pub platform_profile: Option<PlatformProfile>,
    pub platform_body: Option<PlatformBody>,
    pub platform_collider: Option<PlatformCollider>,
    pub movement_owner: Option<MovementOwner>,
    /// Graph binding link (TASK-596): captured so a restart
    /// respawns the same actor bound to the same graph asset at
    /// the same revision instead of dropping the binding.
    pub logic_binding: Option<LogicBindingData>,
    pub enemy_origin: Option<EnemyOrigin>,
    /// Authored health pool at capture (TASK-614): restored
    /// verbatim on restart, immunity runtime included as captured.
    pub health: Option<Health>,
    pub pickup: bool,
    pub hazard: bool,
    pub goal: bool,
}

/// Match progress resource. `tick` counts declared physics ticks
/// since the last [`reset_match_state`] (TASK-611: under the
/// shared step clock the outcome system adds the run's whole
/// ticks, so the count is physical time in ticks, identical in
/// every profile at equal tick version; bare registrations
/// count one per run); `outcome_tick` is the tick at which the
/// outcome became terminal.
#[derive(Debug, Clone, Default, Resource)]
pub struct MatchState {
    pub score: u32,
    pub total_pickups: u32,
    pub outcome: MatchOutcome,
    pub tick: u64,
    pub outcome_tick: Option<u64>,
    /// Explicit per-scene fall limit (TASK-616): a player sunk
    /// below this y defeats by falling (`LoseFall`). Derived by
    /// [`reset_match_state`] from the captured scene (lowest
    /// static surface bottom minus [`FALL_MARGIN_BELOW_SURFACE`]);
    /// `None` in scenes without static surfaces, which keep their
    /// previous no-limit behaviour. Profiles may overwrite it
    /// after reset to author a different limit for the scene.
    pub fall_limit_y: Option<f32>,
    /// Attempt generation that produced this capture (TASK-626
    /// SES-01): `reset_match_state` zeroes it (a bare capture belongs
    /// to no numbered attempt); session owners that drive attempts
    /// (the editor preview) stamp it via [`Self::set_attempt`] after
    /// the reset, so a stale outcome/tick read from a previous
    /// attempt is recognisable and discardable.
    pub attempt: u64,
    initial: Vec<InitialEntity>,
}

impl MatchState {
    /// Captured initial entities (empty until [`reset_match_state`]).
    pub fn initial(&self) -> &[InitialEntity] {
        &self.initial
    }

    /// Stamp the attempt generation that owns this capture
    /// (TASK-626); session owners call it right after
    /// [`reset_match_state`]. `restore_match_state` keeps the stamp:
    /// a restart inside the same attempt is not a new attempt.
    pub fn set_attempt(&mut self, attempt: u64) {
        self.attempt = attempt;
    }
}

/// Endpoint contact under the shared edge policy (TASK-646):
/// the same strict box interior the relative sweep uses, so
/// exact-face rest reads identically with and without sweep
/// history (the historical 10 Hz version evaluates this rule
/// alone, verbatim).
fn overlaps(a: &Vec3, b: &Vec3) -> bool {
    crate::collision::CONTACT_EDGE_POLICY.point_within_box(
        (a.x - b.x).abs(),
        (a.y - b.y).abs(),
        (ACTOR_OVERLAP_HALF, ACTOR_OVERLAP_HALF),
    )
}

/// TASK-636 relative sweep for one contact pair: the segment of
/// the target's motion relative to the player this step
/// (`prev_target - prev_player → target - player`) against the
/// [`ACTOR_OVERLAP_HALF`] box. Both actors move between steps
/// (patrolling enemy, fast player), so only the relative
/// segment decides whether they met mid-step; a near pass
/// outside the box never crosses it. TASK-646: the sweep uses
/// the same strict [`crate::collision::CONTACT_EDGE_POLICY`] as
/// [`overlaps`], so a graze of the face or rest exactly on it
/// never registers here either.
fn swept_contact(
    prev_target: Option<Vec3>,
    prev_player: Option<Vec3>,
    target: Vec3,
    player: Vec3,
) -> bool {
    let (Some(prev_target), Some(prev_player)) = (prev_target, prev_player) else {
        return false;
    };
    crate::collision::CONTACT_EDGE_POLICY.segment_crosses(
        (prev_target.x - prev_player.x, prev_target.y - prev_player.y),
        (target.x - player.x, target.y - player.y),
        (ACTOR_OVERLAP_HALF, ACTOR_OVERLAP_HALF),
    )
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
/// Advances `MatchState::tick` by this run's whole physics ticks
/// (TASK-611: frame numbers are not physical time — under the
/// shared step clock the count advances per declared tick, so
/// `outcome_tick` means the same simulated instant in every
/// profile; bare registrations without the clock advance once
/// per run as before), then — while the match
/// is still `Playing` — recomputes the score from the live pickup
/// count and checks, in order, hazard contact, enemy contact,
/// fall below `fall_limit_y` (TASK-616), depleted player health
/// (TASK-614) and goal contact (the TASK-201 driver's precedence,
/// with the fall between enemy and goal: a player below every
/// surface cannot be touching the goal; health sits after fall
/// and before goal, so zero health defeats even on a coincident
/// goal contact, while a hazard/enemy/fall defeat the same tick
/// keeps its motive — exactly one terminal outcome is emitted).
/// Tolerates zero
/// or multiple players (`single()`), like the pickup system: with
/// no unique player only the tick advances.
pub fn match_outcome_system(
    mut state: ResMut<MatchState>,
    clock: Option<Res<crate::runtime::WorldStepClock>>,
    mut prev_player: Local<Option<(Entity, Vec3)>>,
    mut prev_hazards: Local<std::collections::HashMap<Entity, Vec3>>,
    mut prev_goals: Local<std::collections::HashMap<Entity, Vec3>>,
    mut prev_enemies: Local<std::collections::HashMap<Entity, Vec3>>,
    q_player: Query<(Entity, &Transform, Option<&Health>), With<PlayerController>>,
    q_pickups: Query<(), With<Pickup>>,
    q_hazards: Query<(Entity, &Transform), With<Hazard>>,
    q_goals: Query<(Entity, &Transform), With<Goal>>,
    q_enemies: Query<(Entity, &Transform), With<EnemyPatrol>>,
) {
    let ticks = match clock.as_deref() {
        Some(clock) if clock.ticks_this_run() > 0 => clock.ticks_this_run() as u64,
        _ => 1,
    };
    state.tick += ticks;
    if state.outcome.is_terminal() {
        return;
    }
    let Ok((player_e, player_t, player_health)) = q_player.single() else {
        *prev_player = None;
        return;
    };
    let player = player_t.translation;
    let health_depleted = player_health.is_some_and(Health::is_depleted);
    let remaining = q_pickups.iter().count() as u32;
    state.score = state.total_pickups.saturating_sub(remaining);
    let fall_limit_y = state.fall_limit_y;

    // TASK-636: under every tick version except the historical
    // 0.1 s one, hazard/enemy/goal contact also registers when
    // the relative motion crossed the contact box completely
    // between steps (outside at both endpoints). Previous
    // positions are keyed by entity, so a respawned actor (new
    // ids after a match restore) has no sweep on its first
    // step. The precedence chain below is unchanged: swept
    // arrivals take exactly the place endpoint arrivals took.
    let sweep = match clock.as_deref() {
        Some(clock) => !crate::collision::is_historical_tick_dt(clock.tick_dt()),
        None => true,
    };
    let player_prev = match prev_player.as_ref() {
        Some((e, p)) if *e == player_e => Some(*p),
        _ => None,
    };
    let hazard_contact = q_hazards.iter().any(|(e, t)| {
        overlaps(&player, &t.translation)
            || (sweep
                && swept_contact(
                    prev_hazards.get(&e).copied(),
                    player_prev,
                    t.translation,
                    player,
                ))
    });
    let enemy_contact = q_enemies.iter().any(|(e, t)| {
        overlaps(&player, &t.translation)
            || (sweep
                && swept_contact(
                    prev_enemies.get(&e).copied(),
                    player_prev,
                    t.translation,
                    player,
                ))
    });
    let goal_contact = state.total_pickups > 0
        && remaining == 0
        && q_goals.iter().any(|(e, t)| {
            overlaps(&player, &t.translation)
                || (sweep
                    && swept_contact(
                        prev_goals.get(&e).copied(),
                        player_prev,
                        t.translation,
                        player,
                    ))
        });

    // Previous-step positions for the next sweep, rebuilt from
    // the live queries so despawned/restored entities (new ids)
    // never carry a stale entry into a segment.
    prev_hazards.clear();
    for (e, t) in &q_hazards {
        prev_hazards.insert(e, t.translation);
    }
    prev_enemies.clear();
    for (e, t) in &q_enemies {
        prev_enemies.insert(e, t.translation);
    }
    prev_goals.clear();
    for (e, t) in &q_goals {
        prev_goals.insert(e, t.translation);
    }
    *prev_player = Some((player_e, player));

    let mut outcome = MatchOutcome::Playing;
    if hazard_contact {
        outcome = MatchOutcome::LoseHazard;
    } else if enemy_contact {
        outcome = MatchOutcome::LoseEnemy;
    } else if fall_limit_y.is_some_and(|limit| player.y < limit) {
        outcome = MatchOutcome::LoseFall;
    } else if health_depleted {
        outcome = MatchOutcome::LoseHealth;
    } else if goal_contact {
        outcome = MatchOutcome::Win;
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
            platform_profile: world.get::<PlatformProfile>(entity).copied(),
            platform_body: world.get::<PlatformBody>(entity).copied(),
            platform_collider: world.get::<PlatformCollider>(entity).copied(),
            movement_owner: world.get::<MovementOwner>(entity).copied(),
            logic_binding: world.get::<LogicBindingData>(entity).cloned(),
            enemy_origin: world.get::<EnemyOrigin>(entity).copied(),
            health: world.get::<Health>(entity).copied(),
            pickup: world.get::<Pickup>(entity).is_some(),
            hazard: world.get::<Hazard>(entity).is_some(),
            goal: world.get::<Goal>(entity).is_some(),
        });
    }
    captured
}

/// Derive the scene's explicit fall limit from its capture
/// (TASK-616): the lowest bottom among static surfaces (entities
/// carrying a [`PlatformCollider`] that are neither the player
/// nor a patrolling enemy) minus [`FALL_MARGIN_BELOW_SURFACE`].
/// `None` when the scene authors no static surface: such worlds
/// have no limit and keep their previous behaviour.
fn derive_fall_limit(initial: &[InitialEntity]) -> Option<f32> {
    initial
        .iter()
        .filter(|e| e.platform_collider.is_some() && e.player.is_none() && e.patrol.is_none())
        .map(|e| {
            e.platform_collider
                .expect("filtered above")
                .world_box(e.transform.translation.to_array())[3]
        })
        .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
        .map(|bottom| bottom - FALL_MARGIN_BELOW_SURFACE)
}

/// Despawn every live pickup-burst fragment (TASK-806).
/// Fragments are unnamed presentation entities, so neither
/// the named-entity capture nor the restore sweep ever
/// touches them: without this, a burst spawned just before a
/// restart/begin survived into the next attempt for the rest
/// of its life. Presentation-only: no gameplay query reads
/// fragments, so clearing them cannot change score, tick or
/// outcome.
fn clear_pickup_burst_remnants(world: &mut World) {
    let remnants: Vec<Entity> = world
        .iter_entities()
        .map(|e| e.id())
        .filter(|e| world.get::<PickupBurst>(*e).is_some())
        .collect();
    for entity in remnants {
        world.despawn(entity);
    }
}

fn reset_jump_edge(world: &mut World) {
    // TASK-576: restart clears the shared action inputs and the
    // fixed-step accumulator together with the jump edge memory.
    crate::runtime::clear_movement_inputs(world);
}

/// Begin (or restart) a match over the world's current named
/// entities: capture them as the initial state, count the pickups
/// and zero score/tick/outcome. Any live pickup-burst remnants
/// from a previous attempt are despawned (TASK-806). Call once
/// after spawning a session (markers must already be attached —
/// loader / [`crate::components::insert_missing_gameplay_markers`]).
pub fn reset_match_state(world: &mut World) {
    // TASK-806: a (re)begin starts with no presentation
    // remnants from the previous attempt.
    clear_pickup_burst_remnants(world);
    let initial = capture_initial(world);
    let total_pickups = initial.iter().filter(|e| e.pickup).count() as u32;
    let fall_limit_y = derive_fall_limit(&initial);
    world.insert_resource(MatchState {
        score: 0,
        total_pickups,
        outcome: MatchOutcome::Playing,
        tick: 0,
        outcome_tick: None,
        fall_limit_y,
        attempt: 0,
        initial,
    });
    reset_jump_edge(world);
}

/// Restore the initial match state captured by
/// [`reset_match_state`]: despawn every named entity, respawn the
/// capture at its initial transforms/components, and zero
/// score/tick/outcome. Live pickup-burst remnants are despawned
/// too (TASK-806) — fragments are unnamed, so the named sweep
/// alone never reached them. If no capture exists yet, the
/// current state becomes the capture (a no-op restore).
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
    // TASK-806: unnamed burst fragments are not part of the
    // named sweep above; a restart leaves no remnants behind.
    clear_pickup_burst_remnants(world);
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
        if let Some(profile) = &init.platform_profile {
            entity.insert(*profile);
        }
        if let Some(body) = &init.platform_body {
            entity.insert(*body);
        }
        if let Some(collider) = &init.platform_collider {
            entity.insert(*collider);
        }
        if let Some(owner) = &init.movement_owner {
            entity.insert(*owner);
        }
        if let Some(binding) = &init.logic_binding {
            entity.insert(binding.clone());
        }
        if let Some(origin) = &init.enemy_origin {
            entity.insert(*origin);
        }
        if let Some(health) = &init.health {
            entity.insert(*health);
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

    fn test_app_at(tick_dt: Duration) -> App {
        let mut app = App::new();
        add_manual_update_stack(&mut app, tick_dt, true);
        app.update(); // warm-up on the empty world
        app
    }

    fn tick60(app: &mut App, input: TickInput) {
        apply_tick_input(app.world_mut(), &input);
        set_manual_clock(app.world_mut(), Duration::from_secs_f32(1.0 / 60.0));
        app.update();
    }

    fn spawn_fast_player(world: &mut World, x: f32, y: f32, speed: f32) -> Entity {
        world
            .spawn((
                Name::new("Player"),
                Transform::from_translation(Vec3::new(x, y, 0.0)),
                PlayerController {
                    speed,
                    jump_force: 400.0,
                },
            ))
            .id()
    }

    fn spawn_fast_enemy(world: &mut World, x: f32, y: f32, speed: f32) -> Entity {
        world
            .spawn((
                Name::new("Enemy"),
                Transform::from_translation(Vec3::new(x, y, 0.0)),
                EnemyPatrol {
                    speed,
                    patrol_range: 10_000.0,
                },
                EnemyDirection(1.0),
                crate::components::EnemyOrigin(x),
            ))
            .id()
    }

    fn outcome_of(app: &App) -> MatchOutcome {
        app.world().resource::<MatchState>().outcome
    }

    /// TASK-636 (AC2, red before the fix): at 60 Hz an enemy
    /// whose step crosses the idle player completely (200 u/step
    /// against a 64 u contact window, outside at both endpoints)
    /// loses by the relative sweep.
    #[test]
    fn enemy_crossing_idle_player_between_60hz_steps_loses() {
        let mut app = test_app_at(Duration::from_secs_f32(1.0 / 60.0));
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        spawn_fast_enemy(world, -300.0, 0.0, 12_000.0);
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE); // enemy -300 -> -100, previous boxes recorded
        assert_eq!(outcome_of(&app), MatchOutcome::Playing);
        tick60(&mut app, TickInput::NONE); // enemy -100 -> +100, crossing the player
        assert_eq!(
            outcome_of(&app),
            MatchOutcome::LoseEnemy,
            "relative sweep: the enemy step crossed the player end to end"
        );
    }

    /// TASK-636 (AC2, red before the fix): a fast player step
    /// crossing pickup and door completely in one tick collects
    /// through the sweep and wins on the swept door.
    #[test]
    fn fast_step_crossing_pickup_and_door_between_60hz_steps_wins() {
        let mut app = test_app_at(Duration::from_secs_f32(1.0 / 60.0));
        let world = app.world_mut();
        spawn_fast_player(world, 0.0, 0.0, 12_000.0);
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(100.0, 0.0, 0.0)),
            Pickup,
        ));
        world.spawn((
            Name::new("Goal"),
            Transform::from_translation(Vec3::new(100.0, 0.0, 0.0)),
            Goal,
        ));
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE); // previous positions recorded
        assert_eq!(outcome_of(&app), MatchOutcome::Playing);
        tick60(&mut app, TickInput::RIGHT); // player 0 -> 200, crossing both
        let state = app.world().resource::<MatchState>().clone();
        assert_eq!(state.outcome, MatchOutcome::Win);
        assert_eq!(
            state.score, 1,
            "the crossed pickup was collected by the sweep"
        );
    }

    /// TASK-636 (AC2 negative): near trajectories that never
    /// enter the 32 px contact box activate nothing — an enemy
    /// crossing 33 px above the player and a fast pass 40 px
    /// beside the door.
    #[test]
    fn near_miss_trajectories_between_60hz_steps_activate_nothing() {
        let mut app = test_app_at(Duration::from_secs_f32(1.0 / 60.0));
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        spawn_fast_enemy(world, -300.0, 33.0, 12_000.0);
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE);
        tick60(&mut app, TickInput::NONE);
        assert_eq!(
            outcome_of(&app),
            MatchOutcome::Playing,
            "enemy crossed 1px outside the contact box: no activation"
        );

        let mut app = test_app_at(Duration::from_secs_f32(1.0 / 60.0));
        let world = app.world_mut();
        spawn_fast_player(world, 0.0, 40.0, 12_000.0);
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(0.0, 40.0, 0.0)),
            Pickup,
        ));
        world.spawn((
            Name::new("Goal"),
            Transform::from_translation(Vec3::new(100.0, 0.0, 0.0)),
            Goal,
        ));
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE); // collects the start pickup
        tick60(&mut app, TickInput::RIGHT); // fast pass beside the door
        assert_eq!(
            outcome_of(&app),
            MatchOutcome::Playing,
            "door passed 40px away: no win"
        );
    }

    /// TASK-636 (AC2/AC3 order): when one swept step crosses
    /// both a hazard and an enemy, or an enemy and the (already
    /// unlocked) door, the TASK-614/616 precedence
    /// hazard → enemy → fall → health → goal still decides.
    #[test]
    fn swept_crossings_keep_outcome_precedence() {
        // Hazard + enemy crossed in the same step -> LoseHazard.
        let mut app = test_app_at(Duration::from_secs_f32(1.0 / 60.0));
        let world = app.world_mut();
        spawn_fast_player(world, 0.0, 0.0, 12_000.0);
        world.spawn((
            Name::new("Hazard"),
            Transform::from_translation(Vec3::new(100.0, 0.0, 0.0)),
            Hazard,
        ));
        spawn_fast_enemy(world, -500.0, 0.0, 24_000.0);
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE);
        tick60(&mut app, TickInput::RIGHT);
        assert_eq!(outcome_of(&app), MatchOutcome::LoseHazard);

        // Enemy + unlocked door crossed in the same step -> LoseEnemy.
        let mut app = test_app_at(Duration::from_secs_f32(1.0 / 60.0));
        let world = app.world_mut();
        spawn_fast_player(world, 0.0, 0.0, 12_000.0);
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::ZERO),
            Pickup,
        ));
        world.spawn((
            Name::new("Goal"),
            Transform::from_translation(Vec3::new(100.0, 0.0, 0.0)),
            Goal,
        ));
        spawn_fast_enemy(world, -500.0, 0.0, 24_000.0);
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE); // collects pickup, records previous boxes
        tick60(&mut app, TickInput::RIGHT);
        assert_eq!(outcome_of(&app), MatchOutcome::LoseEnemy);
    }

    /// TASK-646 (AC1, red before the fix): at 60 Hz a player at
    /// rest exactly on the contact face of a hazard, an enemy
    /// or the (unlocked) goal reads the same on the first tick
    /// (endpoint only, no history) and the second (degenerate
    /// sweep): no contact either tick. ±0.01 around the
    /// half-extent is equally stable from tick 1.
    #[test]
    fn edge_rest_contact_is_stable_over_first_60hz_ticks() {
        let tick60_dt = Duration::from_secs_f32(1.0 / 60.0);
        // Hazard exactly on each face and at the corner.
        for (dx, dy) in [(32.0, 0.0), (0.0, 32.0), (32.0, 32.0), (-32.0, 0.0)] {
            let mut app = test_app_at(tick60_dt);
            let world = app.world_mut();
            spawn_player(world, 0.0, 0.0);
            world.spawn((
                Name::new("Hazard"),
                Transform::from_translation(Vec3::new(dx, dy, 0.0)),
                Hazard,
            ));
            reset_match_state(world);
            tick60(&mut app, TickInput::NONE);
            assert_eq!(
                outcome_of(&app),
                MatchOutcome::Playing,
                "hazard at ({dx}, {dy}): first tick"
            );
            tick60(&mut app, TickInput::NONE);
            assert_eq!(
                outcome_of(&app),
                MatchOutcome::Playing,
                "hazard at ({dx}, {dy}): second tick must match the first"
            );
        }
        // 0.01 inside the face: hazard contact on tick 1, stable.
        let mut app = test_app_at(tick60_dt);
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        world.spawn((
            Name::new("Hazard"),
            Transform::from_translation(Vec3::new(31.99, 0.0, 0.0)),
            Hazard,
        ));
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE);
        assert_eq!(outcome_of(&app), MatchOutcome::LoseHazard);
        tick60(&mut app, TickInput::NONE);
        assert_eq!(
            outcome_of(&app),
            MatchOutcome::LoseHazard,
            "terminal outcome is stable"
        );
        // 0.01 outside the face: never contact.
        let mut app = test_app_at(tick60_dt);
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        world.spawn((
            Name::new("Hazard"),
            Transform::from_translation(Vec3::new(32.01, 0.0, 0.0)),
            Hazard,
        ));
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE);
        tick60(&mut app, TickInput::NONE);
        assert_eq!(outcome_of(&app), MatchOutcome::Playing);
        // Idle enemy exactly on the face: playing both ticks.
        let mut app = test_app_at(tick60_dt);
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        spawn_fast_enemy(world, 32.0, 0.0, 0.0);
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE);
        assert_eq!(outcome_of(&app), MatchOutcome::Playing);
        tick60(&mut app, TickInput::NONE);
        assert_eq!(
            outcome_of(&app),
            MatchOutcome::Playing,
            "enemy face rest: second tick must match the first"
        );
        // Unlocked goal exactly on the face: no win either tick
        // (the pickup at the player is collected on tick 1).
        let mut app = test_app_at(tick60_dt);
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::ZERO),
            Pickup,
        ));
        world.spawn((
            Name::new("Goal"),
            Transform::from_translation(Vec3::new(32.0, 0.0, 0.0)),
            Goal,
        ));
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE);
        assert_eq!(
            outcome_of(&app),
            MatchOutcome::Playing,
            "goal face rest: pickup collected, no win on tick 1"
        );
        tick60(&mut app, TickInput::NONE);
        assert_eq!(
            outcome_of(&app),
            MatchOutcome::Playing,
            "goal face rest: second tick must match the first"
        );
    }

    /// TASK-646 (AC2, red before the fix): a match restore
    /// respawns every actor with fresh ids and no sweep
    /// history; a player respawned exactly on an enemy's
    /// contact face must not gain a phantom swept contact on
    /// the second tick.
    #[test]
    fn restore_respawn_at_edge_produces_no_phantom_contact() {
        let mut app = test_app_at(Duration::from_secs_f32(1.0 / 60.0));
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        spawn_fast_enemy(world, 32.0, 0.0, 0.0);
        reset_match_state(world);
        restore_match_state(app.world_mut());
        tick60(&mut app, TickInput::NONE);
        assert_eq!(outcome_of(&app), MatchOutcome::Playing);
        tick60(&mut app, TickInput::NONE);
        assert_eq!(
            outcome_of(&app),
            MatchOutcome::Playing,
            "respawned actors have no sweep history: no phantom contact"
        );
    }

    /// TASK-646 (AC2 negative): an exterior step that never
    /// enters the contact box — here a pass ending exactly on
    /// the face from outside — activates nothing.
    #[test]
    fn exterior_step_ending_on_face_activates_nothing() {
        let mut app = test_app_at(Duration::from_secs_f32(1.0 / 60.0));
        let world = app.world_mut();
        let player = spawn_player(world, -100.0, 0.0);
        world.spawn((
            Name::new("Hazard"),
            Transform::from_translation(Vec3::ZERO),
            Hazard,
        ));
        reset_match_state(world);
        tick60(&mut app, TickInput::NONE); // records the previous position
        let world = app.world_mut();
        world.get_mut::<Transform>(player).unwrap().translation = Vec3::new(-32.0, 0.0, 0.0);
        tick60(&mut app, TickInput::NONE);
        assert_eq!(outcome_of(&app), MatchOutcome::Playing);
        // ...and rest on the face afterwards.
        tick60(&mut app, TickInput::NONE);
        assert_eq!(
            outcome_of(&app),
            MatchOutcome::Playing,
            "ending and resting on the face is not contact"
        );
    }

    /// TASK-646 guard: at the historical 10 Hz tick the strict
    /// endpoint rule at exact-edge rest is unchanged (replays
    /// reproduce): playing on both ticks.
    #[test]
    fn edge_rest_at_historical_10hz_keeps_endpoint_rule() {
        let mut app = test_app();
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        world.spawn((
            Name::new("Hazard"),
            Transform::from_translation(Vec3::new(32.0, 0.0, 0.0)),
            Hazard,
        ));
        reset_match_state(world);
        tick(&mut app);
        tick(&mut app);
        assert_eq!(outcome_of(&app), MatchOutcome::Playing);
    }

    /// TASK-636 (AC3 guard): at the historical 10 Hz tick the
    /// endpoint rule is unchanged — the crossing that loses at
    /// 60 Hz falls between samples here, exactly as the
    /// TASK-611 characterization recorded.
    #[test]
    fn enemy_crossing_at_historical_10hz_keeps_endpoint_rule() {
        let mut app = test_app();
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        spawn_fast_enemy(world, -300.0, 0.0, 12_000.0);
        reset_match_state(world);
        tick(&mut app); // enemy -300 -> -300+1200 = 900 in one 0.1 s tick
        assert_eq!(
            outcome_of(&app),
            MatchOutcome::Playing,
            "historical version: endpoint sampling only, unchanged"
        );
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

    // TASK-616 (L17-15 R22): the scene's explicit fall limit is
    // derived at reset from the lowest static surface bottom; a
    // player below it loses by falling, scenes without static
    // surfaces keep the previous no-limit behaviour.
    #[test]
    fn fall_limit_derives_from_lowest_static_surface() {
        let mut app = test_app();
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        // Higher platform (bottom -200) must not win over the
        // ground (bottom -300): the limit follows the lowest
        // authored static surface.
        world.spawn((
            Name::new("Platform"),
            Transform::from_translation(Vec3::new(0.0, -188.0, 0.0)),
            PlatformCollider {
                half_size: [80.0, 12.0],
                anchor_offset: [0.0, 0.0],
                one_way: true,
            },
        ));
        world.spawn((
            Name::new("Ground"),
            Transform::from_translation(Vec3::new(0.0, -280.0, 0.0)),
            PlatformCollider {
                half_size: [400.0, 20.0],
                anchor_offset: [0.0, 0.0],
                one_way: false,
            },
        ));
        reset_match_state(world);
        let state = world.resource::<MatchState>();
        assert_eq!(
            state.fall_limit_y,
            Some(-300.0 - FALL_MARGIN_BELOW_SURFACE),
            "limit sits one margin below the lowest surface bottom"
        );
    }

    #[test]
    fn fall_limit_is_none_without_static_surfaces() {
        let mut app = test_app();
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            Pickup,
        ));
        reset_match_state(world);
        assert_eq!(
            world.resource::<MatchState>().fall_limit_y,
            None,
            "a world with no static surface keeps no fall limit"
        );
    }

    #[test]
    fn outcome_system_loses_on_fall_below_the_limit_not_at_it() {
        let mut app = test_app();
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        world.spawn((
            Name::new("Ground"),
            Transform::from_translation(Vec3::new(0.0, -280.0, 0.0)),
            PlatformCollider {
                half_size: [400.0, 20.0],
                anchor_offset: [0.0, 0.0],
                one_way: false,
            },
        ));
        reset_match_state(world);
        let limit = world
            .resource::<MatchState>()
            .fall_limit_y
            .expect("limit derived");
        let player = entity_named(world, "Player");
        // Exactly at the limit: still playing (defeat is strictly below).
        world.get_mut::<Transform>(player).unwrap().translation.y = limit;
        tick(&mut app);
        assert_eq!(
            app.world().resource::<MatchState>().outcome,
            MatchOutcome::Playing,
            "at the limit the player has not fallen out of the world"
        );
        // One unit below: the fall defeat latches with its tick.
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation
            .y = limit - 1.0;
        tick(&mut app);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.outcome, MatchOutcome::LoseFall);
        assert_eq!(state.outcome.as_str(), "lose_fall");
        assert_eq!(state.outcome_tick, Some(2));
    }

    // TASK-610 (L17-13 R22): restart must restore every physical
    // component of the initial capture — the TASK-578 platform
    // profile/body/colliders (actor and static surfaces), the
    // movement owner and the enemy seed — or the eight gravity
    // campaign winning routes stop working after R.
    use crate::components::{
        EnemyOrigin, MovementOwner, PlatformBody, PlatformCollider, PlatformProfile,
    };

    const GRAVITY_PROFILE: PlatformProfile = PlatformProfile {
        gravity: 1200.0,
        max_fall_speed: 900.0,
        jump_velocity: 700.0,
    };
    const PLAYER_COLLIDER: PlatformCollider = PlatformCollider {
        half_size: [20.0, 12.0],
        anchor_offset: [0.0, 4.0],
        one_way: false,
    };
    const GROUND_COLLIDER: PlatformCollider = PlatformCollider {
        half_size: [448.0, 20.0],
        anchor_offset: [0.0, 0.0],
        one_way: false,
    };
    /// Standing centre y on the ground top (-260): -260 - 4 + 12.
    const LANE_Y: f32 = -252.0;

    fn entity_named(world: &World, name: &str) -> Entity {
        for entity in world.iter_entities() {
            if world
                .get::<Name>(entity.id())
                .is_some_and(|n| n.as_str() == name)
            {
                return entity.id();
            }
        }
        panic!("entity named {name} not found");
    }

    fn tick_input(app: &mut App, input: TickInput) {
        apply_tick_input(app.world_mut(), &input);
        set_manual_clock(
            app.world_mut(),
            Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
        );
        app.update();
    }

    /// Gravity fixture mirroring the campaign (TASK-590): profile
    /// actor spawned 4 units above the ground top, solid ground,
    /// one ground-lane pickup and goal, a far patrolling enemy
    /// whose origin seed differs from its spawn x.
    fn gravity_app() -> App {
        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(0.0, LANE_Y + 4.0, 0.0)),
            PlayerController::default(),
            GRAVITY_PROFILE,
            PlatformBody {
                grounded: true,
                ..PlatformBody::default()
            },
            PLAYER_COLLIDER,
            MovementOwner::PlayerController,
        ));
        world.spawn((
            Name::new("Ground"),
            Transform::from_translation(Vec3::new(0.0, -280.0, 0.0)),
            GROUND_COLLIDER,
        ));
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(100.0, LANE_Y, 0.0)),
            Pickup,
        ));
        world.spawn((
            Name::new("Goal"),
            Transform::from_translation(Vec3::new(200.0, LANE_Y, 0.0)),
            Goal,
        ));
        world.spawn((
            Name::new("Enemy"),
            Transform::from_translation(Vec3::new(600.0, LANE_Y, 0.0)),
            EnemyPatrol {
                speed: 60.0,
                patrol_range: 150.0,
            },
            EnemyDirection::default(),
            EnemyOrigin(620.0),
        ));
        reset_match_state(world);
        app
    }

    /// Settle, walk, jump (airborne), land, walk to pickup and goal.
    fn gravity_route() -> Vec<TickInput> {
        let mut route = vec![
            TickInput::NONE,
            TickInput::RIGHT,
            TickInput::RIGHT,
            TickInput {
                left: false,
                right: true,
                jump: true,
            },
        ];
        route.extend([TickInput::NONE; 14]);
        route.extend([TickInput::RIGHT; 8]);
        route
    }

    type GravityTrace = Vec<([f32; 3], [f32; 2], bool, u32, MatchOutcome)>;

    fn run_route(app: &mut App, route: &[TickInput]) -> GravityTrace {
        let mut trace = Vec::new();
        for input in route {
            tick_input(app, *input);
            let world = app.world();
            let player = entity_named(world, "Player");
            let pos = world
                .get::<Transform>(player)
                .unwrap()
                .translation
                .to_array();
            let body = *world.get::<PlatformBody>(player).unwrap();
            let state = world.resource::<MatchState>();
            trace.push((
                pos,
                body.velocity,
                body.grounded,
                state.score,
                state.outcome,
            ));
        }
        trace
    }

    fn assert_physics_restored(app: &App) {
        let world = app.world();
        let player = entity_named(world, "Player");
        assert_eq!(
            world.get::<PlatformProfile>(player).copied(),
            Some(GRAVITY_PROFILE),
            "platform profile (gravity/jump) survives restart"
        );
        assert!(
            world.get::<PlatformBody>(player).is_some(),
            "platform body survives restart"
        );
        assert_eq!(
            world.get::<PlatformCollider>(player).copied(),
            Some(PLAYER_COLLIDER),
            "actor collider incl. anchor survives restart"
        );
        assert_eq!(
            world.get::<MovementOwner>(player).copied(),
            Some(MovementOwner::PlayerController),
            "movement owner survives restart"
        );
        let ground = entity_named(world, "Ground");
        assert_eq!(
            world.get::<PlatformCollider>(ground).copied(),
            Some(GROUND_COLLIDER),
            "static surface collider survives restart"
        );
        let enemy = entity_named(world, "Enemy");
        assert_eq!(
            world.get::<EnemyOrigin>(enemy).copied(),
            Some(EnemyOrigin(620.0)),
            "enemy origin seed survives restart"
        );
    }

    #[test]
    fn restore_preserves_platform_physics_and_replays_the_winning_trace() {
        let mut app = gravity_app();
        let route = gravity_route();
        let baseline = run_route(&mut app, &route);
        let last = baseline.last().unwrap();
        assert_eq!(last.4, MatchOutcome::Win, "from-zero route wins: {last:?}");
        assert!(
            baseline
                .iter()
                .any(|(_, _, grounded, _, _)| *grounded && baseline[0].2),
            "actor settles grounded on the ground on the first ticks"
        );
        assert!(
            baseline
                .iter()
                .any(|(pos, _, _, _, _)| pos[1] > LANE_Y + 100.0),
            "route jumps: apex well above the lane"
        );

        // First restart: every physical component is back, the actor
        // re-lands grounded and jumps again, and the whole trace is
        // identical to the from-zero run.
        restore_match_state(app.world_mut());
        assert_physics_restored(&app);
        let after_restart = run_route(&mut app, &route);
        assert_eq!(
            after_restart, baseline,
            "trace after R is identical to the from-zero trace"
        );

        // Second consecutive restart (no ticks in between) restores
        // the same state again and replays the same trace.
        restore_match_state(app.world_mut());
        restore_match_state(app.world_mut());
        assert_physics_restored(&app);
        let after_second = run_route(&mut app, &route);
        assert_eq!(
            after_second, baseline,
            "trace after two consecutive restarts is identical"
        );
    }

    #[test]
    fn restore_on_a_legacy_scene_without_profile_replays_the_same_trace() {
        // AC3 control: a scene with no platform profile keeps the
        // legacy route after R (no profile is invented, the walk to
        // pickup+goal replays identically).
        let mut app = test_app();
        let world = app.world_mut();
        spawn_player(world, 0.0, 0.0);
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(100.0, 0.0, 0.0)),
            Pickup,
        ));
        world.spawn((
            Name::new("Goal"),
            Transform::from_translation(Vec3::new(200.0, 0.0, 0.0)),
            Goal,
        ));
        reset_match_state(world);
        let route = [TickInput::RIGHT; 10];
        let run = |app: &mut App| {
            let mut trace = Vec::new();
            for input in route {
                tick_input(app, input);
                let world = app.world();
                let player = entity_named(world, "Player");
                let pos = world
                    .get::<Transform>(player)
                    .unwrap()
                    .translation
                    .to_array();
                let state = world.resource::<MatchState>();
                trace.push((pos, state.score, state.outcome));
            }
            trace
        };
        let baseline = run(&mut app);
        assert_eq!(baseline.last().unwrap().2, MatchOutcome::Win);
        restore_match_state(app.world_mut());
        let player = entity_named(app.world(), "Player");
        assert!(
            app.world().get::<PlatformProfile>(player).is_none(),
            "legacy scene: restart does not invent a platform profile"
        );
        assert_eq!(run(&mut app), baseline, "legacy trace replays after R");
    }

    /// TASK-611 (AC2): a fast head-on crossing (relative speed
    /// 800 u/s: +80 u per 0.1 s physics tick, wider than the
    /// 64 u contact window) has ONE defined outcome per physics
    /// version, whatever the draw subdivision. At the declared
    /// 10 Hz tick both subdivisions sample the same tick-end
    /// positions and agree (the crossing falls between samples in
    /// this version; the relative sweep is TASK-636). Before the
    /// shared world-step clock the 60 Hz draws sampled mid-tick
    /// positions and latched a defeat the 10 Hz run never saw.
    #[test]
    fn fast_enemy_crossing_outcome_is_draw_frequency_independent() {
        fn crossing(draw_dt: f32, draws: usize) -> (MatchOutcome, f32) {
            let mut app = test_app();
            let world = app.world_mut();
            spawn_player(world, 0.0, 0.0);
            world.spawn((
                Name::new("Enemy"),
                Transform::from_translation(Vec3::new(360.0, 0.0, 0.0)),
                EnemyPatrol {
                    speed: 600.0,
                    patrol_range: 10_000.0,
                },
                EnemyDirection(-1.0),
                crate::components::EnemyOrigin(360.0),
            ));
            reset_match_state(world);
            for _ in 0..draws {
                apply_tick_input(app.world_mut(), &TickInput::RIGHT);
                set_manual_clock(app.world_mut(), Duration::from_secs_f32(draw_dt));
                app.update();
            }
            let world = app.world();
            let player = entity_named(world, "Player");
            (
                world.resource::<MatchState>().outcome,
                world.get::<Transform>(player).unwrap().translation.x,
            )
        }
        let (coarse_outcome, coarse_x) = crossing(DEFAULT_TICK_DT_SECS, 10);
        let (fine_outcome, fine_x) = crossing(1.0 / 60.0, 60);
        assert_eq!(
            coarse_outcome, fine_outcome,
            "same physics version, different draw subdivision: \
             10 Hz draws {coarse_outcome:?} vs 60 Hz draws {fine_outcome:?}"
        );
        assert!(
            (coarse_x - fine_x).abs() < 1e-3,
            "player x at t=1.0s: coarse {coarse_x} vs fine {fine_x}"
        );
    }
}
