import { useState, useCallback, useEffect, type ReactNode } from "react";
import { createPortal } from "react-dom";
import ComponentCard from "./ComponentCard";
import AddComponentButton from "./AddComponentButton";
import { MapStudioPanel } from "./MapStudioPanel";
import {
  SceneAssetDocument,
  SceneAssetEntity,
  SceneInstanceLayerKind,
  listSceneInstanceLayers,
  createSceneInstanceLayer,
  deleteSceneInstanceLayer,
  setAssetDocumentJson,
} from "../services/scene-assets";

interface Props {
  document: SceneAssetDocument;
  activeEntityId: string | null;
  onSelectEntity: (localId: string | null) => void;
  // TASK-456: entity authoring parity with the scene hierarchy.
  // The caller dispatches AssetCommand.AddEntity (which materializes
  // schema defaults for the starter template) and selects the new
  // entity. Absent handlers hide the controls instead of leaving
  // inert buttons.
  onAddEntity?: () => Promise<void>;
  onRemoveEntity?: (localId: string) => Promise<void>;
  onCommit: (
    localId: string,
    typeId: string,
    fieldPath: string,
    value: any,
  ) => Promise<void>;
  onAddComponent: (localId: string, typeId: string) => Promise<void>;
  onRemoveComponent: (localId: string, typeId: string) => Promise<void>;
  onUndo: () => Promise<void>;
  onRedo: () => Promise<void>;
  onSave: () => Promise<void>;
  onBackToScene: () => void;
  /**
   * TASK-757: label of the leave-asset control. Defaults to the
   * historical "Back to Scene"; a level opened from the World
   * workspace shows "Back to World" because Volver returns to the
   * same World node.
   */
  backLabel?: string;
  canUndo: boolean;
  canRedo: boolean;
  dirty: boolean;
}

/**
 * AssetAuthoringView: purpose-built entity/component editor for Scene Assets.
 *
 * Constraint C-2: onCommit adapter wraps fieldPath string as [fieldPath] array
 * for AssetCommand.SetComponentValue.field_path: Vec<String>.
 *
 * TASK-143 (D137-K): this component mounts from the right properties
 * dock, whose ~320px strip cramped the header/tabs into one
 * concatenated line (the .authoring-* classes had no CSS) with the
 * center canvas empty behind it. Following the TASK-131/134 pattern,
 * when the center dock canvas (`.dock-center-canvas`) exists the
 * whole surface portals into it; in compact layout without a mounted
 * center it renders in place at dock width (the header/tabs wrap via
 * the .authoring-* rules in styles.css, so no internal overflow).
 */
