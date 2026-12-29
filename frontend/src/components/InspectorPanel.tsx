import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  captureRevertBinding,
  undoBoundRevert,
  type RevertHistoryBinding,
  type UndoRevertOutcome,
} from "../services/override-revert-undo";
import { SceneDocument } from "../hooks/useSceneState";
import { useMultiSelectProjection } from "../hooks/useMultiSelectSummary";
import {
  SceneInstance,
  OverrideIssue,
  ResyncReport,
  ResolvedEntity,
  ComponentOverrideStatus,
  FieldOverrideEntry,
  validateOverrides,
  getResyncReports,
  effectiveValues,
  overrideFieldStatus,
  revertOverride,
  upsertOverride,
  tryRebind,
  parseInstanceChild,
  fetchAssetForInstance,
  type SceneAssetEntity,
  type ComponentOverride,
} from "../services/scene-assets";
import {
  VALIDATION_NAVIGATE_EVENT,
  type ValidationNavigateDetail,
} from "../services/validation-center";
import ComponentCard, { type FieldOverrideDetail } from "./ComponentCard";
import AddComponentButton from "./AddComponentButton";
import ComponentEditor from "./ComponentEditor";
import SchemaAuthoringPanel, {
  type ComponentSchema,
} from "./SchemaAuthoringPanel";
import RuntimePreviewInspector from "./RuntimePreviewInspector";
import InspectorSection from "./InspectorSection";
import LogicBindingSection from "./Inspector/LogicBindingSection";
import { useEscapeFocusRestore } from "./entityFocus";
import AnimationClipSection from "./Inspector/AnimationClipSection";
import { useLogicGraph } from "../hooks/useLogicGraph";
import { markPendingBoundLogicOpen } from "../services/logic-graphs";
import { useToastsOptional } from "../hooks/useToasts";

// TASK-84 (TASK-70 pattern): instance/asset/revert failures surface via
// the shared toast queue instead of console-only catches.
function operationErrorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}
import type { LogicBindingEntry } from "./Inspector/LogicBindingSection";

interface Props {
  scene: SceneDocument | null;
  selectedId: string | null;
  onRename: (entityId: string, newName: string) => void;
  // TASK-467: these handlers resolve only after their dispatch has
  // been applied and its snapshot published, so guided surfaces can
  // await each step and then verify the published scene instead of
  // firing blind. Local `void` call sites may still ignore the
  // returned promise.
  onSetField: (
    entityId: string,
    typeId: string,
    fieldPath: string,
    value: any,
  ) => Promise<void>;
  onRemoveComponent: (entityId: string, typeId: string) => Promise<void>;
  // TASK-73: optional initial values so a guided surface can create a
  // component already carrying its fields (SetComponentField requires
  // the keys to exist; AddComponent does not materialize schema defaults).
  onAddComponent: (
    entityId: string,
    typeId: string,
    values?: Record<string, unknown>,
  ) => Promise<void>;
  // TASK-485: direct logic-binding change as ONE domain operation
  // (single Batch dispatch + confirmation from its own result —
  // see hooks/logic-binding-command.ts). `prevValues` is the
  // current editor.LogicBinding values, or null when absent.
  // Rejects with the operation cause; the section reports it and
  // the previous binding stays visible.
  onSetLogicBinding?: (
    entityId: string,
    recipeId: string,
    prevValues: Record<string, unknown> | null,
  ) => Promise<void>;
  onRemoveLogicBinding?: (entityId: string) => Promise<void>;
  // v0.82 P2 (ADR-0025): when more than one id is selected, the
  // inspector swaps to a multi-edit view that calls this when a
  // homogeneous field is committed. Without it, the multi-select view
  // remains read-only (still useful for inspection / Mixed markers
  // but no commits go through).
  onSetFieldOnMultiple?: (
    entityIds: string[],
    typeId: string,
    fieldPath: string,
    value: any,
  ) => void;
  // v0.82 P2 (ADR-0025): authoritative multi-select set. When its
  // size is > 1 the inspector renders the multi-edit view. When
  // exactly 1, that id is treated as the primary subject.
  selectedIds?: Set<string>;
  // Scene Instance operations (PR3)
  instances?: Record<string, SceneInstance>;
  onRemoveInstance?: (instanceId: string) => Promise<void>;
  onReplaceInstanceAsset?: (
    instanceId: string,
    newAssetId: string,
  ) => Promise<void>;
  assetEntries?: Array<{ asset_id: string; logical_path: string }>;
  /** TASK-782: open the instance's resource definition in its own window. */
  onOpenDefinition?: (assetRef: string, instanceId: string) => void;
  // Jump to source (rust-source-integration)
  onJumpToSource?: (typeId: string) => void;
  // Logic Workflow v2 actions (PR4)
  onAttachLogic?: (instanceId: string) => void;
  onOpenBoundLogic?: (entityId: string) => void;
  onCreateFromRecipe?: () => void;
  onInspectRuntimeLogic?: () => void;
  onSwitchToLogicMode?: () => void;
  // TASK-699 (R26 b08): undo support for the "Revert override" quick
  // fix, bound to the revert's own history entry. The panel captures
  // the binding (scene revision + operation-log position) right
  // after the revert lands and hands it to this callback; the
  // callback runs the attributed gateway undo only while that
  // binding is still the log top. When omitted, the panel runs the
  // same bound lane itself. There is deliberately no raw scene-`undo`
  // fallback: without a binding (or with another operation
  // interleaved) the Undo refuses instead of consuming whatever
  // operation happens to sit on top of the log.
  onUndoOverrideRevert?: (
    binding: RevertHistoryBinding | null,
  ) => Promise<UndoRevertOutcome>;
}

/**
 * Renders a single Scene Instance row with remove and replace actions.
 */
function InstanceRow({
  instance,
  onRemove,
  onReplace,
  assetEntries,
  onAttachLogic,
  onOpenDefinition,
}: {
  instance: SceneInstance;
  onRemove: () => void;
  onReplace: () => void;
  assetEntries?: Array<{ asset_id: string; logical_path: string }>;
  onAttachLogic?: (instanceId: string) => void;
  onOpenDefinition?: (assetRef: string, instanceId: string) => void;
}) {
  const isBroken = instance.asset_version_seen === 0;
  return (
    <div
      key={instance.instance_id}
      className={`instance-row ${isBroken ? "instance-broken" : ""}`}
      data-testid={`instance-row-${instance.instance_id}`}
    >
      <span
        className="instance-id"
        data-testid={`instance-id-${instance.instance_id}`}
      >
        {instance.instance_id.slice(0, 12)}...
      </span>
      <span
        className="instance-asset"
        data-testid={`instance-asset-${instance.instance_id}`}
      >
        {instance.asset_ref}
      </span>
      {isBroken && (
        <span
          className="instance-broken-badge"
          data-testid={`instance-broken-${instance.instance_id}`}
          title="Asset version mismatch — instance may be broken"
        >
          BROKEN
        </span>
      )}
      <div className="instance-actions">
        {onOpenDefinition && (
          <button
            onClick={() =>
              onOpenDefinition(instance.asset_ref, instance.instance_id)
            }
            data-testid={`instance-open-definition-btn-${instance.instance_id}`}
            title="Abrir la definición del recurso en una ventana"
          >
            Definición
          </button>
        )}
        {onAttachLogic && (
          <button
            onClick={() => onAttachLogic(instance.instance_id)}
            data-testid={`instance-attach-logic-btn-${instance.instance_id}`}
            title="Attach a logic graph to this instance"
          >
            Attach Logic
          </button>
        )}
        <button
          onClick={onReplace}
          data-testid={`instance-replace-btn-${instance.instance_id}`}
          disabled={!assetEntries || assetEntries.length === 0}
          title="Replace with different asset"
        >
          Replace
        </button>
        <button
          onClick={onRemove}
          data-testid={`instance-remove-btn-${instance.instance_id}`}
          className="danger"
          title="Remove instance from scene"
        >
          Remove
        </button>
      </div>
    </div>
  );
}

/**
 * Serialize any value to a stable string for divergence detection.
 * We deliberately ignore key order — JSON.stringify is fine because all
 * component values are emitted by the Rust serializer with sorted keys
 * (see editor-core `ComponentValue` ordering in v0.78). For arbitrary
 * user input this is still adequate for an equality check, which is the
 * only contract `aggregateField` relies on.
 */
function valueKey(v: any): string {
  if (v === null || v === undefined) return "null";
  if (typeof v === "number" || typeof v === "string" || typeof v === "boolean")
    return JSON.stringify(v);
  return JSON.stringify(v);
}

/**
 * Compute aggregated state for a single field across N entities.
 * Returns either a single homogeneous value or `{ kind: "mixed" }`.
 */
type FieldAggregate =
  { kind: "homogeneous"; value: any } | { kind: "mixed"; sampleValues: any[] };

function aggregateField(values: any[]): FieldAggregate {
  if (values.length === 0) return { kind: "mixed", sampleValues: [] };
  const first = values[0];
  const k = valueKey(first);
  for (let i = 1; i < values.length; i++) {
    if (valueKey(values[i]) !== k) {
      // Cap the sample list at 3 to keep the tooltip readable.
      return {
        kind: "mixed",
        sampleValues: values.slice(0, 3),
      };
    }
  }
  return { kind: "homogeneous", value: first };
}

