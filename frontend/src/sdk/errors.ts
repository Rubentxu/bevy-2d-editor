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

/**
 * Version of this SDK package (TASK-527). Must equal the `version`
 * in this package's `package.json` — the release packager already
 * refuses candidates whose workspace/frontend/SDK versions disagree,
 * and the packaged-consumer test asserts this constant against the
 * installed `package.json`. Native binaries of the same release
 * report exactly this version (`<binary> --version`, MCP
 * `serverInfo.version`); Node transports require that exact match.
 */
export const SDK_VERSION = "0.110.13";

export type SdkErrorKind =
  | "not_found"
  | "already_exists"
  | "revision_conflict"
  | "invalid_input"
  | "incompatible_kit"
  | "incompatible_version"
  | "permission_denied"
  | "not_installed"
  | "store_error"
  | "usage"
  | "transport"
  | "unexpected"
  // TASK-587 typed game-operation failures (`editor-build-cli`
  // stable codes, carried verbatim in `error.code` on the wire).
  | "blocked_plan"
  | "no_start_scene"
  | "stale_revision"
  | "missing_template"
  | "incompatible_template"
  | "path_collision"
  | "forbidden_inclusion"
  | "integrity_mismatch"
  | "incompatible_target"
  | "build_id_mismatch"
  | "operation_conflict"
  | "pid_identity_mismatch"
  | "play_failed"
  | "io_error";

interface SdkErrorBase {
  kind: SdkErrorKind;
  message: string;
  /** CLI command that failed (`create`, `save`, …), when known. */
  command?: string;
  /** Exit code of the CLI process, when the failure came from it. */
  exitCode?: number;
  /** TASK-587 envelope phase (`planned`, `conflict`, `running`, …). */
  phase?: string;
  /** TASK-587 envelope next action (`build`, `replan`, `status`, …). */
  nextAction?: string;
  /** TASK-587 envelope identity (revision/build_id/pid/…), when sent. */
  identity?: Record<string, unknown>;
  /** TASK-587 `identity.operation_id`, when sent. */
  operationId?: string;
}

/** TASK-587 game-operation failure kinds (discriminated, code-carrying). */
export type GameErrorKind = Exclude<
  SdkErrorKind,
  | "not_found"
  | "already_exists"
  | "invalid_input"
  | "incompatible_kit"
  | "incompatible_version"
  | "permission_denied"
  | "not_installed"
  | "store_error"
  | "usage"
  | "transport"
  | "unexpected"
  | "revision_conflict"
>;

export interface BlockedPlanError extends SdkErrorBase { kind: "blocked_plan" }
export interface NoStartSceneError extends SdkErrorBase { kind: "no_start_scene" }
export interface StaleRevisionError extends SdkErrorBase { kind: "stale_revision" }
export interface MissingTemplateError extends SdkErrorBase { kind: "missing_template" }
export interface IncompatibleTemplateError extends SdkErrorBase { kind: "incompatible_template" }
export interface PathCollisionError extends SdkErrorBase { kind: "path_collision" }
export interface ForbiddenInclusionError extends SdkErrorBase { kind: "forbidden_inclusion" }
export interface IntegrityMismatchError extends SdkErrorBase { kind: "integrity_mismatch" }
export interface IncompatibleTargetError extends SdkErrorBase { kind: "incompatible_target" }
export interface BuildIdMismatchError extends SdkErrorBase { kind: "build_id_mismatch" }
export interface OperationConflictError extends SdkErrorBase { kind: "operation_conflict" }
export interface PidIdentityMismatchError extends SdkErrorBase { kind: "pid_identity_mismatch" }
export interface PlayFailedError extends SdkErrorBase { kind: "play_failed" }
export interface IoErrorInfo extends SdkErrorBase { kind: "io_error" }

export type GameErrorInfo =
  | BlockedPlanError
  | NoStartSceneError
  | StaleRevisionError
  | MissingTemplateError
  | IncompatibleTemplateError
  | PathCollisionError
  | ForbiddenInclusionError
  | IntegrityMismatchError
  | IncompatibleTargetError
  | BuildIdMismatchError
  | OperationConflictError
  | PidIdentityMismatchError
  | PlayFailedError
  | IoErrorInfo;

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

/**
 * The native binary behind a Node transport is not the release this
 * SDK belongs to (TASK-527). Raised before the first operation —
 * never as an opaque protocol/JSON failure afterwards — naming both
 * versions and the offending binary so a cross-version install is
 * diagnosed, not discovered ambiguously at runtime.
 */
export interface IncompatibleVersionError extends SdkErrorBase {
  kind: "incompatible_version";
  /** Version this SDK requires (exact match). */
  expectedVersion: string;
  /** Version the binary reported, or null when none was parsable. */
  actualVersion: string | null;
  /** Native binary that was probed (`editor-scene-cli`, …). */
  binaryName?: string;
  /** Path of the binary that was probed, when known. */
  binaryPath?: string;
}

/** A kit operation exceeded declared permissions or the project root (TASK-182). */
export interface PermissionDeniedError extends SdkErrorBase {
  kind: "permission_denied";
}

/** Why installed-application discovery (TASK-528) failed. */
export type NotInstalledReason =
  | "missing_receipt"
  | "unparseable_receipt"
  | "wrong_product"
  | "missing_binary_link"
  | "binary_not_executable"
  | "owner_mismatch";

