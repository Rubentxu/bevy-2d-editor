/**
 * Headless node proof for the HTTP runtime host executor
 * (TASK-628). Run like `webmcp-host-build.test.ts`: compile this
 * module graph with tsc to a temp CJS dir and run it with node.
 *
 * What is real here: the executor (`webmcp-runtime-host.ts`)
 * over a real loopback HTTP socket. What is simulated, and
 * declared as such: the host sidecar — an in-process stub
 * implements the TASK-628 wire contract (`GET /v1/session`,
 * token-guarded `POST /v1/runtime/dispatch` + revoke, typed
 * failure envelope) with a minimal session state machine. The
 * same executor shape was run against the real
 * `editor-mcp-server` sidecar for the TASK-628 evidence (Rust
 * integration test `runtime_sidecar628` + live probe); this
 * suite is the regression pin, not that evidence.
 */

import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { createHttpRuntimeHostExecutor } from "./webmcp-runtime-host";

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}

interface SeenRequest {
  method: string;
  path: string;
  token: string | undefined;
  body: Record<string, unknown>;
}

async function main(): Promise<void> {
  const seen: SeenRequest[] = [];
  let validTokens = new Set<string>(["tok-1"]);
  let mode: "ok" | "conflict" | "slow" = "ok";
  let tick = 0;
  let revision = 0;
  let open = false;
  const server = createServer(
    (req: IncomingMessage, res: ServerResponse) => {
      const chunks: Buffer[] = [];
      req.on("data", (chunk: Buffer) => chunks.push(chunk));
      req.on("end", () => {
        const raw = Buffer.concat(chunks).toString("utf8");
        let body: Record<string, unknown> = {};
        try {
          body = JSON.parse(raw) as Record<string, unknown>;
        } catch {
          body = {};
        }
        const token = req.headers["x-studio-session"];
        seen.push({
          method: req.method ?? "",
          path: req.url ?? "",
          token: typeof token === "string" ? token : undefined,
          body,
        });
        const send = (status: number, payload: unknown) => {
          const text = JSON.stringify(payload);
          res.writeHead(status, {
            "content-type": "application/json",
            "content-length": Buffer.byteLength(text),
          });
          res.end(text);
        };
        if (req.method === "GET" && req.url === "/v1/session") {
          send(200, { token: "tok-1" });
          return;
        }
        if (!token || !validTokens.has(token)) {
          send(401, { ok: false, error: "invalid_session" });
          return;
        }
        if (req.method === "POST" && req.url === "/v1/session/revoke") {
          validTokens.delete(token);
          send(200, { ok: true, revoked: true });
          return;
        }
        if (req.method === "POST" && req.url === "/v1/runtime/dispatch") {
          const callMethod = String(body.method ?? "");
          const params = (body.params ?? {}) as Record<string, unknown>;
          if (mode === "slow" && callMethod === "runtime.step") {
            setTimeout(() => {
              try {
                send(200, { ok: true, result: { ticks: 999 } });
              } catch {
                // socket aborted by the client cancel; nothing to do
              }
            }, 400);
            return;
          }
          if (mode === "conflict" && callMethod === "runtime.step") {
            send(200, {
              ok: false,
              error: {
                code: "revision_conflict",
                message: "stale revision: expected 9, actual 1",
                expected_revision: 9,
                actual_revision: 1,
              },
            });
            return;
          }
          if (callMethod === "runtime.launch") {
            open = true;
            tick = 0;
            revision = 0;
            send(200, {
              ok: true,
              result: {
                session_id: "runtime-1",
                session_kind: "headless",
                revision: 0,
                snapshot: { tick_count: 0, revision: 0 },
              },
            });
            return;
          }
          if (!open) {
            send(200, {
              ok: false,
              error: { code: "not_found", message: "runtime session not found" },
            });
            return;
          }
          if (callMethod === "runtime.inspect") {
            send(200, {
              ok: true,
              result: {
                session_id: "runtime-1",
                tick_count: tick,
                revision,
                focus_entity: "Player",
                call_cost: { calls: 1, ticks_executed: tick },
              },
            });
            return;
          }
          if (callMethod === "runtime.step") {
            tick += typeof params.ticks === "number" ? params.ticks : 1;
            revision += 1;
            send(200, {
              ok: true,
              result: {
                revision,
                receipt: { action: "runtime.step", revision, tick_count: tick },
              },
            });
            return;
          }
          if (callMethod === "runtime.cancel") {
            send(200, {
              ok: true,
              result: { session_id: "runtime-1", cancel_requested: true },
            });
            return;
          }
          if (callMethod === "runtime.close") {
            open = false;
            send(200, {
              ok: true,
              result: { session_id: "runtime-1", closed: true },
            });
            return;
          }
          send(200, {
            ok: false,
            error: { code: "invalid_input", message: `unknown method: ${callMethod}` },
          });
          return;
        }
        send(404, { ok: false, error: "not_found" });
      });
    },
  );
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  if (address === null || typeof address === "string") {
    throw new Error("stub sidecar has no port");
  }
  const baseUrl = `http://127.0.0.1:${address.port}`;

  try {
    const executor = createHttpRuntimeHostExecutor({ baseUrl });
    eq(executor.isConnected(), true, "628 executor: connected before first dispatch (lazy token)");

    const launched = await executor.dispatch("runtime.launch", {
      path: "scenes/a.scene.json",
    });
    eq(launched.ok, true, "628 dispatch launch: ok envelope");
    eq(
      launched.result?.session_id,
      "runtime-1",
      "628 dispatch launch: service result verbatim",
    );
    const sessionReq = seen.find((r) => r.path === "/v1/session");
    check(sessionReq !== undefined, "628 wire: GET /v1/session issued the token");
    const dispatchReq = seen.find((r) => r.path === "/v1/runtime/dispatch");
    eq(dispatchReq?.token, "tok-1", "628 wire: dispatch carried X-Studio-Session token");
    eq(
      (dispatchReq?.body.params as Record<string, unknown>).path,
      "scenes/a.scene.json",
      "628 wire: params crossed verbatim",
    );

    const stepped = await executor.dispatch("runtime.step", {
      session_id: "runtime-1",
      ticks: 2,
    });
    eq(stepped.ok, true, "628 dispatch step: ok");
    eq(stepped.result?.revision, 1, "628 dispatch step: revision rides result");

    // Service errors are RETURNED verbatim, never thrown and
    // never converted into a success.
    mode = "conflict";
    const conflicted = await executor.dispatch("runtime.step", {
      session_id: "runtime-1",
      ticks: 1,
      expected_revision: 9,
    });
    mode = "ok";
    eq(conflicted.ok, false, "628 dispatch conflict: ok:false returned, not thrown");
    eq(
      conflicted.error?.code,
      "revision_conflict",
      "628 dispatch conflict: cause verbatim",
    );
    eq(
      conflicted.error?.actual_revision,
      1,
      "628 dispatch conflict: service fields preserved",
    );

    // Cancel: a slow step in flight is stopped host-side first
    // (runtime.cancel dispatch reaches the stub), then the local
    // wire request aborts and its promise rejects typed.
    mode = "slow";
    const slowStep = executor.dispatch("runtime.step", {
      session_id: "runtime-1",
      ticks: 999,
    });
    // Give the slow dispatch time to reach the stub.
    await new Promise((resolve) => setTimeout(resolve, 60));
    await executor.cancel("runtime-1");
    let slowError: unknown = null;
    try {
      await slowStep;
    } catch (error) {
      slowError = error;
    }
    mode = "ok";
    check(
      slowError instanceof Error &&
        slowError.message.includes("host_runtime_failed"),
      "628 cancel: in-flight dispatch rejects typed host_runtime_failed",
    );
    check(
      seen.some(
        (r) =>
          r.path === "/v1/runtime/dispatch" &&
          String(r.body.method) === "runtime.cancel",
      ),
      "628 cancel: runtime.cancel dispatch reached the host before the abort",
    );

    // Unreachable host: typed throw, nothing executed claim.
    const dead = createHttpRuntimeHostExecutor({
      baseUrl: "http://127.0.0.1:1",
    });
    let deadError: unknown = null;
    try {
      await dead.dispatch("runtime.inspect", { session_id: "runtime-1" });
    } catch (error) {
      deadError = error;
    }
    check(
      deadError instanceof Error &&
        deadError.message.includes("host_runtime_failed") &&
        deadError.message.includes("host unreachable"),
      "628 unreachable host: typed host_runtime_failed, no simulated result",
    );

    // Revoke: local refusal + host token invalidated.
    await executor.revoke();
    eq(executor.isConnected(), false, "628 revoke: isConnected false");
    let revokeError: unknown = null;
    try {
      await executor.dispatch("runtime.inspect", { session_id: "runtime-1" });
    } catch (error) {
      revokeError = error;
    }
    check(
      revokeError instanceof Error &&
        revokeError.message.includes("revoked"),
      "628 revoke: further dispatch refused locally",
    );
    check(
      seen.some((r) => r.path === "/v1/session/revoke"),
      "628 revoke: POST /v1/session/revoke reached the host",
    );
    void validTokens;
  } finally {
    server.close();
  }

  console.log(`webmcp-runtime-host.test: ${assertions} assertions passed`);
}

main().catch((error: unknown) => {
  console.error(error);
  process.exit(1);
});
