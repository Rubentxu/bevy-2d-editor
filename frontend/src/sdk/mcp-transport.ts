/**
 * MCP transport for `EditorSdk` (TASK-195): the same client over
 * the catalog-derived MCP tools (`editor-mcp-server`, TASK-176 +
 * TASK-195) instead of spawning `editor-scene-cli` per operation.
 *
 * One argv-to-tool translation backs both call implementations,
 * so one program source runs unchanged in both modes (the TASK-194
 * short/persistent pattern, chosen at construction time):
 *
 * - Outside the sandbox: `createNodeMcpTransport` spawns the real
 *   `editor-mcp-server` over stdio and speaks JSON-RPC
 *   `tools/call` (handshake, per-request timeout, clean dispose).
 * - Inside OpenSandbox/Code Mode: `createBridgeMcpTransport`
 *   wraps the shim-injected `globalThis.mcp.call`, which crosses
 *   the host-enforced file bridge to the same MCP server.
 *
 * The translation maps each `editor-scene-cli` argv the client
 * builds (subcommand + `--flag value` pairs) to the MCP tool and
 * snake_case arguments of the identical catalog operation; the
 * server executes it through the shared dispatch, so success
 * envelopes and structured error codes are the CLI's own. Tool
 * failures are reshaped as CLI failures
 * (`{exitCode, stdout, stderr}` with the shared exit-code table)
 * so `EditorSdk` error mapping is identical in every transport.
 *
 * Declared limits (passport exceptions, TASK-195):
 * - `open` (`openScene`) has no MCP tool: it would return the
 *   full scene document, which MCP/CodeMode deliberately never
 *   dumps. Compose `getScene`/`listEntities`/`getEntity` instead.
 * - Kit operations are not in the capability catalog, hence not
 *   on the MCP surface; they fail as `invalid_input` here.
 * - Runtime sessions are stateful and live only on the
 *   persistent transport (TASK-194); this transport exposes no
 *   `request()` channel.
 *
 * Measurement: `mcpStats()` counts tools/call round-trips and
 * the JSON bytes of `{tool, args}` requests plus result/error
 * payloads — a declared byte proxy, never LLM tokens (no LLM is
 * in this loop; tokens are NOT_RUN wherever reported).
 */

import { spawn, type SpawnResult } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import type { CliRunResult, CliTransport } from "./client.js";
import {
  SDK_VERSION,
  SdkError,
  assertBinaryVersionCompatible,
} from "./errors.js";
import type { SceneDocument } from "./types.js";

export interface McpStats {
  calls: number;
  payloadBytes: number;
}

export interface McpTransport extends CliTransport {
  dispose(): Promise<void>;
  mcpStats(): McpStats;
}

/** One MCP round-trip: resolves the structured payload, or throws
 * an `Error` carrying the shared error `code`/`message`. */
export type McpToolCall = (
  tool: string,
  args: Record<string, unknown>,
) => Promise<unknown>;

export interface NodeMcpTransportOptions {
  /** Absolute path of the built `editor-mcp-server` binary. */
  serverPath: string;
  /** Authorized project directory passed to the server. */
  projectDir: string;
  /** Parent directory for temp scene files (default: OS tmpdir). */
  tmpDir?: string;
  /** Per-request read timeout in ms (default: 30000). */
  timeoutMs?: number;
  /**
   * Server binary version required, exact match (default:
   * {@link SDK_VERSION}), checked against the `initialize`
   * handshake's `serverInfo.version` (TASK-527). Pass `null` to
   * disable (mismatched development builds only).
   */
  expectedVersion?: string | null;
}

/** MCP protocol version this transport negotiates (TASK-527 gate). */
const MCP_PROTOCOL_VERSION = "2024-11-05";

const CODE_TO_EXIT: Record<string, number> = {
  not_found: 3,
  already_exists: 4,
  revision_conflict: 4,
  invalid_input: 5,
  incompatible_kit: 5,
  permission_denied: 5,
  store_error: 6,
};

type FlagKind =
  | "string"
  | "json"
  | "int"
  | "uint"
  | "strlist"
  | "sceneFile"
  | "skip"
  | "bool";

interface FlagSpec {
  key: string;
  kind: FlagKind;
}

const F = (key: string, kind: FlagKind = "string"): FlagSpec => ({ key, kind });

