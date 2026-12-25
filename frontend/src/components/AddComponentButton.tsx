import { useEffect, useLayoutEffect, useState, useRef } from "react";
import SchemaAuthoringPanel, { ComponentSchema } from "./SchemaAuthoringPanel";
import {
  bridge,
  bridgeReady,
  callBridge,
  callBridgeSync,
} from "../services/bridge-call";
import { useToastsOptional } from "../hooks/useToasts";

// TASK-84 (TASK-70 pattern): schema-load failures surface via the shared
// toast queue instead of console-only catches.
function operationErrorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

// TASK-358: one-line user-language purpose per builtin schema, shown
// under the type id so the menu reads as choices ("draws", "moves",
// "names"…) instead of bare catalog names. User-defined schemas get
// the generic fallback — their meaning lives in their own fields.
const SCHEMA_DESCRIPTIONS: Record<string, string> = {
  "editor.Sprite2D":
    "Draws the entity on the canvas as an image — a white quad until you assign one.",
  "editor.Transform2D": "Moves, rotates and scales the entity on the canvas.",
  "editor.Name": "Sets the entity's display name.",
  "editor.Visible": "Shows or hides the entity in the editor.",
  "editor.Locked":
    "Marks the entity as locked so it isn't changed by accident.",
  "editor.LogicBinding":
    "Connects the entity to a logic graph that drives its behaviour.",
};
const SCHEMA_DESCRIPTION_FALLBACK =
  "A component you defined — its fields come from its schema.";

// TASK-358: what draws/moves comes first; everything else follows
// alphabetically. Nothing is hidden — the full catalog stays
// reachable by scrolling or searching.
const PRIORITY_SCHEMAS = ["editor.Sprite2D", "editor.Transform2D"];

function sortSchemas(list: string[]): string[] {
  const rank = (s: string) => {
    const i = PRIORITY_SCHEMAS.indexOf(s);
    return i === -1 ? PRIORITY_SCHEMAS.length : i;
  };
  return [...list].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
}

interface Props {
  entityId: string;
  onAdd: (typeId: string) => void;
}

/**
 * AddComponentButton: button + dropdown listing all schemas from combined_registry.
 * Selecting a schema dispatches an AddComponent command with empty values;
 * the backend materializes the schema-declared defaults (TASK-78), so the
 * new card renders its editable fields.
 */
