# Repetir una edición de nivel y lógica de LUMI por todos los canales (TASK-807)

Una misma edición sobre copias byte-idénticas de
`examples/lumi/sdk/project` (escena autorizada
`scenes/el-despertar.scene.json`, sha256 `f6fb7f778879…`, el mismo
revisión0 de TASK-560), ejecutada por servicio Rust en proceso,
CLI, servidor SDK, MCP y Code Mode (plan), con evidencia focal de
navegador para GUI y WebMCP. El artefacto versionado no se tocó.
Reproducible con:

```sh
bld rust cargo build -p editor-bevy --bin editor-scene-cli \
  --bin editor-sdk-server --bin editor-mcp-server
bld rust cargo build -p editor-application --bin editor-code-mode \
  --example task807_service
bld rust cargo build -p editor-bevy --example task807_eval_probe
node examples/lumi/compare-807.mjs            # lanes nativos + AC2/AC3
TASK807_GUI_EVIDENCE=examples/lumi/task807-gui-evidence.json \
TASK807_WEBMCP_EVIDENCE=examples/lumi/task807-webmcp-evidence.json \
  node examples/lumi/compare-807.mjs          # idem + lanes de navegador
```

## Preparación (declarada, no medida)

Sobre la copia se crean una vez, vía CLI, el activo de nivel
`levels/nivel807` (rol `level`), su capa de teselas `ground`
(teselas `tiles/main`) y el grafo de usuario vacío
`logic/movimiento807`. La preparación fija los `asset_id`
generados, así los resultados por canal son comparables byte a
byte. La edición medida es la secuencia semántica:

1. `asset.paint_tile` celda (2,0) `local_index=1` (CAS
   `expected_revision` tras `asset.open`).
2. `logic.add_node` `sensor_right` =
   `sensor.key_pressed{key:ArrowRight}`.
3. `logic.add_node` `act_right` =
   `actuator.set_velocity{direction:right, speed:220}`.
4. `logic.connect` `sensor_right.pressed -> act_right.trigger`.
5. `logic.validate` (0 issues en los cinco lanes).
6. `logic.bind` del grafo a **guardian** (CAS tras `scene.get`).

…con lecturas de revelado (`asset.open` + `scene.get`) al volver.
**Por qué guardian y no lumi**: lumi lleva `game.PlayerController`;
con binding y sin `MovementOwner` explícito la resolución es
ambigua y el evaluador suprime las intenciones de lógica
(TASK-612 AC2, `crates/gameplay-runtime/src/components.rs`
`resolve_movement_owner`). Guardian (sin controlador) es el actor
propiedad de la lógica: ahí la regla decide velocidad si el grafo
llega al evaluador. La sonda previa confirmó el diseño: bindeada a
lumi la regla es inerte por ambigüedad aunque el grafo se registre.

## Resultado por canal (ejecución literal, esta máquina)

Lectura independiente por copia (disco, sin pasar por ningún canal):
celda, nodos/ejes del grafo, binding e identidad coinciden en los
cinco lanes, y los tres documentos almacenados son **byte a byte
idénticos entre canales** (sha256 abreviado):

```text
asset  72216d13ff96…   graph 95472c8868b6…   scene 3ea864a21752…
```

| Canal | Ops semánticas | Viajes | Bytes | Frío | Caliente |
|---|---|---|---|---|---|
| Servicio Rust (en proceso) | 9 | 0 (sin transporte) | 1 276 (stdout) | 1 ms | 1 ms |
| CLI (proceso por op) | 11 (+1 conteo) | 11 spawns | 4 482 | 175 ms | 170 ms |
| Servidor SDK (NDJSON persistente) | 11 (+1) | 11 req | 8 094 / 8 101 | 42 ms | 30 ms |
| MCP (stdio JSON-RPC) | 11 (+1) | 11 tools/call | 14 543 | 39 ms | 44 ms |
| Code Mode `--plan` | 11 internas | 1 invocación (11 bridge) | 7 422 | 133 ms | 66 ms |
| Code Mode `--program` | 9 (11 bridge) | 1 invocación sandbox | 6 551 | PASS 4,1 s wall (smoke, abajo) | — |
| WebMCP (navegador, CDP) | ver evidencia | — | — | PASS (796: 13,4 s, 797: 12,9 s) | — |
| GUI (navegador, UI real) | ver evidencia | — | — | PASS (780: 108 s; 768 fresco en calma: 57,4 s + 22,3 s) | — |

Bytes = payload medido por transporte (CLI: stdout+stderr; SDK:
líneas NDJSON; MCP: líneas JSON-RPC; Code Mode: informe stdout;
servicio: su stdout de evidencia). Tokens: NOT_RUN en todos los
canales (no hay LLM en el bucle; bytes es el proxy declarado,
TASK-195).

Salidas literales decisivas:

