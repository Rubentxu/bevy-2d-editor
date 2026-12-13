# Specification — Texture Profiles (TASK-63, B20-08)

## Goal

Prepare pixel art and illustration textures through profiles recorded as
metadata on the original asset. The scene keeps referencing the original;
in this increment the profile changes only effective sampling parameters —
no pixels are transformed and no derived asset is produced.

## Metadata model

Profiles reuse the existing asset sidecar site: the JSON at
`resources/<id>.meta.json` (written by `import_asset_file`, shape
`AssetMeta { mime_type, size_bytes }` in `editor-bevy`). The profile is an
additional optional field; assets imported before this increment have no
field and keep loading unchanged (`#[serde(default)]`).

```text
texture_profile:
  source           asset file id of the original (e.g. "hero.png")
  fingerprint      sha256 hex of the source bytes at apply time
  profile          "pixel_art" | "illustration"
  profile_version  1
  derived          asset file id referencing a derived asset, when one
                   exists (omitted when none; never produced in this
                   increment)
```

Types live in `editor-model::texture_profile`
(`TextureProfileMetadata`, `TextureProfileKind`, `SamplerFilter`,
`compute_fingerprint`, `evaluate_texture_profile`). The fingerprint uses
the same SHA-256 hex encoding as the ADR-0041 reimport sidecars
(`editor_application::reimport::compute_fingerprint`).

## Identity rules

- The asset file id is the store path (`resources/<id>`). It never changes.
- The fingerprint is **not** an identity. It exists only to detect that
  the source changed underneath a recorded profile. Equal content under
  two ids stays two distinct assets; no resource is renamed by content.

## Effective sampling

| Profile | Effective sampler (preview) |
| --- | --- |
| none / cleared | Bevy global default (`ImageSampler::Default`) |
| `pixel_art` | `ImageSampler::nearest()` |
| `illustration` | `ImageSampler::linear()` |

Mapping (preview, Bevy 0.20.1): `editor-bevy` `preview_runtime`
`image_sampler_for` converts `SamplerFilter` to `bevy::image::ImageSampler`
and `decode_sprite_png` stamps it on the decoded `Image`. The decoded
pixel buffer is identical in every row; only `Image.sampler` differs.
One shared `Handle<Image>` per asset is kept (TASK-57 cache), so
applying, replacing, or clearing a profile queues a sprite-image
invalidation and the next resolution re-decodes the original with the
new sampler.

## Staleness detection

At resolution, the preview evaluates the recorded profile against the
current source bytes (`evaluate_texture_profile`):

1. **Source changed** — recorded fingerprint ≠ current SHA-256 →
   `source_changed`. The profile is not applied; the original renders
   with the default sampler.
2. **Derived missing** — metadata references `derived` but that asset is
   absent from the store → `derived_missing`. Same fallback.
3. Otherwise the profile applies (`applied: true`).

Detection never crashes and never silently shows the wrong image:
fallbacks warn on the console (`Sprite2D asset '…' texture profile not
applied (…)`) and are exposed to JS probes as
`get_texture_profile_diagnostics()` records
`{ asset, profile, profile_version, applied, filter, reason }`.
A missing/malformed `texture_profile` field degrades to "no profile"
(default sampler), so legacy sidecars always render.

## Authoring surface

Minimal surface, justified by where assets are edited today: the
Inspector edits `editor.Sprite2D.asset` as a text field
(`ComponentCard` → `ComponentEditor`). `ComponentCard` therefore renders
`TextureProfileControl` beside that field when a Sprite2D references an
asset. The control calls `get_texture_profile` / `set_texture_profile`
(`services/asset-files.ts`, bridge-registered in `engine-bridge.ts`),
which read-modify-write the existing sidecar preserving
`mime_type`/`size_bytes`. Applying a profile never mutates entity values
or the operation log; the scene graph is untouched.

## Persistence

The sidecar lives in OPFS next to the asset bytes, so save + reload
(full page reload included) preserves profiles and metadata exactly.
The scene document is unchanged by profiling: `Sprite2D.asset` still
names the original.

## Residuals (EXP-01)

- Real derived assets (scaled/compressed/packed variants) and their
  generation pipeline: the `derived` reference and missing-derived
  detection are in place so a future derived can be substituted while
  conserving the original.
- Compression and additional sampling controls (anisotropy, mip bias).
- Profile-version migration policy beyond recording the version.
