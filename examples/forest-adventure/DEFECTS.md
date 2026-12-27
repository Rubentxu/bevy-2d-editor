# Forest Adventure — defectos de producto registrados (TASK-201)

Cada entrada: sistema ausente o incompleto en el core, evidencia en
código/tests existentes, workaround usado por el juego (solo código
del juego: `build_game.py` y el test `forest_adventure.rs`) y
severidad. Ningún crate del editor/core se editó para este juego.
Actualización TASK-203: los sistemas de partida se llevaron al
core (`gameplay-runtime`); D2, D3 (contacto) y D6 quedan cerrados
o acotados con evidencia abajo, y el test ya no contiene reglas
del juego.

## D1 — Sin gravedad ni física de salto (solo impulso)

- **Evidencia:** `crates/gameplay-runtime/src/jump.rs` declara "no
  gravity, no ground check, no variable jump height"; el jugador
  mantiene la altitud tras saltar
  (`crates/examples-bevy-harness/tests/platformer_scenario.rs`,
  ticks t5–t6). Re-saltar en el aire es posible (cada flanco de
  subida suma `jump_force * 0.1`).
- **Workaround:** niveles en carriles planos; el playthrough usa un
  único salto y la línea de pickups/meta va a y=40 (altura post-salto).
- **Severidad:** ALTA — sin gravedad no hay platformer completo.

## D2 — Sin sistemas win/lose, puntuación ni restart → CERRADO (TASK-203)

- **Estado:** cerrado. Score, victoria, derrota y restart son
  sistemas del runtime de producto
  (`crates/gameplay-runtime/src/match_state.rs`, registrados en el
  bundle compartido `add_gameplay_systems`): score = pickups
  totales − restantes (conteo por query de componentes); LOSE por
  contacto con [`Hazard`] o con enemigo patrullante; WIN al
  solapar la [`Goal`] con todos los pickups colectados; restart =
  `restore_match_state` / `HeadlessRunner::restart()` (respawn del
  estado inicial capturado al cargar). El `ForestDriver` del test
  se eliminó: `forest_adventure.rs` solo inyecta inputs y lee el
  `MatchState` público en los tres adaptadores (headless,
  persistente SDK, exportación BSN).
- **Evidencia:** binario de producto `play-scene`
  (`crates/examples-bevy-harness/src/bin/play-scene.rs`, sin código
  bajo `tests/`), sobre la escena commiteada y los guiones
  versionados en `scripts/`:
  - `play-scene --scene examples/forest-adventure/scenes/level1.scene.json --script examples/forest-adventure/scripts/win.txt`
    → `RESULT outcome=win score=3/3 ticks=21 player=(300,40) …`,
    exit 0 (score en ticks 4/11/19, WIN en tick 21: mismos ticks
    observables que TASK-201).
  - `--script …/lose-hazard.txt` →
    `RESULT outcome=lose_hazard score=0/3 ticks=7 player=(140,0) …`,
    exit 1.
  - `--script …/lose-enemy.txt` →
    `RESULT outcome=lose_enemy score=0/3 ticks=35 player=(0,0) …`,
    exit 1.
  - Token `RESTART` en `--inputs`/`--script` restaura la partida
    (trace: `restart score=0 outcome=playing`, el contador vuelve
    a tick 1); el test `hazard_and_enemy_lose_paths_and_restart`
    aserta restauración exacta del snapshot inicial, 3 pickups,
    `tick_count == 0`.
  - `bld rust cargo test -p editor-application --test forest_adventure`
    → 5 passed (los tres adaptadores deciden WIN/LOSE/score con el
    runtime compartido, incluida la exportación BSN compilada).
  - **TASK-342 (`--bsn` de producto):** el binario `play-scene`
    carga ahora la propia exportación
    (`examples/forest-adventure/export/level1.bsn`) sin código de
    test, vía `parse_bsn_text` → `scene_asset_from_bsn_ir`
    (`editor-bevy/src/bsn_import.rs`) + loader/`HeadlessRunner`
    compartidos; `--scene` y `--bsn` son mutuamente excluyentes
    (error claro, exit 3). El binario vive en `editor-bevy`
    porque ahí está el parser y `editor-bevy` ya depende del
    harness en nativo (al revés sería un ciclo Cargo). Al correr
    sobre la exportación commiteada:
    - `--bsn …/level1.bsn --script …/scripts/win.txt` →
      `RESULT outcome=win score=3/3 ticks=21 player=(300,40) …`,
      exit 0.
    - `--script …/lose-hazard.txt` →
      `RESULT outcome=lose_hazard score=0/3 ticks=7 …`, exit 1.
    - `--script …/lose-enemy.txt` →
      `RESULT outcome=lose_enemy score=0/3 ticks=35 …`, exit 1.
    - Restart tras perder (`--inputs "R×7,RESTART,<win>"`,
      trace `restart score=0 outcome=playing`) → segunda partida
      `outcome=win score=3/3 ticks=21`, exit 0.
    - Test de producto sin `include!`:
      `crates/editor-bevy/tests/play_scene_bsn.rs` genera el
      `.bsn` con `emit_bsn_source_from_document` (camino por
      entidad TASK-275) en un temp dir y lanza el binario
      compilado como subproceso asertando exit codes y líneas
      RESULT → 2 passed. `forest_adventure` (con `include!`)
      sigue verde intacto → 5 passed; `bsn_import` (4) y
      `bsn_roundtrip_corpus` (12) verdes tras aceptar
      `Vec3::new` en el importador.
