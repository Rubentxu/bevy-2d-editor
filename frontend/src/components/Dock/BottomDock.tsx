/**
 * BottomDock — tabbed tools dock (Phase B + tier 2c).
 *
 * Hosts console / search / output / problems tabs. The active tab lives in
 * local component state because in-page tab selection is short-lived and
 * not worth a row in `DockPrefs.panelRegions`. The `panelRegions` model
 * sees the whole bottom dock as one swap unit: drag of the tab strip
 * header publishes the canonical `"bottom"` id, matching the v0.82 P1
 * reducer and the `Move →` menu dispatched by App. The internal tab
 * state is orthogonal — a swap puts a different panel id at the bottom
 * slot, the user's previous tab stickiness still controls what they see
 * when a future swap returns `bottom` to its original slot.
 *
 * TASK-341: tab badges are live counts from the same source each panel
 * renders (Problems via the shared `useProblems` snapshot, Workbench
 * via the dock-owned `useChangeWorkbench` instance passed to the
 * panel). Tabs with no natural count render no badge.
 */

import { useEffect, useRef, useState, type DragEvent } from "react";
import ConsoleTab from "../ConsoleTab";
import OutputTab from "../OutputTab";
import ProblemsTab from "../ProblemsTab";
import SearchTab from "../SearchTab";
import ChangeWorkbenchPanel from "../ChangeWorkbenchPanel";
import { useChangeWorkbench } from "../../hooks/useChangeWorkbench";
import { useProblems } from "../../hooks/useProblems";
import PlaygroundPanel from "../PlaygroundPanel";
import GalleryPanel from "../GalleryPanel";
import { stampDockPanelDrag } from "./drag-payload";
import type { DockableRegion } from "../../hooks/useDockPrefs";
import type { NavigationTarget } from "../../types/navigation";

interface Props {
  visible: boolean;
  onToggle: () => void;
  onClose: () => void;
  /**
   * v0.82 P1 keyboard-equivalent (ADR-0024). Fires the same `movePanel`
   * setter pointer drops invoke, plus the heading announcer in
   * `DockHeader`. The bottom dock currently does not render a DockHeader
   * (it owns its own `<header class="bottom-dock-header">`) so the menu
   * lives on the dedicated `Move →` button below.
   */
  onMove?: (target: DockableRegion) => void;
  /**
   * Friendly name announced when the user moves the panel via the
   * keyboard menu (defaults to "Tools" — same string used in the
   * existing `aria-label`).
   */
  panelTitle?: string;
  /**
   * v0.82 P2 (ADR-0025): float-toggle wiring. When set, an additional
   * `Float` / `Dock` button is rendered next to the `Move` button on
   * the bottom-dock header. When `floating` is true the dock renders
   * nothing (`App.tsx` gates this via `floatingPanelIds`).
   */
  onFloatToggle?: () => void;
  floating?: boolean;
  /** Wired to SearchTab → CodeEditor navigation. */
  onSourceNavigate?: (target: NavigationTarget) => void;
  /** TASK-786 AC1: jump from a proposal diff to the affected entity
   * (app selection, wired by AppShell). */
  onJumpToEntity?: (entityId: string) => void;
  /** TASK-785: open a Gallery-generated character in Rigging
   * (shared full-window studio route, wired by AppShell). */
  onOpenRigging?: () => void;
}

type BottomDockTab =
  | "console"
  | "search"
  | "output"
  | "problems"
  | "workbench"
  | "playground"
  | "gallery";

// TASK-341: no hardcoded counts. Tabs without a natural live count
// render no badge at all (never a fake 0); Problems and Workbench get
// theirs from the same instances their panels render (see below).
const TABS: { id: BottomDockTab; label: string; icon: string }[] = [
  { id: "console", label: "Console", icon: "📋" },
  { id: "search", label: "Search", icon: "🔍" },
  { id: "output", label: "Output", icon: "📤" },
  { id: "problems", label: "Problems", icon: "⚠" },
  { id: "workbench", label: "Workbench", icon: "⚙" },
  { id: "playground", label: "Playground", icon: "🧪" },
  { id: "gallery", label: "Gallery", icon: "🖼" },
];

