# Aceptación independiente de la consolidación creativa CC (TASK-274 / CC12)

Revisión independiente, mandato adversarial como en TASK-246/257:
ningún cierre CC01–CC11 (TASK-263..273) se acepta sin
re-derivación. Cada PASS se apoya en un comando ejecutado en esta
sesión sobre el HEAD auditado; lo no ejecutable aquí es NOT_RUN
con motivo exacto. Sin corrección de código de producto ni de
backlog: los defectos quedan registrados para el supervisor
(§7) y este documento es el único fichero de la tarea.

- HEAD auditado: `ac8e690` (apertura de TASK-274; contiene CC01
  `312cbbd`, CC02 `b30f819`, CC03 `3c31c92`, CC04 `e1660c4`,
  CC05 `b3c4b2c`, CC06 `b714620`, CC07 `bfe11bb`, CC09 `e5f8b2b`,
  CC10 `add7efd`, CC11 `4e4a554` + cierre `2d5e8d2`).
- Fecha: 2026-12-24. Máquina: Linux `bazzite-rubentxu`, checkout
  compartido con `target/` templado y frontend ya construido
  (`frontend/node_modules`, `frontend/dist`, `frontend/src/wasm`
  presentes, gitignored) — como en TASK-257, y así se declara
  donde importa (§4 GUI).
- Árbol tracked: al abrir, limpio; durante la sesión aparecieron
  modificaciones ajenas en `.gitignore`, `justfile` y
  `pipelines/ci/quick.pipeline.kts` (una línea del stage
  `pipelines-validate` que añade un pipeline de release; no
  autoría de esta sesión, no tocadas). El hallazgo §5 se
  confirmó también sobre el commit (`git grep task269 HEAD --
  pipelines/` vacío), así que es independiente de ese WIP.
- Aislamiento: `CARGO_TARGET_DIR=$PWD/target` en **cada** build
  vía `bld rust` (slice acotada), comandos focales
  `-p <crate> --test <suite>`; jamás `--workspace` a pelo.
- Método de tiempos: `date +%s` alrededor de cada comando (wall,
  resolución 1 s) + `finished in` del harness cuando existe.

## 0. Veredicto en una lectura

**SIN aceptación global.** Todo el comportamiento CC ejecutable
re-derivado está en verde (§1–§4): ciclo de vida transaccional y
undo semántico con recibo, composición tipada con
experimento compuesto, presupuestos acumulados y cancelación
propagada, replay de proyectos reales, diagnóstico causal,
playground SDK≡CLI≡MCP, corpus de galería, OpenSandbox real
completo (11/11 + 5/5 + programa del Lab hasta WIN con servidor
propio) y GUI/WebMCP reales del Playground (2/2). Pero queda un
**defecto nuevo bloqueante de integración** (§5/§7, D-CC1):

- **D-CC1 (nuevo):** la spec `task269-playground.spec.ts` y su
  config nunca se cablearon en ningún pipeline. Hoy
  `orphans.mjs`, `inventory.mjs` y `budget.mjs --check` salen 1,
  `tools/r13-benchmark.sh` aborta antes de su leg `wasm-build`, y
  el quick gate (y por tanto contracts) **falla en su primer
  stage** sin llegar a compilar: no existe tiempo frío/caliente
  SUCCESS medible contra el baseline de TASK-262 (§5). El
  comportamiento que la spec prueba es real y pasa (§4); el
  defecto es de cableado/inventario, no de comportamiento.

Huecos heredados que se mantienen sin cerrar: `.bsn` standalone
sin `main`/`App` (FAIL L-06, re-sondeado en §1.3), tokens
NOT_RUN (sin bucle LLM), pasos de generación y playtest del
Playground en el lane wasm declarados `not_run` por la propia
spec (§4), y `rig.*` dentro del sandbox sin test específico
(acotación de TASK-257 §2, vigente). Si el supervisor eleva
D-CC1 —su efecto es que el gate rápido está rojo en HEAD—, el
veredicto pasa a «no aceptado hasta cerrarlo», como en
TASK-246 §0. Cerrado en esta sesión respecto a TASK-257: la
matriz de paridad ya regenera byte-idéntica (EXIT 0, diff 0; el
FAIL documental de A257 §4 quedó resuelto por TASK-271) y la
GUI del Playground existe y se ejecutó (§4).

