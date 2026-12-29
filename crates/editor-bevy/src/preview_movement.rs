//! Preview-local movement and edit-mode actuation rules (TASK-744, R26-b29).
//!
//! Extracted from `preview_runtime` (R26-b29): the velocity integrator
//! and the edit-mode actuator evaluation are simulation rules with a
//! single owner -- preview-local velocity motion -- that were mixed
//! into the root unit beside composition/entrypoints. This private
//! submodule -- registered by `preview_runtime` via `#[path]` so the
//! crate root stays untouched -- owns:
//!
//! - `Velocity` and the fixed-step integrator (`integrate_step`,
//!   `integrate_preview_velocity`, `PreviewStepAccumulator`, floor
//!   rects / `sprite_world_size`);
//! - movement-owner diagnosis (`AmbiguousMovementActors`,
//!   `ambiguous_movement_actor_names`);
//! - edit-mode logic actuation (`PreviewActuatorOutput` vocabulary
//!   and `apply_actuator_outputs_in_preview`).
//!
//! Canonical simulation owners are NOT duplicated here: player and
//! platform routes stay in `gameplay_runtime` (the integrator skips
//! player-owned and `PlatformBody` actors exactly as before), and
//! play-mode actuation stays in `actuator_bus`
//! (`apply_actuator_outputs`). `preview_runtime` re-exports the
//! public names, `preview_attempt_session` keeps consuming the
//! accumulator / ambiguity diagnosis through the root, and
//! registration order (owned by `preview_composition`) is unchanged.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use gameplay_runtime::components::PlatformBody;
use gameplay_runtime::{MovementOwner, PlayerController};

use crate::PlayMode;
use crate::bevy_logic_binding::LogicBinding;

use super::preview_animation::{
    AnimationBinding, AnimationPlayback, SceneStableId, queue_logic_set_clip, warn_animation_clip,
};

// ─────────────────────────────────────────────────────────────────────────────
// Velocity — simple 2D velocity for logic binding preview physics
// ─────────────────────────────────────────────────────────────────────────────

/// Simple 2D velocity component for logic binding preview.
///
/// Attached to entities with `LogicBinding` in edit mode so that
/// `apply_actuator_outputs_in_preview` can mutate velocity directly
/// from logic graph actuator outputs.
///
/// This is a local component, not from a physics crate. It is separate
/// from Bevy's physics integration which would be used in play mode.
#[derive(Component, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Velocity {
    pub linvel: Vec2,
    /// Maintained by `integrate_preview_velocity` (Play): true while the
    /// entity rests on a floor top. Gates jump impulses in
    /// `apply_actuator_outputs` (TASK-147). Spawned `true` — authored
    /// placement is taken as resting until the first integration pass
    /// proves otherwise by finding no floor under the entity.
    pub grounded: bool,
}

impl Default for Velocity {
    fn default() -> Self {
        Self {
            linvel: Vec2::ZERO,
            grounded: false,
        }
    }
}

/// Preview gravity (TASK-147), px/s². With the jump impulse scale
/// (650 px/s at force 1.0) a jump rises ≈150 px — enough to land on
/// the demo's floating platform (130 px above the ground top).
pub(crate) const PREVIEW_GRAVITY: f32 = 1400.0;
/// Terminal fall speed of the preview integrator, px/s.
pub(crate) const PREVIEW_MAX_FALL_SPEED: f32 = 900.0;
/// Largest frame delta the integrator consumes; a longer frame (tab
/// switch, software-render hitch) slows preview time instead of
/// tunnelling through floors.
pub(crate) const PREVIEW_MAX_DT: f32 = 0.1;

/// A floor candidate for the preview integrator: the top edge of a
/// static sprite entity's world AABB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FloorRect {
    pub left: f32,
    pub right: f32,
    pub top: f32,
}

/// World-space size of a sprite: custom size, else atlas rect, else
/// image size (the same fallback chain the renderer effectively uses),
/// scaled by the transform. No sprite/size source at all falls back
/// to the 100×100 spawn fallback quad.
pub(crate) fn sprite_world_size(
    transform: &Transform,
    sprite: &Sprite,
    image: Option<&Image>,
) -> Vec2 {
    let base = sprite
        .custom_size
        .or_else(|| sprite.rect.map(|r| r.size()))
        .or_else(|| image.map(|i| i.size().as_vec2()))
        .unwrap_or(Vec2::splat(100.0));
    Vec2::new(
        base.x * transform.scale.x.abs(),
        base.y * transform.scale.y.abs(),
    )
}

