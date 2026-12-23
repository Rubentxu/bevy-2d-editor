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
//!   not declare ([`EnemyDirection`], [`Pickup`]) together with the
//!   name rules that attach them ([`GameplayComponents`],
//!   [`insert_missing_gameplay_markers`]).
//!
//! Every spawn path consumes these helpers: the harness loader
//! (`spawn_scene_asset`), the editor preview's entity spawners, and
//! the exported-scene profile (which inserts the markers the generated
//! spawn code does not emit). No profile keeps its own copy of the
//! field extraction, defaults or marker heuristics.

use bevy::ecs::system::EntityCommands;
use bevy::ecs::world::EntityWorldMut;
use bevy::prelude::{Component, Entity, World};
use serde_json::Value;

/// Bevy mirror of `game.PlayerController` (see
/// `examples/platformer-minimal/schemas/game.PlayerController.schema.json`).
#[derive(Debug, Component, Clone, Copy, PartialEq)]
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

/// Bevy mirror of `game.EnemyPatrol` (see
/// `examples/platformer-minimal/schemas/game.EnemyPatrol.schema.json`).
#[derive(Debug, Component, Clone, Copy, PartialEq)]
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
#[derive(Debug, Component, Clone, Copy, PartialEq)]
pub struct EnemyDirection(pub f32);

impl Default for EnemyDirection {
    fn default() -> Self {
        Self(1.0) // start moving right
    }
}

/// Bevy mirror of `editor.Visible` (`{ "visible": bool }`).
#[derive(Debug, Component, Clone, Copy, PartialEq, Eq)]
pub struct Visible(pub bool);

impl Default for Visible {
    fn default() -> Self {
        Self(true)
    }
}

/// Captures the `editor.Sprite2D.asset` path so consumers can prove the
/// field round-trips without loading image data.
#[derive(Debug, Component, Clone, PartialEq, Eq, Default)]
pub struct EditorSpriteAsset(pub String);

/// Marker component for entities representing a collectible pickup.
#[derive(Debug, Component, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pickup;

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
        resolved
    }

    /// Insert every resolved component into a `Commands`-spawned
    /// entity (editor preview spawn paths).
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
    }

    /// Insert every resolved component into an already-spawned entity
    /// in a live `World` (harness loader, tests).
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
    }
}

/// Insert the runtime markers the generated spawn code cannot emit
/// into an already-spawned world: `EnemyDirection::default()` on
/// every `Enemy`-named entity lacking one, `Pickup` on every
/// `Pickup`-named entity lacking one. Same name rules as
/// [`GameplayComponents::from_components`], applied by scanning
/// `Name`s — the export profile's construction step (TASK-190).
pub fn insert_missing_gameplay_markers(world: &mut World) {
    let mut direction_targets: Vec<Entity> = Vec::new();
    let mut pickup_targets: Vec<Entity> = Vec::new();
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
    }
    for entity in direction_targets {
        world.entity_mut(entity).insert(EnemyDirection::default());
    }
    for entity in pickup_targets {
        world.entity_mut(entity).insert(Pickup);
    }
}
