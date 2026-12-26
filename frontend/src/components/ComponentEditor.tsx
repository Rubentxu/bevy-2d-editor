import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { focusEntityRow, useEscapeFocusRestore } from "./entityFocus";
import {
  clampColorChannel,
  isEmptyEntityName,
  isValidScaleAxis,
  parseDraftNumber,
} from "./fieldValidation";

/**
 * TASK-540: validation messages sit on their own wrapped line under
 * the inputs (flexBasis 100% inside the wrapping .field row) so they
 * stay readable and never cover the field they describe.
 */
const FIELD_ERROR_STYLE = {
  flexBasis: "100%",
  color: "var(--color-error-text)",
} as const;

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
  // TASK-540: drafts are the raw typed text, validated at commit.
  // Numeric drafts turned "abc"/cleared (value reads "") into a
  // silent 0 via Number(""); string drafts let commit distinguish
  // "typed 0" from "typed nothing valid" and keep the prior value.
  const [x, setX] = useState(String(value.x));
  const [y, setY] = useState(String(value.y));
  const [error, setError] = useState<{ axis: "x" | "y"; message: string } | null>(
    null,
  );
  const errorId = `field-${fieldPath}-error-msg`;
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
    // TASK-540: an incoming value equal to what we just committed is
    // our own echo — it must not clear a validation message shown by
    // that very commit (e.g. a clamped channel). Only a genuinely
    // external change (undo/redo to another value) clears it.
    const ownEcho =
      value.x === lastCommitted.current.x &&
      value.y === lastCommitted.current.y;
    if (value.x !== synced.x) {
      lastCommitted.current.x = value.x;
      setX(String(value.x));
    }
    if (value.y !== synced.y) {
      lastCommitted.current.y = value.y;
      setY(String(value.y));
    }
    if (!ownEcho) setError(null);
  }, [value.x, value.y]);
  const commitIfChanged = () => {
    // TASK-540: validate each axis at commit. A non-numeric draft or
    // a non-positive scale axis keeps the previously committed value
    // and explains inline; the other (valid) axis still commits.
    const prev = lastCommitted.current;
    const parsedX = parseDraftNumber(x);
    const parsedY = parseDraftNumber(y);
    let nextX = prev.x;
    let nextY = prev.y;
    let firstError: { axis: "x" | "y"; message: string } | null = null;
    if (parsedX === null) {
      setX(String(prev.x));
      firstError = {
        axis: "x",
        message: `${fieldPath} x must be a number; kept ${prev.x}.`,
      };
    } else if (fieldPath === "scale" && !isValidScaleAxis(parsedX)) {
      setX(String(prev.x));
      firstError = {
        axis: "x",
        message: `${fieldPath} x must be greater than 0; kept ${prev.x}.`,
      };
    } else {
      nextX = parsedX;
    }
    if (parsedY === null) {
      setY(String(prev.y));
      firstError ??= {
        axis: "y",
        message: `${fieldPath} y must be a number; kept ${prev.y}.`,
      };
    } else if (fieldPath === "scale" && !isValidScaleAxis(parsedY)) {
      setY(String(prev.y));
      firstError ??= {
        axis: "y",
        message: `${fieldPath} y must be greater than 0; kept ${prev.y}.`,
      };
    } else {
      nextY = parsedY;
    }
    if (firstError) setError(firstError);
    if (nextX === prev.x && nextY === prev.y) {
      return;
    }
    lastCommitted.current = { x: nextX, y: nextY };
    setX(String(nextX));
    setY(String(nextY));
    onCommit({ x: nextX, y: nextY });
  };
  // TASK-114: Escape cancels the draft and returns focus to the
  // invoker row instead of leaving the edit live (or dropping focus).
  const restoreFocus = useEscapeFocusRestore(entityId);
  const cancelEdit = () => {
    setX(String(lastCommitted.current.x));
    setY(String(lastCommitted.current.y));
    setError(null);
    restoreFocus();
  };
  return (
    <div
      className="field"
      style={error ? { flexWrap: "wrap" } : undefined}
      data-testid={`field-${fieldPath}`}
    >
      <span className="field-label">{fieldPath}</span>
      <div className="vec2-fields">
        <input
          type="number"
          step="any"
          value={x}
          onChange={(e) => {
            setX(e.target.value);
            if (error?.axis === "x") setError(null);
          }}
          onBlur={commitIfChanged}
          onKeyDown={(e) => {
            if (e.key === "Escape") cancelEdit();
            else commitOnEnterBlur(e);
          }}
          aria-label={`${fieldPath} x`}
          aria-invalid={error?.axis === "x" || undefined}
          aria-describedby={error?.axis === "x" ? errorId : undefined}
          data-testid={`field-${fieldPath}-x`}
        />
        <input
          type="number"
          step="any"
          value={y}
          onChange={(e) => {
            setY(e.target.value);
            if (error?.axis === "y") setError(null);
          }}
          onBlur={commitIfChanged}
          onKeyDown={(e) => {
            if (e.key === "Escape") cancelEdit();
            else commitOnEnterBlur(e);
          }}
          aria-label={`${fieldPath} y`}
          aria-invalid={error?.axis === "y" || undefined}
          aria-describedby={error?.axis === "y" ? errorId : undefined}
          data-testid={`field-${fieldPath}-y`}
        />
      </div>
      {error && (
        <span
          role="alert"
          className="field-error"
          style={FIELD_ERROR_STYLE}
          id={errorId}
          data-testid={`field-${fieldPath}-error`}
        >
          {error.message}
        </span>
      )}
    </div>
  );
}

