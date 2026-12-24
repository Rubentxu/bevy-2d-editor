# Aceptación independiente de Creative Composition + consolidación R3 (TASK-257 / PG11)

Revisión independiente, mandato adversarial como en TASK-246/261:
ningún cierre PG01–PG10 (TASK-247..256) ni F01–F05 (TASK-258..262)
se acepta sin re-derivación. Cada PASS se apoya en un comando
ejecutado en esta sesión sobre el HEAD auditado; lo no ejecutable
aquí es NOT_RUN con motivo exacto. Sin corrección de código de
producto ni de backlog: los FAIL quedan registrados para el
supervisor (la regeneración de la matriz de §4 se hizo solo para
contrastar y el fichero commiteado se restauró intacto).

- HEAD auditado: `3679458` (apertura de TASK-257 sobre
  `c4eae73`, cierre de TASK-256; verificado por ancestro que el
  árbol contiene PG10 `20ad96a` y F01–F05 `e1bc287`/`4af3857`/
  `06ee09f`/`7841e2c`/`9339a33`). Árbol tracked limpio al abrir
  (`git status --porcelain --untracked-files=no` vacío).
- Fecha: 2026-12-24. Máquina: Linux `bazzite-rubentxu`, checkout
  compartido con `target/` templado (33 GiB) y frontend ya
  construido (`frontend/node_modules`, `frontend/dist`,
  `frontend/src/wasm/` presentes, gitignored) — a diferencia de
  los worktrees limpios de TASK-246/261, y así se declara donde
  importa (§4 GUI).
- Aislamiento: `CARGO_TARGET_DIR=$PWD/target` en **cada** build
  vía `bld rust` (slice acotada), comandos focales
  `-p <crate> --test|--lib <suite>`; jamás `--workspace` a pelo.
  Suites `editor-bevy`/`examples-bevy-harness` con shim ALSA
  `PKG_CONFIG_PATH=/tmp/alsa-shim.TD0FKx` (+ `LIBRARY_PATH`/
  `LD_LIBRARY_PATH`). Benchmark del Lab reproducible con
  `bash tools/r13-benchmark.sh` (TASK-246); presupuesto con
  `node tools/pipeline-inventory/budget.mjs --check` (TASK-262).
- Método de tiempos: `date +%s` alrededor de cada comando (wall,
  resolución 1 s) + `finished in` del harness cuando existe.

## 0. Veredicto en una lectura

**Aceptación PG11 condicionada; NO se declara aceptación global.**
Todo el comportamiento ejecutable PG01–PG10 + F01–F05 y la muestra
R3 se re-derivó en verde (§1–§3, §5), incluido el proveedor
OpenSandbox real completo 11/11 con el bundle TS compilado por mí
—que cierra el NOT_RUN de TASK-261— y una corrida GUI real del
panel de rig (§4). Condiciones: (a) **FAIL documental nuevo**: la
matriz de paridad commiteada está obsoleta (133 entradas, cero
filas PG) y su generador crashea sobre el HEAD actual (§4);
(b) las superficies GUI de PG (playground/galería/canvas/sketch/
playtest) son NOT_RUN —no existe código frontend para ellas— y
WebMCP/TS-tipado siguen NOT_RUN declarados; (c) la exportación
`.bsn` sigue sin ejecutable autónomo (FAIL heredado L-06/CL9,
§1.3); (d) tokens NOT_RUN (sin bucle LLM, §5). Si el supervisor
eleva alguno a bloqueante, el veredicto pasa a «no aceptado hasta
cerrarlo», como en TASK-246 §0.

## 1. Composiciones, fallo deliberado y exportación (AC1)

### 1.1 Composición A manual: Composition Lab desde vacío por SDK

