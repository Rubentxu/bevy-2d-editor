/**
 * Installed-application discovery (TASK-528, DIST-09): resolve the
 * native binaries of the TASK-526 user installation from its receipt
 * — `${XDG_DATA_HOME:-~/.local/share}/bevy2d-editor/receipt.json` —
 * so an agent or SDK consumer outside the checkout connects to the
 * installed editor without hand-copying absolute paths that go stale
 * when the checkout, candidate or install moves.
 *
 * Node-only by design (imports `node:fs`/`node:os`), like the Node
 * transports: not re-exported from `index.ts`; import it explicitly:
 *
 *   import { discoverInstalledEditor } from "@bevy2d/editor-sdk/installed.js";
 *   const installed = await discoverInstalledEditor();
 *   const transport = createNodeMcpTransport({
 *     serverPath: installed.binaries["editor-mcp-server"],
 *     projectDir,
 *   });
 *
 * Resolution is deliberately narrow — no `PATH` search, no repo-relative
 * guesses, no scan of other projects (TASK-528 AC#1): an explicit
 * `receiptPath`, else an explicit `appDir`, else `$BEVY2D_APP_DIR`,
 * else the XDG default above. The receipt is the single source of
 * identity (version/digest/target/owner, written by
 * `scripts/install-user.sh` from the candidate manifest); binary
 * paths come from its `paths.links` (falling back to
 * `paths.bin_home`), are required to exist and be executable, and the
 * receipt version must equal this SDK's version unless
 * `expectedVersion: null` is passed — a mismatch fails before any
 * binary is spawned, reusing the TASK-527 `incompatible_version`
 * diagnosis. A missing/unusable install fails as `not_installed`
 * naming the expected receipt path and the remedy.
 */

import { access, readFile } from "node:fs/promises";
import { constants } from "node:fs";
import { homedir, userInfo } from "node:os";
import { isAbsolute, join } from "node:path";

import {
  SDK_VERSION,
  SdkError,
  assertBinaryVersionCompatible,
  type NotInstalledReason,
} from "./errors.js";

/** Native binaries discovery resolves for agent/SDK consumers. */
export const INSTALLED_BINARY_NAMES = [
  "editor-mcp-server",
  "editor-scene-cli",
  "editor-sdk-server",
  "editor-code-mode",
] as const;

export type InstalledBinaryName = (typeof INSTALLED_BINARY_NAMES)[number];

/** The TASK-526 receipt fields discovery consumes. */
export interface InstalledEditorReceipt {
  product?: string;
  version?: string;
  candidate_id?: string;
  owner?: { user?: string; uid?: number; home?: string };
  paths?: {
    data_home?: string;
    bin_home?: string;
    links?: Record<string, string>;
  };
  [key: string]: unknown;
}

export interface DiscoveredInstalledEditor {
  /** Application directory holding `receipt.json` and `versions/`. */
  appDir: string;
  /** Receipt this discovery was resolved from. */
  receiptPath: string;
  /** Installed release version (== SDK version, unless gated off). */
  version: string;
  candidateId: string | null;
  /** Directory holding the installer's bin links. */
  binHome: string | null;
  /** Absolute path per binary name, from the receipt's links. */
  binaries: Record<InstalledBinaryName, string>;
  /** The parsed receipt, verbatim. */
  receipt: InstalledEditorReceipt;
}

export interface DiscoverInstalledEditorOptions {
  /** Application directory (its `receipt.json` is read). */
  appDir?: string;
  /** Explicit receipt path (wins over `appDir`). */
  receiptPath?: string;
  /** Environment consulted for `BEVY2D_APP_DIR`/`XDG_DATA_HOME`/`HOME` (default: `process.env`). */
  env?: Record<string, string | undefined>;
  /** Required installed version, exact match (default: {@link SDK_VERSION}). Pass `null` to disable. */
  expectedVersion?: string | null;
}

function notInstalled(details: {
  reason: NotInstalledReason;
  receiptPath: string;
  appDir: string;
  detail: string;
}): SdkError {
  return new SdkError({
    kind: "not_installed",
    reason: details.reason,
    receiptPath: details.receiptPath,
    appDir: details.appDir,
    message:
      `no usable Bevy 2D Editor installation: ${details.detail} ` +
      `(receipt '${details.receiptPath}'); install with ` +
      `scripts/install-user.sh <candidate-dir> (TASK-526), or pass an ` +
      `explicit binary path to the transport`,
  });
}

/**
 * Resolve the installed editor's agent binaries from the TASK-526
 * receipt. Throws `not_installed` (naming the expected receipt) when
 * there is no usable installation and `incompatible_version`
 * (TASK-527) when the installed release is not this SDK's release.
 */
