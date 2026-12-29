/**
 * HTTP host executor for `build.execute` (TASK-639): the real
 * browser→Studio channel `webmcp-build.ts` left as an injected
 * seam (TASK-581: `serve-bundle.mjs` is static GET/HEAD only,
 * the MCP/SDK servers speak stdio only — neither is reachable
 * from the served GUI page).
 *
 * Contract (one channel, no parallel subsystem): the already
 * serving host binary `editor-mcp-server` gains an OPTIONAL
 * loopback HTTP sidecar (`--http-port` + `--http-out-dir`,
 * requires `--allow-game-build`), mirroring the ai-proxy
 * local-identity pattern this repo already trusts:
 *
 *   - Bind 127.0.0.1 only; `Host` must be localhost/loopback
 *     (DNS-rebinding guard) or the request is 403.
 *   - `GET /v1/session` issues an ephemeral token; every other
 *     route needs it (`X-Studio-Session`) or answers 401.
 *     `POST /v1/session/revoke` invalidates it (the host half
 *     of consent revocation).
 *   - `POST /v1/build/execute` runs the SAME in-process core as
 *     the stdio `game.build` tool —
 *     `game_build_cli::execute` + `translate_operation_result`
 *     (TASK-605) — for the ONE project fixed by the server's
 *     `--project-dir` startup authorization. The browser can
 *     never name another project, template or ops dir: only
 *     destination (a single path segment under the operator's
 *     `--http-out-dir`), profile, target, start scene and the
 *     pinned `expected_revision` cross the wire.
 *
 * This module is the browser half: it implements the
 * `WebMcpHostBuildExecutor` seam from `webmcp-build.ts`
 * (injected by the launcher/App via `buildHostExecutor`; the
 * session module itself is unchanged). Failures throw with a
 * stable prefix so the session maps them onto its typed
 * `host_failed` cause; a host envelope with `ok: false` is
 * returned (not thrown) with its error text, the same split
 * the session applies to executor results.
 *
 * Known limits, stated honestly: progress is coarse (the wire
 * call is one synchronous POST; `onProgress` fires
 * `executing` at send and the final phase at reply), and
 * `cancel` aborts the HTTP request — the host build itself is
 * not interrupted (it holds the per-project lock until it
 * finishes; the session discards the reply). Host-side cancel
 * would need the `game.cancel` operation on this channel.
 */

import type {
  WebMcpHostBuildExecutor,
  WebMcpHostBuildRequest,
  WebMcpHostBuildResult,
} from "./webmcp-build";

export interface HttpHostBuildExecutorOptions {
  /** Loopback base URL of the host sidecar, e.g. `http://127.0.0.1:53639`. */
  baseUrl: string;
  /** Fetch override (tests); defaults to the global `fetch`. */
  fetchFn?: typeof fetch;
}

export interface HttpHostBuildExecutor extends WebMcpHostBuildExecutor {
  /** Invalidate the host session token and refuse further calls. */
  revoke(): Promise<void>;
}

function hostError(message: string): Error {
  return new Error(`host_build_failed: ${message}`);
}

async function readJson(response: Response): Promise<Record<string, unknown>> {
  const text = await response.text();
  try {
    const parsed: unknown = JSON.parse(text);
    if (
      typeof parsed === "object" &&
      parsed !== null &&
      !Array.isArray(parsed)
    ) {
      return parsed as Record<string, unknown>;
    }
  } catch {
    // fall through to the typed error below
  }
  throw hostError(
    `host returned a non-JSON response (HTTP ${response.status})`,
  );
}

/**
 * Create the fetch-backed executor for a loopback Studio host
 * sidecar (see module header). The executor is lazy: no network
 * happens until the first `execute` (or an explicit probe via
 * `isConnected` after a session exists).
 */
