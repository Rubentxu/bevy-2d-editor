/**
 * LogicBindingSection — Inspector panel section for managing LogicInstance bindings.
 *
 * Shows current bindings (recipe name + applied field overrides), an "Add logic binding"
 * button that opens the recipe picker, a "Remove" button per binding, and inline field
 * override editors.
 *
 * Wired to:
 * - useLogicGraph: bind/unbind/setFieldOverride via WASM bridge
 * - RecipePicker: opens when user clicks "Add logic binding"
 */

import { useState, useCallback, useEffect, useRef } from "react";
import InspectorSection from "../InspectorSection";
import RecipePicker from "../RecipePicker";
import { useToastsOptional } from "../../hooks/useToasts";
import type { LogicReadHealth } from "../../hooks/useLogicGraph";

// TASK-84 (TASK-70 pattern): bind/unbind/field-override failures surface
// via the shared toast queue instead of console-only catches.
function operationErrorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** A placed logic binding on a Scene Instance. */
export interface LogicBindingEntry {
  bindingId: string;
  graphAssetId: string;
  graphPath: string;
  fieldOverrides: Record<string, unknown>;
}

/** Props for LogicBindingSection. */
export interface LogicBindingSectionProps {
  /**
   * Mounting surface (TASK-73): "instance" (default, unchanged) binds via
   * the session binding registry; "direct" binds a direct (authored)
   * entity through its `editor.LogicBinding` scene component.
   */
  mode?: "instance" | "direct";
  /** Stable ID of the currently inspected Scene Instance (entity). */
  instanceId: string;
  /** All bindings currently active on this instance. */
  bindings: LogicBindingEntry[];
  /** Called when user picks a recipe from the picker. */
  onBind: (
    instanceId: string,
    recipeId: string,
    fieldOverrides?: Record<string, unknown>,
  ) => Promise<string>;
  /** Called when user clicks Remove on a binding. */
  onUnbind: (instanceId: string, bindingId: string) => Promise<void>;
  /**
   * Called when user edits a field override value. Optional: omitted in
   * direct mode, where the scene component carries no field overrides.
   */
  onFieldOverride?: (
    bindingId: string,
    fieldPath: string,
    value: unknown,
  ) => Promise<void>;
  /** Called when user clicks "Open Logic" to edit the graph. */
  onOpenGraph?: (graphAssetId: string) => void;
  /** Whether the section is currently loading (disable buttons). */
  loading?: boolean;
  /**
   * TASK-483: shared logic-read health (same snapshot the App and
   * the logic editor observe). When graph reading is unavailable or
   * failed, the section shows the aggregated cause once instead of
   * presenting empty/stale binding reads as current.
   */
  readHealth?: LogicReadHealth;
}

/**
 * Renders one field override row inside a binding entry.
 */
function FieldOverrideRow({
  fieldPath,
  value,
  onCommit,
}: {
  fieldPath: string;
  value: unknown;
  onCommit: (value: unknown) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(() => JSON.stringify(value));
  // TASK-114: Escape (and Enter-confirm) close the editor by
  // unmounting its input; restore focus to the value span that
  // invoked it instead of dropping to <body>. Blur-commits (click
  // away) do not set the flag, so natural focus moves stay intact.
  const valueRef = useRef<HTMLSpanElement>(null);
  const restoreValueRef = useRef(false);
  useEffect(() => {
    if (!editing && restoreValueRef.current) {
      restoreValueRef.current = false;
      valueRef.current?.focus();
    }
  }, [editing]);

  const commit = useCallback(
    (restoreFocus = false) => {
      try {
        const parsed = JSON.parse(draft);
        onCommit(parsed);
      } catch {
        // Fall back to raw string
        onCommit(draft);
      }
      restoreValueRef.current = restoreFocus;
      setEditing(false);
    },
    [draft, onCommit],
  );

  if (!editing) {
    return (
      <div
        className="logic-binding-field-row"
        data-testid={`lb-field-${fieldPath}`}
      >
        <span className="logic-binding-field-name">{fieldPath}</span>
        <span
          className="logic-binding-field-value"
          ref={valueRef}
          onClick={() => setEditing(true)}
          title="Click to edit"
          role="button"
          tabIndex={0}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") setEditing(true);
          }}
        >
          {JSON.stringify(value)}
        </span>
      </div>
    );
  }

  return (
    <div
      className="logic-binding-field-row editing"
      data-testid={`lb-field-${fieldPath}-edit`}
    >
      <span className="logic-binding-field-name">{fieldPath}</span>
      <input
        type="text"
        className="logic-binding-field-input"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => commit()}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            // TASK-154: stop the keypress reaching global shortcuts.
            e.preventDefault();
            e.stopPropagation();
            commit(true);
          } else if (e.key === "Escape") {
            setDraft(JSON.stringify(value));
            restoreValueRef.current = true;
            setEditing(false);
          }
        }}
        autoFocus
        data-testid={`lb-field-input-${fieldPath}`}
      />
    </div>
  );
}

/**
 * Renders a single binding entry with recipe name, field overrides, and remove button.
 */
