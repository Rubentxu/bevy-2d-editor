import { useLayoutEffect, useMemo, useRef, useState, useEffect } from "react";
import { SceneDocument } from "../hooks/useSceneState";
import {
  SceneInstance,
  parseInstanceChild,
  fetchAssetForInstance,
  type SceneAssetDocument,
} from "../services/scene-assets";
import { buildHierarchyIndex, searchVisibleEntities } from "./hierarchy-index";
import type { EditorCommandDescriptor } from "../commands/editorCommands";
import {
  FEATURED_SAMPLE_ID,
  SAMPLES,
  type SampleId,
} from "../services/sampleLoader";

/**
 * TASK-36 — row-windowing gate. Above this many visible rows the
 * panel renders only the viewport window (plus overscan) between
 * two spacer divs; below it renders every row exactly as before.
 * The threshold comes from the measured cost of the unwindowed
 * panel at 10k entities (task36-virtualization-results.md):
 * selection re-renders every row, ~0.38 ms/row under 4x CPU
 * throttle (3.8 s at 10k), so ~250 rows is the largest
 * unwindowed list whose selection stays near a 100 ms budget.
 */
const VIRTUALIZE_THRESHOLD = 250;
/** Extra rows rendered beyond each viewport edge. */
const OVERSCAN_ROWS = 15;
/** Used until the first row's real height is measured. */
const FALLBACK_ROW_HEIGHT = 30;
/**
 * Viewport height assumed for the very first windowed commit,
 * before layout reads run. Keeps that commit small; the measured
 * height replaces this immediately after.
 */
const FALLBACK_VIEWPORT_HEIGHT = 600;

/**
 * Nearest ancestor that actually scrolls (`overflow-y: auto/scroll`).
 * In the real app the hierarchy panel sits in a block wrapper
 * inside a scrolling dock body, so the panel's own height would
 * otherwise grow with content and windowing would never engage.
 */
function findScrollableAncestor(el: HTMLElement | null): HTMLElement | null {
  let node = el?.parentElement ?? null;
  while (node) {
    const overflowY = getComputedStyle(node).overflowY;
    if (overflowY === "auto" || overflowY === "scroll") return node;
    node = node.parentElement;
  }
  return null;
}

interface Props {
  scene: SceneDocument | null;
  selectedId: string | null;
  onSelect: (id: string | null) => void;
  onRename: (entityId: string, newName: string) => void;
  /**
   * TASK-16: drag-to-reparent intent. The parent routes this through
   * the typed SceneApi — this panel never builds a command envelope
   * or touches the bridge. `newParent` is `null` for the scene root.
   */
  onReparent: (entityId: string, newParent: string | null) => void;
  instances?: Record<string, SceneInstance>;
  onCreateEntity?: () => void;
  /**
   * Phase 3.4 — external rename trigger (F2 shortcut). When this number
   * changes, the panel starts inline-renaming the currently selected
   * entity (if any). The parent owns the counter and bumps it from a
   * keyboard handler.
   */
  renameRequest?: number;
  // v0.82 P2 (ADR-0025): modifier-aware multi-select entry point. When
  // supplied, Shift/Ctrl clicks are routed here so the parent can
  // extend or toggle the selection. Without it, HierarchyPanel falls
  // back to the legacy single-id `onSelect` behaviour.
  onSelectModifier?: (id: string, modifier: "range" | "toggle") => void;
  // Optional set of currently selected ids — when supplied, the
  // selected class is applied to every matching row, not just the
  // primary `selectedId` (which is the most-recently-clicked single
  // id used for the inspector fallback).
  selectedIds?: Set<string>;
  // Logic Workflow v2 actions (PR4)
  onAttachLogic?: (instanceId: string) => void;
  onOpenBoundLogic?: (entityId: string) => void;
  onCreateFromRecipe?: () => void;
  onInspectRuntimeLogic?: () => void;
  /**
   * TASK-45: the shared `edit.delete` descriptor. When supplied,
   * right-clicking a row opens a context menu projecting it
   * (label + shortcut) and invoking `run(entityId)` — the same
   * typed use case the menu, palette and Delete key invoke.
   * Absent = no context menu (standalone renders).
   */
  deleteEntityCommand?: EditorCommandDescriptor;
  /**
   * TASK-446/457: the shared `edit.new-entity` descriptor. When
   * supplied, every Add Entity button (header in both states, plus
   * the empty-state CTA) projects its label + shortcut instead of
   * re-declaring the text. The click still routes through
   * `onCreateEntity` (TASK-457 changes labels only). Absent =
   * standalone renders fall back to the same literal, defined once
   * below.
   */
  addEntityCommand?: EditorCommandDescriptor;
  /**
   * TASK-543: open a bundled example through the guarded sample
   * route (`handleOpenSample`, TASK-538). Rendered only in the
   * empty state, beside the Add Entity CTA. Absent = no example
   * CTA (standalone renders).
   */
  onOpenSample?: (id: SampleId) => void;
  /**
   * TASK-782: scene resource library visibility + toggle (search/drag a
   * resource, place instances and open definitions without leaving Scene).
   */
  resourceLibraryOpen?: boolean;
  onToggleResourceLibrary?: () => void;
  /**
   * TASK-782: open the read-only definition window of the resource behind
   * an instance row (never leaves the scene, never opens the asset slot).
   */
  onOpenDefinition?: (assetRef: string, instanceId: string) => void;
}

/** TASK-79: parent segment of an asset local path ("/root/door" -> "/root"). */
function assetParentPath(localPath: string): string | null {
  const idx = localPath.lastIndexOf("/");
  return idx > 0 ? localPath.slice(0, idx) : null;
}

/**
 * Compute the component-override status color for a Scene Instance.
 * Returns CSS color string or null if no component overrides exist.
 */
function overrideStatusColor(instance: SceneInstance): string | null {
  const allPatches = [
    ...instance.component_overrides,
    ...instance.orphaned_component_overrides,
  ];
  if (allPatches.length === 0) return null;
  if (
    allPatches.some((p) => p.status === "conflict" || p.status === "orphaned")
  )
    return "var(--color-error)"; // error token (TASK-32)
  if (allPatches.some((p) => p.status === "stale"))
    return "var(--color-warning)"; // warning token (TASK-32)
  return "var(--color-success)"; // success token — all active (TASK-32)
}

/**
 * TASK-366: readable row labels. The raw stable id (`ent_…`) must
 * never be the headline text of a row, so a label is a machine id
 * only when nothing legible exists — and even then we generate
 * `Entity N` (the same shape `handleCreateEntity` assigns, TASK-358)
 * instead of showing the id.
 *
 * Order: usable `entity.name` first (it is the field RenameEntity
 * writes, so renames keep sticking), then the `editor.Name`
 * component value (scenes/assets that carry the label only there),
 * then a generated `Entity N` skipping numbers already in use.
 */
function isRawIdLike(label: string, id: string): boolean {
  return label === id || /^ent_\d/.test(label) || label.startsWith("inst_");
}

function nameComponentLabel(
  entity: SceneDocument["entities"][number],
): string | null {
  const component = entity.components.find(
    (c) =>
      c.type_id === "editor.Name" ||
      c.type_id === "Name" ||
      c.type_id.endsWith(".Name"),
  );
  const value = component?.values?.name;
  if (typeof value !== "string") return null;
  const label = value.trim();
  if (label === "" || isRawIdLike(label, entity.id)) return null;
  return label;
}

