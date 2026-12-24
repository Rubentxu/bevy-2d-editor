//! Gameplay Lab scenario recipes (TASK-229, composable-studio C23).
//!
//! The Lab's adjustables — the typed parameters of every composed
//! behaviour (movement, moving platforms, projectiles, resources,
//! doors, rules) — are authored and saved here as one versioned
//! [`LabScenario`], published through the C02 recipe pattern
//! ([`LabRecipeState::publish`]): a successful publish bumps the
//! revision and keeps the previous scenario; a failed publish
//! (validation error) records `last_error` and leaves current,
//! previous, revision and fingerprint byte-for-byte intact. The
//! fingerprint reuses the TASK-208 rule verbatim via
//! [`compute_recipe_fingerprint`](crate::recipes::compute_recipe_fingerprint)
//! (recipe id + algorithm version + canonical params), so changing
//! any parameter changes the fingerprint and republishing produces
//! a new revision. Loading the current scenario reproduces the
//! published one exactly (plain serde round-trip).
//!
//! Runtime behaviour lives once in `gameplay-runtime::lab` and is
//! consumed by headless and by the editor preview through the same
//! construction bridge (`editor-bevy::gameplay_lab`); this module
//! owns only the pure, backend-neutral parameter contract. Bodies
//! (gravity, resting, penetration resolution) are **NOT_RUN**: the
//! dynamics backend decision (defer avian2d, ship kinematic
//! behaviours over the existing sensors) and its evidence are
//! recorded in `gameplay-runtime::lab`.
//!
//! Explicitly **NOT_RUN** here: the interactive GUI Lab panel and
//! document-command undo for lab parameters (the recipe publish
//! above is the exercised save path; a failed publish keeps the
//! previous revision, which is the Lab's restore point).

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::recipes::{compute_recipe_fingerprint, RecipeId};

/// Recipe id under which Lab scenarios are fingerprinted (TASK-208).
pub const LAB_RECIPE_ID: &str = "gameplay-lab.scenario";
/// Lab scenario algorithm version; raising it invalidates every
/// previously published scenario fingerprint (the C02 rule).
pub const LAB_ALGORITHM_VERSION: u32 = 1;
/// Fixed simulation step every Lab tick uses (0.1 s, the shared
/// gameplay-runtime clock of TASK-190).
pub const LAB_TICK_DT_SECS: f32 = 0.1;

/// Errors returned by Lab scenario validation and publication.
/// Malformed parameters always fail loudly here — an invalid
/// scenario is never published over a good one.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LabError {
    /// A typed parameter is out of its valid range (non-finite,
    /// non-positive speed/half-extent/cost, zero amount, …).
    #[error("invalid lab parameter: {0}")]
    InvalidParam(String),
    /// Two behaviours claim the same entity name.
    #[error("duplicate lab entity: {0}")]
    DuplicateEntity(String),
    /// The scenario declares no behaviour at all.
    #[error("empty lab scenario: at least one behaviour is required")]
    EmptyScenario,
    /// The scenario name is blank.
    #[error("invalid lab scenario name: must be non-empty")]
    EmptyName,
}

fn finite(name: &str, v: f32) -> Result<(), LabError> {
    if v.is_finite() {
        Ok(())
    } else {
        Err(LabError::InvalidParam(format!(
            "{name} must be finite, got {v}"
        )))
    }
}

fn positive(name: &str, v: f32) -> Result<(), LabError> {
    finite(name, v)?;
    if v > 0.0 {
        Ok(())
    } else {
        Err(LabError::InvalidParam(format!(
            "{name} must be > 0, got {v}"
        )))
    }
}

fn point(name: &str, p: [f32; 2]) -> Result<(), LabError> {
    finite(&format!("{name}.x"), p[0])?;
    finite(&format!("{name}.y"), p[1])
}

/// Default projectile parameters of a scenario: every shot fired in
/// the Lab spawns with these values (velocity in world units/s,
/// lifetime in ticks, half-extent in world units).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ProjectileParams {
    /// Initial velocity (world units per second).
    pub velocity: [f32; 2],
    /// How many ticks a shot lives before it expires.
    pub life_ticks: u32,
    /// Shot half-extent for impact overlap (world units, > 0).
    pub half: f32,
}

impl ProjectileParams {
    /// Validate the typed parameters.
    pub fn validate(&self) -> Result<(), LabError> {
        point("projectile.velocity", self.velocity)?;
        if self.velocity == [0.0, 0.0] {
            return Err(LabError::InvalidParam(
                "projectile.velocity must be non-zero".into(),
            ));
        }
        if self.life_ticks == 0 {
            return Err(LabError::InvalidParam(
                "projectile.life_ticks must be >= 1".into(),
            ));
        }
        positive("projectile.half", self.half)
    }
}

