/**
 * User-panel composition extracted from `useSceneHandlers`
 * (TASK-737, R26 b16).
 *
 * Floating/docked panels, dock resize deltas, panel visibility
 * toggles (AI, validation center, tilesets, auto-layer and the
 * studios), viewport reset/fit, dock/fullscreen toggles, the AI
 * submit/apply entry and the canvas drag-over/drop highlight used
 * to inline in the root hook between the asset handlers and the
 * return bag. They now live here whole over narrow layout deps —
 * no document mutation, no navigation guards (validation-center
 * navigation, mode switches and play toggling stay in the hook,
 * where the TASK-28 guarded entries live). The hook only composes
 * this controller; public `SceneHandlers` callbacks are unchanged.
 *
 * Canvas events are structural (`CanvasDragEventLike`, method
 * syntax for bivariance at the wiring boundary): the browser
 * `React.DragEvent` satisfies them, and the headless proof drives
 * the exact object with fakes — no DOM `Node` global is assumed
 * (the related-target containment check degrades to "outside"
 * where `Node` does not exist, outside the browser).
 *
 * Headless by design (same harness as
 * `document-lifecycle-controller.test.ts`): every seam is an
 * injected dep, so `panel-composition-controller.test.ts` proves
 * the exact object the hook wires against deferred fakes.
 */
import type {
  DockableRegion,
  FloatingPanelState,
  PanelId,
} from "./useDockPrefs";
import type { DispatchResult } from "./scene-state-controller";
import type { ToastSeverity } from "./useToasts";

/** Scene dispatch the AI surface submits/applies through. */
export type PanelSceneDispatch = (envelope: object) => Promise<DispatchResult>;

/** Dock prefs slice the composition reads fresh at call time. */
export interface PanelDockPrefsSnapshot {
  left: { width: number };
  right: { width: number; topHeight: number };
  bottom: { height: number };
  statusBar: { height: number };
  floats: Partial<Record<PanelId, FloatingPanelState>>;
}

/** Minimal tileset surface the select handler reads. */
export interface PanelTilesetLike {
  id: string;
}

/** Structural canvas drag/drop event (browser events satisfy it). */
export interface CanvasDragEventLike {
  dataTransfer: {
    types: ReadonlyArray<string>;
    dropEffect: string;
    getData(format: string): string;
  };
  relatedTarget: unknown;
  currentTarget: {
    contains(other: unknown): boolean;
    getBoundingClientRect(): { left: number; top: number };
  };
  clientX: number;
  clientY: number;
  preventDefault(): void;
}

export interface PanelCompositionDeps {
  getDockPrefs: () => PanelDockPrefsSnapshot;
  removeFloat: (panelId: PanelId) => void;
  setFloatRect: (panelId: PanelId, rect: FloatingPanelState) => void;
  movePanelTo: (panelId: PanelId, target: DockableRegion) => void;
  setFocusedFloatingPanel: (id: PanelId | null) => void;
  getFocusedFloatingPanel: () => PanelId | null;
  /** Window size for float origins; `null` where there is no window. */
  getWindowSize: () => { width: number; height: number } | null;
  /** Clock reading stamped on float rects (`last_floated_at`). */
  now: () => number;
  setLeftWidth: (w: number) => void;
  setRightWidth: (w: number) => void;
  setBottomHeight: (h: number) => void;
  setStatusBarHeight: (h: number) => void;
  setRightTopHeight: (h: number) => void;
  toggleLeft: () => void;
  toggleOutline: () => void;
  toggleProperties: () => void;
  toggleBottom: () => void;
  toggleFullscreen: () => void;
  setAiPanelOpen: (updater: (prev: boolean) => boolean) => void;
  setValidationCenterOpen: (updater: (prev: boolean) => boolean) => void;
  setTilesetPanelOpen: (updater: (prev: boolean) => boolean) => void;
  setSelectedTilesetId: (id: string | null) => void;
  setAutoLayerPanelOpen: (updater: (prev: boolean) => boolean) => void;
  setRigStudioOpen: (updater: (prev: boolean) => boolean) => void;
  setAtlasStudioOpen: (updater: (prev: boolean) => boolean) => void;
  setSpriteStudioOpen: (updater: (prev: boolean) => boolean) => void;
  setSoundStudioOpen: (updater: (prev: boolean) => boolean) => void;
  setPhysicsStudioOpen: (updater: (prev: boolean) => boolean) => void;
  setIlluminationStudioOpen: (updater: (prev: boolean) => boolean) => void;
  setLocalizationStudioOpen: (updater: (prev: boolean) => boolean) => void;
  setScreenFlowStudioOpen: (updater: (prev: boolean) => boolean) => void;
  setEnabledSources: (updater: (prev: Set<string>) => Set<string>) => void;
  setApplyingIds: (updater: (prev: Set<string>) => Set<string>) => void;
  setIsDragOverCanvas: (over: boolean) => void;
  submitAI: (dispatch: PanelSceneDispatch) => Promise<void>;
  applyProposal: (
    proposalId: string,
    dispatch: PanelSceneDispatch,
  ) => Promise<void>;
  getSceneDispatch: () => PanelSceneDispatch;
  resetViewport: () => void;
  fitViewport: () => void;
  placeInstance: (
    assetId: string,
    translation: { x: number; y: number },
  ) => Promise<void>;
  getCanvasViewport: () => { zoom: number; pan: { x: number; y: number } };
  addToast: (message: string, severity?: ToastSeverity) => unknown;
}

