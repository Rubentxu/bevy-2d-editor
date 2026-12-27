/**
 * Ambient Node types for frontend node proofs ONLY (TASK-623, RS-02).
 *
 * Separated from `src/sdk/node-shims.d.ts` when the frontend stopped
 * importing the TS authoring SDK: the proofs under `frontend/src`
 * (`*.test.ts`) run under Node via the shared runner
 * (`tools/pipeline-inventory/node-proofs.mjs`, esbuild bundle -> node)
 * and use `process.exit(1)` to fail the run. Production browser code
 * never references `process`; this declaration is type-only and
 * erased from every bundle. Only the surface the proofs use is
 * declared here — the SDK's Node transport declarations
 * (`node:child_process`, `node:fs`, ...) stay with the SDK.
 */

declare const process: {
  exit(code?: number): never;
};