```
bash tools/r13-benchmark.sh   (EXIT=0, wall 34 s incl. builds templados)
→ COMPOSITION-LAB BUILD PASS: 17 steps, 1 scene   (directorio vacío)
md5sum escena commiteada = ff59ca20630315d29213a568171cbbf3
md5sum escena reconstruida = ff59ca20630315d29213a568171cbbf3
cmp → IDENTICAL
python3 examples/composition-lab/verify.py --play-scene target/debug/play-scene
→ 5/5 PASS:
  win.txt          outcome=win         score=2/2 ticks=19 exit 0
  lose-hazard.txt  outcome=lose_hazard score=0/2 ticks=6  exit 1
  lose-enemy.txt   outcome=lose_enemy  score=0/2 ticks=15 exit 1
  gate.txt         outcome=playing     score=1/2 ticks=14 exit 2
  restart-win.txt  outcome=win         score=2/2 ticks=19 exit 0
play-scene sobre la escena RECONSTRUIDA → RESULT win 2/2 ticks=19 exit 0
wc -c: escena del Lab 147196 bytes; escena sandbox §2 3809 bytes
```

**PASS.** Autoría desde vacío determinista byte-idéntica,
re-derivada por mí con el binario `editor-sdk-server` de producto
(no heredada del md5 de TASK-245/246, que coincide). Los dos
`lose_*` son el **fallo deliberado localizado** a nivel partida:
outcome tipado (`lose_hazard`/`lose_enemy`), score y ticks exactos
y exit 1, sin crash.

### 1.2 Composición B reutilizando piezas: Playground (PG10) + Galería (PG09)

Reejecutadas por mí sobre el HEAD auditado (no heredadas):

```
-p editor-application --test playground → 4 passed, exec 0,21 s:
  sdk_flow_composes_scene_variants_annotation_approval_and_playtest
  cli_flow_repeats_sdk_result_byte_identical_and_both_reopen_and_edit
  mcp_lists_playground_tools_and_snapshot_matches_cli
  failed_and_rejected_flows_write_nothing
-p editor-application --test gallery → 5 passed, exec 0,17 s:
  sdk_discovers_previews_instantiates_and_remixes_two_compositions
  dependency_conflict_blocks_and_leaves_project_byte_identical
  cli_and_mcp_match_sdk_for_gallery_operations
  broken_source_does_not_resolve_and_blocks_preview
  gallery_passports_declare_no_gui_surface_not_run
```

**PASS.** La composición B parte de proyecto/escena vacíos y
compone piezas existentes sin núcleo nuevo: kit `platformer` +
generador `gen.platformer.fragment` (tres variantes reproducibles
v42/v43/v44 con huellas distintas), publicación al libro de
ChangeSets, preview descartable, apply como lane de aprobación,
anotación en sesión, playtest de replay grabado y snapshot. El
mismo flujo JSON por el dispatch CLI (la superficie que comparten
SDK/MCP/Code Mode) produce **bytes de escena idénticos** al flujo
SDK, ambos proyectos reabren y renombran igual por CLI, y el
snapshot MCP stdio coincide con el CLI. La galería instancia y
remixa además **dos composiciones distintas** (kit platformer y
escena del Composition Lab, más una entrada generadora), con
conflicto de dependencias y fuente rota bloqueando sin tocar el
proyecto. Un flujo con variante desconocida y un flujo
publicar+rechazar dejan la escena almacenada byte-idéntica
(asertado en `failed_and_rejected_flows_write_nothing`).

### 1.3 Fallo localizado PG08 y exportación ejecutable