/** Vec2-like composite value (same shape ComponentEditor detects). */
function isVec2Like(v: any): boolean {
  return (
    v !== null &&
    typeof v === "object" &&
    !Array.isArray(v) &&
    typeof v.x === "number" &&
    typeof v.y === "number" &&
    Object.keys(v).length === 2
  );
}

/**
 * MultiVec2FieldRow (TASK-31 AC2): per-axis mixed handling for Vec2
 * fields in multi-edit. Each axis aggregates independently, so
 * `{x:10,y:0}` vs `{x:20,y:0}` reports mixed on x only. Committing an
 * axis dispatches ONE SetComponentFieldOnMultiple for the dotted path
 * (`translation.x`), which preserves the other axis per entity and is
 * reversible through the scene undo log (per-entity pre-state capture
 * in the backend processor).
 */
function MultiVec2FieldRow({
  fieldPath,
  valuesAcross,
  disabled,
  onCommitAxis,
}: {
  fieldPath: string;
  valuesAcross: any[];
  disabled: boolean;
  onCommitAxis: (axis: "x" | "y", value: number) => void;
}) {
  const xAgg = aggregateField(valuesAcross.map((v) => v.x));
  const yAgg = aggregateField(valuesAcross.map((v) => v.y));
  const mixedAxes = [
    xAgg.kind === "mixed" ? "x" : "",
    yAgg.kind === "mixed" ? "y" : "",
  ]
    .filter(Boolean)
    .join(",");
  const [xText, setXText] = useState(
    xAgg.kind === "homogeneous" ? String(xAgg.value) : "",
  );
  const [yText, setYText] = useState(
    yAgg.kind === "homogeneous" ? String(yAgg.value) : "",
  );
  const xRef = useRef<HTMLInputElement>(null);
  const yRef = useRef<HTMLInputElement>(null);
  // TASK-114: Escape reverts the axis draft and returns focus to the
  // Mixed pill after the revert renders (a synchronous focus would
  // blur-commit the stale draft).
  const pillRef = useRef<HTMLButtonElement>(null);
  const [cancelNonce, setCancelNonce] = useState(0);
  const handledCancelRef = useRef(0);
  useEffect(() => {
    if (cancelNonce === 0 || cancelNonce === handledCancelRef.current) return;
    handledCancelRef.current = cancelNonce;
    pillRef.current?.focus();
  }, [cancelNonce]);

  const commitAxis = (axis: "x" | "y") => {
    const text = axis === "x" ? xText : yText;
    const agg = axis === "x" ? xAgg : yAgg;
    const parsed = Number(text);
    if (text.trim() === "" || !Number.isFinite(parsed)) {
      // Reset to the aggregated label so a mixed axis never commits NaN.
      if (agg.kind === "homogeneous") {
        if (axis === "x") setXText(String(agg.value));
        else setYText(String(agg.value));
      }
      return;
    }
    if (agg.kind === "homogeneous" && parsed === agg.value) return;
    onCommitAxis(axis, parsed);
  };

  const sampleTooltip = [...valuesAcross.slice(0, 3).map(valueKey)].join(", ");
  const firstMixedInput = () =>
    (xAgg.kind === "mixed" ? xRef : yRef).current?.focus();

  return (
    <div
      className="field-row multi mixed vec2"
      data-testid={`field-row-${fieldPath}`}
      data-field-state="mixed"
      data-mixed-axes={mixedAxes}
    >
      <span className="field-label">{fieldPath}</span>
      <button
        type="button"
        className="mixed-pill"
        ref={pillRef}
        onClick={() => {
          if (disabled) return;
          firstMixedInput();
        }}
        title={sampleTooltip ? `Sample values: ${sampleTooltip}` : "Mixed"}
        data-testid={`mixed-pill-${fieldPath}`}
      >
        — Mixed {mixedAxes}
      </button>
      <div className="vec2-fields">
        <input
          ref={xRef}
          type="number"
          step="any"
          aria-label={`${fieldPath}.x`}
          placeholder={xAgg.kind === "mixed" ? "Mixed" : undefined}
          value={xText}
          disabled={disabled}
          onChange={(e) => setXText(e.target.value)}
          onBlur={() => commitAxis("x")}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              e.stopPropagation();
              (e.target as HTMLInputElement).blur();
            } else if (e.key === "Escape") {
              setXText(xAgg.kind === "homogeneous" ? String(xAgg.value) : "");
              setCancelNonce((n) => n + 1);
            }
          }}
          data-testid={`multi-field-${fieldPath}-x`}
          data-axis-state={xAgg.kind}
        />
        <input
          ref={yRef}
          type="number"
          step="any"
          aria-label={`${fieldPath}.y`}
          placeholder={yAgg.kind === "mixed" ? "Mixed" : undefined}
          value={yText}
          disabled={disabled}
          onChange={(e) => setYText(e.target.value)}
          onBlur={() => commitAxis("y")}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              e.stopPropagation();
              (e.target as HTMLInputElement).blur();
            } else if (e.key === "Escape") {
              setYText(yAgg.kind === "homogeneous" ? String(yAgg.value) : "");
              setCancelNonce((n) => n + 1);
            }
          }}
          data-testid={`multi-field-${fieldPath}-y`}
          data-axis-state={yAgg.kind}
        />
      </div>
    </div>
  );
}

/**
 * MultiInspector: ADR-0025 F10. Renders the inspector body when 2+
 * entities are selected. For each component type that ALL selected
 * entities own, render a card with aggregated fields. Homogeneous
 * fields get the standard editor; divergent fields show a "— Mixed"
 * pill that, when activated, opens an overwrite input which dispatches
 * a single SetComponentFieldOnMultiple command.
 */
function MultiInspector({
  scene,
  selectedIds,
  onSetFieldOnMultiple,
}: {
  scene: SceneDocument;
  selectedIds: Set<string>;
  onSetFieldOnMultiple?: (
    entityIds: string[],
    typeId: string,
    fieldPath: string,
    value: any,
  ) => void;
}) {
  // TASK-474: header and rows derive from ONE projection
  // (buildMultiSelectProjection) — no second intersection/union/aggregate
  // pass here, so summary and rows cannot disagree and selection order
  // cannot change the offered fields. Entities inside the projection
  // are in document order; destinations passed to commits follow it.
  const projection = useMultiSelectProjection(scene, selectedIds);
  // Fallback only when the projection refuses (< 2 selected ids resolve
  // in the scene, e.g. stale selection): preserves the empty-state copy.
  const entityCount =
    projection?.entityCount ??
    scene.entities.filter((e) => selectedIds.has(e.id)).length;
  const commonTypeIds = projection?.sharedTypeIds ?? [];
  const destIds = projection?.entityIds ?? [];

  return (
    <section
      className="inspector-multi"
      data-testid="inspector-multi"
      data-entity-count={entityCount}
      data-common-components={commonTypeIds.length}
      data-has-mixed-fields={projection?.hasMixedFields ?? false}
      data-has-unavailable-fields={projection?.hasUnavailableFields ?? false}
    >
      <header
        className="inspector-multi-header"
        data-testid="inspector-multi-header"
      >
        <span className="inspector-multi-title">
          {projection?.headerLabel ??
            `${entityCount} entities · ${commonTypeIds.length} shared`}
        </span>
        {!onSetFieldOnMultiple && (
          <span
            className="inspector-multi-readonly"
            title="Multi-edit dispatcher not wired"
          >
            (read-only)
          </span>
        )}
      </header>
      {entityCount === 0 && (
        <div className="panel-empty">No matching entities in current scene</div>
      )}
      {entityCount > 0 && commonTypeIds.length === 0 && (
        <div
          className="panel-empty panel-empty-cta"
          data-testid="inspector-multi-no-common"
        >
          Selected entities share no components
        </div>
      )}
      {projection?.types.map(({ typeId, fields }) => (
        <div
          key={typeId}
          className="component-card multi"
          data-testid={`component-${typeId}`}
        >
          <header>
            <span className="type-id">{typeId}</span>
            <span
              className="multi-entity-count"
              title="Entities sharing this component"
            >
              ×{entityCount}
            </span>
          </header>
          {fields.map((field) => {
            const { fieldPath } = field;
            // Absent on >= 1 selected entity: shown disabled, never
            // editable in group (absent != explicit null, TASK-474).
            if (field.state === "unavailable") {
              return (
                <MultiUnavailableFieldRow
                  key={fieldPath}
                  fieldPath={fieldPath}
                  presentCount={field.presentCount}
                  entityCount={entityCount}
                />
              );
            }
            const agg: FieldAggregate =
              field.state === "homogeneous"
                ? { kind: "homogeneous", value: field.value }
                : { kind: "mixed", sampleValues: field.sampleValues };
            const valuesAcross = field.valuesAcross;
            // TASK-31 AC2: mixed composite Vec2 values get per-axis
            // handling; everything else keeps the whole-field row.
            if (agg.kind === "mixed" && valuesAcross.every(isVec2Like)) {
              return (
                <MultiVec2FieldRow
                  key={`${fieldPath}:${valuesAcross
                    .slice(0, 3)
                    .map(valueKey)
                    .join("|")}:${valuesAcross.length}`}
                  fieldPath={fieldPath}
                  valuesAcross={valuesAcross}
                  disabled={!onSetFieldOnMultiple}
                  onCommitAxis={(axis, value) =>
                    onSetFieldOnMultiple?.(
                      destIds,
                      typeId,
                      `${fieldPath}.${axis}`,
                      value,
                    )
                  }
                />
              );
            }
            return (
              <MultiFieldRow
                key={fieldPath}
                fieldPath={fieldPath}
                aggregate={agg}
                disabled={!onSetFieldOnMultiple}
                entityId={destIds[0]}
                onCommit={(newValue) =>
                  onSetFieldOnMultiple?.(destIds, typeId, fieldPath, newValue)
                }
              />
            );
          })}
        </div>
      ))}
    </section>
  );
}

