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
        app.add_systems(
            Update,
            (
                pickup_collision_system,
                pickup_burst_system.after(pickup_collision_system),
            ),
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

/// Despawns every `Pickup` entity within `PICKUP_HITBOX_HALF` of the
/// player in both axes.
///
/// The system tolerates zero or multiple players (uses `single()`,
/// which returns Err if the query doesn't match exactly one). The
/// sample declares exactly one Player entity, so this is the natural
/// shape. If the count diverges, the system is a no-op.
#[cfg(feature = "bevy2d")]
pub fn pickup_collision_system(
    mut commands: Commands,
    q_player: Query<&Transform, With<PlayerController>>,
    q_pickups: Query<(Entity, &Transform, Option<&Sprite>), With<Pickup>>,
) {
    let Ok(player_t) = q_player.single() else {
        return;
    };
    let px = player_t.translation.x;
    let py = player_t.translation.y;
    for (pickup_e, pickup_t, pickup_sprite) in &q_pickups {
        let dx = (px - pickup_t.translation.x).abs();
        let dy = (py - pickup_t.translation.y).abs();
        if dx < PICKUP_HITBOX_HALF && dy < PICKUP_HITBOX_HALF {
            commands.entity(pickup_e).despawn();
            spawn_pickup_burst(&mut commands, pickup_t.translation, pickup_sprite);
        }
    }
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

/// Advance pickup-burst fragments: straight-line flight, linear
/// shrink + fade, despawn at [`BURST_LIFE_SECS`]. Ordered after
/// [`pickup_collision_system`] in every registration (headless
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
