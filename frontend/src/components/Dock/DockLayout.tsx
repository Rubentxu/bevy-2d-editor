/**
 * DockLayout — CSS Grid host for the 3-region dock layout.
 *
 * Phase B (Defold-inspired redesign): wraps MenuBar / StatusBar / 3 dock
 * regions in a CSS Grid that consumes the dock-dimension custom properties
 * (`--dock-left-w`, `--dock-right-w`, `--dock-bottom-h`) maintained by
 * `useDockResize`. The grid template areas are:
 *
 *   ┌──────────────────────────────────────────┐
 *   │              menu                        │
 *   ├────────┬───────────────────┬─────────────┤
 *   │        │                   │   outline   │
 *   │  left  │      center       │             │
 *   │        │                   ├─────────────┤
 *   │        │                   │ properties  │
 *   ├────────┴───────────────────┴─────────────┤
 *   │              status                      │
 *   └──────────────────────────────────────────┘
 *
 * The dividers (between left/center, center/right, and inside the right
 * dock) live on top of the grid edges and report drag deltas back to
 * `useDockResize`.
 *
 * v0.82 P1 (drag-and-dock region swap, ADR-0024): the left/right/bottom
 * region containers are now drop targets for the v0.81 Tier 1c
 * `application/x-dock-panel` MIME. Each region accepts a single
 * `onMovePanel(panelId, region)` callback that funnels into the
 * `useDockResize.movePanel` reducer — pointer drop and the keyboard
 * `Move →` menu share that exact setter. The center container is
 * explicitly protected (`data-drop-allowed="false"` + no `onDragOver` /
 * `onDrop` handlers) so accidental drops on the scene viewport cannot
 * invoke the swap.
 *
 * Compact mode (viewport < 1280 px): the layout switches to a single
 * column with a tab bar for switching between panels. The center viewport
 * remains the primary tab; other panels are accessible via tabs.
 */

import { useEffect, useRef, useState, type DragEvent } from "react";
import type { ReactNode } from "react";
import DockDivider from "./DockDivider";
import { DOCK_PANEL_MIME, isDockPanelDrag } from "./drag-payload";
import type { DockableRegion, PanelId } from "../../hooks/useDockPrefs";
import { useViewportMode } from "../../hooks/useViewportMode";
import type { EditorMode } from "../MenuBar";

interface Props {
  menu: ReactNode;
  status: ReactNode;
  /**
   * TASK-134 (F1): onboarding banner surface. Rendered in its own
   * in-flow grid row under the menu so it pushes content down
   * instead of floating over the bottom dock and status bar. When
   * the banner is dismissed it renders null and the auto row
   * collapses to zero height.
   */
  banner?: ReactNode;
  left: ReactNode;
  center: ReactNode;
  right: ReactNode;
  bottom?: ReactNode;
  leftWidth: number;
  rightWidth: number;
  bottomHeight: number;
  statusBarHeight: number;
  onResizeLeft: (deltaPx: number) => void;
  onResizeRight: (deltaPx: number) => void;
  onResizeBottom: (deltaPx: number) => void;
  onResizeStatusBar: (deltaPx: number) => void;
  onResetLeft: () => void;
  onResetRight: () => void;
  onResetBottom: () => void;
  onResetStatusBar: () => void;
  leftVisible: boolean;
  /** TASK-770: symmetric right-track collapse. Optional default true
   * keeps isolated renders compiling; AppShell passes false in World
   * mode so the level canvas gets the full window instead of an
   * empty entity-panel column. */
  rightVisible?: boolean;
  bottomVisible: boolean;
  /** TASK-359: compact-mode affordance to show the bottom dock when
   * it is hidden. Optional so isolated renders keep compiling; the
   * app passes it only in scene mode (the bottom dock's domain). */
  onToggleBottomDock?: () => void;
  /** TASK-135: current selection — compact tabs show a dot on
   * Hierarchy/Properties while another tab is active so the user can
   * discover where the selection lives. */
  selectedEntityId?: string | null;
  /** TASK-546: current editor mode. In compact layout the Code/Logic
   * surfaces mount inside the right (Outline) dock, so entering
   * code/logic mode must select the Hierarchy tab — otherwise the
   * mode bar announces CODE/LOGIC while the Scene tab keeps showing
   * the scene canvas and the surface never mounts. Returning to
   * scene mode from code/logic restores the Scene tab. Optional so
   * isolated renders keep compiling (treated as scene). */
  editorMode?: EditorMode;
  /**
   * Pointer-drop + keyboard-equivalent setter (ADR-0024). Defaults to a
   * no-op so isolated component tests can render without wiring the full
   * state owner.
   */
  onMovePanel?: (panelId: PanelId, region: DockableRegion) => void;
}

