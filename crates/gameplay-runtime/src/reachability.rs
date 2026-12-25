//! Reachability planning and closed-loop execution over a grid
//! world (TASK-231, composable-studio C25).
//!
//! Two halves, one contract: a **planner** searches a
//! [`GridWorld`] with declared movement primitives, and a
//! **controller** executes the planned cell route in the real
//! runtime feeding only [`TickInput`]s — no teleports, no pose
//! writes. The executed trajectory is checked against the
//! anti-teleport invariant ([`assert_no_teleport`]): no tick
//! moves the actor further than the registered systems can
//! move it (`speed * dt` horizontally, one jump impulse
//! vertically).
//!
//! ## Grid and movement model (declared)
//!
//! Cells are addressed `(x, y)` with `y` **up** (row 0 is the
//! bottom row). [`GridWorld::from_rows`] takes ASCII rows
//! top-first for hand-authored maps. Out-of-bounds cells are
//! solid (walls and floor), so a cell is *grounded* when it is
//! in bounds, non-solid, and the cell below is solid — the
//! bottom row rests on the world floor. Adapting a C19 world
//! (`editor_model::world_studio::GeneratedWorld`): cell
//! `(x, y)` is solid iff
//! `is_solid_biome(world.value_at(x, height - 1 - y))` (the
//! IntGrid row 0 is the top row); [`GridWorld::from_solid_fn`]
//! takes exactly that closure.
//!
//! Primitives from a grounded cell (BFS, neighbour order fixed
//! — route choice is deterministic):
//!
//! - **Walk** `(±1, 0)` to a grounded cell.
//! - **Jump** `(±dx, +dy)` with `1 ≤ dx ≤ max_dx` (default 3)
//!   and `1 ≤ dy ≤ max_dy_up` (default 2) to a grounded cell,
//!   requiring air in every arc cell `(x + sign*i, y + level)`
//!   for `0 ≤ i ≤ dx`, `1 ≤ level ≤ dy` (take-off column,
//!   flight level(s) and landing headroom). Ground-level cells
//!   under the arc may be solid or air — jumping over a wall
//!   or a gap is the point.
//!
//! There is **no descent primitive**: the shared runtime has no
//! gravity (C23 deferred body dynamics; jump is a +impulse
//! witness, `jump_system`), so no input sequence can lower the
//! player. Routes therefore never go down, and a goal below a
//! ledge is reported unreachable *by this movement model* —
//! that is a true statement about the registered systems, not
//! a planner limitation to hide. Lab platforms can carry an
//! actor sideways (dy = 0 in the current rule); carrying into
//! the invariant bound is NOT_RUN (the controller asserts the
//! plain-systems bound, so execute routes in static worlds).
//!
//! ## Execution honesty
//!
//! The runtime has no grid collision: the controller's inputs
//! move the actor through the witness systems exactly as a
//! player would, and the planner's grid rules are the declared
//! level logic. What execution proves is (a) the route is
//! *input-realizable* — a closed-loop controller that only
//! reads the snapshot and emits `TickInput`s reaches the goal
//! cell centre, and (b) no tick exceeds the systems' own
//! displacement bound. Cell size [`CELL_PX`] = 40 matches one
//! jump impulse (`jump_force 400 * JUMP_FRAME_DT 0.1`) at the
//! sample's defaults, and two walk ticks at speed 200.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Duration;

// TASK-392: grid planning (`plan_route`, `assert_no_teleport`) is
// pure; driving a route over a Bevy `App` (`execute_route`) is
// `bevy2d` execution.
#[cfg(feature = "bevy2d")]
use bevy::prelude::*;

use crate::jump::JUMP_FRAME_DT;
#[cfg(feature = "bevy2d")]
use crate::runtime::{TickInput, apply_tick_input, set_manual_clock, snapshot_scene};

/// World units per grid cell (see module docs).
pub const CELL_PX: f32 = 40.0;

/// A rectangular solid/air grid. `y` up, row-major storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridWorld {
    width: u32,
    height: u32,
    solid: Vec<bool>,
}

