# Composition Gallery local (TASK-255 / PG09)

Galería **local y derivada**: cada `*.gallery.json` es una
vista sobre un paquete que ya existe en este repositorio
(kit C09, generador C09 o escena de ejemplo), verificada en
cada resolución contra el paquete vivo. No hay marketplace,
red, ni registro paralelo: instalar sigue pasando por el
registro C09, los conflictos los detecta `design_lens`
(TASK-232) y la procedencia del remix es `editor-model::remix`
(TASK-251).

| Entrada | Fuente existente | Qué demuestra |
|---|---|---|
| `gallery.platformer-kit` | `kits/platformer` (`kit.platformer`) | Kit instalable con recetas `platformer_jump` / `proximity_trigger` |
| `gallery.composition-lab` | `examples/composition-lab` (escena TASK-245) | Composición editable jugable: explorador + 2 criaturas + gate de score |
| `gallery.character-creature` | `kits/generators/character-creature` | Generador con parámetros `size`/`segments` y semilla obligatoria |
| `gallery.platformer-fragment` | `kits/generators/platformer-native` | Conflicto de dependencias: exige `kit.platformer` instalado |

Cada entrada es a la vez composición editable, receta,
ejemplo SDK y escenario de test (`test_ref` apunta al test
commiteado; si el fichero desaparece, la entrada deja de
resolver).

## Uso

```sh
# Descubrir (SDK = CLI = MCP por construcción)
editor-scene-cli gallery-list --project-dir <proj>
editor-scene-cli gallery-describe --project-dir <proj> --id gallery.composition-lab

# Previsualizar (no escribe nada; nombra cada bloqueo)
editor-scene-cli gallery-preview --project-dir <proj> --id gallery.platformer-fragment --seed 42

# Instanciar (revalida el preview antes de escribir; si hay
# conflicto de dependencias, el proyecto queda intacto)
editor-scene-cli gallery-instantiate --project-dir <proj> --id gallery.platformer-kit
editor-scene-cli gallery-instantiate --project-dir <proj> --id gallery.platformer-fragment --seed 42

# Remixear la escena como copia independiente con procedencia
editor-scene-cli gallery-remix --project-dir <proj> --id gallery.composition-lab \
  --target-path scenes/composition-lab-remix.scene.json \
  --new-scene-id composition-lab-remix --author agent:gallery
```

`--gallery-root` selecciona el checkout local que contiene
`gallery/`, `kits/` y `examples/`; por defecto es el propio
`--project-dir`. En CLI la raíz debe vivir dentro del
proyecto (misma regla de autorización que `kit-install`,
TASK-182); en SDK la raíz la autoriza el proceso llamante.

## Corpus ejecutable en PipelineK (TASK-272)

Cada entrada se ejecuta además como fixture del pipeline en
`crates/editor-application/tests/gallery_corpus.rs` (stage
`gallery-corpus` de `pipelines/gates/contracts.pipeline.kts`):
resolución contra el paquete vivo, preview sin escrituras,
instanciación sobre un proyecto temporal con aserción de estado y
roundtrip básico. Si un paquete vivo deriva (p. ej. cambia su
versión), la entrada deja de resolver en el corpus y el fallo la
nombra, igual que en la galería. El coste warm y el presupuesto
viven en `tools/pipeline-inventory/budget-baseline.json`
(`galleryTotal`, leg `gallery_corpus`); el método y las mediciones
están en `docs/testing/pyramid.md` (TASK-272).

## Superficies y límites declarados

- **SDK/CLI/MCP/Code Mode**: implementados sobre un único
  núcleo (`SceneService::gallery_*`); los pasaportes
  `gallery.list|describe|preview|instantiate|remix` declaran
  `[Cli, Sdk, Mcp, CodeMode]`.
- **GUI/WebMCP: NOT_RUN.** Sin handler en el puente de
  navegador (misma excepción declarada que TASK-249); no hay
  panel de galería en `editor-bevy` todavía.
- **Licencia**: verbatim del manifiesto; nunca inventada.
  Las entradas de este repo registran `MIT OR Apache-2.0`
  (textos en la raíz). En el remix se copia la licencia que
  la escena declare en su `extension_data`, o `None`.
- **Grants**: la instanciación usa grants deny-all por
  defecto; un paquete que declare permisos falla tipado en
  la instalación (escalada de grants: NOT_RUN).
- **Remix vinculado: NOT_RUN** en la galería (las escenas
  no son assets de catálogo; el remix vinculado vive en
  TASK-251 sobre `SceneAssetDocument`).
