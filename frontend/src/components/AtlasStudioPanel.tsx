/**
 * AtlasStudioPanel (TASK-220, C14) — human Atlas Studio.
 *
 * Presentation only: frame edits and options are captured as
 * intent (ids, numbers, selections) and sent to the Rust bridges
 * (`atlas_studio_*`), which run the pure `editor-model` packer
 * (MaxRects/Grid, rotation policy, padding/extrusion, POT,
 * multipack, dedup) and commit the next `AtlasStudioState`
 * through `Command::SetAtlasStudioState`, so repack undo/redo
 * ride the document operation log exactly like the Rig Studio.
 * The sheet preview only scales plan rects for display; all
 * packing math stays in Rust.
 *
 * Pixel composition/export lives in the native batch CLI
 * (`editor-scene-cli atlas-pack`), not in this panel.
 */

import { useCallback, useEffect, useState } from "react";
import { getBridgeFn } from "../services/EditorGateway";

interface AtlasSourceView {
  id: string;
  source_size?: { w: number; h: number };
  trim_size?: { w: number; h: number };
}

interface PackedFrameView {
  id: string;
  atlas_index: number;
  atlas_rect: { x: number; y: number; w: number; h: number };
  rotation: string;
  canonical_id: string;
}

interface AtlasSheetView {
  index: number;
  width: number;
  height: number;
  extrude_px: number;
}

interface AtlasPlanView {
  sheets: AtlasSheetView[];
  frames: PackedFrameView[];
  fingerprint: string;
}

interface AtlasOptionsView {
  algorithm: string;
  rotation: string;
  padding: number;
  extrude: number;
  max_width: number;
  max_height: number;
  power_of_two: boolean;
}

interface AtlasState {
  sources: AtlasSourceView[];
  options: AtlasOptionsView;
  plan: AtlasPlanView | null;
  /** Texture-set mode config (TASK-221, C15), when enabled. */
  texture_set?: {
    maps: Array<string | { custom: string }>;
    variants?: Array<{ name: string; scale: number }>;
  } | null;
}

function mapSlug(map: string | { custom: string }): string {
  return typeof map === "string" ? map : `custom_${map.custom}`;
}

function parseResult(raw: unknown): Record<string, any> {
  try {
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    if (parsed && typeof parsed === "object")
      return parsed as Record<string, any>;
  } catch {
    // fall through to the loud error below
  }
  return { ok: false, error: "unparsable atlas studio bridge result" };
}

function bridgeCall(fnName: string, ...args: unknown[]): Record<string, any> {
  const fn = getBridgeFn(fnName);
  if (typeof fn !== "function") {
    return { ok: false, error: `atlas studio bridge unavailable (${fnName})` };
  }
  try {
    return parseResult(fn(...args));
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : String(e) };
  }
}

/** Occupancy recomputed for display from the plan rects. */
function planOccupancy(plan: AtlasPlanView): number {
  const sheetArea = plan.sheets.reduce((sum, s) => sum + s.width * s.height, 0);
  if (sheetArea === 0) return 0;
  const frameArea = plan.frames
    .filter((f) => f.canonical_id === f.id)
    .reduce((sum, f) => sum + f.atlas_rect.w * f.atlas_rect.h, 0);
  return frameArea / sheetArea;
}

