/**
 * WorldWorkspace — the main canvas for the World Workspace (ADR-0037 §ww-ui).
 *
 * Renders:
 *   - One square per WorldLevelRef at its position
 *   - SVG directional arrows between linked levels
 *   - Layout-policy toolbar (Free / Grid / Horizontal / Vertical)
 *   - Topology issue badges on levels with broken references
 *   - Minimap showing full world bounds + viewport rectangle
 *
 * Reuses useCanvasViewport pan/zoom scaffolding.
 * Double-click on a level square calls openLevel(levelId) and switches
 * the editor to "scene" mode.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  useWorldWorkspace,
  type WorldWorkspaceState,
} from "../hooks/useWorldWorkspace";
import {
  getEditorGateway,
  type LayoutPolicy,
  type LinkDirection,
  type WorldCatalogEntry,
  type WorldLevelRef,
  type WorldLink,
} from "../services/EditorGateway";
import ConfirmDialog from "./ConfirmDialog";
import WorldRegionRegenerationPanel from "./WorldRegionRegenerationPanel";
import "./WorldWorkspace.css";

const LEVEL_SQUARE_SIZE = 80;
const MINIMAP_WIDTH = 160;
const MINIMAP_HEIGHT = 120;
const MINIMAP_SCALE = 0.05;

interface Props {
  /**
   * Called when user double-clicks a level to open it. The level id
   * is the stable identity the Rust core resolves to its asset_ref;
   * the promise rejects when the reference cannot be resolved so the
   * World error banner explains the cause and keeps the workspace.
   * TASK-757: world levels open the level document, not Scene.
   */
  onOpenLevel?: (levelId: string, assetRef: string) => Promise<void> | void;
  /** Called when user wants to switch back to scene mode. */
  onBackToScene?: () => void;
}

