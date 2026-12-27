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

/// Plain-data identity of a graph binding (TASK-596): which logic
/// graph asset, at which revision, an actor is bound to. The
/// Bevy `LogicBinding` component lives in `editor-bevy` (the
/// evaluator side); the shared runtime only carries these data
/// so the match snapshot can capture and restore the binding
/// link across a restart without depending on `editor-bevy`.
/// Absence means the actor has no graph binding.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct LogicBindingData {
    pub asset_id: String,
    pub version: u32,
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

/// Explicit platformer collider (TASK-578, PG-03 R16): half extents
/// and anchor offset in **world units** (the scene's px-like units —
/// the same units `Transform.translation` and `PlayerController`
/// speeds already use), never derived from a loaded texture or
/// sprite image size. The collider centre sits at
/// `entity.translation + anchor_offset`, so an author who anchors a
/// 48×24 body at its feet writes `anchor_offset: [0.0, 12.0]` with
/// `half_size: [24.0, 12.0]` and the feet are exactly on the entity
/// origin. `one_way` platforms are landed on from above only and
/// passed through from below/sides; solid colliders also bonk a
/// rising actor against their underside (see
/// [`crate::jump::platform_step`]).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct PlatformCollider {
    /// Half extents of the box, in world units (must be finite, > 0).
    pub half_size: [f32; 2],
    /// Offset of the collider centre from the entity origin, in
    /// world units. Explicit authored data — never inferred from
    /// sprite anchors or image sizes.
    pub anchor_offset: [f32; 2],
    /// `true`: land from above, pass through otherwise.
    /// `false`: solid top landing plus underside bonk.
    pub one_way: bool,
}

impl PlatformCollider {
    /// Validated constructor: `None` unless both half extents are
    /// finite and positive and the anchor offset is finite.
    pub fn new(half_size: [f32; 2], anchor_offset: [f32; 2], one_way: bool) -> Option<Self> {
        if half_size.iter().all(|v| v.is_finite() && *v > 0.0)
            && anchor_offset.iter().all(|v| v.is_finite())
        {
            Some(Self {
                half_size,
                anchor_offset,
                one_way,
            })
        } else {
            None
        }
    }

    /// World-space box of this collider at `translation`:
    /// `[left, right, top, bottom]`.
    pub fn world_box(&self, translation: [f32; 3]) -> [f32; 4] {
        let cx = translation[0] + self.anchor_offset[0];
        let cy = translation[1] + self.anchor_offset[1];
        [
            cx - self.half_size[0],
            cx + self.half_size[0],
            cy + self.half_size[1],
            cy - self.half_size[1],
        ]
    }
}

impl Default for PlatformCollider {
    /// 16×16 world-unit half extents (32×32 body, the sample sprite
    /// size), centred on the origin, solid. Only a fallback for a
    /// profile actor whose scene authored no explicit collider.
    fn default() -> Self {
        Self {
            half_size: [16.0, 16.0],
            anchor_offset: [0.0, 0.0],
            one_way: false,
        }
    }
}

/// Shared platformer physics profile (TASK-578): the authored,
/// per-actor constants every route (editor preview / Play, headless
/// SDK and `play-scene`, native `play-window`) integrates with the
/// same fixed step. Presence of this component on an actor opts it
/// out of the legacy impulse jump (TASK-555 characterisation) into
/// gravity + swept landing; legacy scenes without it keep the
/// legacy profile bit-for-bit — migration is optative, never
/// automatic.
///
/// Defaults deliberately equal the preview integrator's constants
/// (gravity 1400 u/s², terminal fall 900 u/s, jump impulse at
/// force 1.0 = 650 u/s, TASK-147/555): a profile actor's arc rises
/// ≈151 world units, the same arc the Play preview numbers pin, so
/// editor, SDK and Player predict one another.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct PlatformProfile {
    /// Gravity, world units/s².
    pub gravity: f32,
    /// Terminal fall speed, world units/s (positive bound).
    pub max_fall_speed: f32,
    /// Take-off velocity on a grounded jump, world units/s.
    pub jump_velocity: f32,
}