/**
 * Returns true when the dataTransfer looks like a v0.81 Tier 1c
 * dock-panel drag (i.e. carries our custom MIME). Used to gate
 * `preventDefault()` so foreign drags (file drops, text selections, etc.)
 * still bubble to the editor's other drop targets like the canvas
 * asset-drop handler.
 */
function hasDockPanelDrag(e: DragEvent<HTMLElement>): boolean {
  return isDockPanelDrag(e.dataTransfer?.types);
}

/** Collapsed-strip width (TASK-134, D6). The left region keeps an
 * explicit grid track at this width when hidden so the template
 * always declares the same three columns the named areas use. */
const COLLAPSED_STRIP_WIDTH = 32;

/** Compact-mode panel tabs. TASK-135 (R1): the `outline` tab is labelled
 * "Hierarchy" — the word users look for — while keeping the historical
 * test id (`dock-compact-tab-outline`) so suites keep addressing it. */
type CompactTab = "assets" | "scene" | "outline" | "properties" | "tools";

const COMPACT_TABS: { id: CompactTab; label: string; hint?: string }[] = [
  { id: "assets", label: "Assets" },
  { id: "scene", label: "Scene" },
  {
    id: "outline",
    label: "Hierarchy",
    hint: "Scene hierarchy (Outline)",
  },
  {
    id: "properties",
    label: "Properties",
    hint: "Inspector for the selected entity",
  },
  {
    id: "tools",
    label: "Tools",
    hint: "Console, Problems and Tools",
  },
];

/** Compact-mode Tools dock height bounds (TASK-380): mirror the
 * desktop `--dock-bottom-h` clamp in `useDockResize` (100–480px,
 * default 240px) so the compact dock opens at the same height the
 * desktop grid row would give it instead of taking the whole tab. */
const COMPACT_TOOLS_MIN_HEIGHT = 100;
const COMPACT_TOOLS_MAX_HEIGHT = 480;
/** Cap as a share of the tab area so the scene stays visible even on
 * short viewports where 240px would crowd the canvas out. */
const COMPACT_TOOLS_MAX_SHARE = "45%";

