/**
 * SpriteStudioPanel (TASK-222, C16; TASK-763 full-window editing) —
 * human Sprite Studio.
 *
 * Presentation only: every pixel operation (paint, erase, fill,
 * symmetry mirroring, layer/frame edits, frame duration, flattening
 * for display and thumbnails, playback durations) runs in Rust
 * through the `sprite_studio_*` bridges and commits through
 * `Command::SetSpriteStudioState`, so undo/redo ride the document
 * operation log exactly like the Rig/Atlas studios. React captures
 * intent (pointer coordinates, colors, tool choices) and renders the
 * Rust-flattened frame; it never computes pixels.
 *
 * TASK-763 layout inside the shared full-window StudioWindow:
 * - toolbar: canvas creation (limits enforced in Rust, loud errors)
 *   and close; New sprite asks before replacing an edited document.
 * - sidebar: tools, brush, symmetry, layer stack (visibility,
 *   opacity committed through the bridge) and palette.
 * - centered viewport: the canvas sits centred with zoom (0.5×..8×);
 *   pointer strokes are captured on the canvas element, mapped to a
 *   cell from the rendered rect (so changing zoom neither alters
 *   pixels nor shifts the clicked cell), clipped to canvas bounds and
 *   pinned to the frame/layer where the stroke began. Strokes are
 *   buffered in the panel, previewed through the Rust clone flatten
 *   and confirmed as ONE Rust stroke operation on release
 *   (TASK-820); cancelling — pointercancel, capture loss or
 *   window blur — discards the buffer with no document change.
 * - frame strip: one Rust-flattened thumbnail per frame with its
 *   duration, playback at the document's frame durations (12 FPS =
 *   ~83 ms/frame come from Rust's `duration_ms`), duration editing
 *   and frame flip.
 * Export downloads the Rust-authored sidecar document verbatim.
 */

import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { getBridgeFn } from "../services/EditorGateway";
import ConfirmDialog from "./ConfirmDialog";

type Tool = "brush" | "eraser" | "fill" | "pick";
type RgbaTuple = [number, number, number, number];

interface LayerView {
  name: string;
  visible: boolean;
  opacity: number;
  pixels: RgbaTuple[];
  mask?: number[] | null;
}

interface FrameView {
  duration_ms: number;
  layers: LayerView[];
}

interface SpriteDocumentView {
  width: number;
  height: number;
  fps: number;
  palette: Array<[number, number, number]>;
  frames: FrameView[];
  /** Bare-sheet derivative, not an authored multilayer source (TASK-820). */
  derived_only?: boolean;
}

interface SpriteState {
  document: SpriteDocumentView;
}

interface FlatView {
  width: number;
  height: number;
  pixels: RgbaTuple[];
}

/** Flattened pixels of one frame, tagged with the frame they belong to. */
interface FlatFrameView extends FlatView {
  frame: number;
}

interface BridgeResult {
  ok: boolean;
  error?: string;
  state?: SpriteState | null;
  revision?: string | null;
  width?: number;
  height?: number;
  pixels?: RgbaTuple[];
  upsert?: string;
  source_id?: string;
  sprite_revision?: string;
}

/** One captured pointer stroke, pinned to the frame/layer it started on. */
interface StrokeInfo {
  pointerId: number;
  frame: number;
  layer: number;
  tool: Tool;
  color: [number, number, number];
  brushSize: number;
  mirrorH: boolean;
  mirrorV: boolean;
  last: { x: number; y: number } | null;
  /** Buffered dab centers, confirmed as one Rust operation on release. */
  cells: Array<[number, number]>;
}

interface PendingCreate {
  w: number;
  h: number;
  fps: number;
}

function parseResult(raw: unknown): BridgeResult {
  try {
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    if (parsed && typeof parsed === "object") return parsed as BridgeResult;
  } catch {
    // fall through to the loud error below
  }
  return { ok: false, error: "unparsable sprite studio bridge result" };
}

function bridgeCall(...args: [string, ...unknown[]]): BridgeResult {
  const [fnName, ...rest] = args;
  const fn = getBridgeFn(fnName);
  if (typeof fn !== "function") {
    return { ok: false, error: `sprite studio bridge unavailable (${fnName})` };
  }
  try {
    return parseResult(fn(...rest));
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : String(e) };
  }
}

