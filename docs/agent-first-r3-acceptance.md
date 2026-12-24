# Aceptación independiente del evolutivo R3 (TASK-246 / R13)

Auditor independiente, mandato adversarial como en TASK-202/206/233:
ningún cierre R01–R12 (TASK-234..245) se acepta sin re-derivación.
Cada PASS se apoya en un comando ejecutado en esta sesión sobre el
HEAD auditado; lo no ejecutable aquí es NOT_RUN con motivo exacto,
nunca PASS por fe ni por inventario. Sin corrección de código de
producto: los FAIL/hallazgos quedan registrados para tareas nuevas.

- HEAD auditado: `965188b` (apertura de TASK-246, sobre `3c594f4`,
  cierre de TASK-245/R12; la serie R3 completa está pusheada en
  `main` bajo ese HEAD).
- Fecha: 2026-12-24. Máquina: Linux `bazzite-rubentxu`
  7.3.6-ogc4.1 x86_64, 64 cores, 94 GiB RAM.
- Aislamiento: worktree Git limpio propio;
  `CARGO_TARGET_DIR=$PWD/target` en **cada** build vía `bld rust`
  (slice acotada). Jamás `cargo test --workspace` a pelo ni
  target-dir global. Suites `editor-bevy` con
  `PKG_CONFIG_PATH=/tmp/alsa-shim.TD0FKx` (+ `LIBRARY_PATH`/
  `LD_LIBRARY_PATH` del shim, artefacto de entorno no commiteado,
  como en TASK-233 L-16).
- Script reproducible: `tools/r13-benchmark.sh` versionado junto a
  este informe (legs del Lab; los focales se citan con comando
  exacto en §4).

## 0. Veredicto en una lectura

**Aceptación R3 condicionada; NO se declara aceptación global.**
Condiciones: (a) la GUI de navegador es NOT_RUN en este worktree
limpio (sin frontend construido) — la edición nativa por sesión
SDK sí está probada y no la sustituye como paridad GUI;
(b) la exportación `.bsn` se ejecuta solo compuesta por
harness/adaptador, sin `main`/`App` autónomo (L-06 heredado);
(c) los huecos de §6 (superficies WebMCP/TS-SDK de rig, paneles GUI
de física/mundo/audio/localización/material, formatos GPU de
atlas, dinámica con backend físico, gravedad) quedan como deuda
declarada con follow-up, igual que en TASK-233. Si el supervisor
eleva alguno a bloqueante, el veredicto pasa a «no aceptado hasta
cerrarlo». Todo lo demás de R01–R12 se re-derivó en verde (§1–§5).

## 1. Composition Lab (TASK-245/R12) — re-ejecución propia

### 1.1 Construcción desde vacío vía SDK persistente

```
md5sum examples/composition-lab/scenes/composition-lab.scene.json (commiteado)
  ff59ca20630315d29213a568171cbbf3
python3 examples/composition-lab/build_lab.py \
  --project-dir /tmp/r13-lab-ZadgaD \
  --server $PWD/target/debug/editor-sdk-server      (directorio vacío)
→ COMPOSITION-LAB BUILD PASS: 17 steps, 1 scene   wall 0 s (resol. 1 s)
cmp escena commiteada vs reconstruida → IDENTICAL (md5 ff59ca20…)
Segunda corrida sobre el mismo dir (idempotencia) → md5 idéntico
```

**PASS.** Autoría desde vacío determinista byte-idéntica,
re-derivada por mí (no heredada del md5 de TASK-245, que coincide).

### 1.2 WIN / negativos / gate / restart (`play-scene` de producto)

