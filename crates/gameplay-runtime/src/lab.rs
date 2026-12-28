//! Gameplay Lab behaviours: composable sensor→actuator units over
//! the shared runtime (TASK-229, composable-studio C23).
//!
//! Every behaviour here is **one definition in this crate**,
//! consumed unchanged by the headless profile
//! ([`crate::runtime::add_gameplay_plugins`]) and by the editor
//! preview (`editor-bevy::preview_runtime::add_preview_gameplay_systems`,
//! gated to Play mode — the TASK-190/203 pattern). There is no Lab
//! runtime parallel to the existing movement/jump/patrol/pickup/
//! match systems: the Lab chain is ordered after player movement
//! (sensors see post-move positions) and before pickup collision
//! and match outcome (carried/granted state is visible the same
//! tick).
//!
//! ## Behaviours (parameters typed in `editor-model::gameplay_lab`)
//!
//! - **Moving platform + rider carry** — a ping-pong platform
//!   (spawn-origin ± range, the patrol rule) moves; any actor
//!   standing on its top surface (support sensor: bottom within
//!   tolerance of the top, x within the half-width) is displaced by
//!   exactly the platform delta (position actuator), with a
//!   [`LabEventKind::RiderCarried`] diagnostic per carried actor.
//! - **Waypoint / seek movement** — generalisations of the existing
//!   patrol: waypoint ping-pong with arrival events, and seek by
//!   entity name with arrival snap (no overshoot).
//! - **Kinematic projectiles** — queued shots spawn next tick with
//!   the scenario velocity/life/half-extent, advance by
//!   `velocity * dt`, and impact sensor volumes
//!   ([`ImpactTarget`]): typed impact event, despawn, optional
//!   resource grant to the player. Expiry is a typed event too.
//! - **Resources/inventory** — [`Inventory`] balances on the player;
//!   [`ResourcePickup`] credits on overlap (the pickup hitbox rule);
//!   [`Door`] spends on zone entry or reports
//!   [`LabEventKind::DoorDenied`] (typed insufficient-resource
//!   diagnostic, never silence).
//! - **Rules** — [`LabRule`] zone entry → resource condition →
//!   consequence (grant and/or open a named door), latched once;
//!   a failed condition reports [`LabEventKind::RuleBlocked`].
//!
//! ## Diagnostics
//!
//! [`LabState`] is the Lab's observable surface: a deterministic
//! per-tick event log (bounded ring, [`LAB_EVENT_CAPACITY`]) plus
//! per-behaviour reads ([`LabState::diagnostic`],
//! [`LabState::last_for`]). It is a *witness log* over the same
//! systems, not a second source of truth: positions live on the
//! entities, balances on [`Inventory`], match outcome on
//! [`MatchState`](crate::match_state::MatchState).
//!
//! ## Dynamics backend decision (evidence first)
//!
//! C17 ([`editor-model::physics`]) deferred body dynamics here and
//! evaluated the candidates on 2026-12-23: avian2d 0.8.0 (MIT OR
//! Apache-2.0, pins bevy 0.20 — matching this workspace's 0.20.1)
//! was the preferred candidate over rapier2d 0.36.1 (Apache-2.0,
//! engine-agnostic, needs a glue layer). **Decision for C23: defer
//! adoption again, deliberately.** Evidence: (1) adopting avian
//! now forks body dynamics beside the witness systems above
//! (movement/jump are declared witness impulses, TASK-190) before
//! anyone decides who owns bodies when both exist; (2) its WASM
//! size against the ADR-0029 budget is unmeasured — C17 recorded
//! the same measurement gap for rapier's parry/nalgebra stack;
//! (3) every Lab behaviour in this slice is honestly kinematic
//! over sensors (platforms are actuators by construction, doors
//! and rules are sensors, projectiles are swept at sensor level),
//! so no behaviour needs a solver to be correct.
//!
//! Conversion contract when a backend lands: baked
//! `editor_model::physics` polygons + material/filter/role map 1:1
//! onto backend colliders (C17), [`MovingPlatform`] becomes a
//! kinematic body whose velocity drives the same rider-carry rule,
//! and [`Projectile`] becomes a sensor body — the parameter types
//! here are the authored contract either way.
//!
//! **NOT_RUN in this slice:** gravity/resting/penetration dynamics
//! (no backend, above — no home-grown integrator ships disguised
//! as physics); the interactive GUI Lab panel (the preview profile
//! runs these systems today, proven by the parity test; a React
//! panel + WASM ops are follow-up on the same bridge).

use std::collections::{BTreeMap, VecDeque};

// TASK-392: systems/plugin below are execution (`bevy2d`); the Lab
// data types (events, requests, state, components) are pure
// interpretation surface and stay Bevy-free.
#[cfg(feature = "bevy2d")]
use bevy::prelude::*;

#[cfg(feature = "bevy2d")]
use crate::collision::PICKUP_HITBOX_HALF;
#[cfg(feature = "bevy2d")]
use crate::components::PlayerController;

