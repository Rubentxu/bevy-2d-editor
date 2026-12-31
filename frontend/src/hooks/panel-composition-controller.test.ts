/**
 * Headless node proof for user-panel composition (TASK-737,
 * R26 b16). Bundled and run by the shared TASK-403 Node runner,
 * same harness as `document-lifecycle-controller.test.ts`.
 *
 * Why this layer: floats, dock resize, panel toggles and the
 * canvas drag highlight used to inline in `useSceneHandlers`;
 * they now live in `PanelCompositionController` — the exact
 * object the hook wires — so the layout math (float rects,
 * resize deltas, split percentage) and toggle semantics are
 * proven here against deferred fakes. Guarded navigation
 * (validation-center navigate, mode switches) stays in the hook
 * and is not exercised here beyond the toggle it shares a bag
 * with; the related-target containment branch of drag-leave
 * needs a DOM `Node`, so headless it degrades to the outside
 * path (the browser journeys cover the inside path).
 *
 * Scenarios:
 * - float: existing rect unfloats; new rect sizes bottom vs
 *   side panels, origins at 6%/8% (64px without a window),
 *   stamped with the pinned clock and focused
 * - dock/move: remove + focus clear only when focused; move
 *   passes through
 * - resize: left adds, right/bottom/status subtract, split
 *   converts px to a percentage of the right width (200 floor)
 * - toggles: boolean updaters flip; context sources add/remove
 *   on a copied set; tileset select forwards the id; dock and
 *   fullscreen toggles pass through; viewport reset/fit pass
 * - AI: submit receives the scene dispatch; apply tracks the
 *   applying set and always settles it (even on throw)
 * - canvas: drag-over only for asset/Files payloads; drag-leave
 *   outside clears; drop computes world translation and places,
 *   failures toast
 */

import {
  PanelCompositionController,
  type CanvasDragEventLike,
  type PanelCompositionDeps,
  type PanelDockPrefsSnapshot,
} from "./panel-composition-controller";
import type { FloatingPanelState, PanelId } from "./useDockPrefs";
import type { DispatchResult } from "./scene-state-controller";

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(
      `assertion failed: ${label}\n  actual:   ${a}\n  expected: ${e}`,
    );
  }
  console.log(`ok ${assertions} - ${label}`);
}

interface Toast {
  message: string;
  severity: string | undefined;
}

function defaultPrefs(
  overrides: Partial<PanelDockPrefsSnapshot> = {},
): PanelDockPrefsSnapshot {
  return {
    left: { width: 300 },
    right: { width: 340, topHeight: 40 },
    bottom: { height: 180 },
    statusBar: { height: 24 },
    floats: {},
    ...overrides,
  };
}

interface Harness {
  controller: PanelCompositionController;
  events: string[];
  toasts: Toast[];
  floatsSet: Array<[PanelId, FloatingPanelState]>;
  updaters: Record<string, Array<(prev: never) => never>>;
  applying: Set<string>;
  placed: Array<[string, { x: number; y: number }]>;
  setPrefs: (next: PanelDockPrefsSnapshot) => void;
  setFocused: (next: PanelId | null) => void;
  setWindowSize: (next: { width: number; height: number } | null) => void;
  setPlaceBehavior: (fn: (id: string) => Promise<void>) => void;
  setApplyBehavior: (fn: () => Promise<void>) => void;
  submittedDispatches: number;
}

