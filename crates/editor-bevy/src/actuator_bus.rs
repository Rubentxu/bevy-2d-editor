//! Actuator Output Bus — typed command bus for logic actuator results.
//!
//! H2.5 Block A2: bus is session-owned (no thread-local bus cells remain).
//! TASK-681: delivery goes through the narrow
//! `crate::ports_bridge::ActuatorDeliveryPort` — the session-backed
//! adapter in production, a host-installed adapter (play-window
//! Player) where no editor session exists.
//!
//! - `ActuatorOutput` / `ActuatorBus`: typed payload + FIFO queue (in editor_model::runtime)
//! - `submit_actuator_output()`: called by actuator evaluators; pushes to session bus
//! - `apply_actuator_outputs`: Bevy system that drains the session bus and writes to components
//!
//! TASK-724: interpretation is typed above the wire — producers submit
//! `ActuatorIntent`s through `submit_actuator_intent` (the single
//! adapter onto the wire/delivery port) and consumers route through
//! `ActuatorIntent::from_output`, so the same intent produces the
//! same effect in Preview, Player and headless profiles.

use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

use crate::logic_evaluator::PortValue;
pub use editor_model::runtime::{
    ActuatorBus, ActuatorIntent, ActuatorIntentError, ActuatorOutput, SignalId, Trigger,
};

// TASK-612: movement-intent routing needs the shared platform body
// and movement-owner resolution from `gameplay-runtime` (the crate
// below `editor-bevy` in the dependency direction — no cycle).
use gameplay_runtime::MatchState;
use gameplay_runtime::components::{Health, MovementOwner, PlatformBody, PlayerController};
use gameplay_runtime::{effective_movement_owner, resolve_movement_owner};

// Actors already diagnosed for an ambiguous movement owner are
// tracked by `AmbiguousOwnerDiagnostics` (TASK-711): a per-world
// World resource keyed by contextual `Entity` identity, pruned on
// despawn/rebuild. No thread-local cells remain in this module.

/// Per-world dedup state for ambiguous-owner diagnostics (TASK-711):
/// actors already diagnosed in this world, keyed by contextual
/// `Entity` identity (index + generation), never by raw entity bits
/// alone and never in thread-local or schedule-global state.
/// Installed as a World resource by the owning app, so two worlds —
/// even ones whose allocators hand out identical bits — diagnose
/// independently, a fresh world/attempt starts empty, and
/// [`prune`](Self::prune) drops entries for despawned/rebuilt
/// actors so growth stays bounded by live ambiguous actors.
#[derive(Debug, Default, Resource)]
pub struct AmbiguousOwnerDiagnostics {
    warned: HashSet<Entity>,
}

impl AmbiguousOwnerDiagnostics {
    /// Record `entity` as diagnosed; returns `true` the first time
    /// in this world/attempt (the caller warns), `false` on repeats
    /// (dedup within the same attempt preserved).
    pub fn mark_warned(&mut self, entity: Entity) -> bool {
        self.warned.insert(entity)
    }

    /// Whether `entity` was already diagnosed in this store.
    pub fn has_warned(&self, entity: Entity) -> bool {
        self.warned.contains(&entity)
    }

    /// Number of actors currently remembered as diagnosed.
    pub fn len(&self) -> usize {
        self.warned.len()
    }

    /// Whether no actor is currently remembered.
    pub fn is_empty(&self) -> bool {
        self.warned.is_empty()
    }

    /// Forget every diagnosis (attempt restart on a retained world).
    pub fn clear(&mut self) {
        self.warned.clear();
    }

    /// Drop entries whose actor no longer satisfies `is_live`
    /// (despawned, rebuilt under a new generation, or no longer
    /// carrying the diagnosed route): keeps the store bounded by
    /// the live ambiguous actors of this world.
    pub fn prune(&mut self, is_live: impl Fn(Entity) -> bool) {
        self.warned.retain(|entity| is_live(*entity));
    }
}

/// Submit an actuator output through the narrow delivery port
/// (TASK-681): the session-owned bus in production, the
/// host-installed adapter where no session exists.
///
/// Called by actuator evaluators during graph evaluation to queue a component write.
/// Returns silently if no delivery target is installed (e.g. tests that exercise the bus
/// without booting the full editor).
pub fn submit_actuator_output(entity: Entity, field: &str, value: PortValue) {
    let output = ActuatorOutput {
        entity_bits: entity.to_bits(),
        field: field.to_string(),
        value,
    };
    crate::ports_bridge::deliver_actuator_output(output);
}

/// Drain all pending actuator outputs from the resolved delivery
/// target (TASK-681): installed host port, else the session bus.
///
/// Returns the collected outputs and leaves the bus empty.
/// Call this from `apply_actuator_outputs` at the start of each frame.
/// Returns `Vec::new()` if no delivery target is installed.
pub fn drain_actuator_outputs() -> Vec<ActuatorOutput> {
    crate::ports_bridge::drain_actuator_deliveries()
}

/// Submit one actuator output to `world`'s explicit delivery
/// resource (TASK-702): the narrow port the world itself carries,
/// with no session consulted. A no-op when the world has none.
pub fn submit_actuator_output_to(world: &World, entity: Entity, field: &str, value: PortValue) {
    let output = ActuatorOutput {
        entity_bits: entity.to_bits(),
        field: field.to_string(),
        value,
    };
    crate::ports_bridge::deliver_actuator_output_to_world(world, output);
}

/// Submit one typed [`ActuatorIntent`] through the narrow delivery
/// port (TASK-724): the single adapter from typed intent to wire
/// output (`ActuatorIntent::to_output`) and delivery, shared by
/// every producer in Preview, Player and headless profiles.
/// `submit_actuator_output` remains the raw wire-level twin for
/// literal field/value submissions.
pub fn submit_actuator_intent(entity: Entity, intent: ActuatorIntent) {
    crate::ports_bridge::deliver_actuator_output(intent.to_output(entity.to_bits()));
}

/// Submit one typed [`ActuatorIntent`] to `world`'s explicit
/// delivery resource (TASK-702 + TASK-724): the per-world twin of
/// [`submit_actuator_intent`], with no session consulted.
pub fn submit_actuator_intent_to(world: &World, entity: Entity, intent: ActuatorIntent) {
    crate::ports_bridge::deliver_actuator_output_to_world(
        world,
        intent.to_output(entity.to_bits()),
    );
}

/// Drain `world`'s explicit delivery resource (TASK-702); empty
/// when the world carries no delivery port.
pub fn drain_actuator_outputs_from(world: &World) -> Vec<ActuatorOutput> {
    crate::ports_bridge::drain_actuator_deliveries_from_world(world)
}

