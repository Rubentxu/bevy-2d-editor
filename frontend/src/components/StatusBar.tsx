/**
 * StatusBar — 7-segment status bar (Phase D, Defold-inspired redesign).
 *
 * Segments:
 *   1. position     — cursor world-space coords from `useCanvasViewport`
 *   2. selection    — currently selected entity + count of entities in the
 *                     open scene
 *   3. scene+dirty  — current scene + dirty indicator (●/○) for unsaved ops
 *   4. zoom         — viewport zoom percentage, click opens a zoom dropdown
 *                     (25/50/100/200%/Fit)
 *   5. fps          — frames-per-second from `get_preview_metrics_wasm`
 *   6. build        — button that opens the Export Rust dialog (TASK-89:
 *                     the former Rebuild/Open Build Output items and the
 *                     timer-faked status were removed — no route exists
 *                     behind them)
 *
 * Each segment is rendered by the shared `StatusSegment` component and is
 * either a clickable button (when an action/dropdown is available) or a
 * static `<span>` (when the segment is purely informational). All clickable
 * segments carry a `data-testid` so the test suite can introspect them.
 *
 * The dropdowns for zoom / scene / build are inline mini-menus rendered
 * directly by StatusBar — they use the same CSS classes as the menu bar
 * dropdowns so the visual treatment stays consistent.
 */

import { useEffect, useRef, useState } from "react";
import { useCanvasViewport } from "../hooks/useCanvasViewport";
import { useLogState } from "../hooks/useLogState";
import { useSceneState } from "../hooks/useSceneState";
import { useScenes } from "../hooks/useScenes";
import StatusSegment from "./StatusBar/StatusSegment";
import MenuSeparator from "./Menu/MenuSeparator";
import { callBridge, callBridgeSync } from "../services/bridge-call";
import { bridge } from "../services/bridge-call";
import { SCENE_CHANGED_EVENT } from "../services/EditorGateway";

interface PreviewMetrics {
  fps?: number;
  frame_time_ms?: number;
  entity_count?: number;
  instance_count?: number;
}

function parseMetrics(value: unknown): PreviewMetrics {
  if (typeof value === "string") {
    try {
      return JSON.parse(value) as PreviewMetrics;
    } catch {
      return {};
    }
  }
  return value && typeof value === "object" ? (value as PreviewMetrics) : {};
}

const ZOOM_PRESETS: { label: string; value: number }[] = [
  { label: "25%", value: 0.25 },
  { label: "50%", value: 0.5 },
  { label: "100%", value: 1 },
  { label: "200%", value: 2 },
];

export interface StatusBarProps {
  selectedEntityId?: string | null;
  /**
   * TASK-89 honesty pass: only callbacks with a real production route
   * remain. Zoom is handled internally via `useCanvasViewport`; the
   * build segment opens the real Export Rust modal through this prop
   * (wired by AppShell). The previous Rebuild WASM / Open Build Output
   * items and the scene save/close menu had no caller anywhere — every
   * click closed the menu without doing anything — so they were removed
   * rather than kept as decoration. The Build segment also no longer
   * fakes a "Ready/Building…" status with a timer: there is no build
   * state in the store to reflect.
   */
  onExportRust?: () => void;
}

/**
 * StatusBar reads from `useCanvasViewport()` so any hook consumer that needs
 * the zoom value (e.g. App.tsx calling `setZoom`) will trigger a re-render
 * here automatically.
 */
