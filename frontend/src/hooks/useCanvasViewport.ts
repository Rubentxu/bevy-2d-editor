import { useCallback, useEffect, useSyncExternalStore } from "react";

interface Point {
  x: number;
  y: number;
}

interface CanvasViewportState {
  zoom: number;
  pan: Point;
  worldPos: Point | null;
}

const DEFAULT_STATE: CanvasViewportState = {
  zoom: 1,
  pan: { x: 0, y: 0 },
  worldPos: null,
};

let state = DEFAULT_STATE;
const subscribers = new Set<() => void>();
let listenerCount = 0;
let cleanupListeners: (() => void) | null = null;

function subscribe(listener: () => void) {
  subscribers.add(listener);
  return () => subscribers.delete(listener);
}

function updateState(next: CanvasViewportState) {
  state = next;
  subscribers.forEach((listener) => listener());
}

function patchState(patch: Partial<CanvasViewportState>) {
  updateState({ ...state, ...patch });
}

function clampZoom(zoom: number) {
  return Math.min(4, Math.max(0.25, zoom));
}

function canvasWrapper() {
  return document.querySelector<HTMLElement>(".canvas-container");
}

function attachListeners() {
  // TASK-167: pointer events delegated on window in capture phase,
  // re-resolving the live `.canvas-container` per event. Two reasons,
  // both proven for entity drag in TASK-157: (1) winit preventDefaults
  // pointerdown at the Bevy canvas and suppresses the compatibility
  // mouse events, so wrapper mousedown/mousemove never fire over the
  // canvas and Space+drag cannot pan; (2) the dock layout can replace
  // the canvas DOM node after mount, stranding listeners bound to a
  // detached container. Same pattern as CanvasEntityDrag.
  let spaceHeld = false;
  let panning = false;
  let lastPointer: Point | null = null;

  const insideCanvas = (event: Event) => {
    const target = event.target as HTMLElement | null;
    return target?.closest?.(".canvas-container") ?? null;
  };

  const updateWorldPos = (clientX: number, clientY: number) => {
    const wrapper = canvasWrapper();
    if (!wrapper) return;
    const rect = wrapper.getBoundingClientRect();
    patchState({
      worldPos: {
        x: (clientX - rect.left - state.pan.x) / state.zoom,
        y: (clientY - rect.top - state.pan.y) / state.zoom,
      },
    });
  };

  const onWheel = (event: WheelEvent) => {
    const wrapper = insideCanvas(event);
    if (!wrapper) return;
    event.preventDefault();
    const rect = wrapper.getBoundingClientRect();
    const oldZoom = state.zoom;
    const nextZoom = clampZoom(oldZoom * (event.deltaY < 0 ? 1.1 : 0.9));
    const worldX = (event.clientX - rect.left - state.pan.x) / oldZoom;
    const worldY = (event.clientY - rect.top - state.pan.y) / oldZoom;
    updateState({
      zoom: nextZoom,
      pan: {
        x: event.clientX - rect.left - worldX * nextZoom,
        y: event.clientY - rect.top - worldY * nextZoom,
      },
      worldPos: { x: worldX, y: worldY },
    });
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.code === "Space") {
      spaceHeld = true;
      canvasWrapper()?.classList.add("pan-ready");
    }
  };

  const onKeyUp = (event: KeyboardEvent) => {
    if (event.code === "Space") {
      spaceHeld = false;
      panning = false;
      lastPointer = null;
      canvasWrapper()?.classList.remove("pan-ready", "panning");
    }
  };

  const onPointerDown = (event: PointerEvent) => {
    if (!spaceHeld && event.button !== 1) return;
    const wrapper = insideCanvas(event);
    if (!wrapper) return;
    event.preventDefault();
    panning = true;
    lastPointer = { x: event.clientX, y: event.clientY };
    wrapper.classList.add("panning");
  };

  const onPointerMove = (event: PointerEvent) => {
    if (panning && lastPointer) {
      patchState({
        pan: {
          x: state.pan.x + event.clientX - lastPointer.x,
          y: state.pan.y + event.clientY - lastPointer.y,
        },
      });
      lastPointer = { x: event.clientX, y: event.clientY };
      updateWorldPos(event.clientX, event.clientY);
    } else if (insideCanvas(event)) {
      updateWorldPos(event.clientX, event.clientY);
    }
  };

  const stopPanning = () => {
    panning = false;
    lastPointer = null;
    canvasWrapper()?.classList.remove("panning");
  };

  window.addEventListener("wheel", onWheel, { passive: false, capture: true });
  window.addEventListener("pointerdown", onPointerDown, true);
  window.addEventListener("pointermove", onPointerMove, true);
  window.addEventListener("pointerup", stopPanning, true);
  window.addEventListener("pointercancel", stopPanning, true);
  window.addEventListener("keydown", onKeyDown);
  window.addEventListener("keyup", onKeyUp);

  return () => {
    window.removeEventListener("wheel", onWheel, { capture: true });
    window.removeEventListener("pointerdown", onPointerDown, true);
    window.removeEventListener("pointermove", onPointerMove, true);
    window.removeEventListener("pointerup", stopPanning, true);
    window.removeEventListener("pointercancel", stopPanning, true);
    window.removeEventListener("keydown", onKeyDown);
    window.removeEventListener("keyup", onKeyUp);
    canvasWrapper()?.classList.remove("pan-ready", "panning");
  };
}

export function useCanvasViewport() {
  const viewport = useSyncExternalStore(
    subscribe,
    () => state,
    () => DEFAULT_STATE,
  );

  useEffect(() => {
    listenerCount += 1;
    if (listenerCount === 1) cleanupListeners = attachListeners();
    return () => {
      listenerCount -= 1;
      if (listenerCount === 0) {
        cleanupListeners?.();
        cleanupListeners = null;
      }
    };
  }, []);

  const setZoom = useCallback((zoom: number) => {
    patchState({ zoom: clampZoom(zoom) });
  }, []);

  const setPan = useCallback((pan: Point) => {
    patchState({ pan });
  }, []);

  const reset = useCallback(() => {
    updateState({ ...DEFAULT_STATE, pan: { ...DEFAULT_STATE.pan } });
  }, []);

  const fitToContent = useCallback(() => {
    const wrapper = canvasWrapper();
    const canvas = wrapper?.querySelector<HTMLCanvasElement>("#bevy-canvas");
    if (!wrapper || !canvas) {
      reset();
      return;
    }
    const rect = wrapper.getBoundingClientRect();
    const width = canvas.width || rect.width;
    const height = canvas.height || rect.height;
    const zoom = clampZoom(Math.min(rect.width / width, rect.height / height));
    updateState({
      zoom,
      pan: {
        x: (rect.width - width * zoom) / 2,
        y: (rect.height - height * zoom) / 2,
      },
      worldPos: null,
    });
  }, [reset]);

  return {
    ...viewport,
    setZoom,
    setPan,
    reset,
    fitToContent,
  };
}
