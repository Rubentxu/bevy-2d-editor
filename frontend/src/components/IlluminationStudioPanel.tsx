/**
 * IlluminationStudioPanel (TASK-774) — full-window illuminated
 * sprite view inside the shared StudioWindow.
 *
 * Presentation only: every map (colour / relief / normal /
 * emissive), the lambert shading under the test light and the
 * relief brush dab run in Rust through the `illumination_*`
 * bridges (`wasm_illumination` over the shared
 * `generate_illuminated_maps` service — the same code the native
 * `illuminator-pack-set` batch runs). React captures intent
 * (which view, light sliders, brush cells) and draws the returned
 * pixels; it never computes shading.
 *
 * Draft semantics (AC3): the relief heights and the test light
 * are panel-session drafts. Painting calls the Rust brush on the
 * draft only and reports dirtiness through `onDraftDirtyChange`
 * so StudioWindow's guarded leave asks first; cancelling the
 * leave keeps the draft, discarding it and reopening regenerates
 * from the sprite document — the document revision never moves
 * while the light moves.
 *
 * Applying to a destination (`illumination_apply`) surfaces the
 * Rust verdict verbatim, including the typed
 * `destination_without_material` limit.
 */
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { getBridgeFn } from "../services/EditorGateway";

type RgbaTuple = [number, number, number, number];
type ViewId = "lit" | "color" | "relief" | "normal" | "emissive";
type BrushKind = "raise" | "lower";

interface IlluminationData {
  width: number;
  height: number;
  frames: number;
  frame: number;
  revision: string;
  y_axis_note: string;
  color: RgbaTuple[];
  relief: RgbaTuple[];
  normal: RgbaTuple[];
  emissive: RgbaTuple[];
  heights: number[];
}

interface PreviewData {
  lit: RgbaTuple[];
  normal: RgbaTuple[];
  relief: RgbaTuple[];
}

interface Destination {
  id: string;
  name: string;
  has_material: boolean;
  preset: string;
}

interface BridgeResult {
  ok: boolean;
  code?: string;
  error?: string;
  width?: number;
  height?: number;
  frames?: number;
  frame?: number;
  revision?: string;
  y_axis_note?: string;
  color?: RgbaTuple[];
  relief?: RgbaTuple[];
  normal?: RgbaTuple[];
  emissive?: RgbaTuple[];
  lit?: RgbaTuple[];
  heights?: number[];
  destinations?: Destination[];
}

function parseResult(raw: unknown, name: string): BridgeResult {
  try {
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    if (parsed && typeof parsed === "object") return parsed as BridgeResult;
  } catch {
    // fall through to the loud error below
  }
  return {
    ok: false,
    error: `unparsable illumination bridge result (${name})`,
  };
}

function bridgeCall(...args: [string, ...unknown[]]): BridgeResult {
  const [fnName, ...rest] = args;
  const fn = getBridgeFn(fnName);
  if (typeof fn !== "function") {
    return { ok: false, error: `illumination bridge unavailable (${fnName})` };
  }
  try {
    return parseResult(fn(...rest), fnName);
  } catch (e) {
    return { ok: false, error: e instanceof Error ? e.message : String(e) };
  }
}

const VIEWS: Array<{ id: ViewId; label: string }> = [
  { id: "lit", label: "Iluminada" },
  { id: "color", label: "Color" },
  { id: "relief", label: "Relieve" },
  { id: "normal", label: "Normales" },
  { id: "emissive", label: "Emisión" },
];

interface Props {
  onClose: () => void;
  onDraftDirtyChange?: (dirty: boolean) => void;
}