/// Bounded capacity of the Lab event ring log.
pub const LAB_EVENT_CAPACITY: usize = 512;
/// Actor half-extent (px) for the support sensor: the sample's
/// sprites are 32×32, so a standing rider's bottom is at
/// `y - RIDER_HALF` (same convention as [`PICKUP_HITBOX_HALF`]).
pub const RIDER_HALF: f32 = 16.0;
/// Tolerance (px) between a rider's bottom and a platform's top
/// surface for the support sensor to report contact.
pub const SUPPORT_TOLERANCE: f32 = 2.0;

// ─────────────────────────────────────────────────────────────────────────
// Diagnostics: typed events, bounded log, per-behaviour reads
// ─────────────────────────────────────────────────────────────────────────

/// One typed Lab diagnostic event. `tick` is the Lab tick (one per
/// [`lab_tick_system`] run) at which the behaviour fired.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LabEvent {
    /// Lab tick of the event.
    pub tick: u64,
    /// Behaviour/entity name the event belongs to.
    pub behavior: String,
    /// What happened.
    pub kind: LabEventKind,
}

/// The typed kinds of Lab diagnostic.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum LabEventKind {
    /// A rider was displaced by a platform's delta this tick.
    RiderCarried {
        /// Rider entity name.
        entity: String,
        /// Platform displacement applied this tick.
        dx: f32,
        /// Platform displacement applied this tick.
        dy: f32,
    },
    /// A waypoint mover arrived at a waypoint.
    WaypointReached {
        /// Mover entity name.
        entity: String,
        /// Index of the waypoint arrived at.
        index: usize,
    },
    /// A seeker snapped onto its target (arrival, once per approach).
    SeekArrived {
        /// Seeker entity name.
        entity: String,
        /// Target entity name.
        target: String,
    },
    /// A projectile impacted a sensor target.
    ProjectileImpact {
        /// Shot behaviour label that fired it.
        shot: String,
        /// Impacted target entity name.
        target: String,
        /// Impact position (the shot's position this tick).
        x: f32,
        /// Impact position (the shot's position this tick).
        y: f32,
    },
    /// A projectile exhausted its lifetime without impacting.
    ProjectileExpired {
        /// Shot behaviour label that fired it.
        shot: String,
        /// Expiry position.
        x: f32,
        /// Expiry position.
        y: f32,
    },
    /// A resource balance increased.
    ResourceGranted {
        /// Entity whose inventory was credited.
        entity: String,
        /// Resource kind.
        resource: String,
        /// Amount credited.
        amount: i32,
        /// Balance after the credit.
        balance_after: i32,
    },
    /// A resource balance was spent (door opening).
    ResourceSpent {
        /// Entity whose inventory was debited.
        entity: String,
        /// Resource kind.
        resource: String,
        /// Amount spent.
        amount: i32,
        /// Balance after the spend.
        balance_after: i32,
    },
    /// A door opened by spending its cost.
    DoorOpened {
        /// Door entity name.
        entity: String,
        /// Resource spent.
        resource: String,
        /// Cost paid.
        cost: i32,
    },
    /// A door refused to open: insufficient resource (typed, on
    /// zone entry — the Lab never fails silently).
    DoorDenied {
        /// Door entity name.
        entity: String,
        /// Resource that was lacking.
        resource: String,
        /// Balance held at refusal.
        have: i32,
        /// Balance required.
        needed: i32,
    },
    /// A rule fired its consequence.
    RuleFired {
        /// Rule entity name.
        entity: String,
        /// Human-readable consequence summary (`grant:key+1;open:Door`).
        action: String,
    },
    /// A rule's resource condition did not hold on entry.
    RuleBlocked {
        /// Rule entity name.
        entity: String,
        /// Resource that was lacking.
        resource: String,
        /// Balance held at refusal.
        have: i32,
        /// Minimum required.
        needed: i32,
    },
}

/// Per-behaviour diagnostic read: where a Lab panel or test looks
/// for "what did this behaviour last do, and when".
#[derive(Debug, Clone, PartialEq)]
pub struct LabBehaviorDiagnostic {
    /// Behaviour/entity name queried.
    pub behavior: String,
    /// Current Lab tick.
    pub tick: u64,
    /// Most recent event for this behaviour, if any.
    pub last_event: Option<LabEvent>,
}

/// A queued shot: fired through [`LabState::queue_shot`] between
/// ticks (a real input path — the same resource exists in headless
/// and preview), spawned by the projectile system at the end of
/// the next Lab tick and moving from the tick after that.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ShotRequest {
    /// Behaviour label stamped on the shot's events (e.g. `"gun"`).
    pub behavior: String,
    /// Spawn position `[x, y]`.
    pub from: [f32; 2],
    /// Initial velocity (world units/s).
    pub velocity: [f32; 2],
    /// Lifetime in historical 100 ms units (≥ 1): one unit is
    /// one tick of [`crate::runtime::SimulationRulesVersion::Historical10Hz`],
    /// i.e. 0.1 s of flight, whatever tick version the profile
    /// runs. The projectile system converts it into profile
    /// ticks at spawn (TASK-633), so the physical flight time
    /// is the same under the 10 Hz and 60 Hz rules versions.
    pub life_ticks: u32,
    /// Shot half-extent for impact overlap.
    pub half: f32,
}