impl Default for PlatformProfile {
    fn default() -> Self {
        Self {
            gravity: 1400.0,
            max_fall_speed: 900.0,
            jump_velocity: 650.0,
        }
    }
}

/// Runtime velocity state of a [`PlatformProfile`] actor (like
/// [`EnemyDirection`], seeded at construction): horizontal velocity
/// is driven per tick by the owning route (player input ×
/// `PlayerController.speed`, or the logic route's `velocity_x`
/// outputs), vertical velocity is owned by the platform integrator
/// plus grounded jump/impulse launches. `grounded` is maintained by
/// the integrator every substep and gates the next launch — a
/// second jump is possible only after a landing sets it again.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct PlatformBody {
    /// Velocity in world units/s: `[vx, vy]`.
    pub velocity: [f32; 2],
    /// `true` while the collider rests on a landed top.
    pub grounded: bool,
}

impl Default for PlatformBody {
    fn default() -> Self {
        Self {
            velocity: [0.0, 0.0],
            grounded: false,
        }
    }
}

/// Authored health pool (TASK-614, BR-04): the single damage state
/// the `actuator.modify_health` route writes and the match outcome
/// reads. Presence opts an actor into health resolution: damage
/// deltas land only on the entity carrying this component (the
/// bound actor the recipe output names), clamped to
/// `clamp_min..=max`; reaching `clamp_min` defeats through
/// `MatchOutcome::LoseHealth` in the shared outcome phase.
/// Actors without it keep the pre-existing behaviour exactly
/// (hazard/enemy contact defeats, modify-health intents no-op).
///
/// `immunity_ticks` is the declared post-hit immunity window in
/// match ticks (0 = none declared): a hit accepted at tick `t`
/// ignores further damage while `tick < t + immunity_ticks`.
/// Sustained contact is governed by the sensor's rising-edge
/// policy (TASK-613), not re-applied here; this type only
/// arbitrates immunity and clamping for an accepted delta.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct Health {
    /// Current pool value (starts at `max` unless authored).
    pub current: f32,
    /// Ceiling a delta may raise the pool to (also the default
    /// starting value); clamped to at least `clamp_min`.
    pub max: f32,
    /// Floor a delta may lower the pool to; at or below it the
    /// actor is depleted (0.0 in the health recipe).
    pub clamp_min: f32,
    /// Declared immunity window in match ticks after an accepted
    /// hit; 0 declares no immunity.
    pub immunity_ticks: u64,
    /// Runtime: first tick at which damage applies again.
    pub immune_until_tick: u64,
}

impl Health {
    /// Pool at `current` of `max`, no declared immunity, floor 0.
    pub fn new(current: f32, max: f32) -> Self {
        let max = if max.is_finite() && max > 0.0 {
            max
        } else {
            1.0
        };
        Self {
            current: current.clamp(0.0, max).max(0.0),
            max,
            clamp_min: 0.0,
            immunity_ticks: 0,
            immune_until_tick: 0,
        }
    }

    /// True when the pool sits at or below its floor.
    pub fn is_depleted(&self) -> bool {
        self.current <= self.clamp_min
    }

    /// Apply one damage/heal delta at match `tick` (the single
    /// damage phase every consumer funnels through, TASK-614).
    /// Returns true when the delta was accepted. Non-finite
    /// deltas and damage inside a declared immunity window are
    /// rejected without touching the pool; an accepted hit arms
    /// the immunity window when one is declared.
    pub fn apply_delta(&mut self, delta: f32, tick: u64) -> bool {
        if !delta.is_finite() {
            return false;
        }
        if delta < 0.0 && tick < self.immune_until_tick {
            return false;
        }
        let ceiling = self.max.max(self.clamp_min);
        self.current = (self.current + delta).clamp(self.clamp_min, ceiling);
        if delta < 0.0 && self.immunity_ticks > 0 {
            self.immune_until_tick = tick.saturating_add(self.immunity_ticks);
        }
        true
    }
}