function ColorEditor({ fieldPath, value, onCommit, entityId }: FieldProps) {
  // TASK-540: raw-text drafts + commit-time validation (see Vec2Editor).
  const [r, setR] = useState(String(value.r));
  const [g, setG] = useState(String(value.g));
  const [b, setB] = useState(String(value.b));
  const [a, setA] = useState(String(value.a));
  const [error, setError] = useState<{
    channel: "r" | "g" | "b" | "a";
    message: string;
  } | null>(null);
  const errorId = `field-${fieldPath}-error-msg`;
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
    // TASK-540: own-commit echo must not clear the clamp message
    // shown by the commit that caused it (see Vec2Editor).
    const ownEcho =
      value.r === lastCommitted.current.r &&
      value.g === lastCommitted.current.g &&
      value.b === lastCommitted.current.b &&
      value.a === lastCommitted.current.a;
    if (value.r !== synced.r) {
      lastCommitted.current.r = value.r;
      setR(String(value.r));
    }
    if (value.g !== synced.g) {
      lastCommitted.current.g = value.g;
      setG(String(value.g));
    }
    if (value.b !== synced.b) {
      lastCommitted.current.b = value.b;
      setB(String(value.b));
    }
    if (value.a !== synced.a) {
      lastCommitted.current.a = value.a;
      setA(String(value.a));
    }
    if (!ownEcho) setError(null);
  }, [value.r, value.g, value.b, value.a]);
  const commitIfChanged = () => {
    // TASK-540: non-numeric channels keep the prior value with an
    // inline message; numeric channels outside the declared [0, 1]
    // range clamp to the bound and say so (min/max attributes alone
    // were ignored on blur commits, e.g. r=5).
    const prev = lastCommitted.current;
    const drafts = { r, g, b, a };
    const setters = { r: setR, g: setG, b: setB, a: setA };
    const next = { ...prev };
    let firstError: { channel: "r" | "g" | "b" | "a"; message: string } | null =
      null;
    (Object.keys(drafts) as Array<"r" | "g" | "b" | "a">).forEach((ch) => {
      const parsed = parseDraftNumber(drafts[ch]);
      if (parsed === null) {
        setters[ch](String(prev[ch]));
        firstError ??= {
          channel: ch,
          message: `${fieldPath} ${ch} must be a number; kept ${prev[ch]}.`,
        };
        return;
      }
      const clamped = clampColorChannel(parsed);
      next[ch] = clamped;
      if (clamped !== parsed) {
        firstError ??= {
          channel: ch,
          message: `${fieldPath} ${ch} clamped to ${clamped} (range 0-1).`,
        };
      }
    });
    if (firstError) setError(firstError);
    if (
      next.r === prev.r &&
      next.g === prev.g &&
      next.b === prev.b &&
      next.a === prev.a
    ) {
      return;
    }
    lastCommitted.current = next;
    setR(String(next.r));
    setG(String(next.g));
    setB(String(next.b));
    setA(String(next.a));
    onCommit(next);
  };
  // TASK-114: Escape cancels the draft back to the invoker row.
  const restoreFocus = useEscapeFocusRestore(entityId);
  const cancelEdit = () => {
    setR(String(lastCommitted.current.r));
    setG(String(lastCommitted.current.g));
    setB(String(lastCommitted.current.b));
    setA(String(lastCommitted.current.a));
    setError(null);
    restoreFocus();
  };
  const onEscapeKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "Escape") cancelEdit();
    else commitOnEnterBlur(e);
  };
  return (
    <div
      className="field"
      style={error ? { flexWrap: "wrap" } : undefined}
      data-testid={`field-${fieldPath}`}
    >
      <span className="field-label">{fieldPath}</span>
      <div className="color-fields">
        <input
          type="number"
          step="any"
          min="0"
          max="1"
          value={r}
          onChange={(e) => {
            setR(e.target.value);
            if (error?.channel === "r") setError(null);
          }}
          onBlur={commitIfChanged}
          onKeyDown={onEscapeKey}
          title="R"
          aria-label={`${fieldPath} r`}
          aria-invalid={error?.channel === "r" || undefined}
          aria-describedby={error?.channel === "r" ? errorId : undefined}
          data-testid={`field-${fieldPath}-r`}
        />
        <input
          type="number"
          step="any"
          min="0"
          max="1"
          value={g}
          onChange={(e) => {
            setG(e.target.value);
            if (error?.channel === "g") setError(null);
          }}
          onBlur={commitIfChanged}
          onKeyDown={onEscapeKey}
          title="G"
          aria-label={`${fieldPath} g`}
          aria-invalid={error?.channel === "g" || undefined}
          aria-describedby={error?.channel === "g" ? errorId : undefined}
          data-testid={`field-${fieldPath}-g`}
        />
        <input
          type="number"
          step="any"
          min="0"
          max="1"
          value={b}
          onChange={(e) => {
            setB(e.target.value);
            if (error?.channel === "b") setError(null);
          }}
          onBlur={commitIfChanged}
          onKeyDown={onEscapeKey}
          title="B"
          aria-label={`${fieldPath} b`}
          aria-invalid={error?.channel === "b" || undefined}
          aria-describedby={error?.channel === "b" ? errorId : undefined}
          data-testid={`field-${fieldPath}-b`}
        />
        <input
          type="number"
          step="any"
          min="0"
          max="1"
          value={a}
          onChange={(e) => {
            setA(e.target.value);
            if (error?.channel === "a") setError(null);
          }}
          onBlur={commitIfChanged}
          onKeyDown={onEscapeKey}
          title="A"
          aria-label={`${fieldPath} a`}
          aria-invalid={error?.channel === "a" || undefined}
          aria-describedby={error?.channel === "a" ? errorId : undefined}
          data-testid={`field-${fieldPath}-a`}
        />
      </div>
      {error && (
        <span
          role="alert"
          className="field-error"
          style={FIELD_ERROR_STYLE}
          id={errorId}
          data-testid={`field-${fieldPath}-error`}
        >
          {error.message}
        </span>
      )}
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
  // TASK-540: raw-text draft + commit-time validation (see Vec2Editor).
  // No range is enforced here: none is declared for plain number
  // fields, and TASK-540 forbids inventing limits.
  const [local, setLocal] = useState(String(value));
  const [error, setError] = useState<string | null>(null);
  const errorId = `field-${fieldPath}-error-msg`;
  // TASK-92 ghost-commit guard, same as Vec2Editor.
  const lastCommitted = useRef(value);
  // TASK-363: sync external changes (undo/redo) into the draft.
  const syncedValue = useRef(value);
  useEffect(() => {
    if (value === syncedValue.current) return;
    syncedValue.current = value;
    lastCommitted.current = value;
    setLocal(String(value));
    setError(null);
  }, [value]);
  const restoreFocus = useEscapeFocusRestore(entityId);
  const commitIfChanged = () => {
    const parsed = parseDraftNumber(local);
    if (parsed === null) {
      setLocal(String(lastCommitted.current));
      setError(
        `${fieldPath} must be a number; kept ${lastCommitted.current}.`,
      );
      return;
    }
    setLocal(String(parsed));
    if (parsed === lastCommitted.current) {
      return;
    }
    lastCommitted.current = parsed;
    onCommit(parsed);
  };
  return (
    <div
      className="field"
      style={error ? { flexWrap: "wrap" } : undefined}
      data-testid={`field-${fieldPath}`}
    >
      <span className="field-label">{fieldPath}</span>
      <input
        type="number"
        step="any"
        value={local}
        onChange={(e) => {
          setLocal(e.target.value);
          setError(null);
        }}
        onBlur={commitIfChanged}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            setLocal(String(lastCommitted.current));
            setError(null);
            restoreFocus();
          } else commitOnEnterBlur(e);
        }}
        aria-label={fieldPath}
        aria-invalid={error !== null || undefined}
        aria-describedby={error !== null ? errorId : undefined}
        data-testid={`field-${fieldPath}-input`}
      />
      {error && (
        <span
          role="alert"
          className="field-error"
          style={FIELD_ERROR_STYLE}
          id={errorId}
          data-testid={`field-${fieldPath}-error`}
        >
          {error}
        </span>
      )}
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
  // TASK-540 AC3: the `name` field is the entity name (editor.Name);
  // an empty commit reverts to the current name with an inline
  // message instead of diverging inspector vs hierarchy. Other
  // string fields keep accepting empty values unchanged.
  const [error, setError] = useState<string | null>(null);
  const errorId = `field-${fieldPath}-error-msg`;
  // TASK-92 ghost-commit guard, same as Vec2Editor.
  const lastCommitted = useRef(value);
  // TASK-363: sync external changes (undo/redo) into the draft.
  const syncedValue = useRef(value);
  useEffect(() => {
    if (value === syncedValue.current) return;
    syncedValue.current = value;
    lastCommitted.current = value;
    setLocal(value);
    setError(null);
  }, [value]);
  const restoreFocus = useEscapeFocusRestore(entityId);
  const commitIfChanged = () => {
    if (fieldPath === "name" && isEmptyEntityName(local)) {
      setLocal(lastCommitted.current);
      setError(
        `Entity name must not be empty; kept "${lastCommitted.current}".`,
      );
      return;
    }
    if (local === lastCommitted.current) {
      return;
    }
    lastCommitted.current = local;
    onCommit(local);
  };
  return (
    <div
      className="field"
      style={error ? { flexWrap: "wrap" } : undefined}
      data-testid={`field-${fieldPath}`}
    >
      <span className="field-label">{fieldPath}</span>
      <input
        type="text"
        value={local}
        onChange={(e) => {
          setLocal(e.target.value);
          setError(null);
        }}
        onBlur={commitIfChanged}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            setLocal(lastCommitted.current);
            setError(null);
            restoreFocus();
          } else commitOnEnterBlur(e);
        }}
        aria-label={fieldPath}
        aria-invalid={error !== null || undefined}
        aria-describedby={error !== null ? errorId : undefined}
      />
      {error && (
        <span
          role="alert"
          className="field-error"
          style={FIELD_ERROR_STYLE}
          id={errorId}
          data-testid={`field-${fieldPath}-error`}
        >
          {error}
        </span>
      )}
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
