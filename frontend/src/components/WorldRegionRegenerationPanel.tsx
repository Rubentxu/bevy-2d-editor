/**
 * WorldRegionRegenerationPanel — TASK-771: reproducible region
 * regeneration review inside Mundo.
 *
 * Mounted by WorldWorkspace for the selected level. The user edits a
 * generation manifest (seed + size), saves it on the level document
 * ("Save manifest" — saving the manifest alone suffices to repeat
 * the result), picks a cell region, and compares a candidate
 * regeneration against the current world (IntGrid / tiles /
 * placements) computed by the Rust core
 * (`preview_regeneration`). Discarding a preview only clears panel
 * state: the preview never mutated the document, so the document
 * fingerprint shown here stays identical. Adopting a reviewed
 * preview sends it back to Rust, which refuses an unreviewed seed
 * change over manual overrides.
 */

import { useCallback, useState } from "react";
import {
  getEditorGateway,
  type WorldGenParamsInput,
  type WorldRegionPreview,
} from "../services/EditorGateway";
import { openSceneAsset } from "../services/scene-assets";

interface Props {
  levelId: string;
  assetRef: string;
}

function parseIntOrNaN(value: string): number {
  const trimmed = value.trim();
  if (trimmed === "") return Number.NaN;
  const parsed = Number.parseInt(trimmed, 10);
  return Number.isFinite(parsed) ? parsed : Number.NaN;
}

/** Display fingerprint of the saved manifest JSON (equality witness
 * for discard: the text must not change across a discarded preview). */
function fingerprintOf(text: string): string {
  let hash = 5381;
  for (let i = 0; i < text.length; i++) {
    hash = ((hash << 5) + hash + text.charCodeAt(i)) >>> 0;
  }
  return hash.toString(16).padStart(8, "0");
}

