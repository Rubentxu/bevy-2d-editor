/**
 * Platformer kit — specialized DSL (TASK-182, proposal A12).
 *
 * Typed functions over the TASK-174 SDK builders (`frontend/src/sdk`)
 * that compose a platformer demo scene: a player with movement/jump,
 * a ground platform, a patrolling enemy and a pickup. Every component
 * type and default below comes from the existing model, never invented:
 *
 * - `game.PlayerController {speed, jump_force}` and
 *   `game.EnemyPatrol {speed, patrol_range}` — the schemas in
 *   `examples/platformer-minimal/schemas/` (defaults 200/400 and
 *   60/150), shipped by this kit under `assets/schemas/`.
 * - `editor.Transform2D` / `editor.Sprite2D` / `editor.Visible` shapes
 *   and colors — the scene assets in `examples/platformer-minimal/`
 *   (also shipped under `assets/`), including the full transform
 *   `{translation, rotation, scale}` used by placed instances in
 *   `scenes/main.scene.json`.
 * - Layout mirrors `main.scene.json`: player (0,-200), enemy
 *   (150,-150) with its speed override to 80, ground (0,-280) scaled
 *   800x40, pickup (-200,-150).
 *
 * Recipes declared in `kit.json` (`platformer_jump`,
 * `proximity_trigger`) are *reused* built-in logic recipes; this DSL
 * does not define new logic graphs.
 *
 * Permission guard: `platformerDemoScene(manifest)` refuses to build
 * unless the manifest grants `commands/write`, mirroring the Rust
 * `check_permission` hierarchy (write covers all scopes in its area,
 * propose/subscribe cover read). It throws `SdkError` with kind
 * `permission_denied`. This guards honest kit code; it is not a
 * sandbox for arbitrary code execution.
 */

import {
  component,
  entity,
  scene,
  sprite2D,
  SPRITE_2D_TYPE_ID,
  TRANSFORM_2D_TYPE_ID,
  vec2,
  type EntityBuilder,
  type SceneBuilder,
} from "../../frontend/src/sdk/builders.js";
import { invalidInput, SdkError } from "../../frontend/src/sdk/errors.js";
import type {
  ComponentInstance,
  RgbaColor,
  SceneDocument,
  Vec2,
} from "../../frontend/src/sdk/types.js";

/** Wire mirror of Rust `KitManifest` (`extension::kit`, TASK-182). */
export interface KitPermissionWire {
  area: string;
  scope: string;
  resource?: string;
}

export interface KitManifestWire {
  format_version: number;
  id: string;
  version: string;
  required_domain_version: string;
  dependencies: Array<{ id: string; min_version?: string }>;
  capabilities: Array<{ kind: string; description?: string }>;
  permissions: KitPermissionWire[];
  content: {
    functions: string[];
    recipes: string[];
    assets: Array<{ logical_path: string; path: string }>;
  };
}

/**
 * Throw `permission_denied` unless `manifest` grants `scope` in
 * `area`. Hierarchy mirrors Rust `check_permission`: `write` covers
 * every scope in its area, `propose` and `subscribe` cover `read`.
 */
export function requireKitPermission(
  manifest: KitManifestWire,
  area: string,
  scope: string,
): void {
  for (const permission of manifest.permissions) {
    if (permission.area !== area) continue;
    const granted = permission.scope;
    const covers =
      granted === scope ||
      granted === "write" ||
      (granted === "propose" && scope === "read") ||
      (granted === "subscribe" && scope === "read");
    if (covers) return;
  }
  throw new SdkError({
    kind: "permission_denied",
    message: `kit '${manifest.id}' does not declare ${area}/${scope} permission`,
  });
}

function requirePositive(name: string, value: number): number {
  if (!Number.isFinite(value) || value < 0) {
    throw invalidInput(`${name} must be a finite number >= 0, got ${value}`);
  }
  return value;
}

/** Full `editor.Transform2D` value, mirroring placed instances in `main.scene.json`. */
function fullTransform(translation: Vec2, scale: Vec2): ComponentInstance {
  return component(TRANSFORM_2D_TYPE_ID, {
    translation,
    rotation: 0,
    scale,
  });
}

const UNIT_SCALE: Vec2 = { x: 1, y: 1 };

export interface PlayerControllerOptions {
  speed?: number;
  jumpForce?: number;
}

/** `game.PlayerController` (schema defaults: speed 200, jump_force 400). */
export function playerController(
  options: PlayerControllerOptions = {},
): ComponentInstance {
  return component("game.PlayerController", {
    speed: requirePositive("speed", options.speed ?? 200),
    jump_force: requirePositive("jumpForce", options.jumpForce ?? 400),
  });
}

