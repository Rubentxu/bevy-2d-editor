//! Typed gameplay components and their document construction (TASK-190).
//!
//! These Bevy components mirror the editor schemas `game.PlayerController`
//! and `game.EnemyPatrol` declared by the canonical sample
//! (`examples/platformer-minimal/schemas/`). This crate is the single
//! source for:
//!
//! - the component types themselves (moved verbatim from the harness in
//!   TASK-190 so preview, headless and export share one definition),
//! - parsing their field values out of a document component
//!   ([`parse_player_controller`], [`parse_enemy_patrol`]) including the
//!   schema defaults, and
//! - the runtime-state markers the systems need but the document does
//!   not declare ([`EnemyDirection`], [`Pickup`], [`Hazard`], [`Goal`],
//!   [`EnemyOrigin`]) together with the name rules that attach them
//!   ([`GameplayComponents`], [`insert_missing_gameplay_markers`]).
//!
//! Every spawn path consumes these helpers: the harness loader
//! (`spawn_scene_asset`), the editor preview's entity spawners, and
//! the exported-scene profile (which inserts the markers the generated
//! spawn code does not emit). No profile keeps its own copy of the
//! field extraction, defaults or marker heuristics.

// TASK-392: Bevy ECS plumbing is execution (`bevy2d`); the component
// data types and document parsing below are pure interpretation and
// stay available without Bevy.
#[cfg(feature = "bevy2d")]
use bevy::ecs::system::EntityCommands;
#[cfg(feature = "bevy2d")]
use bevy::ecs::world::EntityWorldMut;
#[cfg(feature = "bevy2d")]
use bevy::prelude::{Component, Entity, World};
use serde_json::Value;

/// Bevy mirror of `game.PlayerController` (see
/// `examples/platformer-minimal/schemas/game.PlayerController.schema.json`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct PlayerController {
    pub speed: f32,
    pub jump_force: f32,
}

impl Default for PlayerController {
    fn default() -> Self {
        Self {
            speed: 200.0,
            jump_force: 400.0,
        }
    }
}

/// Explicit per-actor movement owner (TASK-576, PG-02 R16).
///
/// An actor can carry two movement routes: the legacy direct route
/// ([`PlayerController`] systems writing `Transform` from the shared
/// action input) and the logic route (`editor.LogicBinding` actuator
/// outputs accumulated into a velocity and integrated). Without an
/// owner both routes integrate the same actor and it moves twice.
/// `MovementOwner` names the single route allowed to move the actor;
/// the other route's systems skip the entity entirely.
///
/// Absence infers the owner from presence (legacy scenes unchanged):
/// player-only → [`MovementOwner::PlayerController`], logic-only →
/// [`MovementOwner::Logic`], neither → no owner. Both routes without
/// an explicit owner is ambiguous (see [`resolve_movement_owner`]):
/// the author must resolve it before export, and at runtime the
/// effective fallback is the legacy player route so the editor never
/// diverges from the headless/export profile (which has no velocity
/// integrator) for unresolved scenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub enum MovementOwner {
    /// The `game.PlayerController` direct route owns the actor.
    PlayerController,
    /// The logic-binding velocity route owns the actor.
    Logic,
}

/// Both movement routes present on one actor with no explicit
/// [`MovementOwner`]: resolution must be requested before export
/// (AC1) instead of silently applying two integrators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MovementAmbiguity {
    pub has_player_controller: bool,
    pub has_logic_binding: bool,
}

impl std::fmt::Display for MovementAmbiguity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ambiguous movement owner: actor carries both \
             game.PlayerController and editor.LogicBinding; assign an \
             explicit MovementOwner before export"
        )
    }
}

impl std::error::Error for MovementAmbiguity {}

/// Resolve the movement owner for one actor from its route presence
/// and any explicit [`MovementOwner`].
///
/// - explicit owner → that owner (`Ok(Some(..))`)
/// - player route only → `Ok(Some(PlayerController))` (legacy)
/// - logic route only → `Ok(Some(Logic))` (legacy)
/// - neither route → `Ok(None)`
/// - both routes, no explicit owner → `Err(MovementAmbiguity)`:
///   the caller (export gate, editor diagnosis) must ask for an
///   explicit resolution before proceeding.
pub fn resolve_movement_owner(
    has_player_controller: bool,
    has_logic_binding: bool,
    explicit: Option<MovementOwner>,
) -> Result<Option<MovementOwner>, MovementAmbiguity> {
    if let Some(owner) = explicit {
        return Ok(Some(owner));
    }
    match (has_player_controller, has_logic_binding) {
        (true, true) => Err(MovementAmbiguity {
            has_player_controller,
            has_logic_binding,
        }),
        (true, false) => Ok(Some(MovementOwner::PlayerController)),
        (false, true) => Ok(Some(MovementOwner::Logic)),
        (false, false) => Ok(None),
    }
}

