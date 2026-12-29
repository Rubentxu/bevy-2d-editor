/**
 * PhysicsStudioPanel (TASK-772) — full-window Colisiones studio over
 * the shared StudioWindow route.
 *
 * Presentation only: every geometry decision runs in Rust through the
 * `physics_studio_*` bridge (editor-model `physics`): alpha tracing
 * (the model performs the single y-down -> y-up flip), baking
 * (simplification + convex decomposition), the atomic vertex move
 * (edit + rebake committed as ONE `SetPhysicsStudioState`, so a drag
 * is one undoable operation) and the three-layer overlay. This panel
 * captures intent (sprite entity, tolerance, the dragged vertex) and
 * renders what Rust returns.
 *
 * Coordinate rule (TASK-772 AC2): the ONLY y-down <-> y-up conversion
 * in the GUI lives in `toScreen`/`fromScreen` below, together with the
 * sprite anchor/scale placement read from the bridge entity list.
 * Every point crossing the bridge is model y-up source units; on
 * reopen the same stored anchor/scale/collider reproduce the same
 * placement (TASK-772 AC3). An invalid drag is refused by Rust with
 * the vertex named; the panel drops its local preview and keeps the
 * last valid overlay. Rigid-body simulation is out of scope and is
 * never claimed here (TASK-772 AC3).
 */

import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { getBridgeFn } from "../services/EditorGateway";
import { useAssetFiles } from "../hooks/useAssetFiles";
import { readAssetFileBytesShared } from "../services/asset-files-store";

interface Pt {
  x: number;
  y: number;
}

interface SpriteEntityView {
  id: string;
  name: string;
  asset: string;
  anchor: string;
  anchor_offset: [number, number];
  scale: [number, number];
}

interface ColliderSummaryView {
  id: string;
  owner_entity: string | null;
  role: string;
  source_kind: string;
  bake_hash: string;
  is_stale: boolean;
  area: number;
  bake_options?: {
    simplify_tolerance?: number | null;
    decompose_convex?: boolean;
  } | null;
}

interface OverlayView {
  contour: Pt[][];
  simplified: Pt[][];
  pieces: { points: Pt[] }[];
}

interface BridgeResult {
  ok: boolean;
  error?:
    | string
    | {
        code?: string;
        message?: string;
        collider?: string;
        contour?: number;
        vertex?: number;
        reason?: string;
      };
  colliders?: ColliderSummaryView[];
  entities?: SpriteEntityView[];
  collider?: ColliderSummaryView;
  overlay?: OverlayView;
}

function errorMessage(error: BridgeResult["error"]): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object") {
    return error.message ?? error.code ?? "physics studio bridge error";
  }
  return "physics studio bridge error";
}

function parseResult(raw: unknown): BridgeResult {
  try {
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    if (parsed && typeof parsed === "object") return parsed as BridgeResult;
  } catch {
    // fall through to the loud error below
  }
  return { ok: false, error: "unparsable physics studio bridge result" };
}

function bridgeCall(name: string, ...args: unknown[]): BridgeResult {
  const fn = getBridgeFn(name);
  if (typeof fn !== "function") {
    return { ok: false, error: `physics studio bridge unavailable (${name})` };
  }
  try {
    return parseResult(fn(...args));
  } catch (error) {
    return {
      ok: false,
      error: error instanceof Error ? error.message : String(error),
    };
  }
}

/** Stage box in SVG units (display scaling only, never domain state). */
const BOX_W = 640;
const BOX_H = 460;
const PAD = 24;

interface Props {
  onClose: () => void;
}

