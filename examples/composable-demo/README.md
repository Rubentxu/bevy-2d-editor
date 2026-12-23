# Composable Demo (TASK-205 / B15 successor)

Demostrador técnico **componible**: tres escenarios pequeños que
aislan piezas reutilizables del kit platformer sobre el runtime de
producto (`gameplay-runtime`), construidos **desde un proyecto
vacío con solo interfaces públicas**. No es un juego completo —
eso es Forest Adventure (TASK-201), que no se reabre; Livingstone
queda aplazado. Sin editar crates del core: lo que falta está en
[DEFECTS.md](DEFECTS.md) (propio; los D1–D10 de Forest se referencian,
no se duplican).

## Qué compone cada escenario

Primitivas comunes: `game.PlayerController` (speed 200 = 20 u/tick,
jump_force 400 = impulso +40 y en flanco de subida, sin gravedad),
`game.EnemyPatrol` (patrulla relativa al spawn, TASK-203) y los
marcadores por nombre `Pickup`/`Hazard`/`Goal` que el runtime
adjunta en construcción. `Ground`/`Platform*` son sprites
decorativos (sin colisión sólida, ver DEFECTS).

| Escenario | Pieza aislada | WIN (guion) | Fallo deliberado |
|---|---|---|---|
| `hop-pickups` | Salto sobre hazard + línea aérea de pickups | tick 11, score 2/2 | `lose_hazard` tick 6, 1/2 |
| `patrol-dodge` | Timing de un salto sobre carril patrullado | tick 15, score 2/2 | `lose_enemy` tick 11, 1/2 |
| `score-gate` | La meta exige **todos** los pickups | tick 15, score 1/1 | `lose_enemy` idle tick 15, 0/1; llegar sin pickup → `playing` |

## Reproducir (3 comandos)

```sh
bld rust cargo build -p editor-application --bin editor-sdk-server
bld rust cargo build -p examples-bevy-harness --bin play-scene
python3 examples/composable-demo/build_demo.py   # desde vacío (30 ops SDK)
python3 examples/composable-demo/verify.py       # 7/7 PASS vía play-scene
bld rust cargo test -p editor-application --test composable_demo  # 6 passed
```

`build_demo.py` es determinista e idempotente (30 ops
`create`/`entity-create`/`component-set-field`): dos corridas
producen escenas byte-idénticas (verificado por md5 en TASK-205).
`--dry-run` imprime el plan sin servidor. El test focal prueba los
tres adaptadores: loader headless sobre las escenas commiteadas,
runtime persistente SDK autorado desde vacío (hop-pickups, con
reapertura tras reinicio de servidor) y **exportación BSN
compilada** de los tres escenarios (`export/*.bsn`, pin de drift
contra el emisor público; regenerar con
`-- --ignored regenerate_composable_demo_bsn`). El score de un
pickup se observa un tick después del solape (el sistema de
pickup lee la posición pre-movimiento; comportamiento heredado,
ver DEFECTS).

## Vía OpenSandbox (SDK en sandbox)

El criterio «SDK en OpenSandbox» se ejecutó por la vía documentada
(`docs/code-mode-opensandbox.md`, TASK-189/195): servidor propio
loopback en puerto libre 18189 (imágenes locales ya presentes, sin
red), `editor-code-mode` con el programa versionado
[opensandbox_program.js](opensandbox_program.js)
(`scene.create`+`scene.save`+`inspect`+`scene.get`, 4 llamadas MCP)
sobre un proyecto vacío. Salida real 2026-12-24:
`outcome:"completed"`, `OPENSANDBOX_SCENE_SAVED entities=4`, y la
escena guardada jugada en el host:

```text
play-scene --scene <proj>/scenes/sandbox-hop.scene.json --inputs "R,R,R,R,R"
RESULT outcome=win score=1/1 ticks=5 player=(100,0) …   exit 0
```

Servidor parado por grupo al terminar; puerto 18189 libre,
`/sandboxes` vacío antes de parar y sin contenedores residuales
del servidor propio (filtro por imagen execd/node sin resultados).
Límite honesto: el programa compone vía `scene.save` de documento
completo (la superficie JS inyectada no envuelve ops granulares
`entity.create`); la autoría fina por entidad es la vía SDK
persistente de `build_demo.py`.

## GUI

**Browser NOT_RUN.** En este worktree no hay `frontend/dist` ni
`node_modules` (sin playwright local; el Chromium de
`~/.cache/ms-playwright` existe pero la preview wasm exige build
wasm + dev server, desproporcionado en paralelo). La carga por la
**vía de sesión nativa sí está probada**: el test de persistencia
autora desde vacío, reinicia el servidor, abre la escena con
`open` (misma sesión que usa la GUI) y relanza el runtime
reproduciendo el snapshot inicial exacto. No se declara paridad
GUI por inventario.

## Estructura

| Ruta | Contenido |
|---|---|
| `build_demo.py` | Creador determinista desde vacío (SDK persistente) |
| `opensandbox_program.js` | Programa Code Mode: escena jugable en OpenSandbox |
| `verify.py` | 7 casos `play-scene` con salida esperada asertada |
| `scenes/{hop-pickups,patrol-dodge,score-gate}.scene.json` | Los 3 escenarios |
| `scripts/*.txt` | Guiones WIN/LOSE/gate versionados |
| `export/*.bsn` | Export BSN por entidad de cada escenario |
| `DEFECTS.md` | Límites y defectos encontrados en esta demo |
