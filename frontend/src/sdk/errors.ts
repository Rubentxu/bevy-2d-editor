/**
 * Discriminated SDK errors (TASK-174).
 *
 * The TASK-172 CLI reports failures as a JSON envelope on stderr with
 * a stable `code`, plus a dedicated exit code per failure class
 * (2 usage, 3 not_found, 4 already_exists/revision_conflict,
 * 5 invalid_input, 6 store_error). This module maps that wire
 * contract onto a discriminated union so authoring programs can
 * branch on `error.info.kind` with full type narrowing — the TS
 * counterpart of the Rust CLI's `CliError` enum. Client-side builder
 * validation failures reuse the same union (`invalid_input`), so one
 * error surface covers authoring and transport.
 */

export type SdkErrorKind =
  | "not_found"
  | "already_exists"
  | "revision_conflict"
  | "invalid_input"
  | "incompatible_kit"
  | "permission_denied"
  | "store_error"
  | "usage"
  | "transport"
  | "unexpected";

interface SdkErrorBase {
  kind: SdkErrorKind;
  message: string;
  /** CLI command that failed (`create`, `save`, …), when known. */
  command?: string;
  /** Exit code of the CLI process, when the failure came from it. */
  exitCode?: number;
}

export interface NotFoundError extends SdkErrorBase {
  kind: "not_found";
  path?: string;
}

export interface AlreadyExistsError extends SdkErrorBase {
  kind: "already_exists";
  path?: string;
}

export interface RevisionConflictError extends SdkErrorBase {
  kind: "revision_conflict";
  expectedRevision: string;
  actualRevision: string | null;
}

export interface InvalidInputError extends SdkErrorBase {
  kind: "invalid_input";
}

/** A kit manifest is incompatible with this host or its dependencies (TASK-182). */
export interface IncompatibleKitError extends SdkErrorBase {
  kind: "incompatible_kit";
}

/** A kit operation exceeded declared permissions or the project root (TASK-182). */
export interface PermissionDeniedError extends SdkErrorBase {
  kind: "permission_denied";
}

export interface StoreErrorInfo extends SdkErrorBase {
  kind: "store_error";
}

export interface UsageError extends SdkErrorBase {
  kind: "usage";
}

/** The CLI binary could not be spawned or spoke no JSON. */
export interface TransportError extends SdkErrorBase {
  kind: "transport";
}

export interface UnexpectedError extends SdkErrorBase {
  kind: "unexpected";
  raw?: string;
}

/** Every failure an SDK operation can report, discriminated by `kind`. */
export type SdkErrorInfo =
  | NotFoundError
  | AlreadyExistsError
  | RevisionConflictError
  | InvalidInputError
  | IncompatibleKitError
  | PermissionDeniedError
  | StoreErrorInfo
  | UsageError
  | TransportError
  | UnexpectedError;

/** Thrown SDK error carrying the discriminated `info` payload. */
export class SdkError extends Error {
  readonly info: SdkErrorInfo;

  constructor(info: SdkErrorInfo) {
    super(info.message);
    this.name = "SdkError";
    this.info = info;
  }

  get kind(): SdkErrorKind {
    return this.info.kind;
  }
}

export function isSdkError(error: unknown): error is SdkError {
  return error instanceof SdkError;
}

/** Convenience constructor for client-side validation failures. */
export function invalidInput(message: string): SdkError {
  return new SdkError({ kind: "invalid_input", message });
}

/**
 * The wire `code` strings this mapper branches on — the
 * TypeScript-consumed subset of the Rust `ErrorCode` vocabulary
 * (TASK-336). The wire-contract golden publishes the full Rust
 * set; the node proof asserts this subset is contained in it, so
 * renaming a consumed code in Rust breaks the TS test.
 */
export const SDK_MAPPED_ERROR_CODES: readonly string[] = [
  "not_found",
  "already_exists",
  "revision_conflict",
  "invalid_input",
  "incompatible_kit",
  "permission_denied",
  "store_error",
];

