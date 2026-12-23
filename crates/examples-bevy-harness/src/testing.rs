//! Typed assertions over real headless state (TASK-175 testing SDK).
//!
//! An agent driving [`crate::HeadlessRunner`] ticks the simulation
//! with explicit [`crate::TickInput`]s and checks the resulting
//! [`crate::SceneSnapshot`] with the functions here — no window, no
//! GUI, no wall-clock. Every assertion returns `Result<(), String>`
//! (never panics, never silently passes): a false expectation is an
//! `Err` naming the entity and the actual vs expected values, which
//! the caller turns into a test failure. That contract is what makes
//! a *deliberate-failure* test possible: expecting a landing that
//! does not happen fails loudly instead of going green.
//!
//! Why Rust and not the TypeScript SDK (TASK-174): the TS SDK is an
//! authoring transport (create/save scenes through the editor CLI);
//! it has no tick execution. The Rust harness is the only surface
//! that already runs the real gameplay systems over a real scene
//! with a controlled clock (TASK-173), so the testing SDK lives here
//! on top of `SceneSnapshot` instead of duplicating a simulation.
//!
//! Landing/contact: `assert_grounded` checks the player is back at
//! ground level (`y ≈ ground_y`) and `assert_airborne` checks it is
//! strictly above. They are pure state checks, so they validate a
//! real gravity landing unchanged once one exists. Today the
//! harness jump is an impulse-only witness (see `jump.rs`: no
//! gravity), so after a jump the player stays airborne — the
//! integration test asserts that honestly and proves a false
//! "landed" expectation is detected.

use crate::SceneSnapshot;

/// The named entity must exist in the snapshot.
pub fn assert_entity_present(snap: &SceneSnapshot, name: &str) -> Result<(), String> {
    if snap.entities.contains_key(name) {
        Ok(())
    } else {
        Err(format!(
            "entity '{name}' expected present but missing; present: {:?}",
            snap.entities.keys().collect::<Vec<_>>()
        ))
    }
}

/// The named entity must not exist (e.g. a despawned `Pickup`).
pub fn assert_entity_absent(snap: &SceneSnapshot, name: &str) -> Result<(), String> {
    if snap.entities.contains_key(name) {
        Err(format!("entity '{name}' expected absent but present"))
    } else {
        Ok(())
    }
}

fn translation_xy(snap: &SceneSnapshot, name: &str) -> Result<[f32; 2], String> {
    snap.translation(name)
        .map(|t| [t[0], t[1]])
        .ok_or_else(|| format!("entity '{name}' not found in snapshot"))
}

/// The named entity's `(x, y)` must be within `tol` of `expected_xy`
/// on both axes.
pub fn assert_position_near(
    snap: &SceneSnapshot,
    name: &str,
    expected_xy: [f32; 2],
    tol: f32,
) -> Result<(), String> {
    let actual = translation_xy(snap, name)?;
    for axis in 0..2 {
        let diff = (actual[axis] - expected_xy[axis]).abs();
        if diff > tol {
            return Err(format!(
                "entity '{name}' axis {axis}: expected ≈ {}, got {} \
                 (diff {diff}, tolerance {tol})",
                expected_xy[axis], actual[axis]
            ));
        }
    }
    Ok(())
}

/// The named entity's displacement between two snapshots must be
/// within `tol` of `expected_delta_xy` on both axes.
pub fn assert_delta_near(
    before: &SceneSnapshot,
    after: &SceneSnapshot,
    name: &str,
    expected_delta_xy: [f32; 2],
    tol: f32,
) -> Result<(), String> {
    let b = translation_xy(before, name)?;
    let a = translation_xy(after, name)?;
    for axis in 0..2 {
        let delta = a[axis] - b[axis];
        let diff = (delta - expected_delta_xy[axis]).abs();
        if diff > tol {
            return Err(format!(
                "entity '{name}' axis {axis}: expected delta ≈ {}, got {delta} \
                 (diff {diff}, tolerance {tol})",
                expected_delta_xy[axis]
            ));
        }
    }
    Ok(())
}

/// Implied velocity `(after - before) / dt_secs` of the named
/// entity, in world units per second. With the movement model
/// `speed * dt` this recovers the schema-declared `speed`; on the
/// jump tick it recovers `jump_force`. `dt_secs` must be positive.
pub fn implied_velocity(
    before: &SceneSnapshot,
    after: &SceneSnapshot,
    name: &str,
    dt_secs: f32,
) -> Result<[f32; 2], String> {
    if dt_secs <= 0.0 {
        return Err(format!("dt_secs must be positive, got {dt_secs}"));
    }
    let b = translation_xy(before, name)?;
    let a = translation_xy(after, name)?;
    Ok([(a[0] - b[0]) / dt_secs, (a[1] - b[1]) / dt_secs])
}