function BindingEntry({
  entry,
  instanceId,
  onUnbind,
  onFieldOverride,
  onOpenGraph,
  loading,
}: {
  entry: LogicBindingEntry;
  instanceId: string;
  onUnbind: (instanceId: string, bindingId: string) => Promise<void>;
  onFieldOverride?: (
    bindingId: string,
    fieldPath: string,
    value: unknown,
  ) => Promise<void>;
  onOpenGraph?: (graphAssetId: string) => void;
  loading?: boolean;
}) {
  const { addToast } = useToastsOptional();

  const handleUnbind = useCallback(async () => {
    try {
      await onUnbind(instanceId, entry.bindingId);
    } catch (e) {
      addToast(
        `Remove logic binding failed: ${operationErrorText(e)}`,
        "error",
      );
    }
  }, [addToast, entry.bindingId, instanceId, onUnbind]);

  const handleFieldOverride = useCallback(
    async (fieldPath: string, value: unknown) => {
      if (!onFieldOverride) return;
      try {
        await onFieldOverride(entry.bindingId, fieldPath, value);
      } catch (e) {
        addToast(
          `Update field override failed: ${operationErrorText(e)}`,
          "error",
        );
      }
    },
    [addToast, entry.bindingId, onFieldOverride],
  );

  // Empty path (component present but no graph assigned yet) still reads
  // as an explicit unassigned state instead of a blank label.
  const recipeName = entry.graphPath.split("/").pop() || "Unassigned graph";

  return (
    <div
      className="logic-binding-entry"
      data-testid={`lb-entry-${entry.bindingId}`}
    >
      <div className="logic-binding-entry-header">
        <span
          className="logic-binding-recipe-name"
          data-testid={`lb-recipe-name-${entry.bindingId}`}
          title={entry.graphPath}
        >
          {recipeName}
        </span>
        <div className="logic-binding-entry-actions">
          {onOpenGraph && (
            <button
              type="button"
              className="lb-open-graph-btn"
              onClick={() => onOpenGraph(entry.graphAssetId)}
              disabled={loading}
              data-testid={`lb-open-graph-btn-${entry.bindingId}`}
              title="Open logic graph editor"
            >
              Open Graph
            </button>
          )}
          <button
            type="button"
            className="lb-remove-btn danger"
            onClick={() => void handleUnbind()}
            disabled={loading}
            data-testid={`lb-remove-btn-${entry.bindingId}`}
            title="Remove this logic binding"
          >
            Remove
          </button>
        </div>
      </div>

      {onFieldOverride && Object.keys(entry.fieldOverrides).length > 0 && (
        <div
          className="logic-binding-field-overrides"
          data-testid={`lb-overrides-${entry.bindingId}`}
        >
          <span className="logic-binding-overrides-label">
            Field overrides:
          </span>
          {Object.entries(entry.fieldOverrides).map(([fieldPath, value]) => (
            <FieldOverrideRow
              key={fieldPath}
              fieldPath={fieldPath}
              value={value}
              onCommit={(newValue) =>
                void handleFieldOverride(fieldPath, newValue)
              }
            />
          ))}
        </div>
      )}
    </div>
  );
}

/**
 * LogicBindingSection — inspector section for managing logic bindings on a Scene Instance.
 *
 * Accepts callbacks that call into useLogicGraph (which wraps WASM bridge calls).
 * Does NOT call WASM directly — all WASM interactions go through the provided callbacks.
 */
export default function LogicBindingSection({
  mode = "instance",
  instanceId,
  bindings,
  onBind,
  onUnbind,
  onFieldOverride,
  onOpenGraph,
  loading = false,
  readHealth,
}: LogicBindingSectionProps) {
  const [showPicker, setShowPicker] = useState(false);
  const { addToast } = useToastsOptional();

  const handleRecipeSelect = useCallback(
    async (recipeId: string | null) => {
      setShowPicker(false);
      if (recipeId === null) return;
      try {
        await onBind(instanceId, recipeId, {});
      } catch (e) {
        addToast(`Add logic binding failed: ${operationErrorText(e)}`, "error");
      }
    },
    [addToast, instanceId, onBind],
  );

  const handlePickerClose = useCallback(() => {
    setShowPicker(false);
  }, []);

  return (
    <InspectorSection
      id="logic-bindings"
      title="Logic Bindings"
      defaultCollapsed={false}
      badge={bindings.length > 0 ? bindings.length : undefined}
    >
      {readHealth && readHealth.graph.status !== "available" ? (
        <div
          className="panel-empty"
          data-testid="logic-binding-read-health"
          style={{ color: "#6b4e00" }}
        >
          Logic graph reading {readHealth.graph.status}:{" "}
          {readHealth.graph.cause} — scene editing is unaffected.
        </div>
      ) : null}
      {bindings.length === 0 ? (
        <div className="panel-empty" data-testid="lb-empty">
          {mode === "direct"
            ? "No logic binding on this entity"
            : "No logic bindings on this instance"}
        </div>
      ) : (
        <div className="logic-binding-list" data-testid="lb-list">
          {bindings.map((entry) => (
            <BindingEntry
              key={entry.bindingId}
              entry={entry}
              instanceId={instanceId}
              onUnbind={onUnbind}
              onFieldOverride={onFieldOverride}
              onOpenGraph={onOpenGraph}
              loading={loading}
            />
          ))}
        </div>
      )}

      <div className="logic-binding-actions" data-testid="lb-actions">
        <button
          type="button"
          className="lb-add-btn"
          onClick={() => setShowPicker(true)}
          disabled={loading}
          data-testid="lb-add-btn"
          title="Attach a logic graph from a recipe"
        >
          + Add Logic Binding
        </button>
      </div>

      {showPicker && (
        <RecipePicker
          onSelect={handleRecipeSelect}
          onStartBlank={handlePickerClose}
        />
      )}
    </InspectorSection>
  );
}
