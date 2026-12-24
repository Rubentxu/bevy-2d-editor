//! Gameplay Lab scenario construction bridge (TASK-229, C23).
//!
//! [`spawn_lab_scenario`] turns a validated
//! [`editor_model::gameplay_lab::LabScenario`] (the C02-style recipe
//! unit) into live entities carrying the shared
//! `gameplay-runtime` Lab components. This is the one construction
//! path every profile uses: headless tests and the editor preview
//! both spawn through it, then run the same registered systems —
//! profile differences stay schedule policy (Play gating) only,
//! per TASK-190.
//!
//! The interactive GUI Lab panel is NOT_RUN (see
//! `gameplay-runtime::lab` module docs): the preview profile
//! already executes these systems in Play mode, which the parity
//! test (`gameplay_lab_parity`) proves against headless; the
//! React panel + WASM ops wire onto this bridge as follow-up.

use bevy::prelude::*;
use editor_model::gameplay_lab::{LabBehaviorSpec, LabScenario};
use gameplay_runtime::{
    Door, ImpactTarget, Inventory, LabRule, MovingPlatform, PlayerController, ResourcePickup,
    SeekMover, WaypointMover,
};

/// What [`spawn_lab_scenario`] placed in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct LabSpawnReport {
    /// Spawned entity names, in scenario declaration order.
    pub spawned: Vec<String>,
}

fn transform_at(at: [f32; 2]) -> Transform {
    Transform::from_translation(Vec3::new(at[0], at[1], 0.0))
}

/// Spawn every behaviour of a validated scenario into `world`.
/// Validation runs first: an invalid scenario spawns nothing and
/// returns the typed [`editor_model::gameplay_lab::LabError`].
/// Callers that need match scoring call
/// `gameplay_runtime::reset_match_state` afterwards (markers here
/// are already attached, as the match contract requires).
pub fn spawn_lab_scenario(
    world: &mut World,
    scenario: &LabScenario,
) -> Result<LabSpawnReport, editor_model::gameplay_lab::LabError> {
    scenario.validate()?;
    let mut spawned = Vec::with_capacity(scenario.behaviors.len());
    for behavior in &scenario.behaviors {
        let name = behavior.entity().to_string();
        match behavior {
            LabBehaviorSpec::Player {
                entity,
                at,
                speed,
                jump_force,
            } => {
                world.spawn((
                    Name::new(entity.clone()),
                    transform_at(*at),
                    PlayerController {
                        speed: *speed,
                        jump_force: *jump_force,
                    },
                    Inventory::default(),
                ));
            }
            LabBehaviorSpec::MovingPlatform {
                entity,
                at,
                speed,
                range,
                half_width,
                half_height,
            } => {
                world.spawn((
                    Name::new(entity.clone()),
                    transform_at(*at),
                    MovingPlatform::new(*speed, *range, *half_width, *half_height),
                ));
            }
            LabBehaviorSpec::WaypointMover {
                entity,
                at,
                speed,
                waypoints,
            } => {
                world.spawn((
                    Name::new(entity.clone()),
                    transform_at(*at),
                    WaypointMover::new(*speed, waypoints.clone()),
                ));
            }
            LabBehaviorSpec::SeekMover {
                entity,
                at,
                speed,
                target,
            } => {
                world.spawn((
                    Name::new(entity.clone()),
                    transform_at(*at),
                    SeekMover::new(*speed, target.clone()),
                ));
            }
            LabBehaviorSpec::ImpactTarget {
                entity,
                at,
                half_x,
                half_y,
                grant_resource,
                grant_amount,
            } => {
                world.spawn((
                    Name::new(entity.clone()),
                    transform_at(*at),
                    ImpactTarget {
                        half_x: *half_x,
                        half_y: *half_y,
                        grant_resource: grant_resource.clone(),
                        grant_amount: *grant_amount,
                    },
                ));
            }
            LabBehaviorSpec::ResourcePickup {
                entity,
                at,
                resource,
                amount,
            } => {
                world.spawn((
                    Name::new(entity.clone()),
                    transform_at(*at),
                    ResourcePickup {
                        resource: resource.clone(),
                        amount: *amount,
                    },
                ));
            }
            LabBehaviorSpec::Door {
                entity,
                at,
                resource,
                cost,
                half_x,
                half_y,
            } => {
                world.spawn((
                    Name::new(entity.clone()),
                    transform_at(*at),
                    Door::new(resource.clone(), *cost, *half_x, *half_y),
                ));
            }
            LabBehaviorSpec::Rule {
                entity,
                at,
                half_x,
                half_y,
                requires_resource,
                requires_min,
                grant_resource,
                grant_amount,
                opens_door,
            } => {
                world.spawn((
                    Name::new(entity.clone()),
                    transform_at(*at),
                    LabRule::new(
                        *half_x,
                        *half_y,
                        requires_resource.clone().map(|r| (r, *requires_min)),
                        grant_resource.clone().map(|r| (r, *grant_amount)),
                        opens_door.clone(),
                    ),
                ));
            }
        }
        spawned.push(name);
    }
    Ok(LabSpawnReport { spawned })
}