/// Lab observable state: tick counter, bounded deterministic event
/// log and pending shots. One resource, initialised by
/// [`crate::runtime::init_gameplay_resources`] in every profile.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "bevy2d", derive(Resource))]
// TASK-392: `shot_seq`/`push`/`next_shot_name` are driven by the
// gated projectile system; harmless dead state in the pure build.
#[cfg_attr(not(feature = "bevy2d"), allow(dead_code))]
pub struct LabState {
    tick: u64,
    events: VecDeque<LabEvent>,
    pending_shots: Vec<ShotRequest>,
    shot_seq: u64,
}

impl Default for LabState {
    fn default() -> Self {
        Self {
            tick: 0,
            events: VecDeque::with_capacity(LAB_EVENT_CAPACITY),
            pending_shots: Vec::new(),
            shot_seq: 0,
        }
    }
}

impl LabState {
    /// Current Lab tick (Lab system runs since init).
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// The bounded event log, oldest first (deterministic by tick).
    pub fn events(&self) -> &VecDeque<LabEvent> {
        &self.events
    }

    /// All events belonging to `behavior`, oldest first.
    pub fn events_for(&self, behavior: &str) -> Vec<&LabEvent> {
        self.events
            .iter()
            .filter(|e| e.behavior == behavior)
            .collect()
    }

    /// Most recent event for `behavior`, if any.
    pub fn last_for(&self, behavior: &str) -> Option<&LabEvent> {
        self.events.iter().rev().find(|e| e.behavior == behavior)
    }

    /// Diagnostic read for one behaviour (its last event + tick).
    pub fn diagnostic(&self, behavior: &str) -> LabBehaviorDiagnostic {
        LabBehaviorDiagnostic {
            behavior: behavior.to_string(),
            tick: self.tick,
            last_event: self.last_for(behavior).cloned(),
        }
    }

    /// Queue a shot to spawn at the next projectile tick.
    pub fn queue_shot(&mut self, shot: ShotRequest) {
        self.pending_shots.push(shot);
    }

    /// Number of shots queued but not yet spawned.
    pub fn pending_shots(&self) -> usize {
        self.pending_shots.len()
    }

    /// Shots queued but not yet spawned, in queue order (read-only
    /// peek: the projectile system still drains them on the next
    /// tick). The C25 replay recorder captures exactly this slice
    /// before each recorded tick — a replay that skipped the queue
    /// would lose every projectile (TASK-231).
    pub fn pending_shot_requests(&self) -> &[ShotRequest] {
        &self.pending_shots
    }

    fn push(&mut self, behavior: &str, kind: LabEventKind) {
        if self.events.len() >= LAB_EVENT_CAPACITY {
            self.events.pop_front();
        }
        self.events.push_back(LabEvent {
            tick: self.tick,
            behavior: behavior.to_string(),
            kind,
        });
    }

    fn next_shot_name(&mut self, behavior: &str) -> String {
        self.shot_seq += 1;
        format!("{behavior}-shot{}", self.shot_seq)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Components: inventory, platform, movers, projectile, sensors
// ─────────────────────────────────────────────────────────────────────────

/// Player inventory: resource balances the Lab economy moves.
/// Balances never go negative — spends are guarded by the door
/// sensor, which reports the refusal as a diagnostic instead.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct Inventory {
    /// Balance per resource kind.
    pub balances: BTreeMap<String, i32>,
}

impl Inventory {
    /// Current balance of `resource` (0 when never credited).
    pub fn balance(&self, resource: &str) -> i32 {
        self.balances.get(resource).copied().unwrap_or(0)
    }

    /// Credit `amount` (may be negative, clamped at 0); returns the
    /// new balance.
    pub fn add(&mut self, resource: &str, amount: i32) -> i32 {
        let next = (self.balance(resource) + amount).max(0);
        self.balances.insert(resource.to_string(), next);
        next
    }

    /// Try to spend `cost`; on success returns the new balance, on
    /// insufficient funds returns `None` and mutates nothing.
    pub fn try_spend(&mut self, resource: &str, cost: i32) -> Option<i32> {
        let have = self.balance(resource);
        if have < cost {
            return None;
        }
        let next = have - cost;
        self.balances.insert(resource.to_string(), next);
        Some(next)
    }
}

/// A moving platform oscillating along x between
/// `origin ± range` (the patrol rule of `enemy_patrol_system`).
/// `origin_x`/`dir`/`last_delta` are runtime state: the origin
/// seeds from the spawn transform on the first tick, exactly like
/// [`EnemyOrigin`](crate::components::EnemyOrigin).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct MovingPlatform {
    /// Oscillation speed (world units/s).
    pub speed: f32,
    /// Half travel range from the origin (0 = parked).
    pub range: f32,
    /// Support half-width (world units).
    pub half_width: f32,
    /// Platform half-height; support top is `y + half_height`.
    pub half_height: f32,
    /// Seeded oscillation origin (spawn x on first tick).
    pub origin_x: Option<f32>,
    /// Current travel direction (+1.0 / -1.0).
    pub dir: f32,
    /// Displacement applied this tick (read by the carry system).
    pub last_delta: [f32; 2],
}

