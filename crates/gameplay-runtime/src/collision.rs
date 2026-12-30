//! Pickup collision system (moved verbatim from the harness, TASK-190).
//!
//! Despawns any entity carrying the
//! [`Pickup`](crate::components::Pickup) marker when the player
//! overlaps it within a fixed hitbox.
//!
//! TASK-569 (LUMI-15): collecting a pickup also spawns a short
//! burst of unnamed sprite fragments at the pickup position
//! ([`PickupBurst`] + [`pickup_burst_system`]) — the campaign's
//! procedural pickup effect, built only from the engine's existing
//! Sprite/Transform rendering (the repo ships no particle system).
//! Bursts carry no `Name`, so name-keyed snapshots, replay hashes
//! and the match score are unaffected; they live for
//! [`BURST_LIFE_SECS`] and then despawn.
//!
//! TASK-655 separates the two halves: the collision system
//! only decides contact, despawns and emits one
//! [`PickupCollected`] fact per collected pickup;
//! `pickup_burst_spawn_system` turns that fact into the
//! burst fragments (optionally: omit the presentation
//! systems, or disable them via [`PickupBurstEnabled`]), so
//! collection tick, score and outcome are identical with
//! effects on or off. The previous-position history is kept
//! in one pass over the pickups, reusing its `Local` storage:
//! survivors overwrite their entry in place, collected
//! pickups are removed as they are collected, and stale
//! entries are pruned by run generation — no per-tick set,
//! no second traversal after ordering a withdrawal.
//!
//! TASK-806 examines this effect without changing the
//! simulation: the replay core observes one collection's
//! instant, exact origin and live disappearance tick during
//! verified playback (`replay::observe_pickup_effects`, scope
//! declared in `replay::PICKUP_EFFECT_OBSERVATION_SCOPE`),
//! and restart/begin despawn burst remnants
//! (`match_state::restore_match_state` /
//! `reset_match_state`). What an author can parameterise
//! today ends at code: fragment count, lifetime and initial
//! size are the `BURST_*` constants above; the radial fan
//! speed, the gold tint and the linear shrink/fade curves
//! are literals in `burst_velocities` /
//! `spawn_pickup_burst` / `pickup_burst_system`. Nothing is
//! authorable per document, scene or pickup — there is no
//! emitter component or resource, no per-pickup override and
//! no editor surface, deliberately: inventing an emitter or
//! particle system to parameterise a six-fragment probe
//! would pre-empt the tool decision this effect exists to
//! inform. Changing the constants above is a code change;
//! because fragments never enter snapshots or digests it
//! cannot fork a replay or a score.

// TASK-392: the hitbox constant stays pure; plugin/system are
// `bevy2d` execution.
#[cfg(feature = "bevy2d")]
use bevy::prelude::*;

#[cfg(feature = "bevy2d")]
use crate::components::{Pickup, PlayerController};

/// Bevy plugin that wires `pickup_collision_system` into the `Update`
/// schedule.
#[cfg(feature = "bevy2d")]
pub struct PickupCollisionPlugin;

#[cfg(feature = "bevy2d")]
impl Plugin for PickupCollisionPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<PickupCollected>();
        app.add_systems(
            Update,
            (
                pickup_collision_system,
                pickup_burst_spawn_system.after(pickup_collision_system),
                pickup_burst_system.after(pickup_burst_spawn_system),
            )
                .chain(),
        );
    }
}

/// Lifetime of one pickup-burst fragment, in seconds (4 headless
/// ticks at the 0.1 s production step).
pub const BURST_LIFE_SECS: f32 = 0.4;

/// Fragments spawned per collected pickup.
pub const BURST_FRAGMENTS: usize = 6;

/// Initial fragment size (px, square) before the shrink-out.
pub const BURST_FRAGMENT_SIZE: f32 = 8.0;

/// One transient pickup-effect fragment (TASK-569): a sprite quad
/// flying radially from the collected pickup's position, shrinking
/// and fading over [`BURST_LIFE_SECS`]. Unnamed on purpose (see the
/// module docs).
#[cfg(feature = "bevy2d")]
#[derive(Debug, Clone, Copy, PartialEq, Component)]
pub struct PickupBurst {
    pub velocity: Vec2,
    pub age_secs: f32,
}

/// Fact emitted once per collected pickup (TASK-655): the
/// gameplay decision (despawn) is already queued by
/// [`pickup_collision_system`]; presentation consumes this
/// fact optionally (see [`pickup_burst_spawn_system`]). It
/// carries the pickup's position and sprite so the
/// presentation layer never needs the despawned entity.
#[cfg(feature = "bevy2d")]
#[derive(Debug, Clone, Message)]
pub struct PickupCollected {
    pub entity: Entity,
    pub position: Vec3,
    pub sprite: Option<Sprite>,
}

/// Presentation switch for pickup bursts (TASK-655): insert
/// with `enabled: false` to suppress burst fragments without
/// unregistering any system. Absent means enabled, so bare
/// registrations keep the TASK-569 behaviour.
#[cfg(feature = "bevy2d")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Resource)]
pub struct PickupBurstEnabled {
    pub enabled: bool,
}