export default function IlluminationStudioPanel({
  onClose,
  onDraftDirtyChange,
}: Props) {
  const [data, setData] = useState<IlluminationData | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [view, setView] = useState<ViewId>("lit");
  const [lit, setLit] = useState<RgbaTuple[] | null>(null);
  const [previewNormal, setPreviewNormal] = useState<RgbaTuple[] | null>(null);
  const [previewRelief, setPreviewRelief] = useState<RgbaTuple[] | null>(null);
  const [heights, setHeights] = useState<number[]>([]);
  const originalHeightsRef = useRef<number[]>([]);
  const heightsRef = useRef<number[]>([]);
  // Slider positions are kept in raw -100..100 units: feeding the
  // divided -1..1 value back into a -100..100 range input would
  // snap it (React controlled value), corrupting the light.
  const [lightX, setLightX] = useState(0);
  const [lightY, setLightY] = useState(0);
  const lightRef = useRef({ x: 0, y: 0 });
  const [brush, setBrush] = useState<BrushKind>("raise");
  const brushRef = useRef<BrushKind>("raise");
  const [destinations, setDestinations] = useState<Destination[]>([]);
  const [destinationId, setDestinationId] = useState("");
  const [applyStatus, setApplyStatus] = useState<{
    code: string;
    message: string;
  } | null>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const paintingRef = useRef(false);

  const dirty =
    heights.length === originalHeightsRef.current.length &&
    heights.some((h, i) => h !== originalHeightsRef.current[i]);

  useEffect(() => {
    onDraftDirtyChange?.(dirty);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dirty]);

  const refreshPreview = useCallback(
    (nextHeights: number[], lx: number, ly: number) => {
      if (!data) return;
      const res = bridgeCall(
        "illumination_preview",
        data.frame,
        JSON.stringify(nextHeights),
        lx,
        ly,
      );
      if (!res.ok || !res.lit) {
        setError(res.error ?? "illumination preview failed");
        return;
      }
      setLit(res.lit);
      if (res.normal) setPreviewNormal(res.normal);
      if (res.relief) setPreviewRelief(res.relief);
    },
    [data],
  );

  const loadFrame = useCallback((frame: number) => {
    const res = bridgeCall("get_illumination_studio", frame);
    if (!res.ok || !res.color) {
      setError(res.error ?? "illumination studio unavailable");
      setData(null);
      return;
    }
    const next: IlluminationData = {
      width: res.width ?? 0,
      height: res.height ?? 0,
      frames: res.frames ?? 1,
      frame: res.frame ?? frame,
      revision: res.revision ?? "",
      y_axis_note: res.y_axis_note ?? "",
      color: res.color,
      relief: res.relief ?? [],
      normal: res.normal ?? [],
      emissive: res.emissive ?? [],
      heights: res.heights ?? [],
    };
    setData(next);
    setError(null);
    setHeights(next.heights);
    heightsRef.current = next.heights;
    originalHeightsRef.current = next.heights;
    setLit(next.color);
    setPreviewNormal(next.normal);
    setPreviewRelief(next.relief);
    const destRes = bridgeCall("illumination_destinations");
    if (destRes.ok && destRes.destinations) {
      setDestinations(destRes.destinations);
      setDestinationId((prev) =>
        destRes.destinations!.some((d) => d.id === prev)
          ? prev
          : (destRes.destinations![0]?.id ?? ""),
      );
    }
    // Initial straight-on lit preview from Rust.
    const preview = bridgeCall(
      "illumination_preview",
      next.frame,
      JSON.stringify(next.heights),
      0,
      0,
    );
    if (preview.ok && preview.lit) {
      setLit(preview.lit);
      if (preview.normal) setPreviewNormal(preview.normal);
      if (preview.relief) setPreviewRelief(preview.relief);
    }
  }, []);

  useEffect(() => {
    loadFrame(0);
  }, [loadFrame]);

  const pixelsForView = (): RgbaTuple[] | null => {
    if (!data) return null;
    switch (view) {
      case "lit":
        return lit ?? data.color;
      case "color":
        return data.color;
      case "relief":
        return previewRelief ?? data.relief;
      case "normal":
        return previewNormal ?? data.normal;
      case "emissive":
        return data.emissive;
    }
  };

  useEffect(() => {
    const canvas = canvasRef.current;
    const pixels = pixelsForView();
    if (!canvas || !data || !pixels) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const img = ctx.createImageData(data.width, data.height);
    for (let i = 0; i < pixels.length && i < data.width * data.height; i++) {
      img.data[i * 4] = pixels[i][0];
      img.data[i * 4 + 1] = pixels[i][1];
      img.data[i * 4 + 2] = pixels[i][2];
      img.data[i * 4 + 3] = pixels[i][3];
    }
    ctx.putImageData(img, 0, 0);
  });

  const moveLight = (axis: "x" | "y", value: number) => {
    const next = { ...lightRef.current, [axis]: value };
    lightRef.current = next;
    if (axis === "x") setLightX(Math.round(value * 100));
    else setLightY(Math.round(value * 100));
    refreshPreview(heightsRef.current, next.x, next.y);
  };

  const paintAt = (clientX: number, clientY: number) => {
    const canvas = canvasRef.current;
    if (!canvas || !data) return;
    const rect = canvas.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return;
    const x = Math.floor(((clientX - rect.left) / rect.width) * data.width);
    const y = Math.floor(((clientY - rect.top) / rect.height) * data.height);
    if (x < 0 || y < 0 || x >= data.width || y >= data.height) return;
    const res = bridgeCall(
      "illumination_paint_height",
      data.width,
      data.height,
      JSON.stringify(heightsRef.current),
      x,
      y,
      2,
      0.3,
      brushRef.current,
    );
    if (!res.ok || !res.heights) {
      setError(res.error ?? "relief brush failed");
      return;
    }
    heightsRef.current = res.heights;
    setHeights(res.heights);
    refreshPreview(res.heights, lightRef.current.x, lightRef.current.y);
  };

  const onCanvasPointerDown = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    paintingRef.current = true;
    e.currentTarget.setPointerCapture(e.pointerId);
    paintAt(e.clientX, e.clientY);
  };
  const onCanvasPointerMove = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    if (paintingRef.current) paintAt(e.clientX, e.clientY);
  };
  const endStroke = () => {
    paintingRef.current = false;
  };

  const applyToDestination = () => {
    const res = bridgeCall("illumination_apply", destinationId);
    setApplyStatus({
      code: res.code ?? (res.ok ? "ok" : "error"),
      message: res.ok
        ? "Mapas iluminados aplicados al destino."
        : (res.error ?? "No se pudo aplicar al destino."),
    });
  };

  if (error && !data) {
    return (
      <div
        data-testid="illumination-studio-panel"
        style={{ padding: 16, overflow: "auto" }}
      >
        <p data-testid="illumination-error" role="alert">
          {error}
        </p>
        <button type="button" onClick={onClose}>
          Volver
        </button>
      </div>
    );
  }
  if (!data) {
    return (
      <div data-testid="illumination-studio-panel" style={{ padding: 16 }}>
        <p data-testid="illumination-loading">Cargando mapas iluminados…</p>
      </div>
    );
  }

  return (
    <div
      data-testid="illumination-studio-panel"
      style={{
        display: "flex",
        flex: 1,
        minWidth: 0,
        minHeight: 0,
        overflow: "hidden",
      }}
    >
      <div
        style={{
          display: "flex",
          flexDirection: "column",
          gap: 10,
          flex: 1,
          minWidth: 0,
          padding: 14,
          overflow: "auto",
        }}
      >
        <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
          {VIEWS.map((v) => (
            <button
              key={v.id}
              type="button"
              data-testid={`illumination-view-${v.id}`}
              aria-pressed={view === v.id}
              onClick={() => setView(v.id)}
              style={{ fontWeight: view === v.id ? 700 : 400 }}
            >
              {v.label}
            </button>
          ))}
        </div>
        {data.frames > 1 && (
          <div style={{ display: "flex", gap: 6 }}>
            {Array.from({ length: data.frames }, (_, i) => (
              <button
                key={i}
                type="button"
                data-testid={`illumination-frame-${i}`}
                aria-pressed={data.frame === i}
                onClick={() => loadFrame(i)}
              >
                Fotograma {i + 1}
              </button>
            ))}
          </div>
        )}
        <div style={{ display: "flex", justifyContent: "center" }}>
          <canvas
            ref={canvasRef}
            data-testid="illumination-canvas"
            data-view={view}
            width={data.width}
            height={data.height}
            onPointerDown={onCanvasPointerDown}
            onPointerMove={onCanvasPointerMove}
            onPointerUp={endStroke}
            onPointerCancel={endStroke}
            style={{
              width: `${Math.max(1, data.width) * 24}px`,
              height: `${Math.max(1, data.height) * 24}px`,
              imageRendering: "pixelated",
              border: "1px solid var(--color-border, #444)",
              background: "#222",
              touchAction: "none",
            }}
          />
        </div>
        <p data-testid="illumination-axis-note" style={{ fontSize: 12 }}>
          {data.y_axis_note}
        </p>
        <p data-testid="illumination-revision" style={{ fontSize: 12 }}>
          Revisión del sprite: {data.revision.slice(0, 12)}…
          {dirty ? " · relieve editado (borrador sin aplicar)" : ""}
        </p>
        {error && (
          <p data-testid="illumination-error" role="alert">
            {error}
          </p>
        )}
      </div>
      <aside
        style={{
          width: 280,
          flexShrink: 0,
          borderLeft: "1px solid var(--color-border, #444)",
          padding: 14,
          display: "flex",
          flexDirection: "column",
          gap: 12,
          overflow: "auto",
        }}
      >
        <fieldset>
          <legend>Luz de prueba (no modifica el documento)</legend>
          <label>
            Luz X{" "}
            <input
              type="range"
              min={-100}
              max={100}
              value={lightX}
              data-testid="illumination-light-x"
              onChange={(e) => moveLight("x", Number(e.target.value) / 100)}
            />{" "}
            {(lightX / 100).toFixed(2)}
          </label>
          <label>
            Luz Y{" "}
            <input
              type="range"
              min={-100}
              max={100}
              value={lightY}
              data-testid="illumination-light-y"
              onChange={(e) => moveLight("y", Number(e.target.value) / 100)}
            />{" "}
            {(lightY / 100).toFixed(2)}
          </label>
        </fieldset>
        <fieldset>
          <legend>Pincel de relieve (borrador)</legend>
          <button
            type="button"
            data-testid="illumination-brush-raise"
            aria-pressed={brush === "raise"}
            onClick={() => {
              setBrush("raise");
              brushRef.current = "raise";
            }}
          >
            Subir relieve
          </button>{" "}
          <button
            type="button"
            data-testid="illumination-brush-lower"
            aria-pressed={brush === "lower"}
            onClick={() => {
              setBrush("lower");
              brushRef.current = "lower";
            }}
          >
            Bajar relieve
          </button>
          <p style={{ fontSize: 12 }}>
            Pinta sobre el lienzo. El borrador se descarta al volver sin
            aplicar; el documento no cambia.
          </p>
        </fieldset>
        <fieldset>
          <legend>Destino de los mapas</legend>
          {destinations.length === 0 ? (
            <p data-testid="illumination-no-destination">
              Sin destino Sprite en la escena.
            </p>
          ) : (
            <label>
              Destino{" "}
              <select
                data-testid="illumination-destination"
                value={destinationId}
                onChange={(e) => setDestinationId(e.target.value)}
              >
                {destinations.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name || d.id} (
                    {d.has_material ? d.preset : "sin material"})
                  </option>
                ))}
              </select>
            </label>
          )}
          <button
            type="button"
            data-testid="illumination-apply"
            onClick={applyToDestination}
          >
            Aplicar al destino
          </button>
          {applyStatus && (
            <p
              data-testid="illumination-apply-status"
              data-code={applyStatus.code}
              role="alert"
            >
              {applyStatus.message}
            </p>
          )}
        </fieldset>
        <p style={{ fontSize: 12 }}>
          Emisión: el servicio genera el mapa de emisión en negro (como el lote
          nativo); pintar emisión queda fuera de esta vista.
        </p>
        <button type="button" onClick={onClose}>
          Volver
        </button>
      </aside>
    </div>
  );
}