## 1. Composiciones, undo semántico y exportación (AC1)

### 1.1 Composición A: Composition Lab desde vacío por SDK

Reejecutado vía `tools/r13-benchmark.sh` (§5 para el estado
completo del script):

```
COMPOSITION-LAB BUILD PASS: 17 steps, 1 scene   (directorio vacío)
md5sum escena commiteada = ff59ca20630315d29213a568171cbbf3
md5sum escena reconstruida = ff59ca20630315d29213a568171cbbf3
cmp → IDENTICAL
verify.py 5/5 vía play-scene (committed scene):
  win.txt          outcome=win         score=2/2 ticks=19 exit 0
  lose-hazard.txt  outcome=lose_hazard score=0/2 ticks=6  exit 1
  lose-enemy.txt   outcome=lose_enemy  score=0/2 ticks=15 exit 1
  gate.txt         outcome=playing     score=1/2 ticks=14 exit 2
  restart-win.txt  outcome=win         score=2/2 ticks=19 exit 0
play-scene sobre la escena RECONSTRUIDA → RESULT win 2/2 ticks=19 exit 0
```

**PASS.** Autoría desde vacío determinista byte-idéntica,
re-derivada con el binario `editor-sdk-server` de producto (el
md5 coincide con TASK-245/246/257). Suite completa en §3
(13 passed/1 ignored, exec 48,54 s).

### 1.2 Composición B reutilizando piezas: Playground + galería + corpus

```
-p editor-application --test playground → 4 passed, exec 0,22 s:
  sdk_flow_composes_scene_variants_annotation_approval_and_playtest
  cli_flow_repeats_sdk_result_byte_identical_and_both_reopen_and_edit
  mcp_lists_playground_tools_and_snapshot_matches_cli
  failed_and_rejected_flows_write_nothing
-p editor-application --test gallery → 5 passed, exec 0,16 s (2 composiciones)
-p editor-application --test gallery_corpus → 6 passed, exec 0,08 s (4 entradas CC10)
-p editor-application --test playground_graphic → 4 passed, exec 0,07 s
```

**PASS.** La composición B parte de proyecto vacío y compone
piezas existentes (kit `platformer`, generador de fragmentos,
escenas de galería) sin núcleo nuevo; el flujo JSON por el
dispatch CLI produce bytes idénticos al SDK, ambos proyectos
reabren y editan por CLI, y el snapshot MCP stdio coincide.
Conflicto de dependencias, fuente rota, variante desconocida y
publicar+rechazar dejan el proyecto byte-idéntico (asertado en
las suites). El corpus CC10 ejecuta las 4 entradas reales de
`gallery/` como fixtures L1, incluida la deriva deliberada
(`corpus_drifted_package_fails_naming_the_entry`).

### 1.3 Experimento compuesto, ChangeSets y undo semántico; exportación

```
-p editor-application --test typed_composition → 5 passed, exec 0,05 s:
  three_step_typed_chain_composes_and_reproduces
  kind_mismatch_fails_preflight_without_executing_anything
  wrong_pin_fails_before_consumer_executes
  missing_input_and_bad_references_fail_typed
  sandbox_step_with_typed_input_fails_typed
-p editor-application --test experiments → 15 passed, exec 0,31 s, incl.:
  three_variants_reproducible_and_base_intact
  publish_selected_variant_only_via_changeset
  session_variant_budget_rejects_without_executing
  session_byte_budget_rejects_without_executing
  accumulated_run_time_budget_rejects_new_runs
  expired_candidates_free_session_budget
  cancel_during_active_generation_stops_work_and_stores_nothing
  concurrent_run_limit_rejects_typed_without_executing
-p editor-application --test changeset_service → 9 passed, exec 0,02 s:
  lifecycle_propose_inspect_preview_reject_apply_undo_redo
  mid_apply_failure_is_atomic_and_keeps_proposal_pending
  session_and_port_record_identical_history …
-p editor-application --test changeset_undo_redo → 7 passed, exec 0,01 s:
  session_group_undo_redo_as_one_unit_with_receipt
  port_group_undo_redo_as_one_unit_with_receipt
  sequential_proposals_undo_as_separate_units_without_erasing_history
  diverged_same_resource_edit_refuses_typed_and_preserves_state_and_history
  diverged_structural_edit_fails_group_undo_atomically
  empty_history_undo_redo_fail_typed_and_touch_nothing
  cli_apply_receipt_exposes_change_id_and_op_count
-p editor-application --test composition_lab → 13 passed / 1 ignored,
  exec 48,54 s, incl. bsn_export_matches_emitter_output,
  bsn_export_reproduces_the_win, lab_authored_from_empty_wins_and_reopens_with_rig
Sonda propia: grep -c "^pub fn spawn" export/composition-lab.bsn → 9;
grep "fn main|App::" → vacío
```