/// One fixed step of the minimal Play integrator (TASK-147): gravity,
/// position integration, and swept landing on floor tops.
///
/// Landing requires approaching the top from above (`prev_feet` at or
/// above it) while horizontally overlapping and moving down (or
/// resting, after gravity made `vy` negative this step); the highest
/// crossed top wins. `virtual_top` is the scene's lowest floor top:
/// falling past it from above outside every floor lands on its unseen
/// extension, but walking off a floor at exactly that level does not
/// (prev feet must start strictly above it), so ground edges behave
/// as pits. With no floors at all there is no landing — the entity
/// falls until Play stops. Side collision is out of scope: entities
/// pass through floor sides.
pub(crate) fn integrate_step(
    translation: &mut Vec3,
    velocity: &mut Velocity,
    half_size: Vec2,
    dt: f32,
    floors: &[FloorRect],
    virtual_top: Option<f32>,
) {
    let dt = dt.clamp(0.0, PREVIEW_MAX_DT);
    let prev_feet = translation.y - half_size.y;
    velocity.linvel.y = (velocity.linvel.y - PREVIEW_GRAVITY * dt).max(-PREVIEW_MAX_FALL_SPEED);
    translation.x += velocity.linvel.x * dt;
    translation.y += velocity.linvel.y * dt;

    let mut grounded = false;
    if velocity.linvel.y <= 0.0 {
        let feet = translation.y - half_size.y;
        let mut landing: Option<f32> = None;
        for floor in floors {
            let overlaps_x = translation.x + half_size.x > floor.left
                && translation.x - half_size.x < floor.right;
            if overlaps_x && prev_feet >= floor.top - 0.5 && feet <= floor.top {
                landing = Some(landing.map_or(floor.top, |top: f32| top.max(floor.top)));
            }
        }
        if landing.is_none() {
            if let Some(vtop) = virtual_top {
                if prev_feet > vtop + 0.5 && feet <= vtop {
                    landing = Some(vtop);
                }
            }
        }
        if let Some(top) = landing {
            translation.y = top + half_size.y;
            velocity.linvel.y = 0.0;
            grounded = true;
        }
    }
    velocity.grounded = grounded;
}

/// Fixed integrator step for the preview velocity route
/// (TASK-576): 1/60 s regardless of render rate — the same step the
/// shared player route consumes through
/// `gameplay_runtime::MovementClock`, so both routes share one
/// fixed step and the TASK-555 arc numbers hold at 30/60/144 FPS.
pub(crate) const PREVIEW_FIXED_DT: f32 = 1.0 / 60.0;

/// Largest fixed steps the preview integrator consumes per frame:
/// 6 × 1/60 = 0.1 s, the same clamp as [`PREVIEW_MAX_DT`] — a longer
/// frame slows preview time instead of tunnelling through floors.
pub(crate) const PREVIEW_MAX_STEPS_PER_FRAME: usize = 6;

/// Fixed-step remainder for [`integrate_preview_velocity`]
/// (TASK-576). Initialized by [`add_preview_gameplay_systems`];
/// apps registering the integrator without it keep the legacy
/// variable-step behaviour.
#[derive(Debug, Default, Resource)]
pub struct PreviewStepAccumulator {
    pub remainder: f32,
}

/// Actors whose movement owner is ambiguous (TASK-576): entities
/// carrying both `game.PlayerController` and `editor.LogicBinding`
/// with no explicit `MovementOwner`, captured at Play enter by
/// `apply_match_reset_request`. Resolution must be requested before
/// export; at runtime such actors integrate through the legacy
/// player route only (exactly one integrator).
#[derive(Debug, Default, Resource)]
pub struct AmbiguousMovementActors(pub Vec<String>);