/// Bevy system: drain the actuator output bus and write values back to entity components.
///
/// For each `ActuatorOutput`:
/// 1. Reconstruct the Bevy `Entity` from `entity_bits`
/// 2. Interpret it as a typed `ActuatorIntent` (TASK-724 single
///    routing) and write the typed `PortValue` it carries
///
/// Impulse force → velocity-delta scale (TASK-147): the recipe's
/// `force: 1.0` becomes a 650 px/s velocity change. A jump impulse of
/// 650 px/s against the preview gravity (1400 px/s²) rises ≈150 px.
pub(crate) const IMPULSE_VELOCITY_SCALE: f32 = 650.0;

/// Currently supported field targets on known components:
/// - `Transform` + "translation" → `Vec3` (from `PortValue::Vec2 { x, y }`)
/// - `Transform` + "rotation" → `f32` (Z rotation in radians, from `PortValue::Float`)
/// - `Transform` + "scale" → `Vec3` (from `PortValue::Vec2 { x, y }` or `PortValue::Float` for uniform)
/// - `Sprite` + "color" → `Color` (simplified: uses `PortValue::Vec2` as {r, g})
/// - "animation" → queues a clip switch for the entity's stable id
///   (TASK-60 `actuator.set_animation`); diagnosed no-op when the entity
///   has no animation consumer, undefined clips diagnosed at drain time.
/// - `Velocity` + "impulse" → velocity delta (TASK-147): `Vec2` scaled by
///   [`IMPULSE_VELOCITY_SCALE`]; a positive-Y (up) impulse applies only
///   while grounded, so holding Space cannot re-jump mid-air. Entities
///   without `Velocity` ignore it.
/// - "health_delta" + `Health` → pool delta (TASK-614): the
///   `actuator.modify_health` intent lands only on the entity the
///   output names (the bound actor) and only when it carries the
///   shared `Health` pool; at most one health delta per entity
///   per drain applies (one damage resolution per activation),
///   through `Health::apply_delta` with the match tick — the
///   single damage/immunity phase the outcome system then reads.
///   Entities without a pool ignore it.
/// - `Velocity` + "velocity_x"/"velocity_y" → absolute axis velocity
///   (TASK-147 `actuator.set_velocity`): when one drain carries several
///   values for an axis (sibling drive nodes, held and released keys
///   alike), the last non-zero wins; if every value is zero, the axis
///   is set to zero — that is what stops movement on key release.
///
/// Extension point: add more field matches as more actuator types land.
pub fn apply_actuator_outputs(
    // TASK-702: this world's explicit narrow delivery port. When
    // present it is the only drain source — no session consulted.
    delivery: Option<Res<crate::ports_bridge::ActuatorDelivery>>,
    ports: Option<Res<crate::ports_bridge::PortsRoot>>,
    mut transforms: Query<&mut Transform>,
    mut sprites: Query<&mut Sprite>,
    mut velocities: Query<&mut crate::preview_runtime::Velocity>,
    // TASK-612: body carriers route movement intents to the shared
    // platform integrator; controller/owner queries enforce the
    // single movement owner (no duplicate impulse/displacement).
    mut bodies: Query<&mut PlatformBody>,
    // TASK-614: health pool + match tick for the damage phase.
    mut healths: Query<&mut Health>,
    match_state: Option<Res<MatchState>>,
    controllers: Query<&PlayerController>,
    owners: Query<&MovementOwner>,
    stable_ids: Query<&crate::preview_runtime::SceneStableId>,
    anim_bindings: Query<&crate::preview_runtime::AnimationBinding>,
    // TASK-423: owning world's playback queue for SetAnimation intents.
    // `Option` keeps apps that never install `AnimationPlayback` alive
    // (intent then diagnoses instead of applying); production installs it.
    mut playback: Option<ResMut<crate::preview_runtime::AnimationPlayback>>,
    // TASK-711: per-world ambiguous-owner diagnosis dedup. The
    // installed World resource is authoritative when present; apps
    // that never install it (bare harnesses/tests) keep the same
    // dedup on schedule-local state with identical pruning.
    mut diagnostics: Option<ResMut<AmbiguousOwnerDiagnostics>>,
    mut fallback_diagnostics: Local<AmbiguousOwnerDiagnostics>,
) {
    // TASK-702: an explicit per-world delivery resource wins over
    // every ambient resolution below.
    // TASK-681: a host-installed narrow delivery port (Player)
    // owns the bus — drain it ahead of any session view so submit
    // and drain cannot split across two adapters.
    let outputs = if let Some(delivery) = delivery.as_ref() {
        delivery.drain()
    } else if crate::ports_bridge::actuator_delivery_port_installed() {
        drain_actuator_outputs()
    } else {
        ports
            .as_ref()
            .and_then(|p| {
                p.0.with_session_mut(|s| s.runtime_actuator_outputs_mut().drain())
            })
            .unwrap_or_else(drain_actuator_outputs)
    };

    // TASK-711: resolve this world's diagnosis store and prune
    // actors that despawned, were rebuilt, or lost the player
    // route since they were diagnosed — even on a quiet drain, so
    // growth stays bounded by live ambiguous actors.
    let diagnostics: &mut AmbiguousOwnerDiagnostics = match diagnostics.as_deref_mut() {
        Some(d) => d,
        None => &mut fallback_diagnostics,
    };
    if !diagnostics.is_empty() {
        diagnostics.prune(|entity| controllers.get(entity).is_ok());
    }
    if outputs.is_empty() {
        return;
    }

    // Group outputs by entity to minimize query overhead
    let mut by_entity: HashMap<Entity, Vec<&ActuatorOutput>> = HashMap::new();
    for output in &outputs {
        let entity = Entity::from_bits(output.entity_bits);
        by_entity.entry(entity).or_default().push(output);
    }

    for (entity, entity_outputs) in by_entity {
        // TASK-147: resolve continuous-drive axes for this drain before
        // the per-output pass. Every evaluated set_velocity node submits
        // its axis (signed speed when fired, 0.0 when not), so a held
        // ArrowRight arrives alongside the released ArrowLeft's 0.0 —
        // applying them in order would let evaluation order kill the
        // drive. Rule: last non-zero value wins; all-zero => axis 0.
        // TASK-724: arbitration reads the typed intent, not the wire
        // field string (VelocityX/VelocityY only arise from a Float
        // payload, exactly the shapes arbitrated before).
        let (mut vx_any, mut vx_last, mut vy_any, mut vy_last) =
            (false, None::<f32>, false, None::<f32>);
        for output in &entity_outputs {
            match ActuatorIntent::from_output(output) {
                Ok(ActuatorIntent::VelocityX(v)) => {
                    vx_any = true;
                    if v != 0.0 {
                        vx_last = Some(v);
                    }
                }
                Ok(ActuatorIntent::VelocityY(v)) => {
                    vy_any = true;
                    if v != 0.0 {
                        vy_last = Some(v);
                    }
                }
                _ => {}
            }
        }
        let resolved_vx = vx_any.then(|| vx_last.unwrap_or(0.0));
        let resolved_vy = vy_any.then(|| vy_last.unwrap_or(0.0));

        // TASK-612 single movement owner: movement intents
        // (impulse/velocity_*) apply only when the logic route owns
        // the actor. An ambiguous actor (PlayerController + binding,
        // no explicit MovementOwner) is diagnosed once and its logic
        // intents are suppressed — the player route moves it exactly
        // once. Non-movement fields keep their existing routing.
        let has_ctrl = controllers.get(entity).is_ok();
        let explicit_owner = owners.get(entity).ok().copied();
        let ambiguous = resolve_movement_owner(has_ctrl, true, explicit_owner).is_err();
        if ambiguous {
            let first = diagnostics.mark_warned(entity);
            if first {
                crate::preview_runtime::warn_animation_clip(&format!(
                    "[editor-bevy] logic movement intents on entity {} suppressed: \
                     ambiguous movement owner (game.PlayerController + \
                     editor.LogicBinding without an explicit MovementOwner); \
                     assign an explicit MovementOwner to choose the route",
                    entity.to_bits()
                ));
            }
        }
        let logic_moves = !ambiguous
            && effective_movement_owner(has_ctrl, true, explicit_owner)
                == Some(MovementOwner::Logic);

        // TASK-614: health resolves once per entity per drain,
        // through the shared pool's own phase (clamp + declared
        // immunity at the current match tick). Later health
        // deltas in this drain are duplicates of the same
        // activation, not extra hits.
        let mut health_applied = false;
        for output in entity_outputs {
            // TASK-724: the per-drain gates read the typed intent.
            // Shapes the intent rejects (non-Float health/velocity,
            // non-vec/float impulse) fall through to
            // `apply_single_output`, which no-ops them exactly as the
            // legacy field checks did.
            match ActuatorIntent::from_output(output) {
                Ok(ActuatorIntent::HealthDelta(delta)) => {
                    if !health_applied {
                        if let Ok(mut health) = healths.get_mut(entity) {
                            let tick = match_state.as_deref().map(|s| s.tick).unwrap_or(0);
                            health_applied = health.apply_delta(delta, tick);
                        }
                    }
                    continue;
                }
                Ok(ActuatorIntent::VelocityX(_)) | Ok(ActuatorIntent::VelocityY(_)) => {
                    continue; // applied once, arbitrated above
                }
                Ok(ActuatorIntent::Impulse { .. }) if !logic_moves => {
                    continue;
                }
                _ => {}
            }
            apply_single_output(
                entity,
                output,
                &mut transforms,
                &mut sprites,
                &mut velocities,
                &mut bodies,
                &stable_ids,
                &anim_bindings,
                playback.as_deref_mut(),
            );
        }

        if logic_moves && (resolved_vx.is_some() || resolved_vy.is_some()) {
            if let Ok(mut body) = bodies.get_mut(entity) {
                if let Some(vx) = resolved_vx {
                    body.velocity[0] = vx;
                }
                if let Some(vy) = resolved_vy {
                    body.velocity[1] = vy;
                }
            } else if let Ok(mut velocity) = velocities.get_mut(entity) {
                if let Some(vx) = resolved_vx {
                    velocity.linvel.x = vx;
                }
                if let Some(vy) = resolved_vy {
                    velocity.linvel.y = vy;
                }
            }
        }
    }
}