export interface EnemyPatrolOptions {
  speed?: number;
  patrolRange?: number;
}

/** `game.EnemyPatrol` (schema defaults: speed 60, patrol_range 150). */
export function enemyPatrol(
  options: EnemyPatrolOptions = {},
): ComponentInstance {
  return component("game.EnemyPatrol", {
    speed: requirePositive("speed", options.speed ?? 60),
    patrol_range: requirePositive("patrolRange", options.patrolRange ?? 150),
  });
}

export interface PlayerOptions {
  id?: string;
  position?: Vec2;
  speed?: number;
  jumpForce?: number;
  color?: RgbaColor;
}

/** Player entity with movement/jump controller (components mirror `player.actor.json`). */
export function player(options: PlayerOptions = {}): EntityBuilder {
  const color: RgbaColor = options.color ?? { r: 0.2, g: 0.4, b: 0.9, a: 1 };
  return entity(options.id ?? "player", "Player")
    .component(fullTransform(options.position ?? vec2(0, -200), UNIT_SCALE))
    .component(sprite2D({ color, anchor: "Center" }))
    .component(component("editor.Visible", { visible: true }))
    .component(
      playerController({ speed: options.speed, jumpForce: options.jumpForce }),
    );
}

export interface PlatformOptions {
  id?: string;
  position?: Vec2;
  width?: number;
  height?: number;
  color?: RgbaColor;
}

/** Ground platform entity (mirrors `ground.fragment.json`; default 800x40 at (0,-280)). */
export function platform(options: PlatformOptions = {}): EntityBuilder {
  const color: RgbaColor = options.color ?? { r: 0.3, g: 0.6, b: 0.3, a: 1 };
  const scale: Vec2 = {
    x: requirePositive("width", options.width ?? 800),
    y: requirePositive("height", options.height ?? 40),
  };
  return entity(options.id ?? "ground", "Ground")
    .component(fullTransform(options.position ?? vec2(0, -280), scale))
    .component(sprite2D({ color, anchor: "BottomCenter" }))
    .component(component("editor.Visible", { visible: true }));
}

export interface PatrolEnemyOptions {
  id?: string;
  position?: Vec2;
  speed?: number;
  patrolRange?: number;
  color?: RgbaColor;
}

/** Patrolling enemy entity (mirrors `enemy.actor.json`). */
export function patrolEnemy(options: PatrolEnemyOptions = {}): EntityBuilder {
  const color: RgbaColor = options.color ?? { r: 0.9, g: 0.2, b: 0.2, a: 1 };
  return entity(options.id ?? "enemy", "Enemy")
    .component(fullTransform(options.position ?? vec2(150, -150), UNIT_SCALE))
    .component(sprite2D({ color, anchor: "Center" }))
    .component(
      enemyPatrol({ speed: options.speed, patrolRange: options.patrolRange }),
    );
}

export interface PickupOptions {
  id?: string;
  position?: Vec2;
  color?: RgbaColor;
}

/** Pickup entity (mirrors `pickup.actor.json`). */
export function pickup(options: PickupOptions = {}): EntityBuilder {
  const color: RgbaColor = options.color ?? { r: 0.95, g: 0.85, b: 0.2, a: 1 };
  return entity(options.id ?? "pickup", "Pickup")
    .component(fullTransform(options.position ?? vec2(-200, -150), UNIT_SCALE))
    .component(sprite2D({ color, anchor: "Center" }));
}

export interface PlatformerDemoOptions {
  sceneId?: string;
  name?: string;
}

/**
 * The platformer demo scene batch, laid out like
 * `examples/platformer-minimal/scenes/main.scene.json` — including the
 * enemy speed override to 80 that the example scene applies as a
 * component override. When `manifest` is given, building requires
 * the manifest's declared `commands/write` permission.
 */
export function platformerDemoScene(
  manifest?: KitManifestWire,
  options: PlatformerDemoOptions = {},
): SceneBuilder {
  if (manifest !== undefined) {
    requireKitPermission(manifest, "commands", "write");
  }
  return scene(options.sceneId ?? "main", options.name ?? "Main")
    .entity(player())
    .entity(platform())
    .entity(patrolEnemy({ speed: 80 }))
    .entity(pickup());
}

/** The demo as a wire `SceneDocument`, ready for `EditorSdk.saveScene`. */
export function platformerDemoDocument(
  manifest?: KitManifestWire,
  options: PlatformerDemoOptions = {},
): SceneDocument {
  return platformerDemoScene(manifest, options).build();
}

/** Re-exported so kit consumers need only this module for sprite ids. */
export { SPRITE_2D_TYPE_ID };
