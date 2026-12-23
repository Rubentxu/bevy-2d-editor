# Procedural generator packages (TASK-215, C09)

Example generator packages installable through the generator
registry (`crates/editor-application/src/extension/generator.rs`).
Both produce the same platformer level fragment (ground +
floating platforms + patrolling enemy + pickups, mirrors of the
`kits/platformer` builders) deterministically from a seed, in the
two execution classes the registry supports:

- `platformer-native/` — manifest only; `entry` is the dispatch
  key `platformer_fragment`, implemented in-process by
  `editor-application` (installing it records a local trust
  decision; no code is loaded from disk).
- `platformer-sandbox/generator.ts` — authored TypeScript source
  of the sandbox twin; `generator.js` is its compiled mirror and
  the actual sandbox entry (`export async function generate(input)`),
  executed inside OpenSandbox via the `editor-code-mode` harness
  with deny-all egress.

Install (project dir must contain the kit, as with kits):

```sh
editor-scene-cli kit-install --project-dir <proj> --from kits/platformer
editor-scene-cli generator-install --project-dir <proj> --from kits/generators/platformer-native
editor-scene-cli generator-list --project-dir <proj>
editor-scene-cli generator-describe --project-dir <proj> --id gen.platformer.fragment
```

Both manifests declare no network or asset-write permissions, so
installing them needs no `--grant-*` flags. The sandbox manifest
caps `max_output_bytes` at the Code Mode envelope-tail transport
limit (1900 bytes); keep sandbox fragments small.

## Rig templates (TASK-216, C10)

Nine native-class generator packages — `rig-biped/`,
`rig-quadruped/`, `rig-serpentine/`, `rig-avian/`, `rig-aquatic/`,
`rig-reptile/`, `rig-arthropod/`, `rig-mechanical/`,
`rig-vegetation/` — each a manifest only (`gen.rig.<slug>`, entry
`rig_<slug>`, implemented in-process by
`editor-application` over the pure `editor-model` generators).
Executing one returns a serialized rig bundle (skeleton with
semantic bone roles + minimal slot rig + per-bone joint limits) as
the candidate, published atomically through C02 like any other
generator. Parameters are proportional integers (`size` plus the
per-template counts in each manifest's schema); only vegetation
is seed-sensitive. Bundles exceed the 1900-byte sandbox transport
cap, so these ship native-class only (declared, not a gap to
discover). Install example:

```sh
editor-scene-cli generator-install --project-dir <proj> --from kits/generators/rig-biped
editor-scene-cli generator-list --project-dir <proj>
```
