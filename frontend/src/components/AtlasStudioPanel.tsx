/**
 * AtlasStudioPanel (TASK-220 C14; full-window review TASK-764) — human
 * Atlas Studio.
 *
 * Presentation only: frame edits and options are captured as
 * intent (ids, numbers, selections) and sent to the Rust bridges
 * (`atlas_studio_*`), which run the pure `editor-model` packer
 * (MaxRects/Grid, rotation policy, padding/extrusion, POT,
 * multipack, dedup) and commit the next `AtlasStudioState`
 * through `Command::SetAtlasStudioState`, so repack undo/redo
 * ride the document operation log exactly like the Rig Studio.
 * The sheet preview only scales plan rects for display; all
 * packing math — and the displayed occupancy — stays in Rust
 * (`occupancy` arrives in the bridge response, never re-derived here).
 *
 * Layout (TASK-764): sources on the left, enlargeable sheets in the
 * centre and packing/texture-set options on the right. Selecting a
 * source highlights its plan rectangle and clicking a rectangle
 * selects its source, with the frame coordinates shown next to the
 * sheets. The panel states when the stored plan is pending a
 * recalculation and when pixels or sheet files are still missing:
 * the GUI state holds geometry only, so sheet PNGs and `plan.json`
 * come from the native batch CLI (`editor-scene-cli atlas-pack`).
 */

import { useCallback, useEffect, useState } from "react";
import { getBridgeFn } from "../services/EditorGateway";

interface AtlasProvenanceView {
  reference: string;
  frame: number;
  revision: string;
}

interface AtlasSourceView {
  id: string;
  source_size?: { w: number; h: number };
  trim_size?: { w: number; h: number };
  // TASK-821: normalized pivot (serde Pivot {x,y}); the guarded
  // repack drafts edit its source-pixel projection.
  pivot?: { x: number; y: number };
  content_hash?: string;
  provenance?: AtlasProvenanceView | null;
}

interface SourceStatusView {
  id: string;
  status: string;
  current_revision?: string;
}