export default function AtlasStudioPanel({ onClose }: { onClose: () => void }) {
  const [state, setState] = useState<AtlasState | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [addId, setAddId] = useState("");
  const [addW, setAddW] = useState("32");
  const [addH, setAddH] = useState("32");
  const [algorithm, setAlgorithm] = useState("maxrects");
  const [rotation, setRotation] = useState("only_if_needed");
  const [padding, setPadding] = useState("2");
  const [extrude, setExtrude] = useState("0");
  const [maxWidth, setMaxWidth] = useState("2048");
  const [maxHeight, setMaxHeight] = useState("2048");
  const [powerOfTwo, setPowerOfTwo] = useState(false);
  const [mapColor, setMapColor] = useState(true);
  const [mapNormal, setMapNormal] = useState(true);
  const [mapEmissive, setMapEmissive] = useState(true);
  const [variantsText, setVariantsText] = useState("1x:1");

  const applyResult = useCallback(
    (result: Record<string, any>, okText?: string) => {
      if (!result.ok) {
        setStatus(`Atlas edit failed: ${result.error ?? "unknown error"}`);
        return;
      }
      if ("state" in result) {
        const next = (result.state as AtlasState | null) ?? null;
        setState(next);
        if (next?.texture_set) {
          const slugs = next.texture_set.maps.map(mapSlug);
          setMapColor(slugs.includes("color"));
          setMapNormal(slugs.includes("normal"));
          setMapEmissive(slugs.includes("emissive"));
          setVariantsText(
            (next.texture_set.variants ?? [])
              .map((v) => `${v.name}:${v.scale}`)
              .join(", "),
          );
        }
        if (next?.options) {
          setAlgorithm(next.options.algorithm === "grid" ? "grid" : "maxrects");
          setRotation(next.options.rotation ?? "only_if_needed");
          setPadding(String(next.options.padding ?? 2));
          setExtrude(String(next.options.extrude ?? 0));
          setMaxWidth(String(next.options.max_width ?? 2048));
          setMaxHeight(String(next.options.max_height ?? 2048));
          setPowerOfTwo(Boolean(next.options.power_of_two));
        }
      }
      setStatus(okText ?? "Atlas studio updated");
    },
    [],
  );

  const refresh = useCallback(() => {
    const result = bridgeCall("get_atlas_studio");
    if (result.ok) {
      applyResult(result);
    } else {
      setStatus(`Atlas studio unavailable: ${result.error}`);
    }
  }, [applyResult]);

  useEffect(() => {
    refresh();
  }, [refresh]);

  const handleUndoRedo = (which: "undo" | "redo") => {
    const fn = getBridgeFn(which);
    if (typeof fn !== "function") {
      setStatus(`${which} failed: bridge unavailable`);
      return;
    }
    fn();
    refresh();
    setStatus(which === "undo" ? "Undid atlas edit" : "Redid atlas edit");
  };

  const plan = state?.plan ?? null;
  const sources = state?.sources ?? [];

  return (
    <div
      data-testid="atlas-studio-panel"
      role="region"
      aria-label="Atlas Studio"
      style={{
        position: "fixed",
        right: 12,
        top: 56,
        width: 420,
        maxHeight: "calc(100vh - 72px)",
        overflowY: "auto",
        zIndex: 60,
        background: "var(--panel-bg, #1e1e24)",
        color: "var(--text, #eee)",
        border: "1px solid var(--border, #444)",
        borderRadius: 8,
        padding: 12,
        fontSize: 13,
      }}
    >
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
        }}
      >
        <strong>Atlas Studio</strong>
        <button type="button" onClick={onClose} aria-label="Close Atlas Studio">
          ✕
        </button>
      </div>
      <p style={{ opacity: 0.75 }}>
        Pack frames into atlas sheets (MaxRects/Grid). Repack is an undoable
        document command — Ctrl+Z restores the previous plan.
      </p>

      <h4>Frames ({sources.length})</h4>
      {sources.length === 0 && <p>No frames yet — add one below.</p>}
      <ul style={{ listStyle: "none", padding: 0, margin: 0 }}>
        {sources.map((s) => (
          <li
            key={s.id}
            data-testid={`atlas-source-${s.id}`}
            style={{ display: "flex", justifyContent: "space-between", gap: 8 }}
          >
            <span>
              {s.id} ({s.source_size?.w ?? "?"}×{s.source_size?.h ?? "?"})
            </span>
            <button
              type="button"
              data-testid={`atlas-remove-${s.id}`}
              aria-label={`Remove frame ${s.id}`}
              onClick={() =>
                applyResult(
                  bridgeCall("atlas_studio_remove_source", s.id),
                  `Removed frame ${s.id}`,
                )
              }
            >
              Remove
            </button>
          </li>
        ))}
      </ul>

      <h4>Add frame</h4>
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
        <input
          data-testid="atlas-add-id"
          aria-label="Frame id"
          placeholder="frame id"
          value={addId}
          onChange={(e) => setAddId(e.target.value)}
        />
        <input
          data-testid="atlas-add-w"
          aria-label="Frame width"
          type="number"
          value={addW}
          onChange={(e) => setAddW(e.target.value)}
          style={{ width: 70 }}
        />
        <input
          data-testid="atlas-add-h"
          aria-label="Frame height"
          type="number"
          value={addH}
          onChange={(e) => setAddH(e.target.value)}
          style={{ width: 70 }}
        />
        <button
          type="button"
          data-testid="atlas-add-button"
          onClick={() =>
            applyResult(
              bridgeCall(
                "atlas_studio_add_source",
                addId.trim(),
                Number(addW),
                Number(addH),
              ),
              `Added frame ${addId.trim()}`,
            )
          }
        >
          Add frame
        </button>
      </div>

      <h4>Packing options</h4>
      <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 6 }}>
        <label>
          Algorithm{" "}
          <select
            data-testid="atlas-algorithm"
            aria-label="Packing algorithm"
            value={algorithm}
            onChange={(e) => setAlgorithm(e.target.value)}
          >
            <option value="maxrects">MaxRects</option>
            <option value="grid">Grid</option>
          </select>
        </label>
        <label>
          Rotation{" "}
          <select
            data-testid="atlas-rotation"
            aria-label="Rotation policy"
            value={rotation}
            onChange={(e) => setRotation(e.target.value)}
          >
            <option value="only_if_needed">Only if needed</option>
            <option value="try_both">Try both</option>
            <option value="never">Never</option>
          </select>
        </label>
        <label>
          Padding{" "}
          <input
            data-testid="atlas-padding"
            aria-label="Padding px"
            type="number"
            value={padding}
            onChange={(e) => setPadding(e.target.value)}
            style={{ width: 70 }}
          />
        </label>
        <label>
          Extrude{" "}
          <input
            data-testid="atlas-extrude"
            aria-label="Extrude px"
            type="number"
            value={extrude}
            onChange={(e) => setExtrude(e.target.value)}
            style={{ width: 70 }}
          />
        </label>
        <label>
          Max width{" "}
          <input
            data-testid="atlas-max-width"
            aria-label="Max width px"
            type="number"
            value={maxWidth}
            onChange={(e) => setMaxWidth(e.target.value)}
            style={{ width: 80 }}
          />
        </label>
        <label>
          Max height{" "}
          <input
            data-testid="atlas-max-height"
            aria-label="Max height px"
            type="number"
            value={maxHeight}
            onChange={(e) => setMaxHeight(e.target.value)}
            style={{ width: 80 }}
          />
        </label>
        <label>
          <input
            data-testid="atlas-pot"
            aria-label="Power of two sizes"
            type="checkbox"
            checked={powerOfTwo}
            onChange={(e) => setPowerOfTwo(e.target.checked)}
          />{" "}
          Power-of-two sheets
        </label>
      </div>
      <h4>Texture set</h4>
      <p style={{ opacity: 0.75 }}>
        Treat the frames above as one associated set: a single shared packing
        distributes every declared map identically (variants expand each frame
        at its scale, keeping the pivot). Bitmap occupancy packing is CLI-only —
        it needs pixel masks.
      </p>
      <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
        <label>
          <input
            data-testid="atlas-map-color"
            aria-label="Color map"
            type="checkbox"
            checked={mapColor}
            onChange={(e) => setMapColor(e.target.checked)}
          />{" "}
          Color
        </label>
        <label>
          <input
            data-testid="atlas-map-normal"
            aria-label="Normal map"
            type="checkbox"
            checked={mapNormal}
            onChange={(e) => setMapNormal(e.target.checked)}
          />{" "}
          Normal
        </label>
        <label>
          <input
            data-testid="atlas-map-emissive"
            aria-label="Emissive map"
            type="checkbox"
            checked={mapEmissive}
            onChange={(e) => setMapEmissive(e.target.checked)}
          />{" "}
          Emissive
        </label>
      </div>
      <div style={{ display: "flex", gap: 6, marginTop: 6 }}>
        <input
          data-testid="atlas-variants"
          aria-label="Variants (name:scale, comma separated)"
          placeholder="1x:1, 0.5x:0.5"
          value={variantsText}
          onChange={(e) => setVariantsText(e.target.value)}
          style={{ flex: 1 }}
        />
        <button
          type="button"
          data-testid="atlas-apply-set"
          onClick={() => {
            const slugs = [
              ...(mapColor ? ["color"] : []),
              ...(mapNormal ? ["normal"] : []),
              ...(mapEmissive ? ["emissive"] : []),
            ];
            applyResult(
              bridgeCall(
                "atlas_studio_set_texture_set",
                slugs.join(","),
                variantsText,
              ),
              "Texture set applied — repack to build the shared plan",
            );
          }}
        >
          Apply texture set
        </button>
      </div>
      {state?.texture_set && (
        <>
          <p
            data-testid="atlas-set-summary"
            role="status"
            style={{ marginTop: 6 }}
          >
            Set maps: {state.texture_set.maps.map(mapSlug).join(", ")}
            {(state.texture_set.variants ?? []).length > 0 &&
              ` · variants: ${state.texture_set.variants
                ?.map((v) => `${v.name}:${v.scale}`)
                .join(", ")}`}
          </p>
          <button
            type="button"
            data-testid="atlas-clear-set"
            onClick={() =>
              applyResult(
                bridgeCall("atlas_studio_clear_texture_set"),
                "Texture set cleared — single-atlas mode",
              )
            }
          >
            Clear texture set
          </button>
        </>
      )}
      <div style={{ display: "flex", gap: 6, marginTop: 8 }}>
        <button
          type="button"
          data-testid="atlas-apply-options"
          onClick={() =>
            applyResult(
              bridgeCall(
                "atlas_studio_set_options",
                algorithm,
                rotation,
                Number(padding),
                Number(extrude),
                Number(maxWidth),
                Number(maxHeight),
                powerOfTwo,
              ),
              "Options updated — repack to apply",
            )
          }
        >
          Apply options
        </button>
        <button
          type="button"
          data-testid="atlas-repack"
          onClick={() =>
            applyResult(bridgeCall("atlas_studio_repack"), "Repacked atlas")
          }
        >
          Repack
        </button>
        <button
          type="button"
          data-testid="atlas-clear"
          onClick={() =>
            applyResult(
              bridgeCall("atlas_studio_clear"),
              "Atlas studio cleared",
            )
          }
        >
          Clear
        </button>
        <button
          type="button"
          data-testid="atlas-undo"
          onClick={() => handleUndoRedo("undo")}
        >
          Undo
        </button>
        <button
          type="button"
          data-testid="atlas-redo"
          onClick={() => handleUndoRedo("redo")}
        >
          Redo
        </button>
      </div>
      {status && (
        <p data-testid="atlas-status" role="status" style={{ marginTop: 8 }}>
          {status}
        </p>
      )}

      {plan ? (
        <>
          <h4>Plan</h4>
          <p data-testid="atlas-plan-summary">
            Sheets: {plan.sheets.length} · Occupancy:{" "}
            {(planOccupancy(plan) * 100).toFixed(1)}% · Fingerprint:{" "}
            {plan.fingerprint.slice(0, 12)}…
          </p>
          {plan.sheets.map((sheet) => (
            <div key={sheet.index} data-testid={`atlas-sheet-${sheet.index}`}>
              <p>
                Sheet {sheet.index}: {sheet.width}×{sheet.height} (extrude{" "}
                {sheet.extrude_px}px)
              </p>
              <svg
                viewBox={`0 0 ${sheet.width} ${sheet.height}`}
                width="100%"
                role="img"
                aria-label={`Atlas sheet ${sheet.index} preview`}
                style={{ background: "#111", border: "1px solid #555" }}
              >
                {plan.frames
                  .filter(
                    (f) =>
                      f.atlas_index === sheet.index && f.canonical_id === f.id,
                  )
                  .map((f) => (
                    <rect
                      key={f.id}
                      x={f.atlas_rect.x}
                      y={f.atlas_rect.y}
                      width={f.atlas_rect.w}
                      height={f.atlas_rect.h}
                      fill="rgba(120,180,255,0.45)"
                      stroke="#9cf"
                    >
                      <title>{f.id}</title>
                    </rect>
                  ))}
              </svg>
            </div>
          ))}
          <ul style={{ listStyle: "none", padding: 0, margin: "8px 0 0" }}>
            {plan.frames.map((f) => (
              <li key={f.id} data-testid={`atlas-frame-${f.id}`}>
                {f.id} → ({f.atlas_rect.x}, {f.atlas_rect.y}, {f.atlas_rect.w}×
                {f.atlas_rect.h}) rot={f.rotation}
                {f.canonical_id !== f.id ? ` alias of ${f.canonical_id}` : ""}
              </li>
            ))}
          </ul>
        </>
      ) : (
        <p>
          No plan yet — add frames and press Repack. (Editing frames or options
          clears the stored plan; undo restores it.)
        </p>
      )}
    </div>
  );
}