impl Default for Health {
    fn default() -> Self {
        Self::new(1.0, 1.0)
    }
}

fn field_f32(values: &Value, key: &str, fallback: f32) -> f32 {
    values
        .get(key)
        .and_then(Value::as_f64)
        .map(|v| v as f32)
        .filter(|v| v.is_finite())
        .unwrap_or(fallback)
}

/// Parse a `game.PlatformProfile` component's values. Missing or
/// non-finite fields fall back to [`PlatformProfile::default`];
/// physically meaningless values (non-positive gravity/terminal
/// fall/jump velocity) also fall back per field, so a malformed
/// scene degrades to the shared defaults instead of NaN physics.
pub fn parse_platform_profile(values: &Value) -> PlatformProfile {
    let default = PlatformProfile::default();
    let positive = |key: &str, fallback: f32| {
        let v = field_f32(values, key, fallback);
        if v > 0.0 { v } else { fallback }
    };
    PlatformProfile {
        gravity: positive("gravity", default.gravity),
        max_fall_speed: positive("max_fall_speed", default.max_fall_speed),
        jump_velocity: positive("jump_velocity", default.jump_velocity),
    }
}

/// Parse a `game.PlatformCollider` component's values
/// (`half_width`, `half_height`, `anchor_x`, `anchor_y`, `one_way`)
/// in world units. Invalid half extents fall back to
/// [`PlatformCollider::default`]; the anchor is explicit authored
/// data and is preserved whenever finite.
pub fn parse_platform_collider(values: &Value) -> PlatformCollider {
    let default = PlatformCollider::default();
    let half_size = [
        field_f32(values, "half_width", default.half_size[0]),
        field_f32(values, "half_height", default.half_size[1]),
    ];
    let anchor_offset = [
        field_f32(values, "anchor_x", default.anchor_offset[0]),
        field_f32(values, "anchor_y", default.anchor_offset[1]),
    ];
    let one_way = values
        .get("one_way")
        .and_then(Value::as_bool)
        .unwrap_or(default.one_way);
    PlatformCollider::new(half_size, anchor_offset, one_way).unwrap_or(PlatformCollider {
        anchor_offset,
        ..default
    })
}