#[cfg(feature = "bevy2d")]
impl Default for PickupBurstEnabled {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// Deterministic radial velocities for the burst fragments: evenly
/// spaced directions at a fixed speed, no RNG (same pickup, same
/// burst, every profile).
#[cfg(feature = "bevy2d")]
fn burst_velocities() -> [Vec2; BURST_FRAGMENTS] {
    const SPEED: f32 = 120.0;
    std::array::from_fn(|i| {
        let angle = std::f32::consts::TAU * i as f32 / BURST_FRAGMENTS as f32;
        Vec2::new(angle.cos(), angle.sin()) * SPEED
    })
}

/// Hitbox half-extent (px). The sample's sprites are 32×32, so 16 px
/// covers the central half. Generous for testing, narrow enough for
/// precision in normal play.
pub const PICKUP_HITBOX_HALF: f32 = 16.0;

/// Whether a declared step duration is the historical 0.1 s tick
/// ([`SimulationRulesVersion::Historical10Hz`], TASK-633)
/// (TASK-636): tolerance instead of exact equality because
/// profiles store the tick as `Duration::as_secs_f32`. The
/// historical version keeps the endpoint-only, reflect-then-move
/// sequences every pre-TASK-633 recording was produced under;
/// the current 60 Hz version (and any finer declared tick) gets
/// the distance-conserving patrol reflection and the relative
/// sweeps below.
pub fn is_historical_tick_dt(dt_secs: f32) -> bool {
    (dt_secs - crate::runtime::DEFAULT_TICK_DT_SECS).abs() < 1e-4
}

/// Contact edge policy (TASK-646): whether a relative position
/// exactly on a contact-box face counts as contact. One policy
/// governs both the endpoint (point) rule and the relative
/// sweep in the pickup collision and the match outcome, so a
/// pair at rest exactly on the edge reads the same on the first
/// tick (endpoint only, no history) and on every later tick
/// (the sweep sees the degenerate segment): before TASK-646
/// the point rule was strict (`|d| < half`) while the sweep
/// treated the box as closed, so exact-edge rest flipped from
/// no-contact to contact on tick 2 and a tangential graze
/// registered through the sweep alone.
///
/// Versioning: the historical 0.1 s tick keeps its
/// endpoint-only strict rule verbatim (no sweep, replays
/// unchanged — [`is_historical_tick_dt`]); the current version
/// (and bare registrations) shares [`CONTACT_EDGE_POLICY`]
/// between point rule and sweep. The strict edge creates no
/// new contacts over the historical point rule — it only
/// removes sweep-only touches of the face — so the TASK-643
/// level-3 crossing, which enters the box interior, is
/// unaffected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactEdgePolicy {
    /// Open box: the face itself is not contact (`|d| < half`).
    Strict,
    /// Closed box: touching the face is contact (`|d| <= half`).
    Inclusive,
}

impl ContactEdgePolicy {
    /// Endpoint (point) contact for an offset already reduced
    /// to per-axis absolute values against `half`: Strict is
    /// `abs_x < half.0 && abs_y < half.1`, Inclusive admits the
    /// faces (`<=`).
    pub fn point_within_box(self, abs_x: f32, abs_y: f32, half: (f32, f32)) -> bool {
        match self {
            ContactEdgePolicy::Strict => abs_x < half.0 && abs_y < half.1,
            ContactEdgePolicy::Inclusive => abs_x <= half.0 && abs_y <= half.1,
        }
    }

    /// Relative-sweep contact under this edge policy: does the
    /// segment `from → to` meet the box centred on the origin
    /// with the given half-extents? Strict requires a point of
    /// the segment strictly inside the box (a tangential graze,
    /// an endpoint on the face, or rest on the face do not
    /// count, matching [`Self::point_within_box`]); Inclusive
    /// counts any touch of the closed box.
    pub fn segment_crosses(self, from: (f32, f32), to: (f32, f32), half: (f32, f32)) -> bool {
        match self {
            ContactEdgePolicy::Strict => segment_crosses_open_box(from, to, half),
            ContactEdgePolicy::Inclusive => segment_crosses_closed_box(from, to, half),
        }
    }
}

/// The contact edge policy of the current tick version
/// (TASK-646), shared by the pickup endpoint rule and sweep
/// and by the match hazard/enemy/goal point rule and sweep.
/// The historical 10 Hz version evaluates the same strict
/// point rule without any sweep (see [`is_historical_tick_dt`]),
/// so historical recordings reproduce verbatim.
pub const CONTACT_EDGE_POLICY: ContactEdgePolicy = ContactEdgePolicy::Strict;

/// Slab test: does the segment `from → to` intersect the closed
/// box centred on the origin with the given half-extents
/// (TASK-636)? Touching counts as intersecting. This is the
/// shared relative-sweep geometry: callers pass the motion of
/// the target relative to the actor (`prev_target - prev_actor`
/// → `target - actor`), so a step that crosses a hitbox
/// completely — outside at both endpoints — still registers,
/// while a near pass whose segment stays outside does not.
/// O(1) per pair; the sweep only runs where the endpoint rule
/// already missed.
///
/// TASK-646: this public helper keeps the closed-box
/// ([`ContactEdgePolicy::Inclusive`]) contract the TASK-636
/// positional sensors consume. The pickup and match contacts
/// use [`CONTACT_EDGE_POLICY`] (strict) instead, so their point
/// rule and sweep share one edge policy.
pub fn segment_crosses_box(from: (f32, f32), to: (f32, f32), half: (f32, f32)) -> bool {
    ContactEdgePolicy::Inclusive.segment_crosses(from, to, half)
}