```
-p editor-application --test playtest → 8 passed, exec 0,11 s, incl.:
  cli_verify_seeded_tamper_locates_first_divergent_tick
  service_verify_seeded_tamper_matches_cli_localization
  cli_propose_correction_stages_and_never_applies
  correction_for_document_drift_is_proposed_never_applied_without_permission
  cli_verify_malformed_replay_fails_typed
-p gameplay-runtime --test replay → 19 passed, exec 0,76 s
-p editor-application --test composition_lab → 13 passed / 1 ignored,
  exec 49,20 s, incl.:
  bsn_export_matches_emitter_output, bsn_export_reproduces_the_win,
  lab_authored_from_empty_wins_and_reopens_with_rig,
  lab_win_collects_both_pickups_and_reaches_gate,
  lab_grounded_run_loses_on_hazard, lab_idle_loses_to_creature_a,
  lab_goal_without_every_pickup_stays_playing (gate),
  lab_restart_restores_initial_state_exactly
Sonda propia: grep -c "^pub fn spawn" export/composition-lab.bsn → 9;
grep "fn main|App::" → vacío
```

**PASS con caveat en exportación; PASS en fallo localizado.** El
fallo deliberado de PG08 se localiza en el primer tick divergente
con la misma localización por CLI y por servicio, y la corrección
se propone (staged) sin aplicarse nunca sin permiso —también para
deriva de documento—. La `.bsn` compila y ejecutada por el
harness reproduce el WIN, pero como artefacto standalone sigue
sin `main`/`App` (9 spawns, sonda propia idéntica a TASK-246
§1.4): **FAIL como ejecutable autónomo, heredado L-06/CL9**.

## 2. OpenSandbox real con servidor propio (AC1/AC2)

Servidor levantado **por esta sesión** según
`docs/code-mode-opensandbox.md` (binario `opensandbox-server`
1.3.1 de la caché `uv`, clave sintética local, puerto propio
**18357** verificado libre con `ss` antes, rango 46000–46100,
`publish_host = 127.0.0.1`, egress `dns` deny-all; snapshot
docker previo: los mismos 4 ajenos parados de TASK-246/261).
Todo el servidor, las pruebas y la parada corrieron dentro de
una única sesión de shell. Bundle TS del SDK compilado por mí
(`tsc -p frontend/src/sdk/tsconfig.json`, wall 10 s) para no
saltarme ningún test:

```
curl /health → {"status":"healthy"}   curl /version → {"version":"1.3.1"}
-p editor-application --test generators -- --ignored
→ 5 passed / 0 failed, exec 18,73 s (wall 33 s):
  sandbox_deterministic_and_matches_native, _timeout_budget_interrupts,
  _large_artifact_over_old_cap_published_intact,
  _oversized_artifact_rejected_without_publishing,
  _noisy_stdout_does_not_contaminate_artifact
-p editor-application --test code_mode -- --ignored --nocapture
→ 11 passed / 0 failed, exec 12,94 s (wall 14 s):
  composed_program_creates_and_validates_scene,
  composed_vs_direct_mcp_measurement,
  allowlist_denial_blocks_tool_and_writes_nothing,
  path_escape_denied_at_bridge,
  host_secrets_and_provider_key_absent_in_sandbox,
  egress_denied_inside_sandbox, sandbox_resource_limits_enforced,
  timeout_kills_looping_program_in_sandbox,
  output_limit_cuts_abusive_program, call_limit_cuts_program,
  sdk_bundle_program_runs_inside_sandbox
MEASURE composed calls=6 duration_ms=489 (scope=program execution incl. sandbox setup) payload_bytes=3876 round_trips=1
MEASURE direct  calls=6 duration_ms=7   (scope=tools/call sequence)          payload_bytes=8072 round_trips=6
MEASURE tokens=NOT_RUN (no LLM in this loop; payload_bytes is a byte proxy)
editor-code-mode --project-dir <vacío> \
  --program examples/composition-lab/opensandbox_program.js
→ outcome=completed mcp_calls=4 payload_bytes=3488 duration_ms=407,
  OPENSANDBOX_SCENE_SAVED entities=4, exit 0 (wall 4 s)
play-scene --scene …/scenes/sandbox-lab.scene.json --inputs "R,R,R,R,R"
→ RESULT outcome=win score=1/1 ticks=5 player=(100,0) exit 0
GET /sandboxes tras las corridas → items [] (autoborrado)
Servidor parado por su grupo (pid propio): puerto 18357 libre,
docker ps -a antes/después IDÉNTICO (diff vacío, cero residuos)
```

