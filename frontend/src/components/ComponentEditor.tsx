import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { focusEntityRow, useEscapeFocusRestore } from "./entityFocus";

const ANCHOR_VALUES = [
  "Center",
  "TopLeft",
  "TopRight",
  "BottomLeft",
  "BottomRight",
  "TopCenter",
  "BottomCenter",
  "CenterLeft",
  "CenterRight",
];

/**
 * TASK-154: Enter in an Inspector field commits exactly like leaving
 * the field (blur) — every blur-commit editor below routes Enter
 * through this helper, which blurs the input so the existing
 * `commitIfChanged` onBlur path runs unchanged. Propagation is
 * stopped first so the keypress can never reach a global shortcut
 * (Play etc.) behind the field.
 */
export function commitOnEnterBlur(e: KeyboardEvent<HTMLInputElement>): boolean {
  if (e.key !== "Enter") return false;
  e.preventDefault();
  e.stopPropagation();
  (e.target as HTMLInputElement).blur();
  return true;
}

interface FieldProps {
  fieldPath: string;
  value: any;
  onCommit: (newValue: any) => void;
  /**
   * TASK-114: inspected entity whose hierarchy row Escape-cancel
   * returns focus to. Optional: single-entity cards pass their
   * entityId; multi-edit homogeneous rows pass the primary selected
   * id. Without it Escape still reverts the draft in place.
   */
  entityId?: string;
}

/**
 * ComponentEditor: per-field-type widget.
 * - Vec2-like objects (with x/y): 2 number inputs
 * - Color-like objects (with r/g/b/a): 4 number inputs
 * - Anchor strings: dropdown
 * - Numbers: single number input
 * - Booleans: checkbox
 * - Strings: text input
 */
export default function ComponentEditor({
  fieldPath,
  value,
  onCommit,
  entityId,
}: FieldProps) {
  // Vec2 (translation, scale)
  if (isVec2Like(value)) {
    return (
      <Vec2Editor
        fieldPath={fieldPath}
        value={value}
        onCommit={onCommit}
        entityId={entityId}
      />
    );
  }
  // Color (color object)
  if (isColorLike(value)) {
    return (
      <ColorEditor
        fieldPath={fieldPath}
        value={value}
        onCommit={onCommit}
        entityId={entityId}
      />
    );
  }
  // Anchor
  if (typeof value === "string" && ANCHOR_VALUES.includes(value)) {
    return (
      <AnchorEditor
        fieldPath={fieldPath}
        value={value}
        onCommit={onCommit}
        entityId={entityId}
      />
    );
  }
  // Number
  if (typeof value === "number") {
    return (
      <NumberEditor
        fieldPath={fieldPath}
        value={value}
        onCommit={onCommit}
        entityId={entityId}
      />
    );
  }
  // Boolean
  if (typeof value === "boolean") {
    return (
      <BoolEditor
        fieldPath={fieldPath}
        value={value}
        onCommit={onCommit}
        entityId={entityId}
      />
    );
  }
  // String
  if (typeof value === "string") {
    return (
      <StringEditor
        fieldPath={fieldPath}
        value={value}
        onCommit={onCommit}
        entityId={entityId}
      />
    );
  }
  // Fallback: JSON textarea
  return (
    <JsonEditor
      fieldPath={fieldPath}
      value={value}
      onCommit={onCommit}
      entityId={entityId}
    />
  );
}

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

function isColorLike(v: any): boolean {
  return (
    v !== null &&
    typeof v === "object" &&
    !Array.isArray(v) &&
    typeof v.r === "number" &&
    typeof v.g === "number" &&
    typeof v.b === "number" &&
    typeof v.a === "number" &&
    Object.keys(v).length === 4
  );
}