```
python3 examples/composition-lab/verify.py --play-scene $PWD/target/debug/play-scene
→ 5/5 PASS:
  win.txt          outcome=win         score=2/2 ticks=19 exit 0
  lose-hazard.txt  outcome=lose_hazard score=0/2 ticks=6  exit 1
  lose-enemy.txt   outcome=lose_enemy  score=0/2 ticks=15 exit 1
  gate.txt         outcome=playing     score=1/2 ticks=14 exit 2
  restart-win.txt  outcome=win         score=2/2 ticks=19 exit 0
play-scene sobre la escena RECONSTRUIDA en /tmp:
  win → RESULT outcome=win score=2/2 ticks=19 exit 0
CARGO_TARGET_DIR=$PWD/target bld rust cargo test \
  -p editor-application --test composition_lab
→ 13 passed, 1 ignored (regenerador BSN), exec 47,42 s, wall 52 s:
  loader headless con ambas criaturas patrullando, gate sin-pickup,
  restart exacto, autoría SDK desde vacío + reapertura con rig
  (1 definición, 2 instancias, variante divergente), doctor sobre el
  documento, BSN compilada que reproduce el WIN y testigo
  blueprint/derivados en Bevy real (adaptador 4)
```

**PASS** en construcción, WIN, fallo deliberado ×2, gate y restart.

### 1.3 OpenSandbox (servidor propio, puerto 18189)

Servidor levantado **por esta sesión** según
`docs/code-mode-opensandbox.md` (binario `opensandbox-server`
1.3.1 de la caché `uv`, clave sintética local, rango propio
45600–45700; 18189 libre verificado con `ss` antes; 4 contenedores
ajenos parados intactos registrados antes):

```
curl /health → {"status":"healthy"}   curl /version → {"version":"1.3.1"}
TASK189_TEST_OPENSANDBOX_URL=http://127.0.0.1:18189 \
TASK189_TEST_OPENSANDBOX_API_KEY=… bld rust cargo test \
  -p editor-application --test generators -- --ignored
→ 5 passed / 0 failed, exec 19,61 s, wall 21 s
  (sandbox_deterministic_and_matches_native, _timeout_budget_interrupts,
   _large_artifact_over_old_cap_published_intact,
   _oversized_artifact_rejected_without_publishing,
   _noisy_stdout_does_not_contaminate_artifact)
editor-code-mode --project-dir <vacío> \
  --program examples/composition-lab/opensandbox_program.js …
→ outcome=completed, mcp_calls=4, OPENSANDBOX_SCENE_SAVED entities=4, exit 0
play-scene --scene …/scenes/sandbox-lab.scene.json --inputs "R,R,R,R,R"
→ RESULT outcome=win score=1/1 ticks=5 player=(100,0)  exit 0
GET /sandboxes tras cada corrida → items [] (autoborrado)
Servidor parado por su grupo (pid propio 525558): puerto 18189 libre,
docker ps -a idéntico a antes (4 ajenos parados, cero execd nuevos)
```

**PASS.** Es la primera ejecución sandbox del programa del Lab
(TASK-245 lo declaró NOT_RUN, CL8) y la re-derivación de R06 con
servidor propio: sin servidor levantado por mí sería NOT_RUN,
jamás PASS heredado. Acotación honesta: la batería
`code_mode -- --ignored` (11 tests de TASK-189) **no** se re-ejecutó
en esta sesión — el proveedor real queda probado vía
`generators` (5) + programa del Lab (1), no vía esa batería.

### 1.4 Exportación ejecutada (caveat L-06/CL9)

`bsn_export_matches_emitter_output` + `bsn_export_reproduces_the_win`
ok dentro del focal (§1.2). Sonda propia:
`grep -c "^pub fn spawn"` sobre `export/composition-lab.bsn` → 9
(player, ground, platform_a, creature_a/b, pickup_1/2, hazard,
goal); `grep "fn main|App::"` → vacío. La exportación se ejecuta
compuesta por el harness/adaptador, no como binario autónomo:
**PASS con caveat** (FAIL como artefacto standalone, heredado).

## 2. Criterios R01–R12 re-derivados (muestra focal ejecutada por mí)