export default function BottomDock({
  visible,
  onToggle,
  onClose,
  onMove,
  panelTitle = "Tools",
  onFloatToggle,
  floating,
  onSourceNavigate,
  onJumpToEntity,
  onOpenRigging,
}: Props) {
  const [activeTab, setActiveTab] = useState<BottomDockTab>("console");
  const tabsRef = useRef<HTMLDivElement>(null);

  // TASK-553: keep the active tab inside the strip's visible window.
  // At narrow widths the strip scrolls horizontally; activating a
  // tab (click, keyboard, test bridge) must bring it fully into
  // view instead of leaving it clipped at an edge («Playg»/«nsole»).
  useEffect(() => {
    const strip = tabsRef.current;
    if (!strip) return;
    const active = strip.querySelector<HTMLElement>(
      `[data-testid="bottom-dock-tab-${activeTab}"]`,
    );
    if (!active) return;
    const sr = strip.getBoundingClientRect();
    const ar = active.getBoundingClientRect();
    if (ar.left < sr.left) {
      strip.scrollBy({ left: ar.left - sr.left });
    } else if (ar.right > sr.right) {
      strip.scrollBy({ left: ar.right - sr.right });
    }
  }, [activeTab]);

  // TASK-341 badge sources — one truth per surface:
  // - Problems: the shared `useProblems` snapshot ProblemsTab renders.
  // - Workbench: this dock-owned `useChangeWorkbench` instance, handed
  //   to ChangeWorkbenchPanel below; its pending list is the badge.
  const { issues: problemIssues } = useProblems();
  const workbench = useChangeWorkbench();
  // TASK-373: Gallery badge is the loaded entry total reported by
  // GalleryPanel itself (0 until its first successful load).
  const [galleryCount, setGalleryCount] = useState(0);
  const { load: loadWorkbench } = workbench;

  useEffect(() => {
    void loadWorkbench();
    // Poll every 5 seconds for new pending ChangeSets. Preserve a visible
    // approval error across the poll: a plain load() dispatches SET_PENDING
    // (error: null), which would erase a mid-apply failure within one poll
    // cycle. A successful approve still clears the error via its normal
    // refreshPending() path.
    const interval = setInterval(() => {
      void loadWorkbench(true);
    }, 5_000);
    return () => clearInterval(interval);
  }, [loadWorkbench]);

  const tabCounts: Partial<Record<BottomDockTab, number>> = {
    problems: problemIssues.length,
    workbench: workbench.state.pending.length,
    gallery: galleryCount,
  };

  // import-dialog-wiring cycle: expose a test bridge so external
  // callers (notably <ImportDialog />'s onShowChangeWorkbench) can
  // switch the active tab. Mirrors the window.__setEditorMode pattern
  // in useEditorWorkspaceController. Only mounted when the dock is
  // visible to avoid leaking a stale reference when the dock is
  // detached.
  useEffect(() => {
    type Setter = (tab: BottomDockTab) => void;
    const w = window as unknown as { __setActiveBottomTab?: Setter };
    w.__setActiveBottomTab = (tab: BottomDockTab) => setActiveTab(tab);
    return () => {
      delete w.__setActiveBottomTab;
    };
  }, []);

  // v0.82 P1: stamp the canonical bottom-panel id rather than the legacy
  // `bottom-${activeTab}` shape. The `panelRegions` model treats the
  // bottom dock as one swap unit; per-tab granularity is out of scope
  // (ADR-0024 §Consequences).
  const handleDragStart = (e: DragEvent<HTMLDivElement>) => {
    stampDockPanelDrag(e.dataTransfer, "bottom");
  };

  if (!visible || floating) return null;

  return (
    <aside
      className="dock dock-bottom"
      data-testid="dock-bottom"
      data-panel-id="bottom"
      aria-label="Tools"
    >
      <header
        className="bottom-dock-header"
        draggable
        onDragStart={handleDragStart}
        style={{ cursor: "grab" }}
      >
        <div
          ref={tabsRef}
          className="bottom-dock-tabs"
          role="tablist"
          aria-label="Tools"
        >
          {TABS.map((tab) => (
            <button
              className={`bottom-dock-tab${activeTab === tab.id ? " active" : ""}`}
              data-testid={`bottom-dock-tab-${tab.id}`}
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={activeTab === tab.id}
              aria-controls={`bottom-dock-panel-${tab.id}`}
              onClick={() => setActiveTab(tab.id)}
            >
              <span className="bottom-dock-tab-icon" aria-hidden="true">
                {tab.icon}
              </span>
              {tab.label}
              {(tabCounts[tab.id] ?? 0) > 0 && (
                <span
                  className="bottom-dock-badge"
                  data-testid={`bottom-dock-badge-${tab.id}`}
                >
                  {tabCounts[tab.id]}
                </span>
              )}
            </button>
          ))}
        </div>
        {onMove && (
          <div className="bottom-dock-move">
            <button
              type="button"
              className="bottom-dock-action bottom-dock-action-move"
              data-testid="dock-bottom-move"
              aria-label={`Move ${panelTitle}`}
              aria-haspopup="menu"
              onClick={(e) => {
                // Tiny inline menu so the bottom dock (which renders its
                // own `<header>` and does not use `DockHeader`) still
                // exposes the same destinations. Avoids a separate
                // popover component for a 3-item list.
                e.stopPropagation();
                const wrap = e.currentTarget.parentElement;
                const menu = wrap?.querySelector<HTMLElement>(
                  ".bottom-dock-move-menu",
                );
                if (!menu) return;
                const isOpen = menu.getAttribute("data-open") === "true";
                menu.setAttribute("data-open", isOpen ? "false" : "true");
              }}
            >
              Move ▾
            </button>
            <div
              className="bottom-dock-move-menu"
              role="menu"
              data-open="false"
              data-testid="dock-bottom-move-menu"
            >
              {(
                [
                  { value: "left" as const, label: "Move to Left" },
                  { value: "right" as const, label: "Move to Right" },
                ] satisfies { value: DockableRegion; label: string }[]
              ).map((opt) => (
                <button
                  key={opt.value}
                  type="button"
                  role="menuitem"
                  className="bottom-dock-move-item"
                  data-testid={`dock-bottom-move-${opt.value}`}
                  onClick={() => onMove(opt.value)}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>
        )}
        {onFloatToggle && (
          <button
            className="bottom-dock-action bottom-dock-action-float"
            type="button"
            data-testid="dock-bottom-float"
            aria-label={`Float ${panelTitle} (Shift+F)`}
            aria-pressed={floating ? "true" : "false"}
            title="Float panel (Shift+F)"
            onClick={onFloatToggle}
          >
            Float
          </button>
        )}
        <button
          className="bottom-dock-action"
          type="button"
          onClick={onToggle}
          title="Minimize Tools (F7)"
          aria-label="Minimize Tools"
        >
          −
        </button>
        <button
          className="bottom-dock-action"
          type="button"
          onClick={onClose}
          title="Close Tools"
          aria-label="Close Tools"
        >
          ×
        </button>
      </header>
      <div
        className="bottom-dock-content"
        id={`bottom-dock-panel-${activeTab}`}
        role="tabpanel"
      >
        {activeTab === "console" && <ConsoleTab />}
        {activeTab === "search" && (
          <SearchTab onSourceNavigate={onSourceNavigate} />
        )}
        {activeTab === "output" && <OutputTab />}
        {activeTab === "problems" && <ProblemsTab />}
        {activeTab === "workbench" && (
          <ChangeWorkbenchPanel
            workbench={workbench}
            onJumpToEntity={onJumpToEntity}
          />
        )}
        {activeTab === "playground" && (
          <PlaygroundPanel onJumpToEntity={onJumpToEntity} />
        )}
        {activeTab === "gallery" && (
          <GalleryPanel
            onEntriesLoaded={setGalleryCount}
            onOpenRigging={onOpenRigging}
          />
        )}
      </div>
    </aside>
  );
}