/// Names of ambiguous movement actors in `world` (TASK-576, AC1):
/// `PlayerController` + `LogicBinding` present, no explicit
/// `MovementOwner`. Unnamed actors are reported by entity bits.
pub(crate) fn ambiguous_movement_actor_names(world: &World) -> Vec<String> {
    let mut names = Vec::new();
    for entity in world.iter_entities() {
        let entity = entity.id();
        let ambiguous = gameplay_runtime::resolve_movement_owner(
            world.get::<PlayerController>(entity).is_some(),
            world.get::<LogicBinding>(entity).is_some(),
            world.get::<MovementOwner>(entity).copied(),
        )
        .is_err();
        if ambiguous {
            let label = world
                .get::<Name>(entity)
                .map(|n| n.as_str().to_string())
                .unwrap_or_else(|| format!("entity {}", entity.to_bits()));
            names.push(label);
        }
    }
    names
}

/// Play-mode preview integrator (TASK-147): the system that turns the
/// `Velocity` accumulated by `apply_actuator_outputs` into motion.
/// Floors are sprite entities without `Velocity` (static scenery such
/// as Ground/Platform) sized by [`sprite_world_size`]; entities that
/// carry a logic binding are movers, never floors. Ordered after the
/// actuator consumer in Play; Edit preview deliberately does not
/// integrate (authored entities must not drift while editing).
///
/// TASK-576: integration runs in fixed 1/60 s steps drawn from the
/// [`PreviewStepAccumulator`] remainder (render-rate independent;
/// at 60 FPS this is exactly the legacy one-step-per-frame path),
/// and actors owned by the player route are skipped — an explicit
/// `MovementOwner::PlayerController`, or an unresolved
/// PlayerController+LogicBinding actor (legacy fallback) — so no
/// actor is ever integrated by both routes.
pub fn integrate_preview_velocity(
    mut movables: Query<(
        &mut Transform,
        &mut Velocity,
        Option<&Sprite>,
        Option<&PlayerController>,
        Option<&MovementOwner>,
        Option<&PlatformBody>,
    )>,
    floors_query: Query<(&Transform, Option<&Sprite>), Without<Velocity>>,
    images: Res<Assets<Image>>,
    time: Res<Time>,
    mut step_acc: Option<ResMut<PreviewStepAccumulator>>,
) {
    let dt = time.delta_secs();
    let (steps, step_dt) = match step_acc.as_deref_mut() {
        Some(acc) => {
            acc.remainder += dt.max(0.0);
            // Epsilon guards the binary-fp floor (see MovementClock).
            let mut n = (acc.remainder / PREVIEW_FIXED_DT + 1e-3).floor() as usize;
            if n > PREVIEW_MAX_STEPS_PER_FRAME {
                n = PREVIEW_MAX_STEPS_PER_FRAME;
            }
            if n == 0 {
                return;
            }
            acc.remainder -= n as f32 * PREVIEW_FIXED_DT;
            if acc.remainder < 0.0 || acc.remainder > PREVIEW_FIXED_DT {
                acc.remainder = 0.0;
            }
            (n, PREVIEW_FIXED_DT)
        }
        None => (1, dt.clamp(0.0, PREVIEW_MAX_DT)),
    };
    let floors: Vec<FloorRect> = floors_query
        .iter()
        .filter_map(|(transform, sprite)| {
            let sprite = sprite?;
            let image = images.get(&sprite.image);
            let size = sprite_world_size(transform, sprite, image);
            Some(FloorRect {
                left: transform.translation.x - size.x / 2.0,
                right: transform.translation.x + size.x / 2.0,
                top: transform.translation.y + size.y / 2.0,
            })
        })
        .collect();
    let virtual_top = floors.iter().map(|f| f.top).reduce(f32::min);

    for _ in 0..steps {
        for (mut transform, mut velocity, sprite, has_player, owner, platform_body) in
            movables.iter_mut()
        {
            // Single movement owner (TASK-576): player-owned actors
            // (explicit, or unresolved both-routes legacy fallback)
            // are integrated by the PlayerController route only.
            let player_owned = owner == Some(&MovementOwner::PlayerController)
                || (owner.is_none() && has_player.is_some());
            if player_owned {
                continue;
            }
            // Single integrator (TASK-612, BR-02): an actor carrying
            // a PlatformBody is integrated by the shared platform
            // integrator (`platform_profile_system` in the gameplay
            // step); this preview integrator must never move it a
            // second time. Logic intents for such actors are routed
            // to the body by `apply_actuator_outputs`.
            if platform_body.is_some() {
                continue;
            }
            let half_size = sprite
                .map(|s| sprite_world_size(&transform, s, images.get(&s.image)) / 2.0)
                .unwrap_or(Vec2::ZERO);
            integrate_step(
                &mut transform.translation,
                &mut velocity,
                half_size,
                step_dt,
                &floors,
                virtual_top,
            );
        }
    }
}

