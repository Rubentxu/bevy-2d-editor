import { useEffect, useRef, useState } from "react";
import { useCanvasViewport } from "../hooks/useCanvasViewport";

/**
 * TASK-157: picking + drag for entities on the Edit canvas.
 *
 * The Edit canvas is the Bevy WASM surface (`#bevy-canvas`): entities
 * are rendered by Rust, never as DOM nodes, so picking is computed
 * here in TS and hit-tested against each entity's Transform2D
 * translation. The render mapping (verified against the running
 * editor) is the Bevy Camera2d default: world origin at the canvas
 * centre, +x right, +y up, then the CSS pan/zoom transform
 * (`transform-origin: 0 0`) of `.canvas-transform`:
 *
 *   clientX = rect.left + pan.x + (rect.width  / 2 + worldX) * zoom
 *   clientY = rect.top  + pan.y + (rect.height / 2 - worldY) * zoom
 *
 * A drag commits exactly once, on pointerup, through the caller's
 * `onMoveEntity` (App dispatches one Batch of two SetComponentField
 * commands — the same commands the Inspector translation fields use —
 * so one drag is one undoable operation). A plain click only selects.
 * Space+drag and middle-drag keep belonging to viewport panning.
 */

export interface CanvasDragEntity {
  id: string;
  name?: string;
  parent?: string | null;
  components: Array<{ type_id: string; values: any }>;
}

export interface CanvasDragProps {
  /** Picking/dragging only applies in Edit (scene) mode. */
  enabled: boolean;
  entities: ReadonlyArray<CanvasDragEntity>;
  onSelectEntity: (id: string | null) => void;
  onMoveEntity: (
    entityId: string,
    typeId: string,
    x: number,
    y: number,
  ) => Promise<void>;
}

interface WorldPoint {
  x: number;
  y: number;
}

interface ContainerRect {
  left: number;
  top: number;
  width: number;
  height: number;
}

// Rust TASK-57: a Sprite2D without a resolvable asset renders as a
// 100x100 colour quad, so a sprite entity picks with a 50-unit
// half-extent. Spriteless entities get a smaller affordance. The
// effective half-extent never drops below ~12 screen px.
const SPRITE_HALF_EXTENT = 50;
const PLAIN_HALF_EXTENT = 20;
const MIN_PICK_PX = 12;
const DRAG_THRESHOLD_PX = 3;

export function screenToWorld(
  clientX: number,
  clientY: number,
  rect: ContainerRect,
  pan: WorldPoint,
  zoom: number,
): WorldPoint {
  return {
    x: (clientX - rect.left - pan.x) / zoom - rect.width / 2,
    y: rect.height / 2 - (clientY - rect.top - pan.y) / zoom,
  };
}

/**
 * TASK-252: pure gesture helpers mirroring the Rust contract in
 * `editor_model::semantic_canvas` (`ViewportTransform`), so a
 * gesture converted in the browser and the same gesture replayed
 * headless land on the same world point. Screen coordinates are
 * never persisted: strokes/regions convert to World space here,
 * and only the world result crosses to a semantic proposal.
 * Capturing strokes in the canvas and submitting proposals
 * through the WASM bridge is NOT_RUN in this slice (no
 * `node_modules`/`dist` in the workspace to verify against);
 * the existing pick/drag behaviour above is unchanged.
 */
export interface CanvasScreenPoint {
  x: number;
  y: number;
}

/** World → client pixels: the exact inverse of `screenToWorld`. */
export function worldToScreen(
  world: WorldPoint,
  rect: ContainerRect,
  pan: WorldPoint,
  zoom: number,
): CanvasScreenPoint {
  return {
    x: rect.left + pan.x + (rect.width / 2 + world.x) * zoom,
    y: rect.top + pan.y + (rect.height / 2 - world.y) * zoom,
  };
}

/**
 * A drawn stroke (client pixels, gesture order) → World points,
 * consecutive duplicates collapsed (a pointermove stream repeats
 * the same pixel); non-consecutive repeats are kept.
 */
export function strokeToWorldPoints(
  points: ReadonlyArray<CanvasScreenPoint>,
  rect: ContainerRect,
  pan: WorldPoint,
  zoom: number,
): WorldPoint[] {
  const out: WorldPoint[] = [];
  for (const p of points) {
    const w = screenToWorld(p.x, p.y, rect, pan, zoom);
    const last = out[out.length - 1];
    if (!last || last.x !== w.x || last.y !== w.y) out.push(w);
  }
  return out;
}