export default function WorldWorkspace({ onOpenLevel, onBackToScene }: Props) {
  const {
    worldDoc,
    topologyIssues,
    selectedLevelId,
    dragState,
    viewport,
    error,
    isDirty,
    clearError,
    reportError,
    selectLevel,
    placeLevel,
    addLevel,
    connectLevels,
    removeLink,
    setLayoutPolicy,
    openLevel,
    loadWorld,
    createWorld,
    saveWorld,
    deleteWorld,
    refreshTopology,
  } = useWorldWorkspace();

  const canvasRef = useRef<HTMLDivElement>(null);
  const [isDragging, setIsDragging] = useState(false);
  const [dragStartPos, setDragStartPos] = useState<{
    x: number;
    y: number;
  } | null>(null);
  const [newWorldName, setNewWorldName] = useState("");
  const [availableWorlds, setAvailableWorlds] = useState<
    readonly WorldCatalogEntry[]
  >([]);
  const [sceneAssetRefs, setSceneAssetRefs] = useState<readonly string[]>([]);
  const [newLevelAssetRef, setNewLevelAssetRef] = useState("");
  const [connectFrom, setConnectFrom] = useState("");
  const [connectTo, setConnectTo] = useState("");
  const [connectDirection, setConnectDirection] = useState("east");
  const [connectKind, setConnectKind] = useState("one_way");
  const [confirmDelete, setConfirmDelete] = useState(false);
  // TASK-770 AC3: dirty-exit guard state (StudioWindow draft pattern).
  const [confirmLeave, setConfirmLeave] = useState(false);
  const [pending, setPending] = useState(false);

  // Load the first available world on mount; also list worlds so the
  // empty state can offer Open actions (and refreshes after a delete).
  useEffect(() => {
    if (!worldDoc) {
      void (async () => {
        const gateway = getEditorGateway();
        const listResult = await gateway.world.listWorlds();
        if (listResult.ok) {
          setAvailableWorlds(listResult.value);
          if (listResult.value.length > 0) {
            await loadWorld(listResult.value[0].logical_path);
          }
        } else {
          setAvailableWorlds([]);
        }
      })();
    }
  }, [worldDoc, loadWorld]);

  // Scene assets offered as levels for the active world.
  const activeWorldId = worldDoc?.world_id;
  useEffect(() => {
    if (!activeWorldId) {
      setSceneAssetRefs([]);
      return;
    }
    let cancelled = false;
    void (async () => {
      const result = await getEditorGateway().getSceneAssetCatalog();
      if (!cancelled && result.ok) {
        setSceneAssetRefs(result.value.entries.map((e) => e.logical_path));
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [activeWorldId]);

  // Keep the connect endpoints pointing at real levels as the world changes.
  const levelIdsKey = worldDoc?.levels.map((l) => l.level_id).join(",");
  useEffect(() => {
    const ids = levelIdsKey ? levelIdsKey.split(",") : [];
    setConnectFrom((current) =>
      ids.includes(current) ? current : (ids[0] ?? ""),
    );
    setConnectTo((current) =>
      ids.includes(current) ? current : (ids[1] ?? ""),
    );
  }, [levelIdsKey]);

  // Compute world bounds for minimap
  const worldBounds = useMemo(() => {
    if (!worldDoc?.levels.length) {
      return { minX: 0, minY: 0, maxX: 800, maxY: 600 };
    }
    let minX = Infinity,
      minY = Infinity,
      maxX = -Infinity,
      maxY = -Infinity;
    for (const level of worldDoc.levels) {
      const x = level.position[0];
      const y = level.position[1];
      if (x < minX) minX = x;
      if (y < minY) minY = y;
      if (x > maxX) maxX = x;
      if (y > maxY) maxY = y;
    }
    // Add padding
    const pad = LEVEL_SQUARE_SIZE;
    return {
      minX: minX - pad,
      minY: minY - pad,
      maxX: maxX + LEVEL_SQUARE_SIZE + pad,
      maxY: maxY + LEVEL_SQUARE_SIZE + pad,
    };
  }, [worldDoc?.levels]);

  // Convert world coords to minimap coords
  const worldToMinimap = useCallback(
    (wx: number, wy: number) => {
      const bounds = worldBounds;
      const w = bounds.maxX - bounds.minX;
      const h = bounds.maxY - bounds.minY;
      const scaleX = MINIMAP_WIDTH / Math.max(w, 1);
      const scaleY = MINIMAP_HEIGHT / Math.max(h, 1);
      const scale = Math.min(scaleX, scaleY);
      return {
        x: (wx - bounds.minX) * scale,
        y: (wy - bounds.minY) * scale,
      };
    },
    [worldBounds],
  );

  // Compute minimap scale to fit world in view
  const minimapWorldScale = useMemo(() => {
    const w = worldBounds.maxX - worldBounds.minX;
    const h = worldBounds.maxY - worldBounds.minY;
    return Math.min(
      MINIMAP_WIDTH / Math.max(w, 1),
      MINIMAP_HEIGHT / Math.max(h, 1),
    );
  }, [worldBounds]);

  // Get topology issues for a specific level
  const getIssuesForLevel = useCallback(
    (levelId: string) => {
      return topologyIssues.filter((issue) => issue.level_id === levelId);
    },
    [topologyIssues],
  );

  // Handle mouse down on a level square (start drag)
  const handleLevelMouseDown = useCallback(
    (e: React.MouseEvent, level: WorldLevelRef) => {
      e.stopPropagation();
      selectLevel(level.level_id);
      setIsDragging(true);
      setDragStartPos({ x: e.clientX, y: e.clientY });
    },
    [selectLevel],
  );

  // Handle mouse move on canvas (drag)
  const handleCanvasMouseMove = useCallback(
    (e: React.MouseEvent) => {
      if (!isDragging || !selectedLevelId || !canvasRef.current) return;

      const rect = canvasRef.current.getBoundingClientRect();
      // World coords from screen position + viewport pan/zoom
      const worldX = (e.clientX - rect.left - viewport.pan.x) / viewport.zoom;
      const worldY = (e.clientY - rect.top - viewport.pan.y) / viewport.zoom;

      // Update drag state for visual feedback
      void placeLevel(selectedLevelId, worldX, worldY);
    },
    [isDragging, selectedLevelId, viewport, placeLevel],
  );

  // Handle mouse up (end drag)
  const handleCanvasMouseUp = useCallback(() => {
    setIsDragging(false);
    setDragStartPos(null);
  }, []);

  // Handle double-click on level (open the exact level document)
  const handleLevelDoubleClick = useCallback(
    async (level: WorldLevelRef) => {
      try {
        const assetRef = await openLevel(level.level_id);
        await onOpenLevel?.(level.level_id, assetRef);
      } catch (err) {
        reportError(
          `Failed to open level "${level.level_id}": ${
            err instanceof Error ? err.message : String(err)
          }`,
        );
      }
    },
    [openLevel, onOpenLevel, reportError],
  );

  // Handle canvas double-click (deselect)
  const handleCanvasDoubleClick = useCallback(() => {
    selectLevel(null);
  }, [selectLevel]);

  // Compute arrow path between two levels
  const computeArrowPath = useCallback(
    (from: WorldLevelRef, to: WorldLevelRef, direction: LinkDirection) => {
      const fromCenterX = from.position[0] + LEVEL_SQUARE_SIZE / 2;
      const fromCenterY = from.position[1] + LEVEL_SQUARE_SIZE / 2;
      const toCenterX = to.position[0] + LEVEL_SQUARE_SIZE / 2;
      const toCenterY = to.position[1] + LEVEL_SQUARE_SIZE / 2;

      // For directional links, draw an arrow from center of source to center of target
      // The direction tells us which side of the square the link exits/enters
      let startX = fromCenterX;
      let startY = fromCenterY;
      let endX = toCenterX;
      let endY = toCenterY;

      // Offset based on direction for visual clarity
      const offset = LEVEL_SQUARE_SIZE / 2;
      switch (direction) {
        case "north":
          startY = from.position[1];
          endY = to.position[1] + LEVEL_SQUARE_SIZE;
          break;
        case "south":
          startY = from.position[1] + LEVEL_SQUARE_SIZE;
          endY = to.position[1];
          break;
        case "east":
          startX = from.position[0] + LEVEL_SQUARE_SIZE;
          endX = to.position[0];
          break;
        case "west":
          startX = from.position[0];
          endX = to.position[0] + LEVEL_SQUARE_SIZE;
          break;
        case "undirected":
        default:
          // Direct line between centers
          break;
      }

      return `M ${startX} ${startY} L ${endX} ${endY}`;
    },
    [],
  );

  // Render arrow marker definition
  const renderArrowMarker = useCallback(
    (id: string, color: string) => (
      <defs>
        <marker
          id={id}
          viewBox="0 0 10 10"
          refX="9"
          refY="5"
          markerWidth="6"
          markerHeight="6"
          orient="auto-start-reverse"
        >
          <path d="M 0 0 L 10 5 L 0 10 z" fill={color} />
        </marker>
      </defs>
    ),
    [],
  );

  // Handle layout policy change
  const handleLayoutPolicyChange = useCallback(
    (policy: LayoutPolicy) => {
      void setLayoutPolicy(policy);
    },
    [setLayoutPolicy],
  );

  // ── World lifecycle + editing actions ────────────────────────────────

  const renderErrorBanner = useCallback(() => {
    if (!error) return null;
    return (
      <div
        className="world-workspace__error"
        role="alert"
        data-testid="world-workspace-error"
      >
        <span>{error}</span>
        <button
          type="button"
          className="world-workspace__error-dismiss"
          onClick={clearError}
          title="Dismiss"
        >
          Dismiss
        </button>
      </div>
    );
  }, [error, clearError]);

  const handleCreateWorld = useCallback(async () => {
    const name = newWorldName.trim();
    if (!name || pending) return;
    setPending(true);
    try {
      await createWorld(name);
      setNewWorldName("");
    } finally {
      setPending(false);
    }
  }, [newWorldName, pending, createWorld]);

  const handleSaveWorld = useCallback(async () => {
    if (pending) return;
    setPending(true);
    try {
      await saveWorld();
    } finally {
      setPending(false);
    }
  }, [pending, saveWorld]);

  const handleDeleteWorld = useCallback(async () => {
    if (!worldDoc || pending) return;
    setPending(true);
    try {
      await deleteWorld(worldDoc.world_id);
      setConfirmDelete(false);
    } finally {
      setPending(false);
    }
  }, [worldDoc, pending, deleteWorld]);

  const handleAddLevel = useCallback(async () => {
    if (!worldDoc || !newLevelAssetRef || pending) return;
    const base =
      newLevelAssetRef
        .split("/")
        .pop()
        ?.toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-+|-+$/g, "") || "level";
    let levelId = base;
    let suffix = 2;
    while (worldDoc.levels.some((l) => l.level_id === levelId)) {
      levelId = `${base}-${suffix}`;
      suffix += 1;
    }
    const x = 120 + worldDoc.levels.length * 200;
    const y = 120;
    setPending(true);
    try {
      await addLevel(levelId, newLevelAssetRef, x, y);
    } finally {
      setPending(false);
    }
  }, [worldDoc, newLevelAssetRef, pending, addLevel]);

  const handleConnect = useCallback(async () => {
    if (pending) return;
    if (!connectFrom || !connectTo) {
      reportError("Select two levels to connect.");
      return;
    }
    if (connectFrom === connectTo) {
      reportError("Select two different levels to connect.");
      return;
    }
    setPending(true);
    try {
      await connectLevels(
        connectFrom,
        connectTo,
        connectDirection,
        connectKind,
      );
    } finally {
      setPending(false);
    }
  }, [
    pending,
    connectFrom,
    connectTo,
    connectDirection,
    connectKind,
    connectLevels,
    reportError,
  ]);

  // TASK-770 AC3: re-run the Rust topology service on demand so a
  // destination deleted in another revision surfaces as a warning
  // without touching the in-memory document or its unsaved edits.
  const handleRefreshTopology = useCallback(async () => {
    if (pending) return;
    setPending(true);
    try {
      await refreshTopology();
    } finally {
      setPending(false);
    }
  }, [pending, refreshTopology]);

  // TASK-770 AC3: leaving World with unsaved topology changes asks
  // first; Cancel stays in World with every change intact, so
  // cancelling the exit can never lose work. Leaving keeps the
  // changes unsaved in this session (honest retention, TASK-757
  // snapshot) until Save persists them.
  const handleBackClick = useCallback(() => {
    if (isDirty) {
      setConfirmLeave(true);
      return;
    }
    onBackToScene?.();
  }, [isDirty, onBackToScene]);

  const handleRemoveLink = useCallback(
    async (linkId: string) => {
      if (pending) return;
      setPending(true);
      try {
        await removeLink(linkId);
      } finally {
        setPending(false);
      }
    },
    [pending, removeLink],
  );

  // If no world is loaded, show empty state with create/open actions
  if (!worldDoc) {
    return (
      <div className="world-workspace world-workspace--empty">
        <div className="world-workspace__empty-state">
          <p>No world loaded.</p>
          <p>Create a new world or open an existing one to get started.</p>
          {renderErrorBanner()}
          <div className="world-workspace__create-form">
            <input
              type="text"
              className="world-workspace__create-input"
              data-testid="world-create-name"
              placeholder="World name"
              value={newWorldName}
              disabled={pending}
              title={
                pending
                  ? "Please wait — a world operation is in progress"
                  : undefined
              }
              onChange={(e) => setNewWorldName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleCreateWorld();
              }}
            />
            <button
              type="button"
              className="world-workspace__action-btn"
              data-testid="world-create-btn"
              disabled={!newWorldName.trim() || pending}
              title={
                !newWorldName.trim()
                  ? "Name the world first"
                  : pending
                    ? "Please wait — a world operation is in progress"
                    : undefined
              }
              onClick={() => void handleCreateWorld()}
            >
              Create World
            </button>
          </div>
          {availableWorlds.length > 0 && (
            <div className="world-workspace__world-list">
              {availableWorlds.map((entry) => (
                <div
                  key={entry.logical_path}
                  className="world-workspace__world-list-item"
                >
                  <span>{entry.logical_path}</span>
                  <button
                    type="button"
                    className="world-workspace__action-btn"
                    data-testid="world-open-btn"
                    disabled={pending}
                    title={
                      pending
                        ? "Please wait — a world operation is in progress"
                        : undefined
                    }
                    onClick={() => void loadWorld(entry.logical_path)}
                  >
                    Open
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="world-workspace">
      {/* Toolbar */}
      <div className="world-workspace__toolbar">
        <span className="world-workspace__toolbar-title">{worldDoc.name}</span>
        <span
          className={`world-workspace__dirty ${isDirty ? "world-workspace__dirty--unsaved" : ""}`}
          data-testid="world-dirty-indicator"
        >
          {isDirty ? "Unsaved changes" : "Saved"}
        </span>
        <button
          type="button"
          className="world-workspace__action-btn"
          data-testid="world-save-btn"
          disabled={!isDirty || pending}
          onClick={() => void handleSaveWorld()}
          title="Save world"
        >
          Save
        </button>
        {confirmDelete ? (
          <>
            <span className="world-workspace__delete-confirm-label">
              Delete this world?
            </span>
            <button
              type="button"
              className="world-workspace__action-btn world-workspace__action-btn--danger"
              data-testid="world-delete-confirm-btn"
              disabled={pending}
              title={
                pending
                  ? "Please wait — a world operation is in progress"
                  : undefined
              }
              onClick={() => void handleDeleteWorld()}
            >
              Confirm Delete
            </button>
            <button
              type="button"
              className="world-workspace__action-btn"
              data-testid="world-delete-cancel-btn"
              disabled={pending}
              title={
                pending
                  ? "Please wait — a world operation is in progress"
                  : undefined
              }
              onClick={() => setConfirmDelete(false)}
            >
              Cancel
            </button>
          </>
        ) : (
          <button
            type="button"
            className="world-workspace__action-btn"
            data-testid="world-delete-btn"
            disabled={pending}
            onClick={() => setConfirmDelete(true)}
            title={
              pending
                ? "Please wait — a world operation is in progress"
                : "Delete world"
            }
          >
            Delete World
          </button>
        )}
        <div className="world-workspace__toolbar-actions">
          <button
            type="button"
            className={`world-workspace__layout-btn ${worldDoc.layout_policy.kind === "free" ? "active" : ""}`}
            data-testid="world-layout-free"
            aria-pressed={worldDoc.layout_policy.kind === "free"}
            onClick={() => handleLayoutPolicyChange({ kind: "free" })}
            title="Free layout"
          >
            Free
          </button>
          <button
            type="button"
            className={`world-workspace__layout-btn ${worldDoc.layout_policy.kind === "grid" ? "active" : ""}`}
            data-testid="world-layout-grid"
            aria-pressed={worldDoc.layout_policy.kind === "grid"}
            onClick={() =>
              handleLayoutPolicyChange({ kind: "grid", cell_size: 100 })
            }
            title="Grid layout"
          >
            Grid
          </button>
          <button
            type="button"
            className={`world-workspace__layout-btn ${worldDoc.layout_policy.kind === "horizontal" ? "active" : ""}`}
            data-testid="world-layout-horizontal"
            aria-pressed={worldDoc.layout_policy.kind === "horizontal"}
            onClick={() => handleLayoutPolicyChange({ kind: "horizontal" })}
            title="Horizontal layout"
          >
            H
          </button>
          <button
            type="button"
            className={`world-workspace__layout-btn ${worldDoc.layout_policy.kind === "vertical" ? "active" : ""}`}
            data-testid="world-layout-vertical"
            aria-pressed={worldDoc.layout_policy.kind === "vertical"}
            onClick={() => handleLayoutPolicyChange({ kind: "vertical" })}
            title="Vertical layout"
          >
            V
          </button>
        </div>
        <button
          type="button"
          className="world-workspace__back-btn"
          data-testid="world-back-btn"
          onClick={handleBackClick}
          title="Back to Scene"
        >
          ← Back
        </button>
      </div>

      {renderErrorBanner()}

      {/* TASK-771: reproducible region regeneration review for the
          selected level (compare + discard never mutates its
          document; adoption is gated in Rust on a reviewed diff). */}
      {(() => {
        const selected = worldDoc.levels.find(
          (l) => l.level_id === selectedLevelId,
        );
        return selected ? (
          <WorldRegionRegenerationPanel
            levelId={selected.level_id}
            assetRef={selected.asset_ref}
          />
        ) : null;
      })()}

      {/* Level + link actions */}
      <div className="world-workspace__actions">
        <div className="world-workspace__action-group">
          <button
            type="button"
            className="world-workspace__action-btn"
            data-testid="world-refresh-topology-btn"
            disabled={pending}
            title={
              pending
                ? "Please wait — a world operation is in progress"
                : "Re-run Rust topology validation (notices destinations deleted elsewhere)"
            }
            onClick={() => void handleRefreshTopology()}
          >
            Re-validate topology
          </button>
        </div>
        <div className="world-workspace__action-group">
          <label htmlFor="world-add-level-select">Add level:</label>
          <select
            id="world-add-level-select"
            data-testid="world-add-level-select"
            value={newLevelAssetRef}
            disabled={pending}
            title={
              pending
                ? "Please wait — a world operation is in progress"
                : undefined
            }
            onChange={(e) => setNewLevelAssetRef(e.target.value)}
          >
            <option value="">Select a scene asset…</option>
            {sceneAssetRefs.map((ref) => (
              <option key={ref} value={ref}>
                {ref}
              </option>
            ))}
          </select>
          <button
            type="button"
            className="world-workspace__action-btn"
            data-testid="world-add-level-btn"
            disabled={!newLevelAssetRef || pending}
            title={
              !newLevelAssetRef
                ? "Select a level asset first"
                : pending
                  ? "Please wait — a world operation is in progress"
                  : undefined
            }
            onClick={() => void handleAddLevel()}
          >
            Add Level
          </button>
        </div>
        <div className="world-workspace__action-group">
          <label htmlFor="world-connect-from">Connect:</label>
          <select
            id="world-connect-from"
            data-testid="world-connect-from"
            value={connectFrom}
            disabled={pending}
            title={
              pending
                ? "Please wait — a world operation is in progress"
                : undefined
            }
            onChange={(e) => setConnectFrom(e.target.value)}
          >
            <option value="">From…</option>
            {worldDoc.levels.map((level) => (
              <option key={level.level_id} value={level.level_id}>
                {level.level_id}
              </option>
            ))}
          </select>
          <span aria-hidden="true">→</span>
          <select
            id="world-connect-to"
            data-testid="world-connect-to"
            value={connectTo}
            disabled={pending}
            title={
              pending
                ? "Please wait — a world operation is in progress"
                : undefined
            }
            onChange={(e) => setConnectTo(e.target.value)}
          >
            <option value="">To…</option>
            {worldDoc.levels.map((level) => (
              <option key={level.level_id} value={level.level_id}>
                {level.level_id}
              </option>
            ))}
          </select>
          <select
            aria-label="Link direction"
            data-testid="world-connect-direction"
            value={connectDirection}
            disabled={pending}
            title={
              pending
                ? "Please wait — a world operation is in progress"
                : undefined
            }
            onChange={(e) => setConnectDirection(e.target.value)}
          >
            <option value="east">East</option>
            <option value="west">West</option>
            <option value="north">North</option>
            <option value="south">South</option>
            <option value="undirected">Undirected</option>
          </select>
          <select
            aria-label="Link kind"
            data-testid="world-connect-kind"
            value={connectKind}
            disabled={pending}
            title={
              pending
                ? "Please wait — a world operation is in progress"
                : undefined
            }
            onChange={(e) => setConnectKind(e.target.value)}
          >
            <option value="one_way">One-way</option>
            <option value="bidirectional">Bidirectional</option>
          </select>
          <button
            type="button"
            className="world-workspace__action-btn"
            data-testid="world-connect-btn"
            disabled={pending || worldDoc.levels.length < 2}
            title={
              pending
                ? "Please wait — a world operation is in progress"
                : worldDoc.levels.length < 2
                  ? "Connecting needs at least two levels in this world"
                  : undefined
            }
            onClick={() => void handleConnect()}
          >
            Connect
          </button>
        </div>
        {worldDoc.links.length > 0 && (
          <div className="world-workspace__action-group">
            <span>Links:</span>
            {worldDoc.links.map((link) => (
              <span key={link.id} className="world-workspace__link-item">
                <span>
                  {link.from} → {link.to}
                </span>
                <button
                  type="button"
                  className="world-workspace__action-btn"
                  data-testid={`world-remove-link-${link.id}`}
                  disabled={pending}
                  title={
                    pending
                      ? "Please wait — a world operation is in progress"
                      : undefined
                  }
                  onClick={() => void handleRemoveLink(link.id)}
                >
                  Remove
                </button>
              </span>
            ))}
          </div>
        )}
        {/* TASK-770 AC2: honest edge semantics — arrows are World
            edit edges, never presented as verified playable
            transitions (no such claim exists in the data). */}
        <span
          className="world-workspace__link-note"
          data-testid="world-link-edit-note"
        >
          Arrows are World edit edges — not verified playable transitions.
        </span>
      </div>

      {/* TASK-770 AC3: topology warnings with their cause (severity,
          code, level/link) so a broken destination deleted in
          another revision is readable, not just a badge count. */}
      {topologyIssues.length > 0 && (
        <div
          className="world-workspace__issues"
          data-testid="world-topology-issues"
          role="alert"
        >
          {topologyIssues.map((issue, index) => (
            <div
              key={`${issue.code}-${issue.level_id ?? ""}-${issue.link_id ?? ""}-${index}`}
              className={`world-workspace__issue world-workspace__issue--${issue.severity.toLowerCase()}`}
              data-testid={`world-topology-issue-${issue.code}`}
            >
              <strong>{issue.severity}</strong>
              <span>{issue.code}</span>
              <span>{issue.message}</span>
              {issue.level_id && <span>level: {issue.level_id}</span>}
              {issue.link_id && <span>link: {issue.link_id}</span>}
            </div>
          ))}
        </div>
      )}

      {/* Main canvas area */}
      <div className="world-workspace__canvas-wrapper">
        <div
          ref={canvasRef}
          className="world-workspace__canvas"
          onMouseMove={handleCanvasMouseMove}
          onMouseUp={handleCanvasMouseUp}
          onMouseLeave={handleCanvasMouseUp}
          onDoubleClick={handleCanvasDoubleClick}
        >
          {/* SVG layer for arrows */}
          <svg
            className="world-workspace__arrows"
            style={{
              position: "absolute",
              top: 0,
              left: 0,
              width: "100%",
              height: "100%",
              pointerEvents: "none",
              overflow: "visible",
            }}
          >
            {renderArrowMarker("arrowhead-warning", "#f59e0b")}
            {renderArrowMarker("arrowhead-error", "#ef4444")}
            {renderArrowMarker("arrowhead-normal", "#60a5fa")}
            {worldDoc.links.map((link) => {
              const fromLevel = worldDoc.levels.find(
                (l) => l.level_id === link.from,
              );
              const toLevel = worldDoc.levels.find(
                (l) => l.level_id === link.to,
              );
              if (!fromLevel || !toLevel) return null;

              const path = computeArrowPath(fromLevel, toLevel, link.direction);
              const hasIssue = topologyIssues.some(
                (issue) =>
                  issue.link_id === link.id && issue.severity === "Warning",
              );
              const hasError = topologyIssues.some(
                (issue) =>
                  issue.link_id === link.id && issue.severity === "Error",
              );
              const markerId = hasError
                ? "arrowhead-error"
                : hasIssue
                  ? "arrowhead-warning"
                  : "arrowhead-normal";

              return (
                <path
                  key={link.id}
                  d={path}
                  stroke={
                    hasError ? "#ef4444" : hasIssue ? "#f59e0b" : "#60a5fa"
                  }
                  strokeWidth={2}
                  fill="none"
                  markerEnd={`url(#${markerId})`}
                  opacity={0.8}
                  data-testid={`world-link-${link.id}`}
                  data-edge="edit"
                  data-verified-playable="false"
                >
                  <title>
                    {`${link.from} → ${link.to} (${link.direction}, ${link.kind}) — World edit edge, not a verified playable transition`}
                  </title>
                </path>
              );
            })}
          </svg>

          {/* Level squares */}
          {worldDoc.levels.map((level) => {
            const issues = getIssuesForLevel(level.level_id);
            const hasWarning = issues.some((i) => i.severity === "Warning");
            const hasError = issues.some((i) => i.severity === "Error");
            const isSelected = selectedLevelId === level.level_id;

            return (
              <div
                key={level.level_id}
                className={`world-workspace__level ${isSelected ? "world-workspace__level--selected" : ""} ${hasError ? "world-workspace__level--error" : ""} ${hasWarning ? "world-workspace__level--warning" : ""}`}
                style={{
                  left: level.position[0],
                  top: level.position[1],
                  width: LEVEL_SQUARE_SIZE,
                  height: LEVEL_SQUARE_SIZE,
                }}
                data-testid={`world-level-${level.level_id}`}
                data-level-id={level.level_id}
                data-asset-ref={level.asset_ref}
                data-selected={isSelected ? "true" : "false"}
                onMouseDown={(e) => handleLevelMouseDown(e, level)}
                onDoubleClick={(e) => {
                  // TASK-757: keep the canvas dblclick deselect from
                  // clobbering the node being opened so Volver restores
                  // the same World node.
                  e.stopPropagation();
                  void handleLevelDoubleClick(level);
                }}
                title={`${level.level_id} → ${level.asset_ref}`}
              >
                <span className="world-workspace__level-name">
                  {level.asset_ref.split("/").pop()}
                </span>
                {hasError && (
                  <span
                    className="world-workspace__badge world-workspace__badge--error"
                    title="Missing asset reference"
                  >
                    ⚠
                  </span>
                )}
                {hasWarning && !hasError && (
                  <span
                    className="world-workspace__badge world-workspace__badge--warning"
                    title="Topology issue"
                  >
                    ⚠
                  </span>
                )}
              </div>
            );
          })}
        </div>

        {/* Minimap */}
        <div className="world-workspace__minimap" data-testid="world-minimap">
          <div className="world-workspace__minimap-title">Minimap</div>
          <svg
            width={MINIMAP_WIDTH}
            height={MINIMAP_HEIGHT}
            className="world-workspace__minimap-svg"
          >
            {/* World bounds background */}
            <rect
              x={0}
              y={0}
              width={MINIMAP_WIDTH}
              height={MINIMAP_HEIGHT}
              fill="#1e1e1e"
              stroke="#3f3f46"
              strokeWidth={1}
            />
            {/* Level dots */}
            {worldDoc.levels.map((level) => {
              const pos = worldToMinimap(level.position[0], level.position[1]);
              const issues = getIssuesForLevel(level.level_id);
              const hasError = issues.some((i) => i.severity === "Error");
              return (
                <circle
                  key={level.level_id}
                  cx={pos.x + (LEVEL_SQUARE_SIZE * minimapWorldScale) / 2}
                  cy={pos.y + (LEVEL_SQUARE_SIZE * minimapWorldScale) / 2}
                  r={3}
                  fill={hasError ? "#ef4444" : "#60a5fa"}
                />
              );
            })}
            {/* Viewport rectangle */}
            <rect
              x={
                (-viewport.pan.x / viewport.zoom - worldBounds.minX) *
                minimapWorldScale
              }
              y={
                (-viewport.pan.y / viewport.zoom - worldBounds.minY) *
                minimapWorldScale
              }
              width={(800 / viewport.zoom) * minimapWorldScale}
              height={(600 / viewport.zoom) * minimapWorldScale}
              fill="none"
              stroke="#a855f7"
              strokeWidth={1}
              opacity={0.8}
            />
          </svg>
        </div>
      </div>

      {/* Status bar */}
      <div className="world-workspace__status">
        <span>
          {worldDoc.levels.length} level
          {worldDoc.levels.length !== 1 ? "s" : ""}
        </span>
        <span>
          {worldDoc.links.length} link{worldDoc.links.length !== 1 ? "s" : ""}
        </span>
        {topologyIssues.length > 0 && (
          <span className="world-workspace__status--warning">
            {topologyIssues.length} issue
            {topologyIssues.length !== 1 ? "s" : ""}
          </span>
        )}
      </div>

      {/* TASK-770 AC3: dirty-exit confirmation (Cancel = Stay). */}
      {confirmLeave && (
        <ConfirmDialog
          title="Unsaved world changes"
          message="Leave World with unsaved topology changes? Staying keeps every change in place. Leaving keeps them unsaved in this session until you Save."
          confirmLabel="Leave without saving"
          cancelLabel="Stay in World"
          onConfirm={() => {
            setConfirmLeave(false);
            onBackToScene?.();
          }}
          onCancel={() => setConfirmLeave(false)}
        />
      )}
    </div>
  );
}