/**
 * User-panel composition (floats, resize, toggles, canvas drop
 * highlight). Stateless: every method reads fresh layout through
 * its deps. Bodies are the pre-extraction hook handlers verbatim,
 * with context reads routed through the deps.
 */
export class PanelCompositionController {
  private readonly deps: PanelCompositionDeps;

  constructor(deps: PanelCompositionDeps) {
    this.deps = deps;
  }

  // ── Canvas drag-drop ──────────────────────────────────────────
  canvasDragOver = (e: CanvasDragEventLike): void => {
    if (
      e.dataTransfer.types.includes("application/x-bevy-asset-id") ||
      e.dataTransfer.types.includes("Files")
    ) {
      e.preventDefault();
      e.dataTransfer.dropEffect = "copy";
      this.deps.setIsDragOverCanvas(true);
    }
  };

  canvasDragLeave = (e: CanvasDragEventLike): void => {
    const related = e.relatedTarget;
    if (
      related != null &&
      typeof Node !== "undefined" &&
      related instanceof Node &&
      e.currentTarget.contains(related)
    ) {
      return;
    }
    this.deps.setIsDragOverCanvas(false);
  };

  canvasDrop = async (e: CanvasDragEventLike): Promise<void> => {
    const { setIsDragOverCanvas, getCanvasViewport, placeInstance, addToast } =
      this.deps;
    e.preventDefault();
    setIsDragOverCanvas(false);
    const assetId = e.dataTransfer.getData("application/x-bevy-asset-id");
    if (!assetId) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const viewport = getCanvasViewport();
    const translation = {
      x: (e.clientX - rect.left - viewport.pan.x) / viewport.zoom,
      y: (e.clientY - rect.top - viewport.pan.y) / viewport.zoom,
    };
    try {
      await placeInstance(assetId, translation);
    } catch (err) {
      addToast(`Drop failed: ${err}`, "error");
    }
  };

  // ── Floating panel management ─────────────────────────────────
  floatPanel = (panelId: PanelId): void => {
    const {
      getDockPrefs,
      removeFloat,
      setFloatRect,
      setFocusedFloatingPanel,
      getWindowSize,
      now,
    } = this.deps;
    const prefs = getDockPrefs();
    const existing = prefs.floats[panelId];
    if (existing) {
      removeFloat(panelId);
      return;
    }
    const width =
      panelId === "bottom"
        ? 720
        : Math.max(280, prefs.left.width || prefs.right.width || 320);
    const height = panelId === "bottom" ? 280 : 420;
    const windowSize = getWindowSize();
    const rect: FloatingPanelState = {
      x:
        windowSize === null
          ? 64
          : Math.max(0, Math.floor(windowSize.width * 0.06)),
      y:
        windowSize === null
          ? 64
          : Math.max(0, Math.floor(windowSize.height * 0.08)),
      width,
      height,
      last_floated_at: now(),
    };
    setFloatRect(panelId, rect);
    setFocusedFloatingPanel(panelId);
  };

  dockFloatingPanel = (panelId: PanelId): void => {
    const { removeFloat, getFocusedFloatingPanel, setFocusedFloatingPanel } =
      this.deps;
    removeFloat(panelId);
    if (getFocusedFloatingPanel() === panelId) {
      setFocusedFloatingPanel(null);
    }
  };