impl GridWorld {
    /// An all-air world (out-of-bounds still reads solid).
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            solid: vec![false; (width * height) as usize],
        }
    }

    /// Build from a solidity closure over `(x, y)` (y up) —
    /// the C19 adapter seam (see module docs).
    pub fn from_solid_fn(
        width: u32,
        height: u32,
        mut is_solid: impl FnMut(u32, u32) -> bool,
    ) -> Self {
        let mut solid = Vec::with_capacity((width * height) as usize);
        for y in 0..height {
            for x in 0..width {
                solid.push(is_solid(x, y));
            }
        }
        Self {
            width,
            height,
            solid,
        }
    }

    /// Build from ASCII rows written top-first (`'#'` solid,
    /// `'.'`/`' '` air). Row 0 of the slice is the top row.
    /// Panics on ragged rows or unknown characters (test/map
    /// authoring surface, like a literal).
    pub fn from_rows(rows: &[&str]) -> Self {
        assert!(!rows.is_empty(), "grid needs at least one row");
        let width = rows[0].chars().count() as u32;
        let height = rows.len() as u32;
        let mut grid = Self::new(width, height);
        for (r, row) in rows.iter().enumerate() {
            assert_eq!(
                row.chars().count() as u32,
                width,
                "ragged grid row {r}: {row:?}"
            );
            // First row is the top: y = height - 1 - r.
            let y = (height - 1 - r as u32) as i32;
            for (c, ch) in row.chars().enumerate() {
                let solid = match ch {
                    '#' => true,
                    '.' | ' ' => false,
                    other => panic!("unknown grid char {other:?} in row {r}"),
                };
                grid.set_solid(c as i32, y, solid);
            }
        }
        grid
    }

    /// World width in cells.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// World height in cells.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Set one in-bounds cell (out-of-bounds writes panic —
    /// they are the implicit walls, not authorable cells).
    pub fn set_solid(&mut self, x: i32, y: i32, solid: bool) {
        assert!(self.in_bounds(x, y), "set_solid out of bounds: ({x}, {y})");
        self.solid[(y as u32 * self.width + x as u32) as usize] = solid;
    }

    /// Whether `(x, y)` is inside the grid.
    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.width as i32 && y < self.height as i32
    }

    /// Solidity of one cell; out-of-bounds reads solid
    /// (boundary walls/floor, see module docs).
    pub fn is_solid(&self, x: i32, y: i32) -> bool {
        if !self.in_bounds(x, y) {
            return true;
        }
        self.solid[(y as u32 * self.width + x as u32) as usize]
    }

    /// World-space centre of cell `(x, y)` with [`CELL_PX`]
    /// cells and the grid corner at world origin.
    pub fn cell_center(&self, cell: (i32, i32)) -> [f32; 2] {
        [
            (cell.0 as f32 + 0.5) * CELL_PX,
            (cell.1 as f32 + 0.5) * CELL_PX,
        ]
    }

    /// A cell is grounded when the actor can stand in it:
    /// in bounds, non-solid, support below (the world floor
    /// counts, via the out-of-bounds-solid rule).
    pub fn is_grounded(&self, cell: (i32, i32)) -> bool {
        self.in_bounds(cell.0, cell.1)
            && !self.is_solid(cell.0, cell.1)
            && self.is_solid(cell.0, cell.1 - 1)
    }
}

/// Planner parameters: the declared jump envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReachabilityParams {
    /// Max horizontal cells per jump primitive (≥ 1).
    pub max_dx: i32,
    /// Max cells gained upward per jump primitive (1 or 2 —
    /// each cell is one jump impulse at sample defaults).
    pub max_dy_up: i32,
}

impl Default for ReachabilityParams {
    fn default() -> Self {
        Self {
            max_dx: 3,
            max_dy_up: 2,
        }
    }
}

/// Typed reachability failures (planning and execution).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ReachabilityError {
    /// Start or goal is not a grounded cell (solid, airborne
    /// without support, or out of bounds).
    #[error("invalid reachability endpoint: {0}")]
    InvalidEndpoint(String),
    /// BFS exhausted the reachable set without reaching the
    /// goal; `visited` is the exhausted reachable frontier
    /// (evidence: the goal is outside it, sealed by solid).
    #[error("goal {goal:?} unreachable from {start:?}: reachable frontier has {} grounded cell(s)", visited.len())]
    Unreachable {
        /// Start cell the search began from.
        start: (i32, i32),
        /// Goal cell that was never reached.
        goal: (i32, i32),
        /// Every grounded cell the search visited, sorted.
        visited: Vec<(i32, i32)>,
    },
    /// The closed-loop controller did not arrive within its
    /// tick budget, or broke the anti-teleport bound mid-run.
    #[error("route execution failed: {0}")]
    ExecutionFailed(String),
}

/// Declared jump primitives from one grounded cell, in the
/// planner's fixed deterministic order (dx ascending, then dy
/// ascending, left before right per (dx, dy) pair — walk is
/// the (dx=1, dy=0) case).
fn jump_neighbours(
    grid: &GridWorld,
    from: (i32, i32),
    params: &ReachabilityParams,
) -> Vec<(i32, i32)> {
    let (x, y) = from;
    let mut out = Vec::new();
    for dx in 1..=params.max_dx.max(1) {
        for dy in 0..=params.max_dy_up.clamp(0, 2) {
            if dy == 0 && dx != 1 {
                continue; // walking is one cell; longer hops need air time
            }
            for sign in [-1i32, 1] {
                let target = (x + sign * dx, y + dy);
                if !grid.is_grounded(target) {
                    continue;
                }
                if dy >= 1 {
                    // Arc clearance: take-off column, every
                    // flight level, landing headroom.
                    let mut clear = true;
                    for i in 0..=dx {
                        for level in 1..=dy {
                            if grid.is_solid(x + sign * i, y + level) {
                                clear = false;
                            }
                        }
                    }
                    if !clear {
                        continue;
                    }
                }
                out.push(target);
            }
        }
    }
    out
}

