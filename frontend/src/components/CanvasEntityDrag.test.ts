/**
 * TASK-783 headless matrix proof for canvas picking/dragging under
 * transformed parents (AC2).
 *
 * Compiled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs --profile all` /
 * pinned into `quick`), same harness as the other frontend proofs.
 * Exercises the exact pure helpers the Edit canvas pointer handlers
 * use (`worldPositionOf`, `pickEntityAt`, `parentAffineOf`,
 * `applyAffine`/`applyInverseAffine` from ./CanvasEntityDrag):
 *
 * - root entities and translation-only parents keep the former
 *   summed-translation behaviour (regression guard for TASK-157);
 * - rotated/scaled parents compose the full T·R·S chain, so the
 *   pick centre is the rendered (Bevy GlobalTransform) centre, not
 *   the translation sum;
 * - a world-space drag inverted through the parent affine yields
 *   the stored own translation `entity.get` / `component.set_field`
 *   parity requires: one world gesture, one local value pair;
 * - a degenerate (zero-determinant) parent affine inverts to `null`
 *   (the drag keeps the pre-drag value instead of writing NaN);
 * - parent cycles and missing parents terminate.
 *
 * Expected values below are hand-computed from the T·R·S definition
 * (rotation in radians), independent of the implementation.
 */

import {
  applyAffine,
  applyInverseAffine,
  parentAffineOf,
  pickEntityAt,
  screenToWorld,
  worldPositionOf,
  worldToScreen,
  type CanvasDragEntity,
} from "./CanvasEntityDrag";

// ── tiny assertion helpers (same pattern as fieldValidation.test.ts) ───
let assertions = 0;
function check(label: string, condition: boolean): void {
  assertions += 1;
  if (!condition) {
    throw new Error(`assertion failed: ${label}`);
  }
}
function close(
  label: string,
  actual: number,
  expected: number,
): void {
  assertions += 1;
  if (!(Math.abs(actual - expected) < 1e-9)) {
    throw new Error(
      `assertion failed: ${label}: expected ${expected}, got ${actual}`,
    );
  }
}
function point(
  label: string,
  actual: { x: number; y: number } | null,
  expectedX: number,
  expectedY: number,
): void {
  check(`${label}: non-null`, actual !== null);
  close(`${label}: x`, actual!.x, expectedX);
  close(`${label}: y`, actual!.y, expectedY);
}

// ── fixtures ────────────────────────────────────────────────────────────
interface TransformSpec {
  x: number;
  y: number;
  rotation?: number;
  scaleX?: number;
  scaleY?: number;
  sprite?: boolean;
}

function entity(
  id: string,
  spec: TransformSpec,
  parent?: string,
): CanvasDragEntity {
  const components: CanvasDragEntity["components"] = [
    {
      type_id: "editor.Transform2D",
      values: {
        translation: { x: spec.x, y: spec.y },
        rotation: spec.rotation ?? 0,
        scale: { x: spec.scaleX ?? 1, y: spec.scaleY ?? 1 },
      },
    },
  ];
  if (spec.sprite) {
    components.push({ type_id: "editor.Sprite2D", values: {} });
  }
  return { id, parent, components };
}

function byId(
  entities: readonly CanvasDragEntity[],
): Map<string, CanvasDragEntity> {
  return new Map(entities.map((e) => [e.id, e]));
}

// ── root + translation-only regression (TASK-157 behaviour kept) ───────
{
  const lone = entity("lone", { x: 1, y: 2 });
  point("root entity world == own", worldPositionOf(lone, byId([lone])), 1, 2);

  const parent = entity("parent", { x: 10, y: 20 });
  const child = entity("child", { x: 1, y: 2 }, "parent");
  const map = byId([parent, child]);
  point(
    "translation-only parent sums",
    worldPositionOf(child, map),
    11,
    22,
  );
  const pa = parentAffineOf(child, map);
  point(
    "translation-only parent affine maps own to world",
    applyAffine(pa, { x: 1, y: 2 }),
    11,
    22,
  );
}