/**
 * MultiUnavailableFieldRow (TASK-474): the field key is absent on at
 * least one selected entity. Rendered disabled — group edit is not
 * offered for it (no explicit policy creates the key in group), and
 * absence is never presented as an explicit null value.
 */
function MultiUnavailableFieldRow({
  fieldPath,
  presentCount,
  entityCount,
}: {
  fieldPath: string;
  presentCount: number;
  entityCount: number;
}) {
  return (
    <div
      className="field-row multi unavailable"
      data-testid={`field-row-${fieldPath}`}
      data-field-state="unavailable"
    >
      <span className="field-label">{fieldPath}</span>
      <button
        type="button"
        className="mixed-pill unavailable-pill"
        disabled
        title={`Not present on all selected entities (present on ${presentCount} of ${entityCount}) — not editable in group`}
        data-testid={`unavailable-pill-${fieldPath}`}
      >
        — Not on all
      </button>
    </div>
  );
}

/**
 * MultiFieldRow: ADR-0025 F10. Per-field row inside a multi-inspector
 * component card. If the field is homogeneous across the selection,
 * renders the standard editor seeded with the common value. If
 * divergent, shows a "— Mixed" pill; clicking it reveals a single
 * overwrite input whose commit goes through onSetFieldOnMultiple.
 *
 * The editor is intentionally minimal here (number/text/checkbox/
 * JSON fallback). Mixed Vec2 values never reach this row: the parent
 * routes them to MultiVec2FieldRow for per-axis mixed markers
 * (TASK-31 AC2).
 */
function MultiFieldRow({
  fieldPath,
  aggregate,
  disabled,
  onCommit,
  entityId,
}: {
  fieldPath: string;
  aggregate: FieldAggregate;
  disabled: boolean;
  onCommit: (newValue: any) => void;
  entityId?: string;
}) {
  const [overriding, setOverriding] = useState(false);
  const [text, setText] = useState("");
  // TASK-114: Escape (and Enter-confirm) close the override editor by
  // unmounting its input; restore focus to the pill that invoked it
  // instead of dropping to <body>. Blur-commits (Tab/click away) do
  // not set the flag, so natural focus moves are never stolen back.
  const pillRef = useRef<HTMLButtonElement>(null);
  const restorePillRef = useRef(false);
  useEffect(() => {
    if (!overriding && restorePillRef.current) {
      restorePillRef.current = false;
      pillRef.current?.focus();
    }
  }, [overriding]);

  if (aggregate.kind === "homogeneous" && !overriding) {
    // Delegate to the standard editor for the common value.
    return (
      <div
        className="field-row multi homogeneous"
        data-testid={`field-row-${fieldPath}`}
        data-field-state="homogeneous"
      >
        <ComponentEditor
          fieldPath={fieldPath}
          value={aggregate.value}
          onCommit={disabled ? () => undefined : onCommit}
          entityId={entityId}
        />
      </div>
    );
  }

  if (!overriding) {
    // At this point we know the aggregate is mixed (the homogeneous
    // case returned above), so the `mixed` branch is the only one
    // that reaches here. Narrow explicitly so TS knows
    // `sampleValues` exists on the union.
    const sampleTooltip =
      aggregate.kind === "mixed"
        ? aggregate.sampleValues.map((v: any) => valueKey(v)).join(", ")
        : "";
    return (
      <div
        className="field-row multi mixed"
        data-testid={`field-row-${fieldPath}`}
        data-field-state="mixed"
      >
        <span className="field-label">{fieldPath}</span>
        <button
          type="button"
          className="mixed-pill"
          ref={pillRef}
          onClick={() => {
            if (disabled) return;
            setOverriding(true);
            setText(
              aggregate.kind === "homogeneous"
                ? String(aggregate.value ?? "")
                : "",
            );
          }}
          title={sampleTooltip ? `Sample values: ${sampleTooltip}` : "Mixed"}
          data-testid={`mixed-pill-${fieldPath}`}
        >
          — Mixed
        </button>
      </div>
    );
  }

  // Overriding: let the user type a value to write to all selected entities.
  return (
    <div
      className="field-row multi override"
      data-testid={`field-row-${fieldPath}`}
      data-field-state="overriding"
    >
      <span className="field-label">{fieldPath}</span>
      <input
        type="text"
        className="multi-override-input"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => {
          // Try JSON first; fall back to raw string.
          let parsed: any = text;
          try {
            parsed = JSON.parse(text);
          } catch {
            // keep raw string
          }
          onCommit(parsed);
          setOverriding(false);
        }}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            e.stopPropagation();
            restorePillRef.current = true;
            (e.target as HTMLInputElement).blur();
          } else if (e.key === "Escape") {
            restorePillRef.current = true;
            setOverriding(false);
          }
        }}
        autoFocus
        data-testid={`multi-override-${fieldPath}`}
      />
    </div>
  );
}