/// Plan a route (BFS over grounded cells, primitives as
/// declared) from `start` to `goal`, both inclusive in the
/// returned cell list. Deterministic: same grid + params ⇒
/// same route. Unreachability returns the exhausted visited
/// frontier as evidence.
pub fn plan_route(
    grid: &GridWorld,
    start: (i32, i32),
    goal: (i32, i32),
    params: &ReachabilityParams,
) -> Result<Vec<(i32, i32)>, ReachabilityError> {
    if !grid.is_grounded(start) {
        return Err(ReachabilityError::InvalidEndpoint(format!(
            "start {start:?} is not a grounded cell"
        )));
    }
    if !grid.is_grounded(goal) {
        return Err(ReachabilityError::InvalidEndpoint(format!(
            "goal {goal:?} is not a grounded cell"
        )));
    }
    let mut parent: BTreeMap<(i32, i32), Option<(i32, i32)>> = BTreeMap::new();
    let mut queue: VecDeque<(i32, i32)> = VecDeque::new();
    parent.insert(start, None);
    queue.push_back(start);
    while let Some(cell) = queue.pop_front() {
        if cell == goal {
            break;
        }
        for next in jump_neighbours(grid, cell, params) {
            if !parent.contains_key(&next) {
                parent.insert(next, Some(cell));
                queue.push_back(next);
            }
        }
    }
    if !parent.contains_key(&goal) {
        let visited: Vec<(i32, i32)> = parent
            .keys()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        return Err(ReachabilityError::Unreachable {
            start,
            goal,
            visited,
        });
    }
    let mut route = Vec::new();
    let mut cursor = Some(goal);
    while let Some(cell) = cursor {
        route.push(cell);
        cursor = parent[&cell];
    }
    route.reverse();
    Ok(route)
}

/// Anti-teleport invariant over a recorded per-tick
/// trajectory (spawn position first): every step moves at
/// most `speed * dt` horizontally and at most one jump
/// impulse (`jump_force * JUMP_FRAME_DT`, the fixed impulse
/// duration of `jump_system`) vertically. A controller that
/// wrote poses would break this on the first step.
pub fn assert_no_teleport(
    trajectory: &[[f32; 2]],
    player_speed: f32,
    jump_force: f32,
    tick_dt_secs: f32,
    tolerance: f32,
) -> Result<(), String> {
    let max_dx = player_speed * tick_dt_secs + tolerance;
    let max_dy = jump_force * JUMP_FRAME_DT + tolerance;
    for (i, pair) in trajectory.windows(2).enumerate() {
        let dx = (pair[1][0] - pair[0][0]).abs();
        let dy = (pair[1][1] - pair[0][1]).abs();
        if dx > max_dx {
            return Err(format!(
                "teleport at step {i}: |dx| {dx} exceeds speed*dt bound {max_dx} \
                 ({} -> {})",
                pair[0][0], pair[1][0]
            ));
        }
        if dy > max_dy {
            return Err(format!(
                "teleport at step {i}: |dy| {dy} exceeds one-jump-impulse bound {max_dy} \
                 ({} -> {})",
                pair[0][1], pair[1][1]
            ));
        }
    }
    Ok(())
}

/// Closed-loop controller configuration. `player_speed` /
/// `jump_force` must match the spawned `PlayerController`
/// (the anti-teleport bound is asserted against them).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControllerConfig {
    /// Player horizontal speed (world units/s).
    pub player_speed: f32,
    /// Player jump force (the impulse is `jump_force * 0.1`).
    pub jump_force: f32,
    /// Tick duration installed on the controlled clock.
    pub tick_dt: Duration,
    /// Arrival tolerance around a cell centre (world units).
    pub tolerance_px: f32,
    /// Hard tick budget for the whole route.
    pub max_ticks: u32,
}

impl ControllerConfig {
    /// Defaults for the sample controller (speed 200, jump
    /// 400) at the workspace tick (0.1 s).
    pub fn new(tick_dt: Duration) -> Self {
        Self {
            player_speed: 200.0,
            jump_force: 400.0,
            tick_dt,
            tolerance_px: 1.0,
            max_ticks: 10_000,
        }
    }
}