**PASS en composición/undo; PASS con caveat en exportación.**
El experimento compuesto tipado (cadena de 3 pasos con
referencias por kind y pins de versión) reproduce; el
experimento publica su variante solo vía ChangeSet; aplicar un
grupo y deshacerlo devuelve el documento al estado previo como
unidad semántica con recibo (`change_id` + conteo de ops por
CLI), también por el puerto GUI; una edición divergida sobre el
mismo recurso o estructural se niega tipada/atomicamente
conservando estado e historial. La exportación real (`.bsn`)
compila y en el harness reproduce el WIN, y los proyectos
resultantes reabren (playground §1.2, Lab §1.1); como ejecutable
autónomo sigue sin `main`/`App` (9 spawns, sonda idéntica a
TASK-246 §1.4 y TASK-257 §1.3): **FAIL heredado L-06/CL9**.

## 2. Fallo deliberado localizado: diagnóstico causal (AC1)

Tres ejes de defecto inyectados, reejecutados por mí (los dos
primeros también como tests individuales filtrados):

```
-p editor-application --test typed_composition kind_mismatch → 1 passed:
  kind_mismatch_fails_preflight_without_executing_anything
  (wrong_pin_fails_before_consumer_executes en la suite §1.3)
-p editor-application --test experiments → session_*_budget_rejects_*
  (presupuesto acumulado excedido: rechaza sin ejecutar nada)
-p editor-application --test playtest → 15 passed, exec 0,28 s, incl.:
  cli_verify_seeded_tamper_locates_first_divergent_tick
  service_verify_seeded_tamper_matches_cli_localization
  diagnosis_seeded_tamper_names_observation_and_compatible_hypotheses_without_asserting_cause
  diagnosis_tick_zero_document_drift_proposes_for_resolved_stable_id
  diagnosis_duplicate_names_resolve_by_authored_value_or_refuse_ambiguous
  diagnosis_missing_entity_refuses_typed_without_translation_correction
  document_replay_tamper_locates_and_inspect_runs_playback
  document_replay_foreign_worlds_fail_typed_world_mismatch_never_pass
  correction_for_document_drift_is_proposed_never_applied_without_permission
  cli_propose_correction_on_seeded_tamper_refuses_typed_and_stages_nothing
-p editor-application --test playtest diagnosis_seeded_tamper → 1 passed
```

**PASS.** Cada defecto se localiza en su nodo: el mismatch de
kind/pin falla en preflight del paso consumidor sin ejecutar
ningún generador; el presupuesto (variantes, bytes, tiempo
acumulado, concurrencia) rechaza sin ejecutar ni almacenar; el
replay manipulado se localiza en el primer tick divergente con
la misma localización por CLI y por servicio, el diagnóstico
nombra observación e hipótesis compatibles **sin afirmar
causa**, la deriva de documento en tick 0 propone corrección
para el ID estable resuelto (ambigüedad por nombre duplicado →
resuelve por valor autorado o se niega), y ninguna corrección se
aplica sin permiso: en tamper se niega tipada y no stagea nada,
en deriva queda solo propuesta. Nada parcial se aplica en
ningún eje (incl. el undo divergido de §1.3).

