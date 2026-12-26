import { useEffect, useRef } from "react";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";
import { SAMPLES, type SampleId } from "../services/sampleLoader";

interface Props {
  /** TASK-542: enter the existing save flow (naming modal). */
  onSaveCurrent: () => void;
  /** TASK-542: open a bundled example through the guarded sample route. */
  onOpenSample: (id: SampleId) => void;
  onCancel: () => void;
}

/**
 * TASK-542: empty state shown when Load runs before anything was
 * ever saved (UX audit /tmp/ux-audit-1 shot 67: the raw
 * `project.json not found` error toast left no way forward).
 * "Nothing saved yet" is the expected first-run state, distinct
 * from a corrupt/unreadable saved project (which stays an error
 * toast with its cause). Every action here is executable from
 * this dialog: save the current scene through the existing
 * naming modal, or open one of the bundled examples through the
 * same guarded route the File menu uses (TASK-538). Load itself
 * only reads OPFS, so no file picker is promised or invented.
 */
export default function NoSavedProjectDialog({
  onSaveCurrent,
  onOpenSample,
  onCancel,
}: Props) {
  // Same modal keyboard contract as UnsavedChangesDialog
  // (TASK-42): Escape cancels, Tab trapped, focus restored to the
  // opener on close. Initial focus lands on the primary next
  // action (save the current scene) — the recommended first-run
  // step — rather than Cancel.
  const { ref: overlayRef, onKeyDown: handleKeyDown } =
    useDialogKeyboard(onCancel);
  const saveRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    saveRef.current?.focus();
  }, []);

  return (
    <div
      ref={overlayRef}
      className="dialog-overlay"
      data-testid="no-saved-project-dialog"
      onKeyDown={handleKeyDown}
    >
      <div
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="no-saved-project-title"
      >
        <h3 id="no-saved-project-title">No hay proyecto guardado todavía</h3>
        <p>
          Todavía no has guardado ningún proyecto en este navegador, así que no
          hay nada que cargar. Guarda la escena actual para crear tu primer
          proyecto, o abre un ejemplo para empezar.
        </p>
        <div className="dialog-actions">
          <button
            ref={saveRef}
            className="primary"
            data-testid="no-saved-project-save-btn"
            onClick={onSaveCurrent}
          >
            Guardar la escena actual
          </button>
          {Object.values(SAMPLES).map((sample) => (
            <button
              key={sample.id}
              data-testid={`no-saved-project-sample-${sample.id}-btn`}
              onClick={() => onOpenSample(sample.id)}
            >
              Abrir ejemplo: {sample.label}
            </button>
          ))}
          <button data-testid="no-saved-project-cancel-btn" onClick={onCancel}>
            Cancelar
          </button>
        </div>
      </div>
    </div>
  );
}