```text
TASK807[compare.revisions] {"rust-service":{"asset":"b84ee091c364",…},"cli":{…mismo…},"sdk":{…},"mcp":{…},"codemode":{…}}
TASK807[codemode.program] {"status":"NOT_RUN","exit":9,"ms":4,"cause":"OpenSandbox provider unreachable … fail-closed rejection observed"}
TASK807[batch_vs_step] {"stepTrips":8,"stepMs":24,"batchTrips":1,"batchMs":22,"equal":true}
TASK807 SUMMARY verdict PASS (50 aserciones PASS, 0 FAIL)
```

La línea `codemode.program` NOT_RUN de arriba es la probe interna
del harness **sin** env de proveedor (por diseño: sondea el rechazo
fail-closed). Con el proveedor OpenSandbox persistente de esta
máquina (`127.0.0.1:18089`, env en
`~/.config/opensandbox/provider.env`) se ejecutó además el smoke
real `--program` sobre una copia staged independiente (integración
2026-12-30, árbol rebasado `686ea66` + rama 807): un programa JS
que ejecuta la edición completa vía `mcp.call` (paint de la celda
(2,0) y regla sensor→actuator bindeada a guardian, con CAS por
revisión y lecturas de revelado). Resultado literal:
`outcome: completed, exit_code: 0, mcp_calls: 11, payload_bytes:
6551, duration_ms: 642` (wall total 4,07 s), `TASK807SMOKE PASS`,
`logic.validate` 0 issues. Lectura independiente en disco tras el
smoke: celda `2,0 = {tiles/main, local_index 1}`, nodos
`sensor_right`/`act_right` con la arista `pressed->trigger` y
`editor.LogicBinding` en guardian. Los hashes difieren de los lanes
del harness solo por los `asset_id` generados al staged (otra
marca temporal), no por el contenido. `/sandboxes` quedó vacío y
sin contenedores `sandbox-*` tras la ejecución.

## Primer efecto en replay y lectura independiente (AC2)

Dos lecturas, y difieren por una causa localizada, no por los canales:

- **Replay por reproducción (servidor SDK, `runtime.launch/step`)**:
  traza de 9 ticks (Player/Enemy) idéntica a la copia sin editar en
  los cinco lanes: `divergenceTickVsBaseline: null` en todos. La
  regla **no mueve al actor en replay headless**: la reproducción
  (`BevyDocumentPlayback`) solo siembra los grafos builtin perezosos
  (`crates/editor-bevy/src/logic_evaluator.rs` `get_logic_graph_asset`),
  mientras que el registro de grafos de usuario del proyecto es
  trabajo del arranque de play-window
  (`register_project_logic_graphs`, `crates/editor-bevy/src/bin/play-window.rs`).
  Es la misma ausencia declarada que TASK-555 fijó para
  `play-scene`; aquí se extiende al runtime headless. Uniforme en
  los cinco canales: el salto de canal no modifica el efecto; el
  hueco es del host de replay, no del transporte.
- **Sonda del evaluador sobre los bytes almacenados**
  (`examples/task807_eval_probe.rs`, patrón TASK-780 AC2): con
  `ArrowRight` sostenido, el grafo guardado decide
  `velocity_x=220`; sin tecla, `velocity_x=0`. Idéntico en las
  cinco copias: el primer efecto de la regla guardada sí existe y
  es el mismo venga del canal que venga.

**Lote vs paso a paso**: 8 × `runtime.step` (8 viajes, 27 ms) y un
`runtime.batch` de 8 ops (1 viaje, 24 ms) terminan en el mismo
estado final. El lote no cambia el resultado; ahorra viajes, y en
este tamaño el muro es indistinguible (mismo núcleo Rust detrás).

## AC3: sesión, cancelación y FixedUpdate

- **Revisión de sesión caducada**: tras un paso, repetir con la
  revisión del lanzamiento es rechazado tipado
  (`revision_conflict`: "stale revision: expected 0, actual 1");
  los ticks confirmados no avanzan (siguen en 1).
- **Sesión cerrada**: `runtime.close` y el siguiente
  `runtime.inspect` responde `not_found`. En ambos casos la escena
  almacenada queda byte a byte intacta.
- **Cancelación de lote/advance**: `runtime.run` de 60 000 ticks
  cancelado a mitad por `runtime.cancel` (el lector del servidor
  SDK lo detecta en vuelo): `ticks_executed=112`,
  `cancelled=true`, y dos inspecciones posteriores separadas 300 ms
  muestran el mismo tick (quiescente). La escena no se tocó.
- **FixedUpdate**: en `play-window` el `FixedUpdate` aloja el paso
  de juego compartido (`add_gameplay_systems_in`), el productor
  posicional, la evaluación de bindings y la proyección de teclado
  — ningún sistema de despacho de operaciones de agente
  (`agentDispatchSystems: []`). El despacho de los lanes nativos son
  llamadas planas a `scene_cli::execute` en sus propios procesos
  (`crates/editor-bevy/src/bin/editor-scene-cli.rs`,
  `editor-sdk-server.rs`, `editor-mcp-server.rs`): ninguna ejecución
  de agente entra en `FixedUpdate`.
