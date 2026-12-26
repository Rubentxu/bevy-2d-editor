import { useEffect, useRef, useState } from "react";
import { getBridgeFn } from "../services/EditorGateway";
import ComponentEditor, { commitOnEnterBlur } from "./ComponentEditor";
import TextureProfileControl from "./TextureProfileControl";
import SpriteAssetField from "./SpriteAssetField";
import { useEscapeFocusRestore } from "./entityFocus";
import { ComponentOverrideStatus } from "../services/scene-assets";

interface Component {
  type_id: string;
  values: Record<string, any>;
}

/** Origin/effective-value detail shown next to an overridden field (TASK-31 AC1). */
export interface FieldOverrideDetail {
  /** Origin of the override: the Scene Instance asset reference. */
  origin: string;
  /** Effective (resolved) value at this field, JSON-encoded for display. */
  effectiveValue: string;
  /** Value in the source asset at this field, when known. */
  sourceValue?: string;
}

interface Props {
  component: Component;
  entityId: string;
  onCommit: (fieldPath: string, value: any) => void;
  onRemove: () => void;
  /** Override status per field path (e.g. "field" -> "active"). */
  fieldOverrideStatus?: Record<string, ComponentOverrideStatus>;
  /** Origin/effective detail per field path (TASK-31 AC1). */
  fieldOverrideDetail?: Record<string, FieldOverrideDetail>;
  /** Called when user clicks revert on an overridden field. */
  onRevertField?: (fieldPath: string) => void;
  /** Called when user clicks "Jump to Source" button. */
  onJumpToSource?: () => void;
}

/** CSS class suffix for each override status. */
function overrideColor(status: ComponentOverrideStatus): string {
  switch (status) {
    case "active":
      return "blue";
    case "stale":
      return "warning";
    case "conflict":
      return "error";
    case "orphaned":
      return "dimmed";
  }
}

/**
 * ComponentCard: a single component's UI in the Inspector.
 * Shows type_id, all field editors, and a Remove button.
 * When fieldOverrideStatus is provided, renders per-field override indicator dots
 * and a revert button for fields that have an override.
 */