function usableEntityLabel(
  entity: SceneDocument["entities"][number],
): string | null {
  const name = (entity.name ?? "").trim();
  if (name !== "" && !isRawIdLike(name, entity.id)) return name;
  return nameComponentLabel(entity);
}

function entityIcon(entity: SceneDocument["entities"][number]): string {
  const types = entity.components.map((component) => component.type_id);
  if (types.some((typeId) => typeId.endsWith("Sprite2D"))) return "🖼️";
  if (
    types.length > 0 &&
    types.every((typeId) => typeId.endsWith("Transform2D"))
  )
    return "⊕";
  return "📦";
}

// ── Row Badges (Phase 2.3) ──────────────────────────────────────────────────

interface BadgeProps {
  className?: string;
  title?: string;
  testId?: string;
  children?: React.ReactNode;
}

/** InstanceBadge — marks entities that are children of a Scene Instance. */
function InstanceBadge({ title, testId, children }: BadgeProps) {
  return (
    <span
      className="badge badge-instance"
      data-testid={testId}
      title={title ?? "Scene Instance child"}
    >
      {children}
    </span>
  );
}

/** LogicBadge — marks entities bound to a LogicInstance. */
function LogicBadge({ title, testId, children }: BadgeProps) {
  return (
    <span
      className="badge badge-logic"
      data-testid={testId}
      title={title ?? "Logic-bound entity"}
    >
      {children}
    </span>
  );
}

/** OverrideBadge — marks entities with component override status. */
function OverrideBadge({
  status,
  testId,
}: {
  status: "active" | "stale" | "conflict" | "orphaned";
  testId?: string;
}) {
  const labels: Record<string, string> = {
    active: "A",
    stale: "S",
    conflict: "C",
    orphaned: "O",
  };
  return (
    <span
      className={`badge badge-override badge-override-${status}`}
      data-testid={testId}
      title={`Override: ${status}`}
    >
      {labels[status] ?? "?"}
    </span>
  );
}

/** WarningBadge — marks entities in a warning state. */
function WarningBadge({ title, testId, children }: BadgeProps) {
  return (
    <span
      className="badge badge-warning"
      data-testid={testId}
      title={title ?? "Warning"}
    >
      {children ?? "⚠"}
    </span>
  );
}