/**
 * A marquee drag (two client corners, any direction) → normalized
 * World bounds, or `null` when the drag has zero width or height
 * (a click is not a region — matches Rust `EmptyRegion`).
 */
export function regionBoundsFromScreenDrag(
  a: CanvasScreenPoint,
  b: CanvasScreenPoint,
  rect: ContainerRect,
  pan: WorldPoint,
  zoom: number,
): { min: WorldPoint; max: WorldPoint } | null {
  const wa = screenToWorld(a.x, a.y, rect, pan, zoom);
  const wb = screenToWorld(b.x, b.y, rect, pan, zoom);
  const min = { x: Math.min(wa.x, wb.x), y: Math.min(wa.y, wb.y) };
  const max = { x: Math.max(wa.x, wb.x), y: Math.max(wa.y, wb.y) };
  if (max.x - min.x <= 0 || max.y - min.y <= 0) return null;
  return { min, max };
}

function ownTranslation(
  entity: CanvasDragEntity,
): { typeId: string; x: number; y: number } | null {
  const component = entity.components?.find((c) =>
    String(c.type_id).endsWith("Transform2D"),
  );
  const translation = component?.values?.translation;
  if (!component || !translation) return null;
  const x = Number(translation.x);
  const y = Number(translation.y);
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  return { typeId: component.type_id, x, y };
}

/** World position = own translation plus every ancestor's (rotation
 * and scale of parents are ignored, matching the lack of a composed
 * transform anywhere else in the editor UI). */
export function worldPositionOf(
  entity: CanvasDragEntity,
  byId: Map<string, CanvasDragEntity>,
): WorldPoint | null {
  let total: WorldPoint | null = null;
  let current: CanvasDragEntity | undefined = entity;
  const seen = new Set<string>();
  while (current && !seen.has(current.id)) {
    seen.add(current.id);
    const own = ownTranslation(current);
    if (own) {
      total = total
        ? { x: total.x + own.x, y: total.y + own.y }
        : { x: own.x, y: own.y };
    }
    current = current.parent ? byId.get(current.parent) : undefined;
  }
  return total;
}

export interface PickHit {
  entity: CanvasDragEntity;
  typeId: string;
  own: WorldPoint;
  world: WorldPoint;
}

/** Topmost hit wins: later entities render on top in Bevy. */
export function pickEntityAt(
  world: WorldPoint,
  entities: ReadonlyArray<CanvasDragEntity>,
  zoom: number,
): PickHit | null {
  const byId = new Map(entities.map((e) => [e.id, e]));
  const minHalf = MIN_PICK_PX / zoom;
  for (let i = entities.length - 1; i >= 0; i--) {
    const entity = entities[i];
    const own = ownTranslation(entity);
    if (!own) continue;
    const entityWorld = worldPositionOf(entity, byId);
    if (!entityWorld) continue;
    const hasSprite = entity.components.some((c) =>
      String(c.type_id).endsWith("Sprite2D"),
    );
    const half = Math.max(
      hasSprite ? SPRITE_HALF_EXTENT : PLAIN_HALF_EXTENT,
      minHalf,
    );
    if (
      Math.abs(world.x - entityWorld.x) <= half &&
      Math.abs(world.y - entityWorld.y) <= half
    ) {
      return {
        entity,
        typeId: own.typeId,
        own: { x: own.x, y: own.y },
        world: entityWorld,
      };
    }
  }
  return null;
}

interface DragSession {
  entityId: string;
  typeId: string;
  startClient: WorldPoint;
  startWorld: WorldPoint;
  startOwn: WorldPoint;
  moved: boolean;
}

function round2(v: number): number {
  return Math.round(v * 100) / 100;
}