export default function ComponentCard({
  component,
  entityId,
  onCommit,
  onRemove,
  fieldOverrideStatus,
  fieldOverrideDetail,
  onRevertField,
  onJumpToSource,
}: Props) {
  return (
    <div
      className="component-card"
      data-testid={`component-${component.type_id}`}
    >
      <header>
        <span className="type-id">{component.type_id}</span>
        <div style={{ display: "flex", gap: 4 }}>
          {onJumpToSource && (
            <button
              className="jump-to-source-btn"
              onClick={onJumpToSource}
              title="Jump to Source"
              aria-label={`Jump to source for ${component.type_id}`}
              data-testid={`jump-to-source-${component.type_id}`}
            >
              ↗
            </button>
          )}
          <button
            className="remove-btn"
            onClick={onRemove}
            title="Remove component"
            aria-label={`Remove ${component.type_id} component`}
            data-testid={`remove-${component.type_id}`}
          >
            ×
          </button>
        </div>
      </header>
      {component.type_id === "editor.Sprite2D" && (
        <SpriteMaterialPresetSection
          values={component.values}
          onCommit={onCommit}
          entityId={entityId}
        />
      )}
      {Object.entries(component.values)
        .filter(
          ([field]) =>
            !(
              component.type_id === "editor.Sprite2D" &&
              MATERIAL_FIELD_KEYS.includes(field)
            ),
        )
        .map(([field, value]) => {
          const fieldPath = field;
          const status = fieldOverrideStatus?.[fieldPath];
          const hasOverride = status !== undefined;
          const detail = fieldOverrideDetail?.[fieldPath];
          return (
            <div
              key={field}
              className="field-row"
              data-testid={`field-row-${fieldPath}`}
            >
              {hasOverride && (
                <span
                  className={`override-indicator override-indicator-${overrideColor(status)}`}
                  title={`Override status: ${status}`}
                  data-testid={`override-indicator-${fieldPath}`}
                />
              )}
              {component.type_id === "editor.Sprite2D" && field === "asset" ? (
                <SpriteAssetField
                  value={typeof value === "string" ? value : ""}
                  onCommit={(newValue) => onCommit(fieldPath, newValue)}
                  entityId={entityId}
                />
              ) : (
                <ComponentEditor
                  fieldPath={fieldPath}
                  value={value}
                  onCommit={(newValue) => onCommit(fieldPath, newValue)}
                  entityId={entityId}
                />
              )}
              {hasOverride && detail && (
                <span
                  className="override-detail"
                  data-testid={`override-detail-${fieldPath}`}
                  title={`Origin: ${detail.origin} · Effective: ${detail.effectiveValue}${detail.sourceValue !== undefined ? ` · Asset: ${detail.sourceValue}` : ""}`}
                >
                  {detail.origin} · eff {detail.effectiveValue}
                  {detail.sourceValue !== undefined &&
                    ` · asset ${detail.sourceValue}`}
                </span>
              )}
              {hasOverride && onRevertField && (
                <button
                  className="revert-override-btn"
                  onClick={() => onRevertField(fieldPath)}
                  title="Revert override"
                  aria-label={`Revert override for ${fieldPath}`}
                  data-testid={`revert-override-${fieldPath}`}
                >
                  Revert
                </button>
              )}
            </div>
          );
        })}
      {/* TASK-78 AC4: a Sprite2D without an assigned image says so in
          the card instead of rendering nothing on the canvas. */}
      {component.type_id === "editor.Sprite2D" &&
        (typeof component.values.asset !== "string" ||
          component.values.asset.trim() === "") && (
          <div
            className="material-preset-diagnostic"
            data-testid="sprite-no-image"
            role="status"
          >
            No image assigned — pick or import a sprite image to render one
            here.
          </div>
        )}
      {/* TASK-63: texture profile authoring sits beside the Sprite2D asset
          reference it parameterizes; it edits asset sidecar metadata only,
          never entity values. */}
      {component.type_id === "editor.Sprite2D" &&
        typeof component.values.asset === "string" &&
        component.values.asset.trim() !== "" && (
          <TextureProfileControl assetId={component.values.asset.trim()} />
        )}
      {/* TASK-68: bridge-backed status line. It consumes the three WASM
          diagnostics getters (image / material / texture profile) and
          polls them, so fixing the cause (valid path, image imported)
          clears the line without a page reload. Texture detail also
          lives next to its select in TextureProfileControl, and
          ProblemsTab mirrors the same diagnostics as issues. */}
      {component.type_id === "editor.Sprite2D" && (
        <SpriteDiagnosticStatus
          entityId={entityId}
          asset={
            typeof component.values.asset === "string"
              ? component.values.asset.trim()
              : ""
          }
        />
      )}
    </div>
  );
}

/** Parse a diagnostics bridge payload (JSON string or already-parsed). */
function parseDiagnosticList(raw: unknown): Record<string, unknown>[] {
  try {
    const parsed: unknown = typeof raw === "string" ? JSON.parse(raw) : raw;
    return Array.isArray(parsed)
      ? (parsed.filter((d) => typeof d === "object" && d !== null) as Record<
          string,
          unknown
        >[])
      : [];
  } catch {
    return [];
  }
}

/** Fetch one diagnostics getter by bridge name. Returns null when the
 * bridge is unavailable or the call fails, so callers keep last state. */
async function fetchDiagnostics(
  name: string,
): Promise<Record<string, unknown>[] | null> {
  const bridgeFn = getBridgeFn(name);
  if (typeof bridgeFn !== "function") return null;
  try {
    const raw = await (bridgeFn as () => Promise<unknown> | unknown)();
    return parseDiagnosticList(raw);
  } catch {
    return null;
  }
}

interface TextureDiagnosticText {
  profile: string;
  applied: boolean;
  filter: string;
  reason: string;
}

/** Human line for a texture-profile outcome; the reason token stays
 * verbatim so `source_changed` / `derived_missing` are named as text. */
function textureDiagnosticLine(d: TextureDiagnosticText): string {
  if (d.applied) {
    return `Texture profile ${d.profile} applied (${d.filter}).`;
  }
  if (d.reason === "source_changed") {
    return `Texture profile ${d.profile} not applied (source_changed): source changed since the profile was recorded — showing original with default sampling.`;
  }
  if (d.reason === "derived_missing") {
    return `Texture profile ${d.profile} not applied (derived_missing): derived asset missing — showing original with default sampling.`;
  }
  return `Texture profile ${d.profile} not applied (${d.reason}): showing original with default sampling.`;
}