**PASS.** Esto cierra los dos NOT_RUN de proveedor de
TASK-246/261: la batería `code_mode` ignorada completa (11/11,
incluido `sdk_bundle_program_runs_inside_sandbox` con el bundle
compilado en esta sesión) y las 5 de `generators`. Cobertura
concreta: límites de artefacto/presupuesto (artefacto grande
publicado intacto, sobre-presupuesto rechazado sin publicar,
límites de salida/llamadas/timeout que cortan, cgroup leído
dentro), sin fallback al host (que además re-verifiqué sin
servidor: `code_mode` siempre-activo 3 passed fail-closed y
`generators` 14 passed con `sandbox_fail_closed_…` dentro,
§3), secreto del proveedor y centinela del host ausentes del
sandbox, egress denegado, y el canal completo hasta WIN de
partida vía `play-scene`. El sobre del programa del Lab lista
en su allowlist las ops PG (`playground.run/snapshot`,
`gallery.*`, `discovery.*`, `change_set.*`, `selection.*`,
`playtest.*`, `rig.*`): el canal Code Mode las expone.
Acotación honesta: que `rig.*` se ejecute **dentro** del sandbox
no lo aserta ningún test concreto de esta batería (el canal
queda probado vía generadores, programa del Lab y bundle
genérico) — se mantiene NOT_RUN específico en §6, no PASS.

## 3. Composition Lab y regresiones del evolutivo (AC2)

Lab reejecutado en §1.1 (SDK desde vacío, md5 idéntico) y §2
(OpenSandbox + `play-scene` WIN); dentro de la suite
`composition_lab` (13 passed/1 ignored, exec 49,20 s — TASK-246
midió 47,42 s y TASK-261 48,01 s sobre el mismo código: mismo
orden, sin regresión) se re-verifican además el loader headless
con ambas criaturas patrullando, el gate sin pickup, el restart
exacto, la reapertura con rig (1 definición, 2 instancias,
variante divergente), el doctor sobre el documento y los
testigos blueprint/derivados en Bevy real. `differential_contract`
→ 2 passed, exec 49,05 s. Muestra focal reejecutada por mí
(exactamente los comandos de la columna 3; conteos observados):

| Bloque | Suite (comando focal) | Resultado observado |
|---|---|---|
| PG01 selección (247) | `selection_service` (application) | 4 passed, exec 0,09 s |
| PG02 ChangeSets (248) | `changeset_service` | 6 passed, exec 0,02 s |
| PG03 descubrimiento (249) | `discovery` | 4 passed, exec 0,07 s |
| PG04 experimentos (250) | `experiments` | 8 passed, exec 0,01 s |
| PG05 remix (251) | `remix` (editor-model) | 11 passed, exec 0,14 s |
| PG06 Semantic Canvas (252) | `semantic_canvas` | 2 passed, exec 0,03 s |
| PG07 sketch (253) | `-p editor-model --lib sketch` | 18 passed, exec 0,08 s (618 filtrados fuera del filtro) |
| PG08 playtest (254) | `playtest` + `replay` (gameplay-runtime) | 8 + 19 passed (§1.3) |
| PG09 galería (255) | `gallery` | 5 passed (§1.2) |
| PG10 playground (256) | `playground` | 4 passed (§1.2) |
| F01 autoridad rig (258) | `rig_studio_roundtrip` 1 + `doctor` 30 + `character_blueprint` 4 + `rig_runtime` 4 (bevy) | todo ok (muestra; F01 no tiene suite propia: su evidencia es la regresión de estas) |
| F02 runtime incremental (259) | `rig_runtime_incremental` (bevy, shim) | 7 passed, exec 0,51 s |
| F03 revisiones/deltas (260) | `rig_incremental` (`--nocapture`) | 3 passed; `RIG260 cli_bytes default_reply=532 snapshot_reply=24999`; `cli_latency_ms_per_op mode=delta 33.310 (n=15)` vs `mode=snapshot 40.802 (n=15)` |
| F04 proveedor (261) | `sandbox` (`--lib`) vía suites §2 + fail-closed siempre-activos | §2 (5+11 con servidor; 14+3 sin servidor) |
| F05 presupuestos (262) | `budget.mjs --check` + `orphans.mjs` | PASS: specs 181/182, rust 183 (baseline 171: crecimiento PG/F, sin pérdida), tools 8, configs 69, huérfanos 0 |
| R3 muestra (246 §2) | `rig_pose_atomicity` 6 (bevy) · `rig_service` 3 · `rig_service_path` 2 (bevy) · `rig_parity` 1 · `atlas_derivatives` 8 (model) · `doctor` 30 · `shared_runtime_equivalence --ignored` 2 · `production_render --ignored` 1 (GPU real, exec 6,08 s) · `wasm-build` 10/10 (vía r13) | todo ok, exec ≤2 s salvo `production_render` |