| R | Criterio | Veredicto | Evidencia primaria (comando → resultado) |
|---|----------|-----------|------------------------------------------|
| R01 | Atomicidad de poses (TASK-234) | PASS | `cargo test -p editor-bevy --test rig_pose_atomicity` (con shim ALSA) → 6 passed, exec 0,03 s |
| R02 | Definición/instancia/selección (TASK-235) | PASS (muestra) | `--test rig_studio_roundtrip` (application) → 1 ok + `--test rig_studio_command` (bevy) → 2 ok; la divergencia de variante sin tocar la fuente la aserta `composition_lab` (§1.2). El «11» declarado no es un único binario de test: es el agregado de suites de rig de la tarea; yo re-ejecuté las suites citadas, no el agregado |
| R03 | Servicio semántico + WASM (TASK-236) | PASS | `--test rig_service` → 3 ok; `--test rig_service_path` (bevy, puente wasm `ac2_…`) → 1 ok |
| R04 | Rig a runtime Bevy (TASK-237) | PASS | `--test rig_runtime` → 4 ok; corroborado por `character_blueprint_bevy` 1 ok y `character_blueprint_composable` 2 ok |
| R05 | Paridad + Passport (TASK-238) | PASS acotado | `--test rig_parity` → 1 ok (12 ops servicio/`RigServicePort`/CLI/MCP stdio, revisiones y errores byte-iguales); `capability_inventory` 4 ok + `capability_passport` 6 ok. Recuento independiente del golden: **133 capacidades** (91 available, 24 not-implemented, 18 ui-only) = 120 + 13 `rig.*`. Superficies regeneradas: GUI 67/33/33, CLI 66, SDK 68, MCP 70, WebMCP 19, Code Mode 71. Huecos declarados en la matriz: WebMCP de rig NOT_RUN, métodos TS tipados NOT_RUN, ejecución Code Mode de rig NOT_RUN sin proveedor (allowlist sí PASS); GUI de navegador NOT_RUN. La paridad se afirma sobre lo ejecutado, nunca por inventario |
| R06 | Canal sandbox + recibo (TASK-239) | PASS | `--test generators` (siempre-activo) → 14 passed, 5 ignored; con servidor propio → los 5 ignored PASS (§1.3). El test siempre-activo `sandbox_fail_closed_when_provider_unreachable` está dentro de los 14 |
| R07 | Derivados incrementales (TASK-240) | PASS | `--test atlas_derivatives` (editor-model) → 8 passed |
| R08 | Blueprint componible (TASK-241) | PASS | `--test character_blueprint` → 4 ok (application); `character_blueprint_composable` → 2 ok y `character_blueprint_bevy` → 1 ok (bevy); testigo en `composition_lab` adaptador 4 |
| R09 | Doctors accionables (TASK-242) | PASS acotado | `--test doctor` → **30 passed** (TASK-230 eran 26; crece con los `task242_*`). GUI del Doctor: NOT_RUN declarado en la matriz (sin bridge handler), no PASS |
| R10 | Herramienta wasm-build (TASK-243) | PASS acotado | `node --test tools/wasm-build/wasm-build.test.mjs` → 10 pass / 0 fail. El quick gate caliente de esta sesión: 37 s ≤ 60 s (§4); el frío de TASK-243 (69,4 s) **no** se reproduce aquí — ver §5.2. Verificación viva contra árbol empaquetado: NOT_RUN (sin `frontend/src/wasm/`) |
| R11 | Pirámide sin huérfanos (TASK-244) | PASS | `node tools/pipeline-inventory/orphans.mjs` → PASS: 182 specs en disco, 181 ejecutadas, 1 exclusión conocida (TASK-126) — coherente con 181→182 desde TASK-233 |
| R12 | Composition Lab (TASK-245) | PASS con caveat | §1 completo (13 passed/1 ignored, `verify.py` 5/5, md5 idéntico). Caveat: GUI de navegador NOT_RUN (CL8) y fricciones CL1–CL10 (§6) |

## 3. Paridad aplicable, runtime, GUI y exportación (frentes del AC1)