/**
 * TASK-68: one visible status line with the vigente Sprite2D diagnostics
 * for the selected entity/asset, straight from the WASM getters:
 * image-not-found (magenta fallback), material preset not applied, and
 * texture profile applied or its fallback reason. Polls plus scene-change
 * events keep it reactive: correcting the asset clears the line in place.
 */
function SpriteDiagnosticStatus({
  entityId,
  asset,
}: {
  entityId: string;
  asset: string;
}) {
  const [imageError, setImageError] = useState<string | null>(null);
  const [material, setMaterial] = useState<{
    preset: string;
    error: string;
  } | null>(null);
  const [texture, setTexture] = useState<TextureDiagnosticText | null>(null);

  useEffect(() => {
    let alive = true;
    const poll = async () => {
      const [images, materials, textures] = await Promise.all([
        fetchDiagnostics("get_sprite_image_diagnostics"),
        fetchDiagnostics("get_sprite_material_diagnostics"),
        fetchDiagnostics("get_texture_profile_diagnostics"),
      ]);
      if (!alive) return;
      if (images !== null) {
        const hit = asset ? images.find((d) => d.asset === asset) : undefined;
        setImageError(hit ? String(hit.error ?? "asset not found") : null);
      }
      if (materials !== null) {
        const hit = materials.find((d) => {
          const entity = typeof d.entity === "string" ? d.entity : "";
          return (
            entity === `entity ${entityId}` ||
            entity === entityId ||
            (entityId !== "" && entity.endsWith(entityId))
          );
        });
        setMaterial(
          hit
            ? {
                preset: String(hit.preset ?? ""),
                error: String(hit.error ?? ""),
              }
            : null,
        );
      }
      if (textures !== null) {
        const hit = asset ? textures.find((d) => d.asset === asset) : undefined;
        setTexture(
          hit
            ? {
                profile: String(hit.profile ?? ""),
                applied: hit.applied === true,
                filter: String(hit.filter ?? ""),
                reason: String(hit.reason ?? ""),
              }
            : null,
        );
      }
    };
    void poll();
    const id = window.setInterval(() => void poll(), 1500);
    const onSceneChanged = () => void poll();
    window.addEventListener("bevy-scene-changed", onSceneChanged);
    return () => {
      alive = false;
      window.clearInterval(id);
      window.removeEventListener("bevy-scene-changed", onSceneChanged);
    };
  }, [entityId, asset]);

  if (!imageError && !material && !texture) return null;

  return (
    <div
      className="material-preset-diagnostic sprite-asset-diagnostic sprite-diagnostic-status"
      data-testid="sprite-diagnostic-status"
      role="alert"
    >
      {imageError && (
        <div>
          Sprite image not found: &quot;{asset}&quot; — showing magenta
          fallback. {imageError}
        </div>
      )}
      {material && (
        <div>
          Material preset &quot;{material.preset}&quot; not applied:{" "}
          {material.error}
        </div>
      )}
      {texture && <div>{textureDiagnosticLine(texture)}</div>}
    </div>
  );
}

/** Sprite2D material-preset keys, edited by the dedicated section below. */
const MATERIAL_FIELD_KEYS = [
  "material_preset",
  "material_intensity",
  "material_threshold",
  "material_edge_width",
];

const MATERIAL_PRESET_VALUES = ["None", "Flash", "Dissolve"];

/** Defaults mirrored from `editor_model::sprite_material`. */
const MATERIAL_DEFAULTS = {
  intensity: 0.85,
  threshold: 0.5,
  edgeWidth: 0.06,
};

/**
 * TASK-58: preset picker + parameters for `editor.Sprite2D`. Commits go
 * through the same `onCommit(fieldPath, value)` channel as every other
 * field, so single-entity edits dispatch `SetComponentField` (and
 * multi-entity edits dispatch `SetComponentFieldOnMultiple`) with the
 * processor capturing the undo inverse. Unsupported preset strings and
 * presets without an assigned image get an explicit diagnostic line
 * instead of silent no-ops.
 */