/// The owner the runtime actually applies: [`resolve_movement_owner`]
/// with the single-integrator fallback for the ambiguous case (the
/// legacy player route), so an unresolved actor still moves exactly
/// once in Play/simulation while the ambiguity is surfaced by
/// [`resolve_movement_owner`] for resolution before export.
pub fn effective_movement_owner(
    has_player_controller: bool,
    has_logic_binding: bool,
    explicit: Option<MovementOwner>,
) -> Option<MovementOwner> {
    match resolve_movement_owner(has_player_controller, has_logic_binding, explicit) {
        Ok(owner) => owner,
        Err(_) => Some(MovementOwner::PlayerController),
    }
}

/// Bevy mirror of `game.EnemyPatrol` (see
/// `examples/platformer-minimal/schemas/game.EnemyPatrol.schema.json`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct EnemyPatrol {
    pub speed: f32,
    pub patrol_range: f32,
}

impl Default for EnemyPatrol {
    fn default() -> Self {
        Self {
            speed: 60.0,
            patrol_range: 150.0,
        }
    }
}

/// Per-entity patrol direction. Holds `+1.0` (right) or `-1.0` (left).
///
/// Attached to entities named `"Enemy"` (see [`is_enemy_entity_name`]);
/// the patrol system flips it at the `±patrol_range` boundary. This is
/// runtime state, not a document field: the sample schemas declare no
/// initial-direction field, so construction seeds it to `+1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct EnemyDirection(pub f32);

impl Default for EnemyDirection {
    fn default() -> Self {
        Self(1.0) // start moving right
    }
}

/// Bevy mirror of `editor.Visible` (`{ "visible": bool }`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct Visible(pub bool);

impl Default for Visible {
    fn default() -> Self {
        Self(true)
    }
}

/// Captures the `editor.Sprite2D.asset` path so consumers can prove the
/// field round-trips without loading image data.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct EditorSpriteAsset(pub String);

/// Marker component for entities representing a collectible pickup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct Pickup;

/// Marker component for entities that defeat the player on contact.
///
/// Attached by the [`is_hazard_entity_name`] rule (same construction
/// pattern as [`Pickup`]): the platformer kit declares no fielded
/// `game.*` schema for hazards — the Forest Adventure sample authors
/// them as plain named entities (`Hazard`, `HazardB`, …) — so, like
/// the pickup before it, the marker needs no document fields and the
/// name rule is the minimal discriminator (TASK-203, DEFECTS.md D3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct Hazard;

/// Marker component for the level-exit entity: reaching it with every
/// pickup collected wins the match (see
/// [`crate::match_state::match_outcome_system`]). Attached by the
/// [`is_goal_entity_name`] rule; fieldless like [`Pickup`]
/// (TASK-203, DEFECTS.md D2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct Goal;

/// Spawn x of a patrolling enemy: patrol bounds are
/// `EnemyOrigin.0 ± EnemyPatrol::patrol_range` (TASK-203, DEFECTS.md
/// D6 — previously absolute `±patrol_range` from the world origin).
///
/// Runtime state seeded at construction from the entity's spawn
/// transform ([`crate::loader`]-equivalent spawn paths and
/// [`insert_missing_gameplay_markers`]); the patrol system falls
/// back to the entity's current x on its first run when no origin
/// was seeded (editor preview spawners), which is the spawn
/// position because no gameplay tick runs before it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct EnemyOrigin(pub f32);

/// Parse a `game.PlayerController` component's values. Missing fields
/// fall back to the schema defaults ([`PlayerController::default`]).
pub fn parse_player_controller(values: &Value) -> PlayerController {
    let default = PlayerController::default();
    PlayerController {
        speed: values
            .get("speed")
            .and_then(Value::as_f64)
            .unwrap_or(f64::from(default.speed)) as f32,
        jump_force: values
            .get("jump_force")
            .and_then(Value::as_f64)
            .unwrap_or(f64::from(default.jump_force)) as f32,
    }
}