impl MovingPlatform {
    /// A platform with the given typed parameters, direction +1.
    pub fn new(speed: f32, range: f32, half_width: f32, half_height: f32) -> Self {
        Self {
            speed,
            range,
            half_width,
            half_height,
            origin_x: None,
            dir: 1.0,
            last_delta: [0.0, 0.0],
        }
    }
}

/// Waypoint mover: travels `waypoints` in order, ping-ponging at
/// the ends. `index`/`going_back` are runtime state.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct WaypointMover {
    /// Travel speed (world units/s).
    pub speed: f32,
    /// Waypoints as `[x, y]` in visit order.
    pub waypoints: Vec<[f32; 2]>,
    /// Index of the waypoint currently sought.
    pub index: usize,
    /// Whether the ping-pong is heading back toward index 0.
    pub going_back: bool,
}

impl WaypointMover {
    /// A mover starting toward `waypoints[0]`.
    pub fn new(speed: f32, waypoints: Vec<[f32; 2]>) -> Self {
        Self {
            speed,
            waypoints,
            index: 0,
            going_back: false,
        }
    }
}

/// Seek mover: travels toward the entity named `target`, snapping
/// onto it on arrival (no overshoot), until the target moves away.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct SeekMover {
    /// Travel speed (world units/s).
    pub speed: f32,
    /// Name of the entity to seek.
    pub target: String,
    /// Whether the arrival event already fired for this approach.
    pub arrived: bool,
}

impl SeekMover {
    /// A seeker for the named target.
    pub fn new(speed: f32, target: impl Into<String>) -> Self {
        Self {
            speed,
            target: target.into(),
            arrived: false,
        }
    }
}

/// A kinematic projectile in flight (spawned from a
/// [`ShotRequest`]). Advances by `velocity * dt` each tick, ages,
/// and impacts the first [`ImpactTarget`] it overlaps.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct Projectile {
    /// Velocity (world units/s).
    pub velocity: [f32; 2],
    /// Remaining lifetime in profile movement ticks (the
    /// originating [`ShotRequest::life_ticks`] historical units
    /// converted at spawn, TASK-633).
    pub life_ticks: u32,
    /// Shot half-extent for impact overlap.
    pub half: f32,
    /// Behaviour label stamped on its events.
    pub behavior: String,
    /// Ticks moved so far.
    pub age: u32,
}

/// A sensor volume projectiles impact. On impact it optionally
/// grants a resource to the player inventory.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct ImpactTarget {
    /// Half-extent on x.
    pub half_x: f32,
    /// Half-extent on y.
    pub half_y: f32,
    /// Resource granted on impact (`None` = impact only).
    pub grant_resource: Option<String>,
    /// Granted amount.
    pub grant_amount: i32,
}

/// A collectible crediting `amount` of `resource` to the player on
/// overlap (the [`PICKUP_HITBOX_HALF`] rule), then despawning.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct ResourcePickup {
    /// Resource kind credited.
    pub resource: String,
    /// Amount credited (> 0 in validated scenarios).
    pub amount: i32,
}

/// A door sensor: on player zone entry it spends `cost` of
/// `resource` and opens, or stays shut with a typed
/// [`LabEventKind::DoorDenied`] diagnostic. `inside` tracks the
/// zone edge so refusals fire once per entry, not per tick.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct Door {
    /// Resource spent to open.
    pub resource: String,
    /// Cost in `resource` units.
    pub cost: i32,
    /// Zone half-extent on x.
    pub half_x: f32,
    /// Zone half-extent on y.
    pub half_y: f32,
    /// Whether the door has opened.
    pub open: bool,
    /// Whether the player was inside on the previous tick.
    pub inside: bool,
}

impl Door {
    /// A closed door with the given typed parameters.
    pub fn new(resource: impl Into<String>, cost: i32, half_x: f32, half_y: f32) -> Self {
        Self {
            resource: resource.into(),
            cost,
            half_x,
            half_y,
            open: false,
            inside: false,
        }
    }
}

/// A rule zone: on player entry, check the optional resource
/// condition, then apply the consequence (grant and/or open a
/// named door) exactly once (`fired` latch), or report
/// [`LabEventKind::RuleBlocked`].
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "bevy2d", derive(Component))]
pub struct LabRule {
    /// Zone half-extent on x.
    pub half_x: f32,
    /// Zone half-extent on y.
    pub half_y: f32,
    /// Required `(resource, minimum balance)`, if any.
    pub requires: Option<(String, i32)>,
    /// Granted `(resource, amount)`, if any.
    pub grant: Option<(String, i32)>,
    /// Door entity name opened on fire, if any.
    pub opens_door: Option<String>,
    /// Whether the consequence already fired.
    pub fired: bool,
    /// Whether the player was inside on the previous tick.
    pub inside: bool,
}

