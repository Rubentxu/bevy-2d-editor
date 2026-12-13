import { useState } from "react";
import ComponentEditor from "./ComponentEditor";
import TextureProfileControl from "./TextureProfileControl";
import SpriteAssetField from "./SpriteAssetField";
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
              data-testid={`jump-to-source-${component.type_id}`}
            >
              ↗
            </button>
          )}
          <button
            className="remove-btn"
            onClick={onRemove}
            title="Remove component"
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
                />
              ) : (
                <ComponentEditor
                  fieldPath={fieldPath}
                  value={value}
                  onCommit={(newValue) => onCommit(fieldPath, newValue)}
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
      {/* TASK-63: texture profile authoring sits beside the Sprite2D asset
          reference it parameterizes; it edits asset sidecar metadata only,
          never entity values. */}
      {component.type_id === "editor.Sprite2D" &&
        typeof component.values.asset === "string" &&
        component.values.asset.trim() !== "" && (
          <TextureProfileControl assetId={component.values.asset.trim()} />
        )}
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
}: {
  values: Record<string, any>;
  onCommit: (fieldPath: string, value: any) => void;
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
          />
          <MaterialNumberField
            fieldPath="material_edge_width"
            label="material_edge_width"
            testId="material-edge-width-input"
            defaultValue={MATERIAL_DEFAULTS.edgeWidth}
            value={values.material_edge_width}
            onCommit={onCommit}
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
}: {
  fieldPath: string;
  label: string;
  testId: string;
  defaultValue: number;
  value: any;
  onCommit: (fieldPath: string, value: any) => void;
}) {
  const effective = typeof value === "number" ? value : defaultValue;
  const [local, setLocal] = useState(effective);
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
        onBlur={() => onCommit(fieldPath, local)}
        aria-label={label}
        data-testid={testId}
      />
    </div>
  );
}