## 3. OpenSandbox real con servidor propio (AC1)

Servidor levantado **por esta sesión** según
`docs/code-mode-opensandbox.md` (binario `opensandbox-server`
1.3.1 de la caché `uv`, clave sintética local, puerto propio
**18371** verificado libre con `ss` antes, rango 46200–46300,
`publish_host = 127.0.0.1`, egress `dns`; snapshot docker
previo: los mismos 4 ajenos parados). Bundle TS del SDK
compilado por mí (`tsc -p frontend/src/sdk/tsconfig.json`)
para no saltarme ningún test:

```
curl /health → {"status":"healthy"}   curl /version → {"version":"1.3.1"}
-p editor-application --test code_mode -- --ignored --nocapture
→ 10 passed / 1 failed (exec 15,36 s): solo falló
  sdk_bundle_program_runs_inside_sandbox por TASK195_SDK_BUNDLE_DIR
  ausente (entorno, no producto); recompilado el bundle y
  reejecutado ese test → 1 passed (3,90 s). Total: 11/11.
MEASURE composed calls=6 duration_ms=500 (incl. setup sandbox) payload_bytes=3876 round_trips=1
MEASURE direct  calls=6 duration_ms=7   (solo secuencia)      payload_bytes=8072 round_trips=6
MEASURE tokens=NOT_RUN (no LLM in this loop; payload_bytes is a byte proxy)
-p editor-application --test generators -- --ignored
→ 5 passed / 0 failed, exec 16,17 s
editor-code-mode --project-dir <vacío> \
  --program examples/composition-lab/opensandbox_program.js
→ outcome=completed mcp_calls=4 payload_bytes=3488 duration_ms=453,
  OPENSANDBOX_SCENE_SAVED entities=4, exit 0 (wall 4 s)
play-scene --scene …/scenes/sandbox-lab.scene.json --inputs "R,R,R,R,R"
→ RESULT outcome=win score=1/1 ticks=5 player=(100,0) exit 0
GET /sandboxes tras las corridas → items [] (autoborrado)
Servidor parado por su grupo (pid propio): puerto 18371 libre,
docker ps -a antes/después IDÉNTICO (cero residuos propios)
```

**PASS (evidencia primaria, no mocks).** Batería `code_mode`
completa 11/11 (incl. bundle TS, denegaciones de allowlist/
escape, secreto del proveedor y centinela del host ausentes,
egress denegado, límites cgroup/timeout/salida/llamadas) y
`generators` 5/5 (determinismo nativo≡sandbox, artefacto grande
publicado intacto, sobre-presupuesto rechazado sin publicar).
Acotación heredada de TASK-257: la ejecución de `rig.*`
**dentro** del sandbox sin test específico sigue NOT_RUN
específico (el sobre del programa del Lab sí lista `rig.*` en
su allowlist, visible en la salida anterior).

## 4. GUI Playground y WebMCP donde existe superficie (AC1)

Reejecutado lo barato y real; el resto se hereda con referencia:

```
cd frontend && npx playwright test --config=playwright.task269.config.ts --workers=1
→ 2 passed (33,2 s; wall 34 s), Chromium + Vite + WASM reales:
  ✓ full flow from the GUI panel over the shared core (17,9 s)
    TASK269[before] {"entities":0} → [after-apply] {"entities":1}
    → [done] {"annotated":"task269-created"}
  ✓ WebMCP playground tools on the graphic session (13,0 s)
    TASK269[webmcp-done] {"entities":2}
webmcp-adapter headless proof (tsc a dir temp + node, vía cabecera
del propio test): WEBMCP NODE PROOF: PASS (110 assertions), wall 1 s
```

