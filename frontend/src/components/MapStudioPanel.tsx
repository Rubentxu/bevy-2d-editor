import { useCallback, useEffect, useState } from "react";
import { TilesetPanel } from "./TilesetPanel";
import {
  getAssetDocumentJson,
  getAssetLogState,
  type AssetLogState,
  type SceneAssetDocument,
} from "../services/scene-assets";
import type { TilesetMetadata } from "../services/tilesets";
import { useToastsOptional } from "../hooks/useToasts";

/**
 * TASK-768: full-window Map studio for texturised level painting.
 *
 * Mounted by AssetAuthoringView as an overlay portal on document.body
 * when the open document is a level. It wraps the existing TilesetPanel
 * (variant "studio": sidebar + canvas area) and adds the persistent
 * recovery controls the task demands:
 *  - header with the level reference, dirty state, Undo/Redo, Save and
 *    the return path to the asset ("Back to asset");
 *  - undo/redo delegate to the app's authoring handlers so the shared
 *    asset log state and dirty flag stay in sync with the rest of the
 *    editor, then bump `refreshToken` so the panel's bridge-fetched
 *    document mirror reloads immediately (no 1.5s poll wait).
 *
 * The studio never owns a second truth: the panel keeps painting via
 * paint_tile/erase_tile on the same asset reference and layers are
 * created through asset.create_tile_layer.
 */
interface MapStudioPanelProps {
  document: SceneAssetDocument;
  activeAssetLogicalPath: string | null;
  onClose: () => void;
  onUndo: () => Promise<void>;
  onRedo: () => Promise<void>;
  onSave: () => Promise<void>;
  onSelectTileset?: (tileset: TilesetMetadata) => void;
}

function operationErrorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export function MapStudioPanel({
  document: documentProp,
  activeAssetLogicalPath,
  onClose,
  onUndo,
  onRedo,
  onSave,
  onSelectTileset,
}: MapStudioPanelProps) {
  const { addToast } = useToastsOptional();
  const [doc, setDoc] = useState<SceneAssetDocument>(documentProp);
  const [logState, setLogState] = useState<AssetLogState | null>(null);
  const [refreshToken, setRefreshToken] = useState(0);
  const [busy, setBusy] = useState(false);

  // Keep the displayed level reference in step with the parent prop
  // (re-open / asset switch while the overlay is mounted).
  useEffect(() => {
    setDoc(documentProp);
  }, [documentProp]);

  const refreshState = useCallback(async (): Promise<void> => {
    try {
      const [json, log] = await Promise.all([
        getAssetDocumentJson(),
        getAssetLogState(),
      ]);
      setDoc(JSON.parse(json) as SceneAssetDocument);
      setLogState(log);
    } catch {
      // No focused asset (closing / switched): keep the last mirror.
    }
  }, []);

  // Hydrate on mount and poll like TilesetPanel so paints, undo/redo
  // and saves performed inside the studio keep the header honest.
  useEffect(() => {
    void refreshState();
    const interval = setInterval(() => {
      void refreshState();
    }, 1000);
    return () => clearInterval(interval);
  }, [refreshState]);

  // Escape leaves the studio back to the asset (same as the button).
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  const runAction = useCallback(
    async (label: string, action: () => Promise<void>): Promise<void> => {
      if (busy) return;
      setBusy(true);
      try {
        await action();
        await refreshState();
        setRefreshToken((t) => t + 1);
      } catch (e) {
        addToast(`${label} failed: ${operationErrorText(e)}`, "error");
      } finally {
        setBusy(false);
      }
    },
    [addToast, busy, refreshState],
  );

  const handleUndo = useCallback(
    () => runAction("Undo", onUndo),
    [onUndo, runAction],
  );
  const handleRedo = useCallback(
    () => runAction("Redo", onRedo),
    [onRedo, runAction],
  );
  const handleSave = useCallback(
    () => runAction("Save", onSave),
    [onSave, runAction],
  );

  const dirty = !!logState?.dirty;
  const canUndo = !!logState?.can_undo;
  const canRedo = !!logState?.can_redo;
  const assetRef = activeAssetLogicalPath ?? doc.logical_path ?? "";

  return (
    <div
      className="map-studio-overlay"
      data-testid="map-studio-panel"
      role="dialog"
      aria-modal="true"
      aria-label="Map studio"
    >
      <div className="map-studio-header" data-testid="map-studio-header">
        <div className="map-studio-title">
          <h2>Map</h2>
          <span
            className="map-studio-level-ref"
            data-testid="map-studio-level-ref"
            title="Level asset reference"
          >
            {assetRef}
          </span>
          <span
            className="map-studio-dirty"
            data-testid="map-studio-dirty"
            data-dirty={dirty ? "true" : "false"}
          >
            {dirty ? "Unsaved changes" : "Saved"}
          </span>
        </div>
        <div className="map-studio-actions">
          <button
            type="button"
            onClick={() => void handleUndo()}
            disabled={!canUndo || busy}
            title="Undo the last tile operation"
            data-testid="map-studio-undo"
          >
            ↶ Undo
          </button>
          <button
            type="button"
            onClick={() => void handleRedo()}
            disabled={!canRedo || busy}
            title="Redo the next tile operation"
            data-testid="map-studio-redo"
          >
            ↷ Redo
          </button>
          <button
            type="button"
            onClick={() => void handleSave()}
            disabled={!dirty || busy}
            title={
              dirty ? "Save the level changes" : "No unsaved changes to save"
            }
            data-testid="map-studio-save"
            className="primary"
          >
            Save
          </button>
          <button
            type="button"
            onClick={onClose}
            data-testid="map-studio-back"
            title="Back to the level asset"
          >
            Back to asset
          </button>
        </div>
      </div>
      <div className="map-studio-body" data-testid="map-studio-body">
        <TilesetPanel
          onSelectTileset={onSelectTileset ?? (() => undefined)}
          assetDoc={doc}
          activeAssetLogicalPath={assetRef}
          refreshToken={refreshToken}
          variant="studio"
        />
      </div>
    </div>
  );
}

export default MapStudioPanel;