/// Closed-box slab test (the pre-TASK-646 body, verbatim):
/// touching the face counts as intersecting.
fn segment_crosses_closed_box(from: (f32, f32), to: (f32, f32), half: (f32, f32)) -> bool {
    let mut t_min = 0.0f32;
    let mut t_max = 1.0f32;
    for (start, end, extent) in [(from.0, to.0, half.0), (from.1, to.1, half.1)] {
        let delta = end - start;
        if delta.abs() <= f32::EPSILON {
            if start.abs() > extent {
                return false;
            }
            continue;
        }
        let mut t1 = (-extent - start) / delta;
        let mut t2 = (extent - start) / delta;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        t_min = t_min.max(t1);
        t_max = t_max.min(t2);
        if t_min > t_max {
            return false;
        }
    }
    true
}

/// Open-box slab test (TASK-646): contact iff some point of the
/// segment lies strictly inside the box — the swept form of
/// [`ContactEdgePolicy::Strict::point_within_box`]. A
/// tangential graze, an endpoint exactly on a face and exact
/// rest on the face/corner therefore never register, while a
/// segment entering the interior (a full crossing, or ending
/// strictly inside) does.
fn segment_crosses_open_box(from: (f32, f32), to: (f32, f32), half: (f32, f32)) -> bool {
    let mut t_min = f32::NEG_INFINITY;
    let mut t_max = f32::INFINITY;
    for (start, end, extent) in [(from.0, to.0, half.0), (from.1, to.1, half.1)] {
        let delta = end - start;
        if delta.abs() <= f32::EPSILON {
            if start.abs() >= extent {
                return false;
            }
            continue;
        }
        let mut t1 = (-extent - start) / delta;
        let mut t2 = (extent - start) / delta;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        t_min = t_min.max(t1);
        t_max = t_max.min(t2);
    }
    t_min.max(0.0) < t_max.min(1.0)
}

/// Despawns every `Pickup` entity within `PICKUP_HITBOX_HALF` of the
/// player in both axes.
///
/// The system tolerates zero or multiple players (uses `single()`,
/// which returns Err if the query doesn't match exactly one). The
/// sample declares exactly one Player entity, so this is the natural
/// shape. If the count diverges, the system is a no-op.
///
/// TASK-636: under every tick version except the historical
/// 0.1 s one, a pickup the player step crossed completely
/// (outside the hitbox at both endpoints) is collected through
/// the relative sweep ([`segment_crosses_box`] on
/// `prev_pickup - prev_player → pickup - player`); a near pass
/// whose segment stays outside collects nothing. Previous
/// positions live in `Local` state keyed by entity — a respawned
/// player or pickup (new `Entity` ids after a match restore)
/// has no previous entry and falls back to the endpoint rule
/// for its first step, so a restore teleport can never sweep.
/// The historical version keeps the endpoint-only rule verbatim.
///
/// TASK-646: endpoint and sweep share [`CONTACT_EDGE_POLICY`]
/// (strict), so exact-edge rest reads identically with and
/// without sweep history; the historical version already
/// evaluated that same point rule alone.
///
/// TASK-655: presentation is separated from gameplay. This
/// system decides contact, queues the despawn (flushed before
/// the match recount, unchanged) and writes one
/// [`PickupCollected`] fact per collected pickup; it spawns
/// no sprites. [`pickup_burst_spawn_system`] creates the
/// burst fragments from that fact, and profiles may omit the
/// presentation systems (or disable them via
/// [`PickupBurstEnabled`]) without changing the collection
/// tick, the score or the outcome. The previous-position
/// history is maintained in this same single pass: survivors
/// overwrite their `Local` entry in place (reusing its
/// allocation — no per-tick set, no second traversal after
/// ordering a withdrawal), collected pickups are removed as
/// they are collected, and each entry carries the run
/// generation that wrote it, so only the immediately
/// previous run's entry can feed the sweep and stale entries
/// (externally despawned or restored-away entities) are
/// pruned whenever the map outgrows the survivor count.
#[cfg(feature = "bevy2d")]
#[allow(clippy::too_many_arguments)]
pub fn pickup_collision_system(
    mut commands: Commands,
    mut collected: MessageWriter<PickupCollected>,
    clock: Option<Res<crate::runtime::WorldStepClock>>,
    mut prev_player: Local<Option<(Entity, Vec2)>>,
    mut prev_pickups: Local<std::collections::HashMap<Entity, (Vec2, u64)>>,
    mut history_generation: Local<u64>,
    q_player: Query<(Entity, &Transform), With<PlayerController>>,
    q_pickups: Query<(Entity, &Transform, Option<&Sprite>), With<Pickup>>,
) {
    let sweep = match clock.as_deref() {
        Some(clock) if clock.ticks_this_run() > 0 => !is_historical_tick_dt(clock.tick_dt()),
        // Bare registrations declare no tick version (every
        // recorded/profile run installs the clock): the sweep
        // applies, matching the sensor producer's bare mode.
        _ => true,
    };
    let Ok((player_e, player_t)) = q_player.single() else {
        *prev_player = None;
        prev_pickups.clear();
        return;
    };
    *history_generation += 1;
    let generation = *history_generation;
    let px = player_t.translation.x;
    let py = player_t.translation.y;
    let player_prev = match prev_player.as_ref() {
        Some((e, p)) if *e == player_e => Some(*p),
        _ => None,
    };
    let mut survivors = 0usize;
    for (pickup_e, pickup_t, pickup_sprite) in &q_pickups {
        let dx = (px - pickup_t.translation.x).abs();
        let dy = (py - pickup_t.translation.y).abs();
        let endpoint =
            CONTACT_EDGE_POLICY.point_within_box(dx, dy, (PICKUP_HITBOX_HALF, PICKUP_HITBOX_HALF));
        let crossed = !endpoint
            && sweep
            && player_prev.is_some_and(|pp| {
                prev_pickups
                    .get(&pickup_e)
                    .is_some_and(|(pickup_prev, stamped)| {
                        *stamped + 1 == generation && {
                            let from = (pickup_prev.x - pp.x, pickup_prev.y - pp.y);
                            let to = (pickup_t.translation.x - px, pickup_t.translation.y - py);
                            CONTACT_EDGE_POLICY.segment_crosses(
                                from,
                                to,
                                (PICKUP_HITBOX_HALF, PICKUP_HITBOX_HALF),
                            )
                        }
                    })
            });
        if endpoint || crossed {
            commands.entity(pickup_e).despawn();
            collected.write(PickupCollected {
                entity: pickup_e,
                position: pickup_t.translation,
                sprite: pickup_sprite.cloned(),
            });
            prev_pickups.remove(&pickup_e);
        } else {
            survivors += 1;
            prev_pickups.insert(pickup_e, (pickup_t.translation.truncate(), generation));
        }
    }
    // Prune entries the pass did not refresh (externally
    // despawned or restored-away entities) so no retired
    // pickup remains in the next run's history. In steady
    // state the map holds exactly the survivors and this is
    // skipped.
    if prev_pickups.len() > survivors {
        prev_pickups.retain(|_, (_, stamped)| *stamped == generation);
    }
    *prev_player = Some((player_e, Vec2::new(px, py)));
}