/**
 * No usable Bevy 2D Editor user installation (TASK-526 receipt) was
 * found where discovery looked (TASK-528). Raised before any binary
 * is spawned, naming the receipt path that was expected, so a
 * missing/broken install is diagnosed as such — never as an opaque
 * spawn or protocol failure against a stale hand-copied path.
 */
export interface NotInstalledError extends SdkErrorBase {
  kind: "not_installed";
  /** Discovery failure class. */
  reason: NotInstalledReason;
  /** Receipt path that was looked for. */
  receiptPath: string;
  /** Application directory derived from the resolution rules. */
  appDir: string;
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
  | IncompatibleVersionError
  | PermissionDeniedError
  | NotInstalledError
  | StoreErrorInfo
  | UsageError
  | TransportError
  | UnexpectedError
  | GameErrorInfo;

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
 * First `x.y.z` version token in `<binary> --version` output
 * (`editor-scene-cli 0.110.13`), or null when none is present
 * (TASK-527). Pure; shared by the Node transports' version probe.
 */
export function parseBinaryVersion(output: string): string | null {
  const match = output.match(/\b\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?\b/);
  return match ? match[0] : null;
}

/**
 * Require the native binary behind a transport to report exactly
 * `expectedVersion` (TASK-527; `null` disables the gate for
 * mismatched development builds). On mismatch throws an
 * `incompatible_version` {@link SdkError} naming the binary, both
 * versions and the remedy (install SDK + binaries from the same
 * release/candidate). Pure — the transports own probing/handshake.
 */
export function assertBinaryVersionCompatible(details: {
  binaryName: string;
  binaryPath?: string;
  actualVersion: string | null;
  /** Raw probe/handshake detail, shown when no version was parsable. */
  detail?: string;
  expectedVersion: string | null;
}): void {
  const { binaryName, binaryPath, actualVersion, detail, expectedVersion } =
    details;
  if (expectedVersion === null || actualVersion === expectedVersion) return;
  const where = binaryPath ? ` at '${binaryPath}'` : "";
  const remedy =
    `install the SDK and the native binaries from the same release ` +
    `(candidate manifest version ${expectedVersion})`;
  throw new SdkError({
    kind: "incompatible_version",
    message:
      actualVersion !== null
        ? `incompatible native binary: '${binaryName}'${where} reports ` +
          `version '${actualVersion}', but @bevy2d/editor-sdk ` +
          `${expectedVersion} requires exactly '${expectedVersion}'; ${remedy}`
        : `incompatible native binary: '${binaryName}'${where} did not ` +
          `report a parsable version${detail ? ` (got: '${detail}')` : ""}, ` +
          `but @bevy2d/editor-sdk ${expectedVersion} requires exactly ` +
          `'${expectedVersion}'; ${remedy}`,
    expectedVersion,
    actualVersion,
    binaryName,
    binaryPath,
  });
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
  // TASK-587 `editor-build-cli` stable codes (game_build_cli.rs).
  // Deliberately NOT added to SDK_MAPPED_ERROR_CODES: that list is
  // the Rust `ErrorCode` wire subset, and these are CLI codes.
  blocked_plan: "blocked_plan",
  no_start_scene: "no_start_scene",
  stale_revision: "stale_revision",
  missing_template: "missing_template",
  incompatible_template: "incompatible_template",
  path_collision: "path_collision",
  forbidden_inclusion: "forbidden_inclusion",
  integrity_mismatch: "integrity_mismatch",
  incompatible_target: "incompatible_target",
  build_id_mismatch: "build_id_mismatch",
  operation_conflict: "operation_conflict",
  pid_identity_mismatch: "pid_identity_mismatch",
  play_failed: "play_failed",
  io: "io_error",
  store: "io_error",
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
        phase?: unknown;
        next_action?: unknown;
        identity?: unknown;
        error?: {
          code?: unknown;
          message?: unknown;
          expected_revision?: unknown;
          actual_revision?: unknown;
        };
      };
      // TASK-587 envelope extras, carried onto every mapped kind.
      const identity =
        typeof envelope.identity === "object" && envelope.identity !== null
          ? (envelope.identity as Record<string, unknown>)
          : undefined;
      const extra: Pick<
        SdkErrorBase,
        "phase" | "nextAction" | "identity" | "operationId"
      > = {
        ...(typeof envelope.phase === "string" ? { phase: envelope.phase } : {}),
        ...(typeof envelope.next_action === "string"
          ? { nextAction: envelope.next_action }
          : {}),
        ...(identity ? { identity } : {}),
        ...(typeof identity?.operation_id === "string"
          ? { operationId: identity.operation_id }
          : {}),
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
          ...extra,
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
            return { kind, ...extra, ...base };
          case "already_exists":
            return { kind, ...extra, ...base };
          case "invalid_input":
          case "incompatible_kit":
          case "permission_denied":
            return { kind, ...extra, ...base };
          case "store_error":
            return { kind, ...extra, ...base };
          case "blocked_plan":
          case "no_start_scene":
          case "stale_revision":
          case "missing_template":
          case "incompatible_template":
          case "path_collision":
          case "forbidden_inclusion":
          case "integrity_mismatch":
          case "incompatible_target":
          case "build_id_mismatch":
          case "operation_conflict":
          case "pid_identity_mismatch":
          case "play_failed":
          case "io_error":
            return { kind, ...extra, ...base };
          default:
            return { kind: "unexpected", ...extra, ...base, raw: trimmed };
        }
      }
      return {
        kind: "unexpected",
        ...extra,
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