- **Severidad:** ALTA — cerrada. Nota: la preview registra el
  sistema de outcome (paridad de definición), pero no inicializa
  totales por escena ni muestra HUD (D5).

## D3 — Sin colisión jugador–enemigo, hazards ni plataformas sólidas → CERRADO (contacto) / RESIDUO (plataformas)

- **Estado:** el contacto jugador–enemigo y jugador–hazard está
  cerrado en el runtime de producto: `match_outcome_system`
  (`gameplay-runtime/src/match_state.rs`) evalúa solape
  |dx| < 32 ∧ |dy| < 32 (constante `ACTOR_OVERLAP_HALF`, el medio
  sprite de 32 px) contra entidades con marcador `Hazard` y contra
  entidades `EnemyPatrol`, con precedencia hazard → enemigo →
  meta. Los marcadores `Hazard`/`Goal` se adjuntan en construcción
  por regla de nombre (prefijo `Hazard` cubre `Hazard`/`HazardB`;
  `Goal` exacto), mismo patrón que `Pickup`, en el loader, en
  `GameplayComponents` (preview) y en
  `insert_missing_gameplay_markers` (exportación BSN).
- **Evidencia:** mismos comandos `play-scene` que en D2
  (lose_hazard tick 7, lose_enemy tick 35, exit 1) y test
  `hazard_and_enemy_lose_paths_and_restart` ok (5 passed en la
  batería `forest_adventure`); `differential_contract` (TASK-200)
  sigue verde (2 passed): el resultado no congela el movimiento.
- **Residuo exacto (no implementado en TASK-203):** las
  plataformas siguen sin cuerpo sólido — `Ground`/`Platform*` son
  sprites sin AABB de colisión: no hay bloqueo lateral, apoyo ni
  empuje; el jugador las atraviesa y el hazard de suelo se
  sobrevuela (o se pisa) por posición, no por contacto físico
  resuelto. Fuera del ítem 1 de TASK-203; la gravedad sigue en D1.
- **Severidad:** ALTA → MEDIA (solo queda el residuo de
  plataformas sólidas).

## D4 — Los tilemaps no llegan al runtime; sin op pública para crear capas

- **Evidencia:** (a) `crates/examples-bevy-harness/src/loader.rs`
  (`spawn_scene_asset`) solo traduce Name/Transform2D/Sprite2D/
  Visible y los `game.*` conocidos; el resto se cuenta como skipped.
  (b) `runtime.launch` en
  `crates/editor-application/src/bin/editor-sdk-server.rs` construye
  el `SceneAssetDocument` con `layers: Vec::new()`. (c)
  `asset-paint-tile` exige una capa existente
  (`AssetCommand::PaintTile` → `LayerNotFound` en
  `crates/editor-model/src/asset_operation_log.rs`). La parte de
  autoría quedó cerrada en TASK-564: `asset-create-tile-layer`
  crea la capa por la superficie CLI/SDK/MCP pública y los tests de
  `authoring_cli.rs` y del SDK ya no inyectan JSON. Persiste el
  hueco de runtime (a)/(b): las capas pintadas no se traducen al
  mundo jugable.
- **Workaround:** ninguno de autoría desde TASK-564:
  `build_game.py` crea la capa con `asset-create-tile-layer` y
  pinta después vía `asset-paint-tile` (37/42/52 celdas en
  L1/L2/L3, asertado en el test). El terreno jugable son las
  entidades `Ground`/`Platform*`.
- **Severidad:** MEDIA-ALTA.

## D5 — Sin cámara de seguimiento ni HUD

- **Evidencia:** `gameplay-runtime` no registra cámara ni texto; el
  snapshot solo lleva translation + dirección de patrulla.
- **Workaround:** layouts fijos y acotados al ancho del nivel; la
  puntuación vive en el driver del juego, no en pantalla.
- **Nota TASK-203:** el sistema de outcome ya corre también en la
  preview (`add_preview_gameplay_systems`), pero sin reset de
  totales por escena y sin HUD que lo muestre; D5 sigue abierto.
- **Severidad:** MEDIA.

## D6 — Identidad por nombre exacto: pickups colapsan, patrulla absoluta → CERRADO con residuo (TASK-203)