**PASS acotado.** El panel Playground existe
(`frontend/src/components/PlaygroundPanel.tsx`, 445 líneas;
TASK-269) y el flujo GUI→core compartido se ejecutó en
navegador real leyendo el documento vivo, no solo el reporte;
WebMCP descubrió e invocó `playground.run`/`playground.snapshot`
sobre la sesión gráfica en Chromium real, y el adaptador
headless pasa 110 aserciones. Límites declarados por la propia
spec (cabecera de `task269-playground.spec.ts`): el paso de
generación del experimento es `not_run` tipado en el lane wasm
(hilo watchdog no disponible en wasm32; el core de generación se
prueba host-side en `playground_graphic`, §1.2) y el paso
playtest es NOT_RUN en wasm (core de replay solo nativo; el
snapshot debe y hace declararlo). Panel de rig en navegador:
heredado de TASK-257 §4 (1 passed), no reejecutado aquí por
alcance barato; resto de paneles GUI: NOT_RUN sin cambio.
**Pero** esta spec está huérfana de pipelines (D-CC1, §5): pasa
ejecutándola a mano y hoy ningún gate la ejecuta.

## 5. Benchmark frío/caliente e inventario (AC1) — FAIL por D-CC1

Método según TASK-262: baseline versionado
(`tools/pipeline-inventory/budget-baseline.json`, commit
`cbfd034`: frío 55,157 s, caliente 16,999 s, presupuesto
caliente ≤ 60 s) + `bld rust pipelinek run
pipelines/ci/quick.pipeline.kts` en caliente (`$PWD/target`
templado) y en frío (`CARGO_TARGET_DIR` a `mktemp` nuevo,
borrado tras medir). Llamadas/bytes/tiempos salen de las líneas
`MEASURE` de las suites (§3), del md5 del Lab (§1.1) y de los
`finished in` del harness. Ningún porcentaje inventado.

```
node tools/pipeline-inventory/budget.mjs --check → EXIT 1
  BUDGET FAIL spec orphans: 1 (must be 0)
  test budget: specs 181/183, rust 187, tools 8, gallery 4, configs 70
node tools/pipeline-inventory/orphans.mjs → EXIT 1
  ORPHAN task269-playground.spec.ts tags=-
  CONFIG-NOT-IN-PIPELINE playwright.task269.config.ts (info)
node tools/pipeline-inventory/inventory.mjs → EXIT 1 (mismo huérfano)
bash tools/r13-benchmark.sh → legs Lab PASS (md5 idéntico, verify 5/5,
  WIN reconstruida); aborta en el leg orphans (set -e) ANTES del leg
  wasm-build; ejecutado aparte: wasm-build 10 pass / 0 fail
quick gate CALIENTE → FAILURE en 5 s en el primer stage:
  [stage: spec-inventory] ERROR shell exited with code 1
  (ORPHAN task269-playground.spec.ts) — nunca compila Rust
quick gate FRÍO (target mktemp nuevo) → FAILURE en 1 s, mismo stage;
  target creado 0 B y borrado — nunca compila Rust
python3 scripts/generate-parity-matrix.py → EXIT 0, diff 0 líneas
  (150 capabilities; TASK-271 arregló el crash de A257 §4; restaurado)
capability_inventory 4 passed + capability_passport 7 passed
  (editor-protocol; recuento propio: 150 ≡ 108 available,
   24 not-implemented, 18 ui-only)
```

| Medición | Valor observado (esta sesión) | Baseline / presupuesto | Veredicto |
|---|---|---|---|
| Quick gate **caliente** | **FAILURE a los 5 s** (stage 1, huérfano) | 16,999 s SUCCESS; ≤ 60 s | **FAIL (D-CC1)**: sin tiempo SUCCESS; no comparable |
| Quick gate **frío** | **FAILURE a los 1 s** (mismo stage; target 0 B) | 55,157 s SUCCESS | **FAIL (D-CC1)**: el frío ni siquiera compila |
| `budget.mjs --check` | EXIT 1, 1 spec huérfana (181/183) | PASS en baseline `cbfd034` | **FAIL (D-CC1)**; el crecimiento 182→183 specs y 171→187 rust es crecimiento válido, el huérfano no |
| `r13-benchmark.sh` | Lab PASS; aborta en orphans antes de wasm-build | TASK-246: todo verde | **FAIL parcial (D-CC1)**; wasm-build aparte 10/10 |
| Lab por SDK | 17 pasos; md5 `ff59ca20…` idéntico; verify 5/5 | md5 `ff59ca20…` (245/246/257) | PASS |
| Code Mode compuesto vs directo | 6 = 6 llamadas; 3876 B vs 8072 B; 500 ms (con setup) vs 7 ms; round_trips 1 vs 6 | TASK-195/257 (mismo método) | PASS acotado (alcance en la propia línea MEASURE) |
| Programa del Lab en sandbox | mcp_calls=4; 3488 B; 453 ms; escena → WIN | TASK-246/257 | PASS |
| Suites focales CC (caliente) | changeset 9+7, typed 5, experiments 15, playtest 15, playground 4, gallery 5+6+4 — exec ≤ 0,31 s c/u | — | PASS (tiempos en §1–§2) |
| Suite pesada | `composition_lab` exec 48,54 s (wall 51 s) | 257: 49,20 s | Sin regresión (mismo orden) |
| Tokens | — | — | **NOT_RUN**: sin LLM en este bucle; `payload_bytes` es proxy declarado |