export default function InspectorPanel({
  scene,
  selectedId,
  onRename,
  onSetField,
  onRemoveComponent,
  onAddComponent,
  onSetLogicBinding,
  onRemoveLogicBinding,
  onSetFieldOnMultiple,
  selectedIds,
  instances = {},
  onRemoveInstance,
  onReplaceInstanceAsset,
  onOpenDefinition,
  assetEntries = [],
  onJumpToSource,
  onAttachLogic,
  onOpenBoundLogic,
  onCreateFromRecipe,
  onInspectRuntimeLogic,
  onSwitchToLogicMode,
  onUndoOverrideRevert,
}: Props) {
  // Optional: the task32 harness mounts this panel without a
  // ToastProvider (useToasts would throw there). TASK-84.
  const { addToast } = useToastsOptional();
  const sceneEntity = scene?.entities.find((e) => e.id === selectedId) ?? null;
  // TASK-79: instance children selected from the hierarchy expansion
  // are not in doc.entities (PlaceInstance does not materialize
  // them). Synthesize the display entity from the source asset +
  // effective values so the existing instance pipeline (origin /
  // effective / indicators / revert) drives the panel unchanged.
  const [syntheticEntity, setSyntheticEntity] = useState<
    SceneDocument["entities"][number] | null
  >(null);
  const entity = sceneEntity ?? syntheticEntity;
  useEffect(() => {
    if (sceneEntity || !selectedId) {
      setSyntheticEntity(null);
      return;
    }
    if (syntheticEntity?.id === selectedId) return;
    const parsed = parseInstanceChild(selectedId);
    const instance = parsed ? instances[parsed.instance_id] : undefined;
    if (!parsed || !instance) {
      setSyntheticEntity(null);
      return;
    }
    let cancelled = false;
    void (async () => {
      const asset = await fetchAssetForInstance(instance);
      if (cancelled || !asset) return;
      const assetEntity = asset.entities.find(
        (e) => e.local_id === parsed.local_id,
      );
      if (!assetEntity) {
        setSyntheticEntity(null);
        return;
      }
      let components = assetEntity.components;
      try {
        const resolved = await effectiveValues(instance, asset);
        const resolvedEntity = resolved.entities[parsed.local_id];
        if (resolvedEntity) components = resolvedEntity.components;
      } catch {
        // Fall back to the raw asset components.
      }
      if (!cancelled) {
        setSyntheticEntity({
          id: selectedId,
          name: assetEntity.name,
          components,
        });
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [sceneEntity, selectedId, instances, syntheticEntity]);
  const [nameDraft, setNameDraft] = useState(entity?.name ?? "");
  // TASK-540 AC3: inline feedback when an empty entity name is reverted.
  const [nameError, setNameError] = useState<string | null>(null);
  const [componentQuery, setComponentQuery] = useState("");
  const [showSchemaPanel, setShowSchemaPanel] = useState(false);
  const [schemaRefreshKey, setSchemaRefreshKey] = useState(0);
  // TASK-784 (AC1): schema opened from a component card on the
  // selected entity. Closing/saving only clears this context — the
  // selection (`selectedId`) is never touched, so the user returns
  // to the same entity they opened the schema from.
  const [editingSchemaFromEntity, setEditingSchemaFromEntity] = useState<{
    typeId: string;
    entityId: string;
    entityName: string;
  } | null>(null);
  const editingSchemaInstances = useMemo(() => {
    if (!editingSchemaFromEntity || !scene) return undefined;
    const instances: Array<{
      entityId: string;
      entityName: string;
      values: Record<string, unknown>;
    }> = [];
    for (const sceneEntity of scene.entities) {
      for (const component of sceneEntity.components) {
        if (component.type_id === editingSchemaFromEntity.typeId) {
          instances.push({
            entityId: sceneEntity.id,
            entityName: sceneEntity.name,
            values: (component.values ?? {}) as Record<string, unknown>,
          });
        }
      }
    }
    return instances;
  }, [editingSchemaFromEntity, scene]);
  const [overrideIssues, setOverrideIssues] = useState<OverrideIssue[]>([]);
  // TASK-79 AC3: user-visible outcome of the last Rebind attempt.
  const [rebindNotice, setRebindNotice] = useState<string | null>(null);
  const [resyncReports, setResyncReports] = useState<
    Array<[string, ResyncReport]>
  >([]);
  const [showOverrideDetails, setShowOverrideDetails] = useState(false);
  // Phase 6: Effective values + override indicators for instance entities
  const [resolvedEntity, setResolvedEntity] = useState<ResolvedEntity | null>(
    null,
  );

  // Logic Bricks bindings (LogicInstance → Scene Instance). Tracked locally
  // because the useLogicGraph hook does not currently expose a per-instance
  // query; the bind/unbind callbacks return the binding ID and update the
  // local mirror so the UI stays consistent.
  const logicGraph = useLogicGraph();
  const [logicBindingMap, setLogicBindingMap] = useState<
    Record<string, LogicBindingEntry>
  >({});
  const logicBindings = useMemo(() => {
    if (!entity) return [] as LogicBindingEntry[];
    return Object.values(logicBindingMap).filter(
      (b) => typeof b.bindingId === "string" && b.bindingId.length > 0,
    );
  }, [logicBindingMap, entity]);
  // TASK-595: the binding section's "Open Graph" button was never
  // wired, so a bound entity could not be opened from the Inspector
  // at all. Open through the shared hook (activation lane), mark the
  // pending bound open so the editor skips the recipe picker for
  // exactly this graph, then switch mode. A failed open surfaces its
  // cause in a toast and still lands on the editor, whose read-health
  // banner carries the same aggregated cause once — no retry loop.
  const handleOpenLogicGraph = useCallback(
    async (graphAssetId: string) => {
      try {
        const outcome = await logicGraph.open(graphAssetId);
        if (outcome.applied) {
          markPendingBoundLogicOpen(graphAssetId);
        }
      } catch (e) {
        addToast(
          `Could not open logic graph "${graphAssetId}": ${operationErrorText(e)}`,
          "error",
        );
      }
      if (onSwitchToLogicMode) {
        onSwitchToLogicMode();
      } else if (onOpenBoundLogic && entity) {
        onOpenBoundLogic(entity.id);
      }
    },
    [logicGraph, addToast, onSwitchToLogicMode, onOpenBoundLogic, entity],
  );
  const openGraphHandler =
    onOpenBoundLogic || onSwitchToLogicMode ? handleOpenLogicGraph : undefined;
  const [fieldOverrideIndex, setFieldOverrideIndex] = useState<
    FieldOverrideEntry[]
  >([]);
  // TASK-31 AC1: source-asset entity (origin values) for the selected
  // instance child, plus the last reverted override so an Undo quick
  // fix can be offered next to the field area.
  const [sourceEntity, setSourceEntity] = useState<SceneAssetEntity | null>(
    null,
  );
  // TASK-699: the banner also carries the history binding captured
  // right after the revert landed (null when capture was
  // unavailable — its Undo then refuses explicitly).
  const [lastReverted, setLastReverted] = useState<{
    label: string;
    binding: RevertHistoryBinding | null;
  } | null>(null);
  // TASK-31 AC3: pending validation-navigation target. Kept until the
  // target entity/field row exists in this mounted panel.
  const [pendingFieldFocus, setPendingFieldFocus] =
    useState<ValidationNavigateDetail | null>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  // TASK-114: entity-name Escape restores focus to the hierarchy row
  // after the draft revert renders (same contract as rename-cancel).
  const restoreNameFocus = useEscapeFocusRestore(entity?.id);

  // Load override issues, resync reports, effective values, and field override status
  // when a scene instance entity is selected (Phase 6.2, 6.3)
  useEffect(() => {
    const parsed = entity ? parseInstanceChild(entity.id) : null;
    if (!entity || !parsed) {
      setOverrideIssues([]);
      setResyncReports([]);
      setResolvedEntity(null);
      setFieldOverrideIndex([]);
      setSourceEntity(null);
      return;
    }
    const instId = parsed.instance_id;
    const instance = instances[instId];
    if (!instance) {
      setOverrideIssues([]);
      setResyncReports([]);
      setResolvedEntity(null);
      setFieldOverrideIndex([]);
      setSourceEntity(null);
      return;
    }
    // Delegate the 4-step pipeline (asset → effective values → override index →
    // validate) to refreshInstanceState so handleRevertField stays in sync
    // (W-N3 useEffect dup, COUP-R5-02).
    refreshInstanceState(instance, parsed.local_id);

    // Load resync reports
    (async () => {
      try {
        const reports = await getResyncReports();
        // Filter to only this instance
        setResyncReports(reports.filter(([id]) => id === instId));
      } catch {
        setResyncReports([]);
      }
    })();
  }, [entity?.id, instances]);

  /** Whether the selected entity belongs to a Scene Instance. */
  const isInstanceEntity = !!(entity && parseInstanceChild(entity.id) !== null);

  // TASK-73: direct (authored) entities carry their binding as an
  // `editor.LogicBinding` scene component — the same component TASK-60
  // made `spawn_entity` parse for preview. Derive the section entry
  // from that component; the instance registry channel above does not
  // reach the scene document or preview spawn, so it cannot drive a
  // direct entity.
  const directBindingComponent = !isInstanceEntity
    ? entity?.components.find((c) => c.type_id === "editor.LogicBinding")
    : undefined;
  const directLogicBindings: LogicBindingEntry[] = directBindingComponent
    ? [
        {
          bindingId: "direct",
          graphAssetId: String(directBindingComponent.values?.asset_id ?? ""),
          graphPath: String(directBindingComponent.values?.asset_id ?? ""),
          fieldOverrides: {},
        },
      ]
    : [];
  const hasSprite2D = !!entity?.components.some(
    (c) => c.type_id === "editor.Sprite2D",
  );

  // TASK-485: the direct logic-binding change below no longer
  // orchestrates steps here. It is ONE Batch dispatch through
  // `onSetLogicBinding` (hooks/logic-binding-command.ts), confirmed
  // by that operation's own result — the view neither polls the
  // rendered scene nor dispatches compensations. (TASK-467 polled
  // the latest `scene` prop here and rolled back best-effort.)

  /**
   * 4-step pipeline: load asset → resolve effective values → fetch override index.
   * Used by both the initial-load useEffect and handleRevertField to keep them
   * in sync. Extracted from duplication (W-N3 useEffect dup, COUP-R5-02).
   *
   * All callers pass `instance` and `localId`; the helper handles the
   * fetchAssetForInstance + null-check + per-call setState cascade.
   */
  const refreshInstanceState = async (
    instance: SceneInstance,
    localId: string,
  ) => {
    const asset = await fetchAssetForInstance(instance);
    if (!asset) {
      setOverrideIssues([]);
      setResolvedEntity(null);
      setFieldOverrideIndex([]);
      setSourceEntity(null);
      return;
    }
    // TASK-31 AC1: keep the source-asset entity so per-field origin
    // (asset value) can be shown next to the effective value.
    setSourceEntity(asset.entities.find((e) => e.local_id === localId) ?? null);

    // Load effective values (Phase 6.2)
    try {
      const resolved = await effectiveValues(instance, asset);
      const matching = resolved.entities[localId];
      setResolvedEntity(matching ?? null);
    } catch {
      setResolvedEntity(null);
    }

    // Load field override index (Phase 6.3)
    try {
      const index = await overrideFieldStatus(instance);
      setFieldOverrideIndex(index);
    } catch {
      setFieldOverrideIndex([]);
    }

    // Validate overrides
    try {
      const issues = await validateOverrides(instance, asset);
      setOverrideIssues(issues);
    } catch {
      setOverrideIssues([]);
    }
  };

  useEffect(() => {
    setNameDraft(entity?.name ?? "");
    setNameError(null);
  }, [entity?.id, entity?.name]);

  // TASK-31 AC1: conflict issues are the actionable ones — expand the
  // override details automatically so origin/effective/Revert are
  // visible without an extra click.
  useEffect(() => {
    if (overrideIssues.some((i) => i.code === "type_conflict")) {
      setShowOverrideDetails(true);
    }
  }, [overrideIssues]);

  // TASK-31 AC3: listen for Validation Center navigation. The parent
  // handler selects the affected entity; this panel then focuses the
  // affected field in place (same mounted inspector, no rebuild).
  useEffect(() => {
    const handler = (e: Event) => {
      const detail = (e as CustomEvent<ValidationNavigateDetail>).detail;
      if (!detail?.fieldPath) return;
      setComponentQuery("");
      setPendingFieldFocus(detail);
    };
    window.addEventListener(VALIDATION_NAVIGATE_EVENT, handler);
    return () => window.removeEventListener(VALIDATION_NAVIGATE_EVENT, handler);
  }, []);

  useEffect(() => {
    if (!pendingFieldFocus?.fieldPath) return;
    // Wait until the navigation selection has landed on the target entity.
    if (
      pendingFieldFocus.entityId &&
      entity &&
      pendingFieldFocus.entityId !== entity.id
    ) {
      return;
    }
    const root = panelRef.current;
    if (!root) return;
    const topField = pendingFieldFocus.fieldPath.split(".")[0];
    const scope = pendingFieldFocus.typeId
      ? (root.querySelector(
          `[data-testid="component-${pendingFieldFocus.typeId}"]`,
        ) ?? root)
      : root;
    const row = scope.querySelector(`[data-testid="field-row-${topField}"]`);
    if (!row) return; // field not rendered yet; retry on next render
    row.setAttribute("data-field-focused", "true");
    row.scrollIntoView({ block: "nearest" });
    row.querySelector<HTMLInputElement>("input, select, textarea")?.focus();
    setPendingFieldFocus(null);
  }, [pendingFieldFocus, entity]);

  const instanceList = Object.values(instances);

  const handleRemoveInstance = async (instanceId: string) => {
    if (!onRemoveInstance) return;
    const confirmed = window.confirm(
      `Remove this Scene Instance? This cannot be undone.`,
    );
    if (!confirmed) return;
    try {
      await onRemoveInstance(instanceId);
    } catch (e) {
      addToast(`Remove instance failed: ${operationErrorText(e)}`, "error");
    }
  };

  const handleReplaceInstance = async (instanceId: string) => {
    if (!onReplaceInstanceAsset || assetEntries.length === 0) return;
    const newAssetId = window.prompt(
      `Replace with which asset?\n\nAvailable assets:\n${assetEntries
        .map((e) => `${e.asset_id}: ${e.logical_path}`)
        .join("\n")}\n\nEnter asset_id:`,
    );
    if (!newAssetId || !newAssetId.trim()) return;
    // Validate that the asset exists
    const exists = assetEntries.some((e) => e.asset_id === newAssetId.trim());
    if (!exists) {
      // TASK-349: shared toast queue (same surface as save/load), not
      // a native alert.
      addToast(
        `Asset "${newAssetId.trim()}" not found. Check the asset id and try again.`,
        "error",
      );
      return;
    }
    try {
      await onReplaceInstanceAsset(instanceId, newAssetId.trim());
    } catch (e) {
      addToast(`Replace instance failed: ${operationErrorText(e)}`, "error");
    }
  };

  if (!scene) {
    return (
      <div className="panel inspector" data-testid="inspector-panel">
        <h2>Inspector</h2>
        <div className="panel-empty">No scene loaded</div>
      </div>
    );
  }

  // Show InstanceList section when there are instances OR when no entity selected
  const showInstanceList = instanceList.length > 0 || !entity;

  // Extract selected instance ID if entity is a scene instance child
  const selectedInstanceId =
    parseInstanceChild(entity?.id ?? "")?.instance_id ?? null;
  const selectedInstance = selectedInstanceId
    ? instances[selectedInstanceId]
    : null;

  // Build per-field override status map from fieldOverrideIndex (Phase 6.3).
  // TASK-31 AC1: key by TOP-LEVEL field segment ("translation") because
  // ComponentCard rows are top-level, and scope to the selected local
  // entity. Previously the last segment ("x") was used, so nested
  // overrides like ["translation","x"] never matched a field row and
  // showed no indicator or Revert affordance. When several nested
  // overrides share a top field, the worst status wins.
  const selectedLocalId =
    parseInstanceChild(entity?.id ?? "")?.local_id ?? null;
  const STATUS_PRIORITY: Record<ComponentOverrideStatus, number> = {
    conflict: 0,
    stale: 1,
    orphaned: 2,
    active: 3,
  };
  // Key: "component_type_id:topField" → { status, fullPaths }
  const fieldOverrideStatusMap: Record<
    string,
    { status: ComponentOverrideStatus; fullPaths: string[][] }
  > = {};
  for (const entry of fieldOverrideIndex) {
    if (selectedLocalId && entry.local_id !== selectedLocalId) continue;
    const topField = entry.field_path[0];
    if (!topField) continue;
    const key = `${entry.component_type_id}:${topField}`;
    const prev = fieldOverrideStatusMap[key];
    if (!prev) {
      fieldOverrideStatusMap[key] = {
        status: entry.status,
        fullPaths: [entry.field_path],
      };
    } else {
      prev.fullPaths.push(entry.field_path);
      if (STATUS_PRIORITY[entry.status] < STATUS_PRIORITY[prev.status]) {
        prev.status = entry.status;
      }
    }
  }

  // TASK-31 AC1: revert every full field path behind a top-level field
  // row, then offer Undo (RevertOverride inverse restores the patch).
  const handleRevertField = async (typeId: string, topField: string) => {
    if (!selectedInstance || !entity) return;
    const localId = parseInstanceChild(entity.id)?.local_id;
    if (!localId) return;
    const fullPaths = fieldOverrideStatusMap[`${typeId}:${topField}`]
      ?.fullPaths ?? [[topField]];
    try {
      for (const path of fullPaths) {
        await revertOverride(
          selectedInstance.instance_id,
          localId,
          typeId,
          path,
        );
      }
      // TASK-699: bind this revert to its history entry before
      // offering Undo; capture failure leaves the banner in place
      // with an Undo that refuses instead of guessing.
      const binding = await captureRevertBinding();
      setLastReverted({
        label: fullPaths.map((p) => `${typeId}.${p.join(".")}`).join(", "),
        binding,
      });
      // Re-use the same 4-step pipeline as the initial-load useEffect (W-N3 dup fix).
      await refreshInstanceState(selectedInstance, localId);
    } catch (e) {
      addToast(`Revert override failed: ${operationErrorText(e)}`, "error");
    }
  };

  // TASK-31 AC1: quick-fix Revert from a validation issue row.
  const handleRevertIssue = async (issue: OverrideIssue) => {
    if (!selectedInstance || !entity) return;
    const localId = parseInstanceChild(entity.id)?.local_id;
    if (!localId) return;
    try {
      await revertOverride(
        selectedInstance.instance_id,
        localId,
        issue.patch.component_type_id,
        issue.patch.field_path,
      );
      const binding = await captureRevertBinding();
      setLastReverted({
        label: `${issue.patch.component_type_id}.${issue.patch.field_path.join(".")}`,
        binding,
      });
      await refreshInstanceState(selectedInstance, localId);
    } catch (e) {
      addToast(`Revert override failed: ${operationErrorText(e)}`, "error");
    }
  };

  // TASK-79 AC3: rebind an orphaned/stale patch to the current asset
  // via try_rebind_wasm, then persist the recovered patch as an active
  // override (UpsertOverride). When the match lands on a different
  // local id, the old key is reverted so no duplicate patch remains
  // in the active list.
  const handleRebindPatch = async (patch: ComponentOverride) => {
    if (!selectedInstance) return;
    try {
      const asset = await fetchAssetForInstance(selectedInstance);
      if (!asset) {
        setRebindNotice("Rebind failed: source asset not found.");
        return;
      }
      const newLocalId = await tryRebind(patch, asset);
      if (!newLocalId) {
        setRebindNotice(
          `Rebind failed: no entity '${patch.target_local_id}' in asset ${selectedInstance.asset_ref}.`,
        );
        return;
      }
      await upsertOverride(
        selectedInstance.instance_id,
        newLocalId,
        patch.component_type_id,
        patch.field_path,
        patch.value,
      );
      if (newLocalId !== patch.target_local_id) {
        await revertOverride(
          selectedInstance.instance_id,
          patch.target_local_id,
          patch.component_type_id,
          patch.field_path,
        );
      }
      setRebindNotice(
        `Rebound ${patch.component_type_id}.${patch.field_path.join(".")} to '${newLocalId}'.`,
      );
      const localId = parseInstanceChild(entity?.id ?? "")?.local_id;
      if (localId) await refreshInstanceState(selectedInstance, localId);
    } catch (e) {
      console.error("Rebind override failed:", e);
      setRebindNotice(`Rebind failed: ${e}`);
    }
  };

  // TASK-31 AC1 + TASK-699: undo the last revert through the scene
  // OperationLog, bound to that revert's history entry. A missing
  // binding or an interleaved operation refuses with an explicit
  // conflict/unavailable outcome: the banner (and the other
  // operation) stay untouched and no success is confirmed.
  const handleUndoRevert = async () => {
    const banner = lastReverted;
    if (!banner) return;
    try {
      const outcome = onUndoOverrideRevert
        ? await onUndoOverrideRevert(banner.binding)
        : await undoBoundRevert(banner.binding);
      if (!outcome.ok) {
        // Keep lastReverted so the Undo affordance stays available;
        // the stale binding makes any retry refuse on conflict
        // instead of undoing the next operation.
        addToast(`Undo revert failed: ${outcome.error}`, "error");
        return;
      }
    } catch (e) {
      addToast(`Undo revert failed: ${operationErrorText(e)}`, "error");
      return;
    }
    setLastReverted(null);
    if (selectedInstance && entity) {
      const localId = parseInstanceChild(entity.id)?.local_id;
      if (localId) await refreshInstanceState(selectedInstance, localId);
    }
  };

  // Compute override status summary
  const overrideCounts = selectedInstance
    ? {
        active: (selectedInstance.component_overrides ?? []).filter(
          (p) => p.status === "active",
        ).length,
        stale: (selectedInstance.component_overrides ?? []).filter(
          (p) => p.status === "stale",
        ).length,
        // TASK-31 AC1: serde skip_serializing_if drops empty override
        // arrays, so both lists may be undefined at runtime; guard them
        // (an unguarded .filter here crashed the whole app on select).
        orphaned:
          (selectedInstance.component_overrides ?? []).filter(
            (p) => p.status === "orphaned",
          ).length +
          (selectedInstance.orphaned_component_overrides ?? []).filter(
            (p) => p.status === "orphaned",
          ).length,
        conflict:
          (selectedInstance.component_overrides ?? []).filter(
            (p) => p.status === "conflict",
          ).length +
          (selectedInstance.orphaned_component_overrides ?? []).filter(
            (p) => p.status === "conflict",
          ).length,
      }
    : null;

  // TASK-79 AC3: orphaned (incl. the orphaned list) and stale patches
  // get a Rebind affordance in the Overrides zone.
  const rebindablePatches: ComponentOverride[] = selectedInstance
    ? [
        ...(selectedInstance.component_overrides ?? []).filter(
          (p) => p.status === "orphaned" || p.status === "stale",
        ),
        ...(selectedInstance.orphaned_component_overrides ?? []),
      ]
    : [];

  // Phase 6.4: Use resolvedEntity.components when instance entity selected
  const componentsToRender =
    isInstanceEntity && resolvedEntity
      ? resolvedEntity.components
      : (entity?.components ?? []);
  const normalizedComponentQuery = componentQuery.trim().toLowerCase();
  const visibleComponents = componentsToRender.filter((component) =>
    component.type_id.toLowerCase().includes(normalizedComponentQuery),
  );
  // TASK-451 (E-017): an entity document can carry two components of
  // the same type (e.g. editor.Sprite2D added twice), and the inspector
  // renders one card per component instance. Keying cards by type_id
  // alone collides in that case (React duplicate-key warnings and
  // dropped/duplicated rows). Key by entity + type + position in the
  // full component list instead: stable across renders and across the
  // search filter above, and unique per instance even for same-type
  // duplicates.
  const componentRenderKey = new Map(
    componentsToRender.map((c, i) => [
      c,
      `${entity?.id ?? ""}:${c.type_id}:${i}`,
    ]),
  );

  // Phase 6.6: Check if resync warning banner should be shown
  const showResyncWarning = resyncReports.some(
    ([, report]) => report.stale > 0 || report.conflict > 0,
  );
  const totalProblemCount = resyncReports.reduce(
    (sum, [, report]) => sum + report.stale + report.conflict,
    0,
  );

  return (
    <div
      className="panel inspector"
      data-testid="inspector-panel"
      ref={panelRef}
    >
      <h2>Inspector</h2>
      {/* TASK-361: the component search lives inside the Components
          section (below Add Component) so identity + Add stay visible
          without scrolling at short viewports. */}
      {entity && (
        <>
          {/* Zone 1 — Identity / Provenance */}
          <InspectorSection
            id="identity"
            title="Identity"
            defaultCollapsed={false}
          >
            <div className="zone-identity">
              <input
                type="text"
                className="entity-name"
                aria-label="Entity name"
                value={nameDraft}
                onChange={(e) => {
                  setNameDraft(e.target.value);
                  setNameError(null);
                }}
                onBlur={() => {
                  // TASK-540 AC3: empty/whitespace name reverts to the
                  // current name with an inline message; it is never
                  // dispatched (handleRename also guards), so the
                  // inspector draft and the hierarchy row cannot diverge.
                  if (nameDraft.trim() === "") {
                    setNameDraft(entity.name);
                    setNameError(
                      `Entity name must not be empty; kept "${entity.name}".`,
                    );
                    return;
                  }
                  if (nameDraft !== entity.name) {
                    onRename(entity.id, nameDraft);
                  }
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    e.stopPropagation();
                    (e.target as HTMLInputElement).blur();
                  } else if (e.key === "Escape") {
                    setNameDraft(entity.name);
                    setNameError(null);
                    restoreNameFocus();
                  }
                }}
                aria-invalid={nameError !== null || undefined}
                aria-describedby={
                  nameError !== null ? "entity-name-error-msg" : undefined
                }
                data-testid={`entity-name-${entity.id}`}
              />
              {nameError && (
                <span
                  role="alert"
                  className="field-error"
                  style={{ color: "var(--color-error-text)" }}
                  id="entity-name-error-msg"
                  data-testid={`entity-name-error-${entity.id}`}
                >
                  {nameError}
                </span>
              )}
              {/* TASK-366: raw id is secondary detail (tooltip), not
                  headline text next to the name. */}
              <span
                className="entity-id-label"
                data-testid={`entity-id-display-${entity.id}`}
                title={`Entity ID: ${entity.id}`}
              >
                ID
              </span>
              {/* Logic Workflow v2: Open Bound Logic for logic-bound entities */}
              {entity.components.some(
                (c) =>
                  c.type_id === "editor.LogicBinding" ||
                  c.type_id.startsWith("LogicBridge") ||
                  c.type_id.startsWith("LogicNode"),
              ) &&
                onOpenBoundLogic && (
                  <button
                    type="button"
                    className="open-bound-logic-btn"
                    onClick={() => onOpenBoundLogic(entity.id)}
                    data-testid={`open-bound-logic-btn-${entity.id}`}
                  >
                    Open Bound Logic
                  </button>
                )}
            </div>
          </InspectorSection>

          {/* Zones 2–3 — Components, then Core placement (TASK-361 order) */}
          {(() => {
            const core = visibleComponents.filter((c) =>
              c.type_id.endsWith("Transform2D"),
            );
            const others = visibleComponents.filter(
              (c) => !c.type_id.endsWith("Transform2D"),
            );
            // TASK-486: components are singleton per type_id on an
            // entity (the processor enforces it typed). A legacy
            // document can still carry duplicates: those cards render
            // (TASK-451) but edits are blocked here with a diagnostic
            // — the type-only order cannot say which copy a commit
            // targets — until the user removes extra copies explicitly
            // (each remove deletes the first remaining copy).
            const componentCounts = new Map<string, number>();
            for (const c of componentsToRender) {
              componentCounts.set(
                c.type_id,
                (componentCounts.get(c.type_id) ?? 0) + 1,
              );
            }
            const duplicateTypes = [...componentCounts.entries()].filter(
              ([, count]) => count > 1,
            );
            const guardDuplicateCommit = (typeId: string): boolean => {
              const count = componentCounts.get(typeId) ?? 0;
              if (count <= 1) return false;
              addToast(
                `Cannot edit ${typeId}: this entity has ${count} copies and components are singleton per type. Remove the extra copies first (each remove deletes the first copy).`,
                "error",
              );
              return true;
            };
            // Helper to extract per-component override status from the
            // flat "typeId:fieldName" map that fieldOverrideStatusMap uses.
            const buildFieldStatus = (
              typeId: string,
            ): Record<string, ComponentOverrideStatus> | undefined => {
              if (!isInstanceEntity) return undefined;
              const result: Record<string, ComponentOverrideStatus> = {};
              for (const [key, entry] of Object.entries(
                fieldOverrideStatusMap,
              )) {
                const [tid, fieldName] = key.split(":");
                if (tid === typeId) result[fieldName] = entry.status;
              }
              return Object.keys(result).length > 0 ? result : undefined;
            };
            // TASK-31 AC1: origin (instance asset_ref) + effective value
            // (resolved component) + source asset value per top-level field.
            const buildFieldDetail = (
              typeId: string,
            ): Record<string, FieldOverrideDetail> | undefined => {
              if (!isInstanceEntity || !selectedInstance) return undefined;
              const effectiveComp = componentsToRender.find(
                (c) => c.type_id === typeId,
              );
              const sourceComp = sourceEntity?.components.find(
                (c) => c.type_id === typeId,
              );
              const result: Record<string, FieldOverrideDetail> = {};
              for (const [key] of Object.entries(fieldOverrideStatusMap)) {
                const [tid, topField] = key.split(":");
                if (tid !== typeId) continue;
                const sourceRaw = sourceComp?.values[topField];
                result[topField] = {
                  origin: selectedInstance.asset_ref,
                  effectiveValue: JSON.stringify(
                    effectiveComp?.values[topField] ?? null,
                  ),
                  ...(sourceRaw !== undefined
                    ? { sourceValue: JSON.stringify(sourceRaw) }
                    : {}),
                };
              }
              return Object.keys(result).length > 0 ? result : undefined;
            };
            return (
              <>
                {/* TASK-486: legacy duplicates diagnostic. The
                    document is shown untouched; reconciliation is the
                    explicit per-copy remove on each card. */}
                {duplicateTypes.length > 0 && (
                  <div
                    className="duplicate-components-diagnostic"
                    data-testid="duplicate-components-diagnostic"
                    role="alert"
                  >
                    Duplicate components (singleton per type):{" "}
                    {duplicateTypes
                      .map(([typeId, count]) => `${typeId} ×${count}`)
                      .join(", ")}
                    . Editing is blocked until the extra copies are removed —
                    each remove deletes the first copy, and nothing is deleted
                    automatically.
                  </div>
                )}
                {/* TASK-361: Components right after Identity, with the
                    Add Component action at the top of the section, so
                    identity + Add stay visible without scrolling the
                    panel at short viewports (950px audit friction).
                    Core placement follows below. */}
                <InspectorSection
                  id="components"
                  title="Components"
                  defaultCollapsed={false}
                  badge={others.length > 0 ? others.length : undefined}
                >
                  <AddComponentButton
                    key={schemaRefreshKey}
                    entityId={entity.id}
                    onAdd={(typeId) => {
                      // TASK-486: singleton per type — the processor
                      // rejects a duplicate high typed; surface it here
                      // too instead of dispatching a doomed order.
                      if ((componentCounts.get(typeId) ?? 0) >= 1) {
                        addToast(
                          `Cannot add ${typeId}: this entity already has one and components are singleton per type.`,
                          "error",
                        );
                        return;
                      }
                      onAddComponent(entity.id, typeId);
                    }}
                  />
                  <input
                    type="search"
                    className="panel-search"
                    data-testid="inspector-search"
                    placeholder="Search components…"
                    aria-label="Search components"
                    value={componentQuery}
                    onChange={(event) => setComponentQuery(event.target.value)}
                  />
                  {others.length === 0 && visibleComponents.length === 0 && (
                    <div
                      className="panel-empty"
                      data-testid={
                        componentsToRender.length === 0
                          ? "entity-no-components"
                          : undefined
                      }
                      role={
                        componentsToRender.length === 0 ? "status" : undefined
                      }
                    >
                      {componentsToRender.length === 0
                        ? "No components yet — this entity is not drawn on the canvas until a visible component is added below."
                        : "No matching components"}
                    </div>
                  )}
                  {others.map((c) => (
                    <ComponentCard
                      key={componentRenderKey.get(c) ?? c.type_id}
                      component={c}
                      entityId={entity.id}
                      onCommit={(fieldPath, value) => {
                        // TASK-486: duplicated type on a legacy document
                        // — block with diagnostic instead of editing the
                        // first copy find-first (processor also rejects).
                        if (guardDuplicateCommit(c.type_id)) return;
                        onSetField(entity.id, c.type_id, fieldPath, value);
                      }}
                      onRemove={() => onRemoveComponent(entity.id, c.type_id)}
                      fieldOverrideStatus={buildFieldStatus(c.type_id)}
                      fieldOverrideDetail={buildFieldDetail(c.type_id)}
                      onRevertField={
                        isInstanceEntity
                          ? (fieldPath) =>
                              handleRevertField(c.type_id, fieldPath)
                          : undefined
                      }
                      onJumpToSource={
                        onJumpToSource
                          ? () => onJumpToSource(c.type_id)
                          : undefined
                      }
                      onEditSchema={
                        c.type_id.startsWith("editor.")
                          ? undefined
                          : () =>
                              setEditingSchemaFromEntity({
                                typeId: c.type_id,
                                entityId: entity.id,
                                entityName: entity.name,
                              })
                      }
                    />
                  ))}
                </InspectorSection>

                {/* Zone 3 — Core placement (Transform2D) */}
                {core.length > 0 && (
                  <InspectorSection
                    id="core"
                    title="Core"
                    defaultCollapsed={false}
                    badge={core.length}
                  >
                    {core.map((c) => (
                      <ComponentCard
                        key={componentRenderKey.get(c) ?? c.type_id}
                        component={c}
                        entityId={entity.id}
                        onCommit={(fieldPath, value) => {
                          // TASK-486: same duplicate guard as the
                          // Components section (core cards included).
                          if (guardDuplicateCommit(c.type_id)) return;
                          onSetField(entity.id, c.type_id, fieldPath, value);
                        }}
                        onRemove={() => onRemoveComponent(entity.id, c.type_id)}
                        fieldOverrideStatus={buildFieldStatus(c.type_id)}
                        fieldOverrideDetail={buildFieldDetail(c.type_id)}
                        onRevertField={
                          isInstanceEntity
                            ? (fieldPath) =>
                                handleRevertField(c.type_id, fieldPath)
                            : undefined
                        }
                        onJumpToSource={
                          onJumpToSource
                            ? () => onJumpToSource(c.type_id)
                            : undefined
                        }
                        onEditSchema={
                          c.type_id.startsWith("editor.")
                            ? undefined
                            : () =>
                                setEditingSchemaFromEntity({
                                  typeId: c.type_id,
                                  entityId: entity.id,
                                  entityName: entity.name,
                                })
                        }
                      />
                    ))}
                  </InspectorSection>
                )}
              </>
            );
          })()}

          {/* TASK-31 AC1: last-revert banner with Undo, outside the
              collapsible Overrides section so it stays visible. */}
          {lastReverted && (
            <div
              className="override-reverted-banner"
              data-testid="override-reverted-banner"
            >
              <span>Override reverted: {lastReverted.label}</span>
              <button
                type="button"
                className="override-revert-undo-btn"
                onClick={() => void handleUndoRevert()}
                data-testid="override-revert-undo"
              >
                Undo
              </button>
            </div>
          )}

          {/* Zone 4 — Overrides */}
          <InspectorSection
            id="overrides"
            title="Overrides"
            defaultCollapsed={true}
            badge={
              overrideCounts
                ? overrideCounts.active +
                    overrideCounts.stale +
                    overrideCounts.orphaned +
                    overrideCounts.conflict || undefined
                : undefined
            }
          >
            {/* Phase 6.6: Resync warning banner. */}
            {isInstanceEntity && showResyncWarning && (
              <div
                className="resync-warning-banner"
                data-testid="resync-warning-banner"
              >
                <span className="resync-warning-icon">⚠️</span>
                <span className="resync-warning-text">
                  {totalProblemCount} override
                  {totalProblemCount !== 1 ? "s" : ""} need review
                </span>
              </div>
            )}
            {/* Override counts summary */}
            {overrideCounts && (
              <div className="override-summary" data-testid="override-summary">
                <div className="override-counts">
                  {overrideCounts.active > 0 && (
                    <span
                      className="override-count active"
                      title="Active component overrides"
                    >
                      {overrideCounts.active} active
                    </span>
                  )}
                  {overrideCounts.stale > 0 && (
                    <span
                      className="override-count stale"
                      title="Component overrides on renamed/removed fields"
                    >
                      {overrideCounts.stale} stale
                    </span>
                  )}
                  {overrideCounts.orphaned > 0 && (
                    <span
                      className="override-count orphaned"
                      title="Orphaned component overrides — entity removed from asset"
                    >
                      {overrideCounts.orphaned} orphaned
                    </span>
                  )}
                  {overrideCounts.conflict > 0 && (
                    <span
                      className="override-count conflict"
                      title="Type conflict component overrides"
                    >
                      {overrideCounts.conflict} conflict
                    </span>
                  )}
                </div>
                {/* TASK-79 AC3: Rebind affordance for orphaned/stale
                    patches. try_rebind matches by exact target_local_id
                    in the current asset; on a hit the patch is upserted
                    as an active override. */}
                {rebindablePatches.length > 0 && (
                  <div
                    className="override-rebind-list"
                    data-testid="override-rebind-list"
                  >
                    {rebindablePatches.map((patch, i) => (
                      <div
                        key={`${patch.target_local_id}:${patch.component_type_id}:${patch.field_path.join(".")}:${i}`}
                        className="override-rebind-row"
                        data-testid={`override-rebind-row-${i}`}
                      >
                        <span className="override-rebind-label">
                          {patch.status ?? "orphaned"}: {patch.target_local_id}{" "}
                          · {patch.component_type_id}.
                          {patch.field_path.join(".")}
                        </span>
                        <button
                          type="button"
                          className="override-rebind-btn"
                          onClick={() => void handleRebindPatch(patch)}
                          data-testid={`rebind-override-${i}`}
                        >
                          Rebind
                        </button>
                      </div>
                    ))}
                  </div>
                )}
                {rebindNotice && (
                  <div
                    className="override-rebind-notice"
                    data-testid="override-rebind-notice"
                  >
                    {rebindNotice}
                  </div>
                )}
                {/* Resync reports for this instance */}
                {resyncReports.length > 0 && (
                  <div className="resync-reports">
                    <span className="resync-label">Resync:</span>
                    {resyncReports.map(([id, report]) => (
                      <span
                        key={id}
                        className="resync-report"
                        data-testid={`resync-${id}`}
                      >
                        {report.active}a {report.stale}s {report.orphaned}o{" "}
                        {report.conflict}c
                      </span>
                    ))}
                  </div>
                )}
                {/* Component override issues details */}
                {overrideIssues.length > 0 && (
                  <button
                    type="button"
                    className="override-issues-toggle"
                    onClick={() => setShowOverrideDetails(!showOverrideDetails)}
                  >
                    {overrideIssues.length} issue
                    {overrideIssues.length !== 1 ? "s" : ""}{" "}
                    {showOverrideDetails ? "▲" : "▼"}
                  </button>
                )}
                {showOverrideDetails && overrideIssues.length > 0 && (
                  <ul
                    className="override-issues-list"
                    data-testid="override-issues-list"
                  >
                    {overrideIssues.map((issue, i) => (
                      <li
                        key={i}
                        className={`override-issue override-issue-${issue.code}`}
                        data-testid={`override-issue-${i}`}
                      >
                        <code className="override-issue-code">
                          {issue.code}
                        </code>
                        <span className="override-issue-message">
                          {issue.message}
                        </span>
                        {/* TASK-31 AC1: origin + effective value + Revert
                            quick fix next to the conflicting field issue. */}
                        {selectedInstance && (
                          <span
                            className="override-issue-origin"
                            data-testid={`override-issue-origin-${i}`}
                          >
                            Origin: instance{" "}
                            {selectedInstance.instance_id.slice(0, 12)}… · asset{" "}
                            {selectedInstance.asset_ref}
                          </span>
                        )}
                        <span
                          className="override-issue-effective"
                          data-testid={`override-issue-effective-${i}`}
                        >
                          Effective: {issue.patch.component_type_id}.
                          {issue.patch.field_path.join(".")} ={" "}
                          {JSON.stringify(issue.patch.value)}
                        </span>
                        <button
                          type="button"
                          className="override-issue-revert-btn"
                          onClick={() => void handleRevertIssue(issue)}
                          data-testid={`override-issue-revert-${i}`}
                        >
                          Revert
                        </button>
                        {(issue.code === "missing_entity" ||
                          issue.code === "missing_component") && (
                          <button
                            type="button"
                            className="override-issue-rebind-btn"
                            onClick={() => void handleRebindPatch(issue.patch)}
                            data-testid={`override-issue-rebind-${i}`}
                          >
                            Rebind
                          </button>
                        )}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
          </InspectorSection>

          {/* Zone 5.5 — Logic Bindings (LogicInstance on Scene Instance) */}
          {isInstanceEntity && entity && (
            <LogicBindingSection
              instanceId={entity.id}
              bindings={logicBindings}
              readHealth={logicGraph.health}
              onOpenGraph={openGraphHandler}
              onBind={async (instanceId, recipeId, fieldOverrides) => {
                const bindingId = await logicGraph.bind(
                  instanceId,
                  recipeId,
                  fieldOverrides,
                );
                setLogicBindingMap((prev) => ({
                  ...prev,
                  [bindingId]: {
                    bindingId,
                    graphAssetId: recipeId,
                    graphPath: recipeId,
                    fieldOverrides: fieldOverrides ?? {},
                  },
                }));
                return bindingId;
              }}
              onUnbind={async (instanceId, bindingId) => {
                await logicGraph.unbind(instanceId, bindingId);
                setLogicBindingMap((prev) => {
                  const { [bindingId]: _removed, ...rest } = prev;
                  return rest;
                });
              }}
              onFieldOverride={async (bindingId, fieldPath, value) => {
                await logicGraph.setFieldOverride(bindingId, fieldPath, value);
                setLogicBindingMap((prev) => {
                  const entry = prev[bindingId];
                  if (!entry) return prev;
                  return {
                    ...prev,
                    [bindingId]: {
                      ...entry,
                      fieldOverrides: {
                        ...entry.fieldOverrides,
                        [fieldPath]: value,
                      },
                    },
                  };
                });
              }}
            />
          )}

          {/* TASK-73 — Logic Bindings for direct (authored) entities.
              TASK-485: writes go through ONE Batch dispatch on
              `editor.LogicBinding` via onSetLogicBinding (the
              component `spawn_entity` parses in preview, TASK-60,
              and the one persisted with the scene). Version must be
              the integer 1: the evaluator requires an exact version
              match and a float would parse as 0. Without Sprite2D
              the guided surface is not offered, but the section
              stays visible with an explanatory note instead of
              vanishing (AC3, mirroring the TASK-59 Animation note
              below). */}
          {!isInstanceEntity && entity && hasSprite2D && (
            <LogicBindingSection
              mode="direct"
              instanceId={entity.id}
              bindings={directLogicBindings}
              readHealth={logicGraph.health}
              onOpenGraph={openGraphHandler}
              onBind={async (_entityId, recipeId) => {
                // TASK-485: ONE domain operation. The handler
                // dispatches a single Batch (asset_id + version
                // together, or remove+add when the component lacks
                // the keys) and confirms against that operation's
                // own result; a rejection throws here so the
                // section reports the honest failure and the
                // previous binding stays visible — no polling, no
                // compensating dispatches from this view.
                if (!onSetLogicBinding) {
                  throw new Error(
                    "logic binding dispatch unavailable: cannot change the binding",
                  );
                }
                await onSetLogicBinding(
                  entity.id,
                  recipeId,
                  (directBindingComponent?.values ?? null) as Record<
                    string,
                    unknown
                  > | null,
                );
                return "direct";
              }}
              onUnbind={async () => {
                if (!onRemoveLogicBinding) {
                  throw new Error(
                    "logic binding dispatch unavailable: cannot remove the binding",
                  );
                }
                await onRemoveLogicBinding(entity.id);
              }}
            />
          )}
          {!isInstanceEntity && entity && !hasSprite2D && (
            <InspectorSection
              id="logic-bindings"
              title="Logic Bindings"
              defaultCollapsed={false}
            >
              <div data-testid="logic-binding-no-sprite-note">
                Logic bindings on direct entities need an editor.Sprite2D
                component. Add a Sprite2D to this entity to bind a logic graph
                here.
              </div>
            </InspectorSection>
          )}

          {/* TASK-59 — Animation clip authoring for entities with a Sprite2D */}
          {entity &&
            (() => {
              const sprite = entity.components.find(
                (c) => c.type_id === "editor.Sprite2D",
              );
              if (!sprite) {
                return (
                  <InspectorSection
                    id="animation-clip"
                    title="Animation"
                    defaultCollapsed={false}
                  >
                    <div data-testid="animation-clip-no-sprite-note">
                      Animation clips need an editor.Sprite2D component. Add a
                      Sprite2D to this entity to create or bind a clip and its
                      markers.
                    </div>
                  </InspectorSection>
                );
              }
              return (
                <AnimationClipSection
                  entityId={entity.id}
                  spriteAsset={String(sprite.values?.asset ?? "")}
                  currentClip={String(sprite.values?.clip ?? "")}
                  clips={scene?.animation_clips ?? []}
                  disabled={isInstanceEntity}
                />
              );
            })()}

          {/* Zone 6 — AI Actions (zone 5 = Runtime Preview rendered separately below) */}
          <InspectorSection
            id="ai-actions"
            title="AI Actions"
            defaultCollapsed={true}
          >
            <div className="inspector-actions">
              <button
                type="button"
                className="new-schema-btn"
                onClick={() => setShowSchemaPanel(true)}
              >
                + New Schema
              </button>
              {/* Logic Workflow v2: Create from Recipe */}
              {onCreateFromRecipe && (
                <button
                  type="button"
                  className="create-from-recipe-btn"
                  onClick={onCreateFromRecipe}
                  data-testid="inspector-create-from-recipe-btn"
                >
                  Create from Recipe
                </button>
              )}
              {/* Logic Workflow v2: Inspect Runtime Logic State */}
              {onInspectRuntimeLogic && (
                <button
                  type="button"
                  className="inspect-runtime-logic-btn"
                  onClick={onInspectRuntimeLogic}
                  data-testid="inspector-inspect-runtime-logic-btn"
                >
                  Inspect Runtime Logic
                </button>
              )}
            </div>
          </InspectorSection>
        </>
      )}
      {/* v0.82 P2 (ADR-0025 F10): multi-edit view when >1 ids selected */}
      {scene && selectedIds && selectedIds.size > 1 && (
        <MultiInspector
          scene={scene}
          selectedIds={selectedIds}
          onSetFieldOnMultiple={onSetFieldOnMultiple}
        />
      )}
      {!entity && (
        <div
          className="panel-empty panel-empty-cta"
          data-testid="inspector-empty-cta"
        >
          <div className="panel-empty-title">No entity selected</div>
          <div className="panel-empty-subtitle">
            Click an entity in the Hierarchy to inspect it
          </div>
        </div>
      )}
      {showSchemaPanel && (
        <SchemaAuthoringPanel
          mode="create"
          onClose={() => setShowSchemaPanel(false)}
          onSaved={() => {
            setShowSchemaPanel(false);
            setSchemaRefreshKey((k) => k + 1);
          }}
        />
      )}
      {/* TASK-784 (AC1): schema opened from a component card. The
          panel loads the schema by type_id; closing/saving clears
          only this context and the same entity stays selected. */}
      {editingSchemaFromEntity && (
        <SchemaAuthoringPanel
          mode="edit"
          initial={
            { type_id: editingSchemaFromEntity.typeId } as ComponentSchema
          }
          affectedInstances={editingSchemaInstances}
          openedFromEntityLabel={`${editingSchemaFromEntity.entityName} (${editingSchemaFromEntity.entityId})`}
          onClose={() => setEditingSchemaFromEntity(null)}
          onSaved={() => {
            setEditingSchemaFromEntity(null);
            setSchemaRefreshKey((k) => k + 1);
          }}
        />
      )}
      {/* Scene Instances Section (PR3) */}
      {showInstanceList && (
        <div className="instance-list" data-testid="instance-list">
          <h3>Scene Instances</h3>
          {instanceList.length === 0 ? (
            <div className="panel-empty">No instances</div>
          ) : (
            instanceList.map((inst) => (
              <InstanceRow
                key={inst.instance_id}
                instance={inst}
                onRemove={() => handleRemoveInstance(inst.instance_id)}
                onReplace={() => handleReplaceInstance(inst.instance_id)}
                assetEntries={assetEntries}
                onAttachLogic={
                  onAttachLogic
                    ? (id) => onAttachLogic(inst.instance_id)
                    : undefined
                }
                onOpenDefinition={onOpenDefinition}
              />
            ))
          )}
        </div>
      )}

      {/* TASK-361: Runtime Preview diagnostics (metrics, LOGIC STATE,
          PROJECTED INSTANCES) stay last in the panel and expanded:
          runtime-preview-v2 consumers require them always visible.
          They no longer sit between the user and Add Component. */}
      <div className="preview-tab-section" data-testid="preview-tab-section">
        <RuntimePreviewInspector onJumpToSource={onJumpToSource} />
      </div>
    </div>
  );
}
