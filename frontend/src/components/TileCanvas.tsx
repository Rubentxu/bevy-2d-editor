import React, { useRef, useEffect } from "react";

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

  // Degenerate metadata (a zeroed form field) must not collapse the
  // surface to 0px or divide by zero in the click mapping.
  const tw = tileWidth > 0 ? tileWidth : 16;
  const th = tileHeight > 0 ? tileHeight : 16;
  const gw = gridWidth > 0 ? gridWidth : 0;
  const gh = gridHeight > 0 ? gridHeight : 0;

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
    // Map through the rendered box so CSS scaling of the element
    // can never skew the cell (the canvas backing store is exactly
    // gw*tw by gh*th, so the ratio is 1 unless CSS intervenes).
    const px = ((e.clientX - rect.left) * canvas.width) / rect.width;
    const py = ((e.clientY - rect.top) * canvas.height) / rect.height;
    const x = Math.floor(px / tw);
    const y = Math.floor(py / th);
    if (x >= 0 && x < gw && y >= 0 && y < gh) {
      onPaint(x, y);
    }
  };

  return (
    <canvas
      ref={canvasRef}
      data-testid="tile-canvas"
      width={gw * tw}
      height={gh * th}
      onClick={handleClick}
      style={{ cursor: "crosshair" }}
      aria-label={
        mode === "paint"
          ? "Tile paint canvas: click a cell to paint the selected tile"
          : "Tile erase canvas: click a cell to erase it"
      }
    />
  );
};
