# Platformer kit (TASK-182)

Installable, local-only kit that ships a specialized platformer DSL
on top of the TASK-174 TypeScript SDK builders. There is no remote
registry and no network surface.

## Package layout

- `kit.json` — the versioned kit manifest (format below).
- `platformer.ts` — the specialized DSL: `playerController`,
  `enemyPatrol`, `player`, `platform`, `patrolEnemy`, `pickup`,
  `platformerDemoScene`, `platformerDemoDocument`,
  `requireKitPermission`.
- `assets/` — scene assets and component schemas copied from
  `examples/platformer-minimal/` (`characters/player`,
  `characters/enemy`, `environment/ground`, `effects/pickup`,
  `schemas/game.PlayerController`, `schemas/game.EnemyPatrol`).
- `demo.ts` — executable proof (see below).

## Manifest (`kit.json`)

The host implementation is Rust `extension::kit` in
`editor-application`; the manifest reuses the extension SDK types
for capabilities/permissions instead of defining parallel ones.

| Field | Meaning |
| --- | --- |
| `format_version` | Kit-manifest format the host must support (host: `1`). |
| `id`, `version` | Kit id (`kit.platformer`) and `MAJOR.MINOR.PATCH` version. |
| `required_domain_version` | Scene-domain version required (host writes `"0.1"`; exact match). |
| `dependencies` | Other kits or built-in extensions, with optional `min_version`. Unsatisfied ⇒ rejected. |
| `capabilities` | Extension capabilities (`commands`, `recipes`, …). |
| `permissions` | Declared permissions (`area`/`scope`): what the kit may touch. |
| `content.functions` | Names of the kit's DSL functions (`platformer.ts`). |
| `content.recipes` | Existing recipes the kit reuses (`platformer_jump`, `proximity_trigger` from `builtin.logic-recipes`). |
| `content.assets` | `{logical_path, path}` entries; `path` must stay inside the package. |

## Install / list / uninstall (CLI)

The kit source must already live **inside** the authorized
`--project-dir`; anything outside is denied (`permission_denied`).

```sh
editor-scene-cli kit-install --project-dir <dir> --from <dir-in-project>
editor-scene-cli kit-list --project-dir <dir>
editor-scene-cli kit-uninstall --project-dir <dir> --id kit.platformer
```

- Install registers the kit in the existing extension registry and
  persists its manifest at `kits/<id>.kit.json` in the project.
  Incompatible kits (bad format/domain version, missing dependency,
  duplicate id) are rejected with a structured error and install
  nothing. Existing scenes are never modified by install.
- Uninstall removes the registry entry and the persisted manifest.
  Scenes/assets created with the kit are ordinary documents and
  remain valid and untouched.
- The TypeScript SDK mirrors these as `EditorSdk.installKit`,
  `listKits`, `uninstallKit`, with error kinds `incompatible_kit`
  and `permission_denied`.

## DSL

Component types/defaults come from the `platformer-minimal` schemas
and assets, not invented shapes: `game.PlayerController`
(200/400), `game.EnemyPatrol` (60/150; the demo applies the example
scene's speed override 80), `editor.Transform2D/Sprite2D/Visible`.
`platformerDemoDocument(manifest)` refuses to build unless the
manifest declares `commands/write`.

## Demo proof

```sh
bld rust cargo build -p editor-application --bin editor-scene-cli
OUT=$(mktemp -d)
frontend/node_modules/.bin/tsc -p kits/platformer/tsconfig.json \
  --noEmit false --outDir "$OUT" --rootDir .
printf '{"type":"module"}\n' > "$OUT/package.json"
node "$OUT/kits/platformer/demo.js"
```

## Limits

- No GUI, no marketplace, no remote registry.
- Permissions are enforced at the install surface (source confined
  to `--project-dir`, compatibility/dependency rejection) and by
  the DSL guard for kit code that honours it; TypeScript kit
  functions run in-process with the host program, so the guard is
  not a sandbox against arbitrary code.
- The reserved store prefix `kits/` holds installed manifests
  (`<id>.kit.json`); do not stage kit sources under it.
