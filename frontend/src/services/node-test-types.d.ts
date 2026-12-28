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
 * declared here. TASK-629: the TS SDK package (and its
 * `node-shims.d.ts`) is retired, so the `node:http`/`Buffer`
 * declarations the loopback proofs use live here too — without
 * them `tsc -p tsconfig.json` (include: src) cannot typecheck the
 * `*.test.ts` proofs after the SDK deletion.
 */

declare const process: {
  exit(code?: number): never;
};

declare interface Buffer {
  toString(encoding?: string): string;
}

declare const Buffer: {
  concat(chunks: readonly Buffer[]): Buffer;
  byteLength(text: string): number;
};

declare module "node:http" {
  export interface IncomingMessage {
    method?: string;
    url?: string;
    // Minimal surface: the proofs read single-valued headers only.
    headers: Record<string, string | undefined>;
    on(event: "data", listener: (chunk: Buffer) => void): void;
    on(event: "end", listener: () => void): void;
  }
  export interface ServerResponse {
    writeHead(status: number, headers?: Record<string, string | number>): void;
    end(body?: string): void;
  }
  export interface Server {
    listen(port: number, host: string, callback: () => void): void;
    address(): { port: number } | string | null;
    close(callback?: (error?: Error) => void): void;
  }
  export function createServer(
    handler: (req: IncomingMessage, res: ServerResponse) => void,
  ): Server;
}