export function createHttpHostBuildExecutor(
  options: HttpHostBuildExecutorOptions,
): HttpHostBuildExecutor {
  const baseUrl = options.baseUrl.replace(/\/+$/, "");
  const doFetch = options.fetchFn ?? ((...args) => fetch(...args));
  let token: string | null = null;
  let revoked = false;
  const inFlight = new Map<string, AbortController>();

  async function ensureSession(): Promise<string> {
    if (revoked) {
      throw hostError("host session was revoked; nothing was executed");
    }
    if (token !== null) return token;
    let response: Response;
    try {
      response = await doFetch(`${baseUrl}/v1/session`);
    } catch (error) {
      throw hostError(
        `host unreachable at ${baseUrl}: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
    if (!response.ok) {
      throw hostError(`session request failed (HTTP ${response.status})`);
    }
    const body = await readJson(response);
    if (typeof body.token !== "string" || body.token.length === 0) {
      throw hostError("session response carries no token");
    }
    token = body.token;
    return token;
  }

  return {
    isConnected(): boolean {
      // Synchronous probe (seam signature): "configured and not
      // revoked" reads connected. The session token is fetched
      // lazily at first execute, so a token-less executor must
      // not read disconnected or the session refuses its first
      // call; an unreachable host then fails typed at execute
      // (`host_build_failed`), and a 401/revoke flips this false.
      return !revoked;
    },

    async execute(
      request: WebMcpHostBuildRequest,
    ): Promise<WebMcpHostBuildResult> {
      if (request.isCancelled()) {
        throw hostError("cancelled before dispatch; nothing was executed");
      }
      const session = await ensureSession();
      const controller = new AbortController();
      inFlight.set(request.operationId, controller);
      request.onProgress({ phase: "executing", label: "host build running" });
      try {
        let response: Response;
        try {
          response = await doFetch(`${baseUrl}/v1/build/execute`, {
            method: "POST",
            headers: {
              "content-type": "application/json",
              "x-studio-session": session,
            },
            body: JSON.stringify({
              operation_id: request.operationId,
              destination: request.destination,
              profile: request.profile,
              target: request.target,
              start_scene: request.startScenePath,
              expected_revision: request.expectedRevision,
            }),
            signal: controller.signal,
          });
        } catch (error) {
          if (controller.signal.aborted || request.isCancelled()) {
            throw hostError("cancelled while the host build was in flight");
          }
          throw hostError(
            `host request failed: ${error instanceof Error ? error.message : String(error)}`,
          );
        }
        if (response.status === 401 || response.status === 403) {
          // A revoked/expired token reads disconnected from now
          // on; the session surfaces this as `host_failed`.
          token = null;
          if (revoked) {
            throw hostError("host session was revoked; nothing was executed");
          }
          throw hostError(
            `host refused the session (HTTP ${response.status}); nothing was executed`,
          );
        }
        if (!response.ok) {
          throw hostError(
            `host build request failed (HTTP ${response.status})`,
          );
        }
        const envelope = await readJson(response);
        if (envelope.ok === true) {
          const identity =
            typeof envelope.identity === "object" &&
            envelope.identity !== null &&
            !Array.isArray(envelope.identity)
              ? (envelope.identity as Record<string, unknown>)
              : undefined;
          return {
            ok: true,
            phase:
              typeof envelope.phase === "string" ? envelope.phase : undefined,
            identity,
            next_action:
              typeof envelope.next_action === "string"
                ? envelope.next_action
                : undefined,
          };
        }
        // Host failure envelopes carry `error` either as a string
        // or as the typed `{code, message}` object the shared
        // game_build_cli translation forwards (TASK-605).
        const envelopeError = envelope.error;
        const message =
          typeof envelopeError === "string" && envelopeError.length > 0
            ? envelopeError
            : typeof envelopeError === "object" &&
                envelopeError !== null &&
                typeof (envelopeError as { message?: unknown }).message ===
                  "string" &&
                (envelopeError as { message: string }).message.length > 0
              ? typeof (envelopeError as { code?: unknown }).code === "string"
                ? `${(envelopeError as { code: string }).code}: ${(envelopeError as { message: string }).message}`
                : (envelopeError as { message: string }).message
              : typeof envelope.phase === "string"
                ? `host build failed (phase ${envelope.phase})`
                : "host build failed";
        return { ok: false, error: message };
      } finally {
        inFlight.delete(request.operationId);
      }
    },

    async cancel(operationId: string): Promise<void> {
      // Abort the wire request; the host build is NOT stopped
      // server-side (documented limit in the module header).
      inFlight.get(operationId)?.abort();
    },

    async revoke(): Promise<void> {
      revoked = true;
      const current = token;
      token = null;
      for (const controller of inFlight.values()) controller.abort();
      inFlight.clear();
      if (current !== null) {
        try {
          await doFetch(`${baseUrl}/v1/session/revoke`, {
            method: "POST",
            headers: { "x-studio-session": current },
          });
        } catch {
          // Best effort: the local refusal above is already in
          // force; the host token dies with its server anyway.
        }
      }
    },
  };
}