/// What a route execution produced.
#[derive(Debug, Clone, PartialEq)]
pub struct ExecutionReport {
    /// Player `[x, y]` after spawn and after every tick.
    pub trajectory: Vec<[f32; 2]>,
    /// Ticks the controller ran.
    pub ticks: u64,
    /// Cell the actor finished in (goal on success).
    pub reached_cell: (i32, i32),
}

/// Execute a planned `route` in `app` with a closed-loop
/// controller that only reads the player snapshot and emits
/// [`TickInput`]s (press toward the current waypoint centre;
/// jump on a rising edge when below it — the controller
/// releases Space between jumps so each jump is one impulse).
/// The player entity (named `player_name`, carrying the
/// controller matching `cfg`) must already be spawned at the
/// route's first cell centre. Every tick's displacement is
/// checked against [`assert_no_teleport`]'s bound as it
/// happens; a violation fails typed, never silently.
#[cfg(feature = "bevy2d")]
pub fn execute_route(
    app: &mut App,
    route: &[(i32, i32)],
    grid: &GridWorld,
    player_name: &str,
    cfg: &ControllerConfig,
) -> Result<ExecutionReport, ReachabilityError> {
    if route.is_empty() {
        return Err(ReachabilityError::ExecutionFailed(
            "empty route".to_string(),
        ));
    }
    let position_of = |app: &App| -> Result<[f32; 2], ReachabilityError> {
        snapshot_scene(app.world())
            .translation(player_name)
            .map(|t| [t[0], t[1]])
            .ok_or_else(|| {
                ReachabilityError::ExecutionFailed(format!(
                    "player '{player_name}' not found in snapshot"
                ))
            })
    };
    // Cell containing a world position (grid corner at origin).
    let cell_of = |pos: [f32; 2]| -> (i32, i32) {
        (
            (pos[0] / CELL_PX).floor() as i32,
            (pos[1] / CELL_PX).floor() as i32,
        )
    };

    let mut trajectory = vec![position_of(app)?];
    let mut waypoint = 0usize;
    let mut prev_jump = false;
    let mut ticks: u64 = 0;
    loop {
        let pos = *trajectory.last().expect("seeded trajectory");
        // Advance past waypoints already within tolerance.
        while waypoint < route.len() {
            let centre = grid.cell_center(route[waypoint]);
            if (pos[0] - centre[0]).abs() <= cfg.tolerance_px
                && (pos[1] - centre[1]).abs() <= cfg.tolerance_px
            {
                waypoint += 1;
            } else {
                break;
            }
        }
        if waypoint >= route.len() {
            return Ok(ExecutionReport {
                ticks,
                reached_cell: cell_of(pos),
                trajectory,
            });
        }
        if ticks >= u64::from(cfg.max_ticks) {
            return Err(ReachabilityError::ExecutionFailed(format!(
                "controller exceeded max_ticks {} at waypoint {}/{} {:?} (pos {pos:?})",
                cfg.max_ticks,
                waypoint,
                route.len(),
                route[waypoint]
            )));
        }
        let centre = grid.cell_center(route[waypoint]);
        let dx = centre[0] - pos[0];
        let dy = centre[1] - pos[1];
        let input = TickInput {
            left: dx < -cfg.tolerance_px,
            right: dx > cfg.tolerance_px,
            // Rising edge only: hold releases next tick so the
            // jump system sees a fresh edge per impulse.
            jump: dy > cfg.tolerance_px && !prev_jump,
        };
        prev_jump = input.jump;
        apply_tick_input(app.world_mut(), &input);
        set_manual_clock(app.world_mut(), cfg.tick_dt);
        app.update();
        ticks += 1;
        let next = position_of(app)?;
        trajectory.push(next);
        // Single-step check with the real step index (the
        // full-trajectory assert stays the caller's post-hoc
        // invariant over the returned report).
        let prev = trajectory[trajectory.len() - 2];
        let step_err = |bound: f32, delta: f32, what: &str| -> Option<String> {
            (delta > bound).then(|| {
                format!(
                    "teleport at step {}: {what} delta {delta} exceeds bound {bound} ({prev:?} -> {next:?})",
                    ticks - 1
                )
            })
        };
        let tol = cfg.tolerance_px;
        if let Some(e) = step_err(
            cfg.player_speed * cfg.tick_dt.as_secs_f32() + tol,
            (next[0] - prev[0]).abs(),
            "|dx|",
        )
        .or_else(|| {
            step_err(
                cfg.jump_force * JUMP_FRAME_DT + tol,
                (next[1] - prev[1]).abs(),
                "|dy|",
            )
        }) {
            return Err(ReachabilityError::ExecutionFailed(format!(
                "anti-teleport bound broken during execution: {e}"
            )));
        }
    }
}