/// Actuator output enum for preview-mode logic evaluation.
///
/// Historical shape (TASK-60): both variants are realized on the
/// actuator bus as typed `ActuatorIntent`s (TASK-724) —
/// `ApplyImpulse` as `ActuatorIntent::Impulse`, `SetAnimation` as
/// `ActuatorIntent::SetAnimation` — consumed by
/// `apply_actuator_outputs` (play) and
/// `apply_actuator_outputs_in_preview` (edit). Kept as the
/// documented preview-mode vocabulary; no producer emits it.
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewActuatorOutput {
    /// Apply an impulse vector to velocity.
    ApplyImpulse { vector: Vec2 },
    /// Trigger an animation by name. Realized since TASK-60 as the
    /// actuator-bus field `"animation"` (`actuator.set_animation` →
    /// `Action(clip_name)`), consumed by `apply_actuator_outputs` in play
    /// mode and `apply_actuator_outputs_in_preview` in edit mode.
    SetAnimation { name: String },
}

// ─────────────────────────────────────────────────────────────────────────────
// apply_actuator_outputs_in_preview — logic evaluation in edit mode
// ─────────────────────────────────────────────────────────────────────────────

/// Preview-mode system: evaluates logic bindings and applies actuator outputs.
///
/// This system runs in edit mode (Without<PlayMode>) and applies logic graph
/// actuator outputs to the `Velocity` component on entities with `LogicBinding`.
///
/// Unlike `apply_actuator_outputs` which runs in play mode and drains the
/// `ACTUATOR_OUTPUT_BUS`, this system directly evaluates logic graphs and
/// mutates `Velocity.linvel` based on `ApplyImpulse` outputs. The one
/// exception is field `"translation"` (`actuator.translate`): TASK-164
/// parity with play mode assigns it as an absolute `Transform` position
/// destination, exactly like `apply_single_output` in `actuator_bus.rs`.
///
/// R8: only dispatches bindings with `dirty == true`. Skips idle bindings.
pub fn apply_actuator_outputs_in_preview(
    mut bindings: Query<
        (
            bevy::prelude::Entity,
            &mut LogicBinding,
            &mut Velocity,
            Option<&mut Transform>,
            Option<&SceneStableId>,
            Option<&AnimationBinding>,
        ),
        (Without<PlayMode>, With<LogicBinding>),
    >,
    // TASK-161: positional sensors read the producer snapshot (written
    // earlier this frame by `update_positional_sensors` in Edit).
    snapshot: Option<Res<crate::positional_sensors::PositionalSensorSnapshot>>,
    // TASK-423: owning world's playback queue for SetAnimation intents.
    // `Option` keeps apps that never install `AnimationPlayback` alive
    // (intent then diagnoses instead of applying); production installs it.
    mut playback: Option<ResMut<AnimationPlayback>>,
) {
    use crate::logic_evaluator::PortValue;

    for (entity, mut binding, mut velocity, mut transform, stable_id, anim_binding) in
        bindings.iter_mut()
    {
        // R8: skip bindings with dirty == false (idle skip)
        if !binding.dirty {
            continue;
        }

        // Evaluate the logic graph — this populates the ACTUATOR_OUTPUT_BUS
        // with actuator outputs. We drain it and apply to Velocity.
        // TASK-730: `sensor.animation_marker` consumes only this
        // actor's crossings, taken from this world's playback
        // resource for the evaluation and returned unconsumed.
        let entity_bits = entity.to_bits();
        let mut markers: Vec<crate::logic_evaluator::PendingAnimationMarker> =
            match (stable_id, playback.as_deref_mut()) {
                (Some(stable), Some(playback)) => playback.take_pending_markers_for(&stable.0),
                _ => Vec::new(),
            };
        let evaluated = crate::logic_evaluator::evaluate_logic_binding_with_marker_source(
            &binding.asset_id,
            binding.version,
            entity_bits,
            snapshot.as_deref(),
            &mut markers,
        );
        if let Some(playback) = playback.as_deref_mut() {
            playback.return_pending_markers(markers);
        }
        if evaluated.is_err() {
            // AssetNotFound or other error — continue silently
            continue;
        }

        // Drain actuator outputs and apply to Velocity
        let outputs = crate::actuator_bus::drain_actuator_outputs();
        for output in outputs {
            // TASK-60: `actuator.set_animation` intent (bus field
            // "animation", Action(clip_name)). Routed strictly by
            // entity_bits — this binding's drain must never consume
            // another entity's clip switch. Without a registered
            // animation consumer (stable id + AnimationBinding) the
            // intent is a diagnosed no-op, never a silent change; an
            // undefined clip name is diagnosed at drain time in
            // `advance_animation_clips`.
            // TASK-724: single typed routing — classify once and
            // match the intent, mirroring `apply_single_output` in
            // actuator_bus.rs. TASK-164 parity: translation assigns
            // the absolute `Transform.translation` destination
            // (Vec2 sets x/y, Float sets only x), never Velocity.
            // TASK-147: continuous-drive axes are absolute
            // velocities, not deltas — never fold them into the
            // generic accumulate below. All three intents route
            // strictly by entity_bits; the generic value accumulate
            // remains the legacy fallthrough for impulse and
            // extension fields in edit mode.
            let intent = crate::actuator_bus::ActuatorIntent::from_output(&output);
            match intent {
                Ok(crate::actuator_bus::ActuatorIntent::SetAnimation { clip: clip_name }) => {
                    if output.entity_bits == entity_bits {
                        match (stable_id, anim_binding, playback.as_deref_mut()) {
                            (Some(stable), Some(_), Some(playback)) => {
                                queue_logic_set_clip(playback, &stable.0, &clip_name)
                            }
                            (Some(stable), Some(_), None) => warn_animation_clip(&format!(
                                "[editor-bevy] SetAnimation clip '{}' from logic on entity {} but this app has no animation playback resource (no animation consumer); ignored",
                                clip_name, stable.0
                            )),
                            (Some(stable), None, _) => warn_animation_clip(&format!(
                                "[editor-bevy] SetAnimation clip '{}' from logic on entity {} which has no clip binding (no animation consumer); ignored",
                                clip_name, stable.0
                            )),
                            (None, _, _) => warn_animation_clip(&format!(
                                "[editor-bevy] SetAnimation clip '{}' from logic on entity {} with no stable id (no animation consumer); ignored",
                                clip_name, entity_bits
                            )),
                        }
                    }
                    continue;
                }
                Ok(crate::actuator_bus::ActuatorIntent::Translation { value }) => {
                    if output.entity_bits == entity_bits {
                        if let Some(t) = transform.as_mut() {
                            match value {
                                PortValue::Vec2 { x, y } => {
                                    t.translation.x = x;
                                    t.translation.y = y;
                                }
                                PortValue::Float(v) => {
                                    t.translation.x = v;
                                }
                                _ => {}
                            }
                        }
                    }
                    continue;
                }
                Ok(crate::actuator_bus::ActuatorIntent::VelocityX(v)) => {
                    if output.entity_bits == entity_bits {
                        velocity.linvel.x = v;
                    }
                    continue;
                }
                Ok(crate::actuator_bus::ActuatorIntent::VelocityY(v)) => {
                    if output.entity_bits == entity_bits {
                        velocity.linvel.y = v;
                    }
                    continue;
                }
                Err(crate::actuator_bus::ActuatorIntentError::EmptyClipName) => {
                    // Unusable clip name: diagnosed no-op (play parity).
                    if output.entity_bits == entity_bits {
                        warn_animation_clip(&format!(
                            "[editor-bevy] SetAnimation from logic on entity {} has an empty clip name; ignored",
                            entity_bits
                        ));
                    }
                    continue;
                }
                _ => {}
            }
            match output.value {
                PortValue::Vec2 { x, y } => {
                    // Apply impulse to velocity
                    velocity.linvel.x += x;
                    velocity.linvel.y += y;
                }
                PortValue::Float(v) => {
                    // Float impulse — apply in Y direction (vertical)
                    velocity.linvel.y += v;
                }
                _ => {
                    // Other port values not applicable to velocity
                }
            }
        }

        // R8: clear dirty after dispatch
        binding.dirty = false;
    }
}