interface PackedFrameView {
  id: string;
  atlas_index: number;
  atlas_rect: { x: number; y: number; w: number; h: number };
  rotation: string;
  canonical_id: string;
  content_hash?: string;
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

/** TASK-821 guarded-repack preview views (mirror the Rust
 * `PieceImpact` / `PieceView` / `AffectedClipImpact` /
 * `UnmappedFrame` serde shapes in `atlas_repack.rs`). */
interface RepackPieceView {
  page: number;
  rect: { x: number; y: number; w: number; h: number };
  pivot_px: [number, number];
}

interface RepackPieceImpactView {
  id: string;
  before: RepackPieceView | null;
  after: RepackPieceView | null;
  moved: boolean;
  resized: boolean;
  pivot_changed: boolean;
  content_changed: boolean;
}

interface RepackAffectedClipView {
  name: string;
  frame_indices: number[];
  removed_frame_indices: number[];
}

interface RepackUnmappedFrameView {
  clip: string;
  frame_index: number;
}

interface RepackPreviewView {
  clip_revision?: string;
  padding: number;
  old_occupancy: number;
  new_occupancy: number;
  uses?: unknown[];
  pieces: RepackPieceImpactView[];
  affected_clips: RepackAffectedClipView[];
  unmapped_frames: RepackUnmappedFrameView[];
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

/** Zoom steps for the centre sheet preview (1 CSS px per sheet px at 1x). */
const ZOOM_STEPS = [1, 2, 4, 8, 16, 32];
const DEFAULT_ZOOM = 4;

function nextZoom(zoom: number): number {
  return (
    ZOOM_STEPS.find((step) => step > zoom) ?? ZOOM_STEPS[ZOOM_STEPS.length - 1]
  );
}

function prevZoom(zoom: number): number {
  return [...ZOOM_STEPS].reverse().find((step) => step < zoom) ?? ZOOM_STEPS[0];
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

function frameCoords(frame: PackedFrameView): string {
  return `hoja ${frame.atlas_index} · (${frame.atlas_rect.x}, ${frame.atlas_rect.y}) ${frame.atlas_rect.w}×${frame.atlas_rect.h} · rot ${frame.rotation}`;
}

const PANE_STYLE: React.CSSProperties = {
  minWidth: 0,
  minHeight: 0,
  overflowY: "auto",
  overflowX: "auto",
  boxSizing: "border-box",
};

export default function AtlasStudioPanel({ onClose }: { onClose: () => void }) {
  const [state, setState] = useState<AtlasState | null>(null);
  /** Occupancy (0..1) of the stored plan, computed by Rust. */
  const [occupancy, setOccupancy] = useState<number | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [selectedSource, setSelectedSource] = useState<string | null>(null);
  const [sourceStatuses, setSourceStatuses] = useState<
    Record<string, SourceStatusView>
  >({});
  const [zoom, setZoom] = useState(DEFAULT_ZOOM);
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
  // TASK-821 (E2-02): guarded-repack drafts. Pivot px drafts are
  // local until Preview/Confirm; nothing publishes from them
  // directly. The Rust service re-validates every candidate.
  const [pivotDraft, setPivotDraft] = useState<
    Record<string, { x: string; y: string }>
  >({});
  const [guardPadding, setGuardPadding] = useState("");
  const [repackPreview, setRepackPreview] = useState<RepackPreviewView | null>(
    null,
  );
  const [repackError, setRepackError] = useState<string | null>(null);

  const applyResult = useCallback(
    (result: Record<string, any>, okText?: string) => {
      if (!result.ok) {
        setStatus(`Atlas edit failed: ${result.error ?? "unknown error"}`);
        return;
      }
      if (Array.isArray(result.source_statuses)) {
        const map: Record<string, SourceStatusView> = {};
        for (const entry of result.source_statuses as SourceStatusView[]) {
          if (entry && typeof entry.id === "string") map[entry.id] = entry;
        }
        setSourceStatuses(map);
      }
      if ("state" in result) {
        const next = (result.state as AtlasState | null) ?? null;
        setState(next);
        setOccupancy(
          typeof result.occupancy === "number" ? result.occupancy : null,
        );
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
      if (okText) setStatus(okText);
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

  const repackErrorText = (result: { error?: unknown }): string => {
    const err: unknown = result.error;
    if (typeof err === "string") return err;
    if (err && typeof err === "object") {
      const e = err as { message?: unknown };
      if (typeof e.message === "string") return e.message;
    }
    return "Guarded repack refused";
  };

  const candidateSourcesJson = (): string =>
    JSON.stringify(
      (state?.sources ?? []).map((s) => {
        const draft = pivotDraft[s.id];
        const size = s.source_size;
        if (!draft || !size) return s;
        return {
          ...s,
          pivot: {
            x: Number(draft.x) / size.w,
            y: Number(draft.y) / size.h,
          },
        };
      }),
    );

  const candidateOptionsJson = (): string =>
    JSON.stringify({
      ...(state?.options ?? {}),
      ...(guardPadding !== "" ? { padding: Number(guardPadding) } : {}),
    });

  const handleGuardPreview = () => {
    setRepackError(null);
    const result = bridgeCall(
      "atlas_studio_repack_preview",
      candidateSourcesJson(),
      candidateOptionsJson(),
    );
    if (result.ok && result.preview) {
      setRepackPreview(result.preview);
      setStatus("Repack preview ready — nothing published yet");
    } else {
      setRepackPreview(null);
      setRepackError(repackErrorText(result));
    }
  };

  const handleGuardConfirm = () => {
    const token = repackPreview?.clip_revision as string | undefined;
    if (!token) return;
    setRepackError(null);
    const result = bridgeCall(
      "atlas_studio_repack_confirm",
      candidateSourcesJson(),
      candidateOptionsJson(),
      token,
    );
    if (result.ok) {
      setRepackPreview(null);
      refresh();
      setStatus("Guarded repack published — clip references remapped");
    } else {
      setRepackPreview(null);
      setRepackError(repackErrorText(result));
      refresh();
    }
  };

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
  const canonicalFrames = plan
    ? plan.frames.filter((f) => f.canonical_id === f.id)
    : [];
  const frameFor = (id: string | null): PackedFrameView | null => {
    if (!id || !plan) return null;
    return plan.frames.find((f) => f.id === id) ?? null;
  };
  const selectedFrame = frameFor(selectedSource);
  const planPending = plan === null && sources.length > 0;
  const framesWithoutPixels = canonicalFrames.filter(
    (f) => !f.content_hash,
  ).length;
  // Texture-set delivery review (TASK-766, AC1/AC3): presentation
  // only — the authoritative validation/packing stays in Rust
  // (`atlas_studio_set_texture_set` + native `atlas-pack-set`).
  // This block surfaces, BEFORE any write is delegated: chosen-map
  // and variant absences, draft-vs-applied differences, logical
  // frames without declared map pixels, and the effective
  // destination of every sheet under the APPLIED set. In web
  // without a host nothing is generated here.
  const draftMapSlugs = [
    ...(mapColor ? ["color"] : []),
    ...(mapNormal ? ["normal"] : []),
    ...(mapEmissive ? ["emissive"] : []),
  ];
  const appliedSet = state?.texture_set ?? null;
  const appliedMapSlugs = appliedSet ? appliedSet.maps.map(mapSlug) : [];
  const appliedVariantEntries = (appliedSet?.variants ?? []).map(
    (v) => `${v.name}:${v.scale}`,
  );
  const variantEntries = variantsText
    .split(",")
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
  const malformedVariants = variantEntries.filter((entry) => {
    const sep = entry.indexOf(":");
    if (sep <= 0) return true;
    const scale = Number(entry.slice(sep + 1));
    return !Number.isFinite(scale) || scale <= 0;
  });
  const setDraftDiffers =
    appliedSet !== null &&
    (draftMapSlugs.join(",") !== appliedMapSlugs.join(",") ||
      variantEntries.join(",") !== appliedVariantEntries.join(","));
  const sourcesWithoutPixels = sources.filter((s) => !s.content_hash);
  const setReviewIssues: string[] = [
    ...(draftMapSlugs.length === 0
      ? ["Ningún mapa elegido — elige al menos uno antes de aplicar."]
      : []),
    ...(malformedVariants.length > 0
      ? [
          `Variantes con formato inválido (esperado nombre:escala): ${malformedVariants.join(", ")}`,
        ]
      : []),
    ...(setDraftDiffers
      ? [
          "Cambios de mapas/variantes sin aplicar — pulsa Apply texture set antes de Repack.",
        ]
      : []),
    ...(sourcesWithoutPixels.length > 0
      ? [
          `${sourcesWithoutPixels.length} frame(s) sin píxeles de mapa declarados (${sourcesWithoutPixels
            .map((s) => s.id)
            .join(
              ", ",
            )}): la entrega nativa los leerá de <salida>/<mapa>/ por frame.`,
        ]
      : []),
  ];
  const applied = state?.options ?? null;
  const draftOptionsDiffer =
    applied !== null &&
    (algorithm !== (applied.algorithm === "grid" ? "grid" : "maxrects") ||
      rotation !== (applied.rotation ?? "only_if_needed") ||
      Number(padding) !== applied.padding ||
      Number(extrude) !== applied.extrude ||
      Number(maxWidth) !== applied.max_width ||
      Number(maxHeight) !== applied.max_height ||
      powerOfTwo !== Boolean(applied.power_of_two));

  return (
    <div
      data-testid="atlas-studio-panel"
      role="region"
      aria-label="Atlas Studio"
      style={{
        display: "flex",
        flexDirection: "column",
        width: "100%",
        height: "100%",
        minWidth: 0,
        minHeight: 0,
        overflow: "hidden",
        boxSizing: "border-box",
        background: "var(--panel-bg, #1e1e24)",
        color: "var(--text, #eee)",
        padding: "10px 14px",
        fontSize: 13,
      }}
    >
      <div
        data-testid="atlas-toolbar"
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "center",
          flexShrink: 0,
          gap: 8,
        }}
      >
        <strong>Atlas Studio</strong>
        <span style={{ opacity: 0.7, fontSize: 12 }}>
          MaxRects/Grid packing in Rust · repack is an undoable document command
        </span>
        <button type="button" onClick={onClose} aria-label="Close Atlas Studio">
          ✕
        </button>
      </div>
      {status && (
        <p
          data-testid="atlas-status"
          role="status"
          style={{ margin: "6px 0 0", flexShrink: 0 }}
        >
          {status}
        </p>
      )}

      <div
        data-testid="atlas-workbench"
        style={{
          display: "grid",
          gridTemplateColumns:
            "minmax(200px, 260px) minmax(0, 1fr) minmax(260px, 340px)",
          gap: 10,
          flex: 1,
          minHeight: 0,
          minWidth: 0,
          marginTop: 8,
          overflow: "hidden",
        }}
      >
        {/* ── Left: sources ─────────────────────────────────────── */}
        <aside
          data-testid="atlas-sources-pane"
          aria-label="Fuentes"
          style={{ ...PANE_STYLE, paddingRight: 4 }}
        >
          <h4 style={{ margin: "0 0 6px" }}>Frames ({sources.length})</h4>
          {sources.length === 0 && (
            <p data-testid="atlas-sources-empty">
              No frames yet — add one below.
            </p>
          )}
          <ul
            data-testid="atlas-source-list"
            style={{ listStyle: "none", padding: 0, margin: 0 }}
          >
            {sources.map((s) => {
              const frame = frameFor(s.id);
              const selected = selectedSource === s.id;
              const prov = s.provenance ?? null;
              const statusEntry = sourceStatuses[s.id];
              const originStatus =
                statusEntry?.status ?? (prov ? "external" : "manual");
              const stale = originStatus === "outdated";
              const removed = originStatus === "origin_removed";
              return (
                <li
                  key={s.id}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: 6,
                    marginBottom: 4,
                  }}
                >
                  <button
                    type="button"
                    data-testid={`atlas-source-${s.id}`}
                    data-origin-status={originStatus}
                    data-stale={stale ? "true" : "false"}
                    aria-pressed={selected}
                    onClick={() => setSelectedSource(s.id)}
                    style={{
                      flex: 1,
                      textAlign: "left",
                      fontWeight: selected ? "bold" : "normal",
                      outline: selected ? "1px solid #ffd166" : undefined,
                    }}
                  >
                    {s.id} ({s.source_size?.w ?? "?"}×{s.source_size?.h ?? "?"})
                    {frame
                      ? ` · hoja ${frame.atlas_index} (${frame.atlas_rect.x}, ${frame.atlas_rect.y})`
                      : ""}
                    {prov && (
                      <span
                        data-testid={`atlas-source-provenance-${s.id}`}
                        style={{ display: "block", fontSize: 10, opacity: 0.8 }}
                      >
                        origen {prov.reference}#{prov.frame} · rev{" "}
                        {prov.revision.slice(0, 12)}… · píxeles{" "}
                        {s.content_hash
                          ? `${s.content_hash.slice(0, 12)}…`
                          : "sin hash"}
                      </span>
                    )}
                    {(stale || removed || originStatus === "current") && (
                      <span
                        data-testid={`atlas-source-status-${s.id}`}
                        data-status={originStatus}
                        style={{
                          display: "block",
                          fontSize: 10,
                          fontWeight: 600,
                          color:
                            stale || removed
                              ? "var(--color-warn, #f5c451)"
                              : "var(--color-ok, #8fd694)",
                        }}
                      >
                        {stale
                          ? "Fuente desactualizada — el origen cambió de revisión"
                          : removed
                            ? "Origen retirado — no se puede refrescar"
                            : "Fuente vigente"}
                      </span>
                    )}
                  </button>
                  <button
                    type="button"
                    data-testid={`atlas-remove-${s.id}`}
                    aria-label={`Remove frame ${s.id}`}
                    onClick={() => {
                      const result = bridgeCall(
                        "atlas_studio_remove_source",
                        s.id,
                      );
                      applyResult(result, `Removed frame ${s.id}`);
                      if (result.ok && selectedSource === s.id) {
                        setSelectedSource(null);
                      }
                    }}
                  >
                    Remove
                  </button>
                  <span
                    data-testid={`atlas-pivot-${s.id}`}
                    style={{ display: "flex", gap: 2, alignItems: "center" }}
                  >
                    <input
                      data-testid={`atlas-pivot-x-${s.id}`}
                      aria-label={`Pivot X px ${s.id}`}
                      type="number"
                      value={
                        pivotDraft[s.id]?.x ??
                        String(
                          Math.round(
                            (s.pivot?.x ?? 0.5) * (s.source_size?.w ?? 0),
                          ),
                        )
                      }
                      onChange={(e) =>
                        setPivotDraft((prev) => ({
                          ...prev,
                          [s.id]: {
                            x: e.target.value,
                            y:
                              prev[s.id]?.y ??
                              String(
                                Math.round(
                                  (s.pivot?.y ?? 0.5) * (s.source_size?.h ?? 0),
                                ),
                              ),
                          },
                        }))
                      }
                      style={{ width: 52 }}
                    />
                    <input
                      data-testid={`atlas-pivot-y-${s.id}`}
                      aria-label={`Pivot Y px ${s.id}`}
                      type="number"
                      value={
                        pivotDraft[s.id]?.y ??
                        String(
                          Math.round(
                            (s.pivot?.y ?? 0.5) * (s.source_size?.h ?? 0),
                          ),
                        )
                      }
                      onChange={(e) =>
                        setPivotDraft((prev) => ({
                          ...prev,
                          [s.id]: {
                            x:
                              prev[s.id]?.x ??
                              String(
                                Math.round(
                                  (s.pivot?.x ?? 0.5) * (s.source_size?.w ?? 0),
                                ),
                              ),
                            y: e.target.value,
                          },
                        }))
                      }
                      style={{ width: 52 }}
                    />
                    <button
                      type="button"
                      data-testid={`atlas-pivot-original-${s.id}`}
                      aria-label={`Restore original pivot ${s.id}`}
                      onClick={() =>
                        setPivotDraft((prev) => {
                          const next = { ...prev };
                          delete next[s.id];
                          return next;
                        })
                      }
                    >
                      Original
                    </button>
                  </span>
                </li>
              );
            })}
          </ul>

          <h4 style={{ margin: "10px 0 6px" }}>Add frame</h4>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            <input
              data-testid="atlas-add-id"
              aria-label="Frame id"
              placeholder="frame id"
              value={addId}
              onChange={(e) => setAddId(e.target.value)}
              style={{ minWidth: 0, flex: "1 1 90px" }}
            />
            <input
              data-testid="atlas-add-w"
              aria-label="Frame width"
              type="number"
              value={addW}
              onChange={(e) => setAddW(e.target.value)}
              style={{ width: 64 }}
            />
            <input
              data-testid="atlas-add-h"
              aria-label="Frame height"
              type="number"
              value={addH}
              onChange={(e) => setAddH(e.target.value)}
              style={{ width: 64 }}
            />
            <button
              type="button"
              data-testid="atlas-add-button"
              onClick={() => {
                const id = addId.trim();
                const result = bridgeCall(
                  "atlas_studio_add_source",
                  id,
                  Number(addW),
                  Number(addH),
                );
                applyResult(result, `Added frame ${id}`);
                if (result.ok) setSelectedSource(id);
              }}
            >
              Add frame
            </button>
          </div>
        </aside>

        {/* ── Centre: plan state, sheets and coordinates ────────── */}
        <section
          data-testid="atlas-sheets-pane"
          aria-label="Hojas del atlas"
          style={PANE_STYLE}
        >
          <p
            data-testid="atlas-plan-state"
            role="status"
            style={{
              margin: "0 0 6px",
              fontWeight: 600,
              color: planPending
                ? "var(--color-warn, #f5c451)"
                : plan
                  ? "var(--color-ok, #8fd694)"
                  : undefined,
            }}
          >
            {planPending
              ? "Plan pendiente de recalcular — pulsa Repack."
              : plan
                ? `Plan vigente — ${plan.sheets.length} hoja(s), ${plan.frames.length} frame(s).`
                : "Sin plan — añade frames y pulsa Repack."}
          </p>
          <section
            data-testid="atlas-delegated-write"
            aria-label="Plan y escritura delegada"
            style={{
              margin: "0 0 6px",
              padding: "6px 8px",
              border: "1px solid #44445a",
              background: "#232330",
              fontSize: 11,
              lineHeight: 1.45,
            }}
          >
            <strong>Plan Rust (cálculo) · escritura delegada al host.</strong>{" "}
            Esta vista calcula el plan (geometría, ocupación y vínculo de
            píxeles/revisión) en Rust y no escribe archivos en disco. La
            escritura de recortes y hojas se delega al host con{" "}
            <code>
              editor-scene-cli sprite-to-atlas --project-dir &lt;proyecto&gt;
              --sprite &lt;sprite.sprite.json&gt; --frame &lt;n&gt;
              --expected-revision &lt;rev&gt; --output-dir
              &lt;proyecto&gt;/atlas-sources
            </code>{" "}
            y <code>editor-scene-cli atlas-pack ...</code>.
            {state?.texture_set && (
              <>
                {" "}
                Conjunto de texturas activo:{" "}
                <code>
                  editor-scene-cli atlas-pack-set --set-dir &lt;conjunto&gt;
                  --output-dir &lt;salida&gt;
                </code>{" "}
                escribe el mismo plan geométrico por mapa (ver revisión previa).
              </>
            )}
          </section>

          {plan ? (
            <>
              <p data-testid="atlas-plan-summary" style={{ margin: "0 0 6px" }}>
                Sheets: {plan.sheets.length} · Occupancy:{" "}
                {occupancy === null ? "—" : `${(occupancy * 100).toFixed(1)}%`}{" "}
                · Fingerprint: {plan.fingerprint.slice(0, 12)}…
              </p>
              <p
                data-testid="atlas-selected-frame"
                style={{ margin: "0 0 6px" }}
              >
                {selectedSource ? (
                  selectedFrame ? (
                    <>
                      <strong>{selectedSource}</strong> →{" "}
                      {frameCoords(selectedFrame)}
                      {selectedFrame.canonical_id !== selectedFrame.id
                        ? ` · alias de ${selectedFrame.canonical_id}`
                        : ""}
                    </>
                  ) : (
                    <>
                      <strong>{selectedSource}</strong> — sin colocar (el plan
                      no cubre esta fuente)
                    </>
                  )
                ) : (
                  "Sin selección — pulsa una fuente o un rectángulo de la hoja."
                )}
              </p>
              <div
                data-testid="atlas-zoom-controls"
                style={{
                  display: "flex",
                  alignItems: "center",
                  gap: 6,
                  marginBottom: 6,
                }}
              >
                <button
                  type="button"
                  data-testid="atlas-zoom-out"
                  aria-label="Reducir hojas"
                  onClick={() => setZoom((z) => prevZoom(z))}
                >
                  −
                </button>
                <span data-testid="atlas-zoom-level">
                  {Math.round(zoom * 100)}%
                </span>
                <button
                  type="button"
                  data-testid="atlas-zoom-in"
                  aria-label="Ampliar hojas"
                  onClick={() => setZoom((z) => nextZoom(z))}
                >
                  +
                </button>
                <button
                  type="button"
                  data-testid="atlas-zoom-reset"
                  aria-label="Restablecer zoom"
                  onClick={() => setZoom(DEFAULT_ZOOM)}
                >
                  {Math.round(DEFAULT_ZOOM * 100)}%
                </button>
              </div>
              {plan.sheets.map((sheet) => (
                <div
                  key={sheet.index}
                  data-testid={`atlas-sheet-${sheet.index}`}
                  style={{ marginBottom: 10 }}
                >
                  <p style={{ margin: "0 0 4px" }}>
                    Sheet {sheet.index}: {sheet.width}×{sheet.height} (extrude{" "}
                    {sheet.extrude_px}px) · zoom {Math.round(zoom * 100)}%
                  </p>
                  <div style={{ overflow: "auto", maxWidth: "100%" }}>
                    <svg
                      data-testid={`atlas-sheet-svg-${sheet.index}`}
                      viewBox={`0 0 ${sheet.width} ${sheet.height}`}
                      width={Math.round(sheet.width * zoom)}
                      height={Math.round(sheet.height * zoom)}
                      role="img"
                      aria-label={`Atlas sheet ${sheet.index} preview`}
                      style={{
                        background: "#111",
                        border: "1px solid #555",
                        display: "block",
                      }}
                    >
                      {canonicalFrames
                        .filter((f) => f.atlas_index === sheet.index)
                        .map((f) => {
                          const selected =
                            selectedSource === f.id ||
                            selectedSource === f.canonical_id;
                          return (
                            <rect
                              key={f.id}
                              data-testid={`atlas-rect-${f.id}`}
                              data-selected={selected ? "true" : "false"}
                              x={f.atlas_rect.x}
                              y={f.atlas_rect.y}
                              width={f.atlas_rect.w}
                              height={f.atlas_rect.h}
                              fill={
                                selected
                                  ? "rgba(255,196,80,0.85)"
                                  : "rgba(120,180,255,0.45)"
                              }
                              stroke={selected ? "#ffd166" : "#9cf"}
                              strokeWidth={selected ? 1 : 0.5}
                              style={{ cursor: "pointer" }}
                              onClick={() => setSelectedSource(f.id)}
                            >
                              <title>{f.id}</title>
                            </rect>
                          );
                        })}
                    </svg>
                  </div>
                </div>
              ))}
              <p
                data-testid="atlas-plan-missing"
                style={{ margin: "0 0 6px", opacity: 0.85 }}
              >
                {framesWithoutPixels === 0
                  ? `Píxeles: los ${canonicalFrames.length} frame(s) declaran imagen fuente (content_hash presente).`
                  : `Píxeles: ${framesWithoutPixels} de ${canonicalFrames.length} frame(s) sin imagen fuente (content_hash vacío).`}{" "}
                Archivos de hoja: {plan.sheets.length} sheet(s) sin PNG
                referenciado — esta vista solo dibuja geometría; ejecuta
                editor-scene-cli atlas-pack --input-dir &lt;pngs&gt;
                --output-dir &lt;salida&gt; para escribir atlas_&lt;n&gt;.png y
                plan.json.
              </p>
              <h4 style={{ margin: "8px 0 4px" }}>Plan frames</h4>
              <ul
                data-testid="atlas-plan-frames"
                style={{ listStyle: "none", padding: 0, margin: 0 }}
              >
                {plan.frames.map((f) => (
                  <li key={f.id} data-testid={`atlas-frame-${f.id}`}>
                    <button
                      type="button"
                      aria-pressed={selectedSource === f.id}
                      onClick={() => setSelectedSource(f.id)}
                      style={{
                        textAlign: "left",
                        fontWeight: selectedSource === f.id ? "bold" : "normal",
                      }}
                    >
                      {f.id} → ({f.atlas_rect.x}, {f.atlas_rect.y},{" "}
                      {f.atlas_rect.w}×{f.atlas_rect.h}) hoja {f.atlas_index}{" "}
                      rot={f.rotation}
                      {f.canonical_id !== f.id
                        ? ` alias of ${f.canonical_id}`
                        : ""}
                    </button>
                  </li>
                ))}
              </ul>
            </>
          ) : (
            <p data-testid="atlas-plan-empty">
              No plan yet — add frames and press Repack. (Editing frames or
              options clears the stored plan; undo restores it.)
            </p>
          )}
        </section>

        {/* ── Right: options, texture set and actions ───────────── */}
        <aside
          data-testid="atlas-options-pane"
          aria-label="Opciones de empaquetado"
          style={{ ...PANE_STYLE, paddingRight: 4 }}
        >
          <h4 style={{ margin: "0 0 6px" }}>Packing options</h4>
          <div
            style={{
              display: "grid",
              gridTemplateColumns: "repeat(auto-fit, minmax(110px, 1fr))",
              gap: 6,
            }}
          >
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
                style={{ width: 64 }}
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
                style={{ width: 64 }}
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
                style={{ width: 72 }}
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
                style={{ width: 72 }}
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
          {draftOptionsDiffer && (
            <p
              data-testid="atlas-draft-options"
              style={{ margin: "6px 0 0", color: "var(--color-warn, #f5c451)" }}
            >
              Opciones del formulario sin aplicar — pulsa Apply options antes de
              Repack.
            </p>
          )}
          <div
            style={{ display: "flex", gap: 6, marginTop: 8, flexWrap: "wrap" }}
          >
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
              onClick={() => {
                const result = bridgeCall("atlas_studio_clear");
                applyResult(result, "Atlas studio cleared");
                if (result.ok) setSelectedSource(null);
              }}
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

          <h4 style={{ margin: "12px 0 6px" }}>Guarded repack (clip-safe)</h4>
          <p style={{ opacity: 0.75, margin: "0 0 6px" }}>
            Preview shows trim, padding, page, uses and affected clips before
            anything is published. Confirming remaps clip frame rects by piece
            identity; a clip edited since the preview refuses with a conflict
            instead of a blind overwrite.
          </p>
          <label style={{ display: "block", marginBottom: 6 }}>
            Padding{" "}
            <select
              data-testid="atlas-guard-padding"
              aria-label="Guarded repack padding"
              value={guardPadding}
              onChange={(e) => setGuardPadding(e.target.value)}
            >
              <option value="">stored</option>
              <option value="0">0</option>
              <option value="2">2</option>
              <option value="5">5</option>
            </select>
          </label>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            <button
              type="button"
              data-testid="atlas-repack-preview"
              onClick={handleGuardPreview}
            >
              Preview repack impact
            </button>
            <button
              type="button"
              data-testid="atlas-repack-confirm"
              disabled={!repackPreview?.clip_revision}
              onClick={handleGuardConfirm}
            >
              Confirm repack
            </button>
          </div>
          {repackError && (
            <p
              data-testid="atlas-repack-error"
              role="alert"
              style={{ margin: "6px 0 0", color: "var(--color-warn, #f5c451)" }}
            >
              {repackError}
            </p>
          )}
          {repackPreview && (
            <div
              data-testid="atlas-repack-impact"
              style={{ marginTop: 8, fontSize: 12 }}
            >
              <p style={{ margin: "0 0 4px" }}>
                Padding {repackPreview.padding} px · occupancy{" "}
                {Number(repackPreview.old_occupancy ?? 0).toFixed(3)} →{" "}
                {Number(repackPreview.new_occupancy ?? 0).toFixed(3)} · uses{" "}
                {(repackPreview.uses ?? []).length}
              </p>
              <ul style={{ listStyle: "none", padding: 0, margin: 0 }}>
                {(repackPreview.pieces ?? []).map((p) => {
                  const fmtRect = (v: RepackPieceView | null) =>
                    v?.rect
                      ? `(${v.rect.x}, ${v.rect.y}) ${v.rect.w}×${v.rect.h}`
                      : "—";
                  const fmtPivot = (v: RepackPieceView | null) =>
                    v?.pivot_px
                      ? `${Math.round(v.pivot_px[0])},${Math.round(v.pivot_px[1])}`
                      : "—";
                  const flags = [
                    p.moved ? "movida" : null,
                    p.resized ? "recorte" : null,
                    p.pivot_changed ? "pivote" : null,
                    p.content_changed ? "píxeles" : null,
                  ]
                    .filter(Boolean)
                    .join(", ");
                  return (
                    <li
                      key={p.id}
                      data-testid={`atlas-repack-piece-${p.id}`}
                      style={{ marginBottom: 2 }}
                    >
                      {p.id}: hoja {p.before?.page ?? "—"} →{" "}
                      {p.after?.page ?? "—"} · rect {fmtRect(p.before)} →{" "}
                      {fmtRect(p.after)} · pivote px {fmtPivot(p.before)} →{" "}
                      {fmtPivot(p.after)}
                      {flags ? ` · ${flags}` : ""}
                    </li>
                  );
                })}
              </ul>
              {(repackPreview.affected_clips ?? []).map((c) => (
                <p
                  key={c.name}
                  data-testid={`atlas-repack-clip-${c.name}`}
                  style={{ margin: "4px 0 0" }}
                >
                  Clip {c.name}: fotogramas {(c.frame_indices ?? []).join(", ")}
                  {(c.removed_frame_indices ?? []).length > 0
                    ? ` · retiradas: ${(c.removed_frame_indices ?? []).join(", ")}`
                    : ""}
                </p>
              ))}
              {(repackPreview.unmapped_frames ?? []).length > 0 && (
                <p
                  data-testid="atlas-repack-unmapped"
                  style={{ margin: "4px 0 0" }}
                >
                  Sin mapear:{" "}
                  {(repackPreview.unmapped_frames ?? [])
                    .map((f) => `${f.clip}#${f.frame_index}`)
                    .join(", ")}
                </p>
              )}
            </div>
          )}

          <h4 style={{ margin: "12px 0 6px" }}>Texture set</h4>
          <p style={{ opacity: 0.75, margin: "0 0 6px" }}>
            Treat the frames above as one associated set: a single shared
            packing distributes every declared map identically (variants expand
            each frame at its scale, keeping the pivot). Bitmap occupancy
            packing is CLI-only — it needs pixel masks.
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
              style={{ flex: 1, minWidth: 0 }}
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
          <section
            data-testid="atlas-set-delivery-review"
            aria-label="Revisión previa de la entrega del conjunto"
            style={{
              marginTop: 10,
              padding: "6px 8px",
              border: "1px solid #44445a",
              background: "#232330",
              fontSize: 11,
              lineHeight: 1.45,
            }}
          >
            <strong>Revisión previa (antes de escribir)</strong>
            {setReviewIssues.length > 0 ? (
              <ul
                data-testid="atlas-set-review-issues"
                style={{ margin: "4px 0", paddingLeft: 16 }}
              >
                {draftMapSlugs.length === 0 && (
                  <li data-testid="atlas-set-review-no-maps">
                    Ningún mapa elegido — elige al menos uno antes de aplicar.
                  </li>
                )}
                {malformedVariants.length > 0 && (
                  <li data-testid="atlas-set-review-malformed-variants">
                    Variantes con formato inválido (esperado nombre:escala):{" "}
                    {malformedVariants.join(", ")}
                  </li>
                )}
                {setDraftDiffers && (
                  <li data-testid="atlas-set-review-draft-differs">
                    Cambios de mapas/variantes sin aplicar — pulsa Apply texture
                    set antes de Repack.
                  </li>
                )}
                {sourcesWithoutPixels.length > 0 && (
                  <li data-testid="atlas-set-review-missing-pixels">
                    {sourcesWithoutPixels.length} frame(s) sin píxeles de mapa
                    declarados (
                    {sourcesWithoutPixels.map((s) => s.id).join(", ")}): la
                    entrega nativa los leerá de &lt;salida&gt;/&lt;mapa&gt;/ por
                    frame.
                  </li>
                )}
              </ul>
            ) : (
              <p data-testid="atlas-set-review-ok" style={{ margin: "4px 0" }}>
                Sin ausencias: mapas y variantes elegidos, píxeles declarados
                para cada frame.
              </p>
            )}
            {variantEntries.length === 0 && (
              <p
                data-testid="atlas-set-review-base-only"
                style={{ margin: "4px 0" }}
              >
                Sin variantes declaradas: solo se expanden los frames base.
              </p>
            )}
            {appliedSet && plan ? (
              <div data-testid="atlas-set-destinations">
                <strong>Destino efectivo por hoja (conjunto aplicado):</strong>
                <ul style={{ margin: "4px 0", paddingLeft: 16 }}>
                  {plan.sheets.map((sheet) =>
                    appliedMapSlugs.map((slug) => (
                      <li
                        key={`${sheet.index}-${slug}`}
                        data-testid={`atlas-set-sheet-destination-${sheet.index}-${slug}`}
                      >
                        hoja {sheet.index} → {slug}/atlas_{sheet.index}.png (
                        {sheet.width}×{sheet.height})
                      </li>
                    )),
                  )}
                  <li data-testid="atlas-set-plan-destination">
                    manifiesto → plan.json (raíz de salida)
                  </li>
                </ul>
              </div>
            ) : appliedSet ? (
              <p data-testid="atlas-set-destinations-pending">
                Destinos por hoja pendientes: el conjunto está aplicado pero aún
                no hay plan — pulsa Repack para fijarlos.
              </p>
            ) : null}
            <p data-testid="atlas-set-nohost-note" style={{ margin: "4px 0" }}>
              En web sin host no se genera ningún archivo: esta vista solo
              calcula el plan en Rust. La escritura efectiva la hace el host con{" "}
              <code>
                editor-scene-cli atlas-pack-set --set-dir &lt;conjunto&gt;
                --output-dir &lt;salida&gt;
              </code>{" "}
              (o --map slug=dir por mapa), que escribe plan.json y
              &lt;mapa&gt;/atlas_&lt;n&gt;.png por hoja bajo el mismo plan
              geométrico.
            </p>
          </section>
        </aside>
      </div>
    </div>
  );
}
