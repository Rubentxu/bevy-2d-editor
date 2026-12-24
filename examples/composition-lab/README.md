# Composition Lab (TASK-245 / R12)

Escenario técnico jugable construido **desde un proyecto vacío
con solo interfaces públicas** (servidor SDK persistente
`editor-sdk-server`: `create`, `entity-create`,
`component-set-field`, ops de rig `rig-create` /
`rig-generate-walk-clip` / `rig-add-instance` /
`rig-set-instance-bone-rotation` / `rig-select-instance`,
`runtime.launch/step`, `open`). Sucesor técnico de la demo
componible TASK-205, ahora consumiendo lo entregado por
TASK-241 (blueprint componible bípedo + criatura con semillas),
TASK-242 (Doctors) y TASK-244 (pirámide/inventario). Livingstone
queda aplazado. Sin editar crates del core durante la
aceptación: lo que la superficie pública no alcanza está en
[DEFECTS.md](DEFECTS.md) (CL1–CL10), no parcheado.

## Qué compone

Una sola escena, `composition-lab`, sobre el runtime de producto
(`gameplay-runtime`) con primitivas compartidas
(`game.PlayerController` speed 200 = 20 u/tick, jump_force 400;
marcadores por nombre `Pickup`/`Hazard`/`Goal`):

| Pieza | Instanciación en el Lab |
|---|---|
| **Explorador** | Entidad `Player` jugable + rig biped en el mismo documento (definición única, instancia `explorer_b` poseada aparte) |
| **Criaturas** | Dos instancias de la definición `game.EnemyPatrol` (`creature_a` barre [−240,0]; `creature_b` [−360,−240]), ambas llamadas `Enemy` (CL1) |
| **Mecanismo** | Gate de score (la meta exige **todos** los pickups) + hazard de suelo: saltar o perder |

| Guion | Resultado observable |
|---|---|
| `win.txt` | `outcome=win score=2/2 ticks=19` (exit 0) |
| `lose-hazard.txt` | `outcome=lose_hazard score=0/2 ticks=6` (exit 1) |
| `lose-enemy.txt` (idle) | `outcome=lose_enemy score=0/2 ticks=15` (exit 1) |
| `gate.txt` | `outcome=playing score=1/2 ticks=14` (exit 2; la meta sin pickup no gana) |
| `restart-win.txt` | R×5, `RESTART`, win → WIN tick 19 (contador reseteado) |

La composición de blueprints/derivados de TASK-241 se demuestra
en el test focal (adaptador 4): `gen.character.biped`,
`gen.character.creature` y `gen.rig.mechanical` se ejecutan
(semilla 42) y publican como derivados (`lab-explorer-42`,
`lab-creature-42`, `lab-mechanism-42`); las variantes comparten
**una** definición por personaje (TASK-235) y se materializan en
Bevy real (`spawn_rig_studio`) con FK y deformación coincidentes
con el modelo puro dentro de `RIG_RUNTIME_TOLERANCE`; re-posar la
variante del explorador no mueve la instancia fuente. Que esto
no sea consumible desde un script SDK/CLI es CL5/CL6.

## Reproducir

```sh
bld rust cargo build -p editor-application --bin editor-sdk-server
bld rust cargo build -p examples-bevy-harness --bin play-scene
python3 examples/composition-lab/build_lab.py   # desde vacío (17 pasos: 12 ops + 5 rig)
python3 examples/composition-lab/build_lab.py --dry-run   # solo el plan
python3 examples/composition-lab/verify.py      # 5/5 PASS vía play-scene
PKG_CONFIG_PATH=/tmp/alsa-shim.TD0FKx CARGO_TARGET_DIR=$PWD/target \
  bld rust cargo test -p editor-application --test composition_lab  # 13 passed, 1 ignored
```

`build_lab.py` es determinista e idempotente: dos corridas desde
vacío producen la escena byte-idéntica (md5
`ff59ca20630315d29213a568171cbbf3` en la corrida de aceptación).
El test focal prueba cuatro adaptadores: loader headless sobre
la escena commiteada (WIN/LOSES/gate/restart exactos + ambas
criaturas patrullando), runtime persistente SDK autorado desde
vacío con ops de rig y reapertura tras reinicio de servidor
(sesión nativa = la de la GUI), exportación BSN compilada
(`export/composition-lab.bsn`, 9 spawns por entidad, pin de
drift contra el emisor público; regenerar con
`-- --ignored regenerate_composition_lab_bsn`), y el testigo de
blueprints/derivados descrito arriba. El Doctor (TASK-242)
corre sobre el documento reabierto: exit 0, 0 hallazgos
bloqueantes, 17 advisories `naming_style` (CL7).

## OpenSandbox

**NOT_RUN en esta sesión (declarado).** El programa versionado
[opensandbox_program.js](opensandbox_program.js)
(`scene.create`+`scene.save`+`inspect`+`scene.get`) y el
procedimiento reproducible (`docs/code-mode-opensandbox.md`,
servidor propio loopback, sin fallback en host) quedan listos
para ejecutar; ninguna salida aquí observada proviene del
sandbox. La ejecución fuera del editor sí quedó probada por la
vía de producto (`play-scene` + BSN compilado).

## GUI

**Browser NOT_RUN.** Sin frontend construido en este worktree,
la preview wasm no se ejecutó. La carga/edición por la **sesión
nativa sí está probada**: autorar → WIN → reiniciar servidor →
`open` devuelve entidades y rig (1 definición, 2 instancias,
variante divergente) → relaunch con snapshot inicial idéntico.
Los personajes además se spawnean en Bevy real desde sus
blueprints (adaptador 4). Ninguna de las dos vías se declara
paridad GUI de navegador.

## Estructura

| Ruta | Contenido |
|---|---|
| `build_lab.py` | Creador determinista desde vacío (SDK persistente + rig ops) |
| `verify.py` | 5 casos `play-scene` con salida esperada asertada |
| `opensandbox_program.js` | Programa Code Mode (NOT_RUN en esta sesión) |
| `scenes/composition-lab.scene.json` | La escena jugable + rig del explorador |
| `scripts/*.txt` | Guiones WIN/LOSE/gate/restart versionados |
| `export/composition-lab.bsn` | Export BSN por entidad (9 spawns) |
| `DEFECTS.md` | Fricciones y límites CL1–CL10 con evidencia |
