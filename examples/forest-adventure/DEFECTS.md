# Forest Adventure — defectos de producto registrados (TASK-201)

Cada entrada: sistema ausente o incompleto en el core, evidencia en
código/tests existentes, workaround usado por el juego (solo código
del juego: `build_game.py` y el test `forest_adventure.rs`) y
severidad. Ningún crate del editor/core se editó para este juego.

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

## D2 — Sin sistemas win/lose, puntuación ni restart

- **Evidencia:** `crates/gameplay-runtime/src/runtime.rs`
  (`add_gameplay_systems`) registra solo movimiento, salto, patrulla
  y despawn de pickup. No hay detección de meta, daño, score ni reset.
- **Workaround:** el driver del juego (`ForestDriver` en
  `crates/editor-application/tests/forest_adventure.rs`) evalúa
  solapes y cuenta pickups cada tick sobre el estado real simulado;
  restart = relanzar la sesión / reconstruir el runner (asertado).
- **Severidad:** ALTA.

## D3 — Sin colisión jugador–enemigo, hazards ni plataformas sólidas

- **Evidencia:** el enemigo patrulla atravesando al jugador sin
  efecto; la única "colisión" del runtime es proximidad de pickup
  (`PICKUP_HITBOX_HALF = 16`, `crates/gameplay-runtime/src/collision.rs`).
  `Ground`/`Platform*` son sprites sin cuerpo AABB.
- **Workaround:** driver con solape |dx|<32 ∧ |dy|<32 para
  enemigo/hazard/meta; el hazard de suelo se sobrevuela en aéreo
  (y=40) y las plataformas son decorativas.
- **Severidad:** ALTA.

## D4 — Los tilemaps no llegan al runtime; sin op pública para crear capas

- **Evidencia:** (a) `crates/examples-bevy-harness/src/loader.rs`
  (`spawn_scene_asset`) solo traduce Name/Transform2D/Sprite2D/
  Visible y los `game.*` conocidos; el resto se cuenta como skipped.
  (b) `runtime.launch` en
  `crates/editor-application/src/bin/editor-sdk-server.rs` construye
  el `SceneAssetDocument` con `layers: Vec::new()`. (c)
  `asset-paint-tile` exige una capa existente
  (`AssetCommand::PaintTile` → `LayerNotFound` en
  `crates/editor-model/src/asset_operation_log.rs`) y no hay op CLI
  de creación de capas: el propio test del repo lo declara —
  "layer creation is a GUI session flow" e inyecta la capa en el
  fichero (`crates/editor-application/tests/authoring_cli.rs`).
- **Workaround:** `build_game.py` siembra la `TileLayer` vacía en el
  body recién creado por `asset-create` y pinta después vía
  `asset-paint-tile` (37/42/52 celdas en L1/L2/L3, asertado en el
  test). El terreno jugable son las entidades `Ground`/`Platform*`.
- **Severidad:** MEDIA-ALTA.

## D5 — Sin cámara de seguimiento ni HUD

- **Evidencia:** `gameplay-runtime` no registra cámara ni texto; el
  snapshot solo lleva translation + dirección de patrulla.
- **Workaround:** layouts fijos y acotados al ancho del nivel; la
  puntuación vive en el driver del juego, no en pantalla.
- **Severidad:** MEDIA.

## D6 — Identidad por nombre exacto: pickups colapsan, patrulla absoluta

- **Evidencia:** `is_pickup_entity_name` / `is_enemy_entity_name`
  (`crates/gameplay-runtime/src/components.rs`) exigen los nombres
  exactos `"Pickup"` / `"Enemy"`. `snapshot_scene` indexa por
  `Name` en un `BTreeMap`: N pickups homónimos colapsan a una sola
  clave. La patrulla refleja en `±patrol_range` absolutos respecto
  al origen, no al spawn (`enemy_patrol.rs`).
- **Workaround:** todos los pickups del nivel se llaman `"Pickup"`
  (el conteo exacto en headless se hace por query al world; en el
  adaptador persistente solo es observable presencia/ausencia). Un
  solo enemigo patrullante por nivel, con spawn/rango elegidos para
  que el barrido sea útil (L1: spawn −240, rango 240).
- **Severidad:** MEDIA-ALTA.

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