/// The named entity is in ground contact: its `y` is within `tol`
/// of `ground_y`. This is the landing assertion — after a real
/// fall-and-land sequence it passes; while airborne it errors.
pub fn assert_grounded(
    snap: &SceneSnapshot,
    name: &str,
    ground_y: f32,
    tol: f32,
) -> Result<(), String> {
    let actual = translation_xy(snap, name)?;
    let diff = (actual[1] - ground_y).abs();
    if diff > tol {
        return Err(format!(
            "entity '{name}' expected grounded at y ≈ {ground_y}, got y = {} \
             (diff {diff}, tolerance {tol}); not landed",
            actual[1]
        ));
    }
    Ok(())
}

/// The named entity is airborne: its `y` is more than `min_height`
/// above `ground_y` (e.g. right after a jump impulse).
pub fn assert_airborne(
    snap: &SceneSnapshot,
    name: &str,
    ground_y: f32,
    min_height: f32,
) -> Result<(), String> {
    let actual = translation_xy(snap, name)?;
    let height = actual[1] - ground_y;
    if height <= min_height {
        return Err(format!(
            "entity '{name}' expected airborne above y = {ground_y} by > {min_height}, \
             got y = {} (height {height})",
            actual[1]
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::headless::{ANALYTIC_TOLERANCE, EntitySnapshot};
    use std::collections::BTreeMap;

    fn snap(name: &str, x: f32, y: f32) -> SceneSnapshot {
        SceneSnapshot {
            entities: BTreeMap::from([(
                name.to_string(),
                EntitySnapshot {
                    translation: [x, y, 0.0],
                    enemy_direction: None,
                },
            )]),
        }
    }

    #[test]
    fn presence_and_absence_are_exact() {
        let s = snap("Player", 0.0, 0.0);
        assert!(assert_entity_present(&s, "Player").is_ok());
        assert!(assert_entity_present(&s, "Pickup").is_err());
        assert!(assert_entity_absent(&s, "Player").is_err());
        assert!(assert_entity_absent(&s, "Pickup").is_ok());
    }

    #[test]
    fn position_and_delta_detect_false_expectations() {
        let before = snap("Player", 0.0, 0.0);
        let after = snap("Player", 60.0, 40.0);
        assert!(assert_position_near(&after, "Player", [60.0, 40.0], ANALYTIC_TOLERANCE).is_ok());
        let err =
            assert_position_near(&after, "Player", [999.0, 40.0], ANALYTIC_TOLERANCE).unwrap_err();
        assert!(err.contains("Player"), "error names the entity: {err}");
        assert!(
            assert_delta_near(&before, &after, "Player", [60.0, 40.0], ANALYTIC_TOLERANCE).is_ok()
        );
        assert!(
            assert_delta_near(&before, &after, "Player", [0.0, 0.0], ANALYTIC_TOLERANCE).is_err()
        );
    }

    #[test]
    fn implied_velocity_recovers_speed_and_rejects_bad_dt() {
        let before = snap("Player", 0.0, 0.0);
        let after = snap("Player", 60.0, 40.0);
        let v = implied_velocity(&before, &after, "Player", 0.3).unwrap();
        assert!(
            (v[0] - 200.0).abs() < 0.5 && (v[1] - 133.34).abs() < 0.5,
            "velocity {v:?}"
        );
        assert!(implied_velocity(&before, &after, "Player", 0.0).is_err());
        assert!(implied_velocity(&before, &after, "Ghost", 0.1).is_err());
    }

    #[test]
    fn grounded_and_airborne_are_opposites() {
        let resting = snap("Player", 10.0, 0.0);
        let jumped = snap("Player", 60.0, 40.0);
        assert!(assert_grounded(&resting, "Player", 0.0, ANALYTIC_TOLERANCE).is_ok());
        // The deliberate-failure core: claiming a landing while
        // airborne must error, never pass.
        assert!(assert_grounded(&jumped, "Player", 0.0, ANALYTIC_TOLERANCE).is_err());
        assert!(assert_airborne(&jumped, "Player", 0.0, 1.0).is_ok());
        assert!(assert_airborne(&resting, "Player", 0.0, 1.0).is_err());
    }
}