/** Compact mode layout: single column with tabs for panels. */
function CompactLayout({
  menu,
  status,
  banner,
  left,
  center,
  right,
  bottom,
  bottomHeight,
  bottomVisible,
  onToggleBottomDock,
  selectedEntityId,
  editorMode,
}: {
  menu: ReactNode;
  status: ReactNode;
  banner?: ReactNode;
  left: ReactNode;
  center: ReactNode;
  right: ReactNode;
  bottom?: ReactNode;
  bottomHeight: number;
  bottomVisible: boolean;
  onToggleBottomDock?: () => void;
  selectedEntityId?: string | null;
  editorMode?: EditorMode;
}) {
  const [activeTab, setActiveTab] = useState<CompactTab>("scene");

  // TASK-546: follow the editor mode. Code/Logic surfaces only exist
  // inside the right dock (`right`, rendered by the Hierarchy tab);
  // on any other tab they never mount and the Scene canvas stays on
  // screen under a CODE/LOGIC mode bar. Entering code/logic selects
  // Hierarchy (the surface then renders in place — the compact
  // centre host is unmounted, which is exactly the fallback
  // CodeEditor/LogicGraphEditor already implement); leaving
  // code/logic back to scene restores the Scene tab. The effect runs
  // on mount too, so resizing desktop→compact while already in
  // code/logic lands on the surface instead of the canvas. Manual
  // tab clicks afterwards are untouched: the rule only fires when
  // the mode itself changes.
  const prevEditorModeRef = useRef<EditorMode | undefined>(editorMode);
  useEffect(() => {
    const prev = prevEditorModeRef.current;
    prevEditorModeRef.current = editorMode;
    if (editorMode === "code" || editorMode === "logic") {
      setActiveTab("outline");
    } else if (
      editorMode === "scene" &&
      (prev === "code" || prev === "logic")
    ) {
      setActiveTab("scene");
    }
  }, [editorMode]);

  const renderActivePanel = () => {
    switch (activeTab) {
      case "assets":
        return left;
      case "scene":
        return center;
      case "outline":
      case "properties":
        // RightDock renders both outline and properties in a split view.
        // In compact mode we render the whole RightDock for either tab
        // (the user can still use both sub-panels inside it).
        return right;
      case "tools":
        return bottom ?? null;
    }
  };

  return (
    <div
      className="dock-layout dock-layout--compact"
      data-testid="dock-layout"
      data-layout-scope="scene"
      data-compact="true"
      data-active-tab={activeTab}
      style={{ display: "flex", flexDirection: "column", height: "100%" }}
    >
      {/* Menu always spans full width */}
      <div
        className="dock-layout-region dock-layout-menu"
        style={{ flexShrink: 0 }}
        data-testid="dock-region-menu"
      >
        {menu}
      </div>

      {/* TASK-134 (F1): in-flow onboarding banner strip (compact) */}
      {banner !== undefined && (
        <div
          style={{ flexShrink: 0 }}
          data-testid="dock-region-banner"
          data-region="banner"
        >
          {banner}
        </div>
      )}

      {/* Tab bar */}
      <div
        className="dock-layout-compact-tabs"
        role="tablist"
        aria-label="Dock panels"
        data-testid="dock-compact-tabs"
        style={{
          display: "flex",
          flexShrink: 0,
          borderBottom: "1px solid var(--color-border)",
          background: "var(--color-surface)",
          overflowX: "auto",
          gap: "2px",
          padding: "0 4px",
        }}
      >
        {COMPACT_TABS.map((tab) => {
          // TASK-359: the Tools tab stays visible even when the bottom
          // dock is hidden — clicking it then shows the dock instead of
          // leaving Console/Problems unreachable with no explanation.
          // TASK-135 (R1): while Scene (or any other tab) is active, a
          // selection dots the Hierarchy/Properties tabs so their content
          // is discoverable without hunting through the tab bar.
          const showSelectionDot =
            selectedEntityId != null &&
            activeTab !== tab.id &&
            (tab.id === "outline" || tab.id === "properties");
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={activeTab === tab.id}
              aria-label={tab.hint ?? tab.label}
              title={tab.hint ?? tab.label}
              data-testid={`dock-compact-tab-${tab.id}`}
              onClick={() => {
                if (tab.id === "tools" && !bottomVisible) {
                  onToggleBottomDock?.();
                }
                setActiveTab(tab.id);
              }}
              style={{
                padding: "6px 12px",
                border: "none",
                borderBottom:
                  activeTab === tab.id
                    ? "2px solid var(--color-accent)"
                    : "2px solid transparent",
                background: "transparent",
                color:
                  activeTab === tab.id
                    ? "var(--color-ink)"
                    : "var(--color-ink-muted)",
                cursor: "pointer",
                fontSize: "var(--fs-sm)",
                whiteSpace: "nowrap",
              }}
            >
              {tab.label}
              {showSelectionDot && (
                <span
                  className="compact-tab-dot"
                  data-testid={`dock-compact-tab-dot-${tab.id}`}
                  aria-hidden="true"
                />
              )}
            </button>
          );
        })}
      </div>

      {/* Active panel content — fills remaining space. TASK-380: the
          Tools tab is the exception — instead of replacing the scene
          at full height (measured 411px of a 600px viewport at 900px
          wide, canvas gone), it stacks the scene above a bounded
          Tools dock, mirroring the desktop grid where the bottom row
          is var(--dock-bottom-h) and the center keeps the rest. The
          dock height follows the persisted bottom height (clamped
          100–480px) capped at 45% of the tab area; the dock's own
          content (`.bottom-dock-content`, overflow: auto) scrolls
          internally when it overflows that bound. */}
      {activeTab === "tools" ? (
        <div
          style={{
            flex: 1,
            display: "flex",
            flexDirection: "column",
            overflow: "hidden",
            minHeight: 0,
          }}
          role="tabpanel"
          data-testid="dock-compact-panel-tools"
        >
          <div
            style={{ flex: 1, minHeight: 0, overflow: "hidden" }}
            data-testid="dock-compact-tools-scene"
          >
            {center}
          </div>
          {bottom != null && (
            <div
              className="dock-compact-tools-dock"
              data-testid="dock-compact-tools-dock"
              style={{
                flexShrink: 0,
                height: `${Math.max(
                  COMPACT_TOOLS_MIN_HEIGHT,
                  Math.min(COMPACT_TOOLS_MAX_HEIGHT, bottomHeight),
                )}px`,
                maxHeight: COMPACT_TOOLS_MAX_SHARE,
                minHeight: 0,
                overflow: "hidden",
                display: "flex",
                flexDirection: "column",
                borderTop: "1px solid var(--color-border)",
              }}
            >
              {bottom}
            </div>
          )}
        </div>
      ) : (
        <div
          style={{ flex: 1, overflow: "hidden", minHeight: 0 }}
          role="tabpanel"
          data-testid={`dock-compact-panel-${activeTab}`}
        >
          {renderActivePanel()}
        </div>
      )}

      {/* Status bar */}
      <div
        className="dock-layout-region dock-layout-status"
        style={{ flexShrink: 0, position: "relative" }}
        data-testid="dock-region-status"
      >
        {status}
      </div>
    </div>
  );
}