/// Spawn the pickup burst fragments at `origin`: unnamed sprite
/// quads reusing the pickup's own sprite (image/atlas when the
/// profile loaded one, e.g. the preview) tinted gold, sized
/// [`BURST_FRAGMENT_SIZE`] regardless of the pickup's scale.
#[cfg(feature = "bevy2d")]
fn spawn_pickup_burst(commands: &mut Commands, origin: Vec3, pickup_sprite: Option<&Sprite>) {
    let base = pickup_sprite.cloned().unwrap_or_default();
    for velocity in burst_velocities() {
        let mut sprite = base.clone();
        sprite.color = Color::srgba(0.95, 0.85, 0.2, 1.0);
        sprite.custom_size = Some(Vec2::splat(BURST_FRAGMENT_SIZE));
        commands.spawn((
            Transform::from_translation(origin),
            sprite,
            PickupBurst {
                velocity,
                age_secs: 0.0,
            },
        ));
    }
}

/// Spawn the burst fragments for every [`PickupCollected`]
/// fact emitted since the last run (TASK-655): the
/// presentation half of pickup collection, ordered after
/// [`pickup_collision_system`] and before
/// [`pickup_burst_system`] in every registration (the chain
/// flushes the spawns so fragments age on their spawn tick,
/// exactly as when the collision system spawned them
/// directly). Profiles that register no burst systems get
/// no fragments and identical gameplay;
/// [`PickupBurstEnabled`] with `enabled: false` drains the
/// facts without spawning.
#[cfg(feature = "bevy2d")]
pub fn pickup_burst_spawn_system(
    mut commands: Commands,
    enabled: Option<Res<PickupBurstEnabled>>,
    mut collected: MessageReader<PickupCollected>,
) {
    let enabled = enabled.as_deref().is_none_or(|e| e.enabled);
    for fact in collected.read() {
        if enabled {
            spawn_pickup_burst(&mut commands, fact.position, fact.sprite.as_ref());
        }
    }
}

/// Advance pickup-burst fragments: straight-line flight, linear
/// shrink + fade, despawn at [`BURST_LIFE_SECS`]. Ordered after
/// [`pickup_burst_spawn_system`] in every registration (headless
/// bundle, plugin, preview Play chain); a fragment spawned this
/// tick ages by this tick's delta like any other.
///
/// TASK-611: under the shared step clock fragments age by whole
/// physics ticks (`ticks_this_run × tick_dt`), so a burst's life
/// in ticks — not in draw frames — is the same in every profile.
/// Bare registrations without the clock keep the raw delta.
#[cfg(feature = "bevy2d")]
pub fn pickup_burst_system(
    time: Res<Time>,
    clock: Option<Res<crate::runtime::WorldStepClock>>,
    mut commands: Commands,
    mut q: Query<(Entity, &mut Transform, &mut Sprite, &mut PickupBurst)>,
) {
    let dt = match clock.as_deref() {
        Some(clock) if clock.ticks_this_run() > 0 => {
            clock.ticks_this_run() as f32 * clock.tick_dt()
        }
        _ => time.delta_secs(),
    };
    for (entity, mut transform, mut sprite, mut burst) in &mut q {
        burst.age_secs += dt;
        if burst.age_secs >= BURST_LIFE_SECS {
            commands.entity(entity).despawn();
            continue;
        }
        transform.translation += (burst.velocity * dt).extend(0.0);
        let frac = 1.0 - burst.age_secs / BURST_LIFE_SECS;
        sprite.custom_size = Some(Vec2::splat(BURST_FRAGMENT_SIZE * frac));
        sprite.color = Color::srgba(0.95, 0.85, 0.2, frac);
    }
}