/// Parse a `game.EnemyPatrol` component's values. Missing fields fall
/// back to the schema defaults ([`EnemyPatrol::default`]).
pub fn parse_enemy_patrol(values: &Value) -> EnemyPatrol {
    let default = EnemyPatrol::default();
    EnemyPatrol {
        speed: values
            .get("speed")
            .and_then(Value::as_f64)
            .unwrap_or(f64::from(default.speed)) as f32,
        patrol_range: values
            .get("patrol_range")
            .and_then(Value::as_f64)
            .unwrap_or(f64::from(default.patrol_range)) as f32,
    }
}

/// Name rule for the patrol-direction marker: the sample declares no
/// `game.Pickup`/direction schema, so (as since G1) the entity name is
/// the discriminator. Kept here so every spawn path applies the same
/// rule.
pub fn is_enemy_entity_name(name: &str) -> bool {
    name == "Enemy"
}

/// Name rule for the pickup marker (see [`is_enemy_entity_name`]).
pub fn is_pickup_entity_name(name: &str) -> bool {
    name == "Pickup"
}

/// Name rule for the hazard marker (TASK-203): the authored sample
/// names its hazards `Hazard`, `HazardB`, … (one per spike patch),
/// so the rule is the `Hazard` prefix rather than an exact name —
/// the marker itself is a component, and match systems query the
/// component, never the name.
pub fn is_hazard_entity_name(name: &str) -> bool {
    name.starts_with("Hazard")
}

/// Name rule for the goal marker (TASK-203): exactly one `Goal` per
/// level in the sample.
pub fn is_goal_entity_name(name: &str) -> bool {
    name == "Goal"
}

/// The gameplay components one document entity carries, resolved by
/// [`GameplayComponents::from_components`]: the typed `game.*`
/// components parsed from its component values, plus the runtime
/// markers its name implies. This is the shared world-construction
/// step every profile runs when spawning from a document.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GameplayComponents {
    pub player_controller: Option<PlayerController>,
    pub enemy_patrol: Option<EnemyPatrol>,
    pub enemy_direction: Option<EnemyDirection>,
    pub pickup: bool,
    pub hazard: bool,
    pub goal: bool,
}

impl GameplayComponents {
    /// Resolve `name` + `(type_id, values)` pairs into gameplay
    /// components. Unknown type ids are ignored here; callers that
    /// diagnose unsupported shapes (the harness loader's spawn report)
    /// keep counting them on their own side.
    pub fn from_components<'a>(
        entity_name: &str,
        components: impl IntoIterator<Item = (&'a str, &'a Value)>,
    ) -> Self {
        let mut resolved = Self::default();
        for (type_id, values) in components {
            match type_id {
                "game.PlayerController" => {
                    resolved.player_controller = Some(parse_player_controller(values));
                }
                "game.EnemyPatrol" => {
                    resolved.enemy_patrol = Some(parse_enemy_patrol(values));
                }
                _ => {}
            }
        }
        if is_enemy_entity_name(entity_name) {
            resolved.enemy_direction = Some(EnemyDirection::default());
        }
        if is_pickup_entity_name(entity_name) {
            resolved.pickup = true;
        }
        if is_hazard_entity_name(entity_name) {
            resolved.hazard = true;
        }
        if is_goal_entity_name(entity_name) {
            resolved.goal = true;
        }
        resolved
    }

    /// Insert every resolved component into a `Commands`-spawned
    /// entity (editor preview spawn paths).
    #[cfg(feature = "bevy2d")]
    pub fn apply_to_commands(&self, cmd: &mut EntityCommands<'_>) {
        if let Some(player) = self.player_controller {
            cmd.insert(player);
        }
        if let Some(enemy) = self.enemy_patrol {
            cmd.insert(enemy);
        }
        if let Some(direction) = self.enemy_direction {
            cmd.insert(direction);
        }
        if self.pickup {
            cmd.insert(Pickup);
        }
        if self.hazard {
            cmd.insert(Hazard);
        }
        if self.goal {
            cmd.insert(Goal);
        }
    }

    /// Insert every resolved component into an already-spawned entity
    /// in a live `World` (harness loader, tests).
    #[cfg(feature = "bevy2d")]
    pub fn apply_to_entity(&self, entity: &mut EntityWorldMut<'_>) {
        if let Some(player) = self.player_controller {
            entity.insert(player);
        }
        if let Some(enemy) = self.enemy_patrol {
            entity.insert(enemy);
        }
        if let Some(direction) = self.enemy_direction {
            entity.insert(direction);
        }
        if self.pickup {
            entity.insert(Pickup);
        }
        if self.hazard {
            entity.insert(Hazard);
        }
        if self.goal {
            entity.insert(Goal);
        }
    }
}