export default function WorldRegionRegenerationPanel({
  levelId,
  assetRef,
}: Props) {
  const [seedText, setSeedText] = useState("42");
  const [widthText, setWidthText] = useState("40");
  const [heightText, setHeightText] = useState("24");
  const [regionXText, setRegionXText] = useState("0");
  const [regionYText, setRegionYText] = useState("0");
  const [regionWText, setRegionWText] = useState("40");
  const [regionHText, setRegionHText] = useState("24");
  const [savedStateJson, setSavedStateJson] = useState<string | null>(null);
  const [preview, setPreview] = useState<WorldRegionPreview | null>(null);
  const [adoptedHash, setAdoptedHash] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const buildParams = useCallback((): WorldGenParamsInput => {
    const seed = parseIntOrNaN(seedText);
    return {
      // Empty seed text is sent seedless on purpose: Rust answers the
      // typed missing-seed error instead of inventing entropy.
      seed: Number.isFinite(seed) ? seed : null,
      width: parseIntOrNaN(widthText),
      height: parseIntOrNaN(heightText),
    };
  }, [seedText, widthText, heightText]);

  const buildRegion = useCallback(
    () => ({
      x: parseIntOrNaN(regionXText),
      y: parseIntOrNaN(regionYText),
      width: parseIntOrNaN(regionWText),
      height: parseIntOrNaN(regionHText),
    }),
    [regionXText, regionYText, regionWText, regionHText],
  );

  /** Focus the selected level asset so the Rust core can load its
   * document (focused or cached) — the panel targets the level the
   * user picked in Mundo, which may not be the focused asset. */
  const ensureFocused = useCallback(async (): Promise<boolean> => {
    const gateway = getEditorGateway();
    const catalog = await gateway.getSceneAssetCatalog();
    if (!catalog.ok) {
      setError(`Could not read the asset catalog: ${catalog.error}`);
      return false;
    }
    const entry = catalog.value.entries.find(
      (e) => e.logical_path === assetRef,
    );
    if (!entry) {
      setError(`Level asset "${assetRef}" not found in the catalog.`);
      return false;
    }
    try {
      await openSceneAsset(entry.asset_id);
      return true;
    } catch (e) {
      setError(
        `Could not open level asset "${assetRef}": ${
          e instanceof Error ? e.message : String(e)
        }`,
      );
      return false;
    }
  }, [assetRef]);

  const handleSaveManifest = useCallback(async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      if (!(await ensureFocused())) return;
      const result = await getEditorGateway().saveWorldManifest(
        assetRef,
        buildParams(),
      );
      if (!result.ok) {
        setError(result.error);
        return;
      }
      setSavedStateJson(JSON.stringify(result.value));
      setPreview(null);
      setAdoptedHash(null);
    } finally {
      setBusy(false);
    }
  }, [assetRef, buildParams, busy, ensureFocused]);

  const handlePreview = useCallback(async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      if (!(await ensureFocused())) return;
      const result = await getEditorGateway().previewWorldRegion(
        assetRef,
        buildParams(),
        buildRegion(),
      );
      if (!result.ok) {
        setError(result.error);
        return;
      }
      setPreview(result.value);
      setAdoptedHash(null);
    } finally {
      setBusy(false);
    }
  }, [assetRef, buildParams, buildRegion, busy, ensureFocused]);

  // Discard is panel-local by construction: the preview was a pure
  // Rust read, so dropping it cannot modify the document.
  const handleDiscard = useCallback(() => {
    setPreview(null);
    setError(null);
  }, []);

  const handleAdopt = useCallback(async () => {
    if (busy || !preview) return;
    setBusy(true);
    setError(null);
    try {
      if (!(await ensureFocused())) return;
      const result = await getEditorGateway().adoptWorldRegion(
        assetRef,
        buildParams(),
        JSON.stringify(preview),
      );
      if (!result.ok) {
        setError(result.error);
        return;
      }
      setSavedStateJson(JSON.stringify(result.value.state));
      setAdoptedHash(result.value.world_hash);
      setPreview(null);
    } finally {
      setBusy(false);
    }
  }, [assetRef, buildParams, busy, ensureFocused, preview]);

  const numberInput = (
    testId: string,
    label: string,
    value: string,
    onChange: (v: string) => void,
  ) => (
    <label>
      {label}{" "}
      <input
        type="text"
        inputMode="numeric"
        data-testid={testId}
        value={value}
        disabled={busy}
        onChange={(e) => onChange(e.target.value)}
      />
    </label>
  );

  return (
    <section
      className="world-workspace__region-panel"
      data-testid="world-region-panel"
      aria-label="Region regeneration review"
    >
      <div className="world-workspace__region-head">
        <strong>
          Region regeneration — {levelId} ({assetRef})
        </strong>
        <span data-testid="world-region-doc-fingerprint">
          document fingerprint:{" "}
          {savedStateJson === null ? "—" : fingerprintOf(savedStateJson)}
        </span>
      </div>
      <div className="world-workspace__region-form">
        {numberInput("world-region-seed", "Seed", seedText, setSeedText)}
        {numberInput("world-region-width", "Width", widthText, setWidthText)}
        {numberInput(
          "world-region-height",
          "Height",
          heightText,
          setHeightText,
        )}
        {numberInput("world-region-x", "Region x", regionXText, setRegionXText)}
        {numberInput("world-region-y", "Region y", regionYText, setRegionYText)}
        {numberInput("world-region-w", "Region w", regionWText, setRegionWText)}
        {numberInput("world-region-h", "Region h", regionHText, setRegionHText)}
      </div>
      <div className="world-workspace__region-actions">
        <button
          type="button"
          className="world-workspace__action-btn"
          data-testid="world-region-save-btn"
          disabled={busy}
          onClick={() => void handleSaveManifest()}
        >
          Save manifest
        </button>
        <button
          type="button"
          className="world-workspace__action-btn"
          data-testid="world-region-preview-btn"
          disabled={busy}
          onClick={() => void handlePreview()}
        >
          Compare region
        </button>
        <button
          type="button"
          className="world-workspace__action-btn"
          data-testid="world-region-discard-btn"
          disabled={busy || preview === null}
          onClick={handleDiscard}
        >
          Discard preview
        </button>
        <button
          type="button"
          className="world-workspace__action-btn"
          data-testid="world-region-adopt-btn"
          disabled={busy || preview === null}
          onClick={() => void handleAdopt()}
        >
          Adopt reviewed seed
        </button>
      </div>
      {error && (
        <div
          className="world-workspace__region-error"
          data-testid="world-region-error"
          role="alert"
        >
          {error}
        </div>
      )}
      {adoptedHash && (
        <div data-testid="world-region-adopted-hash">
          Adopted — effective world hash: {adoptedHash}
        </div>
      )}
      {preview && (
        <div
          className="world-workspace__region-diff"
          data-testid="world-region-diff"
        >
          <span>
            IntGrid changes:{" "}
            <strong data-testid="world-region-intgrid-count">
              {preview.diff.int_grid.length}
            </strong>
          </span>
          <span>
            Tile changes:{" "}
            <strong data-testid="world-region-tile-count">
              {preview.diff.tiles.length}
            </strong>
          </span>
          <span>
            Placements:{" "}
            <strong data-testid="world-region-placement-count">
              +{preview.diff.placements_added.length}/ -
              {preview.diff.placements_removed.length}
            </strong>
          </span>
          <span>
            Manual cells in region:{" "}
            <strong data-testid="world-region-manual-count">
              {preview.manual_cells.length}
            </strong>
          </span>
          <span data-testid="world-region-seed-changed">
            {preview.seed_changed ? "seed changed" : "same seed"}
          </span>
          <span data-testid="world-region-candidate-hash">
            candidate hash: {preview.candidate_hash}
          </span>
          <span data-testid="world-region-current-hash">
            current hash: {preview.current_hash}
          </span>
        </div>
      )}
    </section>
  );
}
