/**
 * TASK-514 (R12-K) — served-WASM identity verification for the
 * real-bridge witnesses (TASK-484 Undo/Redo over `__editorTest__`).
 *
 * Before this helper, the witness hashed the packaged file on disk
 * at collection time (`describe` body: I/O + log during `--list`)
 * and never looked at the bytes the dev server actually serves.
 * In the domain/full cohorts the server on :5173 is reused when one
 * is already running (`reuseExistingServer: true`), so a stale or
 * foreign server — started from another checkout/copy, or before a
 * repackage — could serve a different `editor_application_bg.wasm`
 * while the witness logged the current checkout's hash and passed:
 * a PASS attributed to the wrong revision, invisible to the gate.
 *
 * This helper closes that gap with one grouped check per
 * cohort/server (memoised per baseURL in `verifyServedWasmOnce`,
 * called from the witness's `beforeAll`, never per test and never
 * at collection):
 *
 * - EXPECTED identity = the packaged artifact of THIS checkout:
 *   sha256 + bytes of `src/wasm/editor_application_bg.wasm` on
 *   disk, cross-checked against the packaging receipt
 *   `src/wasm/.pipeline-stamp` (tools/wasm-build, TASK-243: field 6
 *   is the packaged bg.wasm signature; field 1 the raw cargo
 *   artifact hash that produced it).
 * - SERVED identity = sha256 + bytes recomputed over the body of
 *   `GET <baseURL>/src/wasm/editor_application_bg.wasm` — the exact
 *   URL the wasm-bindgen glue resolves from
 *   `src/wasm/editor_application.js` when the browser instantiates
 *   the module. Nothing is taken as declared: no header, stamp or
 *   log line is trusted in place of hashing the served bytes.
 * - PROVENANCE in the receipt: expected disk mtime, stamp fields
 *   (cargo artifact hash, wasm-pack/rustc versions, manifests
 *   hash), served URL/status/ETag/Last-Modified, and the git
 *   HEAD+tree of the checkout under test when resolvable.
 *
 * Verdicts: `match:true` only when served == expected == stamp.
 * A present-but-different served artifact is a named mismatch
 * (FAIL); a missing expected artifact is NOT_RUN. The witness
 * turns both into a non-PASS — never a silent pass.
 */
import { execSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";

export const WASM_REL_PATH = "src/wasm/editor_application_bg.wasm";
const STAMP_REL_PATH = "src/wasm/.pipeline-stamp";
// tools/wasm-build computeStamp field order (0-based): 0 cargo
// artifact hash, 1 wasm-pack version, 2 rustc version, 3 frontend
// package.json hash, 4 manifests hash, 5 packaged bg.wasm signature.
const STAMP_FIELD_BG_WASM = 5;

export type StampInfo = {
  cargoArtifactSha256: string;
  wasmPackVersion: string;
  rustcVersion: string;
  manifestsSha256: string;
  packagedBgWasmSha256: string;
};

export type ExpectedArtifact = {
  present: boolean;
  path: string;
  bytes?: number;
  sha256?: string;
  mtimeIso?: string;
  stamp: StampInfo | null;
};

export type ServedArtifact = {
  url: string;
  status: number;
  bytes: number;
  sha256: string;
  etag: string | null;
  lastModified: string | null;
};

export type ServedWasmReceipt = {
  expected: ExpectedArtifact;
  served: ServedArtifact | null;
  servedError?: string;
  match: boolean;
  reasons: string[];
  git: { head: string; tree: string } | null;
  checkedAt: string;
};

export function sha256Hex(buf: Buffer | Uint8Array): string {
  return createHash("sha256").update(buf).digest("hex");
}

function readStamp(cwd: string): StampInfo | null {
  const stampPath = resolve(cwd, STAMP_REL_PATH);
  if (!existsSync(stampPath)) return null;
  const lines = readFileSync(stampPath, "utf8").replace(/\n+$/, "").split("\n");
  if (lines.length <= STAMP_FIELD_BG_WASM) return null;
  return {
    cargoArtifactSha256: lines[0] ?? "",
    wasmPackVersion: lines[1] ?? "",
    rustcVersion: lines[2] ?? "",
    manifestsSha256: lines[4] ?? "",
    packagedBgWasmSha256: lines[STAMP_FIELD_BG_WASM] ?? "",
  };
}

/** Expected identity of THIS checkout: packaged file + stamp cross-check. */
export function readExpectedArtifact(
  cwd: string = process.cwd(),
): ExpectedArtifact {
  const stamp = readStamp(cwd);
  const abs = resolve(cwd, WASM_REL_PATH);
  if (!existsSync(abs)) {
    return { present: false, path: WASM_REL_PATH, stamp };
  }
  const buf = readFileSync(abs);
  return {
    present: true,
    path: WASM_REL_PATH,
    bytes: buf.byteLength,
    sha256: sha256Hex(buf),
    mtimeIso: statSync(abs).mtime.toISOString(),
    stamp,
  };
}

/**
 * Pure comparison of served vs expected identity. Kept free of I/O
 * so the match/mismatch discrimination is fixture-testable; the
 * live mismatch run (own-port copy with a substituted artifact)
 * exercises it end to end through the witness.
 */
export function compareArtifacts(
  expected: ExpectedArtifact,
  served: ServedArtifact | null,
): { match: boolean; reasons: string[] } {
  const reasons: string[] = [];
  if (!expected.present) {
    reasons.push(
      `NOT_RUN: expected artifact missing on disk (${expected.path}); nothing to verify the served bytes against`,
    );
    return { match: false, reasons };
  }
  if (
    expected.stamp &&
    expected.stamp.packagedBgWasmSha256 !== expected.sha256
  ) {
    reasons.push(
      `expected-vs-stamp mismatch: disk sha256 ${expected.sha256} != .pipeline-stamp packaged sha256 ${expected.stamp.packagedBgWasmSha256} (stale packaging; run the wasm-artifact stage)`,
    );
  }
  if (!served) {
    reasons.push("served artifact unavailable (fetch failed; see servedError)");
    return { match: false, reasons };
  }
  if (served.sha256 !== expected.sha256) {
    reasons.push(
      `served-sha256 mismatch: served ${served.sha256} != expected ${expected.sha256}`,
    );
  }
  if (served.bytes !== expected.bytes) {
    reasons.push(
      `served-bytes mismatch: served ${served.bytes} != expected ${expected.bytes}`,
    );
  }
  return { match: reasons.length === 0, reasons };
}

/**
 * Hash the bytes the server at `baseURL` actually serves for the
 * WASM module the browser instantiates. Throws a named error on
 * transport/HTTP failure; callers record it in the receipt.
 */
export async function fetchServedArtifact(
  baseURL: string,
  timeoutMs = 120_000,
): Promise<ServedArtifact> {
  const url = `${new URL(baseURL).origin}/${WASM_REL_PATH}`;
  const res = await fetch(url, { signal: AbortSignal.timeout(timeoutMs) });
  if (!res.ok) {
    throw new Error(`served wasm fetch failed: HTTP ${res.status} at ${url}`);
  }
  const buf = Buffer.from(await res.arrayBuffer());
  return {
    url,
    status: res.status,
    bytes: buf.byteLength,
    sha256: sha256Hex(buf),
    etag: res.headers.get("etag"),
    lastModified: res.headers.get("last-modified"),
  };
}

function gitProvenance(cwd: string): { head: string; tree: string } | null {
  for (const dir of [resolve(cwd, ".."), cwd]) {
    try {
      const out = execSync("git rev-parse HEAD HEAD^{tree}", {
        cwd: dir,
        encoding: "utf8",
        timeout: 10_000,
        stdio: ["ignore", "pipe", "ignore"],
      }).trim().split("\n");
      if (out.length === 2 && out[0] && out[1]) {
        return { head: out[0], tree: out[1] };
      }
    } catch {
      // fall through to the next candidate / null provenance
    }
  }
  return null;
}

/** One grouped verification: expected (this checkout) vs served (baseURL). */
export async function verifyServedWasm(
  baseURL: string,
  cwd: string = process.cwd(),
): Promise<ServedWasmReceipt> {
  const expected = readExpectedArtifact(cwd);
  let served: ServedArtifact | null = null;
  let servedError: string | undefined;
  try {
    served = await fetchServedArtifact(baseURL);
  } catch (err) {
    servedError = err instanceof Error ? err.message : String(err);
  }
  const { match, reasons } = compareArtifacts(expected, served);
  if (servedError) {
    reasons.push(`served-fetch-failed: ${servedError}`);
  }
  return {
    expected,
    served,
    ...(servedError ? { servedError } : {}),
    match,
    reasons,
    git: gitProvenance(cwd),
    checkedAt: new Date().toISOString(),
  };
}

let memoised: { baseURL: string; promise: Promise<ServedWasmReceipt> } | null =
  null;

/**
 * Memoised per baseURL: one hash of the served bytes per
 * cohort/server per worker process — never per test, and never
 * during collection (`--list` must stay I/O-free).
 */
export function verifyServedWasmOnce(
  baseURL: string,
  cwd: string = process.cwd(),
): Promise<ServedWasmReceipt> {
  if (!memoised || memoised.baseURL !== baseURL) {
    memoised = { baseURL, promise: verifyServedWasm(baseURL, cwd) };
  }
  return memoised.promise;
}