/// Parse a `game.Health` component's values (TASK-614): missing
/// or non-finite fields fall back per field — `max` to 1.0,
/// `current` to `max`, `clamp_min` to 0.0, `immunity_ticks` to 0
/// (no declared immunity) — so a malformed scene degrades to a
/// one-hit pool instead of NaN health.
pub fn parse_health(values: &Value) -> Health {
    let max_raw = field_f32(values, "max", 1.0);
    let max = if max_raw.is_finite() && max_raw > 0.0 {
        max_raw
    } else {
        1.0
    };
    let clamp_min = field_f32(values, "clamp_min", 0.0);
    let current = field_f32(values, "current", max).clamp(clamp_min, max.max(clamp_min));
    let immunity_ticks = values
        .get("immunity_ticks")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Health {
        current,
        max,
        clamp_min,
        immunity_ticks,
        immune_until_tick: 0,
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
    /// TASK-578: optative platformer profile + explicit collider.
    /// `None` (legacy scenes) keeps the legacy impulse profile.
    pub platform_profile: Option<PlatformProfile>,
    pub platform_collider: Option<PlatformCollider>,
    /// TASK-614: authored health pool (`game.Health`), if declared.
    pub health: Option<Health>,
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
                "game.PlatformProfile" => {
                    resolved.platform_profile = Some(parse_platform_profile(values));
                }
                "game.PlatformCollider" => {
                    resolved.platform_collider = Some(parse_platform_collider(values));
                }
                "game.Health" => {
                    resolved.health = Some(parse_health(values));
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
        if let Some(profile) = self.platform_profile {
            cmd.insert(profile);
            // Authored placement is taken as resting (the preview
            // `Velocity` spawn precedent): the integrator's first
            // substeps prove or clear `grounded` this same tick.
            cmd.insert(PlatformBody {
                grounded: true,
                ..PlatformBody::default()
            });
        }
        if let Some(collider) = self.platform_collider {
            cmd.insert(collider);
        }
        if let Some(health) = self.health {
            cmd.insert(health);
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
        if let Some(profile) = self.platform_profile {
            entity.insert(profile);
            // Authored placement is taken as resting (the preview
            // `Velocity` spawn precedent): the integrator's first
            // substeps prove or clear `grounded` this same tick.
            entity.insert(PlatformBody {
                grounded: true,
                ..PlatformBody::default()
            });
        }
        if let Some(collider) = self.platform_collider {
            entity.insert(collider);
        }
        if let Some(health) = self.health {
            entity.insert(health);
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

// TASK-578: explicit-unit parsing + optative resolution.
#[cfg(test)]
mod platform_profile_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn profile_parse_defaults_match_preview_constants() {
        let profile = parse_platform_profile(&json!({}));
        assert_eq!(
            profile,
            PlatformProfile {
                gravity: 1400.0,
                max_fall_speed: 900.0,
                jump_velocity: 650.0,
            },
            "defaults equal the preview integrator constants (TASK-147)"
        );
        // Non-finite / non-positive authored values degrade per field.
        let degraded = parse_platform_profile(&json!({
            "gravity": -5.0, "max_fall_speed": 0.0, "jump_velocity": 700.0
        }));
        assert_eq!(degraded.gravity, 1400.0);
        assert_eq!(degraded.max_fall_speed, 900.0);
        assert_eq!(degraded.jump_velocity, 700.0);
    }

    #[test]
    fn collider_parse_keeps_explicit_anchor_and_units() {
        let collider = parse_platform_collider(&json!({
            "half_width": 24.0, "half_height": 12.0,
            "anchor_x": 0.0, "anchor_y": 12.0, "one_way": true
        }));
        assert_eq!(collider.half_size, [24.0, 12.0]);
        assert_eq!(collider.anchor_offset, [0.0, 12.0]);
        assert!(collider.one_way);
        // Feet-anchored body at translation y=100: bottom at 100.
        let world_box = collider.world_box([0.0, 100.0, 0.0]);
        assert_eq!(world_box[3], 100.0, "bottom = origin + anchor - half");
        assert_eq!(world_box[2], 124.0, "top");
        // Invalid extents fall back; finite anchor is preserved.
        let fallback = parse_platform_collider(&json!({
            "half_width": -1.0, "anchor_x": 3.0
        }));
        assert_eq!(fallback.half_size, [16.0, 16.0]);
        assert_eq!(fallback.anchor_offset, [3.0, 0.0]);
        assert_eq!(
            PlatformCollider::new([0.0, 1.0], [0.0, 0.0], false),
            None,
            "zero half extent is rejected by the validated constructor"
        );
    }

    #[test]
    fn from_components_resolves_profile_optatively() {
        let legacy = GameplayComponents::from_components(
            "Player",
            [("game.PlayerController", &json!({"speed": 200.0}))],
        );
        assert_eq!(legacy.platform_profile, None, "legacy scene: no profile");
        assert_eq!(legacy.platform_collider, None);

        let profiled = GameplayComponents::from_components(
            "Player",
            [
                ("game.PlatformProfile", &json!({"gravity": 1200.0})),
                ("game.PlatformCollider", &json!({"half_width": 20.0})),
            ],
        );
        assert_eq!(profiled.platform_profile.unwrap().gravity, 1200.0);
        assert_eq!(profiled.platform_profile.unwrap().jump_velocity, 650.0);
        assert_eq!(profiled.platform_collider.unwrap().half_size, [20.0, 16.0]);
    }
}