function makeHarness(tweak: Partial<PanelCompositionDeps> = {}): Harness {
  const events: string[] = [];
  const toasts: Toast[] = [];
  const floatsSet: Array<[PanelId, FloatingPanelState]> = [];
  const updaters: Record<string, Array<(prev: never) => never>> = {};
  const recordUpdater =
    (name: string) =>
    (updater: (prev: never) => never): void => {
      (updaters[name] ??= []).push(updater);
      events.push(name);
    };
  let prefs = defaultPrefs();
  let focusedPanel: PanelId | null = null;
  let windowSize: { width: number; height: number } | null = {
    width: 1000,
    height: 800,
  };
  let placeImpl: (id: string) => Promise<void> = async () => undefined;
  let applyImpl: () => Promise<void> = async () => undefined;
  let applying = new Set<string>();
  const placed: Array<[string, { x: number; y: number }]> = [];
  let submittedDispatches = 0;
  const sceneDispatch = async (
    _envelope: object,
  ): Promise<DispatchResult> => ({});
  const deps: PanelCompositionDeps = {
    getDockPrefs: () => prefs,
    removeFloat: (panelId) => events.push(`removeFloat:${panelId}`),
    setFloatRect: (panelId, rect) => {
      floatsSet.push([panelId, rect]);
      events.push(`setFloatRect:${panelId}`);
    },
    movePanelTo: (panelId, target) =>
      events.push(`movePanel:${panelId}->${target}`),
    setFocusedFloatingPanel: (id) => {
      focusedPanel = id;
      events.push(`focus:${String(id)}`);
    },
    getFocusedFloatingPanel: () => focusedPanel,
    getWindowSize: () => windowSize,
    now: () => 777,
    setLeftWidth: (w) => events.push(`leftWidth:${w}`),
    setRightWidth: (w) => events.push(`rightWidth:${w}`),
    setBottomHeight: (h) => events.push(`bottomHeight:${h}`),
    setStatusBarHeight: (h) => events.push(`statusBarHeight:${h}`),
    setRightTopHeight: (h) => events.push(`rightTopHeight:${h}`),
    toggleLeft: () => events.push("toggleLeft"),
    toggleOutline: () => events.push("toggleOutline"),
    toggleProperties: () => events.push("toggleProperties"),
    toggleBottom: () => events.push("toggleBottom"),
    toggleFullscreen: () => events.push("toggleFullscreen"),
    setAiPanelOpen: recordUpdater("ai"),
    setValidationCenterOpen: recordUpdater("validation"),
    setTilesetPanelOpen: recordUpdater("tileset"),
    setSelectedTilesetId: (id) => events.push(`tilesetId:${String(id)}`),
    setAutoLayerPanelOpen: recordUpdater("autoLayer"),
    setRigStudioOpen: recordUpdater("rig"),
    setAtlasStudioOpen: recordUpdater("atlas"),
    setSpriteStudioOpen: recordUpdater("sprite"),
    setSoundStudioOpen: recordUpdater("sound"),
    setPhysicsStudioOpen: recordUpdater("physics"),
    setIlluminationStudioOpen: recordUpdater("illumination"),
    setLocalizationStudioOpen: recordUpdater("localization"),
    setScreenFlowStudioOpen: recordUpdater("screenflow"),
    setEnabledSources: recordUpdater("sources"),
    setApplyingIds: (updater) => {
      applying = updater(applying);
      events.push("applying");
    },
    setIsDragOverCanvas: (over) => events.push(`dragOver:${over}`),
    submitAI: async (dispatch) => {
      if (dispatch === sceneDispatch) submittedDispatches += 1;
      events.push("submitAI");
    },
    applyProposal: async () => {
      events.push("applyProposal");
      await applyImpl();
    },
    getSceneDispatch: () => sceneDispatch,
    resetViewport: () => events.push("resetViewport"),
    fitViewport: () => events.push("fitViewport"),
    placeInstance: async (assetId, translation) => {
      placed.push([assetId, translation]);
      events.push("placeInstance");
      await placeImpl(assetId);
    },
    getCanvasViewport: () => ({ zoom: 2, pan: { x: 10, y: 20 } }),
    addToast: (message, severity) => {
      toasts.push({ message, severity });
    },
    ...tweak,
  } as PanelCompositionDeps;
  return {
    controller: new PanelCompositionController(deps),
    events,
    toasts,
    floatsSet,
    updaters,
    get applying() {
      return applying;
    },
    placed,
    setPrefs: (next) => {
      prefs = next;
    },
    setFocused: (next) => {
      focusedPanel = next;
    },
    setWindowSize: (next) => {
      windowSize = next;
    },
    setPlaceBehavior: (fn) => {
      placeImpl = fn;
    },
    setApplyBehavior: (fn) => {
      applyImpl = fn;
    },
    get submittedDispatches() {
      return submittedDispatches;
    },
  };
}

