# Forest Adventure (TASK-201 / B15)

Videojuego platformer de 3 niveles construido **desde un proyecto
vacío usando solo interfaces públicas** de Bevy2D (servidor SDK
persistente `editor-sdk-server`: `create`, `entity-create`,
`component-set-field`, `asset-import`, `asset-create`,
`asset-paint-tile`, `runtime.launch/step`). Sin GUI y sin editar
crates del editor/core: todo lo que falta (gravedad, win/lose,
cámara, HUD…) está registrado en [DEFECTS.md](DEFECTS.md) con su
workaround.

## Construir desde cero (2 comandos)

```sh
bld rust cargo build -p editor-application --bin editor-sdk-server
python3 examples/forest-adventure/build_game.py            # build real
python3 examples/forest-adventure/build_game.py --dry-run  # solo el plan, sin servidor
python3 examples/forest-adventure/build_game.py --list     # alias de --dry-run
```

El script es determinista e idempotente: una corrida real borra los
artefactos que posee (`scenes/level*.scene.json`, `assets/`,
`resources/`, `project.json`, `assets-src/`) y reconstruye. Las
escenas y los PNGs son byte-idénticos entre corridas (los asset ids
de `asset-create` y timestamps de catálogo varían, como en el resto
del producto). `--project-dir DIR` permite construir en otro
directorio; `--server PATH` / `$EDITOR_SDK_SERVER` localizan el
binario si no está en el `target-dir` habitual.

## Verificar jugabilidad (1 comando)

```sh
bld rust cargo test -p editor-application --test forest_adventure
```

`crates/editor-application/tests/forest_adventure.rs` (vive en este
crate porque solo aquí el binario `editor-sdk-server` está
disponible vía `CARGO_BIN_EXE_…`, como en `differential_contract.rs`)
prueba sobre el runtime Bevy real, en tres adaptadores equivalentes
(headless-loader, persistente autorado-desde-vacío y export BSN
compilado):

- playthrough guionizado de L1 hasta **WIN** (3 pickups recogidos →
  score 1/2/3 en ticks 4/11/19; meta solapada en tick 21),
- caminos negativos: **LOSE por hazard** (tick 7) y **LOSE por
  enemigo** (idling, ≤ tick 40),
- **restart** = estado inicial restaurado (persistentes relanzados),
- **persistencia**: autorar → reiniciar servidor → `open` devuelve
  el mismo estado; relanzar reproduce el snapshot inicial,
- **export BSN de L1** compilado y ejecutado reproduce el resultado
  (con test de drift contra el emisor), y estructura completa de
  L1/L2/L3 (pickups 3/4/5, enemigo, hazard, meta, capa de tiles).

Regenerar el BSN tras cambiar L1:
`-- --ignored regenerate_level1_bsn`.

## Estructura

| Ruta | Contenido |
|---|---|
| `build_game.py` | Creador determinista desde vacío (única vía de autoría) |
| `scenes/level{1,2,3}.scene.json` | Los 3 niveles (terreno, plataformas, Player, Enemy, Pickups, Hazard(s), Goal) |
| `assets/levels/level{n}-tiles.asset.json` | Capa de tiles pintada vía `asset-paint-tile` |
| `assets-src/*.png` | PNGs procedurales 32×32 generados por el script |
| `resources/*.png` (+ `.meta.json`) | Texturas importadas vía `asset-import` |
| `project.json` | Catálogo del proyecto (escrito por el servidor) |
| `export/level1.bsn` | Export BSN Rust de L1 generado por el emisor público |
| `DEFECTS.md` | Sistemas ausentes del core, evidencia y workarounds |

## Diseño de niveles (condicionado por el runtime real)

Carriles planos con un salto de un tick (sin gravedad, D1): recoger
el pickup de suelo, saltar una vez a la línea aérea y=40, sobrevolar
enemigo/hazard, entrar en la meta. L1 (meta x=320, enemigo lento),
L2 (meta x=440, 4 pickups, enemigo más rápido) y L3 (meta x=560,
5 pickups, 2 hazards) escalan distancia, velocidad de patrulla y
recolectables. Detalle jugable verificado solo en L1; L2/L3 están
autoriados y asertados estructuralmente.

## Apertura en GUI

No ejecutada (sin navegador; el preview es wasm32 — DEFECT D10). La
carga nativa del documento por la sesión del servidor SDK está
probada en el test de persistencia.
