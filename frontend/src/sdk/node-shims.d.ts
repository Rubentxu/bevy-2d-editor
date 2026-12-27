/**
 * Minimal ambient declarations for the Node.js modules used by the
 * SDK's Node-only transport and roundtrip program (TASK-174).
 *
 * `@types/node` is not part of this repo's dependency tree and no
 * dependency may be added for this task; these declarations cover
 * exactly the calls used in `cli-transport.ts` and
 * `authoring-roundtrip.ts`. They are picked up by the SDK tsconfig
 * (`src/sdk/tsconfig.json`) and are inert for the browser build,
 * which never imports the Node-only modules.
 */

declare module "node:child_process" {
  export interface SpawnResult {
    on(
      event: "close",
      listener: (code: number | null, signal: string | null) => void,
    ): void;
    on(event: "error", listener: (error: Error) => void): void;
    once(event: "close", listener: () => void): void;
    kill(signal?: string): boolean;
    stdin: {
      write(chunk: string, callback?: (error: Error | null) => void): boolean;
      end(): void;
    } | null;
    stdout: {
      on(event: "data", listener: (chunk: Buffer | string) => void): void;
    } | null;
    stderr: {
      on(event: "data", listener: (chunk: Buffer | string) => void): void;
    } | null;
  }
  export function spawn(
    command: string,
    args?: string[],
    options?: { stdio?: string[] },
  ): SpawnResult;
}

declare module "node:fs" {
  export const constants: { X_OK: number };
}

declare module "node:fs/promises" {
  export function access(path: string, mode?: number): Promise<void>;
  export function mkdtemp(prefix: string): Promise<string>;
  export function mkdir(
    path: string,
    options?: { recursive?: boolean },
  ): Promise<unknown>;
  export function readFile(path: string, encoding?: string): Promise<string>;
  export function writeFile(
    path: string,
    data: string | Uint8Array,
  ): Promise<void>;
  export function cp(
    source: string,
    destination: string,
    options?: { recursive?: boolean },
  ): Promise<void>;
  export function rm(
    path: string,
    options?: { recursive?: boolean; force?: boolean },
  ): Promise<void>;
  export function stat(path: string): Promise<unknown>;
}

declare module "node:os" {
  export function tmpdir(): string;
  export function homedir(): string;
  export function userInfo(): { username: string };
}

declare module "node:path" {
  export function join(...parts: string[]): string;
  export function dirname(path: string): string;
  export function resolve(...parts: string[]): string;
  export function isAbsolute(path: string): boolean;
}

declare module "node:url" {
  export function fileURLToPath(url: string): string;
}

declare const process: {
  argv: string[];
  cwd(): string;
  env: Record<string, string | undefined>;
  exitCode: number | undefined;
  exit(code?: number): never;
};