export default function CanvasEntityDrag({
  enabled,
  entities,
  onSelectEntity,
  onMoveEntity,
}: CanvasDragProps) {
  const { pan, zoom } = useCanvasViewport();
  const [ghost, setGhost] = useState<{
    clientX: number;
    clientY: number;
    x: number;
    y: number;
  } | null>(null);

  const latest = useRef({
    enabled,
    entities,
    onSelectEntity,
    onMoveEntity,
    pan,
    zoom,
  });
  latest.current = {
    enabled,
    entities,
    onSelectEntity,
    onMoveEntity,
    pan,
    zoom,
  };
  const dragRef = useRef<DragSession | null>(null);
  const spaceHeldRef = useRef(false);

  // Disabling mid-drag (mode switch) abandons the drag without a commit.
  useEffect(() => {
    if (!enabled) {
      dragRef.current = null;
      setGhost(null);
    }
  }, [enabled]);

  useEffect(() => {
    // Delegation on window (not a one-shot querySelector attach): the
    // dock layout can replace/move the canvas DOM node after mount,
    // which would strand listeners bound to a detached container.
    // Each event re-resolves the live `.canvas-container`.
    const toWorld = (clientX: number, clientY: number): WorldPoint | null => {
      const container =
        document.querySelector<HTMLElement>(".canvas-container");
      if (!container) return null;
      const rect = container.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return null;
      const { pan: p, zoom: z } = latest.current;
      return screenToWorld(clientX, clientY, rect, p, z);
    };

    const draggedOwn = (world: WorldPoint, drag: DragSession): WorldPoint => ({
      x: drag.startOwn.x + (world.x - drag.startWorld.x),
      y: drag.startOwn.y + (world.y - drag.startWorld.y),
    });

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.code === "Space") spaceHeldRef.current = true;
    };
    const onKeyUp = (event: KeyboardEvent) => {
      if (event.code === "Space") spaceHeldRef.current = false;
    };

    const onPointerDown = (event: PointerEvent) => {
      const {
        enabled: en,
        entities: ents,
        onSelectEntity: select,
      } = latest.current;
      if (!en || event.button !== 0 || spaceHeldRef.current) return;
      const target = event.target as HTMLElement | null;
      if (!target?.closest?.(".canvas-container")) return;
      const world = toWorld(event.clientX, event.clientY);
      if (!world) return;
      const hit = pickEntityAt(world, ents, latest.current.zoom);
      if (!hit) return; // empty canvas: keep today's no-op click behaviour
      select(hit.entity.id);
      dragRef.current = {
        entityId: hit.entity.id,
        typeId: hit.typeId,
        startClient: { x: event.clientX, y: event.clientY },
        startWorld: world,
        startOwn: hit.own,
        moved: false,
      };
    };

    const onPointerMove = (event: PointerEvent) => {
      const drag = dragRef.current;
      if (!drag || !latest.current.enabled) return;
      if (
        !drag.moved &&
        Math.hypot(
          event.clientX - drag.startClient.x,
          event.clientY - drag.startClient.y,
        ) < DRAG_THRESHOLD_PX
      ) {
        return;
      }
      drag.moved = true;
      const world = toWorld(event.clientX, event.clientY);
      if (!world) return;
      const own = draggedOwn(world, drag);
      setGhost({
        clientX: event.clientX,
        clientY: event.clientY,
        x: round2(own.x),
        y: round2(own.y),
      });
    };

    const onPointerUp = (event: PointerEvent) => {
      const drag = dragRef.current;
      dragRef.current = null;
      setGhost(null);
      if (!drag?.moved || !latest.current.enabled) return;
      const world = toWorld(event.clientX, event.clientY);
      if (!world) return;
      const own = draggedOwn(world, drag);
      const x = round2(own.x);
      const y = round2(own.y);
      if (x === round2(drag.startOwn.x) && y === round2(drag.startOwn.y)) {
        return;
      }
      void latest.current.onMoveEntity(drag.entityId, drag.typeId, x, y);
    };

    // Pointer events, capture phase: winit preventDefaults pointerdown
    // at the Bevy canvas, which suppresses the compatibility mouse
    // events entirely (probe-verified: no mousedown reaches window for
    // canvas clicks, while GUI buttons outside the canvas fire
    // normally). Observe during capture, before the canvas handlers,
    // without interfering with them.
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("pointermove", onPointerMove, true);
    window.addEventListener("pointerup", onPointerUp, true);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("pointermove", onPointerMove, true);
      window.removeEventListener("pointerup", onPointerUp, true);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
    };
  }, []);

  if (!ghost) return null;
  return (
    <div
      data-testid="canvas-drag-ghost"
      aria-hidden="true"
      style={{
        position: "fixed",
        left: ghost.clientX,
        top: ghost.clientY,
        transform: "translate(-50%, -160%)",
        pointerEvents: "none",
        zIndex: 50,
        padding: "2px 8px",
        borderRadius: 4,
        background: "rgba(10, 10, 20, 0.85)",
        border: "1px solid #4a9eff",
        color: "#e8eef7",
        fontSize: 12,
        fontFamily: "system-ui, sans-serif",
        whiteSpace: "nowrap",
      }}
    >
      {ghost.x}, {ghost.y}
    </div>
  );
}