  movePanel = (panelId: PanelId, target: DockableRegion): void => {
    this.deps.movePanelTo(panelId, target);
  };

  // ── Dock resize ───────────────────────────────────────────────
  resizeLeft = (delta: number): void => {
    this.deps.setLeftWidth(this.deps.getDockPrefs().left.width + delta);
  };

  resizeRight = (delta: number): void => {
    this.deps.setRightWidth(this.deps.getDockPrefs().right.width - delta);
  };

  resizeBottom = (delta: number): void => {
    this.deps.setBottomHeight(this.deps.getDockPrefs().bottom.height - delta);
  };

  resizeStatusBar = (delta: number): void => {
    this.deps.setStatusBarHeight(
      this.deps.getDockPrefs().statusBar.height - delta,
    );
  };

  resizeRightSplit = (deltaPx: number): void => {
    const prefs = this.deps.getDockPrefs();
    const pctDelta = (deltaPx / Math.max(prefs.right.width, 200)) * 50;
    this.deps.setRightTopHeight(prefs.right.topHeight + pctDelta);
  };

  // ── AI panel toggles ──────────────────────────────────────────
  toggleAI = (): void => {
    this.deps.setAiPanelOpen((prev: boolean) => !prev);
  };

  contextToggle = (sourceName: string, enabled: boolean): void => {
    this.deps.setEnabledSources((prev) => {
      const next = new Set(prev);
      if (enabled) {
        next.add(sourceName);
      } else {
        next.delete(sourceName);
      }
      return next;
    });
  };

  toggleValidationCenter = (): void => {
    this.deps.setValidationCenterOpen((prev: boolean) => !prev);
  };

  toggleTileset = (): void => {
    this.deps.setTilesetPanelOpen((prev: boolean) => !prev);
  };

  selectTileset = (tileset: PanelTilesetLike): void => {
    this.deps.setSelectedTilesetId(tileset.id);
  };

  toggleAutoLayer = (): void => {
    this.deps.setAutoLayerPanelOpen((prev: boolean) => !prev);
  };

  toggleRigStudio = (): void => {
    this.deps.setRigStudioOpen((prev: boolean) => !prev);
  };

  toggleAtlasStudio = (): void => {
    this.deps.setAtlasStudioOpen((prev: boolean) => !prev);
  };

  toggleSpriteStudio = (): void => {
    this.deps.setSpriteStudioOpen((prev: boolean) => !prev);
  };

  toggleSoundStudio = (): void => {
    this.deps.setSoundStudioOpen((prev: boolean) => !prev);
  };

  togglePhysicsStudio = (): void => {
    this.deps.setPhysicsStudioOpen((prev: boolean) => !prev);
  };

  toggleIlluminationStudio = (): void => {
    this.deps.setIlluminationStudioOpen((prev: boolean) => !prev);
  };

  toggleLocalizationStudio = (): void => {
    this.deps.setLocalizationStudioOpen((prev: boolean) => !prev);
  };

  toggleScreenFlowStudio = (): void => {
    this.deps.setScreenFlowStudioOpen((prev: boolean) => !prev);
  };

  submitAI = async (): Promise<void> => {
    await this.deps.submitAI(this.deps.getSceneDispatch());
  };

  applyProposal = async (proposalId: string): Promise<void> => {
    const { setApplyingIds, applyProposal, getSceneDispatch } = this.deps;
    setApplyingIds((prev) => new Set([...prev, proposalId]));
    try {
      await applyProposal(proposalId, getSceneDispatch());
    } finally {
      setApplyingIds((prev) => {
        const next = new Set(prev);
        next.delete(proposalId);
        return next;
      });
    }
  };

  // ── Viewport ──────────────────────────────────────────────────
  resetViewport = (): void => {
    this.deps.resetViewport();
  };

  fitViewport = (): void => {
    this.deps.fitViewport();
  };

  // ── Dock toggles ──────────────────────────────────────────────
  toggleLeftDock = (): void => {
    this.deps.toggleLeft();
  };

  toggleOutlineDock = (): void => {
    this.deps.toggleOutline();
  };

  togglePropertiesDock = (): void => {
    this.deps.toggleProperties();
  };

  toggleBottomDock = (): void => {
    this.deps.toggleBottom();
  };

  toggleFullscreen = (): void => {
    this.deps.toggleFullscreen();
  };
}
