import { useRef, useState } from "react";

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

interface FieldProps {
  fieldPath: string;
  value: any;
  onCommit: (newValue: any) => void;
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
}: FieldProps) {
  // Vec2 (translation, scale)
  if (isVec2Like(value)) {
    return (
      <Vec2Editor fieldPath={fieldPath} value={value} onCommit={onCommit} />
    );
  }
  // Color (color object)
  if (isColorLike(value)) {
    return (
      <ColorEditor fieldPath={fieldPath} value={value} onCommit={onCommit} />
    );
  }
  // Anchor
  if (typeof value === "string" && ANCHOR_VALUES.includes(value)) {
    return (
      <AnchorEditor fieldPath={fieldPath} value={value} onCommit={onCommit} />
    );
  }
  // Number
  if (typeof value === "number") {
    return (
      <NumberEditor fieldPath={fieldPath} value={value} onCommit={onCommit} />
    );
  }
  // Boolean
  if (typeof value === "boolean") {
    return (
      <BoolEditor fieldPath={fieldPath} value={value} onCommit={onCommit} />
    );
  }
  // String
  if (typeof value === "string") {
    return (
      <StringEditor fieldPath={fieldPath} value={value} onCommit={onCommit} />
    );
  }
  // Fallback: JSON textarea
  return <JsonEditor fieldPath={fieldPath} value={value} onCommit={onCommit} />;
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

function Vec2Editor({ fieldPath, value, onCommit }: FieldProps) {
  const [x, setX] = useState(value.x);
  const [y, setY] = useState(value.y);
  // TASK-92: last value this editor committed. A blur that leaves the
  // value untouched (e.g. clicking the Edit menu after Tab committed
  // x and focus landed on y) must not log a redundant operation:
  // menu Undo would spend itself reverting that ghost entry.
  const lastCommitted = useRef({ x: value.x, y: value.y });
  const commitIfChanged = () => {
    if (x === lastCommitted.current.x && y === lastCommitted.current.y) {
      return;
    }
    lastCommitted.current = { x, y };
    onCommit({ x, y });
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
          aria-label={`${fieldPath} x`}
          data-testid={`field-${fieldPath}-x`}
        />
        <input
          type="number"
          step="any"
          value={y}
          onChange={(e) => setY(Number(e.target.value))}
          onBlur={commitIfChanged}
          aria-label={`${fieldPath} y`}
          data-testid={`field-${fieldPath}-y`}
        />
      </div>
    </div>
  );
}

function ColorEditor({ fieldPath, value, onCommit }: FieldProps) {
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
          title="A"
          aria-label={`${fieldPath} a`}
        />
      </div>
    </div>
  );
}

function AnchorEditor({ fieldPath, value, onCommit }: FieldProps) {
  return (
    <div className="field" data-testid={`field-${fieldPath}`}>
      <span className="field-label">{fieldPath}</span>
      <select
        value={value}
        onChange={(e) => onCommit(e.target.value)}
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

function NumberEditor({ fieldPath, value, onCommit }: FieldProps) {
  const [local, setLocal] = useState(value);
  // TASK-92 ghost-commit guard, same as Vec2Editor.
  const lastCommitted = useRef(value);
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
        aria-label={fieldPath}
      />
    </div>
  );
}

function BoolEditor({ fieldPath, value, onCommit }: FieldProps) {
  return (
    <div className="field" data-testid={`field-${fieldPath}`}>
      <span className="field-label">{fieldPath}</span>
      <input
        type="checkbox"
        checked={value}
        onChange={(e) => onCommit(e.target.checked)}
        aria-label={fieldPath}
      />
    </div>
  );
}

function StringEditor({ fieldPath, value, onCommit }: FieldProps) {
  const [local, setLocal] = useState(value);
  // TASK-92 ghost-commit guard, same as Vec2Editor.
  const lastCommitted = useRef(value);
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
        aria-label={fieldPath}
      />
    </div>
  );
}

function JsonEditor({ fieldPath, value, onCommit }: FieldProps) {
  const [local, setLocal] = useState(JSON.stringify(value));
  const [error, setError] = useState<string | null>(null);
  // TASK-92 ghost-commit guard, same as Vec2Editor (compares the
  // parsed draft against the last committed value).
  const lastCommitted = useRef(value);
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
