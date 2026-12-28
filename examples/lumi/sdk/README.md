# El despertar — variante SDK (TASK-558 / LUMI-04)

> **TASK-629 (RS-05): el productor TypeScript está retirado.**
> `build.mjs` (y el paquete `@bevy2d/editor-sdk`) ya no existen:
> el nivel lo produce hoy el consumidor Rust
> (`examples/rust-consumer`, binario `lumi-despertar`, TASK-624) y
> lo verifica esta misma carpeta por CLI (`verify-cli.mjs`, sin
> cambios de fondo). El resto de este documento queda como
> registro histórico de la ruta TS (operaciones, huecos H1–H10 y
> hash de escena), contrastado por `tests/lumi_rs03.rs`.

Nivel "El despertar" construido **desde un proyecto vacío por la
superficie pública del SDK** (transporte persistente
`editor-sdk-server`, TASK-194; compatibilidad SDK↔binario TASK-527)
y verificado **por CLI tras cerrar el servidor**
(`editor-scene-cli` + `play-scene`). Nada de JSON escrito a mano,
nada de escena terminada copiada, nada de siembra interna: cada
fichero de `project/` lo escribió una operación pública.

La vía GUI paralela es TASK-557 (`examples/lumi/sdk/` es solo esta
variante; no se toca `docs/uat/scenarios.yaml`, cuyo único escritor
es 557 — la entrada de escenario para esta ruta queda anotada en
"Integración pendiente").

## Especificación construida (roles = clave de correspondencia)

Mismo objetivo que la ruta GUI: suelo, tres plataformas elevadas,
tres semillas distintas, guardián que patrulla, puerta que solo
gana con las 3 semillas, tocar al guardián pierde, reinicio.

| Rol | id | Name | Posición | Datos |
|---|---|---|---|---|
| Lumi (jugador) | `lumi` | `Player` | (−320, 0) | `game.PlayerController` speed 200, jump_force 400; clip `reposo` |
| Suelo | `suelo` | `Ground` | (0, −40) escala 800×40 | clip `tierra` |
| Plataforma ×3 | `plataforma_1/2/3` | `PlatformA/B/C` | (−180, 80), (0, 120), (180, 80), escala 160×24 | clip `plataforma` |
| Semillas ×3 (distintas) | `semilla_1/2/3` | `Pickup` | (−160, 0), (−40, 40), (120, 40) | clip `semilla` |
| Guardián | `guardian` | `Enemy` | (240, 0) | `game.EnemyPatrol` speed 60, patrol_range 120; clip `enemigo` |
| Puerta | `puerta` | `Goal` | (320, 40) | clip `puerta` |

El arte es el atlas importado en TASK-556
(`examples/lumi/arte/lumi.png`, celdas de 32 px: reposo, paso,
salto, semilla, enemigo, tierra, puerta, plataforma), importado
aquí por `sdk.importAssetFile` y referenciado por clips de una
celda creados con `upsertAnimationClip`/`assignAnimationClip`. Las
semillas son tres entidades distintas (ids y posiciones propios);
comparten el `Name` `Pickup` por la regla de marcadores del runtime
— ver hueco H1.

Reglas (sistema de partida del runtime compartido, TASK-203):
ganar = solapar la puerta con 3/3 semillas recogidas; perder =
solapar al guardián patrullante; reinicio = relanzar la escena
(SDK) o token `RESTART` (`play-scene`). Física headless observada:
dt = 0.1 s/tick, velocidad 200 → 20 u/tick, salto +40 por flanco
de subida, patrulla 60 → 6 u/tick en origen ±120.

## Cómo construir y verificar

Prerrequisitos (pasos manuales obligatorios: solo estos dos; la
construcción en sí no exige ningún paso manual):