export default function HierarchyPanel({
  scene,
  selectedId,
  onSelect,
  onRename,
  onReparent,
  instances = {},
  onCreateEntity,
  renameRequest = 0,
  onSelectModifier,
  selectedIds,
  onAttachLogic,
  onOpenBoundLogic,
  onCreateFromRecipe,
  onInspectRuntimeLogic,
  deleteEntityCommand,
  addEntityCommand,
  onOpenSample,
  resourceLibraryOpen = false,
  onToggleResourceLibrary,
  onOpenDefinition,
}: Props) {
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editValue, setEditValue] = useState("");
  const [searchQuery, setSearchQuery] = useState("");
  const [draggedId, setDraggedId] = useState<string | null>(null);
  const [dragOverId, setDragOverId] = useState<string | null>(null);
  // TASK-36: roving-tabindex focus + windowing scroll state.
  const [focusedId, setFocusedId] = useState<string | null>(null);
  const [zoneScrollTop, setZoneScrollTop] = useState(0);
  const [zoneViewportH, setZoneViewportH] = useState(0);
  const [rowHeight, setRowHeight] = useState(FALLBACK_ROW_HEIGHT);
  // Pixel height cap taken from the nearest scrolling ancestor
  // (null = no such ancestor; the flex column bounds the zone).
  const [panelCapPx, setPanelCapPx] = useState<number | null>(null);
  const panelRef = useRef<HTMLDivElement | null>(null);
  const zoneRef = useRef<HTMLDivElement | null>(null);
  // TASK-545: refocused after the no-results "clear search" action.
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const scrollRafRef = useRef<number | null>(null);
  // TASK-30: bumped whenever the next committed render must move
  // DOM focus to the focused row (keyboard move, rename return,
  // delete replacement) — the row may have just (re)mounted.
  const [focusNonce, setFocusNonce] = useState(0);
  // TASK-30: rows collapsed via ArrowLeft (APG treeview). Descendants
  // of a collapsed row leave the display list; the row itself stays.
  const [collapsedIds, setCollapsedIds] = useState<ReadonlySet<string>>(
    new Set(),
  );
  // TASK-30: Space grabs the focused row for a keyboard reparent;
  // a later Space drops it on the then-focused row. Same onReparent
  // intent as mouse drag (TASK-16 envelope downstream).
  const [grabbedId, setGrabbedId] = useState<string | null>(null);
  // TASK-465: local (pre-send) reparent rejection reason, rendered
  // inline with role=alert. Cleared on the next grab/send.
  const [reparentRejection, setReparentRejection] = useState<string | null>(
    null,
  );
  // TASK-45: row context menu (delete projection) anchor.
  const [contextMenu, setContextMenu] = useState<{
    id: string;
    x: number;
    y: number;
  } | null>(null);
  // TASK-132 (D3): clamped on-screen position, measured once the
  // menu mounts (useLayoutEffect below) so it flips/clamps inside
  // the panel and viewport instead of overflowing the right edge.
  const [contextMenuPos, setContextMenuPos] = useState<{
    x: number;
    y: number;
  } | null>(null);
  const contextMenuRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (contextMenu === null) return;
    const targetId = contextMenu.id;
    const close = (returnFocus: boolean) => {
      setContextMenu(null);
      setContextMenuPos(null);
      if (returnFocus) {
        // TASK-132 (D3): Escape returns focus to the row the menu
        // was opened for (same roving-focus nonce as rename).
        setFocusedId(targetId);
        setFocusNonce((nonce) => nonce + 1);
      }
    };
    const onDocumentClick = (event: MouseEvent) => {
      if (contextMenuRef.current?.contains(event.target as Node)) return;
      close(false);
    };
    const onDocumentKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      // Capture phase: close before the zone/grab handlers see it.
      event.preventDefault();
      event.stopPropagation();
      close(true);
    };
    const onWindowResize = () => close(false);
    document.addEventListener("click", onDocumentClick);
    document.addEventListener("keydown", onDocumentKeyDown, true);
    window.addEventListener("resize", onWindowResize);
    return () => {
      document.removeEventListener("click", onDocumentClick);
      document.removeEventListener("keydown", onDocumentKeyDown, true);
      window.removeEventListener("resize", onWindowResize);
    };
  }, [contextMenu]);
  // TASK-132 (D3): flip/clamp the menu inside the intersection of
  // the hierarchy panel and the viewport (viewport alone when the
  // panel is absent or smaller than the menu).
  useLayoutEffect(() => {
    if (contextMenu === null) return;
    const menu = contextMenuRef.current;
    if (!menu) return;
    const margin = 8;
    const rect = menu.getBoundingClientRect();
    let boundLeft = margin;
    let boundTop = margin;
    let boundRight = window.innerWidth - margin;
    let boundBottom = window.innerHeight - margin;
    const panelRect = panelRef.current?.getBoundingClientRect();
    if (panelRect && panelRect.width > 0 && panelRect.height > 0) {
      boundLeft = Math.max(boundLeft, panelRect.left + margin);
      boundTop = Math.max(boundTop, panelRect.top + margin);
      boundRight = Math.min(boundRight, panelRect.right - margin);
      boundBottom = Math.min(boundBottom, panelRect.bottom - margin);
    }
    if (
      rect.width > boundRight - boundLeft ||
      rect.height > boundBottom - boundTop
    ) {
      boundLeft = margin;
      boundTop = margin;
      boundRight = window.innerWidth - margin;
      boundBottom = window.innerHeight - margin;
    }
    let x = contextMenu.x;
    let y = contextMenu.y;
    if (x + rect.width > boundRight) x = boundRight - rect.width;
    if (y + rect.height > boundBottom) y = boundBottom - rect.height;
    x = Math.max(boundLeft, x);
    y = Math.max(boundTop, y);
    setContextMenuPos({ x, y });
  }, [contextMenu]);
  // Last on-screen index of the focused row, so a delete can land
  // focus on the row that takes its place.
  const focusedIndexRef = useRef(0);

  // TASK-79: PlaceInstance registers the instance but does not
  // materialize its children into doc.entities, so the hierarchy
  // expands each instance from its source asset as a read-only view
  // (the document is not touched). Rows use the id_map stable ids so
  // selection, badges and the Inspector instance pipeline all key on
  // the same ids a materialized doc would carry.
  const [assetByInstance, setAssetByInstance] = useState<
    Record<string, SceneAssetDocument>
  >({});
  const fetchingInstancesRef = useRef<Set<string>>(new Set());
  useEffect(() => {
    for (const instance of Object.values(instances)) {
      const iid = instance.instance_id;
      if (fetchingInstancesRef.current.has(iid)) continue;
      const cached = assetByInstance[iid];
      if (cached) {
        // Refetch when the cached asset no longer covers the id_map
        // (entity restored/added in the asset after our first fetch);
        // id_map is the source of truth for expected children.
        const cachedLocalIds = new Set(
          cached.entities.map((entity) => entity.local_id),
        );
        const covered = Object.keys(instance.id_map ?? {}).every((lid) =>
          cachedLocalIds.has(lid),
        );
        if (covered) continue;
      }
      fetchingInstancesRef.current.add(iid);
      void fetchAssetForInstance(instance)
        .then((asset) => {
          if (asset) {
            fetchingInstancesRef.current.delete(iid);
            setAssetByInstance((prev) => ({ ...prev, [iid]: asset }));
          }
          // Null (asset not resolvable yet): keep the id in the set so
          // the 500 ms instances poll does not refetch in a loop.
        })
        .catch(() => {
          // Keep the id marked; a later mount retries the fetch.
        });
    }
  }, [instances, assetByInstance]);

  const syntheticInstanceEntities = useMemo(() => {
    if (!scene) return [];
    const sceneIds = new Set(scene.entities.map((entity) => entity.id));
    const out: SceneDocument["entities"] = [];
    for (const instance of Object.values(instances)) {
      const asset = assetByInstance[instance.instance_id];
      if (!asset) continue;
      const idMap = instance.id_map ?? {};
      const parentLocalByChild = new Map<string, string>();
      for (const rel of asset.relationships ?? []) {
        // Rust serde renames the variant "child"; the TS type says
        // "Child". Accept both spellings from the wire.
        if (rel.kind === "Child" || (rel.kind as unknown) === "child") {
          parentLocalByChild.set(rel.to_local_id, rel.from_local_id);
        }
      }
      const localIdByPath = new Map(
        asset.entities.map((entity) => [entity.local_path, entity.local_id]),
      );
      for (const assetEntity of asset.entities) {
        const stableId =
          idMap[assetEntity.local_id] ??
          `${instance.instance_id}_${assetEntity.local_id}`;
        if (sceneIds.has(stableId)) continue;
        const parentPath = assetParentPath(assetEntity.local_path);
        const parentLocal =
          parentLocalByChild.get(assetEntity.local_id) ??
          (parentPath ? localIdByPath.get(parentPath) : undefined);
        const parent =
          parentLocal && idMap[parentLocal] ? idMap[parentLocal] : undefined;
        out.push({
          id: stableId,
          name: assetEntity.name,
          parent,
          components: assetEntity.components,
        });
      }
    }
    return out;
  }, [scene, instances, assetByInstance]);

  // TASK-782: stable ids of the synthetic root row of each resolvable
  // instance — the row that carries the "open definition" affordance.
  const instanceRootEntityIds = useMemo(() => {
    const ids = new Set<string>();
    if (!scene) return ids;
    for (const instance of Object.values(instances)) {
      const asset = assetByInstance[instance.instance_id];
      if (!asset) continue;
      const idMap = instance.id_map ?? {};
      const childLocals = new Set<string>();
      for (const rel of asset.relationships ?? []) {
        if (rel.kind === "Child" || (rel.kind as unknown) === "child") {
          childLocals.add(rel.to_local_id);
        }
      }
      for (const assetEntity of asset.entities) {
        if (childLocals.has(assetEntity.local_id)) continue;
        ids.add(
          idMap[assetEntity.local_id] ??
            `${instance.instance_id}_${assetEntity.local_id}`,
        );
        break;
      }
    }
    return ids;
  }, [scene, instances, assetByInstance]);

  const allEntities = useMemo(
    () => (scene ? [...scene.entities, ...syntheticInstanceEntities] : []),
    [scene, syntheticInstanceEntities],
  );

  // TASK-366: display entities carry the readable label as `name`
  // (presentation only — ids, parents and components are untouched,
  // and the document is never written from here). Index + search run
  // over the labeled copies so searching matches what the row shows.
  // Generated labels skip every number already used by a real label,
  // computed over the full entity set (stable under filtering).
  const labeledEntities = useMemo(() => {
    const used = new Set<string>();
    for (const entity of allEntities) {
      const label = usableEntityLabel(entity);
      if (label !== null) used.add(label);
    }
    let nextGenerated = 1;
    return allEntities.map((entity) => {
      const label = usableEntityLabel(entity);
      if (label !== null) {
        return label === entity.name ? entity : { ...entity, name: label };
      }
      let generated = `Entity ${nextGenerated}`;
      while (used.has(generated)) {
        nextGenerated += 1;
        generated = `Entity ${nextGenerated}`;
      }
      used.add(generated);
      nextGenerated += 1;
      return { ...entity, name: generated };
    });
  }, [allEntities]);

  // TASK-366: labels shared by more than one entity are ambiguous,
  // so only those rows show the raw id — attenuated, behind the
  // label. Unique rows keep the id in the title tooltip only.
  const duplicateLabels = useMemo(() => {
    const counts = new Map<string, number>();
    for (const entity of labeledEntities) {
      counts.set(entity.name, (counts.get(entity.name) ?? 0) + 1);
    }
    const duplicated = new Set<string>();
    for (const [label, count] of counts) {
      if (count > 1) duplicated.add(label);
    }
    return duplicated;
  }, [labeledEntities]);

  // TASK-29: hierarchy indexes are derived once per scene revision.
  // `useSceneState` has no revision field — it publishes a new
  // `scene` object on every refresh/dispatch — so `scene` identity
  // is the memo key (no global cache).
  const hierarchyIndex = useMemo(
    () => (scene ? buildHierarchyIndex(labeledEntities) : null),
    [scene, labeledEntities],
  );

  // Search keeps ancestors of matches (with their true depth) so a
  // matched child stays in context; row order stays array order.
  const visibleEntities = useMemo(() => {
    if (!scene || !hierarchyIndex) return [];
    return searchVisibleEntities(labeledEntities, hierarchyIndex, searchQuery);
  }, [scene, labeledEntities, hierarchyIndex, searchQuery]);

  // TASK-30: display list = search-visible rows minus descendants
  // of collapsed rows. Descendants are collected through the
  // resolved children buckets, so the cost is the hidden subtree.
  const displayEntities = useMemo(() => {
    if (!hierarchyIndex || collapsedIds.size === 0) return visibleEntities;
    const hidden = new Set<string>();
    const stack = [...collapsedIds];
    while (stack.length > 0) {
      const id = stack.pop() as string;
      for (const child of hierarchyIndex.childrenByParent.get(id) ?? []) {
        if (!hidden.has(child.id)) {
          hidden.add(child.id);
          stack.push(child.id);
        }
      }
    }
    return visibleEntities.filter((entity) => !hidden.has(entity.id));
  }, [visibleEntities, hierarchyIndex, collapsedIds]);

  // TASK-545: a non-blank query with zero visible entities is the
  // no-results state (message + clear action below), distinct from
  // the empty-scene CTA state (`allEntities.length === 0` branch,
  // TASK-543), which this never replaces.
  const trimmedSearchQuery = searchQuery.trim();
  const noSearchResults =
    trimmedSearchQuery !== "" && visibleEntities.length === 0;

  // TASK-30 (APG flat treeview): aria-setsize/posinset over the
  // visible sibling set (same resolved parent). Computed over the
  // full display list, not the mounted window, so unmounted rows
  // keep correct values when they mount.
  const siblingInfo = useMemo(() => {
    const info = new Map<string, { setsize: number; posinset: number }>();
    if (!hierarchyIndex) return info;
    const counts = new Map<string | null, number>();
    for (const entity of displayEntities) {
      const key = hierarchyIndex.parentById.get(entity.id) ?? null;
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    const seen = new Map<string | null, number>();
    for (const entity of displayEntities) {
      const key = hierarchyIndex.parentById.get(entity.id) ?? null;
      const posinset = (seen.get(key) ?? 0) + 1;
      seen.set(key, posinset);
      info.set(entity.id, {
        setsize: counts.get(key) ?? 0,
        posinset,
      });
    }
    return info;
  }, [displayEntities, hierarchyIndex]);

  // ── TASK-36: row windowing + keyboard traversal ─────────────────────
  // Only the slice [windowStart, windowEnd) mounts; spacer divs keep
  // the scrollbar geometry identical to the unwindowed list. Order,
  // depth indentation (hierarchyIndex.depthById), selection and
  // search filtering are untouched — `visibleEntities` stays the
  // single source of rows.
  const virtualized = displayEntities.length > VIRTUALIZE_THRESHOLD;
  const windowStart = virtualized
    ? Math.max(
        0,
        Math.min(
          Math.floor(zoneScrollTop / rowHeight) - OVERSCAN_ROWS,
          displayEntities.length,
        ),
      )
    : 0;
  const windowEnd = virtualized
    ? Math.min(
        displayEntities.length,
        Math.max(
          windowStart,
          Math.ceil(
            (zoneScrollTop + (zoneViewportH || FALLBACK_VIEWPORT_HEIGHT)) /
              rowHeight,
          ) + OVERSCAN_ROWS,
        ),
      )
    : displayEntities.length;
  const windowRows = virtualized
    ? displayEntities.slice(windowStart, windowEnd)
    : displayEntities;
  // Roving tabindex: the focused row (else selected, else first) is
  // the only tab stop in the list.
  const rovingId = focusedId ?? selectedId ?? displayEntities[0]?.id ?? null;

  // Measure viewport + real row height before paint whenever the
  // windowed mode engages or the row count changes. When a
  // scrolling ancestor exists, cap the panel to its height first
  // (the zone's own height is content-sized until then) and use
  // the ancestor height as the viewport upper bound; the zone
  // ResizeObserver below refines it to the exact value.
  useLayoutEffect(() => {
    if (!virtualized) return;
    const zone = zoneRef.current;
    if (!zone) return;
    const scroller = findScrollableAncestor(panelRef.current);
    if (scroller) {
      setPanelCapPx(scroller.clientHeight);
      setZoneViewportH(scroller.clientHeight);
    } else {
      setPanelCapPx(null);
      setZoneViewportH(zone.clientHeight);
    }
    setZoneScrollTop(zone.scrollTop);
    const row = zone.querySelector(
      '[data-testid^="hierarchy-entity-"]',
    ) as HTMLElement | null;
    if (row) {
      const measured = row.getBoundingClientRect().height;
      if (measured > 0 && Math.abs(measured - rowHeight) > 0.5) {
        setRowHeight(measured);
      }
    }
  }, [virtualized, displayEntities.length, rowHeight]);

  // Track viewport height across dock/window resizes.
  useEffect(() => {
    if (!virtualized) return;
    const zone = zoneRef.current;
    if (!zone) return;
    const observer = new ResizeObserver(() =>
      setZoneViewportH(zone.clientHeight),
    );
    observer.observe(zone);
    return () => observer.disconnect();
  }, [virtualized]);

  // Keep the panel height cap in sync with the scrolling
  // ancestor (dock resizes, bottom dock toggles).
  useEffect(() => {
    if (!virtualized) return;
    const scroller = findScrollableAncestor(panelRef.current);
    if (!scroller) return;
    const target = scroller;
    const observer = new ResizeObserver(() =>
      setPanelCapPx(target.clientHeight),
    );
    observer.observe(target);
    return () => observer.disconnect();
  }, [virtualized]);

  // Cancel a pending scroll frame on unmount.
  useEffect(
    () => () => {
      if (scrollRafRef.current !== null) {
        cancelAnimationFrame(scrollRafRef.current);
      }
    },
    [],
  );

  // Remember where the focused row sits so its replacement can be
  // picked when it disappears (delete / filter / collapse).
  useEffect(() => {
    const index = displayEntities.findIndex(
      (entity) => entity.id === focusedId,
    );
    if (index >= 0) focusedIndexRef.current = index;
  }, [displayEntities, focusedId]);

  // A focused id that left the display list must not keep the roving
  // tab stop. TASK-30: move focus+tab stop to the row that took its
  // place (clamped to the last row) — but only reclaim DOM focus
  // when it was actually lost (deleted row unmounted → <body>),
  // never steal it from the search/rename inputs.
  useEffect(() => {
    if (focusedId === null) return;
    if (displayEntities.some((entity) => entity.id === focusedId)) return;
    const index = Math.min(focusedIndexRef.current, displayEntities.length - 1);
    const replacement =
      index >= 0 ? (displayEntities[index]?.id ?? null) : null;
    setFocusedId(replacement);
    if (
      replacement !== null &&
      typeof document !== "undefined" &&
      document.activeElement === document.body
    ) {
      setFocusNonce((nonce) => nonce + 1);
    }
  }, [focusedId, displayEntities]);

  // A grabbed (keyboard-reparent) entity that disappears must not
  // stay grabbed.
  useEffect(() => {
    if (
      grabbedId !== null &&
      !allEntities.some((entity) => entity.id === grabbedId)
    ) {
      setGrabbedId(null);
      setReparentRejection(null);
    }
  }, [grabbedId, allEntities]);

  // Scrolling the editing row out of the window unmounts its input
  // (blur never fires), so commit/cancel here with the same rules
  // as `commitRename`.
  useEffect(() => {
    if (!virtualized || editingId === null) return;
    const index = displayEntities.findIndex(
      (entity) => entity.id === editingId,
    );
    if (index < 0 || (index >= windowStart && index < windowEnd)) return;
    const entity = displayEntities[index];
    const trimmed = editValue.trim();
    // TASK-79: synthetic instance-child names come from the asset;
    // renaming them in the scene document is not possible.
    if (
      trimmed !== "" &&
      trimmed !== entity.name &&
      scene?.entities.some((sceneEntity) => sceneEntity.id === entity.id)
    ) {
      onRename(entity.id, trimmed);
    }
    setEditingId(null);
  }, [
    virtualized,
    editingId,
    editValue,
    displayEntities,
    windowStart,
    windowEnd,
    onRename,
    scene,
  ]);

  // After a programmatic focus request (keyboard move, rename
  // return, delete replacement), focus the row in the new render —
  // it may have just mounted (window boundary) or never unmounted.
  useEffect(() => {
    if (focusNonce === 0 || focusedId === null) return;
    const el = zoneRef.current?.querySelector(
      `[data-testid="hierarchy-entity-${focusedId}"]`,
    ) as HTMLElement | null;
    el?.focus({ preventScroll: true });
  }, [focusedId, windowStart, windowEnd, focusNonce]);

  const handleZoneScroll = () => {
    if (!virtualized || scrollRafRef.current !== null) return;
    scrollRafRef.current = requestAnimationFrame(() => {
      scrollRafRef.current = null;
      const zone = zoneRef.current;
      if (zone) {
        setZoneScrollTop(zone.scrollTop);
        setZoneViewportH(zone.clientHeight);
      }
    });
  };

  // TASK-30: scroll the window so display index `index` mounts.
  const scrollZoneToIndex = (index: number) => {
    if (!virtualized) return;
    const zone = zoneRef.current;
    if (!zone) return;
    const rowTop = index * rowHeight;
    let nextScroll = zone.scrollTop;
    if (rowTop < nextScroll) {
      nextScroll = rowTop;
    } else if (rowTop + rowHeight > nextScroll + zone.clientHeight) {
      nextScroll = rowTop + rowHeight - zone.clientHeight;
    }
    if (nextScroll !== zone.scrollTop) {
      zone.scrollTop = nextScroll;
      setZoneScrollTop(nextScroll);
    }
  };

  // TASK-30: move focus AND selection to display index `index`
  // (TASK-36 behavior), then focus the row once it is mounted.
  const focusDisplayIndex = (index: number) => {
    const entity = displayEntities[index];
    if (!entity) return;
    setFocusedId(entity.id);
    onSelect(entity.id);
    setFocusNonce((nonce) => nonce + 1);
    scrollZoneToIndex(index);
  };

  // TASK-465: the ONE destination validation shared by the three
  // reparent gestures — Space grab/drop (dropGrabbed below), whole-row
  // HTML5 drag, and the context-menu "Move to scene root". UI policy
  // only: origin and destination must be real scene-document rows;
  // synthetic projected rows (TASK-79 instance children, absent from
  // scene.entities) and self-drops are rejected here with ZERO sends.
  // Cycle safety stays Rust-owned (processor.rs would_create_cycle ->
  // WouldCreateCycle + downstream toast); that semantic is
  // intentionally NOT duplicated in the panel.
  const reparentDestValid = (
    entityId: string,
    newParent: string | null,
  ): boolean => {
    if (entityId === newParent) return false;
    const inScene = (id: string) =>
      scene?.entities.some((entity) => entity.id === id) ?? false;
    if (!inScene(entityId)) return false;
    if (newParent !== null && !inScene(newParent)) return false;
    return true;
  };

  // Returns true when the intent was sent downstream. On a local
  // rejection nothing is sent and the reason is shown inline.
  const requestReparent = (
    entityId: string,
    newParent: string | null,
  ): boolean => {
    if (!reparentDestValid(entityId, newParent)) {
      const nameOf = (id: string) =>
        labeledEntities.find((e) => e.id === id)?.name ?? id;
      setReparentRejection(
        entityId === newParent
          ? `Cannot move ${nameOf(entityId)} under itself.`
          : `Cannot move ${nameOf(entityId)}${newParent !== null ? ` under ${nameOf(newParent)}` : ""}: only real scene entities can be reparented (projected rows are read-only).`,
      );
      return false;
    }
    setReparentRejection(null);
    onReparent(entityId, newParent);
    return true;
  };

  // TASK-30 keyboard reparent drop: same onReparent intent as
  // mouse drag (TASK-16 SceneApi envelope + toast downstream).
  // Dropping on a collapsed target expands it so the moved row
  // stays visible.
  const dropGrabbed = (newParent: string | null) => {
    if (grabbedId === null) return;
    // TASK-465: route through the same shared gate as drag/menu
    // (previously this called onReparent directly, bypassing the
    // projected-row validation). A locally rejected drop keeps the
    // grab and DOM focus so another destination can be chosen.
    if (!requestReparent(grabbedId, newParent)) return;
    if (newParent !== null && collapsedIds.has(newParent)) {
      setCollapsedIds((prev) => {
        const next = new Set(prev);
        next.delete(newParent);
        return next;
      });
    }
    setGrabbedId(null);
  };

  const startRename = (entityId: string) => {
    // TASK-366: start from the displayed (readable) label.
    const entity = labeledEntities.find((e) => e.id === entityId);
    if (!entity) return;
    setFocusedId(entity.id);
    setEditingId(entity.id);
    setEditValue(entity.name);
  };

  // TASK-30 keyboard map (APG treeview + grab/drop reparent).
  // Inert while typing in an input (search/rename) so no key ever
  // hijacks text entry. Arrow/Home/End/Page move focus AND
  // selection together (TASK-36), ArrowRight expands or descends,
  // ArrowLeft collapses or ascends, F2 renames, Space grabs/drops,
  // Shift+Space drops at root, Escape cancels grab or clears
  // search. Handled keys stopPropagation so app-level shortcuts
  // (F2 rename trigger, etc.) never double-fire.
  const handleZoneKeyDown = (event: React.KeyboardEvent) => {
    const target = event.target as HTMLElement;
    if (target.tagName === "INPUT" || target.isContentEditable) return;
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const count = displayEntities.length;
    if (count === 0) return;
    const currentId = focusedId ?? selectedId ?? rovingId;
    let index = displayEntities.findIndex((entity) => entity.id === currentId);
    if (index < 0) index = 0;
    const current = displayEntities[index];

    if (event.key === " ") {
      event.preventDefault();
      event.stopPropagation();
      if (grabbedId === null) {
        if (!event.shiftKey) {
          setGrabbedId(current.id);
          setReparentRejection(null);
        }
      } else if (event.shiftKey) {
        dropGrabbed(null);
      } else if (grabbedId === current.id) {
        setGrabbedId(null);
      } else {
        dropGrabbed(current.id);
      }
      return;
    }
    if (event.key === "Escape") {
      if (grabbedId !== null) {
        event.preventDefault();
        event.stopPropagation();
        setGrabbedId(null);
        setReparentRejection(null);
      } else if (searchQuery !== "") {
        event.preventDefault();
        event.stopPropagation();
        setSearchQuery("");
      }
      return;
    }
    if (event.key === "F2") {
      event.preventDefault();
      event.stopPropagation();
      startRename(current.id);
      return;
    }
    if (event.shiftKey) return;

    const pageRows = Math.max(
      1,
      Math.floor((zoneViewportH || FALLBACK_ROW_HEIGHT * 10) / rowHeight),
    );
    switch (event.key) {
      case "ArrowDown":
        focusDisplayIndex(Math.min(count - 1, index + 1));
        break;
      case "ArrowUp":
        focusDisplayIndex(Math.max(0, index - 1));
        break;
      case "Home":
        focusDisplayIndex(0);
        break;
      case "End":
        focusDisplayIndex(count - 1);
        break;
      case "PageDown":
        focusDisplayIndex(Math.min(count - 1, index + pageRows));
        break;
      case "PageUp":
        focusDisplayIndex(Math.max(0, index - pageRows));
        break;
      case "ArrowRight": {
        event.preventDefault();
        const children = hierarchyIndex?.childrenByParent.get(current.id) ?? [];
        if (children.length === 0) return;
        if (collapsedIds.has(current.id)) {
          setCollapsedIds((prev) => {
            const next = new Set(prev);
            next.delete(current.id);
            return next;
          });
        } else {
          const firstChild = children.find((child) =>
            displayEntities.some((entity) => entity.id === child.id),
          );
          if (firstChild) {
            focusDisplayIndex(
              displayEntities.findIndex(
                (entity) => entity.id === firstChild.id,
              ),
            );
          }
        }
        return;
      }
      case "ArrowLeft": {
        event.preventDefault();
        const children = hierarchyIndex?.childrenByParent.get(current.id) ?? [];
        if (children.length > 0 && !collapsedIds.has(current.id)) {
          setCollapsedIds((prev) => new Set(prev).add(current.id));
        } else {
          const parentId = hierarchyIndex?.parentById.get(current.id) ?? null;
          if (parentId !== null) {
            const parentIndex = displayEntities.findIndex(
              (entity) => entity.id === parentId,
            );
            if (parentIndex >= 0) focusDisplayIndex(parentIndex);
          }
        }
        return;
      }
      case "Enter": {
        event.preventDefault();
        event.stopPropagation();
        if (grabbedId !== null && grabbedId !== current.id) {
          dropGrabbed(current.id);
        } else {
          focusDisplayIndex(index);
        }
        return;
      }
      default:
        return;
    }
    event.preventDefault();
  };

  // Clear stale editingId if the entity disappears mid-edit
  useEffect(() => {
    if (editingId !== null && !allEntities.some((e) => e.id === editingId)) {
      setEditingId(null);
    }
  }, [editingId, allEntities]);

  // Phase 3.4 — external rename trigger (F2 shortcut)
  useEffect(() => {
    if (renameRequest === 0) return;
    if (!selectedId) return;
    const entity = allEntities.find((e) => e.id === selectedId);
    if (!entity) return;
    setEditingId(entity.id);
    setEditValue(entity.name);
  }, [renameRequest, selectedId, allEntities]);

  // TASK-30: keyboard commits (Enter) return DOM focus to the row
  // once the input unmounts; blur commits leave focus alone.
  const commitRename = (
    entity: SceneDocument["entities"][number],
    returnFocus = false,
  ) => {
    if (editingId !== entity.id) return;
    const trimmed = editValue.trim();
    // TASK-79: synthetic instance-child names come from the asset and
    // cannot be renamed in the scene document.
    if (
      trimmed !== "" &&
      trimmed !== entity.name &&
      scene?.entities.some((sceneEntity) => sceneEntity.id === entity.id)
    ) {
      onRename(entity.id, trimmed);
    }
    setEditingId(null);
    if (returnFocus) {
      setFocusedId(entity.id);
      setFocusNonce((nonce) => nonce + 1);
    }
  };

  // TASK-465: the former drag/menu-only reparent() gate now lives
  // above dropGrabbed as reparentDestValid/requestReparent, shared by
  // all three gestures (keyboard, drag, menu).

  // TASK-457: one rendered form per header CTA, shared by the
  // empty and populated branches so the same action cannot drift
  // in text (or vanish) between states. Add Entity projects the
  // catalog descriptor when the parent supplies it; standalone
  // renders keep the identical fallback literal.
  const addEntityLabel = addEntityCommand?.label ?? "Add Entity";
  const addEntityShortcut = addEntityCommand?.shortcut ?? "N";
  const renderAddEntityButton = (testId: string, className: string) => (
    <button
      className={className}
      data-testid={testId}
      onClick={onCreateEntity}
      title={`${addEntityLabel} (${addEntityShortcut})`}
    >
      + {addEntityLabel} <span className="kbd-hint">({addEntityShortcut})</span>
    </button>
  );
  const renderResourceLibraryToggle = () =>
    onToggleResourceLibrary ? (
      <button
        type="button"
        className="hierarchy-resources-btn"
        data-testid="hierarchy-resources-toggle"
        aria-pressed={resourceLibraryOpen}
        onClick={onToggleResourceLibrary}
        title="Mostrar u ocultar la biblioteca de recursos de la escena"
      >
        {resourceLibraryOpen ? "Ocultar recursos" : "Recursos"}
      </button>
    ) : null;
  const renderLogicHeaderButtons = () => (
    <>
      {onCreateFromRecipe && (
        <button
          type="button"
          className="hierarchy-create-from-recipe-btn"
          onClick={onCreateFromRecipe}
          data-testid="hierarchy-create-from-recipe-btn"
          title="Create a new logic graph from a recipe"
        >
          + Logic from recipe
        </button>
      )}
      {onInspectRuntimeLogic && (
        <button
          type="button"
          className="hierarchy-inspect-runtime-btn"
          onClick={onInspectRuntimeLogic}
          data-testid="hierarchy-inspect-runtime-btn"
          title="Inspect runtime logic state"
        >
          Logic State
        </button>
      )}
    </>
  );

  // TASK-545: clear the filter and return focus to the search box
  // (the clear button unmounts with the no-results message).
  const clearSearch = () => {
    setSearchQuery("");
    searchInputRef.current?.focus();
  };

  const renderSearch = () => (
    <input
      ref={searchInputRef}
      type="search"
      className="panel-search"
      data-testid="hierarchy-search"
      placeholder="Search entities…"
      aria-label="Search entities"
      value={searchQuery}
      onChange={(event) => setSearchQuery(event.target.value)}
      onKeyDown={(event) => {
        // TASK-30: Escape in the search box clears the query.
        if (event.key === "Escape") {
          event.stopPropagation();
          setSearchQuery("");
        }
      }}
    />
  );

  if (!scene) {
    return (
      <div className="panel" data-testid="hierarchy-panel">
        <div className="panel-header">
          <h2>Hierarchy</h2>
          {renderResourceLibraryToggle()}
        </div>
        {renderSearch()}
        <div className="panel-empty">No scene loaded</div>
      </div>
    );
  }
  if (allEntities.length === 0) {
    return (
      <div className="panel" data-testid="hierarchy-panel">
        <div className="panel-header">
          <h2>Hierarchy</h2>
          {renderResourceLibraryToggle()}
          {onCreateEntity &&
            renderAddEntityButton("add-entity-btn", "add-entity-btn")}
          {renderLogicHeaderButtons()}
        </div>
        {renderSearch()}
        <div
          className="panel-empty panel-empty-cta"
          data-testid="hierarchy-empty-cta"
        >
          <div className="panel-empty-title">No entities yet</div>
          <div className="panel-empty-subtitle">
            Press N or click below to start
          </div>
          {onCreateEntity &&
            renderAddEntityButton(
              "add-entity-btn-empty",
              "add-entity-btn add-entity-btn-cta",
            )}
          {onOpenSample && (
            <>
              <div className="panel-empty-subtitle">
                or explore a complete scene first
              </div>
              <button
                type="button"
                className="add-entity-btn"
                data-testid="hierarchy-empty-open-example-btn"
                onClick={() => onOpenSample(FEATURED_SAMPLE_ID)}
              >
                Open {SAMPLES[FEATURED_SAMPLE_ID].label} example
              </button>
            </>
          )}
        </div>
      </div>
    );
  }
  const treeWarnings = hierarchyIndex?.warnings ?? [];
  const cycleCount = treeWarnings.filter((w) => w.kind === "cycle").length;
  const missingCount = treeWarnings.filter(
    (w) => w.kind === "missing-parent",
  ).length;
  const treeWarningText =
    treeWarnings.length === 0
      ? null
      : [
          cycleCount > 0
            ? `${cycleCount} parent cycle${cycleCount === 1 ? "" : "s"}`
            : null,
          missingCount > 0
            ? `${missingCount} entit${missingCount === 1 ? "y" : "ies"} with a missing parent`
            : null,
        ]
          .filter((part): part is string => part !== null)
          .join("; ");

  return (
    <div
      ref={panelRef}
      className="panel"
      data-testid="hierarchy-panel"
      style={
        virtualized
          ? {
              display: "flex",
              flexDirection: "column",
              overflow: "hidden",
              ...(panelCapPx !== null ? { height: panelCapPx } : {}),
            }
          : undefined
      }
    >
      <div className="panel-header">
        <h2>Hierarchy</h2>
        {renderResourceLibraryToggle()}
        {onCreateEntity &&
          renderAddEntityButton("add-entity-btn", "add-entity-btn")}
        {renderLogicHeaderButtons()}
      </div>
      {renderSearch()}
      {treeWarningText !== null && (
        <div
          className="panel-empty hierarchy-tree-warning"
          data-testid="hierarchy-tree-warning"
          role="alert"
          style={{ color: "var(--color-warning-text)", padding: "8px 16px" }}
        >
          {"⚠ Hierarchy problem: "}
          {treeWarningText}
          {". Affected entities are shown at the root level."}
        </div>
      )}
      {grabbedId !== null && (
        <div
          className="hierarchy-grab-status"
          data-testid="hierarchy-grab-status"
          aria-live="polite"
        >
          {`Grabbed ${allEntities.find((e) => e.id === grabbedId)?.name ?? grabbedId}. `}
          Arrow keys choose the new parent. Space drops, Shift+Space drops at
          the scene root, Escape cancels.
        </div>
      )}
      {reparentRejection !== null && (
        <div
          className="hierarchy-reparent-rejected"
          data-testid="hierarchy-reparent-rejected"
          role="alert"
          style={{ color: "var(--color-error)", padding: "8px 16px" }}
        >
          {reparentRejection}
        </div>
      )}
      {/* TASK-445: permanent discoverability hint for the two real
          reparent gestures — whole-row HTML5 drag (the row itself is
          the drag source; there is no dedicated grab handle element
          in this panel) and the Space grab/drop keyboard flow. */}
      <div
        className="hierarchy-reparent-hint"
        data-testid="hierarchy-reparent-hint"
        style={{ padding: "4px 16px", fontSize: "12px" }}
      >
        Drag a row onto another to reparent · Space grabs, arrows choose, Space
        drops (Shift+Space drops at the root)
      </div>
      <div
        ref={zoneRef}
        role="tree"
        aria-label="Hierarchy"
        className="hierarchy-root-zone"
        style={
          virtualized
            ? { overflowY: "auto", flex: "1 1 auto", minHeight: 0 }
            : undefined
        }
        onScroll={handleZoneScroll}
        onKeyDown={handleZoneKeyDown}
        onClick={() => onSelect(null)}
        onDragOver={(e) => {
          e.preventDefault();
          e.dataTransfer.dropEffect = "move";
        }}
        onDrop={(e) => {
          e.preventDefault();
          if (draggedId) {
            requestReparent(draggedId, null);
          }
          setDraggedId(null);
          setDragOverId(null);
        }}
      >
        {noSearchResults && (
          <div
            className="panel-empty panel-empty-cta"
            data-testid="hierarchy-search-empty"
            aria-live="polite"
          >
            <div className="panel-empty-title">
              Ninguna entidad coincide con {trimmedSearchQuery}
            </div>
            <button
              type="button"
              className="add-entity-btn"
              data-testid="hierarchy-search-clear-btn"
              onClick={(event) => {
                event.stopPropagation();
                clearSearch();
              }}
            >
              Limpiar búsqueda
            </button>
          </div>
        )}
        {virtualized && (
          <div aria-hidden="true" style={{ height: windowStart * rowHeight }} />
        )}
        {windowRows.map((entity) => {
          const depth = hierarchyIndex?.depthById.get(entity.id) ?? 0;
          // v0.82 P2 (ADR-0025): row is "selected" if it's the
          // current selection's anchor (single-id primary) OR a
          // member of the multi-select set. The Set is preferred so
          // Shift/Ctrl selections immediately show their highlight.
          const isSelected =
            (selectedIds?.has(entity.id) ?? false) || selectedId === entity.id;
          // TASK-30: APG flat-treeview aria. aria-expanded only on
          // parents; setsize/posinset from the visible sibling set.
          const hasChildren =
            (hierarchyIndex?.childrenByParent.get(entity.id)?.length ?? 0) > 0;
          const siblings = siblingInfo.get(entity.id);
          return (
            <div
              key={entity.id}
              role="treeitem"
              aria-level={depth + 1}
              aria-selected={isSelected}
              aria-expanded={
                hasChildren ? !collapsedIds.has(entity.id) : undefined
              }
              aria-setsize={siblings?.setsize}
              aria-posinset={siblings?.posinset}
              className={[
                "entity",
                isSelected ? "selected" : "",
                draggedId === entity.id ? "dragging" : "",
                dragOverId === entity.id ? "drag-over" : "",
                grabbedId === entity.id ? "keyboard-grabbed" : "",
              ]
                .join(" ")
                .trim()}
              style={{
                paddingLeft: `${depth * 16 + 8}px`,
                cursor: "pointer",
                opacity: draggedId === entity.id ? 0.5 : 1,
              }}
              draggable
              tabIndex={entity.id === rovingId ? 0 : -1}
              onFocus={() => {
                if (focusedId !== entity.id) setFocusedId(entity.id);
              }}
              onClick={(e) => {
                e.stopPropagation();
                // v0.82 P2 (ADR-0025 §F7): Shift+Click extends the
                // range; Ctrl/Cmd+Click toggles membership. Plain
                // clicks fall through to the legacy single-id
                // selector for back-compat. We only dispatch the
                // modifier variant when the parent wired a handler
                // so non-upgraded callers still get single-select.
                if (e.shiftKey && onSelectModifier) {
                  onSelectModifier(entity.id, "range");
                } else if ((e.ctrlKey || e.metaKey) && onSelectModifier) {
                  onSelectModifier(entity.id, "toggle");
                } else {
                  onSelect(entity.id);
                }
              }}
              onContextMenu={(e) => {
                if (!deleteEntityCommand) return;
                e.preventDefault();
                setContextMenu({ id: entity.id, x: e.clientX, y: e.clientY });
              }}
              onDragStart={(e) => {
                setDraggedId(entity.id);
                e.dataTransfer.effectAllowed = "move";
              }}
              onDragEnd={() => {
                setDraggedId(null);
                setDragOverId(null);
              }}
              onDragOver={(e) => {
                e.preventDefault();
                e.stopPropagation();
                // TASK-465: highlight only destinations the shared
                // gate would send (external drags keep the old cue).
                if (
                  draggedId !== entity.id &&
                  (draggedId === null ||
                    reparentDestValid(draggedId, entity.id))
                ) {
                  setDragOverId(entity.id);
                } else if (dragOverId === entity.id) {
                  setDragOverId(null);
                }
              }}
              onDragLeave={(e) => {
                if (!e.currentTarget.contains(e.relatedTarget as Node)) {
                  if (dragOverId === entity.id) setDragOverId(null);
                }
              }}
              onDrop={(e) => {
                e.preventDefault();
                e.stopPropagation();
                if (draggedId) {
                  requestReparent(draggedId, entity.id);
                }
                setDraggedId(null);
                setDragOverId(null);
              }}
              data-testid={`hierarchy-entity-${entity.id}`}
            >
              <span className="entity-type-icon" aria-hidden="true">
                {entityIcon(entity)}
              </span>
              {editingId === entity.id ? (
                <input
                  data-testid="hierarchy-rename-input"
                  className="name-input"
                  autoFocus
                  value={editValue}
                  onChange={(e) => setEditValue(e.target.value)}
                  aria-label="Rename entity"
                  onBlur={() => commitRename(entity)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      commitRename(entity, true);
                    } else if (e.key === "Escape") {
                      // TASK-30: cancel and return focus to the row.
                      setEditingId(null);
                      setFocusedId(entity.id);
                      setFocusNonce((nonce) => nonce + 1);
                    }
                  }}
                  onClick={(e) => e.stopPropagation()}
                />
              ) : (
                <span
                  className="name"
                  // TASK-366: the raw id lives in the tooltip only
                  // (plus the attenuated duplicate disambiguator
                  // below) — never as the row's headline text.
                  title={`${entity.name} (${entity.id})`}
                  onDoubleClick={(e) => {
                    e.stopPropagation();
                    setEditingId(entity.id);
                    setEditValue(entity.name);
                  }}
                >
                  {entity.name}
                </span>
              )}
              {entity.id.startsWith("inst_") && (
                <InstanceBadge testId={`instance-badge-${entity.id}`}>
                  I
                </InstanceBadge>
              )}
              {/* TASK-782: open the instance's resource definition in its own
                  window (scene preserved, asset slot untouched). */}
              {onOpenDefinition &&
                instanceRootEntityIds.has(entity.id) &&
                (() => {
                  const parsed = parseInstanceChild(entity.id);
                  const inst = parsed
                    ? instances[parsed.instance_id]
                    : undefined;
                  if (!inst) return null;
                  return (
                    <button
                      type="button"
                      className="hierarchy-open-definition-btn"
                      onClick={(e) => {
                        e.stopPropagation();
                        onOpenDefinition(inst.asset_ref, inst.instance_id);
                      }}
                      data-testid={`hierarchy-open-definition-btn-${entity.id}`}
                      title="Abrir la definición del recurso"
                    >
                      Definición
                    </button>
                  );
                })()}
              {/* LogicBadge: entity is logic-bound via editor.LogicBinding.
                    Detection: entity carries the editor.LogicBinding component
                    (per ADR-0011 D5 / schema.rs:365). The badge marks the
                    entity in the hierarchy so the user can spot bound actors
                    at a glance. */}
              {entity.components.some(
                (c) =>
                  c.type_id === "editor.LogicBinding" ||
                  c.type_id.startsWith("LogicBinding") ||
                  c.type_id.startsWith("editor.LogicBinding"),
              ) && (
                <>
                  <LogicBadge testId={`logic-badge-${entity.id}`}>L</LogicBadge>
                  {onOpenBoundLogic && (
                    <button
                      type="button"
                      className="hierarchy-open-logic-btn"
                      onClick={(e) => {
                        e.stopPropagation();
                        onOpenBoundLogic(entity.id);
                      }}
                      data-testid={`hierarchy-open-logic-btn-${entity.id}`}
                      title="Open bound logic graph"
                    >
                      Open Logic
                    </button>
                  )}
                </>
              )}
              {/* OverrideBadge: show dominant override status as a coloured badge. */}
              {(() => {
                const instId =
                  parseInstanceChild(entity.id)?.instance_id ?? null;
                if (!instId) return null;
                const inst = instances[instId];
                if (!inst) return null;
                const allPatches = [
                  ...(inst.component_overrides ?? []),
                  ...(inst.orphaned_component_overrides ?? []),
                ];
                if (allPatches.length === 0) return null;
                // Dominant status for badge: conflict > orphaned > stale > active.
                const status: "active" | "stale" | "conflict" | "orphaned" =
                  allPatches.some((p) => p.status === "conflict")
                    ? "conflict"
                    : allPatches.some((p) => p.status === "orphaned")
                      ? "orphaned"
                      : allPatches.some((p) => p.status === "stale")
                        ? "stale"
                        : "active";
                return (
                  <OverrideBadge
                    status={status}
                    testId={`override-badge-${entity.id}`}
                  />
                );
              })()}
              {/* WarningBadge: future warning conditions (asset version mismatch,
                    missing required component, etc.) can be surfaced here. */}
              {entity.components.some((c) => c.type_id.endsWith("Broken")) && (
                <WarningBadge testId={`warning-badge-${entity.id}`} />
              )}
              {/* TASK-366: raw id as visible text only to disambiguate
                  a duplicated label — attenuated, behind the name.
                  Unique rows show no id text (tooltip above instead). */}
              {duplicateLabels.has(entity.name) && (
                <span className="id" title={entity.id}>
                  {entity.id}
                </span>
              )}
            </div>
          );
        })}
        {virtualized && (
          <div
            aria-hidden="true"
            style={{
              height: (displayEntities.length - windowEnd) * rowHeight,
            }}
          />
        )}
      </div>
      {/* TASK-45: context-menu projection of the shared delete
          descriptor. Reuses the scene-tab context-menu styling
          (fixed positioning at the cursor). */}
      {contextMenu !== null && deleteEntityCommand && (
        <div
          ref={contextMenuRef}
          className="scene-tab-context-menu hierarchy-context-menu"
          data-testid="hierarchy-context-menu"
          role="menu"
          style={{
            top: contextMenuPos?.y ?? contextMenu.y,
            left: contextMenuPos?.x ?? contextMenu.x,
          }}
          onClick={(e) => e.stopPropagation()}
        >
          {/* TASK-445: menu route to reparent without dragging — sends
              the target to the scene root through the same
              requestReparent() → onReparent → SceneApi path as drag
              and keyboard drop (TASK-465 shared gate)
              (errors surface via the downstream toast; a root move
              cannot create a cycle). Shown only for parented doc
              entities; root rows have nothing to move. */}
          {(() => {
            const target = scene.entities.find((e) => e.id === contextMenu.id);
            if (!target?.parent) return null;
            return (
              <button
                type="button"
                data-testid="hierarchy-context-move-root-btn"
                onClick={() => {
                  const targetId = contextMenu.id;
                  setContextMenu(null);
                  setContextMenuPos(null);
                  requestReparent(targetId, null);
                }}
              >
                Move to scene root
              </button>
            );
          })()}
          <button
            type="button"
            className="danger"
            data-testid="hierarchy-context-delete-btn"
            onClick={() => {
              const targetId = contextMenu.id;
              setContextMenu(null);
              setContextMenuPos(null);
              deleteEntityCommand.run(targetId);
            }}
          >
            {deleteEntityCommand.label}
            {deleteEntityCommand.shortcut
              ? ` (${deleteEntityCommand.shortcut})`
              : ""}
          </button>
        </div>
      )}
    </div>
  );
}