| Frente | Veredicto | Evidencia |
|---|---|---|
| Paridad aplicable | PASS acotado | `rig_parity` 1 ok (servicio, puerto, CLI y MCP real con objetos de error byte-iguales) + passport/inventory 4+6 ok + recuento 133 (§2 R05). WebMCP, TS-SDK tipado y GUI-navegador de rig: NOT_RUN declarados en `docs/agentic-parity-matrix.md`, no ocultos |
| OpenSandbox | PASS (servidor propio) | §1.3: `generators --ignored` 5/5 + programa del Lab hasta WIN vía `play-scene`, `/sandboxes` vacío, limpieza verificada. Batería `code_mode` ignored (11): NOT_RUN en esta sesión |
| Runtime | PASS | `shared_runtime_equivalence -- --ignored` → 2 ok (incl. divergencia deliberada detectada); `differential_contract` → 2 ok, exec 49,26 s; `production_render -- --ignored` → 1 ok, exec 5,92 s (GPU real, test de animación/exportación de TASK-198); adaptadores del Lab (§1.2) |
| GUI | NOT_RUN (navegador) / PASS nativo sustituto | Evidencia de entorno: sin navegador en `PATH`; Chromium de Playwright presente (`chromium-1260`, Chrome for Testing 161) pero este worktree limpio no tiene `frontend/node_modules`, `frontend/dist` ni `frontend/src/wasm/` (gitignored): no hay sesión GUI ejecutable sin construir el frontend, que excede el alcance focal de esta auditoría — mismo NOT_RUN honesto que TASK-206 crit. 9. Sustituto nativo PASS (no paridad GUI): sesión persistente SDK del Lab (autora → WIN → reinicio → `open` con rig intacto) dentro de `composition_lab`, y puente wasm de rig a nivel nativo (`rig_service_path` 1 ok). Las specs GUI de TASK-233 §3 (rig/atlas/sprite PASS sobre el árbol principal con WASM reconstruido) **no** se heredan como PASS propio |
| Exportación | PASS con caveat | §1.4: BSN compilada y ejecutada en harness reproduce el WIN del Lab; standalone sin `main`/`App` (9 spawns) = FAIL como ejecutable autónomo, caveat L-06/CL9 vigente |

### Contraste con el gate R2 (12 criterios, TASK-202/206/233)

Re-derivación parcial y atribuida (no se re-ejecutó el gate entero):
crit. 1 PASS muestra (§2 R05, inventario ya en 133); crit. 2 PASS
acotado (`rig_parity` caminos CLI/SDK-transporte/MCP + passport;
WebMCP solo derivación, sesión de navegador NOT_RUN); crit. 3
PASS acotado vía proveedor propio (§1.3, batería 11 NOT_RUN);
crit. 4 PASS (`shared_runtime_equivalence` + `differential_contract`);
crit. 5 PASS acotado como partida de producto (Lab §1.2 y sandbox
§1.3 vía `play-scene`; nota: `forest_adventure` de TASK-201 no se
re-ejecutó en esta sesión — el sucesor técnico es el Lab);
crit. 6 PASS (WIN/LOSES/gate/restart del Lab); crit. 7 PASS
(`production_render`); crit. 8 PASS con caveat (§1.4); crit. 9
NOT_RUN navegador (§3 GUI), con la salvedad de que TASK-233 lo
cerró PASS en el checkout principal — aquí no es re-ejecutable sin
frontend construido y no lo heredo; crit. 10 PASS acotado al
mecanismo (`wasm-build` 10/10; verificación viva del stamp NOT_RUN
sin `frontend/src/wasm/`); crit. 11 PASS acotado al quick gate
caliente + orphans (§4; `contracts`/`full` NOT_RUN); crit. 12 PASS
(este informe). El antiguo FAIL de TASK-202 crit. 5 no se sostiene
como estado actual (misma conclusión que TASK-206, re-derivada
aquí sobre el Lab).

### Contraste TASK-200/205/206/207/208/210/215/218/219/230/233