impl LabRule {
    /// A rule with the given typed parameters, not yet fired.
    pub fn new(
        half_x: f32,
        half_y: f32,
        requires: Option<(String, i32)>,
        grant: Option<(String, i32)>,
        opens_door: Option<String>,
    ) -> Self {
        Self {
            half_x,
            half_y,
            requires,
            grant,
            opens_door,
            fired: false,
            inside: false,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Systems (one chain; same registration in headless and preview)
// ─────────────────────────────────────────────────────────────────────────

#[cfg(feature = "bevy2d")]
fn name_of(name: Option<&Name>) -> String {
    name.map(|n| n.as_str().to_string()).unwrap_or_default()
}

/// Advance the Lab tick counter (first system of the Lab chain).
#[cfg(feature = "bevy2d")]
pub fn lab_tick_system(mut state: Option<ResMut<LabState>>) {
    if let Some(state) = state.as_deref_mut() {
        state.tick += 1;
    }
}

/// Move every [`MovingPlatform`] by its ping-pong rule, recording
/// `last_delta` for the carry system (the actuator half of the
/// support behaviour).
#[cfg(feature = "bevy2d")]
pub fn lab_platform_system(time: Res<Time>, mut q: Query<(&mut Transform, &mut MovingPlatform)>) {
    let dt = time.delta_secs();
    for (mut t, mut platform) in &mut q {
        let origin_x = *platform.origin_x.get_or_insert(t.translation.x);
        let mut delta = 0.0;
        if platform.range > 0.0 {
            if t.translation.x >= origin_x + platform.range {
                platform.dir = -1.0;
            } else if t.translation.x <= origin_x - platform.range {
                platform.dir = 1.0;
            }
            delta = platform.dir * platform.speed * dt;
            t.translation.x += delta;
        }
        platform.last_delta = [delta, 0.0];
    }
}

/// Carry every actor standing on a platform by that platform's
/// delta this tick (support sensor → position actuator). Actors
/// are entities without [`MovingPlatform`]/[`Projectile`]; the
/// support test is bottom-on-top within [`SUPPORT_TOLERANCE`] and
/// x within the platform half-width (inclusive).
#[allow(clippy::too_many_arguments)]
#[cfg(feature = "bevy2d")]
pub fn lab_carry_system(
    mut state: Option<ResMut<LabState>>,
    platforms: Query<(&Name, &Transform, &MovingPlatform)>,
    mut riders: Query<
        (Entity, Option<&Name>, &mut Transform),
        (Without<MovingPlatform>, Without<Projectile>),
    >,
) {
    // Snapshot platform surfaces first: riders are displaced after
    // every platform has moved (the platform system already ran).
    let surfaces: Vec<(String, f32, f32, f32, f32, [f32; 2])> = platforms
        .iter()
        .map(|(name, t, p)| {
            (
                name_of(Some(name)),
                t.translation.x,
                t.translation.y + p.half_height,
                p.half_width,
                p.half_height,
                p.last_delta,
            )
        })
        .collect();
    if surfaces.is_empty() {
        return;
    }
    // Deterministic rider order (by name): query iteration order
    // is archetype order, which legitimately differs between the
    // headless and preview profiles — diagnostics must not.
    let mut rider_list: Vec<(String, Entity)> = riders
        .iter()
        .map(|(entity, name, _t)| (name_of(name), entity))
        .collect();
    rider_list.sort();
    for (rider_name, entity) in rider_list {
        let Ok((_entity, _name, mut t)) = riders.get_mut(entity) else {
            continue;
        };
        let rider_bottom = t.translation.y - RIDER_HALF;
        for (pname, px, top, half_width, _hh, delta) in &surfaces {
            if (rider_bottom - top).abs() <= SUPPORT_TOLERANCE
                && (t.translation.x - px).abs() <= *half_width
            {
                t.translation.x += delta[0];
                t.translation.y += delta[1];
                if let Some(state) = state.as_deref_mut() {
                    state.push(
                        pname,
                        LabEventKind::RiderCarried {
                            entity: rider_name.clone(),
                            dx: delta[0],
                            dy: delta[1],
                        },
                    );
                }
                break;
            }
        }
    }
}

#[cfg(feature = "bevy2d")]
fn step_toward(pos: &mut Vec3, target: [f32; 2], max_step: f32) -> bool {
    let dx = target[0] - pos.x;
    let dy = target[1] - pos.y;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist <= max_step || dist == 0.0 {
        pos.x = target[0];
        pos.y = target[1];
        true
    } else {
        pos.x += dx / dist * max_step;
        pos.y += dy / dist * max_step;
        false
    }
}

/// Move waypoint and seek movers toward their destinations.
/// One query serves both mover kinds (plus the named-position
/// snapshot seek targets resolve against) so no two queries fight
/// over `Transform` in the same system.
#[cfg(feature = "bevy2d")]
pub fn lab_mover_system(
    time: Res<Time>,
    mut state: Option<ResMut<LabState>>,
    mut q: Query<(
        Option<&Name>,
        &mut Transform,
        Option<&mut WaypointMover>,
        Option<&mut SeekMover>,
    )>,
) {
    let dt = time.delta_secs();
    let positions: BTreeMap<String, [f32; 2]> = q
        .iter()
        .filter_map(|(name, t, _, _)| {
            name.map(|n| (n.as_str().to_string(), [t.translation.x, t.translation.y]))
        })
        .collect();
    for (name, mut t, waypoint, seeker) in &mut q {
        if let Some(mut mover) = waypoint {
            if mover.waypoints.is_empty() {
                continue;
            }
            let target = mover.waypoints[mover.index.min(mover.waypoints.len() - 1)];
            if step_toward(&mut t.translation, target, mover.speed * dt) {
                let entity = name_of(name);
                if let Some(state) = state.as_deref_mut() {
                    state.push(
                        &entity.clone(),
                        LabEventKind::WaypointReached {
                            entity,
                            index: mover.index,
                        },
                    );
                }
                // Ping-pong advance.
                if mover.waypoints.len() > 1 {
                    if mover.going_back {
                        if mover.index == 0 {
                            mover.going_back = false;
                            mover.index = 1;
                        } else {
                            mover.index -= 1;
                        }
                    } else if mover.index + 1 >= mover.waypoints.len() {
                        mover.going_back = true;
                        mover.index = mover.waypoints.len() - 2;
                    } else {
                        mover.index += 1;
                    }
                }
            }
        }
        if let Some(mut seeker) = seeker {
            let Some(target) = positions.get(&seeker.target) else {
                continue;
            };
            let arrived = step_toward(&mut t.translation, *target, seeker.speed * dt);
            if arrived && !seeker.arrived {
                if let Some(state) = state.as_deref_mut() {
                    let entity = name_of(name);
                    state.push(
                        &entity.clone(),
                        LabEventKind::SeekArrived {
                            entity,
                            target: seeker.target.clone(),
                        },
                    );
                }
            }
            seeker.arrived = arrived;
        }
    }
}

/// Advance projectiles and resolve impacts. One query serves
/// projectiles, impact targets and the player inventory in three
/// sequential passes (snapshot targets → move/impact → credit the
/// player), so no two queries fight over `Transform`. Queued shots
/// spawn at the start of the tick and first move on the next one.
#[allow(clippy::too_many_arguments)]
#[cfg(feature = "bevy2d")]
pub fn lab_projectile_system(
    mut commands: Commands,
    time: Res<Time>,
    clock: Option<Res<crate::runtime::WorldStepClock>>,
    mut state: Option<ResMut<LabState>>,
    mut q: Query<(
        Entity,
        Option<&Name>,
        &mut Transform,
        Option<&mut Projectile>,
        Option<&ImpactTarget>,
        Option<&PlayerController>,
        Option<&mut Inventory>,
    )>,
) {
    let dt = time.delta_secs();
    // TASK-633: a shot's `life_ticks` counts historical 100 ms
    // units; convert to this profile's declared tick (the
    // shared step clock, TASK-611) so physical flight time is
    // conserved across rules versions — 10 units fly 1.0 s at
    // 10 Hz and at 60 Hz (60 profile ticks) alike. Bare
    // registrations without the clock keep the literal count.
    let profile_tick_secs = clock.as_deref().map(|c| c.tick_dt());
    let to_profile_ticks = |life_ticks: u32| -> u32 {
        match profile_tick_secs {
            Some(tick_secs) if tick_secs > 0.0 && life_ticks > 0 => {
                let converted =
                    (life_ticks as f32 * crate::runtime::DEFAULT_TICK_DT_SECS / tick_secs).round();
                converted.max(1.0) as u32
            }
            _ => life_ticks,
        }
    };
    // Spawn queued shots (visible to this query next tick).
    if let Some(state) = state.as_deref_mut() {
        let pending: Vec<ShotRequest> = state.pending_shots.drain(..).collect();
        for shot in pending {
            let name = state.next_shot_name(&shot.behavior);
            commands.spawn((
                Name::new(name),
                Transform::from_translation(Vec3::new(shot.from[0], shot.from[1], 0.0)),
                Projectile {
                    velocity: shot.velocity,
                    life_ticks: to_profile_ticks(shot.life_ticks),
                    half: shot.half,
                    behavior: shot.behavior,
                    age: 0,
                },
            ));
        }
    }
    // Pass 1: snapshot impact targets.
    struct TargetSnap {
        name: String,
        x: f32,
        y: f32,
        half_x: f32,
        half_y: f32,
        grant: Option<(String, i32)>,
    }
    let targets: Vec<TargetSnap> = q
        .iter()
        .filter_map(|(_e, name, t, _p, target, _pc, _inv)| {
            target.map(|target| TargetSnap {
                name: name_of(name),
                x: t.translation.x,
                y: t.translation.y,
                half_x: target.half_x,
                half_y: target.half_y,
                grant: target
                    .grant_resource
                    .as_ref()
                    .map(|r| (r.clone(), target.grant_amount)),
            })
        })
        .collect();
    if targets.is_empty() && q.iter().all(|(_, _, _, p, _, _, _)| p.is_none()) {
        return;
    }
    // Pass 2: move projectiles, resolve impact/expiry.
    let mut grants: Vec<(String, i32, String)> = Vec::new(); // (resource, amount, target name)
    let mut impacted: Vec<Entity> = Vec::new();
    for (entity, _name, mut t, projectile, _target, _pc, _inv) in &mut q {
        let Some(mut shot) = projectile else {
            continue;
        };
        t.translation.x += shot.velocity[0] * dt;
        t.translation.y += shot.velocity[1] * dt;
        shot.age += 1;
        let hit = targets.iter().find(|target| {
            (t.translation.x - target.x).abs() < shot.half + target.half_x
                && (t.translation.y - target.y).abs() < shot.half + target.half_y
        });
        if let Some(target) = hit {
            if let Some(state) = state.as_deref_mut() {
                state.push(
                    &shot.behavior.clone(),
                    LabEventKind::ProjectileImpact {
                        shot: shot.behavior.clone(),
                        target: target.name.clone(),
                        x: t.translation.x,
                        y: t.translation.y,
                    },
                );
            }
            if let Some((resource, amount)) = &target.grant {
                grants.push((resource.clone(), *amount, target.name.clone()));
            }
            impacted.push(entity);
        } else if shot.age >= shot.life_ticks {
            if let Some(state) = state.as_deref_mut() {
                state.push(
                    &shot.behavior.clone(),
                    LabEventKind::ProjectileExpired {
                        shot: shot.behavior.clone(),
                        x: t.translation.x,
                        y: t.translation.y,
                    },
                );
            }
            impacted.push(entity);
        }
    }
    for entity in impacted {
        commands.entity(entity).despawn();
    }
    // Pass 3: credit the (unique) player's inventory from impacts.
    if !grants.is_empty() {
        for (_e, name, _t, _p, _target, player, inventory) in &mut q {
            if player.is_some() {
                let Some(mut inventory) = inventory else {
                    break;
                };
                let entity_name = name_of(name);
                for (resource, amount, target_name) in &grants {
                    let after = inventory.add(resource, *amount);
                    if let Some(state) = state.as_deref_mut() {
                        state.push(
                            target_name,
                            LabEventKind::ResourceGranted {
                                entity: entity_name.clone(),
                                resource: resource.clone(),
                                amount: *amount,
                                balance_after: after,
                            },
                        );
                    }
                }
                break;
            }
        }
    }
}

/// Sense the player against resource pickups, doors and rules.
/// Pass 1 snapshots the unique player (position + balances);
/// pass 2 evaluates pickups → doors → rules in entity order
/// against a local balance map and emits the typed diagnostics;
/// pass 3 writes balances back and applies rule door-openings.
/// Zone refusals fire on entry only (edge-triggered).
#[allow(clippy::too_many_arguments)]
#[cfg(feature = "bevy2d")]
pub fn lab_sensing_system(
    mut commands: Commands,
    mut state: Option<ResMut<LabState>>,
    mut q: Query<(
        Entity,
        Option<&Name>,
        &Transform,
        Option<&PlayerController>,
        Option<&mut Inventory>,
        Option<&ResourcePickup>,
        Option<&mut Door>,
        Option<&mut LabRule>,
    )>,
) {
    // Pass 1: the unique player, if exactly one exists.
    let mut player: Option<(String, f32, f32, BTreeMap<String, i32>)> = None;
    let mut player_count = 0usize;
    for (_e, name, t, pc, inventory, _pickup, _door, _rule) in q.iter() {
        if pc.is_some() {
            player_count += 1;
            player = Some((
                name_of(name),
                t.translation.x,
                t.translation.y,
                inventory
                    .map(|inv| inv.balances.clone())
                    .unwrap_or_default(),
            ));
        }
    }
    if player_count != 1 {
        return;
    }
    let (player_name, px, py, mut balances) = player.expect("count == 1");
    let balance_of = |balances: &BTreeMap<String, i32>, resource: &str| -> i32 {
        balances.get(resource).copied().unwrap_or(0)
    };
    let mut despawns: Vec<Entity> = Vec::new();
    let mut doors_to_open: Vec<String> = Vec::new();
    // Pass 2: evaluate sensors.
    for (entity, name, t, pc, _inv, pickup, door, rule) in &mut q {
        if pc.is_some() {
            continue; // the player entity itself carries none of these
        }
        let ename = name_of(name);
        if let Some(pickup) = pickup {
            if (px - t.translation.x).abs() < PICKUP_HITBOX_HALF
                && (py - t.translation.y).abs() < PICKUP_HITBOX_HALF
            {
                let entry = balances.entry(pickup.resource.clone()).or_insert(0);
                *entry = (*entry + pickup.amount).max(0);
                let after = *entry;
                if let Some(state) = state.as_deref_mut() {
                    state.push(
                        &ename.clone(),
                        LabEventKind::ResourceGranted {
                            entity: player_name.clone(),
                            resource: pickup.resource.clone(),
                            amount: pickup.amount,
                            balance_after: after,
                        },
                    );
                }
                despawns.push(entity);
            }
            continue;
        }
        if let Some(mut door) = door {
            let inside = (px - t.translation.x).abs() < door.half_x
                && (py - t.translation.y).abs() < door.half_y;
            let entered = inside && !door.inside;
            door.inside = inside;
            if entered && !door.open {
                let have = balance_of(&balances, &door.resource);
                if have >= door.cost {
                    let after = have - door.cost;
                    balances.insert(door.resource.clone(), after);
                    door.open = true;
                    if let Some(state) = state.as_deref_mut() {
                        state.push(
                            &ename.clone(),
                            LabEventKind::ResourceSpent {
                                entity: player_name.clone(),
                                resource: door.resource.clone(),
                                amount: door.cost,
                                balance_after: after,
                            },
                        );
                        state.push(
                            &ename.clone(),
                            LabEventKind::DoorOpened {
                                entity: ename.clone(),
                                resource: door.resource.clone(),
                                cost: door.cost,
                            },
                        );
                    }
                } else if let Some(state) = state.as_deref_mut() {
                    state.push(
                        &ename.clone(),
                        LabEventKind::DoorDenied {
                            entity: ename.clone(),
                            resource: door.resource.clone(),
                            have,
                            needed: door.cost,
                        },
                    );
                }
            }
            continue;
        }
        if let Some(mut rule) = rule {
            let inside = (px - t.translation.x).abs() < rule.half_x
                && (py - t.translation.y).abs() < rule.half_y;
            let entered = inside && !rule.inside;
            rule.inside = inside;
            if entered && !rule.fired {
                let blocked = rule.requires.as_ref().and_then(|(resource, min)| {
                    let have = balance_of(&balances, resource);
                    (have < *min).then_some((resource.clone(), have, *min))
                });
                if let Some((resource, have, needed)) = blocked {
                    if let Some(state) = state.as_deref_mut() {
                        state.push(
                            &ename.clone(),
                            LabEventKind::RuleBlocked {
                                entity: ename.clone(),
                                resource,
                                have,
                                needed,
                            },
                        );
                    }
                } else {
                    rule.fired = true;
                    let mut parts: Vec<String> = Vec::new();
                    if let Some((resource, amount)) = &rule.grant {
                        let entry = balances.entry(resource.clone()).or_insert(0);
                        *entry = (*entry + *amount).max(0);
                        let after = *entry;
                        parts.push(format!("grant:{resource}+{amount}"));
                        if let Some(state) = state.as_deref_mut() {
                            state.push(
                                &ename.clone(),
                                LabEventKind::ResourceGranted {
                                    entity: player_name.clone(),
                                    resource: resource.clone(),
                                    amount: *amount,
                                    balance_after: after,
                                },
                            );
                        }
                    }
                    if let Some(door_name) = &rule.opens_door {
                        parts.push(format!("open:{door_name}"));
                        doors_to_open.push(door_name.clone());
                    }
                    if let Some(state) = state.as_deref_mut() {
                        state.push(
                            &ename.clone(),
                            LabEventKind::RuleFired {
                                entity: ename.clone(),
                                action: parts.join(";"),
                            },
                        );
                    }
                }
            }
        }
    }
    for entity in despawns {
        commands.entity(entity).despawn();
    }
    // Pass 3: write balances back; apply rule door-openings.
    for (_e, name, _t, pc, inventory, _pickup, door, _rule) in &mut q {
        if pc.is_some() {
            if let Some(mut inventory) = inventory {
                inventory.balances = balances.clone();
            }
        }
        if let Some(mut door) = door {
            if doors_to_open.contains(&name_of(name)) {
                door.open = true;
            }
        }
    }
}

/// Bevy plugin wiring the Lab chain in order: tick → platforms →
/// carry → movers → projectiles → sensing. Profiles that need
/// their own schedule policy (the preview) register the same
/// system functions with gating/ordering instead.
#[cfg(feature = "bevy2d")]
pub struct LabPlugin;

#[cfg(feature = "bevy2d")]
impl Plugin for LabPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LabState>();
        app.add_systems(
            Update,
            (
                lab_tick_system,
                lab_platform_system,
                lab_carry_system,
                lab_mover_system,
                lab_projectile_system,
                lab_sensing_system,
            )
                .chain(),
        );
    }
}