export default function DockLayout({
  menu,
  status,
  banner,
  left,
  center,
  right,
  bottom,
  leftWidth,
  rightWidth,
  bottomHeight,
  statusBarHeight,
  onResizeLeft,
  onResizeRight,
  onResizeBottom,
  onResizeStatusBar,
  onResetLeft,
  onResetRight,
  onResetBottom,
  onResetStatusBar,
  leftVisible,
  rightVisible = true,
  bottomVisible,
  onToggleBottomDock,
  selectedEntityId,
  editorMode,
  onMovePanel = () => undefined,
}: Props) {
  const { mode } = useViewportMode();

  // Track the region currently under the pointer so the visual indicator
  // (`data-drop-active="true"`) follows the cursor. Cleared on dragleave
  // and on every successful drop. We keep this as a small piece of local
  // UI state — the source of truth for the actual move lives in
  // `useDockResize`, not here.
  const [activeRegion, setActiveRegion] = useState<DockableRegion | null>(null);

  const handleRegionDragOver =
    (region: DockableRegion) => (e: DragEvent<HTMLDivElement>) => {
      if (!hasDockPanelDrag(e)) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      if (activeRegion !== region) setActiveRegion(region);
    };

  const handleRegionDragLeave =
    (region: DockableRegion) => (e: DragEvent<HTMLDivElement>) => {
      // `relatedTarget` may be null on dragleave when leaving the window;
      // clear unconditionally when the active region matches and we're
      // leaving the container.
      if (activeRegion === region) setActiveRegion(null);
    };

  const handleRegionDrop =
    (region: DockableRegion) => (e: DragEvent<HTMLDivElement>) => {
      if (!hasDockPanelDrag(e)) return;
      e.preventDefault();
      setActiveRegion(null);
      const panelId = e.dataTransfer.getData(DOCK_PANEL_MIME) as PanelId;
      if (!panelId) return;
      onMovePanel(panelId, region);
    };

  // ── Compact mode: single-column tabbed layout ──────────────────────────
  if (mode === "compact") {
    return (
      <CompactLayout
        menu={menu}
        status={status}
        banner={banner}
        left={left}
        center={center}
        right={right}
        bottom={bottom}
        bottomHeight={bottomHeight}
        bottomVisible={bottomVisible}
        onToggleBottomDock={onToggleBottomDock}
        selectedEntityId={selectedEntityId}
        editorMode={editorMode}
      />
    );
  }

  // ── Desktop mode: 3-region CSS Grid ───────────────────────────────────

  // CSS Grid template rows. When the bottom dock is hidden the bottom row is
  // a no-op (`auto`) so the center region expands into the freed space.
  // TASK-134 (F1): the banner row (`auto`) sits under the menu; a
  // dismissed banner renders null so the row collapses to zero.
  // TASK-359: the menu row must size to its real content — MenuBar
  // (40px) stacked with ModeContextBar (28px) = 68px. The old fixed
  // 40px row let the banner row and the right-dock Outline header
  // start at y=40, on top of the ModeContextBar (Save covered).
  const rows = bottomVisible
    ? "auto auto 1fr var(--dock-bottom-h, 240px) var(--status-h, 24px)"
    : "auto auto 1fr var(--status-h, 24px)";
  // CSS Grid template areas match the row template above.
  const areas = bottomVisible
    ? `"menu menu menu" "banner banner banner" "left center right" "left bottom right" "status status status"`
    : `"menu menu menu" "banner banner banner" "left center right" "status status status"`;

  return (
    <div
      className="dock-layout"
      data-testid="dock-layout"
      data-layout-scope="scene"
      data-compact="false"
      style={{
        display: "grid",
        // TASK-134 (D6): always declare all three column tracks.
        // Dropping the left track when hidden left the 3-column
        // named areas to create an implicit `auto` column: the
        // `1fr` track landed on the (empty) left cell, the center
        // got the fixed right-width track (~320px strip) and the
        // right dock overflowed into the implicit column.
        // TASK-359: minmax(0, 1fr) so the center track can shrink
        // below its content min-size instead of pushing the whole
        // grid (menubar + context bar included) past the viewport
        // at exactly 1280px.
        // TASK-770: the right track collapses symmetrically when
        // rightVisible is false (World full-window mode); previously
        // it always reserved rightWidth even with the dock hidden.
        gridTemplateColumns: `${leftVisible ? leftWidth : COLLAPSED_STRIP_WIDTH}px minmax(0, 1fr) ${rightVisible ? rightWidth : COLLAPSED_STRIP_WIDTH}px`,
        gridTemplateRows: rows,
        gridTemplateAreas: areas,
      }}
    >
      <div
        className="dock-layout-region dock-layout-menu"
        style={{ gridArea: "menu" }}
      >
        {menu}
      </div>
      {banner !== undefined && (
        <div
          className="dock-layout-region dock-layout-banner"
          style={{ gridArea: "banner", minWidth: 0 }}
          data-testid="dock-region-banner"
          data-region="banner"
        >
          {banner}
        </div>
      )}
      <div
        className={`dock-layout-region dock-layout-left${activeRegion === "left" ? " dock-layout-region--drop-active" : ""}`}
        style={{ gridArea: "left", position: "relative", minWidth: 0 }}
        data-testid="dock-region-left"
        data-region="left"
        data-drop-allowed="true"
        onDragOver={handleRegionDragOver("left")}
        onDragLeave={handleRegionDragLeave("left")}
        onDrop={handleRegionDrop("left")}
      >
        {left}
        {leftVisible && (
          <DockDivider
            orientation="vertical"
            testId="dock-divider-left"
            onResize={onResizeLeft}
            onReset={onResetLeft}
          />
        )}
      </div>
      {/* TASK-364: DOM order is the keyboard focus order. The grid
          areas below keep every region in its visual cell regardless
          of DOM position, so the regions render in reading order —
          right dock (Hierarchy/Outline + Inspector/Properties, one
          swap unit) before the canvas zone, bottom dock last — instead
          of the previous center → bottom → right order that made Tab
          jump from the viewport zoom controls into the bottom dock
          and only then into the side panels. No positive tabIndex is
          needed: DOM order alone yields the zone sequence. */}
      <div
        className={`dock-layout-region dock-layout-right${activeRegion === "right" ? " dock-layout-region--drop-active" : ""}`}
        style={{ gridArea: "right", position: "relative", minWidth: 0 }}
        data-testid="dock-region-right"
        data-region="right"
        data-drop-allowed="true"
        onDragOver={handleRegionDragOver("right")}
        onDragLeave={handleRegionDragLeave("right")}
        onDrop={handleRegionDrop("right")}
      >
        {right}
        {rightVisible && (
          <DockDivider
            orientation="vertical"
            testId="dock-divider-right"
            onResize={onResizeRight}
            onReset={onResetRight}
          />
        )}
      </div>
      <div
        className="dock-layout-region dock-layout-center"
        style={{ gridArea: "center", minWidth: 0, minHeight: 0 }}
        data-testid="dock-region-center"
        data-region="center"
        data-drop-allowed="false"
      >
        {center}
      </div>
      {bottomVisible && bottom && (
        <div
          className={`dock-layout-bottom${activeRegion === "bottom" ? " dock-layout-region--drop-active" : ""}`}
          style={{ position: "relative", gridArea: "bottom" }}
          data-testid="dock-region-bottom"
          data-region="bottom"
          data-drop-allowed="true"
          onDragOver={handleRegionDragOver("bottom")}
          onDragLeave={handleRegionDragLeave("bottom")}
          onDrop={handleRegionDrop("bottom")}
        >
          {bottom}
          <DockDivider
            orientation="horizontal"
            testId="dock-divider-bottom"
            onResize={onResizeBottom}
            onReset={onResetBottom}
          />
          {/* Status-bar drag handle sits on the bottom edge of the bottom
             dock so it doesn't compete with the bottom-dock divider above
             (which is at top: 0). This avoids the two handles overlapping
             in the same pixel row. */}
          <DockDivider
            orientation="horizontal"
            testId="dock-divider-status"
            onResize={onResizeStatusBar}
            onReset={onResetStatusBar}
          />
        </div>
      )}
      <div
        className="dock-layout-region dock-layout-status"
        style={{ gridArea: "status", position: "relative" }}
        data-testid="dock-region-status"
        data-region="status"
      >
        {status}
      </div>
    </div>
  );
}
