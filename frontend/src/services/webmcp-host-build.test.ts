/**
 * Headless node proof for the HTTP host executor (TASK-639).
 * Run like `webmcp-adapter.test.ts`: compile this module graph
 * with tsc to a temp CJS dir and run it with node.
 *
 * What is real here: the executor (`webmcp-host-build.ts`) over
 * a real loopback HTTP socket. What is simulated, and declared
 * as such: the host sidecar — an in-process stub implements
 * the TASK-639 wire contract (`GET /v1/session`, token-guarded
 * `POST /v1/build/execute` + revoke, typed failure envelope).
 * The same executor was run against the real `editor-mcp-server`
 * sidecar + real template build for the TASK-639 evidence; this
 * suite is the regression pin, not that evidence.
 */

import {
  createServer,
  type IncomingMessage,
  type ServerResponse,
} from "node:http";
import { createHttpHostBuildExecutor } from "./webmcp-host-build";
import type { WebMcpHostBuildRequest } from "./webmcp-build";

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
  const server = createServer((req: IncomingMessage, res: ServerResponse) => {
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
      if (req.method === "POST" && req.url === "/v1/build/execute") {
        if (mode === "slow") {
          setTimeout(() => {
            try {
              send(200, {
                ok: true,
                phase: "built",
                identity: { revision: "rev-slow", build_id: "b-slow" },
              });
            } catch {
              // socket aborted by the client cancel; nothing to do
            }
          }, 300);
          return;
        }
        if (mode === "conflict") {
          send(200, {
            ok: false,
            phase: "conflict",
            identity: { revision: "rev-now" },
            error: {
              code: "revision_conflict",
              message:
                "expected revision X but the project now resolves to rev-now",
            },
          });
          return;
        }
        send(200, {
          ok: true,
          phase: "built",
          identity: {
            revision: "rev-1",
            build_id: "b-1",
            project_name: "Demo",
          },
          next_action: "Launch it.",
        });
        return;
      }
      send(404, { ok: false, error: "not_found" });
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  if (address === null || typeof address === "string") {
    throw new Error("stub server has no port");
  }
  const baseUrl = `http://127.0.0.1:${address.port}`;

  function request(
    overrides: Partial<WebMcpHostBuildRequest> = {},
  ): WebMcpHostBuildRequest {
    return {
      operationId: "op-test-1",
      destination: "DemoBuild",
      profile: "release",
      target: "linux-x64",
      startScenePath: "scenes/main.scene.json",
      identity: {
        project_name: "Demo",
        project_version: "0.1",
        revision: "rev-1",
      },
      expectedRevision: "rev-1",
      plan: {
        fingerprint: "rev-1",
        projectName: "Demo",
        projectVersion: "0.1",
        fileCount: 3,
        estimateBytes: 100,
      },
      onProgress: () => {},
      isCancelled: () => false,
      ...overrides,
    };
  }

  try {
    // 1. Happy path: token fetched lazily, build envelope mapped.
    const executor = createHttpHostBuildExecutor({ baseUrl });
    check(
      executor.isConnected!() === true,
      "configured executor reads connected before lazy session",
    );
    const ok = await executor.execute(request());
    eq(ok.ok, true, "execute reports host success");
    eq(ok.phase, "built", "host phase passes through");
    eq(ok.identity?.revision, "rev-1", "host identity passes through");
    eq(ok.identity?.build_id, "b-1", "host build_id passes through");
    check(
      executor.isConnected!() === true,
      "session reads connected after execute",
    );
    const sessionCalls = seen.filter((r) => r.path === "/v1/session");
    eq(sessionCalls.length, 1, "session token fetched exactly once");
    const buildCall = seen.find((r) => r.path === "/v1/build/execute");
    eq(buildCall?.token, "tok-1", "build call carries the session token");
    eq(
      buildCall?.body.destination,
      "DemoBuild",
      "destination crosses the wire",
    );
    eq(
      buildCall?.body.expected_revision,
      "rev-1",
      "expected revision crosses the wire",
    );
    eq(
      buildCall?.body.start_scene,
      "scenes/main.scene.json",
      "start scene crosses the wire",
    );

    // 2. Typed host failure envelope (object error) maps to text.
    mode = "conflict";
    const conflict = await executor.execute(
      request({ operationId: "op-test-2" }),
    );
    eq(conflict.ok, false, "host failure envelope is not success");
    check(
      (conflict.error ?? "").startsWith("revision_conflict: "),
      "typed code+message preserved from the envelope",
    );
    mode = "ok";

    // 3. Revocation: host token invalidated, later calls refused.
    await executor.revoke();
    check(
      executor.isConnected!() === false,
      "revoked executor reads disconnected",
    );
    check(
      seen.some((r) => r.path === "/v1/session/revoke"),
      "revoke reached the host",
    );
    let revokeError = "";
    try {
      await executor.execute(request({ operationId: "op-test-3" }));
    } catch (error) {
      revokeError = error instanceof Error ? error.message : String(error);
    }
    check(
      revokeError.includes("revoked"),
      "execute after revoke fails typed revoked",
    );

    // 4. Host-side token loss (401) fails the call and disconnects.
    validTokens = new Set(["tok-1"]);
    const executor2 = createHttpHostBuildExecutor({ baseUrl });
    await executor2.execute(request({ operationId: "op-test-4" }));
    validTokens.delete("tok-1");
    let authError = "";
    try {
      await executor2.execute(request({ operationId: "op-test-5" }));
    } catch (error) {
      authError = error instanceof Error ? error.message : String(error);
    }
    check(authError.includes("HTTP 401"), "401 from host fails typed");
    check(
      executor2.isConnected!() === true,
      "401 drops token; next execute re-authenticates",
    );

    // 5. Cancel aborts the in-flight wire request.
    validTokens = new Set(["tok-1"]);
    mode = "slow";
    const executor3 = createHttpHostBuildExecutor({ baseUrl });
    const pending = executor3.execute(request({ operationId: "op-slow" }));
    await new Promise((resolve) => setTimeout(resolve, 30));
    await executor3.cancel!("op-slow");
    let cancelError = "";
    try {
      await pending;
    } catch (error) {
      cancelError = error instanceof Error ? error.message : String(error);
    }
    check(
      cancelError.includes("cancelled"),
      "cancel aborts the in-flight request",
    );
    mode = "ok";

    // 6. Unreachable host fails typed, never fake-succeeds.
    const executor4 = createHttpHostBuildExecutor({
      baseUrl: "http://127.0.0.1:1",
      fetchFn: (async () => {
        throw new Error("connect refused");
      }) as typeof fetch,
    });
    let unreachableError = "";
    try {
      await executor4.execute(request({ operationId: "op-test-6" }));
    } catch (error) {
      unreachableError = error instanceof Error ? error.message : String(error);
    }
    check(
      unreachableError.includes("unreachable"),
      "unreachable host fails typed",
    );
  } finally {
    server.close();
  }
  console.log(`PASS ${assertions} assertions`);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
