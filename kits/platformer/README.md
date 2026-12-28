# Platformer kit (TASK-182)

Installable, local-only kit that ships the platformer component
schemas/assets and declares the platformer primitives. There is no
remote registry and no network surface.

TASK-629 (RS-05): the TypeScript DSL (`platformer.ts`/`demo.ts` over
the retired `@bevy2d/editor-sdk` package) was removed. The same
primitives are provided by the Rust generator `gen.platformer.fragment`
(`crates/editor-application/src/extension/generator/platformer.rs`),
the kit lifecycle runs over `editor-scene-cli` envelopes, and the
demo proof is CLI-driven (see "Demo proof" below).

## Package layout

- `kit.json` — the versioned kit manifest (format below).
- `assets/` — scene assets and component schemas copied from
  `examples/platformer-minimal/` (`characters/player`,
  `characters/enemy`, `environment/ground`, `effects/pickup`,
  `schemas/game.PlayerController`, `schemas/game.EnemyPatrol`).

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
| `content.functions` | Historical DSL function names (Rust generator `gen.platformer.fragment` provides the primitives since TASK-629). |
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
- CLI envelopes carry the same decisions as structured
  `error.code` values (`incompatible_kit`, `permission_denied`,
  `not_found`); there is no TypeScript mirror any more (TASK-629).

## Primitives (Rust)

Component types/defaults come from the `platformer-minimal` schemas
and assets, not invented shapes: `game.PlayerController`
(200/400), `game.EnemyPatrol` (60/150; the demo applies the example
scene's speed override 80), `editor.Transform2D/Sprite2D/Visible`.
The Rust generator `gen.platformer.fragment` builds player/platform/
patrol-enemy/pickup fragments from these; scenes composed with the
kit are ordinary documents editable through CLI/Rust/GUI alike.

## Demo proof

CLI-driven since TASK-629: `scripts/agent-journey.sh` step 3
(`create-kit`) stages this package inside a temp project and runs
install/list/reject/deny/save/reopen/uninstall over
`editor-scene-cli` envelopes, then verifies the demo scene
(4 entities, same values the retired TS DSL built) still opens
byte-identical after uninstall. No TypeScript compiler involved.

## Limits

- No GUI, no marketplace, no remote registry.
- Permissions are enforced at the install surface (source confined
  to `--project-dir`, compatibility/dependency rejection). The
  retired TypeScript DSL guard (`requireKitPermission`) died with
  the TS kit; nothing in-process guards honest kit code, and no
  sandbox is claimed.
- The reserved store prefix `kits/` holds installed manifests
  (`<id>.kit.json`); do not stage kit sources under it.