export async function discoverInstalledEditor(
  options: DiscoverInstalledEditorOptions = {},
): Promise<DiscoveredInstalledEditor> {
  const env = options.env ?? process.env;
  const dataHome =
    env.XDG_DATA_HOME ?? join(env.HOME ?? homedir(), ".local", "share");
  const appDir =
    options.appDir ?? env.BEVY2D_APP_DIR ?? join(dataHome, "bevy2d-editor");
  const receiptPath = options.receiptPath ?? join(appDir, "receipt.json");

  let raw: string;
  try {
    raw = await readFile(receiptPath, "utf8");
  } catch (error) {
    throw notInstalled({
      reason: "missing_receipt",
      receiptPath,
      appDir,
      detail:
        error instanceof Error && "code" in error
          ? `receipt does not exist or is not readable (${error.message})`
          : "receipt does not exist",
    });
  }
  let receipt: InstalledEditorReceipt;
  try {
    receipt = JSON.parse(raw) as InstalledEditorReceipt;
  } catch {
    throw notInstalled({
      reason: "unparseable_receipt",
      receiptPath,
      appDir,
      detail: "receipt is not valid JSON (corrupt installation)",
    });
  }
  if (receipt.product !== "bevy2d-editor") {
    throw notInstalled({
      reason: "wrong_product",
      receiptPath,
      appDir,
      detail: `receipt product is '${String(receipt.product)}', expected 'bevy2d-editor'`,
    });
  }

  const expectedVersion =
    options.expectedVersion === undefined
      ? SDK_VERSION
      : options.expectedVersion;
  const actualVersion =
    typeof receipt.version === "string" ? receipt.version : null;
  assertBinaryVersionCompatible({
    binaryName: "bevy2d-editor (installed receipt)",
    binaryPath: receiptPath,
    actualVersion,
    detail: actualVersion === null ? "receipt carries no version" : undefined,
    expectedVersion,
  });

  let currentUser: string | null = null;
  try {
    currentUser = userInfo().username;
  } catch {
    currentUser = null;
  }
  const ownerUser = receipt.owner?.user;
  if (ownerUser && currentUser && ownerUser !== currentUser) {
    throw notInstalled({
      reason: "owner_mismatch",
      receiptPath,
      appDir,
      detail: `receipt owner '${ownerUser}' is not the current user '${currentUser}'; reinstall with your own user`,
    });
  }

  const links = receipt.paths?.links ?? {};
  const binHome = receipt.paths?.bin_home ?? null;
  const binaries = {} as Record<InstalledBinaryName, string>;
  for (const name of INSTALLED_BINARY_NAMES) {
    const linked = links[name];
    const binaryPath = linked ?? (binHome ? join(binHome, name) : null);
    if (!binaryPath || !isAbsolute(binaryPath)) {
      throw notInstalled({
        reason: "missing_binary_link",
        receiptPath,
        appDir,
        detail: `receipt records no absolute link for '${name}'`,
      });
    }
    try {
      await access(binaryPath, constants.X_OK);
    } catch {
      throw notInstalled({
        reason: "binary_not_executable",
        receiptPath,
        appDir,
        detail: `installed binary '${name}' at '${binaryPath}' is missing or not executable; reinstall`,
      });
    }
    binaries[name] = binaryPath;
  }

  return {
    appDir,
    receiptPath,
    version: actualVersion ?? "",
    candidateId:
      typeof receipt.candidate_id === "string" ? receipt.candidate_id : null,
    binHome,
    binaries,
    receipt,
  };
}

export interface InstalledMcpFragmentOptions {
  /** Authorized project directory; must be absolute. */
  projectDir: string;
  /** Refuse non-read MCP tools server-side (default: true). */
  readOnly?: boolean;
  /** MCP server name in the fragment (default: `bevy-editor`). */
  serverName?: string;
}

/**
 * Build the per-project MCP host fragment for a discovered install:
 * `{ mcpServers: { <name>: { command, args } } }` with the installed
 * `editor-mcp-server` absolute path and `--project-dir` exact.
 * Read-only by default — pass `readOnly: false` only for a project
 * the caller is authorized to write. Pure: writes nothing, reads no
 * configuration, and contains no secret. `bevy2d agent-config`
 * (TASK-528) prints the identical fragment from the shell.
 */
export function installedMcpFragment(
  installed: Pick<DiscoveredInstalledEditor, "binaries">,
  options: InstalledMcpFragmentOptions,
): { mcpServers: Record<string, { command: string; args: string[] }> } {
  if (!isAbsolute(options.projectDir)) {
    throw new SdkError({
      kind: "invalid_input",
      message:
        `installed MCP fragment requires an absolute --project-dir, ` +
        `got '${options.projectDir}'`,
    });
  }
  const args = ["--project-dir", options.projectDir];
  if (options.readOnly !== false) args.push("--read-only");
  return {
    mcpServers: {
      [options.serverName ?? "bevy-editor"]: {
        command: installed.binaries["editor-mcp-server"],
        args,
      },
    },
  };
}