- **Estado:** cerrado para gameplay. (a) Los sistemas ya no
  identifican entidades por nombre en caliente: consultan
  componentes (`Pickup`/`Hazard`/`Goal`/`EnemyPatrol`); el nombre
  solo siembra marcadores en construcción (loader,
  `insert_missing_gameplay_markers`, `GameplayComponents`), igual
  que `Pickup` desde TASK-190. El score y la victoria cuentan
  pickups por query (conteo exacto), y el servidor SDK expone
  `score`/`total_pickups`/`match_outcome`/`outcome_tick` exactos
  en cada snapshot (campos aditivos), así que el adaptador
  persistente ya no depende del workaround `None` del driver.
  (b) La patrulla es relativa al spawn: `EnemyOrigin(spawn_x)`
  sembrado al construir (loader / `insert_missing_gameplay_markers`;
  fallback al primer tick en spawners sin siembra, p. ej. la
  preview) y cotas `origin ± patrol_range` en `enemy_patrol.rs`.
  En L1 el enemigo (spawn −240, rango 240) barre ahora [−480, 0]
  en vez de ±240 absolutos; los ticks observables de TASK-201 se
  conservan (nunca alcanza la cota antes de tick 40: LOSE enemigo
  sigue en tick 35, asertado).
- **Evidencia:** `bld rust cargo test -p examples-bevy-harness --test enemy_patrol -- --ignored`
  → 4 passed (incl. reversa en ambos bordes con origen sembrado);
  `forest_adventure` 5 passed con conteos exactos en los tres
  adaptadores (score persistente leído de los campos públicos, no
  de presencia de clave); `differential_contract` 2 passed
  (spawn en x=0: patrulla relativa ≡ absoluta, sin deriva).
- **Residuo exacto:** `snapshot_scene` sigue indexando por `Name`
  en un `BTreeMap`: N pickups homónimos colapsan a una sola clave
  en el snapshot de presentación. Ya no afecta a score, win/lose
  ni restart; sí afecta a cualquier consumidor que lea cantidades
  desde el snapshot (p. ej. presencia/ausencia de `"Pickup"` solo
  distingue "queda alguno"). Corregirlo exige cambiar la forma de
  `SceneSnapshot` (contrato TASK-190/200), fuera de TASK-203.
- **Severidad:** MEDIA-ALTA → cerrada con el residuo declarado.

## D7 — Los grafos lógicos no despachan en gameplay-runtime

- **Evidencia:** los sistemas sensor→actuator viven en la preview
  de `editor-bevy`, no en el bundle compartido headless/export
  (declarado en B14/TASK-200). El juego no depende de grafos: el
  movimiento va por `game.PlayerController` / `game.EnemyPatrol`.
- **Workaround:** ninguno necesario en headless; en GUI el wiring
  por grafos quedaría sin efecto sobre el runtime compartido.
- **Severidad:** MEDIA.

## D8 — El emisor BSN Rust solo emite la primera entidad

- **Evidencia:** `bsn_ir_from_scene_asset`
  (`crates/editor-bevy/src/bsn_ir.rs`) toma `doc.entities.first()`
  como raíz; el resto solo se emite si cuelga de él por relaciones
  `Child`. Una escena plana multi-raíz exporta una sola entidad en
  silencio (verificado: primera emisión de L1 = solo `#player`).
- **Workaround:** exportación por entidad (10 funciones
  `spawn_forest_adventure_level1_*` en `export/level1.bsn`, el mismo
  patrón por-asset del sample `platformer-minimal`), fijada por el
  test de drift del emisor.
- **Severidad:** MEDIA.

## D9 — Texturas y animación no se ejecutan en el loader headless

- **Evidencia:** `parse_sprite` en `loader.rs` traduce solo el color;
  la ruta `editor.Sprite2D.asset` queda en `EditorSpriteAsset` sin
  decodificar imagen. No hay sistema de animación en
  `gameplay-runtime`. (El export BSN sí emite handles de imagen:
  requiere `ImagePlugin`, como en `export_minimal.rs`.)
- **Workaround:** PNGs procedurales versionados e importados a
  `resources/` vía `asset-import`; la identidad visual en headless
  la lleva el color del sprite.
- **Severidad:** BAJA-MEDIA.

## D10 — Vista GUI: NOT_RUN (sin navegador en esta máquina)

- **Evidencia:** `editor_bevy::preview_runtime::start_engine` es
  `#[cfg(wasm32)]`; la apertura en GUI exige navegador.
- **Workaround:** la carga nativa del documento sí está probada por
  la vía de sesión del servidor SDK (`SceneService.open` vía
  `open` + `runtime.launch`, asertado en el test de persistencia).
  La fila "edición posterior en GUI" queda NOT_RUN, no PASS.
- **Severidad:** n/a (entorno).