function Vec2Editor({ fieldPath, value, onCommit, entityId }: FieldProps) {
  const [x, setX] = useState(value.x);
  const [y, setY] = useState(value.y);
  // TASK-92: last value this editor committed. A blur that leaves the
  // value untouched (e.g. clicking the Edit menu after Tab committed
  // x and focus landed on y) must not log a redundant operation:
  // menu Undo would spend itself reverting that ghost entry.
  const lastCommitted = useRef({ x: value.x, y: value.y });
  // TASK-363: sync external value changes (undo/redo reverting this
  // field while the entity stays selected) into the draft, per axis,
  // so an axis with an uncommitted draft keeps it. Own-commit echoes
  // arrive with the committed value and sync as a no-op.
  const syncedValue = useRef({ x: value.x, y: value.y });
  useEffect(() => {
    const synced = syncedValue.current;
    if (value.x === synced.x && value.y === synced.y) return;
    syncedValue.current = { x: value.x, y: value.y };
    if (value.x !== synced.x) {
      lastCommitted.current.x = value.x;
      setX(value.x);
    }
    if (value.y !== synced.y) {
      lastCommitted.current.y = value.y;
      setY(value.y);
    }
  }, [value.x, value.y]);
  const commitIfChanged = () => {
    if (x === lastCommitted.current.x && y === lastCommitted.current.y) {
      return;
    }
    lastCommitted.current = { x, y };
    onCommit({ x, y });
  };
  // TASK-114: Escape cancels the draft and returns focus to the
  // invoker row instead of leaving the edit live (or dropping focus).
  const restoreFocus = useEscapeFocusRestore(entityId);
  const cancelEdit = () => {
    setX(lastCommitted.current.x);
    setY(lastCommitted.current.y);
    restoreFocus();
  };
  return (
    <div className="field" data-testid={`field-${fieldPath}`}>
      <span className="field-label">{fieldPath}</span>
      <div className="vec2-fields">
        <input
          type="number"
          step="any"
          value={x}
          onChange={(e) => setX(Number(e.target.value))}
          onBlur={commitIfChanged}
          onKeyDown={(e) => {
            if (e.key === "Escape") cancelEdit();
            else commitOnEnterBlur(e);
          }}
          aria-label={`${fieldPath} x`}
          data-testid={`field-${fieldPath}-x`}
        />
        <input
          type="number"
          step="any"
          value={y}
          onChange={(e) => setY(Number(e.target.value))}
          onBlur={commitIfChanged}
          onKeyDown={(e) => {
            if (e.key === "Escape") cancelEdit();
            else commitOnEnterBlur(e);
          }}
          aria-label={`${fieldPath} y`}
          data-testid={`field-${fieldPath}-y`}
        />
      </div>
    </div>
  );
}