| Tarea | Qué contrasté | Resultado |
|---|---|---|
| TASK-200 (testing SDK, contratos diferenciales) | `differential_contract` 2 ok + detección de divergencia dentro de `shared_runtime_equivalence` 2 ok + inventario sin huérfanos (R11) | PASS en lo re-ejecutado; el «inventario ⇒ paridad» sigue rechazado como criterio |
| TASK-205 (demostrador componible) | Sucesor directo: el Lab (§1) re-ejecuta el mismo patrón desde vacío (SDK, sandbox, WIN/fallo, exportación). La suite `composable_demo` de 205 no se re-ejecutó en esta sesión | PASS vía sucesor; afirmación original atribuida a TASK-205/206, no heredada |
| TASK-206 (aceptación de plataforma) | Patrón y gate R2 contrastados arriba; su NOT_RUN de navegador (crit. 9) se reproduce en este worktree por la misma causa exacta | Vigente como método; crit. 9 sigue NOT_RUN aquí pese al cierre de TASK-233 en otro árbol |
| TASK-207 (contrato de composición/coordenadas) | Suite `editor-model` completa dentro del quick gate: 585 passed en el binario principal + suites menores, 0 failed (§4) | PASS vía quick gate; superficies sin consumidor siguen declaradas (L-11) |
| TASK-208 (recetas/derivados) | `atlas_derivatives` 8 ok (evolución R07) + `recipe_candidate_publication` dentro del quick gate | PASS; cambio de versión de algoritmo = invalidación probada en `atlas_derivatives` (`rig_version_bump_…`) |
| TASK-210 (skeleton/rig producción) | `rig_studio_roundtrip` 1 ok + FK/deformación en Bevy real (`rig_runtime` 4 ok, testigo del Lab) | PASS (muestra) |
| TASK-215 (generadores/kits) | `generators` 14 ok + 5 sandbox reales (§1.3) con determinismo semilla y publicación intacta ante fallos | PASS; gemelos JS de blueprint siguen fuera del cap de transporte (L-10) |
| TASK-218 (Rigging Studio humano) | Nativo: roundtrip + comando + servicio PASS. Navegador: NOT_RUN aquí (sin frontend construido); graph editor sigue ausente (L-04) | PASS acotado nativo / NOT_RUN GUI |
| TASK-219 (Character Blueprint) | `character_blueprint` 4 ok + evolución R08 (2+1) + spawn en Bevy del Lab | PASS |
| TASK-230 (Asset/Motion Doctor) | `doctor` 30 ok (base 230 + `task242_*` de R09); scan del Lab con 0 bloqueantes y 17 advisories `naming_style` (CL7) dentro de `composition_lab` | PASS; GUI del Doctor NOT_RUN declarado |
| TASK-233 (fitness C27) | Recuento 120→133 coherente con los 13 `rig.*` de R05; su matriz (§1.1 de TASK-233) y su ledger L-01..L-17 se contrastan en §6: ningún hueco de §6 queda sin fila | Vigente; sus PASS con caveat se mantienen, no se amplían |

## 4. Benchmark real medido (método declarado)

Método: `date +%s` alrededor de cada comando (wall, resolución 1 s)
+ `finished in` del harness cuando existe. Todo `cargo` vía
`bld rust` con `CARGO_TARGET_DIR=$PWD/target` de este worktree
(target en frío al inicio de la sesión; las primeras filas dominan
por compilación). Reproducible con `bash tools/r13-benchmark.sh`
(legs del Lab) y los focales citados. Sin baseline «antes»
versionado, los objetivos porcentuales R2 (≥50 % tiempo, ≥70 %
tokens) siguen **no verificables** — no se inventan (L-17).