function dragEvent(
  overrides: Partial<CanvasDragEventLike> = {},
): CanvasDragEventLike & { prevented: boolean; dropEffect: string } {
  const fake = {
    prevented: false,
    dropEffect: "none",
    dataTransfer: {
      types: [] as string[],
      get dropEffect() {
        return fake.dropEffect;
      },
      set dropEffect(value: string) {
        fake.dropEffect = value;
      },
      getData: (_format: string) => "",
    },
    relatedTarget: null as unknown,
    currentTarget: {
      contains: (_other: unknown) => false,
      getBoundingClientRect: () => ({ left: 100, top: 50 }),
    },
    clientX: 0,
    clientY: 0,
    preventDefault: () => {
      fake.prevented = true;
    },
    ...overrides,
  };
  return fake as CanvasDragEventLike & {
    prevented: boolean;
    dropEffect: string;
  };
}

async function main(): Promise<void> {
  // ── float / dock / move ───────────────────────────────────────
  {
    const h = makeHarness();
    const existing: FloatingPanelState = {
      x: 1,
      y: 2,
      width: 300,
      height: 200,
      last_floated_at: 5,
    };
    h.setPrefs(defaultPrefs({ floats: { assets: existing } }));
    h.controller.floatPanel("assets");
    eq(
      h.events,
      ["removeFloat:assets"],
      "floatPanel: already-floated panel unfloats instead of restacking",
    );
    eq(
      h.floatsSet,
      [],
      "floatPanel: unfloat writes no rect and steals no focus",
    );
  }
  {
    const h = makeHarness();
    h.controller.floatPanel("outline");
    eq(
      h.floatsSet,
      [
        [
          "outline",
          { x: 60, y: 64, width: 300, height: 420, last_floated_at: 777 },
        ],
      ],
      "floatPanel: side panel sizes from left dock, origin 6%/8%, pinned stamp",
    );
    eq(
      h.events,
      ["setFloatRect:outline", "focus:outline"],
      "floatPanel: new float is rect-written then focused",
    );
    const h2 = makeHarness();
    h2.controller.floatPanel("bottom");
    eq(
      h2.floatsSet,
      [
        [
          "bottom",
          { x: 60, y: 64, width: 720, height: 280, last_floated_at: 777 },
        ],
      ],
      "floatPanel: bottom panel gets the wide/short rect",
    );
    const h3 = makeHarness();
    h3.setPrefs(
      defaultPrefs({ left: { width: 0 }, right: { width: 0, topHeight: 40 } }),
    );
    h3.setWindowSize(null);
    h3.controller.floatPanel("properties");
    eq(
      h3.floatsSet,
      [
        [
          "properties",
          { x: 64, y: 64, width: 320, height: 420, last_floated_at: 777 },
        ],
      ],
      "floatPanel: zero widths fall back to 320; no window origins at 64",
    );
    const h4 = makeHarness();
    h4.setPrefs(
      defaultPrefs({
        left: { width: 100 },
        right: { width: 340, topHeight: 40 },
      }),
    );
    h4.controller.floatPanel("assets");
    check(
      h4.floatsSet[0][1].width === 280,
      "floatPanel: narrow docks clamp the float width to the 280 floor",
    );
  }
  {
    const h = makeHarness();
    h.setFocused("assets");
    h.controller.dockFloatingPanel("assets");
    eq(
      h.events,
      ["removeFloat:assets", "focus:null"],
      "dockFloatingPanel: focused panel docks and clears focus",
    );
    const h2 = makeHarness();
    h2.setFocused("outline");
    h2.controller.dockFloatingPanel("assets");
    eq(
      h2.events,
      ["removeFloat:assets"],
      "dockFloatingPanel: unfocused panel docks without touching focus",
    );
    h2.controller.movePanel("assets", "right");
    eq(
      h2.events,
      ["removeFloat:assets", "movePanel:assets->right"],
      "movePanel: region move passes through untouched",
    );
  }

  // ── resize ────────────────────────────────────────────────────
  {
    const h = makeHarness();
    h.controller.resizeLeft(15);
    h.controller.resizeRight(15);
    h.controller.resizeBottom(-30);
    h.controller.resizeStatusBar(5);
    eq(
      h.events,
      [
        "leftWidth:315",
        "rightWidth:325",
        "bottomHeight:210",
        "statusBarHeight:19",
      ],
      "resize: left adds the delta, right/bottom/status subtract it",
    );
    const h2 = makeHarness();
    h2.controller.resizeRightSplit(68);
    eq(
      h2.events,
      ["rightTopHeight:50"],
      "resizeRightSplit: px delta becomes a percentage of right width",
    );
    const h3 = makeHarness();
    h3.setPrefs(defaultPrefs({ right: { width: 100, topHeight: 40 } }));
    h3.controller.resizeRightSplit(40);
    eq(
      h3.events,
      ["rightTopHeight:50"],
      "resizeRightSplit: width divisor floors at 200px",
    );
  }

  // ── toggles / viewport / dock switches ────────────────────────
  {
    const h = makeHarness();
    h.controller.toggleAI();
    h.controller.toggleValidationCenter();
    h.controller.toggleTileset();
    h.controller.toggleAutoLayer();
    h.controller.toggleRigStudio();
    h.controller.toggleAtlasStudio();
    h.controller.toggleSpriteStudio();
    h.controller.toggleSoundStudio();
    h.controller.togglePhysicsStudio();
    h.controller.toggleIlluminationStudio();
    h.controller.toggleLocalizationStudio();
    h.controller.toggleScreenFlowStudio();
    const flipped = Object.values(h.updaters).map((list) =>
      list.map((fn) => (fn as unknown as (p: boolean) => boolean)(true)),
    );
    check(
      flipped.length === 12 && flipped.every((list) => list[0] === false),
      "toggles: every panel toggle flips via a prev-updater",
    );
    h.controller.selectTileset({ id: "tileset-9" });
    check(
      h.events.includes("tilesetId:tileset-9"),
      "selectTileset: forwards the tileset id",
    );
    h.controller.contextToggle("docs", true);
    h.controller.contextToggle("docs", false);
    const sourceUpdaters = h.updaters["sources"] as unknown as Array<
      (prev: Set<string>) => Set<string>
    >;
    const base = new Set<string>(["keep"]);
    const added = sourceUpdaters[0](base);
    const removed = sourceUpdaters[1](added);
    check(
      added.has("docs") && added.has("keep") && base.has("docs") === false,
      "contextToggle: enable adds on a copied set (input untouched)",
    );
    check(
      !removed.has("docs") && removed.has("keep"),
      "contextToggle: disable removes only that source",
    );
  }
  {
    const h = makeHarness();
    h.controller.toggleLeftDock();
    h.controller.toggleOutlineDock();
    h.controller.togglePropertiesDock();
    h.controller.toggleBottomDock();
    h.controller.toggleFullscreen();
    h.controller.resetViewport();
    h.controller.fitViewport();
    eq(
      h.events,
      [
        "toggleLeft",
        "toggleOutline",
        "toggleProperties",
        "toggleBottom",
        "toggleFullscreen",
        "resetViewport",
        "fitViewport",
      ],
      "dock/viewport/fullscreen toggles pass through in order",
    );
  }

  // ── AI submit / apply ─────────────────────────────────────────
  {
    const h = makeHarness();
    await h.controller.submitAI();
    check(
      h.submittedDispatches === 1,
      "submitAI: submits through the live scene dispatch",
    );
    await h.controller.applyProposal("p1");
    eq(
      [...h.applying],
      [],
      "applyProposal: applying set settles empty after success",
    );
    check(
      h.events.filter((e) => e === "applying").length === 2,
      "applyProposal: applying set written on entry and on settle",
    );
    const h2 = makeHarness();
    h2.setApplyBehavior(async () => {
      throw new Error("proposal refused");
    });
    let caught: unknown = null;
    try {
      await h2.controller.applyProposal("p2");
    } catch (e) {
      caught = e;
    }
    check(
      caught instanceof Error && caught.message === "proposal refused",
      "applyProposal: refusal still propagates to the caller",
    );
    eq(
      [...h2.applying],
      [],
      "applyProposal: applying set settles empty even on throw (finally)",
    );
  }

  // ── canvas drag-over / leave / drop ───────────────────────────
  {
    const h = makeHarness();
    const assetDrag = dragEvent({
      dataTransfer: {
        types: ["application/x-bevy-asset-id"],
        dropEffect: "none",
        getData: () => "",
      },
    });
    h.controller.canvasDragOver(assetDrag);
    check(
      assetDrag.prevented === true &&
        assetDrag.dataTransfer.dropEffect === "copy" &&
        h.events.includes("dragOver:true"),
      "dragOver: asset payload prevents default, copies and highlights",
    );
    const filesDrag = dragEvent({
      dataTransfer: {
        types: ["Files"],
        dropEffect: "none",
        getData: () => "",
      },
    });
    h.controller.canvasDragOver(filesDrag);
    check(
      filesDrag.prevented === true,
      "dragOver: Files payload also highlights the canvas",
    );
    const textDrag = dragEvent({
      dataTransfer: {
        types: ["text/plain"],
        dropEffect: "none",
        getData: () => "",
      },
    });
    const before = h.events.length;
    h.controller.canvasDragOver(textDrag);
    check(
      textDrag.prevented === false && h.events.length === before,
      "dragOver: unrelated payloads are ignored entirely",
    );
    h.controller.canvasDragLeave(dragEvent({ relatedTarget: null }));
    check(
      h.events[h.events.length - 1] === "dragOver:false",
      "dragLeave: leaving to null clears the highlight",
    );
    h.controller.canvasDragLeave(
      dragEvent({ relatedTarget: { not: "a DOM node" } }),
    );
    check(
      h.events[h.events.length - 1] === "dragOver:false",
      "dragLeave: outside target clears the highlight (headless Node-absent path)",
    );
  }
  {
    const h = makeHarness();
    const emptyDrop = dragEvent({
      clientX: 130,
      clientY: 90,
    });
    await h.controller.canvasDrop(emptyDrop);
    check(
      emptyDrop.prevented === true &&
        h.events.includes("dragOver:false") &&
        h.placed.length === 0,
      "drop: no asset id clears the highlight and places nothing",
    );
    const drop = dragEvent({
      clientX: 130,
      clientY: 90,
      dataTransfer: {
        types: ["application/x-bevy-asset-id"],
        dropEffect: "copy",
        getData: (format: string) =>
          format === "application/x-bevy-asset-id" ? "asset-7" : "",
      },
    });
    await h.controller.canvasDrop(drop);
    eq(
      h.placed,
      [["asset-7", { x: 10, y: 10 }]],
      "drop: world translation is (client - rect - pan) / zoom",
    );
    eq(h.toasts, [], "drop: successful placement stays silent");
    const h2 = makeHarness();
    h2.setPlaceBehavior(async () => {
      throw new Error("placement refused");
    });
    const failing = dragEvent({
      clientX: 130,
      clientY: 90,
      dataTransfer: {
        types: ["application/x-bevy-asset-id"],
        dropEffect: "copy",
        getData: () => "asset-7",
      },
    });
    await h2.controller.canvasDrop(failing);
    eq(
      h2.toasts,
      [{ message: "Drop failed: Error: placement refused", severity: "error" }],
      "drop: placement failure toasts its cause",
    );
  }

  console.log(
    `panel-composition-controller proof: ${assertions} assertions PASS`,
  );
}

void main();
