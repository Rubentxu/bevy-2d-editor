import React, { useEffect, useRef, useState } from "react";
import { readAssetFileBytesShared } from "../services/asset-files-store";

interface TileCanvasProps {
  layerId: string;
  assetRef: string;
  tilesetImage: string; // OPFS resources/<path> reference (tileset.image_ref)
  tileWidth: number;
  tileHeight: number;
  columns: number;
  /** Optional spacing between tiles in the tileset sheet. */
  spacing?: number;
  gridWidth: number; // number of tiles horizontally
  gridHeight: number; // number of tiles vertically
  mode: "paint" | "erase";
  selectedTile: { tilesetId: string; localIndex: number } | null;
  onPaint: (x: number, y: number) => void;
  /** TASK-768: reports the hovered cell so the studio can show coordinates. */
  onHoverCell?: (cell: { x: number; y: number } | null) => void;
  paintedCells?: Array<{ x: number; y: number; tile: number }>;
}

// TASK-116: the canvas is dimensioned from the layer grid geometry
// (gridWidth x gridHeight cells of tileWidth x tileHeight), never
// from the decoded tileset image. Before this fix sizing happened
// in an effect gated on the tileset image being loaded, so a
// tileset whose image_ref never decodes kept the 300x150
// browser-default canvas and clicks could not reach cells beyond
// that box. TASK-116 keeps sizing and click mapping dependent only on
// that geometry even while the sheet is unavailable; TASK-768 draws
// painted cells from the decoded sheet when it is available.
//
// TASK-140 (D137-E): the backing store above stays exactly
// gw*tw x gh*th, but the element is now rendered at an explicit
// CSS size (backing x zoom) inside a scrollable viewport instead
// of being clamped by the global `canvas { max-width: 100% }`
// reset to the ~320px dock width (302px rendered for 50 cells,
// ~6px per cell — clicking a concrete cell was impracticable).
// The default zoom renders each cell at >=12px (16px for the
// usual 16px tiles); the zoom bar offers 0.5x-4x plus Fit, and
// the viewport scrolls/pans when the rendered canvas is larger
// than the dock. Click mapping already goes through
// getBoundingClientRect (TASK-116), so CSS zoom cannot skew the
// painted cell.
//
// TASK-768 (identidad visual con textura real): painted cells are
// drawn from the tileset sheet read from OPFS `resources/` — the
// asymmetric source pixels are copied verbatim per local index
// (columns + spacing), never flattened to an orange sample route.
// Borders stay drawn over the texture (crisp 1px grid + outer frame)
// and an absent/undecodable image raises an explicit diagnostic that
// is distinguishable from tile 0 (painted cells show index markers;
// tile 0 with a decoded image shows its real pixels).
const ZOOM_LEVELS = [0.5, 1, 2, 4] as const;
const MIN_CELL_PX = 12;
const GRID_LINE = "#333333";
const OUTER_LINE = "#111111";
const FALLBACK_BG = "#e8a33d";
const OUT_OF_RANGE_BG = "#c2185b";

function defaultZoomIndex(tw: number, th: number): number {
  const smallest = Math.min(tw, th);
  const idx = ZOOM_LEVELS.findIndex((z) => smallest * z >= MIN_CELL_PX);
  return idx >= 0 ? idx : ZOOM_LEVELS.length - 1;
}

type TileImageState = "idle" | "loading" | "ready" | "missing";

function drawMarkerCell(
  ctx: CanvasRenderingContext2D,
  dx: number,
  dy: number,
  tw: number,
  th: number,
  label: string,
  baseColor: string,
): void {
  ctx.fillStyle = baseColor;
  ctx.fillRect(dx, dy, tw, th);
  ctx.strokeStyle = "#7a4b0f";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(dx + 0.5, dy + th - 0.5);
  ctx.lineTo(dx + tw - 0.5, dy + 0.5);
  ctx.stroke();
  ctx.fillStyle = "#1b1b1b";
  ctx.font = `${Math.max(6, Math.min(10, Math.floor(Math.min(tw, th) / 1.6)))}px monospace`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(label, dx + tw / 2, dy + th / 2);
}