export default function AddComponentButton({ entityId, onAdd }: Props) {
  const { addToast } = useToastsOptional();
  const [open, setOpen] = useState(false);
  const [schemas, setSchemas] = useState<string[]>([]);
  const [schemasError, setSchemasError] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [focusIdx, setFocusIdx] = useState(0);
  const [editingSchema, setEditingSchema] = useState<string | null>(null);
  const [editInitialData, setEditInitialData] = useState<
    ComponentSchema | undefined
  >();
  // Store last saved schema data so edit mode can use it without re-reading from OPFS
  const lastSavedSchemaRef = useRef<ComponentSchema | null>(null);
  // Keep a ref to the dropdown list DOM node so we can focus items by index
  const listRef = useRef<HTMLDivElement>(null);
  // TASK-132 (D7): measured fixed placement for the dropdown. The
  // old absolute `top: 100%` placement overflowed the viewport
  // (and was clipped by the scrolling inspector) when the button
  // sat in the lower half; we now flip up or clamp the height to
  // the available viewport space and let the list scroll inside.
  const containerRef = useRef<HTMLDivElement>(null);
  const dropdownRef = useRef<HTMLDivElement>(null);
  const [dropdownStyle, setDropdownStyle] = useState<React.CSSProperties>({});
  useLayoutEffect(() => {
    if (!open) return;
    const measure = () => {
      const el = containerRef.current;
      if (!el) return;
      const rect = el.getBoundingClientRect();
      const margin = 8;
      const desired = 344; // search row + up to 300px of list
      const gap = 4;
      const below = window.innerHeight - rect.bottom - gap - margin;
      const above = rect.top - gap - margin;
      const flipUp = below < desired && above > below;
      const avail = Math.max(80, flipUp ? above : below);
      const base: React.CSSProperties = {
        left: rect.left,
        width: rect.width,
        maxHeight: Math.min(desired, avail),
      };
      setDropdownStyle(
        flipUp
          ? { ...base, bottom: window.innerHeight - rect.top + gap }
          : { ...base, top: rect.bottom + gap },
      );
    };
    measure();
    const onScrollCapture = (event: Event) => {
      // Scrolling the dropdown's own list must not reposition it.
      if (
        event.target instanceof Node &&
        dropdownRef.current?.contains(event.target)
      ) {
        return;
      }
      measure();
    };
    window.addEventListener("resize", measure);
    document.addEventListener("scroll", onScrollCapture, true);
    return () => {
      window.removeEventListener("resize", measure);
      document.removeEventListener("scroll", onScrollCapture, true);
    };
  }, [open]);

  // Hito 4 Order 7: list of SceneComponent schemas (those whose schema kind is
  // SceneComponent). Used to render the 🧩 badge in the dropdown.
  const [sceneComponentSchemas, setSceneComponentSchemas] = useState<
    Set<string>
  >(new Set());

  // Hito 7 (scene-component-authoring-ux PR1): bump on every edit-mode entry
  // so the child SchemaAuthoringPanel sees a fresh catalog even if assets
  // were added/renamed since the dropdown opened.
  const [catalogRefreshTick, setCatalogRefreshTick] = useState(0);

  // Hito 4 Order 7: refresh both the schema list and the SceneComponent subset.
  const refreshSchemas = () => {
    if (typeof bridge()?.["list_schemas"] === "function") {
      try {
        const s = callBridgeSync<string[]>("list_schemas");
        setSchemas(sortSchemas(s));
        setSchemasError(null);
      } catch (e) {
        const cause = operationErrorText(e);
        setSchemasError(cause);
        addToast(`Could not load schemas: ${cause}`, "error");
      }
    }
    if (typeof bridge()?.["list_scene_component_schemas"] === "function") {
      try {
        const json = callBridgeSync<string>("list_scene_component_schemas");
        const arr = JSON.parse(json) as Array<{ type_id: string }>;
        setSceneComponentSchemas(new Set(arr.map((sc) => sc.type_id)));
      } catch (e) {
        addToast(
          `Could not load scene-component schemas: ${operationErrorText(e)}`,
          "error",
        );
      }
    }
  };

  useEffect(() => {
    // Fetch all schemas via window-exposed bridge function
    const fetchSchemas = async () => {
      // Wait for the engine to be ready (resolves fast when already up).
      // Previously this was a fixed 5s sleep: it delayed every mount and
      // raced with the dropdown opening right after entity selection.
      try {
        await bridgeReady();
      } catch (e) {
        // Engine never became ready: explain the empty list instead of
        // leaving it blank without a cause.
        const cause = operationErrorText(e);
        setSchemasError(cause);
        addToast(`Could not load schemas: ${cause}`, "error");
        return;
      }
      if (typeof bridge()?.["list_schemas"] === "function") {
        try {
          const s = (await callBridge("list_schemas")) as string[];
          setSchemas(sortSchemas(s));
          setSchemasError(null);
        } catch (e) {
          const cause = operationErrorText(e);
          setSchemasError(cause);
          addToast(`Could not load schemas: ${cause}`, "error");
        }
      }
      // Hito 4 Order 7: also fetch SceneComponent subset
      if (typeof bridge()?.["list_scene_component_schemas"] === "function") {
        try {
          const json = (await callBridge(
            "list_scene_component_schemas",
          )) as string;
          const arr = JSON.parse(json) as Array<{ type_id: string }>;
          setSceneComponentSchemas(new Set(arr.map((sc) => sc.type_id)));
        } catch (e) {
          addToast(
            `Could not load scene-component schemas: ${operationErrorText(e)}`,
            "error",
          );
        }
      }
    };
    fetchSchemas();
  }, [entityId, addToast]);

  async function handleEditClick(e: React.MouseEvent, schemaId: string) {
    e.stopPropagation();
    if (typeof bridge()?.["is_builtin_type"] === "function") {
      try {
        if (await callBridge("is_builtin_type", schemaId)) {
          return; // Can't edit builtins
        }
      } catch (err) {
        addToast(
          `Could not open schema "${schemaId}": ${operationErrorText(err)}`,
          "error",
        );
        return;
      }
    }

    // Close the dropdown when entering edit mode: the edit panel overlays
    // the dropdown, and leaving it open would make the next .add-btn click
    // toggle it closed instead of opening it (schema-authoring test (c)).
    setOpen(false);

    // Hito 7 — refresh catalog on edit-mode entry so the picker shows the
    // latest scene assets (S1, spec change UX PR1 / task 2.5).
    setCatalogRefreshTick((t) => t + 1);

    // First check if we have the schema from a recent save
    if (
      lastSavedSchemaRef.current &&
      lastSavedSchemaRef.current.type_id === schemaId
    ) {
      setEditInitialData(lastSavedSchemaRef.current);
      setEditingSchema(schemaId);
      return;
    }

    // Load schema data from OPFS
    if (typeof bridge()?.["load_schema"] === "function") {
      try {
        const schemaJson = await callBridge("load_schema", schemaId);
        if (!schemaJson) {
          throw new Error(`empty schema returned for "${schemaId}"`);
        }
        const schema =
          typeof schemaJson === "string" ? JSON.parse(schemaJson) : schemaJson;
        setEditInitialData(schema);
        setEditingSchema(schemaId);
      } catch (e) {
        // TASK-84 AC4: a failed load must NOT open an editor seeded with
        // an invented empty schema — saving that could overwrite the
        // real schema. Surface the cause and stay out of edit mode.
        addToast(
          `Could not open schema "${schemaId}": ${operationErrorText(e)}`,
          "error",
        );
      }
    }
  }

  function handleEditSaved(schemaData?: ComponentSchema) {
    // Store the schema data so handleEditClick can use it directly
    if (schemaData) {
      lastSavedSchemaRef.current = schemaData;
    }
    setEditingSchema(null);
    setEditInitialData(undefined);
    // Hito 4 Order 7: refresh both regular and SceneComponent lists
    refreshSchemas();
  }

  // Filtered schemas based on search input
  const filteredSchemas = search.trim()
    ? schemas.filter((s) =>
        s.toLowerCase().includes(search.trim().toLowerCase()),
      )
    : schemas;

  const handleClose = () => {
    setOpen(false);
    setSearch("");
    setFocusIdx(0);
  };

  const handlePickSchema = (s: string) => {
    onAdd(s);
    handleClose();
  };

  const handleSearchKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      handleClose();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setFocusIdx((idx) =>
        filteredSchemas.length === 0 ? 0 : (idx + 1) % filteredSchemas.length,
      );
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setFocusIdx((idx) =>
        filteredSchemas.length === 0
          ? 0
          : (idx - 1 + filteredSchemas.length) % filteredSchemas.length,
      );
    } else if (e.key === "Enter") {
      e.preventDefault();
      const choice = filteredSchemas[focusIdx];
      if (choice) handlePickSchema(choice);
    }
  };

  return (
    <div
      ref={containerRef}
      className="add-component"
      data-testid={`add-component-${entityId}`}
    >
      <button
        className="add-btn"
        onClick={() => setOpen((o) => !o)}
        data-testid={`add-component-btn-${entityId}`}
      >
        + Add Component
      </button>
      {open && (
        <div
          ref={dropdownRef}
          className="dropdown"
          data-testid={`add-component-dropdown-${entityId}`}
          style={dropdownStyle}
        >
          <input
            type="search"
            className="add-component-search"
            data-testid={`add-component-search-${entityId}`}
            placeholder="Search schemas…"
            value={search}
            onChange={(e) => {
              setSearch(e.target.value);
              setFocusIdx(0);
            }}
            onKeyDown={handleSearchKeyDown}
            autoFocus
            aria-label="Search schemas"
          />
          <div ref={listRef} className="dropdown-list" role="listbox">
            {schemasError && (
              <div
                className="dropdown-item"
                role="alert"
                data-testid={`add-component-schemas-error-${entityId}`}
                style={{ color: "#b00020" }}
              >
                Could not load schemas: {schemasError}
              </div>
            )}
            {filteredSchemas.length === 0 && !schemasError && (
              <div className="dropdown-item" style={{ color: "#666" }}>
                {schemas.length === 0 ? "No schemas available" : "No matches"}
              </div>
            )}
            {filteredSchemas.length === 0 &&
              schemasError &&
              schemas.length > 0 && (
                <div className="dropdown-item" style={{ color: "#666" }}>
                  No matches
                </div>
              )}
            {filteredSchemas.map((s, idx) => {
              const isBuiltin =
                typeof bridge()?.["is_builtin_type"] === "function"
                  ? callBridgeSync<boolean>("is_builtin_type", s)
                  : false;
              const isFocused = idx === focusIdx;
              return (
                <div
                  key={s}
                  className={`dropdown-item${
                    isFocused ? " dropdown-item-focused" : ""
                  }`}
                  onClick={() => handlePickSchema(s)}
                  data-testid={`add-schema-${s}`}
                  role="option"
                  aria-selected={isFocused}
                  onMouseEnter={() => setFocusIdx(idx)}
                >
                  {/* Hito 4 Order 7: SceneComponent badge 🧩 */}
                  <span
                    style={{
                      display: "flex",
                      flexDirection: "column",
                      minWidth: 0,
                    }}
                  >
                    <span>
                      {sceneComponentSchemas.has(s) ? "🧩 " : "🔷 "}
                      {s}
                    </span>
                    {/* TASK-358: one-line purpose under the type id. */}
                    <span
                      data-testid={`add-schema-desc-${s}`}
                      style={{
                        fontSize: 11,
                        lineHeight: 1.35,
                        opacity: 0.75,
                        fontFamily: "system-ui, sans-serif",
                        whiteSpace: "normal",
                      }}
                    >
                      {SCHEMA_DESCRIPTIONS[s] ?? SCHEMA_DESCRIPTION_FALLBACK}
                    </span>
                  </span>
                  {!isBuiltin && (
                    <button
                      type="button"
                      className="edit-icon"
                      onClick={(e) => handleEditClick(e, s)}
                      title={`Edit ${s}`}
                      style={{
                        background: "none",
                        border: "none",
                        color: "#4a9eff",
                        cursor: "pointer",
                        padding: "2px 6px",
                        fontSize: "12px",
                        marginLeft: "auto",
                      }}
                    >
                      ✎
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}
      {editingSchema && (
        <SchemaAuthoringPanel
          // Hito 7 — re-mount the panel each time Edit is clicked so the
          // catalog is freshly fetched and stale bindings surface inline.
          key={`${editingSchema}:${catalogRefreshTick}`}
          mode="edit"
          initial={editInitialData}
          onClose={() => {
            setEditingSchema(null);
            setEditInitialData(undefined);
          }}
          onSaved={handleEditSaved}
        />
      )}
    </div>
  );
}