export default function AssetAuthoringView({
  document,
  activeEntityId,
  onSelectEntity,
  onAddEntity,
  onRemoveEntity,
  onCommit,
  onAddComponent,
  onRemoveComponent,
  onUndo,
  onRedo,
  onSave,
  onBackToScene,
  backLabel = "Back to Scene",
  canUndo,
  canRedo,
  dirty,
}: Props) {
  const [selectedTab, setSelectedTab] = useState<
    "entities" | "relationships" | "layers"
  >("entities");
  // TASK-768: full-window Map studio overlay (levels only).
  const [mapStudioOpen, setMapStudioOpen] = useState(false);
  // Leaving the asset closes the overlay so it never lingers mounted
  // over an unrelated document.
  useEffect(() => {
    setMapStudioOpen(false);
  }, [document.logical_path]);

  // TASK-143 (D137-K): portal target — the center dock canvas.
  // Re-sync on resize and on DOM mutations (compact ↔ desktop
  // remounts the center) so a stale detached host never strands
  // the surface; absent host keeps the in-place dock render.
  const [centerHost, setCenterHost] = useState<HTMLElement | null>(null);
  useEffect(() => {
    const sync = () => {
      // `document` is this component's prop; reach the DOM explicitly.
      const host = globalThis.document.querySelector<HTMLElement>(
        ".dock-center-canvas",
      );
      setCenterHost((prev) => (prev === host ? prev : host));
    };
    sync();
    window.addEventListener("resize", sync);
    const observer = new MutationObserver(sync);
    observer.observe(globalThis.document.body, {
      childList: true,
      subtree: true,
    });
    return () => {
      window.removeEventListener("resize", sync);
      observer.disconnect();
    };
  }, []);

  // Layers tab is only available for Level Scene Assets.
  const isLevel = document.role === "level";

  const activeEntity = document.entities.find(
    (e) => e.local_id === activeEntityId,
  );

  // Rust serializes empty `relationships` by omitting the field
  // (skip_serializing_if), so a freshly created asset arrives without
  // it. Guard every read instead of trusting the TS-required shape.
  const relationships = document.relationships ?? [];

  /**
   * Adapter for ComponentCard.onCommit.
   * Converts fieldPath string to [fieldPath] array per constraint C-2.
   */
  const handleComponentCommit = useCallback(
    async (localId: string, typeId: string, fieldPath: string, value: any) => {
      // fieldPath is already a string like "translation" or "translation.x"
      // Wrap as [fieldPath] for SetComponentValue.field_path: Vec<String>
      await onCommit(localId, typeId, fieldPath, value);
    },
    [onCommit],
  );

  /**
   * Adapter for AddComponentButton.onAdd.
   * Dispatches AddComponent AssetCommand.
   */
  const handleAddComponent = useCallback(
    async (localId: string, typeId: string) => {
      await onAddComponent(localId, typeId);
    },
    [onAddComponent],
  );

  // TASK-456 (TASK-457 pattern): one rendered form per Add Entity
  // CTA, shared by the entities-tab toolbar and the empty state so
  // the same action cannot drift between states.
  const renderAddEntityButton = (testId: string, className: string) =>
    onAddEntity ? (
      <button
        className={className}
        data-testid={testId}
        onClick={() => void onAddEntity()}
        title="Add Entity"
      >
        + Add Entity
      </button>
    ) : null;

  const surface: ReactNode = (
    <div
      className="asset-authoring-view"
      data-testid="asset-authoring-view"
      data-asset-id={document.asset_id}
      data-asset-role={document.role}
    >
      {/* Header with asset info and actions */}
      <div className="authoring-header" data-testid="authoring-header">
        <div className="asset-info">
          <h2 data-testid="authoring-asset-name">{document.logical_path}</h2>
          <span className="asset-role-badge" data-testid="authoring-asset-role">
            {document.role}
          </span>
          <span className="asset-version" data-testid="authoring-asset-version">
            v{document.version}
          </span>
        </div>
        <div className="authoring-actions">
          {isLevel && (
            <button
              type="button"
              onClick={() => setMapStudioOpen(true)}
              data-testid="open-map-studio-btn"
              title="Open the full-window Map studio to paint this level"
            >
              Map
            </button>
          )}
          <button
            onClick={onUndo}
            disabled={!canUndo}
            data-testid="asset-undo-btn"
            title="Undo (Ctrl+Shift+Z)"
          >
            ↶ Undo
          </button>
          <button
            onClick={onRedo}
            disabled={!canRedo}
            data-testid="asset-redo-btn"
            title="Redo (Ctrl+Shift+U)"
          >
            ↷ Redo
          </button>
          <button
            onClick={onSave}
            disabled={!dirty}
            title={
              dirty
                ? "Save asset changes"
                : "No changes to save — the asset is unmodified"
            }
            data-testid="asset-save-btn"
            className="primary"
          >
            Save
          </button>
          <button
            onClick={onBackToScene}
            data-testid="back-to-scene-btn"
            title={backLabel}
          >
            {backLabel}
          </button>
        </div>
      </div>

      {/* Entity list + relationships tabs */}
      <div className="authoring-tabs">
        <button
          className={selectedTab === "entities" ? "active" : ""}
          onClick={() => setSelectedTab("entities")}
          data-testid="tab-entities"
        >
          Entities ({document.entities.length})
        </button>
        <button
          className={selectedTab === "relationships" ? "active" : ""}
          onClick={() => setSelectedTab("relationships")}
          data-testid="tab-relationships"
        >
          Relationships ({relationships.length})
        </button>
        {isLevel && (
          <button
            className={selectedTab === "layers" ? "active" : ""}
            onClick={() => setSelectedTab("layers")}
            data-testid="tab-layers"
          >
            Layers ({(document.layers ?? []).length})
          </button>
        )}
      </div>

      <div className="authoring-body">
        <div className="authoring-content">
          {selectedTab === "entities" ? (
            <>
              {renderAddEntityButton("asset-add-entity-btn", "add-entity-btn")}
              <EntityList
                entities={document.entities}
                activeEntityId={activeEntityId}
                onSelectEntity={onSelectEntity}
                onAddEntity={onAddEntity}
              />
            </>
          ) : selectedTab === "relationships" ? (
            <RelationshipsPanel
              relationships={relationships}
              entities={document.entities}
            />
          ) : (
            isLevel && (
              <LayersPanel
                document={document}
                onAssetJsonChanged={(json) => setAssetDocumentJson(json)}
              />
            )
          )}
        </div>

        {/* Component editor for selected entity */}
        {activeEntity && (
          <div className="entity-editor" data-testid="entity-editor">
            <h3 data-testid="entity-editor-title">
              Entity: {activeEntity.name}
            </h3>
            {onRemoveEntity && (
              <button
                className="entity-delete-btn"
                data-testid="asset-delete-entity-btn"
                onClick={() => void onRemoveEntity(activeEntity.local_id)}
                title="Delete this entity from the asset"
              >
                Delete Entity
              </button>
            )}
            <div className="components-list">
              {activeEntity.components.map((comp) => (
                <ComponentCard
                  key={comp.type_id}
                  component={comp}
                  entityId={activeEntity.local_id}
                  onCommit={(fieldPath, value) =>
                    handleComponentCommit(
                      activeEntity.local_id,
                      comp.type_id,
                      fieldPath,
                      value,
                    )
                  }
                  onRemove={() =>
                    onRemoveComponent(activeEntity.local_id, comp.type_id)
                  }
                />
              ))}
              <AddComponentButton
                entityId={activeEntity.local_id}
                onAdd={(typeId) =>
                  handleAddComponent(activeEntity.local_id, typeId)
                }
              />
            </div>
          </div>
        )}
      </div>
    </div>
  );

  // TASK-768: full-window Map studio portal on document.body so the
  // overlay is never clipped by the dock/center host. Only levels get
  // the entry point; the studio wraps the same TilesetPanel surface.
  const mapStudio =
    isLevel && mapStudioOpen
      ? createPortal(
          <MapStudioPanel
            document={document}
            activeAssetLogicalPath={document.logical_path}
            onClose={() => setMapStudioOpen(false)}
            onUndo={onUndo}
            onRedo={onRedo}
            onSave={onSave}
          />,
          globalThis.document.body,
        )
      : null;

  // TASK-143 (D137-K): center-canvas portal when the host exists
  // (desktop); in-place dock render otherwise (compact fallback).
  if (!centerHost) {
    return (
      <>
        {surface}
        {mapStudio}
      </>
    );
  }
  return createPortal(
    <div className="asset-authoring-host" data-testid="asset-authoring-host">
      {surface}
      {mapStudio}
    </div>,
    centerHost,
  );
}