```sh
# Productor Rust (TASK-624):
bld rust cargo build -p editor-bevy \
  --bin editor-scene-cli --bin editor-sdk-server --bin play-scene
cargo run --manifest-path examples/rust-consumer/Cargo.toml \
  --bin lumi-despertar -- --project-dir <proj>
node examples/lumi/sdk/verify-cli.mjs       # CLI, servidor ya cerrado
```

(Histórico: `node examples/lumi/sdk/build.mjs` construía vía el SDK
TypeScript persistente; retirado en TASK-629.)

- `build.mjs` rehúsa un directorio no vacío; para repetir sobre el
  proyecto versionado: `--limpiar-propio` (borra solo las rutas que
  el constructor posee; se niega si hay entradas ajenas).
- `--con-huecos` añade sondas desechables (escena sonda con nombres
  distintos, capa de tiles, campo sin esquema): solo para proyectos
  temporales, porque no hay operación pública de borrado de
  escenas/assets que las limpie después.
- SDK empaquetado (TASK-527, histórico): `LUMI_SDK_PREFIX=...`
  cargaba el tarball npm `@bevy2d/editor-sdk`. Ese paquete está
  retirado (TASK-629): no hay release npm ni alias; los consumidores
  nuevos usan Rust/CLI/MCP/NDJSON (ver `examples/rust-consumer`).

## Construcción paso a paso (operaciones y duración)

Descubrimiento (proyecto vacío, solo superficie pública):
`validateCompatibility` (puerta TASK-527) →
`capabilities` (inventario v4: 114 entradas, 96 available) →
`listComponentSchemas` (6 builtin; sin `game.*`, hueco H2) →
`listLogicNodeTypes` (15 tipos) → `listGenerators` (0) →
`describeGenerator("gen.platformer.fragment")` → `not_found` (H3).

Construcción (52 operaciones cronometradas en la ejecución
versionada; suma 3272 ms, total de pared 3550 ms):

| Fase | Operaciones | ms/ops típico |
|---|---|---|
| Descubrimiento | validateCompatibility, capabilities, schemas, logic node types, generators, describe (fallo esperado) | 5–32 |
| Arte | `importAssetFile(lumi.png)` | 10 |
| Escena | `createScene(scenes/el-despertar.scene.json)` | 8 |
| Entidades ×10 | `createEntity` (Name/Transform2D/Sprite2D/Visible + `game.*`) | 8–10 c/u |
| Corrección | `setComponentField(lumi.jump_force 300→400)` + `getEntity` | 10, 5 |
| Clips | `upsertAnimationClip` ×6 + `assignAnimationClip` ×10 | 9–11 c/u |
| Inválidos | ver H4/H5 + sondas atómicas abajo | 5–10 |
| Runtime | `launchRuntime` (1ª vez 2809 ms: arranque del servidor; resto ~20 ms) + steps por tick + `closeRuntime` ×4 | — |
| Cierre | `getScene`/`openScene` finales + `close()` (apaga el servidor) | 5–8 |

Valores inválidos probados:

1. `setComponentField(speed="abc")` → **aceptado** (H4); el
   constructor restaura 200 por la misma operación y lo verifica.
2. `saveScene` con `expectedRevision` obsoleta → `revision_conflict`
   ("stored scene … has moved on; refusing to overwrite", exit 4);
   revisión y bytes del fichero idénticos antes/después.
3. `createEntity` con id duplicado (`lumi`) → `already_exists`;
   revisión y bytes idénticos antes/después.

## Verificación tras cerrar el servidor

`verify-cli.mjs` comprueba, solo con binarios CLI sobre la ruta
exacta `examples/lumi/sdk/project/scenes/el-despertar.scene.json`:
`get` (10 entidades; revisión = sha256 del fichero),
`open` ×2 (documentos idénticos: los ids se conservan entre
reaperturas del mismo proyecto), roles/nombres/posiciones/
referencias Sprite2D+clips y componentes `game.*` contra la tabla
de especificación, `entity-list`, y hashes del atlas
(`resources/lumi.png` == `examples/lumi/arte/lumi.png` + sidecar).
Sin procesos `editor-sdk-server` vivos al verificar (confirmado
con `pgrep`).