#[cfg(all(test, feature = "bevy2d"))]
mod tests {
    use super::*;
    use crate::components::PlayerController;
    use crate::runtime::{
        DEFAULT_TICK_DT_SECS, TickInput, add_manual_update_stack, apply_tick_input,
        set_manual_clock,
    };
    use std::time::Duration;

    fn burst_app() -> App {
        let mut app = App::new();
        add_manual_update_stack(
            &mut app,
            Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
            true,
        );
        app.update(); // warm-up on the empty world
        app
    }

    fn tick(app: &mut App) {
        apply_tick_input(app.world_mut(), &TickInput::NONE);
        set_manual_clock(
            app.world_mut(),
            Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
        );
        app.update();
    }

    fn app_at(tick_dt: Duration) -> App {
        let mut app = App::new();
        add_manual_update_stack(&mut app, tick_dt, true);
        app.update(); // warm-up on the empty world
        app
    }

    fn tick_at(app: &mut App, tick_dt: Duration) {
        apply_tick_input(app.world_mut(), &TickInput::NONE);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();
    }

    fn pickup_count(app: &App) -> usize {
        let world = app.world();
        world
            .iter_entities()
            .filter(|e| world.get::<crate::components::Pickup>(e.id()).is_some())
            .count()
    }

    fn teleport_player(app: &mut App, x: f32, y: f32) {
        let world = app.world_mut();
        let player = world
            .iter_entities()
            .find_map(|e| {
                let e = e.id();
                world
                    .get::<Name>(e)
                    .is_some_and(|n| n.as_str() == "Player")
                    .then_some(e)
            })
            .expect("player");
        world.get_mut::<Transform>(player).unwrap().translation = Vec3::new(x, y, 0.0);
    }