/**
 * A typed WASM-boundary error (TASK-336): write exports throw the
 * shared `{code, message}` JSON string — the same shape as every
 * service `error_object()`. Branch on `code` (a stable Rust
 * `ErrorCode` string), never on `message` text.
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
        cause?: unknown;
        recovery_required?: unknown;
        divergent_resources?: unknown;
      };
      if (typeof obj.message === "string" && obj.message.length > 0) {
        const typed: TypedWasmError = {
          code: typeof obj.code === "string" ? obj.code : null,
          message: obj.message,
        };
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

const CODE_TO_KIND: Record<string, SdkErrorKind> = {
  not_found: "not_found",
  already_exists: "already_exists",
  revision_conflict: "revision_conflict",
  invalid_input: "invalid_input",
  incompatible_kit: "incompatible_kit",
  permission_denied: "permission_denied",
  store_error: "store_error",
};

const EXIT_CODE_TO_KIND: Record<number, SdkErrorKind> = {
  2: "usage",
  3: "not_found",
  4: "already_exists",
  5: "invalid_input",
  6: "store_error",
};

interface CliFailure {
  exitCode: number;
  stderr: string;
  command?: string;
}

/**
 * Maps one failed CLI invocation to an `SdkErrorInfo`. Pure function:
 * the envelope's `code` wins; the exit-code table is the fallback for
 * output that is not the documented envelope (Clap usage errors print
 * to stderr without JSON and exit 2).
 */
export function sdkErrorFromCliFailure(failure: CliFailure): SdkErrorInfo {
  const { exitCode, stderr, command } = failure;
  const trimmed = stderr.trim();
  try {
    const parsed: unknown = JSON.parse(trimmed);
    if (
      typeof parsed === "object" &&
      parsed !== null &&
      (parsed as { ok?: unknown }).ok === false
    ) {
      const envelope = parsed as {
        command?: unknown;
        error?: {
          code?: unknown;
          message?: unknown;
          expected_revision?: unknown;
          actual_revision?: unknown;
        };
      };
      const code =
        typeof envelope.error?.code === "string" ? envelope.error.code : "";
      const message =
        typeof envelope.error?.message === "string"
          ? envelope.error.message
          : trimmed || `CLI exited with code ${exitCode}`;
      const cmd =
        typeof envelope.command === "string" ? envelope.command : command;
      const kind = CODE_TO_KIND[code];
      if (kind === "revision_conflict") {
        return {
          kind,
          message,
          command: cmd,
          exitCode,
          expectedRevision:
            typeof envelope.error?.expected_revision === "string"
              ? envelope.error.expected_revision
              : "",
          actualRevision:
            typeof envelope.error?.actual_revision === "string"
              ? envelope.error.actual_revision
              : null,
        };
      }
      if (kind !== undefined) {
        const base = { message, command: cmd, exitCode };
        switch (kind) {
          case "not_found":
            return { kind, ...base };
          case "already_exists":
            return { kind, ...base };
          case "invalid_input":
          case "incompatible_kit":
          case "permission_denied":
            return { kind, ...base };
          case "store_error":
            return { kind, ...base };
          default:
            return { kind: "unexpected", ...base, raw: trimmed };
        }
      }
      return {
        kind: "unexpected",
        message,
        command: cmd,
        exitCode,
        raw: trimmed,
      };
    }
  } catch {
    // Not JSON: fall through to the exit-code mapping below.
  }
  if (exitCode < 0) {
    return {
      kind: "transport",
      message:
        trimmed || `could not run the editor CLI (signal/exit ${exitCode})`,
      command,
      exitCode,
    };
  }
  const kind = EXIT_CODE_TO_KIND[exitCode];
  if (kind !== undefined) {
    const message = trimmed || `CLI exited with code ${exitCode}`;
    switch (kind) {
      case "not_found":
        return { kind, message, command, exitCode };
      case "already_exists":
        return { kind, message, command, exitCode };
      case "invalid_input":
        return { kind, message, command, exitCode };
      case "store_error":
        return { kind, message, command, exitCode };
      case "usage":
        return { kind, message, command, exitCode };
      default:
        return { kind: "unexpected", message, command, exitCode, raw: trimmed };
    }
  }
  if (exitCode !== 0) {
    return {
      kind: "unexpected",
      message: trimmed || `CLI exited with code ${exitCode}`,
      command,
      exitCode,
      raw: trimmed,
    };
  }
  return {
    kind: "transport",
    message: "CLI reported success but produced no error detail",
    command,
    exitCode,
  };
}
