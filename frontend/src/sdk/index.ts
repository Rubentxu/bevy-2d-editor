/**
 * TypeScript authoring SDK for editor scenes (TASK-174).
 *
 * Consuming code:
 *   import { scene, entity, transform2D, placeInstance } from "./index.js";
 *   import { EditorSdk } from "./index.js";
 *
 * `EditorSdk` is transport-agnostic. Node.js programs back it with
 * the spawn transport from `./cli-transport.js` (imported explicitly,
 * never re-exported here so the browser bundle stays Node-free).
 * Wire types are derived from the Rust contract documented in
 * `types.ts`; nothing here invents a parallel format, and there is
 * no DSL parser — the fluent builders in `builders.ts` are the DSL.
 */

export * from "./builders.js";
export * from "./client.js";
export * from "./errors.js";
export * from "./game.js";
export * from "./types.js";