**Sin regresiones detectadas** en ninguna suite focal ejecutada
(30 invocaciones cargo focales —más las 2 ignoradas con servidor
propio de §2— + legs node/pipelinek, todas en verde salvo el
FAIL documental de §4).

## 4. Matriz por interfaz (evidencia ejecutada, no inventario)

Recuento independiente de `crates/editor-protocol/capabilities.json`
en esta sesión: **150 entradas** (108 available, 24
not-implemented, 18 ui-only), frente a las 133 (91/24/18) de
TASK-246: +17 available por las ops PG (`selection.*`,
`change_set.*`, `discovery.*`, `gallery.*` ×5, `playground.*` ×2,
`editor-playtest.*` ×3 y afines). `capability_inventory` → 4 ok y
`capability_passport` → 6 ok fijan la consistencia
inventario/pasaportes. **FAIL documental nuevo (menor, no de
comportamiento):** la matriz commiteada
`docs/agentic-parity-matrix.md` sigue diciendo «Inventory
entries: 133» con **cero filas** de playground/gallery/playtest, y
regenerarla hoy crashea sin escribir nada:

```
python3 scripts/generate-parity-matrix.py → EXIT 1
ValueError: unclassified capability editor-playtest.verify (adapter=editor-application)
  (scripts/generate-parity-matrix.py:241, classify)
diff commiteado-vs-transitorio = 0 líneas (crash antes de escribir);
fichero restaurado con git checkout, árbol tracked limpio
```

Es la evolución del FAIL menor de TASK-246 §5.1 (entonces la
regeneración borraba un apéndice manual; ahora ni siquiera
completa). No afecta a ningún PASS de comportamiento —los tests
de inventario/pasaporte leen el JSON, no el `.md`—, pero la
matriz publicada no es hoy una fuente regenerable: queda
registrado, sin arreglarlo (mandato: sin tocar core en
aceptación).