/// Insert the runtime markers the generated spawn code cannot emit
/// into an already-spawned world: `EnemyDirection::default()` on
/// every `Enemy`-named entity lacking one, `Pickup` on every
/// `Pickup`-named entity lacking one, `Hazard`/`Goal` on every
/// hazard-/goal-named entity lacking one (TASK-203), and
/// `EnemyOrigin(spawn_x)` on every patrolling enemy lacking one.
/// Same name rules as [`GameplayComponents::from_components`],
/// applied by scanning `Name`s — the export profile's construction
/// step (TASK-190).
#[cfg(feature = "bevy2d")]
pub fn insert_missing_gameplay_markers(world: &mut World) {
    let mut direction_targets: Vec<Entity> = Vec::new();
    let mut pickup_targets: Vec<Entity> = Vec::new();
    let mut hazard_targets: Vec<Entity> = Vec::new();
    let mut goal_targets: Vec<Entity> = Vec::new();
    let mut origin_targets: Vec<(Entity, f32)> = Vec::new();
    for entity in world.iter_entities() {
        let entity = entity.id();
        let Some(name) = world.get::<bevy::prelude::Name>(entity) else {
            continue;
        };
        let name = name.as_str();
        if is_enemy_entity_name(name) && world.get::<EnemyDirection>(entity).is_none() {
            direction_targets.push(entity);
        }
        if is_pickup_entity_name(name) && world.get::<Pickup>(entity).is_none() {
            pickup_targets.push(entity);
        }
        if is_hazard_entity_name(name) && world.get::<Hazard>(entity).is_none() {
            hazard_targets.push(entity);
        }
        if is_goal_entity_name(name) && world.get::<Goal>(entity).is_none() {
            goal_targets.push(entity);
        }
        // Spawn origin for the relative patrol bounds (TASK-203):
        // seeded here, at construction, from the spawn transform.
        if world.get::<EnemyPatrol>(entity).is_some()
            && world.get::<EnemyOrigin>(entity).is_none()
            && let Some(transform) = world.get::<bevy::prelude::Transform>(entity)
        {
            origin_targets.push((entity, transform.translation.x));
        }
    }
    for entity in direction_targets {
        world.entity_mut(entity).insert(EnemyDirection::default());
    }
    for entity in pickup_targets {
        world.entity_mut(entity).insert(Pickup);
    }
    for entity in hazard_targets {
        world.entity_mut(entity).insert(Hazard);
    }
    for entity in goal_targets {
        world.entity_mut(entity).insert(Goal);
    }
    for (entity, origin_x) in origin_targets {
        world.entity_mut(entity).insert(EnemyOrigin(origin_x));
    }
}

// TASK-576: pure owner-resolution characterization (player / logic /
// both / neither, explicit wins, ambiguous runtime fallback).
#[cfg(test)]
mod movement_owner_tests {
    use super::*;

    #[test]
    fn resolution_matrix_player_logic_both_neither() {
        assert_eq!(
            resolve_movement_owner(true, false, None),
            Ok(Some(MovementOwner::PlayerController)),
            "player only keeps the legacy route"
        );
        assert_eq!(
            resolve_movement_owner(false, true, None),
            Ok(Some(MovementOwner::Logic)),
            "logic only keeps the velocity route"
        );
        assert_eq!(resolve_movement_owner(false, false, None), Ok(None));
        let ambiguous = resolve_movement_owner(true, true, None).unwrap_err();
        assert!(ambiguous.has_player_controller && ambiguous.has_logic_binding);
        assert!(
            ambiguous.to_string().contains("before export"),
            "diagnostic asks for resolution before export: {ambiguous}"
        );
    }

    #[test]
    fn explicit_owner_wins_and_ambiguous_falls_back_to_player() {
        assert_eq!(
            resolve_movement_owner(true, true, Some(MovementOwner::Logic)),
            Ok(Some(MovementOwner::Logic))
        );
        assert_eq!(
            resolve_movement_owner(true, true, Some(MovementOwner::PlayerController)),
            Ok(Some(MovementOwner::PlayerController))
        );
        assert_eq!(
            effective_movement_owner(true, true, None),
            Some(MovementOwner::PlayerController),
            "unresolved both-routes still integrates exactly once (legacy route)"
        );
        assert_eq!(effective_movement_owner(false, false, None), None);
    }
}