/** Subcommand -> MCP tool + flag translation (mirrors the
 * `editor-scene-cli` argv the client builds, per operation). */
const SUBCOMMANDS: Record<
  string,
  { tool: string; flags: Record<string, FlagSpec> }
> = {
  create: {
    tool: "scene.create",
    flags: {
      "--path": F("path"),
      "--scene-id": F("scene_id"),
      "--name": F("name"),
    },
  },
  save: {
    tool: "scene.save",
    flags: {
      "--path": F("path"),
      "--from": F("document", "sceneFile"),
      "--expected-revision": F("expected_revision"),
    },
  },
  get: { tool: "scene.get", flags: { "--path": F("path") } },
  list: { tool: "scene.list", flags: { "--prefix": F("prefix") } },
  capabilities: { tool: "capabilities.list", flags: {} },
  "entity-create": {
    tool: "entity.create",
    flags: {
      "--path": F("path"),
      "--id": F("id"),
      "--name": F("name"),
      "--components": F("components", "json"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "entity-rename": {
    tool: "entity.rename",
    flags: {
      "--path": F("path"),
      "--id": F("id"),
      "--new-name": F("new_name"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "entity-delete": {
    tool: "entity.delete",
    flags: {
      "--path": F("path"),
      "--id": F("id"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "entity-get": {
    tool: "entity.get",
    flags: { "--path": F("path"), "--id": F("id") },
  },
  "entity-list": { tool: "entity.list", flags: { "--path": F("path") } },
  "entity-reparent": {
    tool: "entity.reparent",
    flags: {
      "--path": F("path"),
      "--id": F("id"),
      "--new-parent": F("new_parent"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "scene-rename": {
    tool: "scene.rename",
    flags: {
      "--path": F("path"),
      "--name": F("name"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "component-add": {
    tool: "component.add",
    flags: {
      "--path": F("path"),
      "--entity-id": F("entity_id"),
      "--type-id": F("type_id"),
      "--values": F("values", "json"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "component-remove": {
    tool: "component.remove",
    flags: {
      "--path": F("path"),
      "--entity-id": F("entity_id"),
      "--type-id": F("type_id"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "component-set-field": {
    tool: "component.set_field",
    flags: {
      "--path": F("path"),
      "--entity-id": F("entity_id"),
      "--type-id": F("type_id"),
      "--field-path": F("field_path"),
      "--value": F("value", "json"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "component-set-field-multiple": {
    tool: "component.set_field_multiple",
    flags: {
      "--path": F("path"),
      "--entity-ids": F("entity_ids", "strlist"),
      "--type-id": F("type_id"),
      "--field-path": F("field_path"),
      "--value": F("value", "json"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "schemas-list": { tool: "component.schemas", flags: {} },
  "instance-place": {
    tool: "instance.place",
    flags: {
      "--path": F("path"),
      "--asset-ref": F("asset_ref"),
      "--translation": F("translation", "json"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "instance-remove": {
    tool: "instance.remove",
    flags: {
      "--path": F("path"),
      "--instance-id": F("instance_id"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "asset-import": {
    tool: "asset.import",
    flags: {
      "--from": F("from_path"),
      "--name": F("name"),
      "--mime-type": F("mime_type"),
    },
  },
  "asset-create": {
    tool: "asset.create",
    flags: { "--logical-path": F("logical_path"), "--role": F("role") },
  },
  "asset-list": { tool: "asset.list", flags: {} },
  "asset-open": {
    tool: "asset.open",
    flags: { "--logical-path": F("logical_path") },
  },
  "asset-add-entity": {
    tool: "asset.add_entity",
    flags: {
      "--logical-path": F("logical_path"),
      "--local-id": F("local_id"),
      "--name": F("name"),
      "--local-path": F("local_path"),
      "--components": F("components", "json"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "asset-create-tile-layer": {
    tool: "asset.create_tile_layer",
    flags: {
      "--logical-path": F("logical_path"),
      "--layer-id": F("layer_id"),
      "--name": F("name"),
      "--tileset-id": F("tileset_id"),
      "--grid-width": F("grid_width", "uint"),
      "--grid-height": F("grid_height", "uint"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "asset-paint-tile": {
    tool: "asset.paint_tile",
    flags: {
      "--logical-path": F("logical_path"),
      "--layer-id": F("layer_id"),
      "--x": F("x", "int"),
      "--y": F("y", "int"),
      "--tileset-id": F("tileset_id"),
      "--local-index": F("local_index", "uint"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "asset-erase-tile": {
    tool: "asset.erase_tile",
    flags: {
      "--logical-path": F("logical_path"),
      "--layer-id": F("layer_id"),
      "--x": F("x", "int"),
      "--y": F("y", "int"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "logic-create": {
    tool: "logic.create",
    flags: { "--logical-path": F("logical_path") },
  },
  "logic-open": {
    tool: "logic.open",
    flags: { "--logical-path": F("logical_path") },
  },
  "logic-list": { tool: "logic.list", flags: {} },
  "logic-node-types": { tool: "logic.node_types", flags: {} },
  "logic-validate": {
    tool: "logic.validate",
    flags: { "--logical-path": F("logical_path") },
  },
  "logic-add-node": {
    tool: "logic.add_node",
    flags: {
      "--logical-path": F("logical_path"),
      "--node-id": F("node_id"),
      "--node-type-id": F("node_type_id"),
      "--field-values": F("field_values", "json"),
      "--controller-id": F("controller_id"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "logic-remove-node": {
    tool: "logic.remove_node",
    flags: {
      "--logical-path": F("logical_path"),
      "--node-id": F("node_id"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "logic-set-node-field": {
    tool: "logic.set_node_field",
    flags: {
      "--logical-path": F("logical_path"),
      "--node-id": F("node_id"),
      "--field-path": F("field_path"),
      "--value": F("value", "json"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "logic-connect": {
    tool: "logic.connect",
    flags: {
      "--logical-path": F("logical_path"),
      "--from-node": F("from_node"),
      "--from-port": F("from_port"),
      "--to-node": F("to_node"),
      "--to-port": F("to_port"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "logic-disconnect": {
    tool: "logic.disconnect",
    flags: {
      "--logical-path": F("logical_path"),
      "--from-node": F("from_node"),
      "--from-port": F("from_port"),
      "--to-node": F("to_node"),
      "--to-port": F("to_port"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "logic-apply": {
    tool: "logic.apply_command",
    flags: {
      "--logical-path": F("logical_path"),
      "--command-json": F("command_json", "json"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "logic-bind": {
    tool: "logic.bind",
    flags: {
      "--path": F("path"),
      "--entity-id": F("entity_id"),
      "--logical-path": F("logical_path"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "logic-unbind": {
    tool: "logic.unbind",
    flags: {
      "--path": F("path"),
      "--entity-id": F("entity_id"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "anim-clip-upsert": {
    tool: "anim.clip_upsert",
    flags: {
      "--path": F("path"),
      "--clip": F("clip", "json"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "anim-clip-remove": {
    tool: "anim.clip_remove",
    flags: {
      "--path": F("path"),
      "--name": F("name"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "anim-clip-rename": {
    tool: "anim.clip_rename",
    flags: {
      "--path": F("path"),
      "--old-name": F("old_name"),
      "--new-name": F("new_name"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "anim-clip-list": { tool: "anim.clip_list", flags: { "--path": F("path") } },
  "anim-marker-add": {
    tool: "anim.marker_add",
    flags: {
      "--path": F("path"),
      "--clip-name": F("clip_name"),
      "--name": F("name"),
      "--elapsed-ms": F("elapsed_ms", "uint"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "anim-marker-remove": {
    tool: "anim.marker_remove",
    flags: {
      "--path": F("path"),
      "--clip-name": F("clip_name"),
      "--marker-name": F("marker_name"),
      "--expected-revision": F("expected_revision"),
    },
  },
  "anim-assign": {
    tool: "anim.assign",
    flags: {
      "--path": F("path"),
      "--entity-id": F("entity_id"),
      "--clip-name": F("clip_name"),
      "--auto-play": F("auto_play", "bool"),
      "--expected-revision": F("expected_revision"),
    },
  },
};

function cliFailure(
  command: string,
  code: string,
  message: string,
): CliRunResult {
  return {
    exitCode: CODE_TO_EXIT[code] ?? -1,
    stdout: "",
    stderr: JSON.stringify({ ok: false, command, error: { code, message } }),
  };
}

function codedError(error: unknown): { code: string; message: string } {
  const carrier = error as { code?: unknown; message?: unknown };
  return {
    code: typeof carrier?.code === "string" ? carrier.code : "transport",
    message: error instanceof Error ? error.message : String(error),
  };
}

/** Shared core: argv translation + stats + scene-file materialization. */
function createCore(
  call: McpToolCall,
  tmpDir: string | undefined,
): {
  transport: McpTransport;
  cleanupTempDirs(): Promise<void>;
} {
  const tempDirs: string[] = [];
  const stats: McpStats = { calls: 0, payloadBytes: 0 };

  async function writeSceneFile(document: SceneDocument): Promise<string> {
    const dir = await mkdtemp(join(tmpDir ?? tmpdir(), "editor-mcp-"));
    tempDirs.push(dir);
    const filePath = join(dir, "scene.json");
    await writeFile(filePath, JSON.stringify(document, null, 2));
    return filePath;
  }

  async function run(args: string[]): Promise<CliRunResult> {
    const command = args[0] ?? "run";
    if (command === "open") {
      return cliFailure(
        command,
        "invalid_input",
        "scene.open is not applicable to MCP (bounded responses, TASK-195): \
compose scene.get/inspect with entity.get instead",
      );
    }
    if (command.startsWith("kit-")) {
      return cliFailure(
        command,
        "invalid_input",
        "kit operations are not in the capability catalog and have no MCP tool (TASK-195)",
      );
    }
    const spec = SUBCOMMANDS[command];
    if (!spec) {
      return cliFailure(
        command,
        "invalid_input",
        `unknown subcommand: ${command}`,
      );
    }
    const toolArgs: Record<string, unknown> = {};
    for (let i = 1; i < args.length; i += 1) {
      const flag = args[i];
      if (flag === "--project-dir") {
        i += 1; // Fixed by the MCP server's --project-dir authorization.
        continue;
      }
      const flagSpec = spec.flags[flag];
      const raw = args[i + 1];
      if (!flagSpec || raw === undefined) {
        return cliFailure(
          command,
          "invalid_input",
          `unrecognized argv for ${command}: ${flag}`,
        );
      }
      i += 1;
      switch (flagSpec.kind) {
        case "string":
          toolArgs[flagSpec.key] = raw;
          break;
        case "json":
          try {
            toolArgs[flagSpec.key] = JSON.parse(raw) as unknown;
          } catch {
            return cliFailure(
              command,
              "invalid_input",
              `${flag} is not valid JSON`,
            );
          }
          break;
        case "int":
        case "uint":
          toolArgs[flagSpec.key] = Number(raw);
          break;
        case "bool":
          if (raw === "true" || raw === "false") {
            toolArgs[flagSpec.key] = raw === "true";
          } else {
            return cliFailure(
              command,
              "invalid_input",
              `${flag} must be true or false`,
            );
          }
          break;
        case "strlist":
          toolArgs[flagSpec.key] = raw === "" ? [] : raw.split(",");
          break;
        case "sceneFile": {
          try {
            toolArgs[flagSpec.key] = JSON.parse(
              await readFile(raw, "utf8"),
            ) as unknown;
          } catch (error) {
            return cliFailure(
              command,
              "invalid_input",
              `cannot read scene file ${raw}: ${error instanceof Error ? error.message : String(error)}`,
            );
          }
          break;
        }
        case "skip":
          break;
      }
    }
    stats.calls += 1;
    stats.payloadBytes += JSON.stringify({
      tool: spec.tool,
      args: toolArgs,
    }).length;
    try {
      const result = await call(spec.tool, toolArgs);
      stats.payloadBytes += JSON.stringify(result).length;
      return { exitCode: 0, stdout: `${JSON.stringify(result)}\n`, stderr: "" };
    } catch (error) {
      // A transport-raised SdkError (TASK-527 version gate) already
      // carries its discriminated kind — never flatten it into a
      // generic CLI failure envelope.
      if (error instanceof SdkError) throw error;
      const { code, message } = codedError(error);
      stats.payloadBytes += JSON.stringify({ code, message }).length;
      return cliFailure(command, code, message);
    }
  }

  const transport: McpTransport = {
    run,
    writeSceneFile,
    async dispose() {
      // Call implementations with children override dispose; the
      // core only owns temp dirs (overridden disposals chain here).
      for (const dir of tempDirs.splice(0)) {
        await rm(dir, { recursive: true, force: true });
      }
    },
    mcpStats() {
      return { ...stats };
    },
  };
  return {
    transport,
    async cleanupTempDirs() {
      for (const dir of tempDirs.splice(0)) {
        await rm(dir, { recursive: true, force: true });
      }
    },
  };
}

/**
 * Bridge transport (inside OpenSandbox/Code Mode): wraps the
 * shim-injected `mcp.call(tool, args)`. The host runner enforces
 * the allowlist, path confinement and call budget before any
 * call reaches the MCP server. It exposes no `validate()`: there
 * is no local binary or handshake result to check (TASK-527) —
 * version pairing is the host runner's responsibility.
 */
export function createBridgeMcpTransport(
  call: McpToolCall,
  options: { tmpDir?: string } = {},
): McpTransport {
  return createCore(call, options.tmpDir).transport;
}

interface PendingRequest {
  resolve(value: Record<string, unknown>): void;
  reject(error: Error): void;
  timer: ReturnType<typeof setTimeout>;
  tool: string;
}

/**
 * Node transport (outside the sandbox): one long-lived
 * `editor-mcp-server` child speaking JSON-RPC over stdio.
 * `dispose()` closes stdin, waits briefly, then kills — no
 * orphan servers.
 */
export function createNodeMcpTransport(
  options: NodeMcpTransportOptions,
): McpTransport {
  const timeoutMs = options.timeoutMs ?? 30_000;
  let child: SpawnResult | null = null;
  let childAlive = false;
  let buffer = "";
  let nextId = 1;
  let disposed = false;
  let handshaken: Promise<void> | null = null;
  const pending = new Map<number, PendingRequest>();

  function failAll(error: Error): void {
    for (const [id, request] of pending) {
      clearTimeout(request.timer);
      pending.delete(id);
      const failure = new SdkError({
        kind: "transport",
        message: `MCP request '${request.tool}' failed: ${error.message}`,
        command: request.tool,
      }) as SdkError & { code: string };
      failure.code = "transport";
      request.reject(failure);
    }
  }

  function handleLine(line: string): void {
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(line) as Record<string, unknown>;
    } catch {
      return;
    }
    const id = typeof parsed.id === "number" ? parsed.id : -1;
    const request = pending.get(id);
    if (!request) return;
    pending.delete(id);
    clearTimeout(request.timer);
    request.resolve(parsed);
  }

  function ensureChild(): SpawnResult {
    if (child && childAlive) return child;
    if (disposed) {
      throw new SdkError({
        kind: "transport",
        message: "MCP transport has been disposed",
      });
    }
    const proc = spawn(
      options.serverPath,
      ["--project-dir", options.projectDir],
      {
        stdio: ["pipe", "pipe", "pipe"],
      },
    );
    child = proc;
    childAlive = true;
    handshaken = null;
    proc.stdout?.on("data", (chunk) => {
      buffer += String(chunk);
      let newline = buffer.indexOf("\n");
      while (newline >= 0) {
        const line = buffer.slice(0, newline);
        buffer = buffer.slice(newline + 1);
        if (line.trim().length > 0) handleLine(line);
        newline = buffer.indexOf("\n");
      }
    });
    proc.stderr?.on("data", () => {
      // Server diagnostics stay off the protocol channel.
    });
    proc.on("error", (error) => failAll(error));
    proc.on("close", (code) => {
      childAlive = false;
      if (child === proc) child = null;
      failAll(new Error(`editor-mcp-server exited (code ${code})`));
    });
    return proc;
  }

  function send(
    method: string,
    params: Record<string, unknown>,
    tool: string,
  ): Promise<Record<string, unknown>> {
    const proc = ensureChild();
    const id = nextId++;
    return new Promise<Record<string, unknown>>(
      (resolvePromise, rejectPromise) => {
        const timer = setTimeout(() => {
          pending.delete(id);
          rejectPromise(
            new SdkError({
              kind: "transport",
              message: `MCP request '${tool}' timed out after ${timeoutMs} ms`,
              command: tool,
            }),
          );
        }, timeoutMs);
        pending.set(id, {
          resolve: resolvePromise,
          reject: rejectPromise,
          timer,
          tool,
        });
        proc.stdin?.write(
          `${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`,
          (error) => {
            if (error) {
              pending.delete(id);
              clearTimeout(timer);
              rejectPromise(
                new SdkError({
                  kind: "transport",
                  message: `MCP request '${tool}' could not be written: ${error.message}`,
                  command: tool,
                }),
              );
            }
          },
        );
      },
    );
  }

  const expectedVersion =
    options.expectedVersion === undefined
      ? SDK_VERSION
      : options.expectedVersion;

  async function handshake(): Promise<void> {
    if (!handshaken) {
      handshaken = (async () => {
        const response = await send(
          "initialize",
          {
            protocolVersion: MCP_PROTOCOL_VERSION,
            capabilities: {},
            clientInfo: {
              name: "editor-sdk-mcp-transport",
              version: SDK_VERSION,
            },
          },
          "initialize",
        );
        // TASK-527 gate: the handshake result names the server's
        // product version and negotiated protocol — require both
        // to match this SDK before any tool call.
        const result = (response.result ?? {}) as {
          protocolVersion?: unknown;
          serverInfo?: { version?: unknown };
        };
        const serverVersion =
          typeof result.serverInfo?.version === "string"
            ? result.serverInfo.version
            : null;
        assertBinaryVersionCompatible({
          binaryName: "editor-mcp-server",
          binaryPath: options.serverPath,
          actualVersion: serverVersion,
          detail:
            serverVersion === null
              ? "initialize result carried no serverInfo.version"
              : undefined,
          expectedVersion,
        });
        if (
          expectedVersion !== null &&
          result.protocolVersion !== MCP_PROTOCOL_VERSION
        ) {
          throw new SdkError({
            kind: "incompatible_version",
            message:
              `incompatible MCP protocol: 'editor-mcp-server' at ` +
              `'${options.serverPath}' negotiated protocolVersion ` +
              `'${String(result.protocolVersion)}', but this SDK requires ` +
              `'${MCP_PROTOCOL_VERSION}'; install the SDK and the native ` +
              `binaries from the same release (candidate manifest version ${expectedVersion})`,
            expectedVersion,
            actualVersion: serverVersion,
            binaryName: "editor-mcp-server",
            binaryPath: options.serverPath,
          });
        }
        const proc = ensureChild();
        proc.stdin?.write(
          `${JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" })}\n`,
        );
      })();
    }
    await handshaken;
  }

  async function callTool(
    tool: string,
    args: Record<string, unknown>,
  ): Promise<unknown> {
    await handshake();
    const response = await send(
      "tools/call",
      { name: tool, arguments: args },
      tool,
    );
    const result = (response.result ?? {}) as Record<string, unknown>;
    if (result.isError === true) {
      const structured = (result.structuredContent ?? {}) as {
        error?: { code?: string; message?: string };
      };
      const failure = new Error(
        structured.error?.message ?? `${tool} failed`,
      ) as Error & { code: string };
      failure.code = structured.error?.code ?? "transport";
      throw failure;
    }
    return result.structuredContent;
  }

  const core = createCore(callTool, options.tmpDir);
  // TASK-527: explicit compatibility check = the initialize
  // handshake (serverInfo.version + protocolVersion gate above).
  core.transport.validate = async () => {
    await handshake();
  };
  const coreDispose = core.transport.dispose.bind(core.transport);
  core.transport.dispose = async () => {
    disposed = true;
    const proc = child;
    child = null;
    const wasAlive = childAlive;
    childAlive = false;
    if (proc && wasAlive) {
      const exited = new Promise<void>((resolvePromise) => {
        proc.once("close", () => resolvePromise());
      });
      try {
        proc.stdin?.end();
      } catch {
        // Fall through to the kill below.
      }
      const graceful = await Promise.race([
        exited.then(() => true),
        new Promise<boolean>((resolvePromise) =>
          setTimeout(() => resolvePromise(false), 2000),
        ),
      ]);
      if (!graceful) {
        proc.kill("SIGKILL");
        await exited;
      }
    }
    failAll(new Error("MCP transport disposed"));
    await coreDispose();
  };
  return core.transport;
}
