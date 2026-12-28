import { useCallback, useSyncExternalStore } from "react";
import {
  AssetFile,
  importAssetFile,
  deleteAssetFile,
} from "../services/asset-files";
import {
  getAssetFilesCatalogSnapshot,
  refreshAssetFiles,
  subscribeAssetFiles,
} from "../services/asset-files-store";

/**
 * React hook for asset file state and operations.
 *
 * Manages:
 * - File list (all asset files in the `resources/` OPFS directory)
 * - Loading and error state
 * - Import and delete operations
 *
 * TASK-722: the catalog read is shared per session through
 * `asset-files-store` (single-flight per flight/wave, event invalidation
 * from `hot-reload-asset`, connection-epoch handling and a slow 5 s
 * fallback that exists only while a consumer is subscribed). Every
 * consumer (AssetNavigator, SpriteAssetField, useGlobalSearch) reads the
 * same observation instead of polling independently. `stale` marks a
 * kept catalog that is not confirmed current (refresh pending/failure or
 * session change) so no view can present outdated data as current;
 * `revision` bumps on asset-change invalidation so derived reads (e.g.
 * thumbnails) refresh even when metadata is unchanged.
 */
export function useAssetFiles() {
  const snapshot = useSyncExternalStore(
    subscribeAssetFiles,
    getAssetFilesCatalogSnapshot,
    getAssetFilesCatalogSnapshot,
  );

  const refresh = useCallback(async () => {
    await refreshAssetFiles();
  }, []);

  const importFile = useCallback(async (file: File): Promise<AssetFile> => {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const asset = await importAssetFile(file.name, file.type, bytes);
    await refreshAssetFiles();
    return asset;
  }, []);

  const removeFile = useCallback(async (id: string) => {
    await deleteAssetFile(id);
    await refreshAssetFiles();
  }, []);

  return {
    files: snapshot.files,
    loading: !snapshot.settled,
    error: snapshot.error,
    stale: snapshot.stale,
    revision: snapshot.revision,
    refresh,
    importFile,
    deleteFile: removeFile,
  };
}