- **Sin host/sandbox**: Code Mode `--program` sin env de proveedor
  OpenSandbox sale con código 9 y rechazo fail-closed
  (`provider_unavailable`; probe interna del harness, NOT_RUN
  declarado, nunca éxito). Con el proveedor persistente
  `127.0.0.1:18089` el smoke `--program` de arriba completó la
  edición real dentro del sandbox (11 bridge calls).

## Lanes de navegador (evidencia focal, esta máquina)

- **WebMCP: PASS.** Las focales TASK-796 (nivel: `asset.open`,
  `asset.create_tile_layer`, `asset.paint_tile` con CAS, lectura
  tras reabrir, guardas de sesión/revisión) y TASK-797 (lógica:
  solo se mueve el actor bindeado en el tick fijo) pasaron sobre la
  revisión actual con Chrome explícito vía `CHROME_151_PATH`
  (chromium-1260; la ruta pineada chromium-1234/Chrome 151 no
  existe en esta máquina, TASK-589). Artefacto:
  `examples/lumi/task807-webmcp-evidence.json`. El recorrido
  compuesto único (pintar + bindear en una sola sesión) no se
  escribió como spec nueva: se ejecutaron las dos mitades probadas.
- **GUI: PASS (mitades focales; compuesto NOT_RUN).** Re-ejecutado
  en integración (2026-12-30) sobre el árbol rebasado
  `686ea66` + rama 807, WASM fresco (`bld rust just wasm`), sin
  builds en paralelo del integrador. La focal TASK-780 (autoría
  de la regla de movimiento, bind desde el Inspector, fullscreen
  round-trip, explicación sensor→actuator) **pasó** (108 s,
  7/7 intentos, load1 10,4 al inicio). La focal TASK-768
  **pasó completa en calma** (config entera, 1,4 m): test 1 en
  57,4 s con todos los marcadores hasta `reopened-verified`
  (incl. `layers-created {tile: Ground}`) y test 2 en 22,3 s;
  loadavg al inicio 14,00/17,77/20,81 (load1 < 15; la carga
  residual era de workers PipelineK de otro repo). La ruta de
  producto de la 768 es byte-idéntica entre la base antigua
  52c3b25 y 686ea66 (`git diff` vacío en TilesetPanel/
  MapStudioPanel/spec), así que el pase en solitario original
  (56,1 s) y este pase fresco cubren el mismo código de producto
  en esa ruta. Historia honesta: bajo carga (loadavg 15–36 con
  agentes en paralelo, árbol original) la 768 era **flaky en la
  fase temprana de creación** — test 1 en solitario pasó 1 vez
  (56,1 s), test 2 siempre (×4), y el test 1 falló en dos pasos
  distintos. Paso B (reproducido exacto): `tile-layer-name`
  nunca vale `"Ground"` (expect de 60 s, 112 resoluciones con
  `""`). Causa raíz aislada con muestreo tras el fill: el valor
  se sostiene ~0,2–0,6 s y vuelve a `""` — el reset del
  formulario de la creación IntGrid previa
  (`setNewLayerName("")` tras `await saveSceneAsset()`,
  `TilesetPanel.tsx:393-395`) aterriza después de que la lista
  ya muestra la capa vía el poll de `refreshDoc` (:167-173) y
  borra el `"Ground"` recién tecleado por el spec (:391-393).
  No es regresión determinista de 795/797 (no tocan esta ruta)
  ni WASM stale; la contención ensancha la ventana. Paso A
  (×2 a load ~30–33, no reproducido después): poll de 180 s en
  el prompt de rol de creación de nivel. Artefacto:
  `examples/lumi/task807-gui-evidence.json`. No se corrigió el
  spec ni el producto (dominio de TASK-768): el PASS acreditado
  es con máquina en calma (load1 < 15, sin builds paralelos);
  bajo carga la carrera sigue abierta para su dueño. El spec
  compuesto único GUI/WebMCP sigue NOT_RUN declarado (las
  mitades 768+780 y 796+797 están acreditadas por separado).

## No verificado

- Recorrido GUI/WebMCP compuesto en una sola spec (los dos focales
  existentes cubren las mitades; ver artefactos).
- Tokens de ningún agente/LLM real (NOT_RUN declarado).
- El efecto de la regla en replay headless: inexistente por el
  hueco de registro descrito; observable hoy solo en play-window
  con ventana y en Play de GUI (TASK-780). Registrar los grafos de
  usuario en la reproducción headless es un hueco de producto
  anotado, fuera de esta tarea de estudio.