Lectura honesta: el benchmark frío/caliente **no se puede
reproducir hoy** porque el gate no llega a ejecutar el trabajo
que se mediría. Los tiempos focales calientes de arriba son la
evidencia de que el comportamiento CC no se ha degradado; no se
sustituyen por un «frío/caliente SUCCESS» que no ocurrió. Arreglar
D-CC1 (cablear la spec o declararla exclusión conocida visible)
restaura el gate y hace el frío/caliente medible de nuevo
contra 55,157 s / 16,999 s.

## 6. Matriz por interfaz (evidencia ejecutada, no inventario)

| Interfaz | Veredicto | Evidencia primaria (esta sesión) |
|---|---|---|
| CLI | PASS | `cli_flow_repeats_sdk_result_byte_identical_and_both_reopen_and_edit` y `cli_apply_receipt_exposes_change_id_and_op_count` ok; CLI de playtest localiza igual que el servicio (§2); Lab por SDK+`play-scene` (§1.1). Caveat de gate: el quick gate CLI-ejecutado por PipelineK falla en inventario antes de cualquier leg (§5, D-CC1) |
| SDK / transporte | PASS | `sdk_flow_composes_…` ok; Lab desde vacío por `editor-sdk-server` 17 pasos md5 idéntico (§1.1); bundle TS compilado por mí y ejecutado dentro del sandbox (§3) |
| MCP | PASS | `mcp_lists_playground_tools_and_snapshot_matches_cli` ok (stdio real); `cli_and_mcp_match_sdk_for_gallery_operations` ok; allowlist MCP derivada de pasaportes visible en el sobre sandbox (§3) |
| Code Mode | PASS con proveedor real | §3: 11/11 dentro de OpenSandbox propio + programa del Lab hasta WIN. Acotación: `rig.*` dentro del sandbox sin test específico (NOT_RUN acotado, heredado) |
| WebMCP | PASS acotado | Navegador real: test 2 de la spec TASK-269 (descubre/invoca `playground.*`) pass; adaptador headless 110 aserciones PASS (§4). Límites: pasos generación/playtest `not_run` en lane wasm (declarados); la spec está huérfana de pipelines (D-CC1) |
| GUI | PASS acotado | Panel Playground real: test 1 de la spec TASK-269 pass leyendo el documento vivo (§4), con generación `not_run` en wasm. Panel de rig: heredado TASK-257 §4 (1 passed, no reejecutado). Resto de paneles: NOT_RUN sin cambio |

## 7. Defectos y huecos restantes