Salidas literales de `play-scene` sobre ese fichero exacto:

```text
RESULT outcome=win score=3/3 ticks=31 player=(300,40) scene=…/scenes/el-despertar.scene.json   (exit 0)
RESULT outcome=lose_enemy score=1/3 ticks=30 player=(280,0) scene=…   (exit 1)
RESULT outcome=playing score=1/3 ticks=34 player=(360,40) scene=…     (exit 2, puerta con 1/3 no gana)
RESULT outcome=win score=3/3 ticks=31 player=(300,40) scene=…         (exit 0 tras token RESTART)
```

Las mismas cuatro rutas se probaron antes por el runtime del SDK
persistente (`launchRuntime`/`stepRuntime`/`inspectRuntime` con
los campos aditivos `score`/`total_pickups`/`match_outcome`/
`outcome_tick`): win en tick 31 con 3/3, puerta solapada con 1/3
sigue `playing`, `lose_enemy` en tick 30, y relanzar la escena
restaura tick 0, score 0/3 y a Lumi en (−320, 0).

Repetibilidad: la escena construida es byte-idéntica en cinco
construcciones independientes (temporal con huecos vía `dist`,
temporal vía SDK empaquetado npm, proyecto versionado ×2 con
`--limpiar-propio` y temporal limpio nuevo):

```text
f6fb7f7788791d367b5bd46c52717bfb42d60d87b066d9518452b273737cd9a9
```

Entre proyectos independientes la correspondencia es por roles de
la tabla (mismos ids por construcción determinista en esta ruta;
la comparación contractual con la GUI de TASK-557 es por rol,
posición y reglas, no por id).

## Huecos de superficie pública encontrados

Cada hueco se intentó primero por la vía pública; lo que sigue es
la operación intentada y su salida literal. El intento asistido
(sonda desechable con `--con-huecos`) se conserva en los logs de
ejecución temporal para localizarlos.

- **H1 — Roles del runtime por nombre exacto.** Una sonda con
  entidades `Semilla`/`Guardian`/`Puerta` (mismos componentes que
  las válidas) produjo `total_pickups: 0`, guardián inmóvil en
  (200, 0) con `enemy_direction: null` tras 10 ticks, mientras
  `Enemy` sí patrulló (300→360). No hay componente público que
  marque recogible/enemigo/meta: los marcadores se siembran solo
  para `Name` exactamente `Pickup`/`Enemy`/`Goal`. Por eso las
  semillas comparten nombre y el guardián se llama `Enemy`
  (ids distintos: `semilla_1..3`, `guardian`).
- **H2 — Esquemas `game.*` invisibles y no registrables.**
  `listComponentSchemas` en proyecto vacío devuelve solo 6
  builtin (`editor.Locked/LogicBinding/Name/Sprite2D/Transform2D/Visible`);
  no hay operación SDK/CLI para registrar un esquema propio. Los
  componentes `game.PlayerController`/`game.EnemyPatrol` se
  aceptan igualmente al crear entidades (convención del runtime,
  descubierta ejercitándola), pero su contrato de campos no es
  descubrible por la superficie.
- **H3 — Generador de plataformas y galería inalcanzables desde
  vacío.** `listGenerators` → 0;
  `describeGenerator("gen.platformer.fragment")` →
  `{"kind":"not_found","message":"scene not found: gen.platformer.fragment"}`;
  no existe operación de *ejecutar* generador en el inventario ni
  en la CLI (solo install/list/describe/uninstall).
  `gallery-list` por CLI en proyecto vacío →
  `not_found: "gallery directory '<dir>/gallery' is not readable …
  (expected <root>/gallery/*.gallery.json)"`, y el cliente SDK no
  expone las operaciones gallery. La receta del encaje
  (`gen.platformer.fragment`) no es usable sin sembrar ficheros
  en el proyecto por fuera del SDK.
