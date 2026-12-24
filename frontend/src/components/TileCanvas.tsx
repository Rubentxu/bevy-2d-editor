import React, { useEffect, useRef, useState } from "react";

interface TileCanvasProps {
  layerId: string;
  assetRef: string;
  tilesetImage: string; // image URL
  tileWidth: number;
  tileHeight: number;
  columns: number;
  gridWidth: number; // number of tiles horizontally
  gridHeight: number; // number of tiles vertically
  mode: "paint" | "erase";
  selectedTile: { tilesetId: string; localIndex: number } | null;
  onPaint: (x: number, y: number) => void;
  paintedCells?: Array<{ x: number; y: number; tile: number }>;
}

// TASK-116: the canvas is dimensioned from the layer grid geometry
// (gridWidth x gridHeight cells of tileWidth x tileHeight), never
// from the decoded tileset image. Before this fix sizing happened
// in an effect gated on the tileset image being loaded, so a
// tileset whose image_ref never decodes kept the 300x150
// browser-default canvas and clicks could not reach cells beyond
// that box. The tileset sheet is not drawn on this surface (it
// never was): the canvas shows the level grid and its painted
// cells, and click mapping depends only on the geometry above.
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
const ZOOM_LEVELS = [0.5, 1, 2, 4] as const;
const MIN_CELL_PX = 12;

function defaultZoomIndex(tw: number, th: number): number {
  const smallest = Math.min(tw, th);
  const idx = ZOOM_LEVELS.findIndex((z) => smallest * z >= MIN_CELL_PX);
  return idx >= 0 ? idx : ZOOM_LEVELS.length - 1;
}

export const TileCanvas: React.FC<TileCanvasProps> = ({
  tileWidth,
  tileHeight,
  gridWidth,
  gridHeight,
  mode,
  onPaint,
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

  const backingW = gw * tw;
  const backingH = gh * th;

  const [zoomIdx, setZoomIdx] = useState(() => defaultZoomIndex(tw, th));
  const [fitZoom, setFitZoom] = useState<number | null>(null);
  const zoom = fitZoom ?? ZOOM_LEVELS[zoomIdx];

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

    // Painted cells stay visible on the surface itself.
    if (paintedCells) {
      ctx.fillStyle = "#e8a33d";
      for (const cell of paintedCells) {
        if (cell.x < 0 || cell.x >= gw || cell.y < 0 || cell.y >= gh) {
          continue;
        }
        ctx.fillRect(cell.x * tw, cell.y * th, tw, th);
      }
    }

    // Draw a background grid
    ctx.strokeStyle = "#333";
    ctx.lineWidth = 1;
    for (let x = 0; x <= gw; x++) {
      ctx.beginPath();
      ctx.moveTo(x * tw, 0);
      ctx.lineTo(x * tw, canvas.height);
      ctx.stroke();
    }
    for (let y = 0; y <= gh; y++) {
      ctx.beginPath();
      ctx.moveTo(0, y * th);
      ctx.lineTo(canvas.width, y * th);
      ctx.stroke();
    }
  }, [paintedCells, gw, gh, tw, th]);

  const handleClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas || gw <= 0 || gh <= 0) return;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    // Map through the rendered box so CSS scaling/zoom of the
    // element can never skew the cell (the canvas backing store
    // is exactly gw*tw by gh*th; the ratio absorbs any zoom).
    const px = ((e.clientX - rect.left) * canvas.width) / rect.width;
    const py = ((e.clientY - rect.top) * canvas.height) / rect.height;
    const x = Math.floor(px / tw);
    const y = Math.floor(py / th);
    if (x >= 0 && x < gw && y >= 0 && y < gh) {
      onPaint(x, y);
    }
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
      <div
        ref={viewportRef}
        className="tile-canvas-viewport"
        data-testid="tile-canvas-viewport"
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