function hexToRgb(hex: string): [number, number, number] {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return [255, 0, 0];
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function clampIndex(value: number, len: number): number {
  if (len <= 0) return 0;
  return Math.max(0, Math.min(value, len - 1));
}

/**
 * Cell coordinates along a Bresenham line between two painted cells;
 * only sampling for stroke continuity — every cell still paints
 * through the Rust bridge, never here.
 */
function lineCells(
  ax: number,
  ay: number,
  bx: number,
  by: number,
): Array<[number, number]> {
  const cells: Array<[number, number]> = [];
  let x = ax;
  let y = ay;
  const dx = Math.abs(bx - ax);
  const dy = Math.abs(by - ay);
  const sx = ax < bx ? 1 : -1;
  const sy = ay < by ? 1 : -1;
  let err = dx - dy;
  for (;;) {
    cells.push([x, y]);
    if (x === bx && y === by) break;
    const e2 = 2 * err;
    if (e2 > -dy) {
      err -= dy;
      x += sx;
    }
    if (e2 < dx) {
      err += dx;
      y += sy;
    }
  }
  return cells;
}

/**
 * Whether replacing the document through New sprite would discard work:
 * any extra frame/layer, a non-default opacity or a painted pixel in
 * the Rust document, or an edit made in this session. Read-only glance
 * at Rust data for the destructive-action guard (no pixel logic here).
 */
function documentHasWork(doc: SpriteDocumentView | null): boolean {
  if (!doc) return false;
  if (doc.frames.length > 1) return true;
  for (const frame of doc.frames) {
    if (frame.layers.length > 1) return true;
    for (const layer of frame.layers) {
      if (layer.opacity !== 255) return true;
      if (layer.pixels.some((p) => p[3] !== 0)) return true;
    }
  }
  return false;
}

const CELL_PX = 22;
const ZOOM_LEVELS = [0.5, 1, 2, 3, 4, 6, 8] as const;
const DEFAULT_ZOOM_INDEX = 1;
const CHECKER_BG =
  "repeating-conic-gradient(#3a3a4a 0% 25%, #2c2c3a 0% 50%) 0 0 / 16px 16px";

export default function SpriteStudioPanel({
  onClose,
}: {
  onClose: () => void;
}) {
  const [state, setState] = useState<SpriteState | null>(null);
  const [spriteRevision, setSpriteRevision] = useState<string | null>(null);
  const [flat, setFlat] = useState<FlatFrameView | null>(null);
  const [strokePreview, setStrokePreview] = useState<FlatFrameView | null>(
    null,
  );
  const [thumbs, setThumbs] = useState<Array<FlatView | null>>([]);
  const [status, setStatus] = useState<string | null>(null);
  const [createW, setCreateW] = useState("8");
  const [createH, setCreateH] = useState("8");
  const [createFps, setCreateFps] = useState("12");
  const [frameIndex, setFrameIndex] = useState(0);
  const [layerIndex, setLayerIndex] = useState(0);
  const [tool, setTool] = useState<Tool>("brush");
  const [colorHex, setColorHex] = useState("#ff0000");
  const [brushSize, setBrushSize] = useState("1");
  const [mirrorH, setMirrorH] = useState(false);
  const [mirrorV, setMirrorV] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [newFrameDuration, setNewFrameDuration] = useState<string | null>(null);
  const [currentDuration, setCurrentDuration] = useState<string | null>(null);
  const [zoomIndex, setZoomIndex] = useState(DEFAULT_ZOOM_INDEX);
  const [opacityDraft, setOpacityDraft] = useState<{
    key: string;
    value: number;
  } | null>(null);
  const [edited, setEdited] = useState(false);
  const [pendingCreate, setPendingCreate] = useState<PendingCreate | null>(
    null,
  );

  const canvasRef = useRef<HTMLDivElement>(null);
  const thumbRefs = useRef<Array<HTMLCanvasElement | null>>([]);
  const strokeRef = useRef<StrokeInfo | null>(null);
  const frameIndexRef = useRef(0);
  const layerIndexRef = useRef(0);
  const docRef = useRef<SpriteDocumentView | null>(null);

  const doc = state?.document ?? null;
  docRef.current = doc;
  frameIndexRef.current = frameIndex;
  layerIndexRef.current = layerIndex;

  const frameCount = doc?.frames.length ?? 0;
  const safeFrameIndex = clampIndex(frameIndex, frameCount);
  const currentFrame = doc ? doc.frames[safeFrameIndex] : null;
  const currentLayers = currentFrame?.layers ?? [];
  const safeLayerIndex = clampIndex(layerIndex, currentLayers.length);
  const zoom = ZOOM_LEVELS[zoomIndex];
  const cellPx = CELL_PX * zoom;

  const loadFlat = useCallback((frame: number) => {
    const res = bridgeCall("sprite_studio_flatten", frame);
    if (
      res.ok &&
      typeof res.width === "number" &&
      typeof res.height === "number" &&
      Array.isArray(res.pixels)
    ) {
      setFlat({
        frame,
        width: res.width,
        height: res.height,
        pixels: res.pixels,
      });
    } else {
      setFlat(null);
    }
  }, []);

  const loadThumbs = useCallback((documentView: SpriteDocumentView) => {
    const list: Array<FlatView | null> = documentView.frames.map((_, i) => {
      const res = bridgeCall("sprite_studio_flatten", i);
      if (
        res.ok &&
        typeof res.width === "number" &&
        typeof res.height === "number" &&
        Array.isArray(res.pixels)
      ) {
        return { width: res.width, height: res.height, pixels: res.pixels };
      }
      return null;
    });
    setThumbs(list);
  }, []);

  /** Re-read the Rust document and refresh the displayed frame/thumbs. */
  const syncDoc = useCallback(() => {
    const result = bridgeCall("get_sprite_studio");
    const next: SpriteState | null = result.state ?? null;
    setState(next);
    setSpriteRevision(
      typeof result.revision === "string" ? result.revision : null,
    );
    if (!next) {
      setFlat(null);
      setThumbs([]);
      return;
    }
    const frames = next.document.frames;
    const fi = clampIndex(frameIndexRef.current, frames.length);
    frameIndexRef.current = fi;
    setFrameIndex(fi);
    const layers = frames[fi]?.layers ?? [];
    const li = clampIndex(layerIndexRef.current, layers.length);
    layerIndexRef.current = li;
    setLayerIndex(li);
    loadFlat(fi);
    loadThumbs(next.document);
  }, [loadFlat, loadThumbs]);

  useEffect(() => {
    syncDoc();
  }, [syncDoc]);

  // Selecting another frame only needs the Rust flatten of that frame.
  useEffect(() => {
    if (!docRef.current) return;
    loadFlat(frameIndex);
  }, [frameIndex, loadFlat]);

  // Keep frame/layer selection inside the document after Rust edits
  // (removing a layer/frame, creating a smaller document, ...).
  useEffect(() => {
    if (!doc) return;
    const fi = clampIndex(frameIndexRef.current, doc.frames.length);
    if (fi !== frameIndex) {
      frameIndexRef.current = fi;
      setFrameIndex(fi);
    }
    const layers = doc.frames[fi]?.layers ?? [];
    const li = clampIndex(layerIndexRef.current, layers.length);
    if (li !== layerIndex) {
      layerIndexRef.current = li;
      setLayerIndex(li);
    }
  }, [doc, frameIndex, layerIndex]);

  // Playback: the timer only schedules when to advance; the frame
  // duration comes from Rust (`duration_ms`, 12 FPS = 83 ms) and the
  // pixels of each NEW frame are fetched from Rust, never computed here.
  useEffect(() => {
    if (!playing || !doc || doc.frames.length <= 1) return undefined;
    const active =
      doc.frames[clampIndex(frameIndexRef.current, doc.frames.length)];
    const delay = Math.max(
      1,
      active?.duration_ms ?? Math.round(1000 / Math.max(1, doc.fps)),
    );
    const id = window.setTimeout(() => {
      const next = (frameIndexRef.current + 1) % doc.frames.length;
      frameIndexRef.current = next;
      setCurrentDuration(null);
      // Fetch the new frame's Rust flatten in the same commit as the
      // index so the canvas never shows the previous frame's pixels.
      loadFlat(next);
      setFrameIndex(next);
    }, delay);
    return () => window.clearTimeout(id);
  }, [playing, frameIndex, doc, loadFlat]);

  // Draw the Rust-flattened thumbnails (presentation only).
  useEffect(() => {
    thumbs.forEach((thumb, i) => {
      const canvas = thumbRefs.current[i];
      if (!canvas || !thumb) return;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      const img = ctx.createImageData(thumb.width, thumb.height);
      for (let k = 0; k < thumb.pixels.length; k++) {
        const p = thumb.pixels[k];
        img.data[k * 4] = p[0];
        img.data[k * 4 + 1] = p[1];
        img.data[k * 4 + 2] = p[2];
        img.data[k * 4 + 3] = p[3];
      }
      ctx.putImageData(img, 0, 0);
    });
  }, [thumbs]);

  // Cancelling a buffered stroke (TASK-820): the cells were never
  // committed, so discarding the buffer restores the exact prior
  // document — no pixels, no history entry.
  const cancelStroke = useCallback(() => {
    if (!strokeRef.current) return;
    strokeRef.current = null;
    setStrokePreview(null);
  }, []);

  // Losing window focus loses the pointer stream: cancel the
  // buffered stroke instead of keeping a brush armed after the
  // pointer is gone. (Escape is NOT stroke-cancel here: the
  // StudioWindow owns it as its guarded leave key.)
  useEffect(() => {
    const onBlur = () => cancelStroke();
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [cancelStroke]);

  const applyResult = useCallback(
    (result: BridgeResult, okMsg: string) => {
      if (result.ok) {
        setStatus(okMsg);
        setEdited(true);
        syncDoc();
      } else {
        setStatus(`Sprite studio unavailable: ${result.error}`);
      }
    },
    [syncDoc],
  );

  const selectFrame = (i: number) => {
    frameIndexRef.current = i;
    loadFlat(i);
    setFrameIndex(i);
    setCurrentDuration(null);
    setOpacityDraft(null);
  };

  const selectLayer = (i: number) => {
    layerIndexRef.current = i;
    setLayerIndex(i);
    setOpacityDraft(null);
  };

  const createNow = (w: number, h: number, fps: number) => {
    frameIndexRef.current = 0;
    layerIndexRef.current = 0;
    setFrameIndex(0);
    setLayerIndex(0);
    setCurrentDuration(null);
    setNewFrameDuration(null);
    setOpacityDraft(null);
    setPlaying(false);
    strokeRef.current = null;
    setStrokePreview(null);
    const result = bridgeCall("sprite_studio_create", w, h, fps);
    if (result.ok) {
      setEdited(false);
      setStatus(`Created ${w}x${h} sprite at ${fps} fps`);
      syncDoc();
    } else {
      setStatus(`Sprite studio unavailable: ${result.error}`);
    }
  };

  const handleCreate = () => {
    const wRaw = Number(createW);
    const hRaw = Number(createH);
    const fpsRaw = Number(createFps);
    if (
      !Number.isFinite(wRaw) ||
      !Number.isFinite(hRaw) ||
      !Number.isFinite(fpsRaw)
    ) {
      setStatus(
        "Sprite studio unavailable: width, height and fps must be numbers",
      );
      return;
    }
    const w = Math.trunc(wRaw);
    const h = Math.trunc(hRaw);
    const fps = Math.trunc(fpsRaw);
    // Protect work: replacing a document that already holds content
    // or session edits asks first; Cancel keeps the document, its
    // pixels and the current selection.
    if (doc && (edited || documentHasWork(doc))) {
      setPendingCreate({ w, h, fps });
      return;
    }
    createNow(w, h, fps);
  };

  const handleUndoRedo = (which: "undo" | "redo") => {
    const fn = getBridgeFn(which);
    if (typeof fn !== "function") {
      setStatus(`${which} failed: bridge unavailable`);
      return;
    }
    fn();
    syncDoc();
    setStatus(which === "undo" ? "Undid sprite edit" : "Redid sprite edit");
  };

  const handleExport = () => {
    if (!doc) {
      setStatus("Sprite studio unavailable: no document to export");
      return;
    }
    const blob = new Blob([JSON.stringify(doc, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "sprite.sprite.json";
    a.click();
    URL.revokeObjectURL(url);
    setEdited(false);
    setStatus("Exported sprite sidecar JSON");
  };

  // TASK-765: send the selected frame to the atlas preserving its
  // provenance (reference + sprite revision). The bridge selects the
  // frame in Rust, binds its flattened pixels and upserts the source
  // so retries never duplicate it; the plan is computed here, while
  // writing crop/sheet files is delegated to the native host.
  const handleSendToAtlas = () => {
    if (!doc) {
      setStatus("Sprite studio unavailable: no document to send");
      return;
    }
    const result = bridgeCall(
      "atlas_studio_add_sprite_frame",
      safeFrameIndex,
      spriteRevision,
    );
    if (result.ok) {
      const upsert = String(result.upsert ?? "added");
      setStatus(
        `Frame ${safeFrameIndex + 1} → Atlas (${upsert}): ${doc.width}×${doc.height} · revisión ${String(result.sprite_revision ?? spriteRevision ?? "").slice(0, 12)}… · plan calculado en Rust; escritura delegada al host`,
      );
    } else {
      setStatus(`Send to Atlas failed: ${result.error}`);
    }
  };

  const handleAddFrame = () => {
    const fallback = doc?.frames[0]?.duration_ms ?? "";
    const raw = newFrameDuration ?? String(fallback);
    const ms = Number(raw);
    if (!Number.isFinite(ms)) {
      setStatus("Sprite studio unavailable: duration must be a number");
      return;
    }
    applyResult(
      bridgeCall("sprite_studio_add_frame", Math.trunc(ms)),
      "Added frame",
    );
  };

  const handleApplyDuration = () => {
    if (!currentFrame) return;
    const raw = currentDuration ?? String(currentFrame.duration_ms);
    const ms = Number(raw);
    if (!Number.isFinite(ms)) {
      setStatus("Sprite studio unavailable: duration must be a number");
      return;
    }
    const result = bridgeCall(
      "sprite_studio_set_frame_duration",
      safeFrameIndex,
      Math.trunc(ms),
    );
    if (result.ok) {
      setCurrentDuration(null);
    }
    applyResult(result, `Frame ${safeFrameIndex + 1} duration set`);
  };

  const commitOpacity = (modelIndex: number, value: number) => {
    const layer = currentLayers[modelIndex];
    setOpacityDraft(null);
    if (!layer || layer.opacity === value) return;
    applyResult(
      bridgeCall(
        "sprite_studio_set_layer_opacity",
        safeFrameIndex,
        modelIndex,
        value,
      ),
      "Set layer opacity",
    );
  };

  /** Map a viewport point to a canvas cell; null outside the canvas. */
  const cellFromPointer = useCallback(
    (clientX: number, clientY: number): { x: number; y: number } | null => {
      const el = canvasRef.current;
      const docNow = docRef.current;
      if (!el || !docNow) return null;
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return null;
      const fx = ((clientX - rect.left) / rect.width) * docNow.width;
      const fy = ((clientY - rect.top) / rect.height) * docNow.height;
      if (fx < 0 || fy < 0 || fx >= docNow.width || fy >= docNow.height) {
        return null;
      }
      return { x: Math.floor(fx), y: Math.floor(fy) };
    },
    [],
  );

  // Buffered stroke (TASK-820): dabs accumulate in the panel and
  // are previewed through the Rust clone flatten; confirming
  // sends them as ONE Rust stroke operation. No pixel logic here:
  // only cell coordinates travel across the bridge.
  const strokeBridgeArgs = (
    fnName: string,
    stroke: StrokeInfo,
  ): [string, ...unknown[]] => {
    const [r, g, b] = stroke.color;
    return [
      fnName,
      stroke.frame,
      stroke.layer,
      stroke.tool === "eraser",
      r,
      g,
      b,
      255,
      stroke.brushSize,
      "square",
      stroke.mirrorH,
      stroke.mirrorV,
      stroke.cells.map(([x, y]) => `${x},${y}`).join(";"),
    ];
  };

  const previewStroke = useCallback((stroke: StrokeInfo) => {
    const res = bridgeCall(
      ...strokeBridgeArgs("sprite_studio_stroke_preview", stroke),
    );
    if (
      res.ok &&
      typeof res.width === "number" &&
      typeof res.height === "number" &&
      Array.isArray(res.pixels)
    ) {
      setStrokePreview({
        frame: stroke.frame,
        width: res.width,
        height: res.height,
        pixels: res.pixels,
      });
    } else {
      setStrokePreview(null);
      setStatus(`Sprite studio unavailable: ${res.error}`);
    }
  }, []);

  const commitStroke = useCallback(() => {
    const stroke = strokeRef.current;
    if (!stroke) return;
    strokeRef.current = null;
    setStrokePreview(null);
    if (stroke.cells.length === 0) return;
    const res = bridgeCall(
      ...strokeBridgeArgs("sprite_studio_stroke_commit", stroke),
    );
    if (res.ok) {
      setStatus(null);
      setEdited(true);
      syncDoc();
    } else {
      setStatus(`Sprite studio unavailable: ${res.error}`);
    }
  }, [syncDoc]);

  const handlePointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    setPlaying(false);
    const cell = cellFromPointer(e.clientX, e.clientY);
    if (!cell || !doc) return;
    const frame = safeFrameIndex;
    const layer = safeLayerIndex;
    if (tool === "pick") {
      // Eyedropper (REF-ASE-13): read the Rust-flattened pixel as
      // displayed, then return to the pencil with that color.
      const p =
        flat && flat.frame === safeFrameIndex
          ? flat.pixels[cell.y * doc.width + cell.x]
          : undefined;
      if (p) {
        const hex = `#${[p[0], p[1], p[2]]
          .map((v) => v.toString(16).padStart(2, "0"))
          .join("")}`;
        setColorHex(hex);
        setTool("brush");
        setStatus(`Picked rgb(${p[0]}, ${p[1]}, ${p[2]})`);
      }
      return;
    }
    if (tool === "fill") {
      const [r, g, b] = hexToRgb(colorHex);
      const result = bridgeCall(
        "sprite_studio_fill",
        frame,
        layer,
        cell.x,
        cell.y,
        r,
        g,
        b,
        255,
        0,
      );
      if (result.ok) {
        setStatus(null);
        setEdited(true);
        syncDoc();
      } else {
        setStatus(`Sprite studio unavailable: ${result.error}`);
      }
      return;
    }
    const stroke: StrokeInfo = {
      pointerId: e.pointerId,
      frame,
      layer,
      tool,
      color: hexToRgb(colorHex),
      brushSize: parseInt(brushSize, 10) || 1,
      mirrorH,
      mirrorV,
      last: { x: cell.x, y: cell.y },
      cells: [[cell.x, cell.y]],
    };
    strokeRef.current = stroke;
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      // Synthetic pointers may not support capture; the stroke still
      // ends on pointerup/pointercancel/lostpointercapture below.
    }
    previewStroke(stroke);
  };

  const handlePointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    const stroke = strokeRef.current;
    if (!stroke || stroke.pointerId !== e.pointerId) return;
    const cell = cellFromPointer(e.clientX, e.clientY);
    if (!cell) {
      // Captured pointer wandered off the canvas: never paint outside
      // the canvas bounds; re-entering resumes from the new cell.
      stroke.last = null;
      return;
    }
    if (stroke.last && stroke.last.x === cell.x && stroke.last.y === cell.y) {
      return;
    }
    const cells = stroke.last
      ? lineCells(stroke.last.x, stroke.last.y, cell.x, cell.y).slice(1)
      : ([[cell.x, cell.y]] as Array<[number, number]>);
    if (cells.length === 0) return;
    stroke.last = { x: cell.x, y: cell.y };
    stroke.cells.push(...cells);
    previewStroke(stroke);
  };

  const cancelStrokeFor = (pointerId: number) => {
    if (strokeRef.current?.pointerId === pointerId) cancelStroke();
  };

  const handlePointerUp = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (strokeRef.current && strokeRef.current.pointerId !== e.pointerId) {
      return;
    }
    commitStroke();
    try {
      if (e.currentTarget.hasPointerCapture(e.pointerId)) {
        e.currentTarget.releasePointerCapture(e.pointerId);
      }
    } catch {
      // Capture already gone; the stroke is ended either way.
    }
  };

  // While a stroke is buffered its Rust preview replaces the
  // committed flatten; cancelling falls back to the document.
  const shownFlat =
    strokePreview && strokePreview.frame === safeFrameIndex
      ? strokePreview
      : flat;
  const palette = doc?.palette ?? [];
  const newFrameDurationValue =
    newFrameDuration ??
    String(
      doc?.frames[0]?.duration_ms ??
        Math.round(1000 / Math.max(1, doc?.fps ?? 12)),
    );
  const currentDurationValue =
    currentDuration ?? String(currentFrame?.duration_ms ?? "");

  return (
    <div
      data-testid="sprite-studio-panel"
      role="region"
      aria-label="Sprite Studio"
      style={{
        width: "100%",
        height: "100%",
        minWidth: 0,
        minHeight: 0,
        display: "flex",
        flexDirection: "column",
        overflow: "hidden",
        boxSizing: "border-box",
        background: "#1e1e28",
        color: "#e8e8f0",
        fontSize: 12,
      }}
    >
      <div
        data-testid="sprite-toolbar"
        style={{
          display: "flex",
          gap: 6,
          flexWrap: "wrap",
          alignItems: "center",
          padding: "8px 12px",
          borderBottom: "1px solid #33334a",
          flexShrink: 0,
        }}
      >
        <label>
          W{" "}
          <input
            data-testid="sprite-create-w"
            value={createW}
            onChange={(e) => setCreateW(e.target.value)}
            style={{ width: 44 }}
          />
        </label>
        <label>
          H{" "}
          <input
            data-testid="sprite-create-h"
            value={createH}
            onChange={(e) => setCreateH(e.target.value)}
            style={{ width: 44 }}
          />
        </label>
        <label>
          FPS{" "}
          <input
            data-testid="sprite-create-fps"
            value={createFps}
            onChange={(e) => setCreateFps(e.target.value)}
            style={{ width: 44 }}
          />
        </label>
        <button
          type="button"
          data-testid="sprite-create"
          onClick={handleCreate}
        >
          New sprite
        </button>
        <span style={{ opacity: 0.7 }}>
          {doc ? `${doc.width}×${doc.height} @ ${doc.fps} fps` : "Sin sprite"}
        </span>
        {doc?.derived_only && (
          <span
            data-testid="sprite-derived-badge"
            title="Imported from a bare sheet PNG: a flattened derivative, not an authored multilayer source"
            style={{ color: "#ffb84d" }}
          >
            Derived sheet · single-layer (not a multilayer source)
          </span>
        )}
        <button
          type="button"
          data-testid="sprite-close"
          onClick={onClose}
          style={{ marginLeft: "auto" }}
        >
          Close
        </button>
      </div>

      {doc ? (
        <div
          style={{
            display: "flex",
            flex: 1,
            minHeight: 0,
            minWidth: 0,
            overflow: "hidden",
          }}
        >
          <aside
            data-testid="sprite-sidebar"
            style={{
              width: 236,
              flexShrink: 0,
              overflowY: "auto",
              padding: 10,
              borderRight: "1px solid #33334a",
              display: "flex",
              flexDirection: "column",
              gap: 8,
              boxSizing: "border-box",
            }}
          >
            <div style={{ display: "flex", gap: 4, flexWrap: "wrap" }}>
              <button
                type="button"
                data-testid="sprite-tool-brush"
                aria-pressed={tool === "brush"}
                onClick={() => setTool("brush")}
                style={{ fontWeight: tool === "brush" ? 700 : 400 }}
              >
                Brush
              </button>
              <button
                type="button"
                data-testid="sprite-tool-eraser"
                aria-pressed={tool === "eraser"}
                onClick={() => setTool("eraser")}
                style={{ fontWeight: tool === "eraser" ? 700 : 400 }}
              >
                Eraser
              </button>
              <button
                type="button"
                data-testid="sprite-tool-fill"
                aria-pressed={tool === "fill"}
                onClick={() => setTool("fill")}
                style={{ fontWeight: tool === "fill" ? 700 : 400 }}
              >
                Fill
              </button>
              <button
                type="button"
                data-testid="sprite-tool-pick"
                aria-pressed={tool === "pick"}
                onClick={() => setTool("pick")}
                style={{ fontWeight: tool === "pick" ? 700 : 400 }}
                title="Pick a color from the canvas, then paint with it"
              >
                Pick
              </button>
            </div>
            <div
              style={{
                display: "flex",
                gap: 6,
                alignItems: "center",
                flexWrap: "wrap",
              }}
            >
              <input
                data-testid="sprite-color"
                type="color"
                value={colorHex}
                onChange={(e) => setColorHex(e.target.value)}
                aria-label="Paint color"
              />
              <label>
                Brush{" "}
                <select
                  data-testid="sprite-brush-size"
                  value={brushSize}
                  onChange={(e) => setBrushSize(e.target.value)}
                >
                  <option value="1">1</option>
                  <option value="2">2</option>
                  <option value="3">3</option>
                </select>
              </label>
            </div>
            <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
              <label>
                <input
                  data-testid="sprite-sym-h"
                  type="checkbox"
                  checked={mirrorH}
                  onChange={(e) => setMirrorH(e.target.checked)}
                />{" "}
                Mirror H
              </label>
              <label>
                <input
                  data-testid="sprite-sym-v"
                  type="checkbox"
                  checked={mirrorV}
                  onChange={(e) => setMirrorV(e.target.checked)}
                />{" "}
                Mirror V
              </label>
            </div>

            <div>
              <div
                style={{
                  display: "flex",
                  gap: 6,
                  alignItems: "center",
                  justifyContent: "space-between",
                }}
              >
                <span>Layers (top first):</span>
                <button
                  type="button"
                  data-testid="sprite-add-layer"
                  onClick={() =>
                    applyResult(
                      bridgeCall(
                        "sprite_studio_add_layer",
                        safeFrameIndex,
                        `Layer ${currentLayers.length + 1}`,
                      ),
                      "Added layer",
                    )
                  }
                >
                  + Layer
                </button>
              </div>
              {currentLayers
                .map((layer, modelIndex) => ({ layer, modelIndex }))
                .reverse()
                .map(({ layer, modelIndex }) => {
                  const key = `${safeFrameIndex}:${modelIndex}`;
                  const shownOpacity =
                    opacityDraft && opacityDraft.key === key
                      ? opacityDraft.value
                      : layer.opacity;
                  return (
                    <div
                      key={modelIndex}
                      data-testid={`sprite-layer-${modelIndex}`}
                      data-selected={modelIndex === safeLayerIndex}
                      aria-selected={modelIndex === safeLayerIndex}
                      style={{
                        display: "flex",
                        gap: 6,
                        alignItems: "center",
                        marginTop: 4,
                        fontWeight:
                          modelIndex === safeLayerIndex ? "bold" : "normal",
                        cursor: "pointer",
                      }}
                      onClick={() => selectLayer(modelIndex)}
                    >
                      <button
                        type="button"
                        data-testid={`sprite-layer-vis-${modelIndex}`}
                        onClick={(e) => {
                          e.stopPropagation();
                          applyResult(
                            bridgeCall(
                              "sprite_studio_set_layer_visible",
                              safeFrameIndex,
                              modelIndex,
                              !layer.visible,
                            ),
                            "Toggled layer visibility",
                          );
                        }}
                        aria-label={`Toggle visibility of layer ${modelIndex}`}
                      >
                        {layer.visible ? "👁" : "—"}
                      </button>
                      <button
                        type="button"
                        data-testid={`sprite-layer-dup-${modelIndex}`}
                        onClick={(e) => {
                          e.stopPropagation();
                          applyResult(
                            bridgeCall(
                              "sprite_studio_duplicate_layer",
                              safeFrameIndex,
                              modelIndex,
                            ),
                            "Duplicated layer",
                          );
                        }}
                        aria-label={`Duplicate layer ${modelIndex}`}
                        title="Duplicate layer"
                      >
                        Dup
                      </button>
                      <button
                        type="button"
                        data-testid={`sprite-layer-up-${modelIndex}`}
                        disabled={modelIndex >= currentLayers.length - 1}
                        onClick={(e) => {
                          e.stopPropagation();
                          applyResult(
                            bridgeCall(
                              "sprite_studio_move_layer",
                              safeFrameIndex,
                              modelIndex,
                              modelIndex + 1,
                            ),
                            "Moved layer up",
                          );
                        }}
                        aria-label={`Move layer ${modelIndex} up`}
                        title="Move layer up"
                      >
                        ↑
                      </button>
                      <button
                        type="button"
                        data-testid={`sprite-layer-down-${modelIndex}`}
                        disabled={modelIndex === 0}
                        onClick={(e) => {
                          e.stopPropagation();
                          applyResult(
                            bridgeCall(
                              "sprite_studio_move_layer",
                              safeFrameIndex,
                              modelIndex,
                              modelIndex - 1,
                            ),
                            "Moved layer down",
                          );
                        }}
                        aria-label={`Move layer ${modelIndex} down`}
                        title="Move layer down"
                      >
                        ↓
                      </button>
                      <span style={{ minWidth: 52 }}>{layer.name}</span>
                      <input
                        data-testid={`sprite-layer-opacity-${modelIndex}`}
                        type="range"
                        min={0}
                        max={255}
                        step={1}
                        value={shownOpacity}
                        onClick={(e) => e.stopPropagation()}
                        onChange={(e) =>
                          setOpacityDraft({
                            key,
                            value: Number(e.target.value),
                          })
                        }
                        onPointerUp={(e) => {
                          e.stopPropagation();
                          commitOpacity(
                            modelIndex,
                            Number((e.target as HTMLInputElement).value),
                          );
                        }}
                        onKeyUp={(e) =>
                          commitOpacity(
                            modelIndex,
                            Number((e.target as HTMLInputElement).value),
                          )
                        }
                        onBlur={(e) =>
                          commitOpacity(
                            modelIndex,
                            Number((e.target as HTMLInputElement).value),
                          )
                        }
                        aria-label={`Opacity of layer ${modelIndex}`}
                      />
                      <span
                        data-testid={`sprite-layer-opacity-value-${modelIndex}`}
                      >
                        {shownOpacity}
                      </span>
                    </div>
                  );
                })}
            </div>

            {palette.length > 0 && (
              <div style={{ display: "flex", gap: 3, flexWrap: "wrap" }}>
                {palette.map((c, i) => {
                  const hex = `#${c
                    .map((v) => v.toString(16).padStart(2, "0"))
                    .join("")}`;
                  const active = colorHex.toLowerCase() === hex;
                  return (
                    <button
                      key={i}
                      type="button"
                      data-testid={`sprite-palette-${i}`}
                      style={{
                        width: 20,
                        height: 20,
                        background: `rgb(${c[0]},${c[1]},${c[2]})`,
                        border: active
                          ? "2px solid #ffffff"
                          : "1px solid #666",
                      }}
                      onClick={() => {
                        setColorHex(hex);
                        // Choosing a swatch arms the pencil (UI-T05).
                        setTool("brush");
                      }}
                      aria-label={`Palette color ${i}`}
                    />
                  );
                })}
              </div>
            )}

            <div style={{ display: "flex", gap: 4 }}>
              <button
                type="button"
                data-testid="sprite-undo"
                onClick={() => handleUndoRedo("undo")}
              >
                Undo
              </button>
              <button
                type="button"
                data-testid="sprite-redo"
                onClick={() => handleUndoRedo("redo")}
              >
                Redo
              </button>
              <button
                type="button"
                data-testid="sprite-export"
                onClick={handleExport}
              >
                Export
              </button>
            </div>
          </aside>

          <main
            data-testid="sprite-main"
            style={{
              display: "flex",
              flexDirection: "column",
              flex: 1,
              minWidth: 0,
              minHeight: 0,
            }}
          >
            <div
              data-testid="sprite-zoom-bar"
              style={{
                display: "flex",
                gap: 6,
                alignItems: "center",
                padding: "6px 10px",
                flexShrink: 0,
              }}
            >
              <span>Zoom</span>
              <button
                type="button"
                data-testid="sprite-zoom-out"
                disabled={zoomIndex <= 0}
                onClick={() => setZoomIndex((i) => Math.max(0, i - 1))}
                aria-label="Zoom out"
              >
                −
              </button>
              <span data-testid="sprite-zoom-level" data-zoom={zoom}>
                {zoom}×
              </span>
              <button
                type="button"
                data-testid="sprite-zoom-in"
                disabled={zoomIndex >= ZOOM_LEVELS.length - 1}
                onClick={() =>
                  setZoomIndex((i) => Math.min(ZOOM_LEVELS.length - 1, i + 1))
                }
                aria-label="Zoom in"
              >
                +
              </button>
              <button
                type="button"
                data-testid="sprite-zoom-reset"
                onClick={() => setZoomIndex(DEFAULT_ZOOM_INDEX)}
              >
                100%
              </button>
              <span
                data-testid="sprite-current-frame"
                data-frame={safeFrameIndex}
                data-frame-count={frameCount}
              >
                Frame {safeFrameIndex + 1}/{frameCount}
              </span>
            </div>

            <div
              data-testid="sprite-viewport"
              style={{
                flex: 1,
                minHeight: 0,
                minWidth: 0,
                overflow: "auto",
                display: "flex",
                padding: 16,
                boxSizing: "border-box",
              }}
            >
              <div
                data-testid="sprite-canvas"
                ref={canvasRef}
                data-zoom={zoom}
                aria-label="Sprite canvas"
                style={{
                  display: "grid",
                  gridTemplateColumns: `repeat(${doc.width}, ${cellPx}px)`,
                  gridTemplateRows: `repeat(${doc.height}, ${cellPx}px)`,
                  width: doc.width * cellPx,
                  height: doc.height * cellPx,
                  margin: "auto",
                  flexShrink: 0,
                  background: CHECKER_BG,
                  userSelect: "none",
                  touchAction: "none",
                  cursor: "crosshair",
                  outline: "1px solid #4a4a66",
                }}
                onPointerDown={handlePointerDown}
                onPointerMove={handlePointerMove}
                onPointerUp={handlePointerUp}
                onPointerCancel={(e) => cancelStrokeFor(e.pointerId)}
                onLostPointerCapture={(e) => cancelStrokeFor(e.pointerId)}
              >
                {Array.from({ length: doc.height }, (_, y) =>
                  Array.from({ length: doc.width }, (_, x) => {
                    const p =
                      shownFlat &&
                      shownFlat.frame === safeFrameIndex &&
                      shownFlat.width === doc.width
                        ? shownFlat.pixels[y * doc.width + x]
                        : undefined;
                    const bg = p
                      ? `rgba(${p[0]},${p[1]},${p[2]},${p[3] / 255})`
                      : "transparent";
                    return (
                      <div
                        key={`${x}-${y}`}
                        data-testid={`sprite-cell-${x}-${y}`}
                        style={{
                          width: cellPx,
                          height: cellPx,
                          background: bg,
                        }}
                      />
                    );
                  }),
                )}
              </div>
            </div>

            <div
              data-testid="sprite-frame-strip"
              style={{
                display: "flex",
                gap: 6,
                alignItems: "center",
                flexWrap: "wrap",
                padding: "8px 10px",
                borderTop: "1px solid #33334a",
                flexShrink: 0,
              }}
            >
              {doc.frames.map((frame, i) => (
                <button
                  key={i}
                  type="button"
                  data-testid={`sprite-frame-${i}`}
                  data-frame-duration={frame.duration_ms}
                  aria-pressed={i === safeFrameIndex}
                  onClick={() => selectFrame(i)}
                  title={`Frame ${i + 1} — ${frame.duration_ms} ms`}
                  style={{
                    display: "flex",
                    flexDirection: "column",
                    alignItems: "center",
                    gap: 2,
                    padding: 4,
                    border:
                      i === safeFrameIndex
                        ? "2px solid #7aa2f7"
                        : "1px solid #44445a",
                    background: "#232330",
                    color: "inherit",
                    fontSize: 10,
                  }}
                >
                  <canvas
                    ref={(el) => {
                      thumbRefs.current[i] = el;
                    }}
                    width={doc.width}
                    height={doc.height}
                    aria-label={`Frame ${i + 1} thumbnail`}
                    style={{
                      width: 40,
                      height: 40,
                      imageRendering: "pixelated",
                      background: CHECKER_BG,
                      display: "block",
                    }}
                  />
                  <span>{i + 1}</span>
                  <span>{frame.duration_ms}ms</span>
                </button>
              ))}
              <button
                type="button"
                data-testid="sprite-add-frame"
                onClick={handleAddFrame}
              >
                + Frame
              </button>
              <label>
                Duración nuevo{" "}
                <input
                  data-testid="sprite-frame-duration"
                  value={newFrameDurationValue}
                  onChange={(e) => setNewFrameDuration(e.target.value)}
                  style={{ width: 52 }}
                  aria-label="New frame duration ms"
                />
              </label>
              <label>
                Duración actual{" "}
                <input
                  data-testid="sprite-frame-duration-current"
                  value={currentDurationValue}
                  onChange={(e) => setCurrentDuration(e.target.value)}
                  style={{ width: 52 }}
                  aria-label="Current frame duration ms"
                />
              </label>
              <button
                type="button"
                data-testid="sprite-frame-duration-apply"
                onClick={handleApplyDuration}
              >
                Aplicar
              </button>
              <button
                type="button"
                data-testid="sprite-play"
                aria-pressed={playing}
                disabled={frameCount <= 1}
                title={
                  frameCount <= 1
                    ? "Añade un segundo fotograma para reproducir"
                    : "Reproducir a la duración de cada fotograma"
                }
                onClick={() => setPlaying((p) => !p)}
              >
                {playing ? "Stop" : "Play"}
              </button>
              <button
                type="button"
                data-testid="sprite-flip-h"
                onClick={() =>
                  applyResult(
                    bridgeCall(
                      "sprite_studio_flip_frame",
                      safeFrameIndex,
                      false,
                    ),
                    "Flipped frame",
                  )
                }
              >
                Flip H
              </button>
              <button
                type="button"
                data-testid="sprite-send-to-atlas"
                onClick={handleSendToAtlas}
                title="Enviar el fotograma actual al Atlas conservando referencia y revisión de origen"
              >
                Enviar a Atlas
              </button>
            </div>
          </main>
        </div>
      ) : (
        <div
          data-testid="sprite-empty-hint"
          style={{ padding: 24, opacity: 0.8 }}
        >
          No hay sprite en esta escena. Define el tamaño y los FPS y pulsa «New
          sprite».
        </div>
      )}

      {status && (
        <div
          data-testid="sprite-status"
          role="status"
          style={{
            padding: "4px 12px",
            borderTop: "1px solid #33334a",
            flexShrink: 0,
          }}
        >
          {status}
        </div>
      )}

      {pendingCreate && (
        <ConfirmDialog
          title="Reemplazar el sprite actual"
          message="El sprite actual tiene contenido o cambios sin exportar. ¿Descartarlos y crear un sprite nuevo?"
          confirmLabel="Descartar y crear"
          cancelLabel="Cancelar"
          danger
          onConfirm={() => {
            const pending = pendingCreate;
            setPendingCreate(null);
            createNow(pending.w, pending.h, pending.fps);
          }}
          onCancel={() => setPendingCreate(null)}
        />
      )}
    </div>
  );
}