export default function PhysicsStudioPanel({ onClose }: Props) {
  const { files } = useAssetFiles();
  const [entities, setEntities] = useState<SpriteEntityView[]>([]);
  const [colliders, setColliders] = useState<ColliderSummaryView[]>([]);
  const [selectedEntityId, setSelectedEntityId] = useState<string | null>(null);
  const [selectedColliderId, setSelectedColliderId] = useState<string | null>(
    null,
  );
  const [overlay, setOverlay] = useState<OverlayView | null>(null);
  // Bumped by every refreshAll so undo/redo (same collider, same
  // tolerance) still refetch the overlay instead of serving the
  // pre-undo bake.
  const [overlayEpoch, setOverlayEpoch] = useState(0);
  const [toleranceText, setToleranceText] = useState("");
  const [showContour, setShowContour] = useState(true);
  const [showSimplified, setShowSimplified] = useState(true);
  const [showPieces, setShowPieces] = useState(true);
  const [status, setStatus] = useState("Sin trazar todavía.");
  const [error, setError] = useState<string | null>(null);
  const [imageUrl, setImageUrl] = useState<string | null>(null);
  const [imageSize, setImageSize] = useState<{ w: number; h: number } | null>(
    null,
  );
  const [drag, setDrag] = useState<{ contour: number; vertex: number } | null>(
    null,
  );
  const [previewPt, setPreviewPt] = useState<Pt | null>(null);
  const imageRef = useRef<HTMLImageElement | null>(null);
  const svgRef = useRef<SVGSVGElement | null>(null);

  const selectedEntity = useMemo(
    () => entities.find((e) => e.id === selectedEntityId) ?? null,
    [entities, selectedEntityId],
  );
  const selectedCollider = useMemo(
    () => colliders.find((c) => c.id === selectedColliderId) ?? null,
    [colliders, selectedColliderId],
  );

  const tolerance = useMemo((): number | null => {
    const trimmed = toleranceText.trim();
    if (trimmed === "") return null;
    const value = Number(trimmed);
    return Number.isFinite(value) && value >= 0 ? value : null;
  }, [toleranceText]);

  // Latest selection/collider list for the refresh callback (which is
  // also invoked from the bevy-scene-changed listener).
  const selectionRef = useRef<{
    entityId: string | null;
    colliderId: string | null;
  }>({
    entityId: null,
    colliderId: null,
  });
  useEffect(() => {
    selectionRef.current = {
      entityId: selectedEntityId,
      colliderId: selectedColliderId,
    };
  }, [selectedEntityId, selectedColliderId]);

  const refreshAll = useCallback(() => {
    setOverlayEpoch((e) => e + 1);
    const studio = bridgeCall("get_physics_studio");
    const colliderList = studio.ok ? (studio.colliders ?? []) : [];
    if (studio.ok) setColliders(colliderList);
    const ents = bridgeCall("physics_studio_entities");
    const entityList = ents.ok ? (ents.entities ?? []) : [];
    if (ents.ok) setEntities(entityList);

    const current = selectionRef.current;
    // Preselect once: the first sprite that already owns a collider,
    // else the first sprite entity in the scene.
    let entityId = current.entityId;
    if (!entityId && entityList.length > 0) {
      const withCollider = entityList.find((e) =>
        colliderList.some((c) => c.owner_entity === e.id),
      );
      entityId = (withCollider ?? entityList[0]).id;
      setSelectedEntityId(entityId);
    }
    if (
      !current.colliderId ||
      !colliderList.some((c) => c.id === current.colliderId)
    ) {
      const byEntity = entityId
        ? colliderList.find((c) => c.owner_entity === entityId)
        : undefined;
      setSelectedColliderId((byEntity ?? colliderList[0])?.id ?? null);
    }
  }, []);

  useEffect(() => {
    refreshAll();
    const onChanged = () => refreshAll();
    window.addEventListener("bevy-scene-changed", onChanged);
    return () => window.removeEventListener("bevy-scene-changed", onChanged);
  }, [refreshAll]);

  const handleSelectEntity = (id: string) => {
    setSelectedEntityId(id);
    const owned = colliders.find((c) => c.owner_entity === id);
    setSelectedColliderId(owned?.id ?? null);
    setError(null);
  };

  // Fetch the overlay whenever the selected collider or the display
  // tolerance changes (read-only; trace/move responses also refresh).
  useEffect(() => {
    if (!selectedColliderId) {
      setOverlay(null);
      return;
    }
    const res = bridgeCall(
      "physics_studio_overlay",
      selectedColliderId,
      tolerance,
    );
    if (res.ok && res.overlay) {
      setOverlay(res.overlay);
    } else if (!res.ok) {
      setError(errorMessage(res.error));
    }
  }, [selectedColliderId, tolerance, overlayEpoch]);

  // Load the selected sprite's texture for the stage + alpha trace.
  useEffect(() => {
    let alive = true;
    let objectUrl: string | null = null;
    setImageUrl(null);
    setImageSize(null);
    imageRef.current = null;
    const asset = selectedEntity?.asset ?? "";
    if (!asset) return;
    readAssetFileBytesShared(asset)
      .then((bytes) => {
        if (!alive) return;
        const file = files.find((f) => f.id === asset);
        const blob = new Blob([new Uint8Array(bytes)], {
          type: file?.mime_type || "image/png",
        });
        objectUrl = URL.createObjectURL(blob);
        const img = new Image();
        img.onload = () => {
          if (!alive) return;
          imageRef.current = img;
          setImageSize({ w: img.naturalWidth, h: img.naturalHeight });
          setImageUrl(objectUrl);
        };
        img.onerror = () => {
          if (!alive) return;
          setError(`Sprite image "${asset}" could not be decoded for tracing.`);
        };
        img.src = objectUrl;
      })
      .catch(() => {
        if (alive) {
          setError(`Sprite asset "${asset}" is not readable in this project.`);
        }
      });
    return () => {
      alive = false;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [selectedEntity, files]);

  // ── Projection: the single y-down <-> y-up conversion ──────────────
  // Model space is sprite pixel units, y-up, origin at the image
  // bottom-left (the trace space). The entity anchor (pivot) sits at
  // the stage center; the entity scale multiplies model units before
  // the fit scale. Reopening recomputes this from the same stored
  // inputs, so placement coincides (TASK-772 AC3).
  const projection = useMemo(() => {
    const sxRaw = selectedEntity?.scale?.[0] ?? 1;
    const syRaw = selectedEntity?.scale?.[1] ?? 1;
    const sx = sxRaw > 0 ? sxRaw : 1;
    const sy = syRaw > 0 ? syRaw : 1;
    let mw = imageSize?.w ?? 0;
    let mh = imageSize?.h ?? 0;
    let anchorPx: Pt;
    if (imageSize) {
      const [ax, ay] = selectedEntity?.anchor_offset ?? [0, 0];
      anchorPx = { x: (ax + 0.5) * mw, y: (ay + 0.5) * mh };
    } else if (overlay && overlay.contour.length > 0) {
      let minX = Infinity,
        minY = Infinity,
        maxX = -Infinity,
        maxY = -Infinity;
      for (const ring of overlay.contour) {
        for (const p of ring) {
          minX = Math.min(minX, p.x);
          minY = Math.min(minY, p.y);
          maxX = Math.max(maxX, p.x);
          maxY = Math.max(maxY, p.y);
        }
      }
      mw = Math.max(maxX - minX, 1);
      mh = Math.max(maxY - minY, 1);
      anchorPx = { x: (minX + maxX) / 2, y: (minY + maxY) / 2 };
    } else {
      return null;
    }
    const fit = Math.min(
      (BOX_W - 2 * PAD) / (mw * sx),
      (BOX_H - 2 * PAD) / (mh * sy),
    );
    const safeFit = fit > 0 && Number.isFinite(fit) ? fit : 1;
    return { sx, sy, anchorPx, fit: safeFit, mw, mh };
  }, [selectedEntity, imageSize, overlay]);

  const toScreen = useCallback(
    (p: Pt): Pt => {
      if (!projection) return { x: p.x, y: p.y };
      const { sx, sy, anchorPx, fit } = projection;
      return {
        x: BOX_W / 2 + (p.x - anchorPx.x) * sx * fit,
        y: BOX_H / 2 - (p.y - anchorPx.y) * sy * fit,
      };
    },
    [projection],
  );

  const fromScreen = useCallback(
    (screen: Pt): Pt => {
      if (!projection) return { x: screen.x, y: screen.y };
      const { sx, sy, anchorPx, fit } = projection;
      return {
        x: anchorPx.x + (screen.x - BOX_W / 2) / (sx * fit),
        y: anchorPx.y - (screen.y - BOX_H / 2) / (sy * fit),
      };
    },
    [projection],
  );

  const svgPoint = (e: { clientX: number; clientY: number }): Pt | null => {
    const svg = svgRef.current;
    if (!svg) return null;
    const rect = svg.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return null;
    return {
      x: (e.clientX - rect.left) * (BOX_W / rect.width),
      y: (e.clientY - rect.top) * (BOX_H / rect.height),
    };
  };

  const applyBridgeOk = useCallback((res: BridgeResult, okText: string) => {
    setError(null);
    if (res.collider) {
      setSelectedColliderId(res.collider.id);
      setColliders((prev) => {
        const next = prev.filter((c) => c.id !== res.collider!.id);
        next.push(res.collider!);
        return next;
      });
    }
    if (res.overlay) setOverlay(res.overlay);
    setStatus(okText);
  }, []);

  const handleTrace = async () => {
    if (!selectedEntity) {
      setError("No hay imagen de sprite cargada para trazar.");
      return;
    }
    // The stage <image> can render before the probe <img> finished
    // decoding; load/decode on demand so a click never races it.
    let img = imageRef.current;
    if (!img && imageUrl) {
      const probe = new Image();
      probe.src = imageUrl;
      try {
        await probe.decode();
        img = probe;
        imageRef.current = probe;
      } catch {
        img = null;
      }
    }
    if (!img || !selectedEntity) {
      setError("No hay imagen de sprite cargada para trazar.");
      return;
    }
    // Alpha extraction at natural size, capped on the longest side so
    // the JSON stays bounded; rows stay top-first (y-down) — the Rust
    // trace performs the single flip to model y-up.
    const maxSide = 1024;
    const scaleDown = Math.min(
      1,
      maxSide / Math.max(img.naturalWidth, img.naturalHeight, 1),
    );
    const w = Math.max(1, Math.round(img.naturalWidth * scaleDown));
    const h = Math.max(1, Math.round(img.naturalHeight * scaleDown));
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      setError("Canvas 2D unavailable for alpha extraction.");
      return;
    }
    ctx.drawImage(img, 0, 0, w, h);
    const data = ctx.getImageData(0, 0, w, h).data;
    const alpha: number[] = new Array(w * h);
    for (let i = 0; i < w * h; i++) alpha[i] = data[i * 4 + 3];
    const alphaJson = JSON.stringify({ width: w, height: h, alpha });
    const res = bridgeCall(
      "physics_studio_trace",
      selectedEntity.id,
      alphaJson,
      tolerance,
      true,
    );
    if (!res.ok) {
      setError(errorMessage(res.error));
      setStatus("Trace failed; nothing was committed.");
      return;
    }
    applyBridgeOk(res, `Traced "${selectedEntity.name}" (${w}×${h}).`);
    refreshAll();
  };

  const handleUndoRedo = (which: "undo" | "redo") => {
    const fn = getBridgeFn(which);
    if (typeof fn !== "function") {
      setError(`${which} failed: bridge unavailable`);
      return;
    }
    fn();
    setError(null);
    refreshAll();
    setStatus(which === "undo" ? "Undid physics edit" : "Redid physics edit");
  };

  // Drag lifecycle: preview locally while dragging; on release exactly
  // ONE bridge move (edit + rebake in Rust). A refusal drops the
  // preview and keeps the last valid overlay (TASK-772 AC1/AC3).
  const handleVertexDown = (
    e: ReactPointerEvent,
    contour: number,
    vertex: number,
  ) => {
    e.preventDefault();
    (e.target as Element).setPointerCapture?.(e.pointerId);
    setDrag({ contour, vertex });
    setPreviewPt(null);
  };

  const handleSvgMove = (e: ReactPointerEvent) => {
    if (!drag) return;
    const screen = svgPoint(e);
    if (!screen) return;
    setPreviewPt(fromScreen(screen));
  };

  const handleSvgUp = () => {
    if (!drag || !previewPt || !selectedColliderId) {
      setDrag(null);
      setPreviewPt(null);
      return;
    }
    const { contour, vertex } = drag;
    const point = previewPt;
    setDrag(null);
    setPreviewPt(null);
    const res = bridgeCall(
      "physics_studio_move_vertex",
      selectedColliderId,
      contour,
      vertex,
      point.x,
      point.y,
    );
    if (!res.ok) {
      // Rust names the vertex; the overlay still shows the last
      // valid bake (we never mutated local overlay state).
      setError(errorMessage(res.error));
      setStatus(
        `Invalid shape at contour ${contour} vertex ${vertex}: kept the last valid result.`,
      );
      return;
    }
    applyBridgeOk(
      res,
      `Moved contour ${contour} vertex ${vertex} and rebaked (one operation).`,
    );
    refreshAll();
  };

  // Contour with the drag preview substituted (display only).
  const displayContour: Pt[][] = useMemo(() => {
    if (!overlay) return [];
    if (!drag || !previewPt) return overlay.contour;
    return overlay.contour.map((ring, ci) =>
      ci === drag.contour
        ? ring.map((p, vi) => (vi === drag.vertex ? previewPt : p))
        : ring,
    );
  }, [overlay, drag, previewPt]);

  const ringPoints = (ring: Pt[]) =>
    ring.map((p) => `${toScreen(p).x},${toScreen(p).y}`).join(" ");

  const imageRect = useMemo(() => {
    if (!imageUrl || !imageSize || !projection) return null;
    const { sx, sy, anchorPx, fit } = projection;
    return {
      x: BOX_W / 2 - anchorPx.x * sx * fit,
      y: BOX_H / 2 - (imageSize.h - anchorPx.y) * sy * fit,
      width: imageSize.w * sx * fit,
      height: imageSize.h * sy * fit,
    };
  }, [imageUrl, imageSize, projection]);

  return (
    <div
      data-testid="physics-studio-panel"
      style={{
        display: "flex",
        gap: 16,
        padding: 16,
        flex: 1,
        minWidth: 0,
        minHeight: 0,
        overflow: "auto",
        boxSizing: "border-box",
      }}
    >
      <div
        style={{
          display: "flex",
          flexDirection: "column",
          gap: 10,
          width: 300,
          flexShrink: 0,
        }}
      >
        <button
          type="button"
          data-testid="physics-back"
          onClick={onClose}
          style={{ alignSelf: "flex-start" }}
        >
          Volver
        </button>
        <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          Sprite
          <select
            data-testid="physics-entity-select"
            value={selectedEntityId ?? ""}
            onChange={(e) => handleSelectEntity(e.target.value)}
            disabled={entities.length === 0}
          >
            {entities.length === 0 && (
              <option value="">Sin entidades sprite en la escena</option>
            )}
            {entities.map((ent) => (
              <option key={ent.id} value={ent.id}>
                {ent.name} ({ent.id})
              </option>
            ))}
          </select>
        </label>

        {colliders.length > 0 && (
          <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            Colisión
            <select
              data-testid="physics-collider-select"
              value={selectedColliderId ?? ""}
              onChange={(e) => {
                setSelectedColliderId(e.target.value || null);
                setError(null);
              }}
            >
              {colliders.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.id} ({c.source_kind})
                </option>
              ))}
            </select>
          </label>
        )}

        <button
          type="button"
          data-testid="physics-trace"
          onClick={handleTrace}
          disabled={!selectedEntity || !imageUrl}
          title={
            imageUrl
              ? "Traza la silueta alfa del sprite y la hornea como colisión"
              : "Selecciona un sprite con textura para trazar"
          }
        >
          Trazar desde el sprite
        </button>

        <label style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          Tolerancia de simplificación
          <input
            data-testid="physics-tolerance"
            type="text"
            inputMode="decimal"
            value={toleranceText}
            onChange={(e) => setToleranceText(e.target.value)}
            placeholder="0 (sin simplificar)"
          />
        </label>

        <fieldset
          style={{
            display: "flex",
            flexDirection: "column",
            gap: 4,
            border: "1px solid var(--color-border, #444)",
            padding: 8,
          }}
        >
          <legend>Capas</legend>
          <label>
            <input
              type="checkbox"
              data-testid="physics-layer-contour"
              checked={showContour}
              onChange={(e) => setShowContour(e.target.checked)}
            />{" "}
            Contorno
          </label>
          <label>
            <input
              type="checkbox"
              data-testid="physics-layer-simplified"
              checked={showSimplified}
              onChange={(e) => setShowSimplified(e.target.checked)}
            />{" "}
            Simplificación
          </label>
          <label>
            <input
              type="checkbox"
              data-testid="physics-layer-pieces"
              checked={showPieces}
              onChange={(e) => setShowPieces(e.target.checked)}
            />{" "}
            Piezas convexas
          </label>
        </fieldset>

        <div style={{ display: "flex", gap: 8 }}>
          <button
            type="button"
            data-testid="physics-undo"
            onClick={() => handleUndoRedo("undo")}
          >
            Deshacer
          </button>
          <button
            type="button"
            data-testid="physics-redo"
            onClick={() => handleUndoRedo("redo")}
          >
            Rehacer
          </button>
        </div>

        {selectedCollider && (
          <div
            data-testid="physics-summary"
            style={{
              display: "flex",
              flexDirection: "column",
              gap: 2,
              fontSize: 13,
            }}
          >
            <span data-testid="physics-hash">
              bake_hash {selectedCollider.bake_hash.slice(0, 12)}…
            </span>
            <span data-testid="physics-area">
              Área horneada {selectedCollider.area.toFixed(2)}
            </span>
            <span data-testid="physics-pieces-count">
              Piezas {overlay ? overlay.pieces.length : "—"}
            </span>
            {selectedCollider.is_stale && (
              <span data-testid="physics-stale-badge" role="status">
                Obsoleto (fuente editada sin rehornear)
              </span>
            )}
            {selectedEntity && (
              <span data-testid="physics-placement">
                Ancla {selectedEntity.anchor} · escala {selectedEntity.scale[0]}
                ×{selectedEntity.scale[1]}
              </span>
            )}
          </div>
        )}

        <p data-testid="physics-status" role="status" style={{ margin: 0 }}>
          {status}
        </p>
        {error && (
          <div
            data-testid="physics-error"
            role="alert"
            style={{
              border: "1px solid var(--color-danger, #c33)",
              padding: 8,
              fontSize: 13,
            }}
          >
            {error}
          </div>
        )}
        <p style={{ margin: 0, fontSize: 12, opacity: 0.8 }}>
          Arrastra un vértice del contorno: Rust rehornea en una sola operación
          y Deshacer la revierte entera. La simulación de cuerpos rígidos no
          forma parte de este estudio.
        </p>
      </div>

      <div style={{ flex: 1, minWidth: 0 }}>
        <svg
          ref={svgRef}
          data-testid="physics-stage"
          viewBox={`0 0 ${BOX_W} ${BOX_H}`}
          width={BOX_W}
          height={BOX_H}
          style={{
            maxWidth: "100%",
            height: "auto",
            border: "1px solid var(--color-border, #444)",
            background: "var(--color-surface, #1e1e24)",
            touchAction: "none",
          }}
          onPointerMove={handleSvgMove}
          onPointerUp={handleSvgUp}
        >
          {imageRect && imageUrl && (
            <image
              href={imageUrl}
              x={imageRect.x}
              y={imageRect.y}
              width={imageRect.width}
              height={imageRect.height}
              preserveAspectRatio="none"
              data-testid="physics-sprite-image"
            />
          )}
          {showPieces &&
            overlay?.pieces.map((piece, i) => (
              <polygon
                key={`piece-${i}`}
                points={ringPoints(piece.points)}
                fill="rgba(80,200,120,0.18)"
                stroke="rgba(80,200,120,0.8)"
                strokeWidth={1}
                data-testid={`physics-piece-${i}`}
              />
            ))}
          {showSimplified &&
            overlay?.simplified.map((ring, i) => (
              <polyline
                key={`simplified-${i}`}
                points={ringPoints(ring)}
                fill="none"
                stroke="#e0c341"
                strokeWidth={2}
                strokeDasharray="6 3"
                data-testid={`physics-simplified-${i}`}
              />
            ))}
          {showContour &&
            displayContour.map((ring, ci) => (
              <polyline
                key={`contour-${ci}`}
                points={ringPoints(ring)}
                fill="none"
                stroke="#e5534b"
                strokeWidth={2}
                data-testid={`physics-contour-${ci}`}
              />
            ))}
          {showContour &&
            displayContour.map((ring, ci) =>
              ring.map((p, vi) => {
                const committed = overlay?.contour[ci]?.[vi] ?? p;
                const s = toScreen(p);
                return (
                  <circle
                    key={`v-${ci}-${vi}`}
                    cx={s.x}
                    cy={s.y}
                    r={7}
                    fill="#e5534b"
                    stroke="#fff"
                    strokeWidth={1.5}
                    data-testid={`physics-vertex-${ci}-${vi}`}
                    data-model-x={committed.x}
                    data-model-y={committed.y}
                    style={{ cursor: "grab" }}
                    onPointerDown={(e) => handleVertexDown(e, ci, vi)}
                  />
                );
              }),
            )}
          {!overlay && !imageUrl && (
            <text
              x={BOX_W / 2}
              y={BOX_H / 2}
              textAnchor="middle"
              fill="currentColor"
              fontSize={14}
            >
              Sin sprite trazado: elige un sprite y pulsa «Trazar desde el
              sprite».
            </text>
          )}
        </svg>
      </div>
    </div>
  );
}