/**
 * Entity list panel.
 */
interface EntityListProps {
  entities: SceneAssetEntity[];
  activeEntityId: string | null;
  onSelectEntity: (localId: string | null) => void;
  onAddEntity?: () => Promise<void>;
}

function EntityList({
  entities,
  activeEntityId,
  onSelectEntity,
  onAddEntity,
}: EntityListProps) {
  if (entities.length === 0) {
    return (
      <div className="empty-entities" data-testid="entities-empty">
        <p>No entities in this Scene Asset.</p>
        {onAddEntity ? (
          <button
            className="add-entity-btn add-entity-btn-cta"
            data-testid="asset-add-entity-btn-empty"
            onClick={() => void onAddEntity()}
            title="Add Entity"
          >
            + Add Entity
          </button>
        ) : (
          <p>Add an entity to get started.</p>
        )}
      </div>
    );
  }

  return (
    <div className="entity-list" data-testid="entity-list">
      {entities.map((entity) => (
        <div
          key={entity.local_id}
          className={`entity-item ${
            entity.local_id === activeEntityId ? "selected" : ""
          }`}
          onClick={() => onSelectEntity(entity.local_id)}
          data-testid={`entity-item-${entity.local_id}`}
        >
          <span
            className="entity-name"
            data-testid={`entity-name-${entity.local_id}`}
          >
            {entity.name}
          </span>
          <span className="entity-components-count">
            {entity.components.length} components
          </span>
        </div>
      ))}
    </div>
  );
}