| Interfaz | Veredicto | Evidencia primaria (esta sesión) |
|---|---|---|
| GUI | PASS acotado / NOT_RUN PG | **Ejecutada de verdad**: `bld e2e npx playwright test --config=playwright.full.config.ts tests/rig-studio.spec.ts --workers=1` → 1 passed (25,7 s; wall 28 s), Chromium + dev server Vite + WASM reales. Caveat de procedencia: los artefactos frontend (`node_modules`/`dist`/`src/wasm`) ya existían en este checkout compartido y no los reconstruí; el `wasm-build` fixture pasa 10/10. Superficies GUI de PG: **NOT_RUN** — `grep playground\|gallery frontend/src` vacío (no hay paneles), el snapshot de playground declara `gui-panel` NOT_RUN (asertado en suite) y la galería declara sin superficie GUI por pasaporte (test homónimo ok) |
| SDK | PASS | Lab manual desde vacío por `editor-sdk-server` (§1.1); flujos SDK de `playground`/`gallery`/`selection_service`/`changeset_service` en verde (§3); bundle TS compilado y ejecutado dentro del sandbox (§2) |
| DSL/CLI | PASS acotado | No existe superficie DSL distinta en el inventario: el dispatch scene-CLI es el embudo compartido (así lo documenta PG10). Ejecutado: CLI byte-idéntico al SDK en playground (§1.2), CLI=MCP=SDK en gallery, `rig_parity` 1 ok (CLI real con errores byte-iguales) y CLI de playtest 8 ok con localización idéntica al servicio |
| MCP | PASS | `mcp_lists_playground_tools_and_snapshot_matches_cli` ok; `rig_parity` con MCP stdio real ok; allowlist MCP derivada de pasaportes visible en el sobre sandbox (§2) |
| WebMCP | NOT_RUN | Sin sesión de navegador WebMCP ejecutada en esta sesión; solo derivación pasaportes (inventory/passport 4+6 ok). Declarado, no PASS por inventario |
| Code Mode | PASS con proveedor real | §2: 11/11 dentro de OpenSandbox propio (incl. bundle TS y medición compuesto-vs-directo) + programa del Lab hasta WIN. Acotación: `rig.*` dentro del sandbox sin test específico (§2) |

## 5. Benchmark frío/caliente, llamadas, bytes y tiempos

Método: baseline versionado de TASK-262
(`tools/pipeline-inventory/budget-baseline.json`, commit
`cbfd034`: quick frío 55,157 s, caliente 16,999 s, presupuesto
caliente ≤60 s) + `tools/r13-benchmark.sh` de TASK-246. Llamadas/
bytes/tiempos salen de las líneas `MEASURE`/`RIG260` que las
propias suites imprimen (capturadas con `--nocapture`), de
`wc -c`/`md5sum` propios y de los `finished in` del harness.

| Medición | Valor observado (esta sesión) | Baseline / presupuesto | Veredicto |
|---|---|---|---|
| Quick gate PipelineK **caliente** (`$PWD/target` templado) | **19 s**, SUCCESS | 16,999 s (262); ≤60 s (R1 §6) | PASS dentro de presupuesto (orden del baseline; wall incluye overhead pipelinek) |
| Quick gate PipelineK **frío** (target `mktemp` nuevo, borrado tras medir) | **54 s**, SUCCESS | 55,157 s (262) | PASS: reproduce el baseline; cierra el NOT_RUN de frío de TASK-246/261 |
| `r13-benchmark.sh` completo (builds templados + Lab + verify + orphans + wasm-build) | wall 34 s, EXIT 0 | TASK-246: legs equivalentes en verde | PASS |
| Lab por SDK: llamadas, bytes, determinismo | 17 pasos SDK; escena 147196 B; md5 idéntico al commiteado; verify 5/5 | md5 `ff59ca20…` (245/246) | PASS |
| Code Mode compuesto vs directo (`composed_vs_direct_mcp_measurement`) | llamadas 6 = 6; payload 3876 B vs 8072 B; duración 489 ms (incl. arranque sandbox) vs 7 ms (solo secuencia); round_trips 1 vs 6 | TASK-195 (mismo método) | PASS acotado: -52 % bytes en 1 round-trip; la latencia incluye setup, alcance declarado por la propia línea MEASURE |
| Programa del Lab en sandbox | mcp_calls=4; payload_bytes=3488; duration_ms=407; escena sandbox 3809 B → WIN `play-scene` | TASK-246 §1.3 (4 llamadas, WIN) | PASS |
| Deltas F03 (`RIG260`) | respuesta delta 532 B vs snapshot 24999 B (-98 %); latencia/op 33,3 ms vs 40,8 ms (n=15, incluye IO de store) | — (primera medición cruzable) | PASS: el incremental transfiere ~47× menos y no es más lento |
| Suites pesadas | `composition_lab` exec 49,20 s; `differential_contract` exec 49,05 s; `generators --ignored` 18,73 s; `code_mode --ignored` 12,94 s; `production_render --ignored` 6,08 s | 246: 47,42/49,26/19,61/—/5,92 | Sin regresión (mismo orden) |
| Tokens | — | — | **NOT_RUN**: no hay LLM en este bucle; la propia medición declara «tokens=NOT_RUN (payload_bytes is a byte proxy)». No se inventa ningún % |

