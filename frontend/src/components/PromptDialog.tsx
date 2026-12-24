import { useEffect, useRef, useState } from "react";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";

interface Props {
  title: string;
  label: string;
  placeholder?: string;
  defaultValue?: string;
  onConfirm: (value: string) => void;
  onCancel: () => void;
  validator?: (value: string) => string | null;
}

/**
 * In-app replacement for window.prompt.
 * Enter submits, Escape cancels. Input auto-focuses on mount.
 * Shows inline validation error when validator returns a message.
 */
export default function PromptDialog({
  title,
  label,
  placeholder = "",
  defaultValue = "",
  onConfirm,
  onCancel,
  validator,
}: Props) {
  const [value, setValue] = useState(defaultValue);
  const [error, setError] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  const handleSubmit = (e?: React.FormEvent) => {
    e?.preventDefault();
    const trimmed = value.trim();
    if (!trimmed) {
      setError("Name cannot be empty.");
      return;
    }
    if (validator) {
      const msg = validator(trimmed);
      if (msg) {
        setError(msg);
        return;
      }
    }
    onConfirm(trimmed);
  };

  // Escape + focus trap on the overlay (TASK-42): previously Escape
  // only worked with focus in the input and Tab escaped the modal.
  const { ref: overlayRef, onKeyDown: handleKeyDown } =
    useDialogKeyboard(onCancel);

  const handleChange = (v: string) => {
    setValue(v);
    if (error) setError(null);
  };

  // TASK-143 (D137-I): with an empty value the disabled OK button
  // blocks implicit form submission, so Enter silently did nothing
  // and the validation message was unreachable. Intercept Enter on
  // empty input to surface the message; OK stays disabled while
  // empty and the non-empty path keeps the normal form submit.
  const handleInputKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
    if (value.trim()) return;
    e.preventDefault();
    setError("Name cannot be empty.");
  };

  return (
    <div
      ref={overlayRef}
      className="dialog-overlay"
      data-testid="prompt-dialog"
      onClick={(e) => {
        if (e.target === e.currentTarget) onCancel();
      }}
      onKeyDown={handleKeyDown}
    >
      <div
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="prompt-dialog-title"
      >
        <h3 id="prompt-dialog-title">{title}</h3>
        <form onSubmit={handleSubmit}>
          <label
            htmlFor="prompt-dialog-input"
            style={{
              display: "block",
              marginBottom: 6,
              fontSize: 12,
              color: "#a0aec0",
            }}
          >
            {label}
          </label>
          <input
            id="prompt-dialog-input"
            ref={inputRef}
            type="text"
            className="prompt-dialog-input"
            data-testid="prompt-dialog-input"
            placeholder={placeholder}
            value={value}
            onChange={(e) => handleChange(e.target.value)}
            onKeyDown={handleInputKeyDown}
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? "prompt-dialog-error" : undefined}
            style={{
              width: "100%",
              padding: "8px 10px",
              borderRadius: 4,
              border: error ? "1px solid #e53e3e" : "1px solid #4a5568",
              background: "#1a2744",
              color: "#e2e8f0",
              fontSize: 14,
              marginBottom: error ? 4 : 16,
            }}
          />
          {error && (
            <p
              id="prompt-dialog-error"
              role="alert"
              data-testid="prompt-dialog-error"
              style={{
                color: "#fc8181",
                fontSize: 12,
                marginBottom: 12,
                marginTop: 0,
              }}
            >
              {error}
            </p>
          )}
          <div className="dialog-actions">
            <button
              type="button"
              onClick={onCancel}
              data-testid="prompt-dialog-cancel-btn"
            >
              Cancel
            </button>
            <button
              type="submit"
              className="primary"
              data-testid="prompt-dialog-confirm-btn"
              disabled={!value.trim()}
              title={!value.trim() ? "Type a value first" : undefined}
            >
              OK
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