/**
 * Read-only relationships panel.
 */
interface RelationshipsPanelProps {
  relationships: SceneAssetDocument["relationships"];
  entities: SceneAssetEntity[];
}

function RelationshipsPanel({
  relationships,
  entities,
}: RelationshipsPanelProps) {
  const getEntityName = (localId: string) => {
    const entity = entities.find((e) => e.local_id === localId);
    return entity ? entity.name : localId;
  };

  const formatKind = (kind: any): string => {
    if (kind === "Child") return "Child";
    if (typeof kind === "object" && kind.custom)
      return `Custom: ${kind.custom}`;
    return String(kind);
  };

  if (relationships.length === 0) {
    return (
      <div className="empty-relationships" data-testid="relationships-empty">
        <p>No relationships defined.</p>
        <p className="hint">Relationships are read-only in this view.</p>
      </div>
    );
  }

  return (
    <div className="relationships-list" data-testid="relationships-list">
      {relationships.map((rel, idx) => (
        <div
          key={idx}
          className="relationship-item"
          data-testid={`relationship-${idx}`}
        >
          <span className="rel-from" data-testid="rel-from">
            {getEntityName(rel.from_local_id)}
          </span>
          <span className="rel-arrow">→</span>
          <span className="rel-kind" data-testid="rel-kind">
            {formatKind(rel.kind)}
          </span>
          <span className="rel-arrow">→</span>
          <span className="rel-to" data-testid="rel-to">
            {getEntityName(rel.to_local_id)}
          </span>
          {rel.field_path && (
            <span className="rel-field" data-testid="rel-field">
              [{rel.field_path.join(".")}]
            </span>
          )}
        </div>
      ))}
    </div>
  );
}

/**
 * List summary for any level layer kind (TASK-98). The WASM list API
 * returns Scene Instance rows with the historical `kind` values
 * (actors/props/...) plus Tile/Auto/IntGrid rows (`kind: "tile"` /
 * `"auto"` / `"int_grid"`, `tile_count`, and backend detail such as
 * `tileset_id`). This local widening keeps scene-assets.ts untouched:
 * `listSceneInstanceLayers` results are structurally assignable here.
 */
interface LevelLayerSummary {
  id: string;
  name: string;
  kind: string;
  order: number;
  instances_count: number;
  tile_count?: number;
  tileset_id?: string;
  source_layer_id?: string;
  grid_width?: number;
  grid_height?: number;
}

const TILE_FAMILY_KINDS = new Set(["tile", "auto", "int_grid"]);

function isSceneLayerKind(kind: string): boolean {
  return !TILE_FAMILY_KINDS.has(kind);
}

function layerCountLabel(layer: LevelLayerSummary): string {
  if (layer.kind === "tile" || layer.kind === "auto") {
    const n = layer.tile_count ?? layer.instances_count;
    return `${n} tile${n === 1 ? "" : "s"}`;
  }
  if (layer.kind === "int_grid") {
    const n = layer.tile_count ?? layer.instances_count;
    return `${n} cell${n === 1 ? "" : "s"}`;
  }
  return `${layer.instances_count} instance${layer.instances_count === 1 ? "" : "s"}`;
}