function ColorEditor({ fieldPath, value, onCommit, entityId }: FieldProps) {
  const [r, setR] = useState(value.r);
  const [g, setG] = useState(value.g);
  const [b, setB] = useState(value.b);
  const [a, setA] = useState(value.a);
  // TASK-92 ghost-commit guard, same as Vec2Editor.
  const lastCommitted = useRef({
    r: value.r,
    g: value.g,
    b: value.b,
    a: value.a,
  });
  // TASK-363: sync external value changes (undo/redo) per channel,
  // same as Vec2Editor.
  const syncedValue = useRef({
    r: value.r,
    g: value.g,
    b: value.b,
    a: value.a,
  });
  useEffect(() => {
    const synced = syncedValue.current;
    if (
      value.r === synced.r &&
      value.g === synced.g &&
      value.b === synced.b &&
      value.a === synced.a
    ) {
      return;
    }
    syncedValue.current = {
      r: value.r,
      g: value.g,
      b: value.b,
      a: value.a,
    };
    if (value.r !== synced.r) {
      lastCommitted.current.r = value.r;
      setR(value.r);
    }
    if (value.g !== synced.g) {
      lastCommitted.current.g = value.g;
      setG(value.g);
    }
    if (value.b !== synced.b) {
      lastCommitted.current.b = value.b;
      setB(value.b);
    }
    if (value.a !== synced.a) {
      lastCommitted.current.a = value.a;
      setA(value.a);
    }
  }, [value.r, value.g, value.b, value.a]);
  const commitIfChanged = () => {
    if (
      r === lastCommitted.current.r &&
      g === lastCommitted.current.g &&
      b === lastCommitted.current.b &&
      a === lastCommitted.current.a
    ) {
      return;
    }
    lastCommitted.current = { r, g, b, a };
    onCommit({ r, g, b, a });
  };
  // TASK-114: Escape cancels the draft back to the invoker row.
  const restoreFocus = useEscapeFocusRestore(entityId);
  const cancelEdit = () => {
    setR(lastCommitted.current.r);
    setG(lastCommitted.current.g);
    setB(lastCommitted.current.b);
    setA(lastCommitted.current.a);
    restoreFocus();
  };
  const onEscapeKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Escape") cancelEdit();
    else commitOnEnterBlur(e);
  };
  return (
    <div className="field" data-testid={`field-${fieldPath}`}>
      <span className="field-label">{fieldPath}</span>
      <div className="color-fields">
        <input
          type="number"
          step="any"
          min="0"
          max="1"
          value={r}
          onChange={(e) => setR(Number(e.target.value))}
          onBlur={commitIfChanged}
          onKeyDown={onEscapeKey}
          title="R"
          aria-label={`${fieldPath} r`}
        />
        <input
          type="number"
          step="any"
          min="0"
          max="1"
          value={g}
          onChange={(e) => setG(Number(e.target.value))}
          onBlur={commitIfChanged}
          onKeyDown={onEscapeKey}
          title="G"
          aria-label={`${fieldPath} g`}
        />
        <input
          type="number"
          step="any"
          min="0"
          max="1"
          value={b}
          onChange={(e) => setB(Number(e.target.value))}
          onBlur={commitIfChanged}
          onKeyDown={onEscapeKey}
          title="B"
          aria-label={`${fieldPath} b`}
        />
        <input
          type="number"
          step="any"
          min="0"
          max="1"
          value={a}
          onChange={(e) => setA(Number(e.target.value))}
          onBlur={commitIfChanged}
          onKeyDown={onEscapeKey}
          title="A"
          aria-label={`${fieldPath} a`}
        />
      </div>
    </div>
  );
}

function AnchorEditor({ fieldPath, value, onCommit, entityId }: FieldProps) {
  return (
    <div className="field" data-testid={`field-${fieldPath}`}>
      <span className="field-label">{fieldPath}</span>
      <select
        value={value}
        onChange={(e) => onCommit(e.target.value)}
        onKeyDown={(e) => {
          // TASK-114: Escape returns focus to the invoker row.
          if (e.key === "Escape") focusEntityRow(entityId);
        }}
        aria-label={fieldPath}
        data-testid={`field-${fieldPath}-select`}
      >
        {ANCHOR_VALUES.map((a) => (
          <option key={a} value={a}>
            {a}
          </option>
        ))}
      </select>
    </div>
  );
}

function NumberEditor({ fieldPath, value, onCommit, entityId }: FieldProps) {
  const [local, setLocal] = useState(value);
  // TASK-92 ghost-commit guard, same as Vec2Editor.
  const lastCommitted = useRef(value);
  // TASK-363: sync external changes (undo/redo) into the draft.
  const syncedValue = useRef(value);
  useEffect(() => {
    if (value === syncedValue.current) return;
    syncedValue.current = value;
    lastCommitted.current = value;
    setLocal(value);
  }, [value]);
  const restoreFocus = useEscapeFocusRestore(entityId);
  const commitIfChanged = () => {
    if (local === lastCommitted.current) {
      return;
    }
    lastCommitted.current = local;
    onCommit(local);
  };
  return (
    <div className="field" data-testid={`field-${fieldPath}`}>
      <span className="field-label">{fieldPath}</span>
      <input
        type="number"
        step="any"
        value={local}
        onChange={(e) => setLocal(Number(e.target.value))}
        onBlur={commitIfChanged}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            setLocal(lastCommitted.current);
            restoreFocus();
          } else commitOnEnterBlur(e);
        }}
        aria-label={fieldPath}
      />
    </div>
  );
}

