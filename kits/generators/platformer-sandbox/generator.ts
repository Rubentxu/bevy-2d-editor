/**
 * Platformer fragment generator — sandbox twin, TS source
 * (TASK-215).
 *
 * This is the authored TypeScript source; `generator.js` next to
 * it is the compiled mirror the OpenSandbox harness executes
 * (Node runs the JS entry directly). Keep them in sync: the
 * logic mirrors the native Rust implementor in
 * `crates/editor-application/src/extension/generator/platformer.rs`
 * byte-for-byte — SplitMix32 PRNG, fixed draw order, integer
 * coordinates, sorted object keys, and kit-mirrored components
 * (`kits/platformer/platformer.ts`). Same seed + effective
 * parameters + version therefore yield identical candidate bytes
 * in both execution classes, which the ignored sandbox
 * integration test asserts against the native hash.
 */

export interface GeneratorInput {
  generator_id: string;
  version: string;
  seed: number;
  parameters: Record<string, unknown>;
}

interface Rng {
  nextRange(lo: number, hi: number): number;
}

function createRng(seed: number): Rng {
  const lo = seed >>> 0;
  const hi = Math.floor(seed / 4294967296) >>> 0;
  let state = (lo ^ Math.imul(hi, 0x9e3779b9) ^ 0xa341316c) >>> 0;
  function nextU32(): number {
    state = (state + 0x9e3779b9) >>> 0;
    let z = state;
    z = Math.imul(z ^ (z >>> 16), 0x85ebca6b);
    z = Math.imul(z ^ (z >>> 13), 0xc2b2ae35);
    return (z ^ (z >>> 16)) >>> 0;
  }
  return {
    nextRange(loBound: number, hiBound: number): number {
      return loBound + (nextU32() % (hiBound - loBound + 1));
    },
  };
}

function paramInt(
  params: Record<string, unknown>,
  key: string,
  fallback: number,
): number {
  const value = params[key];
  return Number.isInteger(value) ? (value as number) : fallback;
}

type Component = { type_id: string; values: Record<string, unknown> };
type Entity = { components: Component[]; id: string; name: string };

function transform(x: number, y: number, sx: number, sy: number): Component {
  return {
    type_id: "editor.Transform2D",
    values: {
      rotation: 0,
      scale: { x: sx, y: sy },
      translation: { x: x, y: y },
    },
  };
}

function sprite(r: number, g: number, b: number, anchor: string): Component {
  return {
    type_id: "editor.Sprite2D",
    values: { anchor, color: { a: 1, b, g, r } },
  };
}

function visible(): Component {
  return { type_id: "editor.Visible", values: { visible: true } };
}

function entity(id: string, name: string, components: Component[]): Entity {
  return { components, id, name };
}

export async function generate(input: GeneratorInput): Promise<unknown> {
  const params = input.parameters ?? {};
  const platformCount = paramInt(params, "platform_count", 2);
  const pickupCount = paramInt(params, "pickup_count", 1);
  const levelWidth = paramInt(params, "level_width", 800);
  const enemySpeed = paramInt(params, "enemy_speed", 60);

  const rng = createRng(input.seed);
  const entities: Entity[] = [];
  const platformPos: Array<[number, number]> = [];

  entities.push(
    entity("ground", "Ground", [
      transform(0, -280, levelWidth, 40),
      sprite(0.3, 0.6, 0.3, "BottomCenter"),
      visible(),
    ]),
  );
  platformPos.push([0, -280]);

  for (let i = 0; i < platformCount; i++) {
    const slot = i + 1;
    const denom = platformCount + 1;
    const baseX =
      Math.trunc(-levelWidth / 2) + Math.trunc((slot * levelWidth) / denom);
    const jx = rng.nextRange(-40, 40);
    const lane = -190 + (i % 2) * 60;
    const jy = rng.nextRange(-30, 30);
    const w = rng.nextRange(120, 200);
    const x = baseX + jx;
    const y = lane + jy;
    platformPos.push([x, y]);
    entities.push(
      entity(`platform_${i}`, "Platform", [
        transform(x, y, w, 24),
        sprite(0.3, 0.6, 0.3, "Center"),
        visible(),
      ]),
    );
  }

  const enemyX = Math.trunc(levelWidth / 4) + rng.nextRange(-40, 40);
  entities.push(
    entity("enemy", "Enemy", [
      transform(enemyX, -150, 1, 1),
      sprite(0.9, 0.2, 0.2, "Center"),
      {
        type_id: "game.EnemyPatrol",
        values: { patrol_range: 150, speed: enemySpeed },
      },
    ]),
  );

  for (let j = 0; j < pickupCount; j++) {
    const pick = rng.nextRange(0, platformPos.length - 1);
    const base = platformPos[pick];
    const jx = rng.nextRange(-30, 30);
    entities.push(
      entity(`pickup_${j}`, "Pickup", [
        transform(base[0] + jx, base[1] + 72, 1, 1),
        sprite(0.95, 0.85, 0.2, "Center"),
      ]),
    );
  }

  return { entities, seed: input.seed, version: input.version };
}
