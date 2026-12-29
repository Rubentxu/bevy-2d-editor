/**
 * useWorldWorkspace — React hook for the World Workspace canvas.
 *
 * Wires to EditorGateway.world (ADR-0037 §ww-frontend-gateway) to:
 *   - Fetch the active world document and topology issues
 *   - Track selected level and drag state for the canvas
 *   - Provide viewport helpers for the canvas/minimap
 *
 * Exposes:
 *   worldDoc    — WorldSummary | null
 *   topologyIssues — readonly TopologyIssue[]
 *   selectedLevelId — string | null
 *   dragState     — { active: boolean; levelId?: string; startX?: number; startY?: number }
 *   viewport      — { zoom, pan, setZoom, setPan, reset }
 *   selectLevel(levelId) — void
 *   placeLevel(levelId, x, y) — Promise<void>
 *   connectLevels(from, to, direction, kind) — Promise<void>
 *   setLayoutPolicy(policy) — Promise<void>
 *   openLevel(levelId) — Promise<string> (asset ref)
 */

import { useCallback, useEffect, useState } from "react";
import {
  getEditorGateway,
  type LayoutPolicy,
  type TopologyIssue,
  type WorldSummary,
} from "../services/EditorGateway";
import { useCanvasViewport } from "./useCanvasViewport";

export interface WorldWorkspaceState {
  worldDoc: WorldSummary | null;
  topologyIssues: readonly TopologyIssue[];
  selectedLevelId: string | null;
  dragState: DragState;
  viewport: ViewportState;
  /** Last world operation failure cause, or null. Rendered as role=alert. */
  error: string | null;
  /** True when in-memory mutations have not been saved yet. */
  isDirty: boolean;
  clearError: () => void;
  /** Surface a client-side validation failure through the same banner. */
  reportError: (message: string) => void;
  selectLevel: (levelId: string | null) => void;
  placeLevel: (levelId: string, x: number, y: number) => Promise<void>;
  addLevel: (
    levelId: string,
    assetRef: string,
    x: number,
    y: number,
  ) => Promise<void>;
  connectLevels: (
    from: string,
    to: string,
    direction: string,
    kind: string,
  ) => Promise<void>;
  removeLink: (linkId: string) => Promise<void>;
  setLayoutPolicy: (policy: LayoutPolicy) => Promise<void>;
  openLevel: (levelId: string) => Promise<string>;
  loadWorld: (name: string) => Promise<void>;
  createWorld: (name: string) => Promise<void>;
  saveWorld: () => Promise<void>;
  deleteWorld: (worldId: string) => Promise<void>;
  refreshTopology: () => Promise<void>;
}

interface DragState {
  active: boolean;
  levelId?: string;
  startX?: number;
  startY?: number;
  currentX?: number;
  currentY?: number;
}

interface ViewportState {
  zoom: number;
  pan: { x: number; y: number };
  setZoom: (z: number) => void;
  setPan: (p: { x: number; y: number }) => void;
  reset: () => void;
}

// Debounce helper to avoid flooding WASM with rapid updates
function useDebounce<T>(value: T, delay: number): T {
  const [debouncedValue, setDebouncedValue] = useState<T>(value);
  useEffect(() => {
    const timer = setTimeout(() => setDebouncedValue(value), delay);
    return () => clearTimeout(timer);
  }, [value, delay]);
  return debouncedValue;
}

/**
 * TASK-757: durable per-session World workspace snapshot.
 *
 * WorldWorkspace unmounts whenever the editor switches to another mode
 * (for example opening a level document from a world square and coming
 * back with Volver). The hook's React state used to die with that
 * unmount, so returning on a multi-world project re-opened the first
 * catalog world, lost the selected level ("nodo") and reset the dirty
 * marker. This module snapshot keeps the same in-session view alive
 * across those unmounts — the World document itself stays authoritative
 * in the Rust thread-local, and the snapshot is rebuilt from Rust on
 * every page reload. The viewport framing already survives unmounts
 * through useCanvasViewport's module store.
 */
interface WorldSessionSnapshot {
  worldDoc: WorldSummary | null;
  activeWorldName: string | null;
  topologyIssues: readonly TopologyIssue[];
  selectedLevelId: string | null;
  isDirty: boolean;
}

let worldSessionSnapshot: WorldSessionSnapshot = {
  worldDoc: null,
  activeWorldName: null,
  topologyIssues: [],
  selectedLevelId: null,
  isDirty: false,
};