function BoolEditor({ fieldPath, value, onCommit, entityId }: FieldProps) {
  return (
    <div className="field" data-testid={`field-${fieldPath}`}>
      <span className="field-label">{fieldPath}</span>
      <input
        type="checkbox"
        checked={value}
        onChange={(e) => onCommit(e.target.checked)}
        onKeyDown={(e) => {
          if (e.key === "Escape") focusEntityRow(entityId);
        }}
        aria-label={fieldPath}
      />
    </div>
  );
}

function StringEditor({ fieldPath, value, onCommit, entityId }: FieldProps) {
  const [local, setLocal] = useState(value);
  // TASK-92 ghost-commit guard, same as Vec2Editor.
  const lastCommitted = useRef(value);
  // TASK-363: sync external changes (undo/redo) into the draft.
  const syncedValue = useRef(value);
  useEffect(() => {
    if (value === syncedValue.current) return;
    syncedValue.current = value;
    lastCommitted.current = value;
    setLocal(value);
  }, [value]);
  const restoreFocus = useEscapeFocusRestore(entityId);
  const commitIfChanged = () => {
    if (local === lastCommitted.current) {
      return;
    }
    lastCommitted.current = local;
    onCommit(local);
  };
  return (
    <div className="field" data-testid={`field-${fieldPath}`}>
      <span className="field-label">{fieldPath}</span>
      <input
        type="text"
        value={local}
        onChange={(e) => setLocal(e.target.value)}
        onBlur={commitIfChanged}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            setLocal(lastCommitted.current);
            restoreFocus();
          } else commitOnEnterBlur(e);
        }}
        aria-label={fieldPath}
      />
    </div>
  );
}

function JsonEditor({ fieldPath, value, onCommit, entityId }: FieldProps) {
  const [local, setLocal] = useState(JSON.stringify(value));
  const [error, setError] = useState<string | null>(null);
  // TASK-92 ghost-commit guard, same as Vec2Editor (compares the
  // parsed draft against the last committed value).
  const lastCommitted = useRef(value);
  // TASK-363: sync external changes (undo/redo) into the draft.
  const syncedValue = useRef(value);
  useEffect(() => {
    if (JSON.stringify(value) === JSON.stringify(syncedValue.current)) {
      return;
    }
    syncedValue.current = value;
    lastCommitted.current = value;
    setLocal(JSON.stringify(value));
    setError(null);
  }, [value]);
  const restoreFocus = useEscapeFocusRestore(entityId);
  return (
    <div className="field" data-testid={`field-${fieldPath}`}>
      <span className="field-label">{fieldPath}</span>
      <input
        type="text"
        value={local}
        onChange={(e) => {
          setLocal(e.target.value);
          setError(null);
        }}
        onBlur={() => {
          try {
            const parsed = JSON.parse(local);
            if (
              JSON.stringify(parsed) === JSON.stringify(lastCommitted.current)
            ) {
              setError(null);
              return;
            }
            lastCommitted.current = parsed;
            onCommit(parsed);
            setError(null);
          } catch (e) {
            // TASK-84: invalid JSON must not be silently dropped — keep
            // the draft uncommitted and name the parse failure inline.
            setError(
              `Invalid JSON: ${e instanceof Error ? e.message : String(e)}`,
            );
          }
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            setLocal(JSON.stringify(lastCommitted.current));
            setError(null);
            restoreFocus();
          } else commitOnEnterBlur(e);
        }}
        aria-label={fieldPath}
        data-testid={`field-${fieldPath}-json-input`}
      />
      {error && (
        <span
          role="alert"
          className="field-error"
          data-testid={`field-${fieldPath}-json-error`}
        >
          {error}
        </span>
      )}
    </div>
  );
}