/// One typed Lab behaviour specification: the pure parameter contract
/// the shared runtime (`gameplay-runtime::lab`) executes. `entity`
/// is the spawned entity's name and `at` its spawn position (world
/// units, y-up like the rest of the model).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LabBehaviorSpec {
    /// The player actor: `game.PlayerController` movement/jump plus
    /// the Lab inventory every resource behaviour reads and writes.
    Player {
        /// Spawned entity name.
        entity: String,
        /// Spawn position `[x, y]`.
        at: [f32; 2],
        /// Horizontal speed (world units/s, > 0).
        speed: f32,
        /// Jump impulse parameter of `game.PlayerController`.
        jump_force: f32,
    },
    /// A platform oscillating along x between `origin ± range` at
    /// `speed`; anything standing on it is carried by its delta
    /// (the support sensor → position actuator behaviour).
    MovingPlatform {
        /// Spawned entity name.
        entity: String,
        /// Spawn position `[x, y]` (the oscillation origin).
        at: [f32; 2],
        /// Oscillation speed (world units/s, > 0).
        speed: f32,
        /// Half travel range from the origin (≥ 0; 0 = parked).
        range: f32,
        /// Platform half-width (support span, > 0).
        half_width: f32,
        /// Platform half-height (> 0); support top is `y + half_height`.
        half_height: f32,
    },
    /// An actor moving through authored waypoints (ping-pong).
    WaypointMover {
        /// Spawned entity name.
        entity: String,
        /// Spawn position `[x, y]`.
        at: [f32; 2],
        /// Travel speed (world units/s, > 0).
        speed: f32,
        /// Waypoints in visit order (≥ 1, all finite).
        waypoints: Vec<[f32; 2]>,
    },
    /// An actor seeking another entity by name until arrival.
    SeekMover {
        /// Spawned entity name.
        entity: String,
        /// Spawn position `[x, y]`.
        at: [f32; 2],
        /// Travel speed (world units/s, > 0).
        speed: f32,
        /// Name of the entity to seek.
        target: String,
    },
    /// A sensor volume a kinematic projectile can impact; on impact
    /// it optionally grants a resource to the player.
    ImpactTarget {
        /// Spawned entity name.
        entity: String,
        /// Spawn position `[x, y]`.
        at: [f32; 2],
        /// Half-extent on x (> 0).
        half_x: f32,
        /// Half-extent on y (> 0).
        half_y: f32,
        /// Resource granted on impact (`None` = impact only).
        grant_resource: Option<String>,
        /// Granted amount (≠ 0 when `grant_resource` is set).
        grant_amount: i32,
    },
    /// A collectible that adds `amount` of `resource` to the player
    /// inventory on overlap and despawns.
    ResourcePickup {
        /// Spawned entity name.
        entity: String,
        /// Spawn position `[x, y]`.
        at: [f32; 2],
        /// Resource kind credited.
        resource: String,
        /// Amount credited (≠ 0; negative drains, clamped at 0 by
        /// the firing rule's spend path — pickups may only add > 0).
        amount: i32,
    },
    /// A door sensor: when the player enters its zone it spends
    /// `cost` of `resource` and opens; without the balance it stays
    /// shut and reports a typed insufficient-resource diagnostic.
    Door {
        /// Spawned entity name.
        entity: String,
        /// Spawn position `[x, y]`.
        at: [f32; 2],
        /// Resource spent to open.
        resource: String,
        /// Cost in `resource` units (> 0).
        cost: i32,
        /// Zone half-extent on x (> 0).
        half_x: f32,
        /// Zone half-extent on y (> 0).
        half_y: f32,
    },
    /// A rule zone: on player entry, if the optional resource
    /// condition holds, apply the consequence (grant a resource
    /// and/or open a named door) exactly once; otherwise report a
    /// typed blocked diagnostic.
    Rule {
        /// Spawned entity name.
        entity: String,
        /// Spawn position `[x, y]`.
        at: [f32; 2],
        /// Zone half-extent on x (> 0).
        half_x: f32,
        /// Zone half-extent on y (> 0).
        half_y: f32,
        /// Required resource (`None` = unconditional).
        requires_resource: Option<String>,
        /// Minimum required balance (≥ 0).
        requires_min: i32,
        /// Resource granted when the rule fires.
        grant_resource: Option<String>,
        /// Granted amount (≠ 0 when `grant_resource` is set).
        grant_amount: i32,
        /// Door entity opened when the rule fires.
        opens_door: Option<String>,
    },
}

impl LabBehaviorSpec {
    /// The entity name this behaviour spawns.
    pub fn entity(&self) -> &str {
        match self {
            Self::Player { entity, .. }
            | Self::MovingPlatform { entity, .. }
            | Self::WaypointMover { entity, .. }
            | Self::SeekMover { entity, .. }
            | Self::ImpactTarget { entity, .. }
            | Self::ResourcePickup { entity, .. }
            | Self::Door { entity, .. }
            | Self::Rule { entity, .. } => entity,
        }
    }