Los objetivos porcentuales R2 (≥50 % tiempo, ≥70 % tokens)
siguen sin baseline «antes» versionado para el flujo agéntico
completo (L-17): con el baseline de TASK-262 sí son verificables
el frío y el caliente del quick gate (arriba), y nada más se
afirma en porcentaje.

## 6. Huecos restantes (contraste con el ledger R3 de TASK-246 §6)

Todo hueco tiene fila aquí o en L-01..L-17 (TASK-233/246, que se
mantienen vigentes). «PASS» de §3 = modelo/servicio/CLI/MCP
nativo ejecutado por mí; nunca equivale a GUI.

| Área | Estado demostrado aquí | Hueco restante (NOT_RUN / deferral / FAIL) |
|---|---|---|
| **Matriz de paridad (nuevo)** | Inventario 150 recontado; tests inventario/pasaporte 4+6 ok | **FAIL**: `.md` commiteado obsoleto (133, cero filas PG) y generador crashea (`editor-playtest.verify`, §4). Sugerencia: clasificar el adapter `editor-application` de las ops PG en el generador y regenerar |
| GUI navegador | Panel de rig ejecutado real 1 passed (§4) — mejora el NOT_RUN de 246/261, con caveat de artefactos preexistentes | Paneles PG (playground/galería/canvas/sketch/playtest) **NOT_RUN**: sin código frontend. Paneles de física/mundo/audio/localización/material: NOT_RUN (L-05, sin cambio) |
| WebMCP / TS tipado | Derivación por pasaportes (tests ok) | WebMCP de rig y de ops PG: NOT_RUN ejecutado. Métodos TS tipados: NOT_RUN (no existen); el bundle sí corre en sandbox (§2) |
| Code Mode `rig.*` en sandbox | Canal completo 11/11 + allowlist con `rig.*` (§2) | Ejecución de `rig.*` **dentro** del sandbox sin test específico: NOT_RUN acotado |
| Runtime/export | Partida por `play-scene` (Lab + sandbox); BSN en harness reproduce WIN | `.bsn` standalone sin `main`/`App`: **FAIL heredado** L-06/CL9 (sonda §1.3: 9 spawns, 0 main). Gravedad/dinámica con backend: NOT_RUN (L-07/L-08/CL2, sin cambio) |
| Atlas / física / material / mundo / audio / localización | `atlas_derivatives` 8 ok; resto de servicios/CLI de la muestra R3 en verde (§3) | Formatos GPU BC/DXT/KTX2/Basis NOT_RUN (L-03); superficies e inventario de audio/localización/material siguen según ledger 246 §6, sin cambio de estado |
| Gates/verificación | Frío 54 s y caliente 19 s medidos (§5); `code_mode` 11/11 (§2); orphans PASS 182/181/1 | Gates `contracts`/`full` integrales: NOT_RUN. Tokens y % R2: NOT_RUN (§5). Sello WASM vivo contra árbol empaquetado: NOT_RUN (el fixture 10/10 sí pasa; la verificación viva no se ejecutó) |