/**
 * Read-first Scene Instance Layers panel.
 * Calls into WASM bridges for list/create/delete; the resulting
 * updated asset JSON is sent back to the backend via `set_asset_document_wasm`
 * so a subsequent save persists the layers. Tile/Auto/IntGrid rows are
 * honestly read-only here (no inert controls): editing lives in the
 * Tileset panel.
 */
interface LayersPanelProps {
  document: SceneAssetDocument;
  onAssetJsonChanged: (json: string) => Promise<void> | void;
}

function LayersPanel({ document, onAssetJsonChanged }: LayersPanelProps) {
  // MED-7 fix: derive `layers` directly from `document` instead of
  // maintaining a separate copy via refresh(). This removes the
  // dual-source-of-truth and the eventual-consistency window.
  const [layers, setLayers] = useState<LevelLayerSummary[]>([]);
  const [selectedLayerId, setSelectedLayerId] = useState<string | null>(null);
  const [creatingName, setCreatingName] = useState("");
  const [creatingKind, setCreatingKind] =
    useState<SceneInstanceLayerKind>("actors");
  const [error, setError] = useState<string | null>(null);

  // Recompute layers whenever the document changes (parent owns truth).
  // The WASM call is read-only so this is cheap for small assets.
  useEffect(() => {
    let cancelled = false;
    setError(null);
    listSceneInstanceLayers(JSON.stringify(document))
      .then((list) => {
        if (!cancelled) setLayers(list);
      })
      .catch((e) => {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      });
    return () => {
      cancelled = true;
    };
  }, [document]);

  const handleCreate = useCallback(async () => {
    const name = creatingName.trim();
    if (!name) return;
    setError(null);
    try {
      const updated = await createSceneInstanceLayer(
        JSON.stringify(document),
        name,
        creatingKind,
      );
      await onAssetJsonChanged(updated);
      setCreatingName("");
      // The parent document prop does not change on this path (the
      // mutation only replaces the backend doc), so refresh the list
      // from the updated JSON instead of waiting for an effect re-run
      // that never comes.
      setLayers(await listSceneInstanceLayers(updated));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, [creatingName, creatingKind, document, onAssetJsonChanged]);

  const handleDelete = useCallback(
    async (layerId: string) => {
      setError(null);
      try {
        const updated = await deleteSceneInstanceLayer(
          JSON.stringify(document),
          layerId,
        );
        await onAssetJsonChanged(updated);
        // Same stale-prop issue as handleCreate: refresh locally.
        setLayers(await listSceneInstanceLayers(updated));
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      }
    },
    [document, onAssetJsonChanged],
  );

  const selectedLayer = layers.find((l) => l.id === selectedLayerId) ?? null;

  if (layers.length === 0) {
    return (
      <div className="layers-panel" data-testid="layers-panel">
        <div className="layers-create">
          <input
            type="text"
            placeholder="New layer name"
            value={creatingName}
            onChange={(e) => setCreatingName(e.target.value)}
            data-testid="layers-new-name"
          />
          <select
            value={creatingKind}
            onChange={(e) =>
              setCreatingKind(e.target.value as SceneInstanceLayerKind)
            }
            data-testid="layers-new-kind"
          >
            <option value="actors">actors</option>
            <option value="props">props</option>
            <option value="spawns">spawns</option>
            <option value="triggers">triggers</option>
            <option value="collision">collision</option>
            <option value="custom">custom</option>
          </select>
          <button
            onClick={handleCreate}
            disabled={!creatingName.trim()}
            title={creatingName.trim() ? undefined : "Name the layer first"}
            data-testid="layers-create-btn"
          >
            Create Layer
          </button>
        </div>
        {error && (
          <div className="layers-error" data-testid="layers-error">
            {error}
          </div>
        )}
        <div className="layers-empty" data-testid="layers-empty">
          No Scene Instance Layers yet. Create one above.
        </div>
      </div>
    );
  }

  return (
    <div className="layers-panel" data-testid="layers-panel">
      <div className="layers-create">
        <input
          type="text"
          placeholder="New layer name"
          value={creatingName}
          onChange={(e) => setCreatingName(e.target.value)}
          data-testid="layers-new-name"
        />
        <select
          value={creatingKind}
          onChange={(e) =>
            setCreatingKind(e.target.value as SceneInstanceLayerKind)
          }
          data-testid="layers-new-kind"
        >
          <option value="actors">actors</option>
          <option value="props">props</option>
          <option value="spawns">spawns</option>
          <option value="triggers">triggers</option>
          <option value="collision">collision</option>
          <option value="custom">custom</option>
        </select>
        <button
          onClick={handleCreate}
          disabled={!creatingName.trim()}
          title={creatingName.trim() ? undefined : "Name the layer first"}
          data-testid="layers-create-btn"
        >
          Create Layer
        </button>
      </div>
      {error && (
        <div className="layers-error" data-testid="layers-error">
          {error}
        </div>
      )}
      <ul className="layers-list" data-testid="layers-list">
        {layers.map((l) => (
          <li
            key={l.id}
            className={
              l.id === selectedLayerId ? "layer-row selected" : "layer-row"
            }
            onClick={() => setSelectedLayerId(l.id)}
            data-testid={`layer-row-${l.id}`}
          >
            <span className="layer-name" data-testid={`layer-name-${l.id}`}>
              {l.name}
            </span>
            <span className="layer-kind" data-testid={`layer-kind-${l.id}`}>
              {l.kind}
            </span>
            <span className="layer-order" data-testid={`layer-order-${l.id}`}>
              order {l.order}
            </span>
            <span className="layer-count" data-testid={`layer-count-${l.id}`}>
              {layerCountLabel(l)}
            </span>
            {isSceneLayerKind(l.kind) ? (
              <button
                className="layer-delete-btn"
                onClick={(e) => {
                  e.stopPropagation();
                  void handleDelete(l.id);
                }}
                data-testid={`layer-delete-${l.id}`}
              >
                Delete
              </button>
            ) : (
              <span
                className="layer-readonly-badge"
                data-testid={`layer-readonly-${l.id}`}
              >
                read-only
              </span>
            )}
          </li>
        ))}
      </ul>
      {selectedLayer && (
        <div
          className="layer-detail"
          data-testid={`layer-detail-${selectedLayer.id}`}
        >
          <div>
            Name:{" "}
            <span data-testid="layer-detail-name">{selectedLayer.name}</span>
          </div>
          <div>
            Type:{" "}
            <span data-testid="layer-detail-kind">{selectedLayer.kind}</span>
          </div>
          <div>Order: {selectedLayer.order}</div>
          {selectedLayer.tileset_id && (
            <div>
              Tileset:{" "}
              <span data-testid="layer-detail-tileset">
                {selectedLayer.tileset_id}
              </span>
            </div>
          )}
          {selectedLayer.source_layer_id && (
            <div>
              Source layer:{" "}
              <span data-testid="layer-detail-source">
                {selectedLayer.source_layer_id}
              </span>
            </div>
          )}
          {selectedLayer.grid_width !== undefined &&
            selectedLayer.grid_height !== undefined && (
              <div>
                Grid:{" "}
                <span data-testid="layer-detail-grid">
                  {selectedLayer.grid_width}×{selectedLayer.grid_height}
                </span>
              </div>
            )}
          <div data-testid="layer-detail-count">
            {layerCountLabel(selectedLayer)}
          </div>
          {!isSceneLayerKind(selectedLayer.kind) && (
            <p
              className="layer-readonly-note"
              data-testid="layer-detail-readonly"
            >
              This {selectedLayer.kind} layer is read-only here. Edit it in the
              Tileset panel.
            </p>
          )}
        </div>
      )}
    </div>
  );
}