// ── TASK-160: lifted dirty signal for the App-level beforeunload guard ──
// `isDirty` in the hook below is the truth of the World surface (true
// after every successful mutation, false after load/create/save/
// delete). App.tsx folds it into the TASK-151 guard, but
// WorldWorkspace is rendered by AppShell, so prop-drilling a callback
// to the composition root would touch files outside this task's
// whitelist. Instead the hook publishes `isDirty` to this tiny
// external store and App subscribes via useSyncExternalStore.
// WorldWorkspace is the only consumer of this hook and mounts once
// (world mode), so a module singleton is safe; unmount resets it,
// mirroring CodeEditor's onDirtyChange(false) cleanup.
let worldDirtySnapshot = false;
const worldDirtyListeners = new Set<() => void>();

export function subscribeWorldDirty(listener: () => void): () => void {
  worldDirtyListeners.add(listener);
  return () => {
    worldDirtyListeners.delete(listener);
  };
}

export function getWorldDirtySnapshot(): boolean {
  return worldDirtySnapshot;
}

function setWorldDirtySnapshot(dirty: boolean): void {
  if (worldDirtySnapshot === dirty) return;
  worldDirtySnapshot = dirty;
  for (const listener of worldDirtyListeners) listener();
}

export function useWorldWorkspace(): WorldWorkspaceState {
  // TASK-757: rehydrate the in-session view when WorldWorkspace remounts
  // after a level round trip (Volver restores the same World node).
  const [worldDoc, setWorldDoc] = useState<WorldSummary | null>(
    () => worldSessionSnapshot.worldDoc,
  );
  const [topologyIssues, setTopologyIssues] = useState<
    readonly TopologyIssue[]
  >(() => worldSessionSnapshot.topologyIssues);
  const [selectedLevelId, setSelectedLevelId] = useState<string | null>(() => {
    const cached = worldSessionSnapshot.selectedLevelId;
    const levels = worldSessionSnapshot.worldDoc?.levels ?? [];
    return cached && levels.some((l) => l.level_id === cached) ? cached : null;
  });
  const [dragState, setDragState] = useState<DragState>({ active: false });
  const [activeWorldName, setActiveWorldName] = useState<string | null>(
    () => worldSessionSnapshot.activeWorldName,
  );
  const [error, setError] = useState<string | null>(null);
  const [isDirty, setIsDirty] = useState(() => worldSessionSnapshot.isDirty);

  // TASK-757: keep the session snapshot in step with the live world
  // view so a remount restores the same document, node and dirty flag.
  useEffect(() => {
    worldSessionSnapshot = {
      worldDoc,
      activeWorldName,
      topologyIssues,
      selectedLevelId,
      isDirty,
    };
  }, [worldDoc, activeWorldName, topologyIssues, selectedLevelId, isDirty]);

  // TASK-160: publish the surface truth to the App-level guard store.
  // TASK-757: no unmount reset — the dirty document survives the trip
  // to a level and back, so the unload guard must keep warning while
  // that unsaved World work is still only in the session snapshot.
  useEffect(() => {
    setWorldDirtySnapshot(isDirty);
  }, [isDirty]);

  const clearError = useCallback(() => setError(null), []);
  const reportError = useCallback((message: string) => setError(message), []);

  // Apply a successful mutation summary: refresh topology, track dirty.
  // Mutations (place/add/connect/remove/layout) mark dirty until saveWorld;
  // load/create/save clear it. Failures land in `error` with their cause.
  const applySummary = useCallback(
    async (summary: WorldSummary, dirty: boolean) => {
      setWorldDoc(summary);
      setIsDirty(dirty);
      setError(null);
      const topoResult = await getEditorGateway().world.validateTopology(
        summary.world_id,
      );
      if (topoResult.ok) {
        setTopologyIssues(topoResult.value);
      }
    },
    [],
  );

  const viewport = useCanvasViewport();

  // Debounce drag position updates to WASM
  const debouncedDrag = useDebounce(dragState, 150);

  // Load world by name and fetch topology issues
  const loadWorld = useCallback(
    async (name: string) => {
      const gateway = getEditorGateway();
      const result = await gateway.world.loadWorld(name);
      if (result.ok) {
        setActiveWorldName(name);
        await applySummary(result.value, false);
      } else {
        setError(`Failed to load world "${name}": ${result.error}`);
      }
    },
    [applySummary],
  );

  // Create a new world from the GUI and make it the active document.
  // The backend persists the empty document at creation, so it starts clean.
  const createWorld = useCallback(
    async (name: string) => {
      const gateway = getEditorGateway();
      const result = await gateway.world.createWorld(name);
      if (result.ok) {
        setActiveWorldName(name);
        await applySummary(result.value, false);
      } else {
        setError(`Failed to create world "${name}": ${result.error}`);
      }
    },
    [applySummary],
  );

  // Persist the active document (body + catalog version bump).
  const saveWorld = useCallback(async () => {
    const gateway = getEditorGateway();
    const result = await gateway.world.saveWorld();
    if (result.ok) {
      await applySummary(result.value, false);
    } else {
      setError(`Failed to save world: ${result.error}`);
    }
  }, [applySummary]);

  // Delete a world and clear the active document when it was open.
  const deleteWorld = useCallback(async (worldId: string) => {
    const gateway = getEditorGateway();
    const result = await gateway.world.deleteWorld(worldId);
    if (result.ok) {
      setWorldDoc((current) =>
        current?.world_id === worldId ? null : current,
      );
      setTopologyIssues([]);
      setSelectedLevelId(null);
      setIsDirty(false);
      setError(null);
    } else {
      setError(`Failed to delete world: ${result.error}`);
    }
  }, []);

  // Refresh topology issues for the active world
  const refreshTopology = useCallback(async () => {
    if (!worldDoc) return;
    const gateway = getEditorGateway();
    const result = await gateway.world.validateTopology(worldDoc.world_id);
    if (result.ok) {
      setTopologyIssues(result.value);
    }
  }, [worldDoc]);

  // Place (move) a level at the given canvas position
  const placeLevel = useCallback(
    async (levelId: string, x: number, y: number) => {
      const gateway = getEditorGateway();
      const result = await gateway.world.placeLevel(levelId, x, y);
      if (result.ok) {
        await applySummary(result.value, true);
      } else {
        setError(`Failed to move level "${levelId}": ${result.error}`);
      }
    },
    [applySummary],
  );

  // Add a new level (existing Scene Asset) to the active world
  const addLevel = useCallback(
    async (levelId: string, assetRef: string, x: number, y: number) => {
      const gateway = getEditorGateway();
      const result = await gateway.world.addLevel(levelId, assetRef, x, y);
      if (result.ok) {
        await applySummary(result.value, true);
      } else {
        setError(`Failed to add level "${assetRef}" to world: ${result.error}`);
      }
    },
    [applySummary],
  );

  // Connect two levels with a directional link
  const connectLevels = useCallback(
    async (from: string, to: string, direction: string, kind: string) => {
      const gateway = getEditorGateway();
      const result = await gateway.world.connectLevels(
        from,
        to,
        direction,
        kind,
      );
      if (result.ok) {
        await applySummary(result.value, true);
      } else {
        setError(`Failed to connect "${from}" to "${to}": ${result.error}`);
      }
    },
    [applySummary],
  );

  // Remove a link from the active world
  const removeLink = useCallback(
    async (linkId: string) => {
      const gateway = getEditorGateway();
      const result = await gateway.world.removeLink(linkId);
      if (result.ok) {
        await applySummary(result.value, true);
      } else {
        setError(`Failed to remove link "${linkId}": ${result.error}`);
      }
    },
    [applySummary],
  );

  // Set the layout policy for the active world
  const setLayoutPolicy = useCallback(
    async (policy: LayoutPolicy) => {
      const gateway = getEditorGateway();
      const result = await gateway.world.setLayoutPolicy(policy);
      if (result.ok) {
        await applySummary(result.value, true);
      } else {
        setError(`Failed to set layout policy: ${result.error}`);
      }
    },
    [applySummary],
  );

  // Open a level from the world workspace
  const openLevel = useCallback(async (levelId: string): Promise<string> => {
    const gateway = getEditorGateway();
    const result = await gateway.world.openLevel(levelId);
    if (!result.ok) {
      throw new Error(result.error);
    }
    return result.value;
  }, []);

  // Update level position during drag (debounced)
  useEffect(() => {
    if (
      debouncedDrag.active &&
      debouncedDrag.levelId &&
      debouncedDrag.currentX !== undefined &&
      debouncedDrag.currentY !== undefined &&
      worldDoc
    ) {
      // Find the level and update if position changed significantly
      const level = worldDoc.levels.find(
        (l) => l.level_id === debouncedDrag.levelId,
      );
      if (level) {
        const dx = Math.abs(debouncedDrag.currentX - level.position[0]);
        const dy = Math.abs(debouncedDrag.currentY - level.position[1]);
        if (dx > 2 || dy > 2) {
          void placeLevel(
            debouncedDrag.levelId,
            debouncedDrag.currentX,
            debouncedDrag.currentY,
          );
        }
      }
    }
  }, [debouncedDrag, worldDoc, placeLevel]);

  return {
    worldDoc,
    topologyIssues,
    selectedLevelId,
    dragState,
    viewport: {
      zoom: viewport.zoom,
      pan: viewport.pan,
      setZoom: viewport.setZoom,
      setPan: viewport.setPan,
      reset: viewport.reset,
    },
    error,
    isDirty,
    clearError,
    reportError,
    selectLevel: setSelectedLevelId,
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
  };
}