    fn crossing_app(tick_dt: Duration, y: f32) -> App {
        let mut app = app_at(tick_dt);
        let world = app.world_mut();
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(-100.0, y, 0.0)),
            PlayerController::default(),
        ));
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
            Sprite::default(),
            crate::components::Pickup,
        ));
        app
    }

    /// TASK-636 (AC2, red before the fix): at the 60 Hz tick a
    /// player step that crosses the pickup completely
    /// (both endpoints outside the hitbox) collects it through
    /// the relative sweep.
    #[test]
    fn pickup_crossed_between_60hz_steps_is_collected() {
        let tick = Duration::from_secs_f32(1.0 / 60.0);
        let mut app = crossing_app(tick, 0.0);
        tick_at(&mut app, tick); // establishes the previous position, no contact
        assert_eq!(pickup_count(&app), 1, "outside before the crossing step");
        teleport_player(&mut app, 100.0, 0.0);
        tick_at(&mut app, tick);
        assert_eq!(
            pickup_count(&app),
            0,
            "the step crossed the pickup end to end: swept collection"
        );
    }

    /// TASK-636 (AC2 negative): a near trajectory that never
    /// enters the hitbox (parallel pass above it and a diagonal
    /// corner pass) collects nothing at 60 Hz.
    #[test]
    fn pickup_near_miss_between_60hz_steps_collects_nothing() {
        let tick = Duration::from_secs_f32(1.0 / 60.0);
        let mut app = crossing_app(tick, 40.0);
        tick_at(&mut app, tick);
        teleport_player(&mut app, 100.0, 40.0);
        tick_at(&mut app, tick);
        assert_eq!(pickup_count(&app), 1, "parallel pass 24px above the hitbox");

        let mut app = crossing_app(tick, 60.0);
        tick_at(&mut app, tick);
        teleport_player(&mut app, 100.0, 20.0);
        tick_at(&mut app, tick);
        assert_eq!(
            pickup_count(&app),
            1,
            "diagonal corner pass stays outside the hitbox"
        );
    }

    /// TASK-646 helper: player at rest at `(dx, dy)` from a
    /// pickup at the origin, at the given tick.
    fn resting_app(tick_dt: Duration, dx: f32, dy: f32) -> App {
        let mut app = app_at(tick_dt);
        let world = app.world_mut();
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(dx, dy, 0.0)),
            PlayerController::default(),
        ));
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
            Sprite::default(),
            crate::components::Pickup,
        ));
        app
    }

    /// TASK-646 (AC1, red before the fix): at 60 Hz a player at
    /// rest exactly on the hitbox face (and at the corner) must
    /// read the same on the first tick (endpoint only, no
    /// history) and the second (degenerate sweep): no contact
    /// either tick. At ±0.01 around each half-extent the verdict
    /// is likewise stable from tick 1.
    #[test]
    fn pickup_edge_rest_is_stable_over_first_60hz_ticks() {
        let tick = Duration::from_secs_f32(1.0 / 60.0);
        let half = PICKUP_HITBOX_HALF;
        // (dx, dy, collected) at rest, asserted on both ticks.
        let cases = [
            (half, 0.0, false),
            (0.0, half, false),
            (half, half, false),
            (-half, 0.0, false),
            (0.0, -half, false),
            (half - 0.01, 0.0, true),
            (0.0, half - 0.01, true),
            (half - 0.01, half - 0.01, true),
            (half + 0.01, 0.0, false),
            (0.0, half + 0.01, false),
            (half + 0.01, half + 0.01, false),
        ];
        for (dx, dy, collected) in cases {
            let mut app = resting_app(tick, dx, dy);
            tick_at(&mut app, tick);
            assert_eq!(
                pickup_count(&app) == 0,
                collected,
                "rest at ({dx}, {dy}): first tick verdict"
            );
            tick_at(&mut app, tick);
            assert_eq!(
                pickup_count(&app) == 0,
                collected,
                "rest at ({dx}, {dy}): second tick must match the first"
            );
        }
    }

    /// TASK-646 (AC1/AC2 negative): a 60 Hz pass grazing the
    /// hitbox face exactly (and one 0.01 outside it) never
    /// enters the box interior, so it collects nothing; the
    /// full crossings of TASK-636 still collect (covered there).
    #[test]
    fn pickup_tangential_edge_pass_collects_nothing_at_60hz() {
        let tick = Duration::from_secs_f32(1.0 / 60.0);
        let half = PICKUP_HITBOX_HALF;
        for y in [half, half + 0.01] {
            let mut app = crossing_app(tick, y);
            tick_at(&mut app, tick);
            teleport_player(&mut app, 100.0, y);
            tick_at(&mut app, tick);
            assert_eq!(
                pickup_count(&app),
                1,
                "pass at y={y} never enters the hitbox interior"
            );
        }
    }

    /// TASK-646 guard: the historical 10 Hz version keeps the
    /// strict endpoint rule at exact-edge rest (replays
    /// unchanged): the pickup is never collected.
    #[test]
    fn pickup_edge_rest_at_historical_10hz_never_collects() {
        let tick = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
        let mut app = resting_app(tick, PICKUP_HITBOX_HALF, 0.0);
        tick_at(&mut app, tick);
        tick_at(&mut app, tick);
        assert_eq!(pickup_count(&app), 1, "historical endpoint rule, unchanged");
    }

    /// TASK-636 (AC3 guard): the historical 10 Hz tick keeps the
    /// endpoint-only rule, so historical recordings reproduce.
    #[test]
    fn pickup_crossing_at_historical_10hz_keeps_endpoint_rule() {
        let tick = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
        let mut app = crossing_app(tick, 0.0);
        tick_at(&mut app, tick);
        teleport_player(&mut app, 100.0, 0.0);
        tick_at(&mut app, tick);
        assert_eq!(
            pickup_count(&app),
            1,
            "historical version: endpoint sampling only, unchanged"
        );
    }

    fn burst_count(app: &App) -> usize {
        let world = app.world();
        world
            .iter_entities()
            .filter(|e| world.get::<PickupBurst>(e.id()).is_some())
            .count()
    }

    #[test]
    fn collecting_a_pickup_spawns_burst_that_flies_shrinks_and_expires() {
        let mut app = burst_app();
        let world = app.world_mut();
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            PlayerController::default(),
        ));
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            Sprite::default(),
            crate::components::Pickup,
        ));

        tick(&mut app);
        assert_eq!(
            burst_count(&app),
            BURST_FRAGMENTS,
            "collection tick spawns the burst fragments"
        );
        // Fragments are unnamed: the name-keyed snapshot sees only
        // the surviving Player (the Pickup is gone, no burst names).
        let snapshot = crate::runtime::snapshot_scene(app.world());
        assert_eq!(
            snapshot.entities.keys().collect::<Vec<_>>(),
            ["Player"],
            "bursts must not enter snapshots: {:?}",
            snapshot.entities.keys().collect::<Vec<_>>()
        );
        // Life is 0.4 s at 0.1 s/tick: fragments moved/shrank this
        // tick (age 0.1 after the spawn tick's burst step).
        {
            let world = app.world();
            let mut seen = 0;
            for entity in world.iter_entities() {
                let entity = entity.id();
                let (Some(t), Some(sprite), Some(burst)) = (
                    world.get::<Transform>(entity),
                    world.get::<Sprite>(entity),
                    world.get::<PickupBurst>(entity),
                ) else {
                    continue;
                };
                seen += 1;
                assert!(
                    (burst.age_secs - 0.1).abs() < 1e-4,
                    "age {}",
                    burst.age_secs
                );
                assert!(
                    t.translation.x != 10.0 || t.translation.y != 0.0,
                    "fragment with velocity {} must have moved from the pickup point",
                    burst.velocity
                );
                let size = sprite.custom_size.expect("burst sprite carries a size");
                assert!(
                    size.x < BURST_FRAGMENT_SIZE && size.x > 0.0,
                    "fragment shrinks over its life: {size:?}"
                );
            }
            assert_eq!(seen, BURST_FRAGMENTS);
        }
        // Three more ticks reach age 0.4: every fragment expires.
        for _ in 0..3 {
            tick(&mut app);
        }
        assert_eq!(burst_count(&app), 0, "bursts despawn at end of life");
    }

    /// TASK-655 (AC1): with effects enabled or disabled via
    /// [`PickupBurstEnabled`] the collection tick, score and
    /// win tick coincide; only the fragments differ (exactly
    /// one burst per collected pickup when enabled).
    #[test]
    fn effects_toggle_keeps_collection_tick_score_and_win() {
        let tick_dt = Duration::from_secs_f32(1.0 / 60.0);
        let run = |enabled: bool| {
            let mut app = app_at(tick_dt);
            app.world_mut()
                .insert_resource(PickupBurstEnabled { enabled });
            let world = app.world_mut();
            world.spawn((
                Name::new("Player"),
                Transform::from_translation(Vec3::ZERO),
                PlayerController::default(),
            ));
            world.spawn((
                Name::new("Pickup"),
                Transform::from_translation(Vec3::ZERO),
                Sprite::default(),
                crate::components::Pickup,
            ));
            world.spawn((
                Name::new("Goal"),
                Transform::from_translation(Vec3::ZERO),
                crate::components::Goal,
            ));
            crate::match_state::reset_match_state(world);
            assert_eq!(pickup_count(&app), 1, "pickup present before the tick");
            tick_at(&mut app, tick_dt);
            let state = app
                .world()
                .resource::<crate::match_state::MatchState>()
                .clone();
            (
                pickup_count(&app),
                state.score,
                state.outcome,
                state.outcome_tick,
                burst_count(&app),
            )
        };
        let on = run(true);
        let off = run(false);
        assert_eq!(on.0, 0, "collection tick: despawned with effects on");
        assert_eq!(off.0, 0, "same collection tick with effects off");
        assert_eq!(on.1, 1, "score with effects on");
        assert_eq!(off.1, 1, "same score with effects off");
        assert_eq!(on.2, crate::match_state::MatchOutcome::Win);
        assert_eq!(off.2, on.2, "same outcome");
        assert_eq!(on.3, Some(1), "win lands on the first tick after reset");
        assert_eq!(off.3, on.3, "same win tick with effects off");
        assert_eq!(on.4, BURST_FRAGMENTS, "exactly one burst with effects on");
        assert_eq!(off.4, 0, "no fragments with effects off");
    }

    /// TASK-655: the fact is emitted even when no presentation
    /// system is registered (gameplay without effects): the
    /// bare collision registration despawns on the same tick
    /// and emits exactly one [`PickupCollected`] per pickup.
    #[test]
    fn pickup_fact_emitted_without_any_presentation_system() {
        #[derive(Resource, Default)]
        struct CollectedLog(Vec<Entity>);

        fn log_collected(mut log: ResMut<CollectedLog>, mut facts: MessageReader<PickupCollected>) {
            log.0.extend(facts.read().map(|fact| fact.entity));
        }

        let mut app = App::new();
        app.init_resource::<CollectedLog>();
        app.add_message::<PickupCollected>();
        app.add_systems(
            Update,
            (
                pickup_collision_system,
                log_collected.after(pickup_collision_system),
            )
                .chain(),
        );
        let world = app.world_mut();
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
            PlayerController::default(),
        ));
        let pickup = world
            .spawn((
                Name::new("Pickup"),
                Transform::from_translation(Vec3::new(10.0, 0.0, 0.0)),
                Sprite::default(),
                crate::components::Pickup,
            ))
            .id();
        app.update();
        assert_eq!(
            pickup_count(&app),
            0,
            "despawned with no burst systems registered"
        );
        assert_eq!(
            app.world().resource::<CollectedLog>().0,
            [pickup],
            "exactly one fact, for the collected entity"
        );
        app.update();
        assert_eq!(
            app.world().resource::<CollectedLog>().0.len(),
            1,
            "no double emission on later ticks"
        );
    }

    /// TASK-655 (AC2): after a match restore the respawned
    /// (new) entities inherit no previous position — the first
    /// tick after the restore cannot sweep-collect across the
    /// playfield — the retired pickup is gone from the next
    /// history, and recollecting scores exactly once.
    #[test]
    fn restored_entities_inherit_no_history_and_score_once() {
        let tick_dt = Duration::from_secs_f32(1.0 / 60.0);
        let mut app = app_at(tick_dt);
        let world = app.world_mut();
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(-100.0, 0.0, 0.0)),
            PlayerController::default(),
        ));
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::ZERO),
            Sprite::default(),
            crate::components::Pickup,
        ));
        crate::match_state::reset_match_state(world);

        tick_at(&mut app, tick_dt);
        assert_eq!(pickup_count(&app), 1, "outside the hitbox: no collection");
        teleport_player(&mut app, 0.0, 0.0);
        tick_at(&mut app, tick_dt);
        assert_eq!(pickup_count(&app), 0, "collected on the endpoint tick");
        assert_eq!(
            app.world()
                .resource::<crate::match_state::MatchState>()
                .score,
            1
        );
        // Let the burst expire (0.4 s = 24 ticks at 60 Hz) so the
        // post-restore burst count is attributable to one burst.
        for _ in 0..30 {
            if burst_count(&app) == 0 {
                break;
            }
            tick_at(&mut app, tick_dt);
        }
        assert_eq!(burst_count(&app), 0, "burst expired before the restore");

        teleport_player(&mut app, -100.0, 0.0);
        crate::match_state::restore_match_state(app.world_mut());
        // The new player stands east of the new pickup before
        // any tick runs: only inherited history could
        // sweep-collect across the pickup on this tick.
        teleport_player(&mut app, 100.0, 0.0);
        tick_at(&mut app, tick_dt);
        assert_eq!(
            pickup_count(&app),
            1,
            "new entities inherit no previous position"
        );
        assert_eq!(
            app.world()
                .resource::<crate::match_state::MatchState>()
                .score,
            0,
            "nothing scored after the restore"
        );

        teleport_player(&mut app, 0.0, 0.0);
        tick_at(&mut app, tick_dt);
        assert_eq!(pickup_count(&app), 0, "recollected once");
        assert_eq!(
            app.world()
                .resource::<crate::match_state::MatchState>()
                .score,
            1,
            "never scored twice"
        );
        assert_eq!(
            burst_count(&app),
            BURST_FRAGMENTS,
            "exactly one burst after the restore"
        );
    }

    /// TASK-636 (AC3 cost): 200k relative-sweep slab tests stay
    /// far inside any frame budget; the sweep adds one O(1) test
    /// per endpoint-missed pair on top of the queries the
    /// endpoint rule already ran.
    #[test]
    fn relative_sweep_cost_is_bounded() {
        let start = std::time::Instant::now();
        let mut hits = 0u32;
        for i in 0..200_000u32 {
            let x = (i % 1000) as f32 - 500.0;
            if segment_crosses_box((x, 10.0), (x + 300.0, 10.0), (16.0, 16.0)) {
                hits += 1;
            }
        }
        let elapsed = start.elapsed();
        eprintln!("TASK636_COST sweep200k elapsed={elapsed:?} hits={hits}");
        assert!(hits > 0, "the measured segments include crossings");
        assert!(
            elapsed < Duration::from_secs(5),
            "200k sweep tests took {elapsed:?}"
        );
    }

    #[test]
    fn burst_velocities_are_radial_and_deterministic() {
        let velocities = burst_velocities();
        assert_eq!(velocities, burst_velocities());
        for v in velocities {
            assert!(
                (v.length() - 120.0).abs() < 1e-3,
                "fragment speed is fixed: {v}"
            );
        }
    }
}