// ── composed centres under rotated / scaled parents ────────────────────
{
  // R(π/2)·(1,0) = (0,1); parent at (10,20) → (10,21).
  const parent = entity("parent", { x: 10, y: 20, rotation: Math.PI / 2 });
  const child = entity("child", { x: 1, y: 0 }, "parent");
  point(
    "rotated parent (π/2) composes",
    worldPositionOf(child, byId([parent, child])),
    10,
    21,
  );
}
{
  // S(2,3)·(1,1) = (2,3); parent at (10,20) → (12,23).
  const parent = entity("parent", { x: 10, y: 20, scaleX: 2, scaleY: 3 });
  const child = entity("child", { x: 1, y: 1 }, "parent");
  point(
    "scaled parent (2,3) composes",
    worldPositionOf(child, byId([parent, child])),
    12,
    23,
  );
}
{
  // R(π)·S(3)·(20,0) = (-60,0); parent at (100,50) → (40,50).
  // The translation-only sum would wrongly report (120,50).
  const parent = entity("parent", {
    x: 100,
    y: 50,
    rotation: Math.PI,
    scaleX: 3,
    scaleY: 3,
    sprite: true,
  });
  const child = entity(
    "child",
    { x: 20, y: 0, sprite: true },
    "parent",
  );
  const map = byId([parent, child]);
  point(
    "rotated+scaled parent (π, ×3) composes, not sums",
    worldPositionOf(child, map),
    40,
    50,
  );

  // Picking: the true centre hits the child; the old summed centre
  // (120,50) misses the child (Δx=80 > sprite half-extent 50) and
  // lands on the parent instead.
  const atTrue = pickEntityAt({ x: 40, y: 50 }, [parent, child], 1);
  check("pick at composed centre hits child", atTrue?.entity.id === "child");
  const atSummed = pickEntityAt({ x: 120, y: 50 }, [parent, child], 1);
  check(
    "pick at summed centre misses child (hits parent)",
    atSummed?.entity.id === "parent",
  );
}
{
  // Three levels: GP rot π/2 at origin; P own (10,0) → world (0,10),
  // world rotation π/2; C own (0,5) → (0,10) + R(π/2)·(0,5) = (-5,10).
  const gp = entity("gp", { x: 0, y: 0, rotation: Math.PI / 2 });
  const p = entity("p", { x: 10, y: 0 }, "gp");
  const c = entity("c", { x: 0, y: 5 }, "p");
  point(
    "three-level composed chain",
    worldPositionOf(c, byId([gp, p, c])),
    -5,
    10,
  );
}
{
  // Absent rotation/scale keys read as schema defaults (0 / 1).
  const parent: CanvasDragEntity = {
    id: "parent",
    components: [
      {
        type_id: "editor.Transform2D",
        values: { translation: { x: 5, y: 5 } },
      },
    ],
  };
  const child = entity("child", { x: 1, y: 1 }, "parent");
  point(
    "absent rotation/scale default to 0/1",
    worldPositionOf(child, byId([parent, child])),
    6,
    6,
  );
}

// ── drag inversion: world gesture → stored own translation ─────────────
{
  // AC2 parity scenario: parent rot π scale ×3 at (100,50). Dragging
  // the child so its world origin reaches (130,50) must store own
  // (-10,0): S⁻¹·R⁻¹·((130,50)-(100,50)) = (1/3)·R(π)·(30,0).
  // That stored pair is exactly what `component.set_field` writes
  // and `entity.get` reads back — one gesture, one local value pair.
  const parent = entity("parent", {
    x: 100,
    y: 50,
    rotation: Math.PI,
    scaleX: 3,
    scaleY: 3,
  });
  const child = entity("child", { x: 20, y: 0 }, "parent");
  const map = byId([parent, child]);
  const pa = parentAffineOf(child, map);
  const own = applyInverseAffine(pa, { x: 130, y: 50 });
  point("world (130,50) inverts to own (-10,0)", own, -10, 0);
  point(
    "round-trip: own re-applied lands on the desired world point",
    applyAffine(pa, own!),
    130,
    50,
  );
}
{
  // Parent rot π/2 scale ×2 at origin; child own (0,0) dragged by
  // world Δ(+20,0): own Δ = R(-π/2)·S⁻¹·(20,0) = (0,-10).
  const parent = entity("parent", {
    x: 0,
    y: 0,
    rotation: Math.PI / 2,
    scaleX: 2,
    scaleY: 2,
  });
  const child = entity("child", { x: 0, y: 0 }, "parent");
  const pa = parentAffineOf(child, byId([parent, child]));
  point(
    "rotated parent drag inverts world delta",
    applyInverseAffine(pa, { x: 20, y: 0 }),
    0,
    -10,
  );
}
{
  // Degenerate parent (zero scale axis): no inverse exists — the
  // drag lane keeps the pre-drag own value instead of writing NaN.
  const parent = entity("parent", { x: 0, y: 0, scaleX: 0, scaleY: 1 });
  const child = entity("child", { x: 3, y: 4 }, "parent");
  const pa = parentAffineOf(child, byId([parent, child]));
  check(
    "degenerate parent affine has no inverse",
    applyInverseAffine(pa, { x: 10, y: 10 }) === null,
  );
}

// ── robustness: cycles, missing parents, transform-less entities ──────
{
  const a = entity("a", { x: 1, y: 1 }, "b");
  const b = entity("b", { x: 2, y: 2 }, "a");
  const w = worldPositionOf(a, byId([a, b]));
  check(
    "parent cycle terminates with finite world",
    w !== null && Number.isFinite(w.x) && Number.isFinite(w.y),
  );

  const orphan = entity("orphan", { x: 7, y: 8 }, "ghost");
  point(
    "missing parent reads as scene root",
    worldPositionOf(orphan, byId([orphan])),
    7,
    8,
  );

  const plain: CanvasDragEntity = { id: "plain", components: [] };
  check(
    "transform-less entity has no world position",
    worldPositionOf(plain, byId([plain])) === null,
  );
  check(
    "transform-less entity is never picked",
    pickEntityAt({ x: 7, y: 8 }, [plain], 1) === null,
  );
}

// ── screen mapping regression (unchanged TASK-157 helpers) ─────────────
{
  const rect = { left: 100, top: 50, width: 800, height: 600 };
  const pan = { x: 12, y: -30 };
  const zoom = 1.5;
  const world = { x: 40, y: -25 };
  const client = worldToScreen(world, rect, pan, zoom);
  point(
    "screenToWorld ∘ worldToScreen is identity",
    screenToWorld(client.x, client.y, rect, pan, zoom),
    world.x,
    world.y,
  );
}

// eslint-disable-next-line no-console
console.log(
  `CanvasEntityDrag TASK-783 proof: ${assertions} assertions passed`,
);