fn apply_single_output(
    entity: Entity,
    output: &ActuatorOutput,
    transforms: &mut Query<&mut Transform>,
    sprites: &mut Query<&mut Sprite>,
    velocities: &mut Query<&mut crate::preview_runtime::Velocity>,
    bodies: &mut Query<&mut PlatformBody>,
    stable_ids: &Query<&crate::preview_runtime::SceneStableId>,
    anim_bindings: &Query<&crate::preview_runtime::AnimationBinding>,
    playback: Option<&mut crate::preview_runtime::AnimationPlayback>,
) {
    // TASK-724: single typed routing — classify the wire output once
    // and match on the intent. Rejected shapes no-op here exactly as
    // the legacy field match did, except an unusable animation clip
    // name, which keeps its diagnosed warning.
    let intent = match ActuatorIntent::from_output(output) {
        Ok(intent) => intent,
        Err(ActuatorIntentError::EmptyClipName) => {
            crate::preview_runtime::warn_animation_clip(&format!(
                "[editor-bevy] SetAnimation from logic on entity {} has an empty clip name; ignored",
                output.entity_bits
            ));
            return;
        }
        Err(_) => return,
    };
    match intent {
        // ── Transform fields ────────────────────────────────────────────────
        ActuatorIntent::Translation { value } => {
            if let Ok(mut t) = transforms.get_mut(entity) {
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
        ActuatorIntent::Rotation { value } => {
            if let Ok(mut t) = transforms.get_mut(entity) {
                if let PortValue::Float(r) = value {
                    t.rotation = Quat::from_rotation_z(r);
                }
            }
        }
        ActuatorIntent::Scale { value } => {
            if let Ok(mut t) = transforms.get_mut(entity) {
                match value {
                    PortValue::Vec2 { x, y } => {
                        t.scale.x = x;
                        t.scale.y = y;
                    }
                    PortValue::Float(s) => {
                        t.scale = Vec3::splat(s);
                    }
                    _ => {}
                }
            }
        }

        // ── Sprite fields ─────────────────────────────────────────────────
        // Note: Color mutation via PortValue is simplified. Full rgba support
        // would require extending PortValue or a richer type.
        ActuatorIntent::Color { value } => {
            if let Ok(mut s) = sprites.get_mut(entity) {
                match value {
                    PortValue::Vec2 { x: r, y: g } => {
                        // Vec2 interpreted as {r, g}; full support would need b and a
                        s.color = Color::srgba(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), 1.0, 1.0);
                    }
                    PortValue::Float(v) => {
                        let intensity = v.clamp(0.0, 1.0);
                        s.color = Color::srgba(intensity, intensity, intensity, 1.0);
                    }
                    _ => {}
                }
            }
        }

        // ── Animation fields (TASK-60) ────────────────────────────────────
        // `actuator.set_animation` intent: queue the clip switch through
        // the same drained AnimRequest queue the playback system reads.
        // No stable id / no AnimationBinding means no registered
        // animation consumer: diagnosed no-op. An undefined clip name on
        // a bound entity is diagnosed when the queue drains.
        ActuatorIntent::SetAnimation { clip: clip_name } => {
            match (stable_ids.get(entity), anim_bindings.get(entity), playback) {
                (Ok(stable), Ok(_), Some(playback)) => {
                    crate::preview_runtime::queue_logic_set_clip(playback, &stable.0, &clip_name)
                }
                (Ok(stable), Ok(_), None) => crate::preview_runtime::warn_animation_clip(&format!(
                    "[editor-bevy] SetAnimation clip '{}' from logic on entity {} but this app has no animation playback resource (no animation consumer); ignored",
                    clip_name, stable.0
                )),
                (Ok(stable), Err(_), _) => crate::preview_runtime::warn_animation_clip(&format!(
                    "[editor-bevy] SetAnimation clip '{}' from logic on entity {} which has no clip binding (no animation consumer); ignored",
                    clip_name, stable.0
                )),
                _ => crate::preview_runtime::warn_animation_clip(&format!(
                    "[editor-bevy] SetAnimation clip '{}' from logic on entity {} with no stable id (no animation consumer); ignored",
                    clip_name, output.entity_bits
                )),
            }
        }

        // ── Physics fields (TASK-147) ─────────────────────────────────────
        // `actuator.apply_impulse` intent: a one-shot velocity delta.
        // An up impulse is a jump and applies only while grounded (the
        // flag the preview integrator maintains), so pressing/holding
        // Space mid-air never adds velocity. Down/left/right impulses
        // apply unconditionally. No Velocity component => no-op:
        // preview spawns attach one to every LogicBinding entity.
        ActuatorIntent::Impulse { value } => {
            // TASK-612: body carriers route the impulse to the
            // shared platform body (its single integrator consumes
            // it this tick); Velocity-only actors keep the preview
            // route. Same grounded gate and scale either way.
            if let Ok(mut body) = bodies.get_mut(entity) {
                match value {
                    PortValue::Vec2 { x, y } => {
                        if y > 0.0 && body.grounded {
                            body.velocity[1] += y * IMPULSE_VELOCITY_SCALE;
                        } else if y < 0.0 {
                            body.velocity[1] += y * IMPULSE_VELOCITY_SCALE;
                        }
                        if x != 0.0 {
                            body.velocity[0] += x * IMPULSE_VELOCITY_SCALE;
                        }
                    }
                    PortValue::Float(v) => {
                        if v > 0.0 && body.grounded {
                            body.velocity[1] += v * IMPULSE_VELOCITY_SCALE;
                        } else if v < 0.0 {
                            body.velocity[1] += v * IMPULSE_VELOCITY_SCALE;
                        }
                    }
                    _ => {}
                }
            } else if let Ok(mut velocity) = velocities.get_mut(entity) {
                match value {
                    PortValue::Vec2 { x, y } => {
                        if y > 0.0 && velocity.grounded {
                            velocity.linvel.y += y * IMPULSE_VELOCITY_SCALE;
                        } else if y < 0.0 {
                            velocity.linvel.y += y * IMPULSE_VELOCITY_SCALE;
                        }
                        if x != 0.0 {
                            velocity.linvel.x += x * IMPULSE_VELOCITY_SCALE;
                        }
                    }
                    PortValue::Float(v) => {
                        if v > 0.0 && velocity.grounded {
                            velocity.linvel.y += v * IMPULSE_VELOCITY_SCALE;
                        } else if v < 0.0 {
                            velocity.linvel.y += v * IMPULSE_VELOCITY_SCALE;
                        }
                    }
                    _ => {}
                }
            }
        }

        // Velocity/health are arbitrated once per drain above;
        // EmitSignal has no component writer (its consumers gate on
        // the wire field downstream); Extension fields are conserved
        // on the bus and no-op here (extensible without breaking).
        ActuatorIntent::VelocityX(_)
        | ActuatorIntent::VelocityY(_)
        | ActuatorIntent::HealthDelta(_)
        | ActuatorIntent::EmitSignal { .. }
        | ActuatorIntent::Extension { .. } => {}
    }
}

#[cfg(test)]
pub(crate) mod test_helpers {
    //! Shared test scaffolding for actuator-bus integration tests.
    //!
    //! `MinimalSession` + `install_fresh_session` were originally inside
    //! `actuator_bus::tests`. They are reused by
    //! `logic_evaluator::integration_tests` for the three legacy
    //! actuator-bus tests (`test_submit_and_drain`,
    //! `test_entity_bits_preserved_in_bus`,
    //! `test_end_to_end_actuator_pipeline`) which Block A2 left
    //! without a session install — meaning
    //! `submit_actuator_output` is a no-op and the subsequent
    //! `drain_actuator_outputs` returns an empty `Vec`. The tests
    //! panic on length assertions until the session is installed.
    //!
    //! Block J exposes this scaffolding at `pub(crate)` so the legacy
    //! tests in `logic_evaluator.rs` can call `install_fresh_session()`
    //! without re-implementing the trait.

    use std::sync::{Arc, Mutex};

    /// Minimal stand-in implementing just enough of `EditorSessionPort`
    /// to drive `runtime_actuator_outputs_mut()` for the actuator bus
    /// tests. Most methods `unimplemented!()`; only the actuator
    /// outputs accessor is functional.
    pub(crate) struct MinimalSession {
        pub(crate) bus: editor_model::runtime::ActuatorBus,
        // TASK-161: the positional-producer App test drives the real
        // `mark_bindings_dirty` observer, which pushes to the activation
        // ring — support the ring so the observer path runs unmodified.
        pub(crate) logic_activation_ring:
            std::collections::VecDeque<editor_model::LogicActivationEvent>,
    }

    impl MinimalSession {
        pub(crate) fn new() -> Self {
            Self {
                bus: editor_model::runtime::ActuatorBus::new(),
                logic_activation_ring: std::collections::VecDeque::new(),
            }
        }
    }

    impl editor_model::SceneSessionPort for MinimalSession {
        fn scene_state_mut(&mut self, _: &editor_model::ids::DocumentPath) -> &mut editor_model::SceneSessionState {
            unimplemented!("MinimalSession: scene_state_mut not supported")
        }
        fn scene_state(&self, _: &editor_model::ids::DocumentPath) -> Option<&editor_model::SceneSessionState> {
            unimplemented!("MinimalSession: scene_state not supported")
        }
        fn focused_scene_path(&self) -> Option<editor_model::ids::DocumentPath> {
            unimplemented!("MinimalSession: focused_scene_path not supported")
        }
        fn focus_scene_at(&mut self, _: &editor_model::ids::DocumentPath, _: editor_model::SceneFocus) {
            unimplemented!("MinimalSession: focus_scene_at not supported")
        }
        fn unfocus_scene(&mut self) {
            unimplemented!("MinimalSession: unfocus_scene not supported")
        }
        fn recent_change_sets_for(&self, _: &editor_model::ids::DocumentPath) -> Vec<editor_model::ChangeSetSummary> {
            unimplemented!("MinimalSession: recent_change_sets_for not supported")
        }
        fn all_recent_change_sets(&self) -> Vec<editor_model::ChangeSetSummary> {
            unimplemented!("MinimalSession: all_recent_change_sets not supported")
        }
        fn active_document_path(&self) -> Option<&editor_model::ids::DocumentPath> {
            unimplemented!("MinimalSession: active_document_path not supported")
        }
        fn push_recent_change_set(&mut self, _: &editor_model::ids::DocumentPath, _: editor_model::ChangeSetSummary) {
            unimplemented!("MinimalSession: push_recent_change_set not supported")
        }
        fn world_state_mut(&mut self, _: &editor_model::ids::DocumentPath) -> &mut editor_model::WorldSessionState {
            unimplemented!("MinimalSession: world_state_mut not supported")
        }
        fn world_state(&self, _: &editor_model::ids::DocumentPath) -> Option<&editor_model::WorldSessionState> {
            unimplemented!("MinimalSession: world_state not supported")
        }
    }

    impl editor_model::AssetSessionPort for MinimalSession {
        fn asset_state_mut(&mut self, _: &editor_model::ids::DocumentPath) -> &mut editor_model::AssetSessionState {
            unimplemented!("MinimalSession: asset_state_mut not supported")
        }
        fn asset_state(&self, _: &editor_model::ids::DocumentPath) -> Option<&editor_model::AssetSessionState> {
            unimplemented!("MinimalSession: asset_state not supported")
        }
        fn focused_asset_path(&self) -> Option<editor_model::ids::DocumentPath> {
            unimplemented!("MinimalSession: focused_asset_path not supported")
        }
        fn focus_asset_at(&mut self, _: &editor_model::ids::DocumentPath, _: editor_model::AssetFocus) {
            unimplemented!("MinimalSession: focus_asset_at not supported")
        }
        fn unfocus_asset(&mut self) -> Option<editor_model::AssetFocus> {
            unimplemented!("MinimalSession: unfocus_asset not supported")
        }
    }

    impl editor_model::LogicSessionPort for MinimalSession {
        fn logic_state_mut(&mut self, _: &editor_model::ids::DocumentPath) -> &mut editor_model::LogicSessionState {
            unimplemented!("MinimalSession: logic_state_mut not supported")
        }
        fn logic_state(&self, _: &editor_model::ids::DocumentPath) -> Option<&editor_model::LogicSessionState> {
            unimplemented!("MinimalSession: logic_state not supported")
        }
        fn logic_activation_ring_mut(
            &mut self,
        ) -> &mut std::collections::VecDeque<editor_model::LogicActivationEvent> {
            &mut self.logic_activation_ring
        }
        fn logic_activation_ring(
            &self,
        ) -> &std::collections::VecDeque<editor_model::LogicActivationEvent> {
            &self.logic_activation_ring
        }
    }

    impl editor_model::RuntimeSessionPort for MinimalSession {
        fn tunable_baselines_mut(
            &mut self,
        ) -> &mut std::collections::BTreeMap<String, serde_json::Value> {
            unimplemented!("MinimalSession: tunable_baselines_mut not supported")
        }
        fn tunable_baselines(&self) -> &std::collections::BTreeMap<String, serde_json::Value> {
            unimplemented!("MinimalSession: tunable_baselines not supported")
        }
        fn last_rebuild_cause_mut(&mut self) -> &mut Option<editor_model::RebuildCause> {
            unimplemented!("MinimalSession: last_rebuild_cause_mut not supported")
        }
        fn last_rebuild_cause(&self) -> Option<&editor_model::RebuildCause> {
            unimplemented!("MinimalSession: last_rebuild_cause not supported")
        }
        fn pending_causality_edges_mut(
            &mut self,
        ) -> &mut std::collections::BTreeMap<editor_model::StableId, Vec<editor_model::CausalityEdge>>
        {
            unimplemented!("MinimalSession: pending_causality_edges_mut not supported")
        }
        fn runtime_delta_buffer_mut(
            &mut self,
        ) -> &mut std::collections::VecDeque<editor_model::RuntimeDelta> {
            unimplemented!("MinimalSession: runtime_delta_buffer_mut not supported")
        }
        fn runtime_delta_buffer(
            &self,
        ) -> &std::collections::VecDeque<editor_model::RuntimeDelta> {
            unimplemented!("MinimalSession: runtime_delta_buffer not supported")
        }
        fn preview_inspector_mut(&mut self) -> &mut editor_model::PreviewInspectorState {
            unimplemented!("MinimalSession: preview_inspector_mut not supported")
        }
        fn preview_inspector(&self) -> &editor_model::PreviewInspectorState {
            unimplemented!("MinimalSession: preview_inspector not supported")
        }
        fn source_files_mut(&mut self) -> &mut editor_model::SourceFilesCache {
            unimplemented!("MinimalSession: source_files_mut not supported")
        }
        fn source_files(&self) -> &editor_model::SourceFilesCache {
            unimplemented!("MinimalSession: source_files not supported")
        }
        fn runtime_command_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
            unimplemented!("MinimalSession: runtime_command_bus_mut not supported")
        }
        fn runtime_event_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
            unimplemented!("MinimalSession: runtime_event_bus_mut not supported")
        }
        fn runtime_actuator_outputs_mut(&mut self) -> &mut editor_model::runtime::ActuatorBus {
            &mut self.bus
        }
        fn runtime_hot_reload_requests_mut(
            &mut self,
        ) -> &mut Vec<editor_model::runtime::HotReloadRequest> {
            unimplemented!("MinimalSession: runtime_hot_reload_requests_mut not supported")
        }
        fn runtime_play_mode_request_mut(
            &mut self,
        ) -> &mut Option<editor_model::runtime::PlayModeRequest> {
            unimplemented!("MinimalSession: runtime_play_mode_request_mut not supported")
        }
        fn runtime_play_mode_request(&self) -> Option<&editor_model::runtime::PlayModeRequest> {
            unimplemented!("MinimalSession: runtime_play_mode_request not supported")
        }
    }
    /// Install a fresh `MinimalSession` as the editor's active session.
    /// Used by integration tests that exercise the actuator bus without
    /// booting the full editor (no scene, no asset state — just the
    /// actuator-output FIFO queue).
    pub(crate) fn install_fresh_session() {
        // TASK-681: a fresh session-backed root must not inherit a
        // stale host delivery port from an earlier test on this thread.
        crate::ports_bridge::clear_actuator_delivery_port();
        let session = MinimalSession::new();
        let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> = Arc::new(Mutex::new(session));
        editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(arc));
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::install_fresh_session;
    use super::*;

    // §T-apply1: drain_actuator_outputs returns submitted outputs
    #[test]
    fn test_submit_and_drain_roundtrip() {
        use crate::logic_evaluator::PortValue;
        use bevy::prelude::Entity;

        install_fresh_session();

        let entity = Entity::from_bits(42);
        submit_actuator_output(entity, "translation", PortValue::Vec2 { x: 5.0, y: 7.0 });
        submit_actuator_output(entity, "scale", PortValue::Vec2 { x: 2.0, y: 3.0 });

        let outputs = drain_actuator_outputs();
        assert_eq!(outputs.len(), 2, "should have 2 outputs");

        let t = outputs.iter().find(|o| o.field == "translation").unwrap();
        assert_eq!(t.entity_bits, 42);
        assert!(matches!(t.value, PortValue::Vec2 { x: 5.0, y: 7.0 }));

        let s = outputs.iter().find(|o| o.field == "scale").unwrap();
        assert!(matches!(s.value, PortValue::Vec2 { x: 2.0, y: 3.0 }));
    }

    // TASK-147 (a): the Play consumer applies "impulse" to Velocity —
    // a grounded up-impulse jumps (scaled), an airborne one does not.
    #[test]
    fn test_impulse_consumer_gates_jump_on_grounded() {
        use crate::preview_runtime::Velocity;

        install_fresh_session();

        let mut app = App::new();
        app.add_systems(Update, apply_actuator_outputs);
        // The session registry is thread-local and the default executor
        // is multi-threaded on native: keep systems on this thread so
        // drain_actuator_outputs sees the installed session (WASM is
        // single-threaded, so production is unaffected).
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        let grounded = app
            .world_mut()
            .spawn((
                Transform::default(),
                Velocity {
                    grounded: true,
                    ..Default::default()
                },
            ))
            .id();
        let airborne = app
            .world_mut()
            .spawn((
                Transform::default(),
                Velocity {
                    grounded: false,
                    ..Default::default()
                },
            ))
            .id();

        submit_actuator_output(grounded, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        submit_actuator_output(airborne, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        app.update();

        let vy_grounded = app.world().get::<Velocity>(grounded).unwrap().linvel.y;
        let vy_airborne = app.world().get::<Velocity>(airborne).unwrap().linvel.y;
        assert_eq!(vy_grounded, IMPULSE_VELOCITY_SCALE);
        assert_eq!(vy_airborne, 0.0, "mid-air up-impulse must not add velocity");
    }

    // TASK-147 (c)+(e): velocity_x arbitration — last non-zero wins
    // over sibling zero submissions in the same drain; all-zero stops.
    #[test]
    fn test_velocity_x_arbitration_nonzero_wins_then_zero_stops() {
        use crate::preview_runtime::Velocity;

        install_fresh_session();

        let mut app = App::new();
        app.add_systems(Update, apply_actuator_outputs);
        // The session registry is thread-local and the default executor
        // is multi-threaded on native: keep systems on this thread so
        // drain_actuator_outputs sees the installed session (WASM is
        // single-threaded, so production is unaffected).
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        let entity = app
            .world_mut()
            .spawn((
                Transform::default(),
                Velocity {
                    grounded: true,
                    ..Default::default()
                },
            ))
            .id();

        // Held right (+220) beside released left (0), in that order.
        submit_actuator_output(entity, "velocity_x", PortValue::Float(220.0));
        submit_actuator_output(entity, "velocity_x", PortValue::Float(0.0));
        app.update();
        assert_eq!(
            app.world().get::<Velocity>(entity).unwrap().linvel.x,
            220.0,
            "non-zero drive must survive sibling zero submissions"
        );

        // Released: only zero submissions arrive.
        submit_actuator_output(entity, "velocity_x", PortValue::Float(0.0));
        submit_actuator_output(entity, "velocity_x", PortValue::Float(0.0));
        app.update();
        assert_eq!(
            app.world().get::<Velocity>(entity).unwrap().linvel.x,
            0.0,
            "all-zero submissions must stop the axis"
        );
    }

    // §T-apply2: bus is empty after drain
    #[test]
    fn test_bus_empty_after_drain() {
        use crate::logic_evaluator::PortValue;
        use bevy::prelude::Entity;

        install_fresh_session();

        let entity = Entity::from_bits(1);
        submit_actuator_output(entity, "translation", PortValue::Vec2 { x: 1.0, y: 2.0 });

        let first = drain_actuator_outputs();
        assert_eq!(first.len(), 1);

        let second = drain_actuator_outputs();
        assert_eq!(second.len(), 0, "bus should be empty after drain");
    }

    // TASK-702 AC1: a world carrying the explicit delivery resource
    // round-trips actuations with no session installed at all.
    #[test]
    fn test_world_resource_roundtrip_without_session() {
        use crate::ports_bridge::ActuatorDelivery;

        let mut world = World::new();
        world.insert_resource(ActuatorDelivery::in_memory());
        let entity = Entity::from_bits(702_001);

        submit_actuator_output_to(
            &world,
            entity,
            "impulse",
            PortValue::Vec2 { x: 0.0, y: 1.0 },
        );
        submit_actuator_output_to(
            &world,
            entity,
            "translation",
            PortValue::Vec2 { x: 3.0, y: 4.0 },
        );

        let outputs = drain_actuator_outputs_from(&world);
        assert_eq!(
            outputs.len(),
            2,
            "both outputs queued on the world's own port"
        );
        assert_eq!(outputs[0].field, "impulse", "FIFO order preserved");
        assert_eq!(outputs[1].field, "translation");
        assert!(
            drain_actuator_outputs_from(&world).is_empty(),
            "drained world is empty"
        );
    }

    // TASK-702 AC3: two worlds do not share delivery state.
    #[test]
    fn test_two_worlds_do_not_share_delivery_state() {
        use crate::ports_bridge::ActuatorDelivery;

        let mut world_a = World::new();
        world_a.insert_resource(ActuatorDelivery::in_memory());
        let mut world_b = World::new();
        world_b.insert_resource(ActuatorDelivery::in_memory());
        let entity = Entity::from_bits(702_002);

        submit_actuator_output_to(
            &world_a,
            entity,
            "impulse",
            PortValue::Vec2 { x: 0.0, y: 1.0 },
        );
        submit_actuator_output_to(
            &world_b,
            entity,
            "translation",
            PortValue::Vec2 { x: 9.0, y: 9.0 },
        );

        let b_outputs = drain_actuator_outputs_from(&world_b);
        assert_eq!(b_outputs.len(), 1);
        assert_eq!(
            b_outputs[0].field, "translation",
            "world B sees only its own output"
        );

        let a_outputs = drain_actuator_outputs_from(&world_a);
        assert_eq!(a_outputs.len(), 1);
        assert_eq!(
            a_outputs[0].field, "impulse",
            "world A output untouched by B's drain"
        );
    }

    // TASK-724 AC3: the same typed intent produces the same wire
    // output through the session/ambient route (Preview), the
    // explicit per-world resource (Player/headless apps) and the
    // in-memory fake port, and reads back as the same intent.
    #[test]
    fn test_same_intent_same_wire_across_delivery_routes() {
        use crate::ports_bridge::{
            ActuatorDelivery, ActuatorDeliveryPort, InMemoryActuatorDelivery,
        };

        let entity = Entity::from_bits(724_001);
        let intent = ActuatorIntent::Impulse {
            value: PortValue::Vec2 { x: 0.0, y: 1.0 },
        };

        // Ambient/session route (Preview).
        install_fresh_session();
        let _ = drain_actuator_outputs();
        submit_actuator_intent(entity, intent.clone());
        let ambient = drain_actuator_outputs();

        // Explicit per-world resource (Player/headless).
        let mut world = World::new();
        world.insert_resource(ActuatorDelivery::in_memory());
        submit_actuator_intent_to(&world, entity, intent.clone());
        let per_world = drain_actuator_outputs_from(&world);

        // In-memory fake port.
        let mut fake = InMemoryActuatorDelivery::new();
        fake.submit_actuator_output(intent.to_output(entity.to_bits()));
        let faked = fake.drain_actuator_outputs();

        assert_eq!(ambient.len(), 1);
        assert_eq!(ambient[0].entity_bits, entity.to_bits());
        assert_eq!(ambient[0].field, "impulse");
        assert!(matches!(
            ambient[0].value,
            PortValue::Vec2 { x: 0.0, y: 1.0 }
        ));
        assert_eq!(per_world.len(), 1);
        assert_eq!(per_world[0].entity_bits, ambient[0].entity_bits);
        assert_eq!(per_world[0].field, ambient[0].field);
        assert_eq!(per_world[0].value, ambient[0].value);
        assert_eq!(faked.len(), 1);
        assert_eq!(faked[0].entity_bits, ambient[0].entity_bits);
        assert_eq!(faked[0].field, ambient[0].field);
        assert_eq!(faked[0].value, ambient[0].value);
        for outputs in [&ambient, &per_world, &faked] {
            assert_eq!(ActuatorIntent::from_output(&outputs[0]), Ok(intent.clone()));
        }
    }

    // TASK-702 AC2: the minimal in-memory fake carries the same
    // impulse and activation event as the session-backed adapter.
    #[test]
    fn test_in_memory_fake_matches_session_adapter_impulse_and_event() {
        use crate::ports_bridge::{
            ActuatorDeliveryPort, InMemoryActuatorDelivery, SessionActuatorDelivery,
        };
        use std::sync::{Arc, Mutex};

        let impulse = ActuatorOutput {
            entity_bits: 702_003,
            field: "impulse".to_string(),
            value: PortValue::Vec2 { x: 0.0, y: 1.0 },
        };
        let event = editor_model::logic_activation::LogicActivationEvent {
            node_id: "sensor".to_string(),
            triggered_at_ms: 702,
            payload_summary: Some("v1".to_string()),
        };

        let mut fake = InMemoryActuatorDelivery::new();
        fake.submit_actuator_output(impulse.clone());
        fake.record_logic_activation(event.clone());
        let fake_outputs = fake.drain_actuator_outputs();

        let session_arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
            Arc::new(Mutex::new(super::test_helpers::MinimalSession::new()));
        let mut session_adapter = SessionActuatorDelivery::new(session_arc.clone());
        session_adapter.submit_actuator_output(impulse.clone());
        session_adapter.record_logic_activation(event.clone());
        let session_outputs = session_adapter.drain_actuator_outputs();
        let session_ring: Vec<_> = {
            use editor_model::LogicSessionPort;
            session_arc
                .lock()
                .unwrap()
                .logic_activation_ring()
                .iter()
                .cloned()
                .collect()
        };

        assert_eq!(fake_outputs.len(), 1);
        assert_eq!(fake_outputs[0].entity_bits, impulse.entity_bits);
        assert_eq!(fake_outputs[0].field, "impulse");
        assert!(matches!(fake_outputs[0].value, PortValue::Vec2 { x: 0.0, y: 1.0 }));
        assert_eq!(session_outputs.len(), 1);
        assert_eq!(session_outputs[0].field, fake_outputs[0].field);
        assert!(matches!(session_outputs[0].value, PortValue::Vec2 { x: 0.0, y: 1.0 }));
        assert_eq!(fake.activations().iter().collect::<Vec<_>>(), session_ring.iter().collect::<Vec<_>>());
        assert_eq!(fake.activations().front(), Some(&event));
    }

    // TASK-702 AC2: contention on the world's port drops delivery
    // without panicking or blocking, then recovers once released.
    #[test]
    fn test_contended_world_port_drops_then_recovers() {
        use crate::ports_bridge::{ActuatorDelivery, ActuatorDeliveryPort, InMemoryActuatorDelivery};
        use std::sync::{Arc, Mutex};

        let port: Arc<Mutex<dyn ActuatorDeliveryPort>> =
            Arc::new(Mutex::new(InMemoryActuatorDelivery::new()));
        let mut world = World::new();
        world.insert_resource(ActuatorDelivery::new(port.clone()));
        let entity = Entity::from_bits(702_004);

        let _guard = port.lock().unwrap();
        submit_actuator_output_to(&world, entity, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        assert!(
            drain_actuator_outputs_from(&world).is_empty(),
            "contended drain reads as empty"
        );
        drop(_guard);

        submit_actuator_output_to(&world, entity, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        assert_eq!(drain_actuator_outputs_from(&world).len(), 1, "released port delivers again");
    }

    // TASK-702 AC1+AC3: the apply system drains only its own
    // world's resource; a second app without submissions is unmoved.
    #[test]
    fn test_apply_system_uses_world_resource_only() {
        use crate::ports_bridge::ActuatorDelivery;
        use crate::preview_runtime::Velocity;

        let mut app = App::new();
        app.insert_resource(ActuatorDelivery::in_memory());
        app.add_systems(Update, apply_actuator_outputs);
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        let moved = app
            .world_mut()
            .spawn((Transform::default(), Velocity { grounded: true, ..Default::default() }))
            .id();

        let mut other = App::new();
        other.insert_resource(ActuatorDelivery::in_memory());
        other.add_systems(Update, apply_actuator_outputs);
        other.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        let still = other
            .world_mut()
            .spawn((Transform::default(), Velocity { grounded: true, ..Default::default() }))
            .id();

        submit_actuator_output_to(app.world(), moved, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        app.update();
        other.update();

        assert_eq!(
            app.world().get::<Velocity>(moved).unwrap().linvel.y,
            IMPULSE_VELOCITY_SCALE,
            "own world impulse applied"
        );
        assert_eq!(
            other.world().get::<Velocity>(still).unwrap().linvel.y,
            0.0,
            "other world unaffected"
        );
    }

    // TASK-711 helper: app with the per-world delivery port and
    // diagnosis resource installed, one ambiguous actor
    // (PlayerController + implicit logic route, no explicit
    // MovementOwner) spawned.
    #[cfg(test)]
    fn ambiguous_owner_app() -> (App, Entity) {
        use crate::ports_bridge::ActuatorDelivery;
        use gameplay_runtime::components::PlayerController;

        let mut app = App::new();
        app.insert_resource(ActuatorDelivery::in_memory());
        app.init_resource::<AmbiguousOwnerDiagnostics>();
        app.add_systems(Update, apply_actuator_outputs);
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        let actor = app.world_mut().spawn(PlayerController::default()).id();
        (app, actor)
    }

    // TASK-711 AC3: an ambiguous actor is diagnosed once per
    // world/attempt; a repeat drain in the same attempt does not
    // re-diagnose (dedup preserved).
    #[test]
    fn test_ambiguous_owner_diagnosed_once_per_attempt() {
        let (mut app, actor) = ambiguous_owner_app();

        submit_actuator_output_to(app.world(), actor, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        app.update();
        let diag = app.world().resource::<AmbiguousOwnerDiagnostics>();
        assert!(diag.has_warned(actor), "first ambiguous drain diagnoses the actor");
        assert_eq!(diag.len(), 1);

        submit_actuator_output_to(app.world(), actor, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        app.update();
        let diag = app.world().resource::<AmbiguousOwnerDiagnostics>();
        assert_eq!(diag.len(), 1, "same-attempt repeat stays deduplicated");
        assert!(diag.has_warned(actor));
    }

    // TASK-711 AC2: two worlds whose allocators hand out the same
    // entity bits diagnose independently — one's diagnosis never
    // suppresses the other's, and a fresh world starts empty.
    #[test]
    fn test_two_worlds_same_bits_diagnose_independently() {
        let (mut app_a, actor_a) = ambiguous_owner_app();
        let (mut app_b, actor_b) = ambiguous_owner_app();
        assert_eq!(
            actor_a.to_bits(),
            actor_b.to_bits(),
            "test premise: both worlds allocate identical bits"
        );

        submit_actuator_output_to(app_a.world(), actor_a, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        app_a.update();
        assert!(
            app_a.world().resource::<AmbiguousOwnerDiagnostics>().has_warned(actor_a),
            "world A diagnosed its actor"
        );
        assert!(
            app_b.world().resource::<AmbiguousOwnerDiagnostics>().is_empty(),
            "world B untouched by A's diagnosis despite identical bits"
        );

        submit_actuator_output_to(app_b.world(), actor_b, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        app_b.update();
        assert!(
            app_b.world().resource::<AmbiguousOwnerDiagnostics>().has_warned(actor_b),
            "world B diagnoses its own actor independently"
        );
        assert_eq!(app_a.world().resource::<AmbiguousOwnerDiagnostics>().len(), 1);
        assert_eq!(app_b.world().resource::<AmbiguousOwnerDiagnostics>().len(), 1);
    }

    // TASK-711 AC1: despawn/rebuild prunes the diagnosis store —
    // the dead entry is dropped on the next drain and the rebuilt
    // actor (new generation) is diagnosed afresh, keeping growth
    // bounded.
    #[test]
    fn test_diagnostics_prune_on_despawn_and_rebuild() {
        use gameplay_runtime::components::PlayerController;

        let (mut app, actor) = ambiguous_owner_app();
        submit_actuator_output_to(app.world(), actor, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        app.update();
        assert_eq!(app.world().resource::<AmbiguousOwnerDiagnostics>().len(), 1);

        // Despawn (preview rebuild does exactly this), then drain
        // an unrelated live entity: the dead entry must be pruned.
        app.world_mut().despawn(actor);
        let bystander = app.world_mut().spawn(Transform::default()).id();
        submit_actuator_output_to(app.world(), bystander, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        app.update();
        assert!(
            app.world().resource::<AmbiguousOwnerDiagnostics>().is_empty(),
            "despawned actor pruned from the store"
        );

        // Rebuild: a fresh actor under a new generation is
        // diagnosed again, and only it is remembered.
        let rebuilt = app.world_mut().spawn(PlayerController::default()).id();
        assert_ne!(rebuilt, actor, "rebuild allocates a new generation");
        submit_actuator_output_to(app.world(), rebuilt, "impulse", PortValue::Vec2 { x: 0.0, y: 1.0 });
        app.update();
        let diag = app.world().resource::<AmbiguousOwnerDiagnostics>();
        assert!(diag.has_warned(rebuilt), "rebuilt actor diagnosed afresh");
        assert!(!diag.has_warned(actor), "stale pre-rebuild entry gone");
        assert_eq!(diag.len(), 1, "store bounded by live ambiguous actors");
    }

    // TASK-711 AC1+AC2 (unit): dedup on repeat, prune keeps only
    // live entries, clear restarts a retained store.
    #[test]
    fn test_diagnostics_store_dedup_prune_clear() {
        let mut diag = AmbiguousOwnerDiagnostics::default();
        assert!(diag.is_empty(), "fresh store starts empty (new world/attempt)");

        let a = Entity::from_bits(711_001);
        let b = Entity::from_bits(711_002);
        assert!(diag.mark_warned(a), "first mark reports new");
        assert!(!diag.mark_warned(a), "repeat mark reports already-warned");
        assert!(diag.mark_warned(b));
        assert_eq!(diag.len(), 2);

        diag.prune(|entity| entity == a);
        assert_eq!(diag.len(), 1, "prune drops non-live entries");
        assert!(diag.has_warned(a));
        assert!(!diag.has_warned(b));

        diag.clear();
        assert!(diag.is_empty(), "restart on a retained store forgets diagnoses");
        assert!(diag.mark_warned(a), "after restart the actor diagnoses again");
    }
}