| Medición | Wall | Exec (harness) | Nota |
|---|---|---|---|
| `capability_inventory`+`passport` (primera de la sesión, fría) | 38 s | 0,01 s | 4+6 ok; wall ≈ compilación |
| `atlas_derivatives` | 1 s | 0,00 s | 8 ok |
| `generators` siempre-activo (fría en editor-application) | 228 s | 0,08 s | 14 ok, 5 ignored; wall ≈ compilación del crate |
| `rig_service` / `rig_parity` / `doctor` / `character_blueprint` / `rig_studio_roundtrip` / `code_mode` fail-closed | 3 / 5 / 2 / 1 / 1 / 2 s | 0,31 / 2,04 / 0,14 / 0,25 / 0,05 / 0,01 s | 3, 1, 30, 4, 1, 3+11 ign. ok |
| `rig_pose_atomicity` (fría en editor-bevy) | 127 s | 0,03 s | 6 ok; wall ≈ compilación bevy |
| `rig_runtime` / `rig_service_path` / `rig_studio_command` / `character_blueprint_composable` / `…_bevy` | 3–4 s c/u | 0,01–0,20 s | 4, 1, 2, 2, 1 ok |
| Build `play-scene` (fría en harness) | 112 s | — | Binario de producto para §1 |
| `build_lab.py` desde vacío (17 pasos) | 0 s (resol. 1 s) | — | md5 idéntico al commiteado |
| `verify.py` 5/5 vía `play-scene` | 0 s (resol. 1 s) | — | §1.2 |
| `composition_lab` | 52 s | 47,42 s | 13 ok, 1 ignored |
| `differential_contract` | 59 s | 49,26 s | 2 ok |
| `shared_runtime_equivalence --ignored` | 7 s | 0,13 s | 2 ok |
| `production_render --ignored` | 15 s | 5,92 s | 1 ok, GPU real |
| `generators --ignored` (sandbox propio) | 21 s | 19,61 s | 5 ok (§1.3) |
| Programa del Lab en sandbox propio | 4 s | 0,389 s (`duration_ms` del sobre) | `mcp_calls=4`, WIN posterior |
| Estudios (muestra): `atlas_cli_pack`, `audio_synth`, `localization_service`, `sprite_illuminator_cli`, `physics_studio_command`, `world_studio_command` | 9 / 2 / 1 / 1 / 6 / 3 s | ≤0,25 s c/u | 4, 6, 3, 3, 2, 2 ok — modelo/servicio/CLI nativo, no GUI (§6) |
| `wasm-build` (node, fixture sin cargo) | 1 s | 156 ms | 10 pass |
| `orphans.mjs` | <1 s | — | PASS 182/181/1 conocida |
| Quick gate PipelineK (caliente, tras los focales) | **37 s ≤ 60 s** | editor-model 585+… ok, 0 failed | `Pipeline finished with SUCCESS`; ver §5.2 |

## 5. Discrepancias respecto a los cierres R01–R12

1. **Matriz de paridad: apéndice manual no regenerable (documental,
   FAIL menor).** Al regenerar con
   `python3 scripts/generate-parity-matrix.py` los conteos salen
   idénticos a los commiteados (133; GUI 67/33/33, CLI 66, SDK 68,
   MCP 70, WebMCP 19, Code Mode 71), pero se pierden las 19 líneas
   del apéndice «TASK-242 Motion/Asset Doctor evidence» añadido a
   mano tras la última generación. El fichero commiteado mezcla
   salida del generador con texto manual sin marcar: la próxima
   regeneración borrará evidencia de TASK-242 en silencio. No
   afecta a ningún conteo ni PASS de §2; se registra y se restaura
   el fichero commiteado (ningún cambio de producto en esta
   auditoría). Follow-up sugerido: mover el apéndice al generador
   o a un documento aparte.
2. **Quick gate (R10): 37 s caliente aquí vs 69,4 s en TASK-243.**
   TASK-243 midió con su target sin templar para el perfil de test
   («warm ≈ cold» allí, 55,2 s de compilación `editor-model-tests`).
   En esta sesión el mismo gate corre en 37 s tras compilar los
   focales en el mismo `target/`. No hay contradicción: hay dos
   estados de caché distintos. El objetivo ≤60 s queda PASS solo
   en caliente; el frío **no** se midió aquí (NOT_RUN) y el 69,4 s
   histórico sigue siendo el único dato en frío — el gate sigue
   dominado por la compilación de `editor-model-tests`, como
   declaró TASK-243 honestamente.
3. **GUI (R12/TASK-218): el PASS de TASK-233 §3 no es portable a un
   worktree limpio.** TASK-233 cerró crit. 9 con specs reales tras
   reconstruir el WASM en el checkout principal. Desde un checkout
   limpio ese entorno no existe (§3 GUI): cualquier cierre R3 que
   afirme «GUI verificada» sin esa reconstrucción está
   sobre-declarado para este árbol. Mi veredicto es NOT_RUN con la
   causa exacta, no una refutación de la corrida de TASK-233.