export const TileCanvas: React.FC<TileCanvasProps> = ({
  tilesetImage,
  tileWidth,
  tileHeight,
  columns,
  spacing,
  gridWidth,
  gridHeight,
  mode,
  onPaint,
  onHoverCell,
  paintedCells,
}) => {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const viewportRef = useRef<HTMLDivElement>(null);

  // Degenerate metadata (a zeroed form field) must not collapse the
  // surface to 0px or divide by zero in the click mapping.
  const tw = tileWidth > 0 ? tileWidth : 16;
  const th = tileHeight > 0 ? tileHeight : 16;
  const gw = gridWidth > 0 ? gridWidth : 0;
  const gh = gridHeight > 0 ? gridHeight : 0;
  const spacingPx = spacing && spacing > 0 ? spacing : 0;

  const backingW = gw * tw;
  const backingH = gh * th;

  const [zoomIdx, setZoomIdx] = useState(() => defaultZoomIndex(tw, th));
  const [fitZoom, setFitZoom] = useState<number | null>(null);
  const zoom = fitZoom ?? ZOOM_LEVELS[zoomIdx];

  // TASK-768: real tileset texture from OPFS resources/, decoded once
  // per image reference. Missing/undecodable images stay an explicit
  // state (never silently substituted with tile 0).
  const [image, setImage] = useState<HTMLImageElement | null>(null);
  const [imageState, setImageState] = useState<TileImageState>("idle");
  const [imageError, setImageError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    let objectUrl: string | null = null;
    setImage(null);
    setImageError(null);
    if (!tilesetImage) {
      setImageState("missing");
      setImageError("tileset has no image reference");
      return;
    }
    setImageState("loading");
    void (async () => {
      try {
        const bytes = await readAssetFileBytesShared(tilesetImage);
        if (!alive) return;
        const blob = new Blob([new Uint8Array(bytes)], { type: "image/png" });
        objectUrl = URL.createObjectURL(blob);
        const img = new Image();
        img.src = objectUrl;
        await img.decode();
        if (!alive) return;
        if (!img.naturalWidth || !img.naturalHeight) {
          throw new Error("decoded image has no dimensions");
        }
        setImage(img);
        setImageState("ready");
      } catch (e) {
        if (!alive) return;
        setImage(null);
        setImageState("missing");
        setImageError(e instanceof Error ? e.message : String(e));
      }
    })();
    return () => {
      alive = false;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [tilesetImage]);

  // A new layer/tileset geometry starts again at the usable
  // default zoom (Fit is a per-grid choice, not sticky).
  useEffect(() => {
    setFitZoom(null);
    setZoomIdx(defaultZoomIndex(tw, th));
    // tw/th are normalized above; re-run only on geometry change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [gw, gh, tw, th]);

  const zoomIn = () => {
    if (fitZoom !== null) {
      const next = ZOOM_LEVELS.findIndex((z) => z > fitZoom);
      setZoomIdx(next >= 0 ? next : ZOOM_LEVELS.length - 1);
      setFitZoom(null);
      return;
    }
    setZoomIdx((i) => Math.min(i + 1, ZOOM_LEVELS.length - 1));
  };

  const zoomOut = () => {
    if (fitZoom !== null) {
      const prev = [...ZOOM_LEVELS].reverse().findIndex((z) => z < fitZoom);
      setZoomIdx(prev >= 0 ? ZOOM_LEVELS.length - 1 - prev : 0);
      setFitZoom(null);
      return;
    }
    setZoomIdx((i) => Math.max(i - 1, 0));
  };

  const zoomFit = () => {
    const vp = viewportRef.current;
    if (!vp || backingW <= 0) return;
    setFitZoom(vp.clientWidth / backingW);
  };

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.imageSmoothingEnabled = false;

    const cols = columns > 0 ? columns : 1;
    const ready = imageState === "ready" && image !== null;
    if (paintedCells) {
      for (const cell of paintedCells) {
        if (cell.x < 0 || cell.x >= gw || cell.y < 0 || cell.y >= gh) {
          continue;
        }
        const dx = cell.x * tw;
        const dy = cell.y * th;
        const sx = (cell.tile % cols) * (tw + spacingPx);
        const sy = Math.floor(cell.tile / cols) * (th + spacingPx);
        const inSheet =
          ready &&
          sx >= 0 &&
          sy >= 0 &&
          sx + tw <= image!.naturalWidth &&
          sy + th <= image!.naturalHeight;
        if (inSheet) {
          ctx.drawImage(image!, sx, sy, tw, th, dx, dy, tw, th);
        } else if (ready) {
          // Decoded sheet but the index falls outside it: visibly
          // different marker from both a real tile and a missing image.
          drawMarkerCell(ctx, dx, dy, tw, th, `!${cell.tile}`, OUT_OF_RANGE_BG);
        } else {
          drawMarkerCell(ctx, dx, dy, tw, th, String(cell.tile), FALLBACK_BG);
        }
      }
    }

    // Crisp 1px grid borders over the painted tiles.
    ctx.strokeStyle = GRID_LINE;
    ctx.lineWidth = 1;
    for (let x = 0; x <= gw; x++) {
      const px = x * tw + 0.5;
      ctx.beginPath();
      ctx.moveTo(px, 0);
      ctx.lineTo(px, canvas.height);
      ctx.stroke();
    }
    for (let y = 0; y <= gh; y++) {
      const py = y * th + 0.5;
      ctx.beginPath();
      ctx.moveTo(0, py);
      ctx.lineTo(canvas.width, py);
      ctx.stroke();
    }
    if (canvas.width > 0 && canvas.height > 0) {
      ctx.strokeStyle = OUTER_LINE;
      ctx.strokeRect(0.5, 0.5, canvas.width - 1, canvas.height - 1);
    }
  }, [image, imageState, paintedCells, gw, gh, tw, th, columns, spacingPx]);

  const cellFromEvent = (
    e: React.MouseEvent<HTMLCanvasElement>,
  ): { x: number; y: number } | null => {
    const canvas = canvasRef.current;
    if (!canvas || gw <= 0 || gh <= 0) return null;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    // Map through the rendered box so CSS scaling/zoom of the
    // element can never skew the cell (the canvas backing store
    // is exactly gw*tw by gh*th; the ratio absorbs any zoom).
    const px = ((e.clientX - rect.left) * canvas.width) / rect.width;
    const py = ((e.clientY - rect.top) * canvas.height) / rect.height;
    const x = Math.floor(px / tw);
    const y = Math.floor(py / th);
    if (x >= 0 && x < gw && y >= 0 && y < gh) return { x, y };
    return null;
  };

  const handleClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const cell = cellFromEvent(e);
    if (cell) onPaint(cell.x, cell.y);
  };

  const handleMouseMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!onHoverCell) return;
    onHoverCell(cellFromEvent(e));
  };

  return (
    <div className="tile-canvas-block">
      <div className="tile-canvas-zoombar">
        <button
          type="button"
          onClick={zoomOut}
          disabled={fitZoom === null && zoomIdx <= 0}
          title={
            fitZoom === null && zoomIdx <= 0
              ? "Already at the smallest zoom step"
              : "Zoom canvas out"
          }
          data-testid="tile-canvas-zoom-out"
          aria-label="Zoom canvas out"
        >
          −
        </button>
        <span data-testid="tile-canvas-zoom-label">
          {Math.round(zoom * 100)}%
        </span>
        <button
          type="button"
          onClick={zoomIn}
          disabled={fitZoom === null && zoomIdx >= ZOOM_LEVELS.length - 1}
          title={
            fitZoom === null && zoomIdx >= ZOOM_LEVELS.length - 1
              ? "Already at the largest zoom step"
              : "Zoom canvas in"
          }
          data-testid="tile-canvas-zoom-in"
          aria-label="Zoom canvas in"
        >
          +
        </button>
        <button
          type="button"
          onClick={zoomFit}
          disabled={backingW <= 0}
          title={
            backingW <= 0
              ? "Nothing to fit — no tile canvas backing store yet"
              : "Fit canvas to panel width"
          }
          data-testid="tile-canvas-zoom-fit"
          aria-label="Fit canvas to panel width"
        >
          Fit
        </button>
        <span className="tile-canvas-hint">Scroll to pan</span>
      </div>
      {imageState === "loading" && (
        <p
          className="tile-canvas-image-status"
          data-testid="tile-canvas-image-loading"
          role="status"
        >
          Loading tile texture “{tilesetImage}”…
        </p>
      )}
      {imageState === "missing" && (
        <p
          className="tile-canvas-image-diagnostic"
          data-testid="tile-canvas-image-diagnostic"
          role="status"
          title={imageError ?? undefined}
        >
          Image not found in resources/: “{tilesetImage || "(none)"}” — painted
          cells show tile-index markers, not tile 0.
          {imageError ? ` (${imageError})` : ""}
        </p>
      )}
      <div
        ref={viewportRef}
        className="tile-canvas-viewport"
        data-testid="tile-canvas-viewport"
        data-image-state={imageState}
        tabIndex={0}
        role="region"
        aria-label="Tile canvas viewport: scroll to pan across the level grid"
      >
        <canvas
          ref={canvasRef}
          className="tile-canvas"
          data-testid="tile-canvas"
          width={backingW}
          height={backingH}
          onClick={handleClick}
          onMouseMove={handleMouseMove}
          onMouseLeave={() => onHoverCell?.(null)}
          style={{
            cursor: "crosshair",
            width: backingW * zoom,
            height: backingH * zoom,
          }}
          aria-label={
            mode === "paint"
              ? "Tile paint canvas: click a cell to paint the selected tile"
              : "Tile erase canvas: click a cell to erase it"
          }
        />
      </div>
    </div>
  );
};