function SpriteMaterialPresetSection({
  values,
  onCommit,
  entityId,
}: {
  values: Record<string, any>;
  onCommit: (fieldPath: string, value: any) => void;
  entityId?: string;
}) {
  const rawPreset =
    typeof values.material_preset === "string"
      ? values.material_preset
      : "None";
  const supported = MATERIAL_PRESET_VALUES.includes(rawPreset);
  const preset = supported ? rawPreset : "None";
  const hasImage =
    typeof values.asset === "string" && values.asset.trim().length > 0;
  return (
    <div
      className="material-preset-section"
      data-testid="material-preset-section"
    >
      <div className="field" data-testid="field-material_preset">
        <span className="field-label">material_preset</span>
        <select
          value={rawPreset}
          onChange={(e) => onCommit("material_preset", e.target.value)}
          aria-label="material_preset"
          data-testid="material-preset-select"
        >
          {!supported && (
            <option value={rawPreset}>{rawPreset} (unsupported)</option>
          )}
          {MATERIAL_PRESET_VALUES.map((p) => (
            <option key={p} value={p}>
              {p}
            </option>
          ))}
        </select>
      </div>
      {!supported && (
        <div
          className="material-preset-diagnostic"
          data-testid="material-preset-diagnostic"
          role="alert"
        >
          Unsupported material preset &quot;{rawPreset}&quot; — rendering
          without a material. Supported: None, Flash, Dissolve.
        </div>
      )}
      {supported && preset !== "None" && !hasImage && (
        <div
          className="material-preset-diagnostic"
          data-testid="material-preset-no-image"
          role="alert"
        >
          Material preset &quot;{preset}&quot; needs a sprite image — assign an
          asset to apply it.
        </div>
      )}
      {preset === "Flash" && (
        <MaterialNumberField
          fieldPath="material_intensity"
          label="material_intensity"
          testId="material-intensity-input"
          defaultValue={MATERIAL_DEFAULTS.intensity}
          value={values.material_intensity}
          onCommit={onCommit}
          entityId={entityId}
        />
      )}
      {preset === "Dissolve" && (
        <>
          <MaterialNumberField
            fieldPath="material_threshold"
            label="material_threshold"
            testId="material-threshold-input"
            defaultValue={MATERIAL_DEFAULTS.threshold}
            value={values.material_threshold}
            onCommit={onCommit}
            entityId={entityId}
          />
          <MaterialNumberField
            fieldPath="material_edge_width"
            label="material_edge_width"
            testId="material-edge-width-input"
            defaultValue={MATERIAL_DEFAULTS.edgeWidth}
            value={values.material_edge_width}
            onCommit={onCommit}
            entityId={entityId}
          />
        </>
      )}
    </div>
  );
}

function MaterialNumberField({
  fieldPath,
  label,
  testId,
  defaultValue,
  value,
  onCommit,
  entityId,
}: {
  fieldPath: string;
  label: string;
  testId: string;
  defaultValue: number;
  value: any;
  onCommit: (fieldPath: string, value: any) => void;
  entityId?: string;
}) {
  const effective = typeof value === "number" ? value : defaultValue;
  const [local, setLocal] = useState(effective);
  // TASK-92 ghost-commit guard, same as ComponentEditor: a blur that
  // leaves the value untouched must not log a redundant operation
  // that menu Undo would spend itself reverting.
  const lastCommitted = useRef(effective);
  const restoreFocus = useEscapeFocusRestore(entityId);
  const commitIfChanged = () => {
    if (local === lastCommitted.current) {
      return;
    }
    lastCommitted.current = local;
    onCommit(fieldPath, local);
  };
  return (
    <div className="field" data-testid={`field-${fieldPath}`}>
      <span className="field-label">{label}</span>
      <input
        type="number"
        step="any"
        min="0"
        max="1"
        value={local}
        onChange={(e) => setLocal(Number(e.target.value))}
        onBlur={commitIfChanged}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            setLocal(lastCommitted.current);
            restoreFocus();
          } else commitOnEnterBlur(e);
        }}
        aria-label={label}
        data-testid={testId}
      />
    </div>
  );
}