4. **Conteo R02.** El «rig_studio 11» del resumen de cierre no
   corresponde a un único binario ejecutable por nombre; las
   suites de rig re-ejecutadas por mí suman roundtrip 1 + command 2
   + service 3 + service_path 1 + parity 1 + pose 6 + runtime 4.
   Registro el conteo observado por suite (§2) en vez de validar
   el agregado heredado.
5. **Sin sobre-declaración detectada en el resto.** Los md5, ticks,
   exits, conteos por suite (6, 3, 1, 4, 14+5, 8, 4+2, 30, 10) y el
   69,4 s declarado de TASK-243 coinciden con mis re-ejecuciones o
   quedan explicados por estado de caché (punto 2). Las fricciones
   CL1–CL10 del Lab se confirman por sonda donde aplique:
   CL1 (segunda criatura exige nombre `Enemy` exacto — ambas
   patrullan solo con ese workaround, asertado en
   `lab_both_creature_instances_patrol`), CL9 (§1.4), CL7 (17
   advisories vía el adaptador 2 del focal).

## 6. Huecos restantes (atlas, física, material, mundo, audio, localización y afines)

Todo hueco tiene fila aquí o en el ledger L-01..L-17 de TASK-233,
que esta auditoría mantiene vigente (ningún ítem se borra sin su
evidencia). «Nativo PASS» = modelo/servicio/CLI probado por mí;
nunca equivale a GUI.

| Área | Estado demostrado | Hueco restante (NOT_RUN / deferral) |
|---|---|---|
| Atlas | `atlas_derivatives` 8 ok + `atlas_cli_pack` 4 ok (nativo/CLI); GUI atlas-studio PASS atribuida a TASK-233 §3, no re-ejecutada aquí | Formatos GPU BC/DXT/KTX2/Basis: NOT_RUN (L-03). Además: cero entradas de inventario para Atlas Studio (sin passport ni tools MCP/CodeMode/WebMCP derivados) — GAP declarado en la matriz |
| Física | `physics_studio_command` 2 ok (autoría); sensores con testigo en suites del crate | Dinámica con backend (gravedad/descanso/penetración): NOT_RUN, decisión pendiente (L-08); sin gravedad en runtime (L-07/CL2, ALTA); behaviors Lab no alcanzables desde escena (CL4); panel GUI ausente (L-05); cero entradas de inventario — GAP en matriz |
| Material | `sprite_illuminator_cli` 3 ok (CLI); Sprite Studio GUI PASS atribuida a TASK-233 §3 | Panel GUI de illuminator ausente (L-05); sin entradas de inventario/passport — GAP en matriz; clipping/render por píxel NOT_RUN (L-01/L-02) |
| Mundo | `world_studio_command` 2 ok (nativo); portal/autorreglas a nivel documento (quick gate) | Panel GUI y adapters ausentes (L-05/L-11/L-12); `WorldApi.*` todo `not-implemented` en inventario — GAP desde TASK-187, declarado en matriz |
| Audio | `audio_synth` 6 ok (servicio) + `audio_synth_bevy` atribuido a TASK-233 (no re-ejecutado aquí) | Librería sin superficie: cero entradas de inventario, sin CLI/MCP — GAP en matriz; panel GUI ausente (L-05) |
| Localización | `localization_service` 3 ok (servicio) | Solo servicio: sin inventario ni CLI/MCP — GAP en matriz; panel GUI ausente (L-05) |
| Rig (superficies) | CLI/MCP/servicio/puerto PASS (`rig_parity`); puente wasm nativo PASS (`rig_service_path`) | WebMCP de rig: NOT_RUN (excepción declarada, sin passport surface); métodos TS tipados: NOT_RUN (no existen); GUI de navegador: NOT_RUN aquí (§3); ejecución Code Mode de `rig.*`: NOT_RUN sin proveedor (allowlist PASS; §1.3 prueba el canal vía generadores/Lab, no `rig.*` en sandbox); graph editor ausente (L-04); 1 `RigStudioState` por documento, sin op de fusión (CL6); blueprint vestido sin vía SDK/CLI a escena (CL5) |
| Runtime/export | Partida completa vía `play-scene` (Lab + sandbox); BSN en harness | `.bsn` sin `main`/`App` autónomo (L-06/CL9, MEDIA); plataformas sin colisión sólida y sin capa de tiles pública (CL3); pickup que se cobra un tick tras el solape (CL10, BAJA); identidad por nombre en patrulla (CL1, MEDIA-ALTA) |
| Gates/verificación | Quick caliente 37 s + orphans + focales §2/§4 | Frío del quick gate: NOT_RUN aquí (único dato: 69,4 s de TASK-243); `contracts`/`full` integrales: NOT_RUN; batería `code_mode` ignored (11): NOT_RUN en esta sesión; sello WASM vivo: NOT_RUN sin árbol empaquetado (L-15); tokens y % de mejora: NOT_RUN sin baseline (L-17) |
| Física de personaje | Lab jugable con primitivas compartidas; FK/deformación del rig en Bevy | «Salto» sin gravedad ni grounding (CL2/L-07); sin cámara ni HUD en preview (D5 heredado) |