export default function StatusBar(props: StatusBarProps = {}) {
  const { worldPos, zoom, setZoom, fitToContent } = useCanvasViewport();
  const { scene, loadError } = useSceneState();
  const logState = useLogState();
  const { scenes, currentId, error: scenesError } = useScenes();
  const [metrics, setMetrics] = useState<PreviewMetrics>({});

  // TASK-340: metrics refresh on scene changes immediately, plus a
  // justified ≥1 s degraded poll — preview FPS is continuous live
  // telemetry with no Rust event carrying it (the frame callback
  // payload is not surfaced to components). The equality guard
  // keeps unchanged metrics render-free.
  useEffect(() => {
    const update = () => {
      try {
        const getter = bridge()?.get_preview_metrics_wasm;
        if (typeof getter === "function") {
          const next = parseMetrics(getter());
          // Guard at display precision (fps renders rounded): raw
          // float jitter must not commit a re-render every poll.
          setMetrics((prev) =>
            Math.round(prev.fps ?? NaN) === Math.round(next.fps ?? NaN) &&
            prev.entity_count === next.entity_count &&
            prev.instance_count === next.instance_count
              ? prev
              : next,
          );
        }
      } catch {
        setMetrics((prev) => (Object.keys(prev).length === 0 ? prev : {}));
      }
    };
    update();
    const onSceneChanged = () => update();
    window.addEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
    const interval = window.setInterval(update, 1000);
    return () => {
      window.removeEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
      window.clearInterval(interval);
    };
  }, []);

  const currentScene = scenes.find((item) => item.id === currentId) ?? null;
  const sceneName = currentScene?.name ?? scene?.name ?? "No scene";
  const entityCount = scene?.entities.length ?? 0;
  const instanceCount =
    metrics.instance_count ??
    scene?.entities.filter((entity) => entity.id.startsWith("inst_")).length ??
    0;
  const fps = Number.isFinite(metrics.fps) ? Math.round(metrics.fps!) : "--";
  const position = worldPos
    ? `(${worldPos.x.toFixed(1)}, ${worldPos.y.toFixed(1)})`
    : "(—, —)";
  const selectedLabel = props.selectedEntityId
    ? (scene?.entities.find((e) => e.id === props.selectedEntityId)?.name ??
      "1 selected")
    : "None";

  // Dropdown state — mutually exclusive: only one segment menu open at a time
  // because the status bar is a narrow horizontal strip and stacking floating
  // menus would be a UX nightmare.
  const [openMenu, setOpenMenu] = useState<null | "zoom">(null);
  const rootRef = useRef<HTMLDivElement>(null);

  // Close any open menu on outside-click or Escape.
  useEffect(() => {
    if (!openMenu) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) {
        setOpenMenu(null);
      }
    };
    const handleEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpenMenu(null);
    };
    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleEscape);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleEscape);
    };
  }, [openMenu]);

  const handleZoomPick = (value: number) => {
    setZoom(value);
    setOpenMenu(null);
  };

  const handleFit = () => {
    fitToContent();
    setOpenMenu(null);
  };

  const zoomValue = `${Math.round(zoom * 100)}%`;
  // TASK-340: scene/log read failures stay visible in the scene
  // segment instead of presenting retained data as verified.
  const sceneProblem = scenesError ?? loadError;
  const dirtyTitle = [
    logState.dirty
      ? logState.size > 0
        ? `Unsaved changes (${logState.size} ops pending)`
        : "Unsaved changes"
      : "Saved",
    logState.error ? `Log state unavailable: ${logState.error}` : null,
    scenesError ? `Scene list unavailable: ${scenesError}` : null,
    loadError ? `Scene data failed to load: ${loadError}` : null,
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div className="status-bar" data-testid="status-bar" ref={rootRef}>
      {/* 1. Position (cursor world coords) */}
      <StatusSegment
        testId="status-segment-position"
        label="Pos"
        value={position}
        color="var(--color-ink-muted)"
        title="Cursor world-space coordinates"
      />

      {/* 2. Selection (current entity + counts) */}
      <StatusSegment
        testId="status-segment-selection"
        label="Sel"
        value={selectedLabel}
        title="Selected entity (None if no selection)"
      />
      <StatusSegment
        testId="status-segment-entities"
        label=""
        value={`${entityCount} ${entityCount === 1 ? "entity" : "entities"}`}
        color="var(--color-ink-muted)"
      />
      <StatusSegment
        testId="status-segment-instances"
        label=""
        value={`${instanceCount} ${instanceCount === 1 ? "instance" : "instances"}`}
        color="var(--color-ink-muted)"
      />

      {/* 3. Scene + dirty indicator. TASK-88 (F8): there is no Project
          segment. The gateway exposes no project name (the bridge has
          project_exists/load_project only; ProjectMetadata.name never
          crosses to JS), so the old segment fabricated one from
          `scenes[0].name` — a scene name duplicated under a second
          label, or the first scene while Scene showed the current
          one. The scene is named once, truthfully. */}
      <StatusSegment
        testId="status-segment-scene"
        label="Scene"
        value={sceneProblem ? `${sceneName} ⚠` : sceneName}
        title={dirtyTitle}
      >
        <span
          className="status-bar-dirty"
          data-testid="status-bar-dirty"
          data-state={logState.dirty ? "dirty" : "saved"}
          title={dirtyTitle}
          aria-label={dirtyTitle}
        >
          {logState.dirty ? "●" : "○"}
        </span>
      </StatusSegment>

      {/* 4. Zoom (dropdown) */}
      <StatusSegment
        testId="status-segment-zoom"
        label="Zoom"
        value={zoomValue}
        title="Viewport zoom (click to change)"
        onClick={() => setOpenMenu(openMenu === "zoom" ? null : "zoom")}
      />

      {/* 5. FPS */}
      <StatusSegment
        testId="status-segment-fps"
        label="FPS"
        value={String(fps)}
        title="Frames per second (preview runtime)"
      />

      {/* 6. Build — opens the real Export Rust modal (TASK-89: the old
          Rebuild / Open Build Output items had no backend route and the
          Ready/Building status was a timer, so both were removed). */}
      <StatusSegment
        testId="status-segment-build"
        label="Build"
        value="Export Rust"
        title="Export Rust project (opens the export dialog)"
        onClick={props.onExportRust ? () => props.onExportRust?.() : undefined}
      />

      {/* ── Inline dropdowns ─────────────────────────────────────────────── */}
      {openMenu === "zoom" && (
        <div
          className="status-segment-dropdown"
          role="menu"
          data-testid="status-zoom-dropdown"
        >
          {ZOOM_PRESETS.map((preset) => (
            <button
              key={preset.value}
              type="button"
              role="menuitem"
              className="menu-item"
              data-testid={`status-zoom-option-${preset.label.replace("%", "")}`}
              onClick={() => handleZoomPick(preset.value)}
            >
              <span>{preset.label}</span>
              <span className="menu-item-shortcut">
                {Math.abs(zoom - preset.value) < 0.001 ? "●" : ""}
              </span>
            </button>
          ))}
          <MenuSeparator />
          <button
            type="button"
            role="menuitem"
            className="menu-item"
            data-testid="status-zoom-fit"
            onClick={handleFit}
          >
            <span>Fit</span>
            <span className="menu-item-shortcut">F</span>
          </button>
        </div>
      )}
    </div>
  );
}