/// TASK-646 pure edge-policy contract (no Bevy): the strict
/// policy excludes the face/corner in both the point rule and
/// the sweep, while the public TASK-636 helper keeps its
/// closed-box (touching counts) semantics for the positional
/// sensors that consume it.
#[cfg(test)]
mod edge_policy_tests {
    use super::{ContactEdgePolicy, segment_crosses_box};

    const HALF: (f32, f32) = (16.0, 16.0);

    #[test]
    fn strict_point_excludes_the_face_inclusive_includes_it() {
        let strict = ContactEdgePolicy::Strict;
        let inclusive = ContactEdgePolicy::Inclusive;
        assert!(!strict.point_within_box(16.0, 0.0, HALF));
        assert!(inclusive.point_within_box(16.0, 0.0, HALF));
        assert!(
            !strict.point_within_box(16.0, 16.0, HALF),
            "the corner is face too"
        );
        assert!(!strict.point_within_box(0.0, 16.0, HALF));
        assert!(strict.point_within_box(15.99, 15.99, HALF));
        assert!(!strict.point_within_box(16.01, 0.0, HALF));
        assert!(!inclusive.point_within_box(16.01, 0.0, HALF));
    }

    #[test]
    fn strict_sweep_needs_box_interior_inclusive_counts_touching() {
        let strict = ContactEdgePolicy::Strict;
        // Degenerate segment (exact rest) on the face/corner.
        assert!(!strict.segment_crosses((16.0, 0.0), (16.0, 0.0), HALF));
        assert!(!strict.segment_crosses((16.0, 16.0), (16.0, 16.0), HALF));
        assert!(!strict.segment_crosses((0.0, -16.0), (0.0, -16.0), HALF));
        assert!(strict.segment_crosses((15.99, 0.0), (15.99, 0.0), HALF));
        // Tangential graze along the face; ending exactly on it.
        assert!(!strict.segment_crosses((-100.0, 16.0), (100.0, 16.0), HALF));
        assert!(!strict.segment_crosses((-100.0, 0.0), (-16.0, 0.0), HALF));
        // Ending strictly inside registers (the point rule agrees).
        assert!(strict.segment_crosses((-100.0, 0.0), (-15.99, 0.0), HALF));
        // Full crossing registers; outside/inside parallel passes.
        assert!(strict.segment_crosses((-100.0, 0.0), (100.0, 0.0), HALF));
        assert!(!strict.segment_crosses((-100.0, 16.01), (100.0, 16.01), HALF));
        assert!(strict.segment_crosses((-100.0, 15.99), (100.0, 15.99), HALF));
        // Leaving from the face outward never enters the interior.
        assert!(!strict.segment_crosses((16.0, 0.0), (100.0, 0.0), HALF));
        // Entering from the face registers once strictly inside.
        assert!(strict.segment_crosses((16.0, 0.0), (0.0, 0.0), HALF));
        // The public TASK-636 helper keeps its closed-box contract.
        assert!(segment_crosses_box((16.0, 0.0), (16.0, 0.0), HALF));
        assert!(segment_crosses_box((-100.0, 16.0), (100.0, 16.0), HALF));
        assert!(segment_crosses_box((-100.0, 0.0), (100.0, 0.0), HALF));
        assert!(!segment_crosses_box((-100.0, 16.01), (100.0, 16.01), HALF));
    }
}
