/**
 * SpriteStudioPanel (TASK-222, C16) — human Sprite Studio.
 *
 * Presentation only: every pixel operation (paint, erase, fill,
 * symmetry mirroring, layer/frame edits, flattening for display)
 * runs in Rust through the `sprite_studio_*` bridges and commits
 * through `Command::SetSpriteStudioState`, so undo/redo ride the
 * document operation log exactly like the Rig/Atlas studios.
 * React captures intent (coordinates, colors, tool choices) and
 * renders the Rust-flattened frame; it never computes pixels.
 * Export downloads the Rust-authored sidecar document verbatim.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import { getBridgeFn } from "../services/EditorGateway";

type Tool = "brush" | "eraser" | "fill";

interface LayerView {
  name: string;
  visible: boolean;
  opacity: number;
  pixels: Array<[number, number, number, number]>;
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
}

interface SpriteState {
  document: SpriteDocumentView;
}

interface FlatView {
  width: number;
  height: number;
  pixels: Array<[number, number, number, number]>;
}

function parseResult(raw: unknown): Record<string, any> {
  try {
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    if (parsed && typeof parsed === "object")
      return parsed as Record<string, any>;
  } catch {
    // fall through to the loud error below
  }
  return { ok: false, error: "unparsable sprite studio bridge result" };
}

function bridgeCall(fnName: string, ...args: unknown[]): Record<string, any> {
  const fn = getBridgeFn(fnName);
  if (typeof fn !== "function") {
    return { ok: false, error: `sprite studio bridge unavailable (${fnName})` };
  }
  try {
    return parseResult(fn(...args));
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

const CELL_PX = 22;

export default function SpriteStudioPanel({
  onClose,
}: {
  onClose: () => void;
}) {
  const [state, setState] = useState<SpriteState | null>(null);
  const [flat, setFlat] = useState<FlatView | null>(null);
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
  const [frameDuration, setFrameDuration] = useState("100");
  const paintingRef = useRef(false);

  const doc = state?.document ?? null;
  const frameCount = doc?.frames.length ?? 0;

  const refresh = useCallback(() => {
    const result = bridgeCall("get_sprite_studio");
    const next: SpriteState | null = result.state ?? null;
    setState(next);
    if (next) {
      const clamped = Math.min(
        frameIndex,
        Math.max(0, next.document.frames.length - 1),
      );
      const flatResult = bridgeCall("sprite_studio_flatten", clamped);
      if (flatResult.ok) {
        setFlat({
          width: flatResult.width,
          height: flatResult.height,
          pixels: flatResult.pixels,
        });
      } else {
        setFlat(null);
      }
    } else {
      setFlat(null);
    }
  }, [frameIndex]);

  useEffect(() => {
    refresh();
  }, [refresh]);

  // Playback: advance the displayed frame; pixels come from Rust.
  // TASK-340 audit: this 200 ms tick only advances the local frame
  // index (it never reads the bridge); pixel fetches happen per NEW
  // frame in the frameIndex effect — playback, not state polling.
  useEffect(() => {
    if (!playing || frameCount <= 1) return undefined;
    const id = window.setInterval(() => {
      setFrameIndex((prev) => (prev + 1) % frameCount);
    }, 200);
    return () => window.clearInterval(id);
  }, [playing, frameCount]);

  const applyResult = useCallback(
    (result: Record<string, any>, okMsg: string) => {
      if (result.ok) {
        setStatus(okMsg);
        refresh();
      } else {
        setStatus(`Sprite studio unavailable: ${result.error}`);
      }
    },
    [refresh],
  );

  const handleCreate = () => {
    const w = parseInt(createW, 10) || 8;
    const h = parseInt(createH, 10) || 8;
    const fps = parseInt(createFps, 10) || 12;
    setFrameIndex(0);
    setLayerIndex(0);
    applyResult(
      bridgeCall("sprite_studio_create", w, h, fps),
      `Created ${w}x${h} sprite`,
    );
  };

  const paintAt = useCallback(
    (x: number, y: number) => {
      if (!doc) return;
      const size = parseInt(brushSize, 10) || 1;
      const [r, g, b] = hexToRgb(colorHex);
      let result: Record<string, any>;
      if (tool === "eraser") {
        result = bridgeCall(
          "sprite_studio_erase",
          frameIndex,
          layerIndex,
          x,
          y,
          size,
          "square",
          mirrorH,
          mirrorV,
        );
      } else if (tool === "fill") {
        result = bridgeCall(
          "sprite_studio_fill",
          frameIndex,
          layerIndex,
          x,
          y,
          r,
          g,
          b,
          255,
          0,
        );
      } else {
        result = bridgeCall(
          "sprite_studio_paint",
          frameIndex,
          layerIndex,
          x,
          y,
          r,
          g,
          b,
          255,
          size,
          "square",
          mirrorH,
          mirrorV,
        );
      }
      if (result.ok) {
        setStatus(null);
        refresh();
      } else {
        setStatus(`Sprite studio unavailable: ${result.error}`);
      }
    },
    [
      doc,
      brushSize,
      colorHex,
      tool,
      frameIndex,
      layerIndex,
      mirrorH,
      mirrorV,
      refresh,
    ],
  );

  const handleUndoRedo = (which: "undo" | "redo") => {
    const fn = getBridgeFn(which);
    if (typeof fn !== "function") {
      setStatus(`${which} failed: bridge unavailable`);
      return;
    }
    fn();
    refresh();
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
    setStatus("Exported sprite sidecar JSON");
  };

  const currentFrame = doc
    ? doc.frames[Math.min(frameIndex, doc.frames.length - 1)]
    : null;
  const currentLayers = currentFrame?.layers ?? [];

  return (
    <div
      data-testid="sprite-studio-panel"
      role="region"
      aria-label="Sprite Studio"
      style={{
        position: "fixed",
        right: 12,
        top: 64,
        width: 420,
        maxHeight: "calc(100vh - 140px)",
        overflowY: "auto",
        background: "#1e1e28",
        color: "#e8e8f0",
        border: "1px solid #44445c",
        borderRadius: 8,
        padding: 12,
        zIndex: 60,
        fontSize: 12,
      }}
    >
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
        }}
      >
        <strong>Sprite Studio</strong>
        <button data-testid="sprite-close" onClick={onClose}>
          Close
        </button>
      </div>

      <div
        style={{
          marginTop: 8,
          display: "flex",
          gap: 4,
          flexWrap: "wrap",
          alignItems: "center",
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
        <button data-testid="sprite-create" onClick={handleCreate}>
          New sprite
        </button>
      </div>

      {doc && (
        <>
          <div
            style={{
              marginTop: 8,
              display: "flex",
              gap: 4,
              flexWrap: "wrap",
              alignItems: "center",
            }}
          >
            <button
              data-testid="sprite-tool-brush"
              onClick={() => setTool("brush")}
            >
              Brush
            </button>
            <button
              data-testid="sprite-tool-eraser"
              onClick={() => setTool("eraser")}
            >
              Eraser
            </button>
            <button
              data-testid="sprite-tool-fill"
              onClick={() => setTool("fill")}
            >
              Fill
            </button>
            <input
              data-testid="sprite-color"
              type="color"
              value={colorHex}
              onChange={(e) => setColorHex(e.target.value)}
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

          <div
            data-testid="sprite-canvas"
            style={{
              marginTop: 8,
              display: "grid",
              gridTemplateColumns: `repeat(${doc.width}, ${CELL_PX}px)`,
              width: doc.width * CELL_PX,
              background:
                "repeating-conic-gradient(#3a3a4a 0% 25%, #2c2c3a 0% 50%) 0 0 / 16px 16px",
              userSelect: "none",
            }}
            onMouseLeave={() => {
              paintingRef.current = false;
            }}
          >
            {Array.from({ length: doc.height }, (_, y) =>
              Array.from({ length: doc.width }, (_, x) => {
                const p = flat?.pixels[y * doc.width + x];
                const bg = p
                  ? `rgba(${p[0]},${p[1]},${p[2]},${p[3] / 255})`
                  : "transparent";
                return (
                  <div
                    key={`${x}-${y}`}
                    data-testid={`sprite-cell-${x}-${y}`}
                    style={{ width: CELL_PX, height: CELL_PX, background: bg }}
                    onMouseDown={(e) => {
                      e.preventDefault();
                      paintingRef.current = true;
                      paintAt(x, y);
                    }}
                    onMouseEnter={() => {
                      if (paintingRef.current) paintAt(x, y);
                    }}
                    onMouseUp={() => {
                      paintingRef.current = false;
                    }}
                  />
                );
              }),
            )}
          </div>

          <div style={{ marginTop: 8 }}>
            <div
              style={{
                display: "flex",
                gap: 4,
                flexWrap: "wrap",
                alignItems: "center",
              }}
            >
              <span>Frames:</span>
              {doc.frames.map((_, i) => (
                <button
                  key={i}
                  data-testid={`sprite-frame-${i}`}
                  onClick={() => setFrameIndex(i)}
                  style={{ fontWeight: i === frameIndex ? "bold" : "normal" }}
                >
                  {i + 1}
                </button>
              ))}
              <input
                data-testid="sprite-frame-duration"
                value={frameDuration}
                onChange={(e) => setFrameDuration(e.target.value)}
                style={{ width: 52 }}
                aria-label="New frame duration ms"
              />
              <button
                data-testid="sprite-add-frame"
                onClick={() =>
                  applyResult(
                    bridgeCall(
                      "sprite_studio_add_frame",
                      parseInt(frameDuration, 10) || 100,
                    ),
                    "Added frame",
                  )
                }
              >
                + Frame
              </button>
              <button
                data-testid="sprite-play"
                onClick={() => setPlaying((p) => !p)}
              >
                {playing ? "Stop" : "Play"}
              </button>
              <button
                data-testid="sprite-flip-h"
                onClick={() =>
                  applyResult(
                    bridgeCall("sprite_studio_flip_frame", frameIndex, false),
                    "Flipped frame",
                  )
                }
              >
                Flip H
              </button>
            </div>
          </div>

          <div style={{ marginTop: 8 }}>
            <div style={{ display: "flex", gap: 4, alignItems: "center" }}>
              <span>Layers (top first):</span>
              <button
                data-testid="sprite-add-layer"
                onClick={() =>
                  applyResult(
                    bridgeCall(
                      "sprite_studio_add_layer",
                      frameIndex,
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
              .map(({ layer, modelIndex }) => (
                <div
                  key={modelIndex}
                  data-testid={`sprite-layer-${modelIndex}`}
                  style={{
                    display: "flex",
                    gap: 6,
                    alignItems: "center",
                    marginTop: 4,
                    fontWeight: modelIndex === layerIndex ? "bold" : "normal",
                  }}
                  onClick={() => setLayerIndex(modelIndex)}
                >
                  <button
                    data-testid={`sprite-layer-vis-${modelIndex}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      applyResult(
                        bridgeCall(
                          "sprite_studio_set_layer_visible",
                          frameIndex,
                          modelIndex,
                          !layer.visible,
                        ),
                        "Toggled layer visibility",
                      );
                    }}
                  >
                    {layer.visible ? "👁" : "—"}
                  </button>
                  <span>{layer.name}</span>
                  <input
                    data-testid={`sprite-layer-opacity-${modelIndex}`}
                    type="range"
                    min={0}
                    max={255}
                    defaultValue={layer.opacity}
                    onClick={(e) => e.stopPropagation()}
                    onMouseUp={(e) => {
                      const v = parseInt(
                        (e.target as HTMLInputElement).value,
                        10,
                      );
                      applyResult(
                        bridgeCall(
                          "sprite_studio_set_layer_opacity",
                          frameIndex,
                          modelIndex,
                          v,
                        ),
                        "Set layer opacity",
                      );
                    }}
                    aria-label={`Opacity of layer ${modelIndex}`}
                  />
                </div>
              ))}
          </div>

          {(doc.palette ?? []).length > 0 && (
            <div
              style={{
                marginTop: 8,
                display: "flex",
                gap: 3,
                flexWrap: "wrap",
              }}
            >
              {(doc.palette ?? []).map((c, i) => (
                <button
                  key={i}
                  data-testid={`sprite-palette-${i}`}
                  style={{
                    width: 20,
                    height: 20,
                    background: `rgb(${c[0]},${c[1]},${c[2]})`,
                    border: "1px solid #666",
                  }}
                  onClick={() =>
                    setColorHex(
                      `#${c.map((v) => v.toString(16).padStart(2, "0")).join("")}`,
                    )
                  }
                  aria-label={`Palette color ${i}`}
                />
              ))}
            </div>
          )}

          <div style={{ marginTop: 10, display: "flex", gap: 4 }}>
            <button
              data-testid="sprite-undo"
              onClick={() => handleUndoRedo("undo")}
            >
              Undo
            </button>
            <button
              data-testid="sprite-redo"
              onClick={() => handleUndoRedo("redo")}
            >
              Redo
            </button>
            <button data-testid="sprite-export" onClick={handleExport}>
              Export
            </button>
          </div>
        </>
      )}

      {status && (
        <div data-testid="sprite-status" style={{ marginTop: 8 }}>
          {status}
        </div>
      )}
    </div>
  );
}