**Huecos críticos para una aceptación global:** GUI de navegador
(§3), `.bsn` standalone (L-06) y — si el supervisor lo eleva —
gravedad/dinámica (L-07/L-08, CL2). Por ellos, y por la regla del
encargo («sin declarar aceptación global si quedan huecos
críticos»), el veredicto global es el condicionado del §0, no una
aceptación plena. Ningún hueco aplica en silencio: cada celda
no-PASS de §2/§3 tiene su fila aquí o en L-01..L-17.

## 7. Veredicto por criterio de aceptación (TASK-246)

- **AC1** «Revisión independiente ejecuta Composition Lab y
  comprueba paridad aplicable, OpenSandbox, runtime, GUI y
  exportación»: **PASS con caveat.** Lab ejecutado desde vacío
  hasta WIN/LOSES/gate/restart con md5 byte-idéntico (§1.1–1.2);
  paridad aplicable re-derivada (§2 R05, §3); OpenSandbox real con
  servidor propio (§1.3); runtime compartido y render (§3);
  exportación compilada y ejecutada en harness (§1.4). Caveat:
  GUI de navegador NOT_RUN con causa de entorno exacta y evidencia
  de ausencia (§3) — el frente se comprobó, su resultado no es PASS.
- **AC2** «PASS/FAIL/NOT_RUN por criterio, benchmark real y huecos
  de atlas, física, material, mundo, audio y localización; no
  declarar aceptación global con huecos críticos»: **PASS como
  registro.** Tablas §2/§3 con evidencia primaria por criterio
  (revisión `965188b`, comando, artefacto, resultado, límites),
  benchmark medido con método (§4), huecos §6 y veredicto global
  condicionado sin aceptación plena (§0).
- **AC3** «Supervisor verifica destino, evidencia y criterios; no
  cerrar con aceptación pendiente»: **NOT_RUN (fuera de mi
  alcance).** Corresponde al supervisor reverificar este informe,
  decidir si acepta la condición del §0 o eleva algún hueco de §6
  a bloqueante, y solo entonces cerrar TASK-246. Esta auditoría no
  se autoaprueba y no marca la tarea como Done.

### Veredicto global

**R3 aceptado condicionado.** R01–R12 se sostienen tras
re-ejecución independiente en un checkout limpio (con las
acotaciones de §2: GUI, WebMCP/TS-SDK de rig, BSN standalone,
frío del quick gate y huecos de §6). Aceptación global plena:
**no procede** mientras queden los huecos críticos declarados,
en especial GUI de navegador no re-ejecutable aquí y `.bsn`
sin ejecutable autónomo. Lista de cierre sugerida para el
supervisor: (1) corrida GUI con frontend construido o aceptación
explícita del NOT_RUN de worktree limpio; (2) decisión sobre
L-06 (BSN autónomo) y L-07/L-08 (gravedad/dinámica); (3) arreglo
documental del apéndice de la matriz (§5.1); (4) batería
`code_mode` ignored y frío del quick gate si se quieren cerrar
esas acotaciones.





