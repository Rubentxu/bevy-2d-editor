# TASK-559 [LUMI-05] — Jugar y exportar exactamente la escena creada en cada recorrido

Comparativa cruzada de las dos escenas versionadas de
«El despertar»: la construida por SDK (TASK-558) y la construida
por GUI con repetición asistida (TASK-557, reejecutada y capturada
aquí). Cada escena se juega y se exporta **desde su propio
artefacto** por `play-scene --scene`, por BSN y por replay; la
escena SDK además se abre en la GUI por control visible.

**Veredicto: el recorrido completo NO queda en verde.** Hay
etapas necesarias `NOT_RUN` o rotas (apertura GUI del directorio
SDK tal cual, victoria visible en Play GUI, reinicio
Stop→Play en GUI, BSN jugable de la escena GUI, victoria
headless de la escena GUI). Por AC3, una etapa necesaria
`NOT_RUN` impide dar verde al recorrido; lo que sigue distingue
lo verificado de lo bloqueado, con la evidencia de cada intento.

## Revisiones observadas e identidad de artefactos

- HEAD en toda la corrida: `6405b031d520f64574269758d435ecc29fac94fe`
  (`chore(backlog): start 559+570`); sin commits nuevos durante
  la ejecución.
- El árbol de trabajo ya venía sucio (262 ficheros con cambios
  sin commitear ajenos a esta tarea, incluida la zona de
  catálogo/picker de TASK-570 en curso:
  `frontend/src/components/addComponentCatalog.ts`,
  `AddComponentButton.tsx`, `frontend/src/sdk/client.ts`).
  Todo lo observado en GUI y binarios corresponde a ese árbol,
  no solo a HEAD. En particular, el sondeo puro de catálogo de
  la ruta B muestra el texto-hint nuevo del árbol («Collectible,
  goal or hazard? They need no component…») pero el resultado
  sigue siendo `No matches` para «patrol» (ver §5).
- Binarios recompilados al inicio de la tarea con
  `bld rust cargo build -p editor-bevy --bin editor-scene-cli
  --bin editor-sdk-server --bin play-scene --bin
  editor-playtest-cli` (31 s, verde).

| Artefacto | Ruta | sha256 / revisión |
|---|---|---|
| Escena SDK | `examples/lumi/sdk/project/scenes/el-despertar.scene.json` | `f6fb7f7788791d367b5bd46c52717bfb42d60d87b066d9518452b273737cd9a9` (= revisión CLI) |
| Escena GUI (capturada) | `examples/lumi/gui/project/scenes/el-despertar.scene.json` | `4e03dc584e965618d4ca50eb49f41895aca9881ec93f19e8f21f0533220fb761` (= revisión CLI) |
| BSN SDK (codegen) | `examples/lumi/export/el-despertar-sdk.bsn` | `11cd024f03419922a5bfce49ccf4975dbd8f1ec96bf9490831ff99dba4f68c29` |
| BSN GUI (codegen) | `examples/lumi/export/el-despertar-gui.bsn` | `301138d0dae23ef579d76d8cb7f7d853c510bb1d08878951698382b004af3995` |
| Export Rust GUI (modal) | `examples/lumi/gui/export/el-despertar.scene.rs` | `1755e36cdf88bf33e7d1d59940dc1217fc18d6178f78ffbd4b08c7f835713705` (11360 chars) |
| Export Rust de la escena SDK desde GUI | (solo log de la spec, no versionado) | `b20f0a72ecba50bc218d3970d32e05709b818983183880acd375c2b18da2599b` (14338 chars) |
| `lumi.png` (ambos proyectos) | `examples/lumi/arte/lumi.png` ≡ `…/resources/lumi.png` | `3918f59eccd0ba5efac78b13f072d9fd49b954939a10f245209d2895c53ff336` |

Procedencia: la escena GUI no dejó artefacto persistido en
TASK-557 (vive en OPFS del perfil efímero; su spec guardaba en
OPFS sin corrida verde del tail). Aquí se reejecutó la
repetición asistida de 557 como **tramo asistido declarado**
(spec `frontend/tests/task559-lumi-cross.spec.ts`, test B,
puerto propio 53159) y el documento post-guardar/reabrir se
persistió leyendo el snapshot (lectura `get_scene_snapshot`,
patrón establecido en 557; el proceso de test escribe el
fichero, la GUI guarda en OPFS). `resources/lumi.png` +
sidecar del proyecto GUI se añadieron después por la operación
pública `asset-import` de la CLI sobre el mismo
`examples/lumi/arte/lumi.png` que la GUI importó durante la
corrida; el documento de escena no cambió (mismo sha256).