**Huecos críticos heredados sin cerrar:** GUI PG (§4), `.bsn`
standalone (L-06) y —si el supervisor lo eleva— gravedad/dinámica
(L-07/L-08). El FAIL de la matriz es documental y no bloquea
comportamiento, pero es nuevo en este evolutivo y debe quedar
registrado igual. **Cerrados en esta sesión** respecto a
TASK-246/261: frío del quick gate (54 s medido), batería
`code_mode` ignorada completa con bundle TS (11/11), y GUI de
navegador ejecutable para el panel de rig en este checkout.

## 7. Veredicto por criterio de aceptación (TASK-257)

- **AC1** «Dos composiciones reutilizando piezas, fallo
  deliberado, exportación ejecutable, OpenSandbox real y GUI;
  matriz PASS/FAIL/NOT_RUN por interfaz; benchmark frío/caliente
  con baseline; no cerrar con huecos críticos»: **PASS con
  caveat.** Dos composiciones ejecutadas por mí reutilizando
  piezas (§1.1 Lab SDK desde vacío; §1.2 playground+gallería
  sobre kit/generador existentes); fallo deliberado localizado
  en partida (§1.1) y en replay con corrección solo propuesta
  (§1.3); exportación compilada y ejecutada en harness (§1.3,
  caveat standalone); OpenSandbox real con servidor propio y
  limpieza verificada (§2); GUI real ejecutada para el panel de
  rig con las superficies PG declaradas NOT_RUN (§4); matriz
  por interfaz con evidencia ejecutada (§4, incluido el FAIL
  documental nuevo); benchmark frío/caliente contra el baseline
  de TASK-262 y llamadas/bytes/tiempos medidos (§5; tokens
  NOT_RUN). No se cierra con huecos críticos ocultos: quedan
  declarados en §0/§6.
- **AC2** «Reejecutar Composition Lab con SDK/OpenSandbox, GUI
  y exportación real; contrastar huecos R3 y regresiones; medir
  llamadas, bytes y tiempos; tokens solo si disponibles»:
  **PASS con caveat.** Lab por SDK (§1.1), por OpenSandbox hasta
  WIN (§2) y exportación real en harness (§1.3); GUI del panel
  de rig real y paneles PG NOT_RUN (§4); huecos R3 contrastados
  fila a fila en §6 (dos cerrados, el resto vigentes sin
  cambios); regresiones focales del evolutivo completo en verde
  (§3); llamadas/bytes/tiempos en §5 y tokens NOT_RUN con la
  causa exacta.
- **AC3** «Evidencia primaria atribuida a revisión, comando,
  artefacto, resultado y límites; supervisor comprueba destino
  y AC»: **NOT_RUN (fuera de mi alcance).** Este informe atribuye
  cada resultado a HEAD `3679458`, comando focal exacto,
  conteos/execs observados y límites (§4–§6). Corresponde al
  supervisor reverificarlo, decidir si acepta la condición del
  §0 o eleva algún hueco a bloqueante, y solo entonces cerrar
  TASK-257. Esta auditoría no se autoaprueba ni marca la tarea
  como Done, y no se ha tocado `backlog/`.

### Veredicto global

**PG11 aceptado condicionado.** PG01–PG10 y F01–F05 se sostienen
tras re-ejecución independiente (con las acotaciones de §4/§6:
GUI PG y WebMCP NOT_RUN, `.bsn` standalone FAIL heredado, matriz
doc desactualizada con generador roto, tokens NOT_RUN).
Aceptación global plena: **no procede** mientras queden los
huecos críticos declarados. Lista de cierre sugerida para el
supervisor: (1) arreglar `generate-parity-matrix.py` para las
ops PG con adapter `editor-application` y regenerar la matriz a
150 entradas; (2) decisión sobre L-06 (`.bsn` autónomo) y
L-07/L-08 (gravedad/dinámica); (3) paneles GUI PG o aceptación
explícita de su NOT_RUN continuado; (4) tokens solo cuando haya
un bucle LLM medible; (5) test específico de `rig.*` dentro del
sandbox si se quiere cerrar esa acotación de §2.