    fn validate(&self) -> Result<(), LabError> {
        let e = self.entity();
        if e.trim().is_empty() {
            return Err(LabError::InvalidParam(
                "behaviour entity name must be non-empty".into(),
            ));
        }
        match self {
            Self::Player {
                at,
                speed,
                jump_force,
                ..
            } => {
                point(&format!("{e}.at"), *at)?;
                positive(&format!("{e}.speed"), *speed)?;
                finite(&format!("{e}.jump_force"), *jump_force)
            }
            Self::MovingPlatform {
                at,
                speed,
                range,
                half_width,
                half_height,
                ..
            } => {
                point(&format!("{e}.at"), *at)?;
                positive(&format!("{e}.speed"), *speed)?;
                if !range.is_finite() || *range < 0.0 {
                    return Err(LabError::InvalidParam(format!(
                        "{e}.range must be finite and >= 0, got {range}"
                    )));
                }
                positive(&format!("{e}.half_width"), *half_width)?;
                positive(&format!("{e}.half_height"), *half_height)
            }
            Self::WaypointMover {
                at,
                speed,
                waypoints,
                ..
            } => {
                point(&format!("{e}.at"), *at)?;
                positive(&format!("{e}.speed"), *speed)?;
                if waypoints.is_empty() {
                    return Err(LabError::InvalidParam(format!(
                        "{e}.waypoints must declare at least one waypoint"
                    )));
                }
                for (i, wp) in waypoints.iter().enumerate() {
                    point(&format!("{e}.waypoints[{i}]"), *wp)?;
                }
                Ok(())
            }
            Self::SeekMover {
                at, speed, target, ..
            } => {
                point(&format!("{e}.at"), *at)?;
                positive(&format!("{e}.speed"), *speed)?;
                if target.trim().is_empty() {
                    return Err(LabError::InvalidParam(format!(
                        "{e}.target must be non-empty"
                    )));
                }
                Ok(())
            }
            Self::ImpactTarget {
                at,
                half_x,
                half_y,
                grant_resource,
                grant_amount,
                ..
            } => {
                point(&format!("{e}.at"), *at)?;
                positive(&format!("{e}.half_x"), *half_x)?;
                positive(&format!("{e}.half_y"), *half_y)?;
                if grant_resource.is_some() && *grant_amount == 0 {
                    return Err(LabError::InvalidParam(format!(
                        "{e}.grant_amount must be ≠ 0 when a resource is granted"
                    )));
                }
                Ok(())
            }
            Self::ResourcePickup {
                at,
                resource,
                amount,
                ..
            } => {
                point(&format!("{e}.at"), *at)?;
                if resource.trim().is_empty() {
                    return Err(LabError::InvalidParam(format!(
                        "{e}.resource must be non-empty"
                    )));
                }
                if *amount <= 0 {
                    return Err(LabError::InvalidParam(format!(
                        "{e}.amount must be > 0, got {amount}"
                    )));
                }
                Ok(())
            }
            Self::Door {
                at,
                resource,
                cost,
                half_x,
                half_y,
                ..
            } => {
                point(&format!("{e}.at"), *at)?;
                if resource.trim().is_empty() {
                    return Err(LabError::InvalidParam(format!(
                        "{e}.resource must be non-empty"
                    )));
                }
                if *cost <= 0 {
                    return Err(LabError::InvalidParam(format!(
                        "{e}.cost must be > 0, got {cost}"
                    )));
                }
                positive(&format!("{e}.half_x"), *half_x)?;
                positive(&format!("{e}.half_y"), *half_y)
            }
            Self::Rule {
                at,
                half_x,
                half_y,
                requires_resource,
                requires_min,
                grant_resource,
                grant_amount,
                opens_door,
                ..
            } => {
                point(&format!("{e}.at"), *at)?;
                positive(&format!("{e}.half_x"), *half_x)?;
                positive(&format!("{e}.half_y"), *half_y)?;
                if *requires_min < 0 {
                    return Err(LabError::InvalidParam(format!(
                        "{e}.requires_min must be >= 0, got {requires_min}"
                    )));
                }
                if grant_resource.is_some() && *grant_amount == 0 {
                    return Err(LabError::InvalidParam(format!(
                        "{e}.grant_amount must be ≠ 0 when a resource is granted"
                    )));
                }
                if grant_resource.is_none() && opens_door.is_none() {
                    return Err(LabError::InvalidParam(format!(
                        "{e} rule must grant a resource and/or open a door"
                    )));
                }
                Ok(())
            }
        }
    }
}