## Tabla comparativa fila a fila contra la especificación objetivo

Objetivo (objetivo.md vía TASK-557/558): suelo, tres
plataformas elevadas, tres semillas **distintas**, guardián que
patrulla, puerta que solo gana con 3/3, tocar al guardián
pierde, reinicio. «SDK» y «GUI» son el contenido exacto de los
dos documentos versionados.

| Fila | Objetivo | SDK (doc exacto) | GUI (doc exacto) | Veredicto |
|---|---|---|---|---|
| Jugador: rol/pos | Actor en el suelo a la izquierda | `Player` (−320, 0), `game.PlayerController` 200/400 | `Lumi` (−300, −138), `game.PlayerController` **220**/400, escala 2×2 | Equivalente en rol; velocidad distinta (220 = default del esquema creado en GUI, no valor fijado) |
| Suelo | Superficie continua | `Ground` (0, −40), escala 800×40, anchor `BottomCenter`, clip `tierra` | `Suelo` (0, −190), escala 6.8×0.4 (quad 100 px), tinte marrón, sin asset | Equivalente geométrico a su escala; representación distinta |
| Plataformas ×3 | Elevadas escalonadas | `PlatformA/B/C` (−180,80)/(0,120)/(180,80), 160×24, clip `plataforma` | `Plataforma1/2/3` (−200,−102)/(−40,−22)/(130,48), 1.7×0.24, tintes, sin asset | Equivalente en layout relativo; sin arte en GUI |
| Semillas ×3 distintas | Tres recogibles distintas | 3 entidades `Pickup` (−160,0)/(−40,40)/(120,40), mismo clip `semilla`, ids propios | 3 entidades `Pickup` (−200,−58)/(−40,22)/(130,92), **tintes distintos**, sin asset/clip, ids `ent_…` | Distintas solo por id/posición (+tinte en GUI); comparten nombre `Pickup` por el marcador exacto (H1) |
| Guardián | Patrulla y al tocarlo se pierde | `Enemy` (240, 0), `game.EnemyPatrol` 60/120, clip `enemigo` | `Enemy` (200, −138), `game.EnemyPatrol` 60/**110**, tinte rojo, sin clip | Equivalente; rango de patrulla distinto (110 = default de esquema GUI) |
| Puerta | Gana solo con 3/3 | `Goal` (320, 40), clip `puerta` | `Goal` (315, −122), 0.64×1.28, tinte azul | Equivalente en rol; **posición vertical incompatible con headless** (ver §4) |
| Reglas jugables | 3/3 gana, guardián pierde, reinicio | Componentes `game.*` + nombres exactos `Pickup/Enemy/Goal` | Ídem tras asistencia (esquemas creados en GUI + renames mágicos) | Mismo mecanismo; en GUI exige conocimiento oráculo (557 G1/G2) |
| Referencias de arte | Atlas LUMI por celda | 6 clips (reposo/semilla/enemigo/tierra/puerta/plataforma), 120 ms, loop, celdas del atlas | 1 clip: solo Lumi (`reposo`, 3600000 ms, sin loop, celda 0); el resto quads tintados `asset:""` | **Pérdida GUI**: sin offset de celda en la UI de clips (557 G-cell) |
| Identidad del documento | Un proyecto, una identidad | `scene_id:"el-despertar"`, `version:"0.1"`, ids cortos estables, byte-idéntica en 5 construcciones (558) | `scene_id:"default"` pese a guardarse como «El despertar», `version:"1"`, ids `ent_<ts>_<rand>` nuevos en cada construcción | **Pérdida GUI**: el nombre de guardado no llega a `scene_id` |
| Componentes por entidad | Mínimos del runtime | Name/Transform2D/Sprite2D/Visible (+`game.*`) — con `editor.Name` | Transform2D/Sprite2D (+`game.*`) — **sin `editor.Name` ni `Visible`**; el nombre vive solo en `entity.name` | **Pérdida GUI con efecto**: el codegen BSN lee `editor.Name` y emite sin `Name()` (§3) |
| Persistencia CLI | CLI lee la ruta exacta | `get/open/entity-list` ✓ revisión = sha256 | `get/open` ✓ revisión = sha256, sin `project.json` ni carpeta `resources/` previa | Equivalente en lectura CLI (H10 no afecta a la CLI) |

## 1. Recorrido A — escena SDK jugada/exportada desde la GUI

Spec: `frontend/tests/task559-lumi-cross.spec.ts` test A
(puerto 53159, perfil vacío, solo controles visibles).

- **Intento 1 (directorio tal cual, sin `project.json`): la GUI
  lo rechaza.** Importada por File → Import Project Backup…
  una copia zip del proyecto versionado (con manifest válido),
  la GUI muestra literalmente:

  ```text
  Import project backup failed: BackupError: Backup has no project.json; refusing to import a project without one Nothing was imported.
  ```

  y el snapshot queda en 0 entidades. El hueco H10 de TASK-558
  queda confirmado en pantalla real: no existe ruta pública
  visible para abrir en la GUI un directorio creado por
  SDK/CLI. (Captura `/tmp/task559-shots/01-sdk-import-as-versioned.png`
  y toast visible también en `02-sdk-opened-edit.png`.)
- **Intento 2 (asistido declarado):** el proceso de test
  envuelve los *mismos* ficheros SDK más `backup-manifest.json`
  y un `project.json` mínimo fabricados fuera del producto; el
  control visible de importación los valida y restaura
  («Imported project backup: 4 file(s) restored»). La escena
  abre con las 10 entidades y filas exactas del documento SDK
  (ids `lumi`, `suelo`, …; nombres `Player`, `Pickup`×3,
  `Enemy`, `Goal`; posiciones y `game.*` 200/400 y 60/120
  intactos) — log `TASK559[sdk-opened-in-gui]`.
- **Play en GUI:** entra en modo Play (barra PLAY/Stop), pero
  el render es ilegible: las celdas del atlas se estiran a la
  escala de cada entidad (el suelo 800×40 se ve como una banda
  naranja difusa; captura `04-sdk-play-jump.png`). Las lecturas
  de píxeles no demuestran desplazamiento limpio
  (`rectPresence` count 42470 antes y después de andar;
  centroides 3.63 → −5.20; `findLumiHead` (x≈−0.7, y≈24.4) →
  (x≈−38.6, y≈40.6) tras el salto: valores registrados, no una
  victoria/derrota). Sin superficie de victoria ni derrota.
  **Declarado como evidencia débil**: Play se ejecutó sobre la
  escena exacta, pero el movimiento observable quedó
  inconcluso por el render estirado.
- **Exportación desde la GUI:** File → Export Rust… produce
  14338 caracteres (log `TASK559[sdk-export-rust]`,
  sha256 `b20f0a72…`, contiene `Player`). Ese `.rs` no se
  versionó (solo hash en log) y, por el mismo exportador
  verificado en la ruta B (§3), su forma no es BSN jugable por
  `play-scene --bsn`.
- La escena SDK sí se juega/exporta completa por CLI/headless:
  §4 (`verify-cli.mjs` reejecutado en verde en esta corrida).

## 2. Recorrido B — escena GUI leída por CLI/play-scene y exportada

Spec: mismo fichero, test B (perfil vacío, controles visibles;
pureza sondeada y asistencia declarada como en 557).

- Construcción: 10 entidades con la tabla LEVEL de 557,
  `lumi.png` importado por el control Sprite2D y clip `reposo`
  en Lumi; patrulla del guardián observable en Play
  (`TASK559[gui-patrol]`: centroide 248.07 → 223.94, `patrolMoved:true`);
  conducción a x≈−100 lograda (`walked: {x:-135.8, y:-122.8}`);
  sin superficies de victoria/derrota en pantalla
  (`winSurface:false, loseSurface:false`, GAP-PIN como en 557);
  **Stop→Play no respawnea**: cabeza tras reiniciar idéntica a
  la de fin de partida (`restartHead == playEndHead ==
  {x:-135.8, y:-122.8}`, spawn en x=−300).
- Guardar/reabrir: File → Save «El despertar», Export Rust…
  (ver §3), reload, Load Project: 10 entidades, mismos ids,
  nombres `[Enemy, Goal, Lumi, Pickup, Pickup, Pickup,
  Plataforma1, Plataforma2, Plataforma3, Suelo]`,
  `game.PlayerController`/`game.EnemyPatrol` sobreviven.
  Esta vez el tail guardar/reabrir **sí** ejecutó en verde
  (en 557 quedó codificado sin corrida verde).
- Documento capturado: ver tabla de identidad (§0). La CLI lo
  lee sin `project.json`:

  ```text
  {"command":"get","entity_count":10,"name":"El despertar","ok":true,"path":"scenes/el-despertar.scene.json","revision":"4e03dc584e965618d4ca50eb49f41895aca9881ec93f19e8f21f0533220fb761","scene_id":"default","size_bytes":9657,"version":"1"}
  ```

## 3. Conversión a BSN: tres superficies, tres resultados (AC1)

| Superficie | Forma | SDK | GUI |
|---|---|---|---|
| Codegen por entidad `emit_bsn_source_from_document` (TASK-342, el `play_scene_bsn.rs`) | `spawn_*` + `bsn_list!{}` jugable por `play-scene --bsn` | ✓ **Idéntico a la escena** en win/lose/incompleta/reinicio (mismos RESULT, §4). Emite `Name("Pickup")` etc. porque el doc trae `editor.Name` | ✗ **Pierde los marcadores por nombre**: emite sin ninguna línea `Name(...)` (el doc GUI no trae `editor.Name`; el emisor no lee `entity.name`). Resultado: el jugador se mueve igual (mismo `(316,102)`), pero `score=0/0` siempre; lose por `EnemyPatrol` en tick 22 (escena: 25) |
| Dialecto asset `export_to_bsn_text` (botón BSN del ProjectAssetBrowser) | `bsn!{#id …}` parseable por `play-scene --bsn` | Ambas escenas: exporta sin error y `play-scene` lo ejecuta, pero **sin marcadores**: un tick `R` deja `score=0/0` (SDK: `(−320,0)→(−300,0)`, sí se mueve; GUI: `(-300,-138)→(-278,-138)`). Ninguna partida puede ganar/perder por marcador vía este dialecto | Ídem; además ni siquiera nombra a las entidades (solo anclas `#ent_…`, sin `Name("Lumi")`) |
| Export Rust… de la GUI (`export_code`, modal) | `.rs` con `spawn_scene` | Valor de nombre preservado (14338 chars desde la escena SDK abierta en GUI) | **Sí emite `Name::new("Lumi"/"Pickup"/"Enemy"/"Goal")`** (verificado en el fichero versionado), pero la forma **no es BSN jugable**: `play-scene --bsn examples/lumi/gui/export/el-despertar.scene.rs` → exit 3 (`cannot parse BSN … UnexpectedToken … expected: "identifier starting with 'b'"`). Además tipa los campos de esquema de usuario como `String` en las structs generadas y aun así inserta valores numéricos |

Conclusión AC1 parcial: la conversión GUI→documento de juego
existe y es trazable por interfaces públicas (snapshot →
fichero → CLI/`play-scene --scene`, con revisión = sha256).
La conversión a BSN **jugable** solo cierra hoy componiendo
codegen (API pública del crate, patrón TASK-342) sobre el
documento SDK; para el documento GUI el mismo codegen pierde
equivalencia por la ausencia de `editor.Name`. El dialecto de
asset-export y el Export Rust de la propia GUI no producen un
mundo jugable equivalente para ninguna de las dos escenas.

Los BSN codegen versionados se regeneran con
`bld rust cargo test -p editor-bevy --test task559_lumi_cross -- --ignored regenerate_task559_bsn`
y quedan fijados por `crates/editor-bevy/tests/task559_lumi_cross.rs`.

## 4. Jugar escena y BSN: victoria, derrota, incompleta, reinicio (AC2)

Fijado en `crates/editor-bevy/tests/task559_lumi_cross.rs`
(6 tests en verde; el de regenerar BSN va aparte, §3).
Entradas literales por ruta en el test (`sdk_scripts()` /
`gui_scripts()`; scripts derivados por traza: paso = velocidad ×
dt 0.1, salto +40 por flanco nuevo de `RJ`, recogida
`|dx|,|dy| < 16`, solape de partida `< 32`).

| Ruta | Victoria 3/3 con meta | Derrota | Incompleta | Reinicio |
|---|---|---|---|---|
| SDK escena | ✓ `win score=3/3 ticks=31 player=(300,40)` exit 0 | ✓ `lose_enemy score=1/3 ticks=30 player=(280,0)` exit 1 | ✓ `playing score=1/3 ticks=34 player=(360,40)` exit 2 (en la puerta con 1/3 no gana) | ✓ `RESTART` + win, traza `restart score=0 outcome=playing`, exit 0 |
| SDK BSN codegen | ✓ idéntico RESULT | ✓ idéntico | ✓ idéntico | ✓ idéntico |
| GUI escena (headless) | ✗ **imposible**: recoge 3/3 en tick 19 (`player=(118,102)`) pero la puerta está en `(315,-122)` y sin gravedad no hay descenso; al llegar a su x (`(316,102)`) sigue `playing score=3/3 ticks=28` exit 2 | ✓ `lose_enemy score=0/3 ticks=25 player=(250,-138)` exit 1 | ✓ `playing score=2/3 ticks=12 player=(-36,22)` exit 2 | ✓ token `RESTART`: traza `restart score=0 outcome=playing` y recollección 2/3 |
| GUI BSN codegen | ✗ imposible y además sin marcadores: `playing score=0/0 ticks=28 player=(316,102)` | ✓ por componente: `lose_enemy score=0/0 ticks=22 player=(184,-138)` exit 1 (tick distinto: 22 vs 25) | ✓ `playing score=0/0 ticks=12` | ✓ token `RESTART` (mundo 0/0) |

Sensibilidad (AC2, «cambiar una semilla de sitio debe alterar
la traza»): mover la tercera semilla fuera de alcance en una
copia temporal cambia el RESULT esperado en **ambas** escenas
— SDK: el guion ganador pasa a `playing score=2/3 ticks=31
player=(300,40)` exit 2; GUI: el guion de colección pasa a
`playing score=2/3 ticks=28 player=(316,102)` — fijado en
`moving_one_seed_changes_the_expected_trace`.

Nota de física: la victoria imposible de la escena GUI en
headless no es un error de script: es la divergencia Play
(gravedad/arco, TASK-555) vs headless (sin gravedad ni
descenso). El layout GUI es jugable en principio en la preview
con gravedad (en 557 la conducción por teclado no logró
coleccionar; en esta corrida se condujo y se patrulló, sin
intento completo de colección 3/3 por teclado).

## 5. Pérdidas de equivalencia por recorrido

### Recorrido SDK (hacia GUI)

1. **Sin `project.json` no hay apertura GUI** (H10 confirmado
   en pantalla, §1): la única ingesta visible de proyecto
   completo rechaza el directorio. La apertura lograda exige
   fabricar manifest + `project.json` fuera del producto.
2. **Play GUI ilegible para esta escena**: las celdas del
   atlas se estiran a la escala de entidad; el suelo 800×40
   es una banda difusa y la evidencia de movimiento por
   píxeles quedó inconclusa (§1). Sin superficies win/lose.
3. **Export Rust GUI no jugable**: produce `.rs` con nombres,
   pero `play-scene --bsn` no puede ejecutarlo (exit 3,
   verificado sobre el `.rs` de la ruta B, mismo exportador).

### Recorrido GUI (hacia CLI/BSN/headless)

1. **Pureza rota**: buscar «patrol» en Add Component sigue
   dando `No matches` en proyecto construido desde vacío
   (log `TASK559[pure-catalog-probe]`; el desplegable sí
   muestra ya el hint de nombres exactos del árbol de
   TASK-570 en curso, pero ningún componente de gameplay
   descubrible). La escena capturada es la **repetición
   asistida** de 557: esquemas `game.*` creados con ids/campos
   oráculo y renames a `Pickup/Enemy/Goal`.
2. **Identidad débil**: `scene_id:"default"` tras guardar como
   «El despertar», `version:"1"`, ids `ent_<ts>_<rand>` no
   reproducibles entre construcciones (la ruta SDK es
   byte-idéntica en 5 construcciones, TASK-558).
3. **Sin `editor.Name`**: el codegen BSN pierde `Name()` y con
   él los marcadores `Pickup`/`Goal` (score 0/0 en BSN, §3);
   el loader `--scene` sí preserva el nombre desde
   `entity.name`, así que la pérdida es específica de la
   conversión BSN, no del documento.
4. **Victoria headless imposible por layout** (§4): semillas
   en escalera ascendente y puerta abajo sin descenso
   headless. La misma escena es la que en GUI Play tiene
   gravedad; son dos físicas distintas (TASK-555).
5. **Play GUI sin desenlace visible ni reinicio correcto**:
   sin banner/HUD de victoria/derrota y Stop→Play reanuda en
   la posición de fin de partida (§2). El reinicio correcto
   observado vive en el token `RESTART` headless y en el
   atajo de documento sucio de 557, no en el control visible.
6. **Arte parcial**: solo Lumi lleva `lumi.png` + clip
   `reposo` (3600000 ms, sin loop); semillas, guardián,
   puerta y plataformas son quads tintados sin enmarcar su
   celda del atlas.
7. **Valores por default**: `speed=220` y `patrol_range=110`
   son los defaults con los que se crearon los esquemas en la
   GUI asistida (557), no valores fijados desde el objetivo;
   la SDK fijó 200 y 120.

### Comunes

8. **Marcadores por nombre exacto** (`Pickup`/`Enemy`/`Goal`)
   en ambos recorridos: las «tres semillas distintas» solo se
   distinguen por id/posición (y tinte/clip), nunca por un
   componente de recogible descubrible.
9. **Tres dialectos de exportación sin equivalencia entre
   sí** (§3): codegen jugable, asset-export parseable sin
   marcadores, Export Rust con nombres pero forma no jugable.

## 6. Replay sobre el documento correcto (AC3)

Fijado en `crates/editor-application/tests/task559_lumi_replay.rs`
(3 tests en verde) y ejecutado además con el binario compilado
`editor-playtest-cli` sobre replays persistidos en
`target/task559-replays/` (salida de build, no versionados):

- Cada documento graba su replay (SDK: 31 ticks del guion
  ganador; GUI: 28 ticks del guion de colección) con
  fingerprint propio `doc-world-v1:` (SDK
  `3aa40d274cd6497380d2fd287ec56c0aa77ea3777d41c3eeb3a18ae29920df93`;
  GUI `28630c7e7b8742c1e99482d6f7e4f8652d0c3e28afa18b65f571a25f38152ac2`).
- Verificación sobre su propio documento: `verified`
  (binario, exit 0; SDK `ticks_verified=31`,
  `final_digest=895cb289…`; GUI `ticks_verified=28`,
  `final_digest=b5b6d1ad…`; digest `sha256-canon-v1`).
- Verificación cruzada (replay SDK sobre documento GUI y
  viceversa): rechazada tipada antes de ejecutar tick alguno:

  ```text
  {"error":{"code":"world_mismatch","message":"world fingerprint mismatch at tick 0: expected doc-world-v1:3aa40d27…, actual doc-world-v1:28630c7e…"},"ok":false}
  ```

  exit 2 en la CLI, nunca un veredicto verificado.
- Divergencia localizada: un input manipulado en el tick 2 de
  un replay bueno sobre su documento correcto produce
  `outcome=diverged` con `first_divergent_tick=2`
  (`InspectionOutcome::Diverged`), no un fallo silencioso.
- **NOT_RUN**: la reproducción de replay en la GUI (panel de
  scrub) no existe como superficie (declarado en
  `playtest_cli`: «Replay GUI playback is NOT_RUN»); la
  verificación es headless sobre los sistemas compartidos.
  Junto a las etapas de GUI de §1–§2, esto impide el verde
  del recorrido completo.

## 7. Salidas literales decisivas

```text
$ node examples/lumi/sdk/verify-cli.mjs        (reejecutado en esta corrida, exit 0)
TASK558CLI[play-scene.win] {…, "exit":0, "lines":["RESULT outcome=win score=3/3 ticks=31 player=(300,40) scene=…/scenes/el-despertar.scene.json"]}
TASK558CLI[play-scene.lose-enemy] {…, "exit":1, … "RESULT outcome=lose_enemy score=1/3 ticks=30 player=(280,0) …"}
TASK558CLI[SUMMARY] {…, "scene_sha256":"f6fb7f7788791d367b5bd46c52717bfb42d60d87b066d9518452b273737cd9a9", …}
TASK558 CLI VERIFY PASS

$ ./target/debug/play-scene --scene examples/lumi/gui/project/scenes/el-despertar.scene.json --inputs "R,R,RJ,R,RJ,R,RJ,R,RJ,R,R,R,RJ,R,RJ,R,R,R,R,R,R,R,R,R,R,R,R,R" --trace
tick=5 player=(-190,-58) score=1/3 outcome=playing
tick=12 player=(-36,22) score=2/3 outcome=playing
tick=19 player=(118,102) score=3/3 outcome=playing
RESULT outcome=playing score=3/3 ticks=28 player=(316,102) scene=examples/lumi/gui/project/scenes/el-despertar.scene.json   (exit 2)

$ ./target/debug/play-scene --bsn examples/lumi/export/el-despertar-gui.bsn --inputs "R×35" --trace
RESULT outcome=lose_enemy score=0/0 ticks=22 player=(184,-138) scene=…/el-despertar-gui.bsn   (exit 1)

$ ./target/debug/play-scene --bsn examples/lumi/gui/export/el-despertar.scene.rs --inputs "R,R,R"
play-scene: error: cannot parse BSN …: UnexpectedToken { position: 573, … expected: "identifier starting with 'b'" }   (exit 3)

$ bld rust cargo test -p editor-bevy --test task559_lumi_cross
test result: ok. 6 passed; 0 failed; 1 ignored

$ bld rust cargo test -p editor-application --test task559_lumi_replay
test result: ok. 3 passed; 0 failed
```

## 8. No verificado / NOT_RUN

- Apertura en GUI del directorio SDK tal cual (sin
  `project.json`): intentada y rechazada (§1) — no es un
  «pasa», es el bloqueo documentado.
- Victoria/derrota **visibles** en Play GUI (ambas escenas):
  sin superficie; la colección 3/3 por conducción de teclado
  en GUI Play tampoco se logró (557 y esta corrida: solo
  conducción parcial y patrulla observadas).
- Reinicio por Stop→Play en GUI: no respawnea (§2). El
  reinicio verificado es el token `RESTART` headless.
- Movimiento de la escena SDK en Play GUI: ejecutado, con
  evidencia de píxeles inconclusa por el render estirado (§1).
- Export Rust de la escena SDK desde GUI: producido y
  hasheado en log, no versionado como fichero.
- Reproducción de replay con scrub en GUI: NOT_RUN declarado
  por la propia superficie `playtest_cli`.
- Transporte MCP/WebMCP/Code Mode: no usados en esta tarea.
- Equivalencia GUI↔BSN codegen más allá de lo fijado: si
  TASK-570 (catálogo) o un arreglo del emisor cambian el
  resultado, los GAP-PIN de `task559_lumi_cross.rs` fallarán
  a propósito y este informe deberá actualizarse con la
  revisión entonces observada.

## 9. Reproducción

```sh
bld rust cargo build -p editor-bevy \
  --bin editor-scene-cli --bin editor-sdk-server \
  --bin play-scene --bin editor-playtest-cli
node examples/lumi/sdk/verify-cli.mjs
bld rust cargo test -p editor-bevy --test task559_lumi_cross
bld rust cargo test -p editor-bevy --test task559_lumi_cross -- --ignored regenerate_task559_bsn
bld rust cargo test -p editor-application --test task559_lumi_replay
./target/debug/editor-playtest-cli verify \
  --replay target/task559-replays/sdk-win.replay.json \
  --document examples/lumi/sdk/project/scenes/el-despertar.scene.json
cd frontend && npx playwright test tests/task559-lumi-cross.spec.ts \
  --config=playwright.task559.config.ts --reporter=line
```

La spec de GUI reescribe `examples/lumi/gui/project/scenes/
el-despertar.scene.json` y `examples/lumi/gui/export/
el-despertar.scene.rs` en cada corrida (ids `ent_<ts>_<rand>`
nuevos: el sha256 cambiará; los RESULT headless derivados de
posiciones/valores no dependen de los ids, pero el BSN GUI
codegen sí nombra funciones con ellos).



