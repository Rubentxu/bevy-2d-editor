/**
 * Typed WASM error conversion for the visual bridge (TASK-623, RS-02).
 *
 * This is the bridge's own data conversion only: it reads the
 * structured error object the Rust core already produces
 * (`error_object()` in editor-model, e.g.
 * `ProposalError::error_object`) and surfaces its fields verbatim.
 * It invents no codes and validates none — `code` is a Rust
 * `ErrorCode` wire string (`editor-model/src/error_code.rs`,
 * re-exported as `editor_protocol::ErrorCode`; the full vocabulary
 * is pinned by `crates/editor-protocol/wire-contract.json`).
 *
 * Fields read, by Rust producer:
 * - `code` / `message`: every service `error_object()` (TASK-336).
 * - `expected_revision` / `actual_revision`: a revision conflict
 *   (`ProposalError::RevisionConflict`); the golden `typed_error`
 *   in the wire contract carries both.
 * - `cause` / `recovery_required` / `divergent_resources`: a failed
 *   gallery rollback (`ProposalError::RecoveryRequired`, TASK-421);
 *   each divergent entry is a `GalleryRollbackFailure`
 *   `{index, target_path, error}`.
 *
 * Legacy plain-string throws keep `code: null` and the raw text as
 * `message`, identical to the pre-typed behaviour. This module
 * replaces the frontend's import of `src/sdk/errors` (the TS
 * authoring SDK, TASK-174): the CLI/version/transport machinery of
 * that package is not duplicated here.
 */

/** One resource left divergent by a failed gallery rollback (TASK-421). */
export interface DivergentResource {
  /** Producing consumer's op index for the divergent op. */
  index: number;
  /** Store target path left divergent. */
  targetPath: string;
  /** Compensation failure's cause for this resource. */
  error: string;
}

export interface TypedWasmError {
  /** Stable Rust `ErrorCode` wire string, or null for legacy/plain throws. */
  code: string | null;
  message: string;
  /** Expected base revision, when the Rust error carried one. */
  expectedRevision?: string;
  /** Actual revision at refusal; null when Rust reported none. */
  actualRevision?: string | null;
  /**
   * True when manual recovery is required (a gallery rollback itself
   * failed). Branch on this — never on `message` text, which keeps
   * the historical `RECOVERY REQUIRED` wording verbatim (TASK-421).
   */
  recoveryRequired?: boolean;
  /** Displayed cause of the original failure, when recovery is required. */
  cause?: string;
  /** Resources left divergent, when recovery is required. */
  divergentResources?: DivergentResource[];
}

/** Parse a thrown WASM error string into its typed form, if any. */
export function parseTypedWasmError(raw: string): TypedWasmError {
  try {
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed === "object" && parsed !== null) {
      const obj = parsed as {
        code?: unknown;
        message?: unknown;
        expected_revision?: unknown;
        actual_revision?: unknown;
        cause?: unknown;
        recovery_required?: unknown;
        divergent_resources?: unknown;
      };
      if (typeof obj.message === "string" && obj.message.length > 0) {
        const typed: TypedWasmError = {
          code: typeof obj.code === "string" ? obj.code : null,
          message: obj.message,
        };
        if (typeof obj.expected_revision === "string") {
          typed.expectedRevision = obj.expected_revision;
        }
        if (
          typeof obj.actual_revision === "string" ||
          obj.actual_revision === null
        ) {
          typed.actualRevision = obj.actual_revision;
        }
        if (obj.recovery_required === true) {
          typed.recoveryRequired = true;
          if (typeof obj.cause === "string") {
            typed.cause = obj.cause;
          }
          if (Array.isArray(obj.divergent_resources)) {
            typed.divergentResources = obj.divergent_resources.flatMap(
              (entry): DivergentResource[] => {
                if (typeof entry !== "object" || entry === null) return [];
                const resource = entry as {
                  index?: unknown;
                  target_path?: unknown;
                  error?: unknown;
                };
                if (
                  typeof resource.index !== "number" ||
                  typeof resource.target_path !== "string" ||
                  typeof resource.error !== "string"
                ) {
                  return [];
                }
                return [
                  {
                    index: resource.index,
                    targetPath: resource.target_path,
                    error: resource.error,
                  },
                ];
              },
            );
          }
        }
        return typed;
      }
    }
  } catch {
    // Not JSON: a legacy plain-string throw.
  }
  return { code: null, message: raw };
}