| ID | Área | Estado demostrado aquí | Hueco / corrección sugerida |
|---|---|---|---|
| **D-CC1 (nuevo, bloqueante de gate)** | Inventario/pipelines TASK-269 | Spec+config reales y en verde a mano (§4), pero **ningún pipeline los referencia** (`git grep task269 HEAD -- pipelines/` vacío): `orphans`/`inventory`/`budget --check` EXIT 1, r13 aborta, quick+contracts rojos en HEAD (§5) | Cablear `task269-playground.spec.ts` (+ su config `playwright.task269.config.ts`) en el pipeline que corresponda (full/contracts, cohorte browser) o declararla exclusión conocida visible como `code-export.spec.ts`; refrescar baseline si crece el total. Sin esto no hay frío/caliente ni gate verde |
| L-06/CL9 (heredado) | Exportación `.bsn` | Compila y en harness reproduce el WIN (§1.3) | Standalone sin `main`/`App`: 9 spawns, 0 main (sonda propia). FAIL sin cambio |
| Tokens / % R2 | Benchmark | `payload_bytes` medido (§3/§5) | Tokens NOT_RUN: sin bucle LLM medible; ningún % se afirma |
| Lane wasm Playground | GUI/WebMCP | Panel+WebMCP reales pass (§4) | Generación (watchdog) y playtest (replay nativo) NOT_RUN en navegador, declarados `not_run` tipados; core probado host-side (`playground_graphic`, §1.2) |
| Code Mode `rig.*` | Sandbox | Canal 11/11 + allowlist con `rig.*` (§3) | Ejecución de `rig.*` dentro del sandbox sin test específico: NOT_RUN acotado (heredado de TASK-257) |
| Gates integrales | PipelineK | Suites focales CC en verde; quick rojo por D-CC1 | `contracts`/`full` integrales: NOT_RUN (contracts comparte el stage que falla). Panel de rig GUI: heredado TASK-257, no reejecutado |

**Huecos críticos abiertos:** D-CC1 (gate rápido rojo en HEAD:
bloquea la medición frío/caliente y deja la evidencia GUI de
CC07 fuera de todo gate) y el FAIL heredado L-06. Cerrados
respecto a TASK-257: matriz de paridad regenerable byte-idéntica
(TASK-271, verificado en §5) y superficie GUI/WebMCP del
Playground ejecutada en navegador real (§4).

## 8. Veredicto por criterio de aceptación (TASK-274)

- **AC1** «Matriz PASS/FAIL/NOT_RUN por interfaz con evidencia
  primaria reejecutada; benchmark frío/caliente reproducible
  contra el baseline de TASK-262»: **PASS con caveat grave.**
  Matriz por interfaz con evidencia ejecutada por mí en esta
  sesión (§6: CLI/SDK/MCP/CodeMode PASS, WebMCP/GUI PASS
  acotados con evidencia real). Benchmark: ejecutado el método
  de TASK-262, el resultado es **FAIL por D-CC1** — el gate
  muere en el stage de inventario en frío (1 s) y en caliente
  (5 s) y no existe tiempo SUCCESS que contrastar con
  55,157 s / 16,999 s (§5). Se declara así, sin sustituirlo por
  tiempos focales.
- **AC2** «Veredicto sin aceptación global si queda algún hueco
  crítico abierto, con la lista honesta de limitaciones»:
  **PASS.** Veredicto §0: sin aceptación global, con D-CC1 y
  L-06 como huecos críticos y la lista completa en §7.

### Veredicto global

**Consolidación creativa CC NO aceptada globalmente en esta
revisión.** El comportamiento CC01–CC11 se sostiene tras
re-ejecución independiente (§1–§4, §6) y el proveedor
OpenSandbox real queda re-verificado con servidor propio
(§3). Bloquea la aceptación global: (1) **D-CC1** — el quick
gate está rojo en HEAD porque la spec de la GUI/WebMCP de
TASK-269 nunca se cableó a ningún pipeline
(`budget.mjs --check` EXIT 1; frío/caliente no medibles);
(2) el FAIL heredado de la `.bsn` standalone (L-06).
Lista de cierre sugerida para el supervisor: (1) cablear o
excluir visiblemente la spec/config TASK-269, refrescar el
baseline si procede y re-medir frío/caliente contra TASK-262;
(2) decisión sobre L-06; (3) tokens solo cuando haya un bucle
LLM medible; (4) test específico de `rig.*` dentro del sandbox
si se quiere cerrar esa acotación. Esta auditoría no se
autoaprueba: corresponde al supervisor contrastar destino y AC
y cerrar TASK-274; no se ha tocado `backlog/` ni el core.