/// One Lab scenario: a name, the behaviour parameter set and the
/// scenario's default projectile parameters. This is the unit a Lab
/// recipe publishes; adjusting any field and republishing produces
/// a new revision with a new fingerprint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LabScenario {
    /// Scenario name (non-empty).
    pub name: String,
    /// The composed behaviour parameter set, in declared order
    /// (order is part of the fingerprint).
    pub behaviors: Vec<LabBehaviorSpec>,
    /// Default projectile parameters for shots fired in this
    /// scenario (`None` = the scenario fires no projectiles).
    #[serde(default)]
    pub projectile: Option<ProjectileParams>,
}

impl LabScenario {
    /// A scenario with no behaviours yet (publishable only after at
    /// least one behaviour is added, per [`Self::validate`]).
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            behaviors: Vec::new(),
            projectile: None,
        }
    }

    /// Append a behaviour specification (fluent builder).
    pub fn with_behavior(mut self, behavior: LabBehaviorSpec) -> Self {
        self.behaviors.push(behavior);
        self
    }

    /// Set the default projectile parameters (fluent builder).
    pub fn with_projectile(mut self, projectile: ProjectileParams) -> Self {
        self.projectile = Some(projectile);
        self
    }

    /// Validate every typed parameter and the cross-behaviour
    /// invariants (unique entity names, ≥ 1 behaviour). Called by
    /// [`LabRecipeState::publish`] before anything is stored.
    pub fn validate(&self) -> Result<(), LabError> {
        if self.name.trim().is_empty() {
            return Err(LabError::EmptyName);
        }
        if self.behaviors.is_empty() {
            return Err(LabError::EmptyScenario);
        }
        let mut seen = std::collections::BTreeSet::new();
        for behavior in &self.behaviors {
            behavior.validate()?;
            if !seen.insert(behavior.entity().to_string()) {
                return Err(LabError::DuplicateEntity(behavior.entity().to_string()));
            }
        }
        if let Some(projectile) = &self.projectile {
            projectile.validate()?;
        }
        Ok(())
    }

    /// Content fingerprint of this scenario under the TASK-208 rule
    /// ([`LAB_RECIPE_ID`], [`LAB_ALGORITHM_VERSION`], canonical JSON
    /// params, no input assets): any parameter change flips it.
    pub fn fingerprint(&self) -> String {
        let params = serde_json::to_value(self).unwrap_or_else(|_| json!(null));
        compute_recipe_fingerprint(
            &RecipeId::new(LAB_RECIPE_ID),
            LAB_ALGORITHM_VERSION,
            &params,
            &[],
        )
    }
}

/// Outcome of one successful Lab scenario publication.
#[derive(Debug, Clone, PartialEq)]
pub struct LabPublishOutcome {
    /// Registry revision after this publish (starts at 1).
    pub revision: u64,
    /// Fingerprint of the published scenario.
    pub fingerprint: String,
    /// The published scenario, exactly as stored.
    pub scenario: LabScenario,
}

/// Versioned Lab scenario recipe state (the C02 publication pattern
/// specialised to scenarios): current + previous published scenario,
/// revision, current fingerprint and the last publish failure.
/// A failed publish mutates only `last_error`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LabRecipeState {
    current: Option<LabScenario>,
    previous: Option<LabScenario>,
    revision: u64,
    fingerprint: Option<String>,
    last_error: Option<String>,
}

impl LabRecipeState {
    /// An empty recipe state at revision 0 (nothing published).
    pub fn new() -> Self {
        Self::default()
    }

    /// The scenario currently published (the Lab loads this one).
    pub fn current(&self) -> Option<&LabScenario> {
        self.current.as_ref()
    }

    /// The scenario superseded by the latest successful publish.
    pub fn previous(&self) -> Option<&LabScenario> {
        self.previous.as_ref()
    }

    /// Published-state revision (successful publishes only).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Fingerprint of the current scenario, if any.
    pub fn fingerprint(&self) -> Option<&str> {
        self.fingerprint.as_deref()
    }

    /// Message of the most recent failed publish, if any. Cleared on
    /// the next successful publish; never replaces `current`.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Publish `scenario` as the new current revision. The scenario
    /// is validated in full first: on failure only `last_error` is
    /// recorded and current/previous/revision/fingerprint are left
    /// untouched (the previous good scenario survives). On success
    /// the old current becomes `previous` and the revision bumps.
    pub fn publish(&mut self, scenario: LabScenario) -> Result<LabPublishOutcome, LabError> {
        if let Err(error) = scenario.validate() {
            self.last_error = Some(error.to_string());
            return Err(error);
        }
        let fingerprint = scenario.fingerprint();
        self.previous = self.current.replace(scenario.clone());
        self.fingerprint = Some(fingerprint.clone());
        self.revision += 1;
        self.last_error = None;
        Ok(LabPublishOutcome {
            revision: self.revision,
            fingerprint,
            scenario,
        })
    }
}
