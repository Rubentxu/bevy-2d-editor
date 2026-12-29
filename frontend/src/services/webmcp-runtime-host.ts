/**
 * HTTP host executor for runtime-session tools (TASK-628, AF-03):
 * the browser half of the `runtime.*` WebMCP lane. The tools are
 * catalog-derived (`editor-mcp.runtime.*`, surfaces MCP+WebMCP+
 * CodeMode) and execute ONLY against a linked Studio host: the
 * page holds no simulation loop of its own, so without an
 * injected executor the adapter answers a typed
 * `host_unavailable` block and executes nothing — it never
 * simulates a session or a receipt.
 *
 * Contract (one channel, no parallel subsystem): the same
 * loopback sidecar `editor-mcp-server --http-port` grew for
 * `build.execute` (TASK-639) serves `POST /v1/runtime/dispatch`
 * `{method, params}` under the same ephemeral session token
 * (`GET /v1/session`, `X-Studio-Session`, revoke) and the same
 * startup gate, forwarding to the ONE project's
 * `RuntimeService` (TASK-627) — the identical dispatch the SDK
 * transport, the MCP stdio tools and Code Mode call, so
 * receipts, revisions, idempotency and call cost are equivalent
 * on every host. The browser can never name another project:
 * only the session operation and its params cross the wire.
 *
 * Failures split deliberately, mirroring `webmcp-host-build.ts`:
 * transport/session failures THROW (`host_runtime_failed: ...`,
 * which the adapter maps onto its typed `host_failed` cause);
 * a service error envelope is returned (`ok: false` with the
 * verbatim `{code, message}`) so causes like
 * `revision_conflict`/`not_found` survive untouched.
 *
 * Cancel: `cancel(sessionId)` first dispatches `runtime.cancel`
 * (the host raises the session flag before locking, so an
 * in-flight advance stops between ticks), then aborts the local
 * wire request for that session. If the cancel dispatch itself
 * fails, the abort still guarantees the page stops waiting.
 */

export interface WebMcpRuntimeErrorObject {
  code: string;
  message: string;
  [key: string]: unknown;
}

export interface WebMcpRuntimeDispatchResult {
  ok: boolean;
  /** Service result verbatim when `ok` is true. */
  result?: Record<string, unknown>;
  /** Service `{code, message, ...}` verbatim when `ok` is false. */
  error?: WebMcpRuntimeErrorObject;
}

export interface WebMcpRuntimeHostExecutor {
  /** Configured and not revoked (lazy token; see host-build). */
  isConnected(): boolean;
  /** Forward one session operation to the linked host. */
  dispatch(
    method: string,
    params: Record<string, unknown>,
  ): Promise<WebMcpRuntimeDispatchResult>;
  /** Stop the session's in-flight advance host-side + locally. */
  cancel(sessionId: string): Promise<void>;
  /** Invalidate the host session token and refuse further calls. */
  revoke(): Promise<void>;
}

export interface HttpRuntimeHostExecutorOptions {
  /** Loopback base URL of the host sidecar, e.g. `http://127.0.0.1:53628`. */
  baseUrl: string;
  /** Fetch override (tests); defaults to the global `fetch`. */
  fetchFn?: typeof fetch;
}

function hostError(message: string): Error {
  return new Error(`host_runtime_failed: ${message}`);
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
 * sidecar (see module header). Lazy like the build executor: no
 * network happens until the first `dispatch`.
 */
export function createHttpRuntimeHostExecutor(
  options: HttpRuntimeHostExecutorOptions,
): WebMcpRuntimeHostExecutor {
  const baseUrl = options.baseUrl.replace(/\/+$/, "");
  const doFetch = options.fetchFn ?? ((...args) => fetch(...args));
  let token: string | null = null;
  let revoked = false;
  const inFlight = new Map<string, AbortController>();

  function flightKey(method: string, params: Record<string, unknown>): string {
    const sessionId =
      typeof params.session_id === "string" ? params.session_id : "";
    return `${method}:${sessionId}`;
  }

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

  async function dispatch(
    method: string,
    params: Record<string, unknown>,
  ): Promise<WebMcpRuntimeDispatchResult> {
    const session = await ensureSession();
    const key = flightKey(method, params);
    const controller = new AbortController();
    inFlight.set(key, controller);
    try {
      let response: Response;
      try {
        response = await doFetch(`${baseUrl}/v1/runtime/dispatch`, {
          method: "POST",
          headers: {
            "content-type": "application/json",
            "x-studio-session": session,
          },
          body: JSON.stringify({ method, params }),
          signal: controller.signal,
        });
      } catch (error) {
        if (controller.signal.aborted) {
          throw hostError("cancelled while the host dispatch was in flight");
        }
        throw hostError(
          `host request failed: ${error instanceof Error ? error.message : String(error)}`,
        );
      }
      if (response.status === 401 || response.status === 403) {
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
          `host runtime request failed (HTTP ${response.status})`,
        );
      }
      const envelope = await readJson(response);
      if (envelope.ok === true) {
        const result =
          typeof envelope.result === "object" &&
          envelope.result !== null &&
          !Array.isArray(envelope.result)
            ? (envelope.result as Record<string, unknown>)
            : {};
        return { ok: true, result };
      }
      const rawError = envelope.error;
      const error: WebMcpRuntimeErrorObject =
        typeof rawError === "object" &&
        rawError !== null &&
        !Array.isArray(rawError) &&
        typeof (rawError as { code?: unknown }).code === "string" &&
        typeof (rawError as { message?: unknown }).message === "string"
          ? (rawError as WebMcpRuntimeErrorObject)
          : typeof rawError === "string" && rawError.length > 0
            ? { code: "store_error", message: rawError }
            : { code: "store_error", message: "runtime host dispatch failed" };
      return { ok: false, error };
    } finally {
      if (inFlight.get(key) === controller) inFlight.delete(key);
    }
  }

  return {
    isConnected(): boolean {
      return !revoked;
    },

    dispatch,

    async cancel(sessionId: string): Promise<void> {
      // Host first: the sidecar raises the session's cancel flag
      // before locking the service, so an in-flight advance stops
      // between ticks even though this call then waits for the
      // service lock. Local abort is the backstop (unreachable
      // host, stuck dispatch): the page never waits forever.
      try {
        await dispatch("runtime.cancel", { session_id: sessionId });
      } catch {
        // fall through to the local abort below
      }
      for (const [key, controller] of inFlight) {
        if (key.endsWith(`:${sessionId}`)) controller.abort();
      }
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
