import ComponentEditor from "./ComponentEditor";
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
      {Object.entries(component.values).map(([field, value]) => {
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
            <ComponentEditor
              fieldPath={fieldPath}
              value={value}
              onCommit={(newValue) => onCommit(fieldPath, newValue)}
            />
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
    </div>
  );
}