- **H4 — `component-set-field` no valida tipos.** Aceptó y
  persistió `"abc"` sobre números, tanto en
  `editor.Transform2D.translation.x` (−320 → `"abc"`, observado en
  ejecución de desarrollo) como en `game.PlayerController.speed`
  (200 → `"abc"`; en la sonda, `"rapido"` quedó almacenado). Un
  valor inválido así no falla: entra en el documento y el runtime
  lo sustituirá por su default al parsear.
- **H5 — Escalares negativos por `set-component-field`.**
  `--value -320` y `--value -5` → `kind:"usage"`,
  `"error: unexpected argument '-3' found"` (y `'-5'`): el argv
  CLI-parity no admite negativos para este campo, así que ni
  siquiera se puede *reparar* por esa op un valor negativo
  erróneo. Los negativos sí entran dentro del JSON de
  `createEntity`.
- **H6 — Sin operación pública para crear capas de tiles.**
  `asset-create` (rol level) + `asset-paint-tile` →
  `{"kind":"not_found","message":"scene not found: ground",…}`
  (la capa inexistente se reporta como escena no encontrada;
  exit 3). Pintar terreno exige sembrar la capa en el JSON del
  asset (prohibido aquí), así que el terreno son entidades
  `Ground`/`Platform*`, como en Forest.
- **H7 — Sin reinicio en el SDK.** El servidor persistente no
  expone método de restart y `TickInputState` solo admite
  left/right/jump: `stepRuntime({restart:true})` avanzó el tick
  31→32 con score 3 intacto (input ignorado en silencio). El
  reinicio de producto existe en `play-scene` (token `RESTART`,
  verificado arriba); por SDK el equivalente público es cerrar la
  sesión y relanzar la escena almacenada.
- **H8 — Snapshot por nombre y campos aditivos sin tipo.** El
  snapshot del runtime indexa entidades por `Name`: las tres
  `Pickup` colapsan en una sola entrada (el conteo exacto vive en
  `score`/`total_pickups`). Esos cuatro campos de partida llegan
  en el JSON pero no están declarados en el tipo TS
  `RuntimeSnapshot` del SDK.
- **H9 — Plataformas/aterrizaje fuera del runtime headless.** En
  esta ruta las plataformas son sprites sin cuerpo sólido y no
  hay gravedad: tras saltar, Lumi permanece en y=40 (así ganan las
  rutas de prueba). El "saltar y aterrizar" con gravedad es la
  ruta Play de editor (caracterizada en TASK-555), no verificada
  aquí. Los grafos lógicos tampoco despachan en headless
  (declarado en `examples/forest-adventure/DEFECTS.md` D7; esta
  escena no enlaza ninguno: las reglas las portan componentes +
  marcadores por nombre).
- **H10 — `project.json` ausente en el almacén CLI.** `createScene`
  y las ops de autoría escriben `scenes/` y `resources/`; el
  `project.json` solo aparece al crear un Scene Asset (visto en
  la sonda con huecos). La lectura CLI funciona sin él; que la
  GUI abra este directorio tal cual queda **NOT_RUN**.

## No verificado

- Play en GUI (gravedad/aterrizaje de la preview, TASK-555) y
  apertura del proyecto CLI en el editor (H10).
- Transporte MCP y WebMCP/Code Mode: no usados; la construcción
  va por el persistente y la verificación por la CLI spawn.
- Exportación BSN y replay sobre el documento creado: LUMI-05.
- Comparación fila a fila contra la escena GUI de TASK-557:
  pendiente de que 557 entregue; la tabla de roles de arriba es
  la correspondencia propuesta para esa comparación.

## Integración pendiente (no hecha aquí por coordinación)

- Entrada del escenario SDK en `docs/uat/scenarios.yaml` + spec
  focal que ejecute `build.mjs`/`verify-cli.mjs`: propietario
  único TASK-557; dejarla anotada hasta integrar ambas rutas.

