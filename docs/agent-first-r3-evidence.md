# Evidencia R3 y verificación de proveedor (TASK-261 / F04)

Re-derivación parcial y honesta de los 39 criterios de aceptación
originales de R3 (TASK-234..246, las 13 tareas Done con 0/39 AC
marcados). No se repite la aceptación entera de TASK-246
(`docs/agent-first-r3-acceptance.md`, HEAD `965188b`): se ejecutan
los huecos pertinentes que TASK-246 dejó NOT_RUN o débiles y se
re-corre la muestra focal sobre el HEAD vigente. Ningún PASS se
hereda sin re-ejecución propia en esta sesión salvo donde se marca
explícitamente «atribuido» con la causa.

- HEAD auditado: `cbfd034` (apertura de TASK-258/261/262 sobre
  `d206cee`). El diff `965188b..cbfd034` no toca `crates/` (solo
  backlog, docs y `tools/r13-benchmark.sh`), así que la evidencia
  de código de TASK-246 sigue siendo del mismo código; aun así,
  las suites focales abajo se re-corrieron aquí.
- Máquina y aislamiento: worktree limpio propio;
  `CARGO_TARGET_DIR=$PWD/target` en cada build vía
  `bld rust` (slice acotada). Suites `editor-bevy` /
  `examples-bevy-harness` con
  `PKG_CONFIG_PATH=/tmp/alsa-shim.TD0FKx` (+ `LIBRARY_PATH`/
  `LD_LIBRARY_PATH` del shim), como en TASK-246.
- Fecha: 2026-12-24.

## 0. Veredicto en una lectura

**Evidencia R3 PASS acotado; NO se declara aceptación global.**
El hueco principal de TASK-246 —la batería `code_mode -- --ignored`
NOT_RUN— quedó cerrado con servidor OpenSandbox propio (§1):
10/10 tests de proveedor PASS, límites de artefacto/presupuesto,
sin fallback al host y clave del proveedor ausente del sandbox.
Se corrigió además una fuga real de secreto: `SandboxConfig`
derivaba `Debug` e imprimía la clave del proveedor; ahora la
redacta, con test de regresión (§2). Siguen NOT_RUN sin poder
cerrarse en este worktree: GUI de navegador (sin frontend
construido) y el test de bundle TS (sin `node_modules`); y sigue
el FAIL heredado de `.bsn` como ejecutable autónomo (L-06/CL9).
Por los huecos críticos declarados no procede aceptación global,
igual que en TASK-246 §0.

## 1. Proveedor real OpenSandbox (servidor propio, puerto 18261)

Procedimiento de `docs/code-mode-opensandbox.md`: puerto libre
verificado con `ss` (18261), binario `opensandbox-server` 1.3.1 de
la caché `uv`, clave sintética local, rango propio 45800–45900,
`publish_host = 127.0.0.1`, egress `dns` deny-all. Snapshot docker
previo: 4 ajenos parados (`ikf308-agent-00da3a`,
`ikf308-agent-202486`, `ikf308-agent-844345`, `project-postgres-1`).

```
curl /health → {"status":"healthy"}   curl /version → {"version":"1.3.1"}
TASK189_TEST_OPENSANDBOX_URL=http://127.0.0.1:18261 \
TASK189_TEST_OPENSANDBOX_API_KEY=… (sintética local)
code_mode (siempre, gate fail-closed) → 3 passed, 11 ignored
code_mode -- --ignored --skip sdk_bundle_program_runs_inside_sandbox
  → 10 passed / 0 failed, exec 15,17 s:
  composed_program_creates_and_validates_scene,
  composed_vs_direct_mcp_measurement,
  allowlist_denial_blocks_tool_and_writes_nothing,
  path_escape_denied_at_bridge,
  host_secrets_and_provider_key_absent_in_sandbox,
  egress_denied_inside_sandbox, sandbox_resource_limits_enforced,
  timeout_kills_looping_program_in_sandbox,
  output_limit_cuts_abusive_program, call_limit_cuts_program
generators (siempre) → 14 passed, 5 ignored
generators -- --ignored → 5 passed / 0 failed, exec 20,67 s:
  sandbox_deterministic_and_matches_native,
  sandbox_timeout_budget_interrupts,
  sandbox_large_artifact_over_old_cap_published_intact,
  sandbox_oversized_artifact_rejected_without_publishing,
  sandbox_noisy_stdout_does_not_contaminate_artifact
GET /sandboxes tras las corridas → items [] (autoborrado)
Servidor parado por su grupo: puerto 18261 libre,
docker ps -a idéntico a antes (diff cero, cero contenedores nuevos)
```

**PASS** en lo ejecutado. Cobertura concreta de lo pedido:

- **Límites de artefacto/presupuesto:** artefacto grande sobre el
  cap antiguo publicado intacto por el canal de ficheros;
  artefacto sobre el presupuesto rechazado sin publicar; timeout
  de presupuesto interrumpe; límites de salida y de llamadas
  cortan el programa; límites cgroup CPU/memoria leídos dentro
  del sandbox; stdout ruidoso no contamina el artefacto (el
  candidato nunca viaja por stdout, `sandbox.rs` TASK-239:
  recibo tipado SHA-256/tamaño, cap 1 MiB, validación host-side).
- **Sin fallback al host:** sin proveedor configurado o
  inalcanzable la ejecución se rechaza antes de ejecutar nada
  (los 3 `fail_closed_*` siempre-activos de `code_mode` y
  `sandbox_fail_closed_when_provider_unreachable` dentro de los
  14 de `generators`, ambos verdes en esta sesión).
- **Redacción de secretos (en el sandbox):**
  `host_secrets_and_provider_key_absent_in_sandbox` PASS: centinela
  del host y clave del proveedor ausentes del entorno del
  programa y del sobre devuelto.

NOT_RUN declarado, no oculto: `sdk_bundle_program_runs_inside_sandbox`
(el 12.º ignored de `code_mode`) exige `TASK195_SDK_BUNDLE_DIR`
con el SDK TS compilado; este worktree limpio no tiene
`frontend/node_modules` (ni `frontend/dist` ni
`frontend/src/wasm/`), y compilarlo exigiría descargas fuera del
runbook sin red. Se ejecutó la batería con `--skip` únicamente
para ese test, citado aquí con su causa exacta.

## 2. Fuga de secreto en `SandboxConfig` — reproducida y corregida

`crates/editor-application/src/extension/generator/sandbox.rs`
declaraba `#[derive(Debug)]` sobre `SandboxConfig`, que contiene
`provider_key: Option<String>` (pública, devuelta por
`GeneratorRegistry::sandbox_config()`). Reproducido antes de
corregir, con el test de regresión nuevo en rojo:

```
SandboxConfig { …, provider_key: Some("task261-secret-probe-key-do-not-print") }
```

es decir, cualquier diagnóstico que formatee la config con
`{:?}` imprime la credencial del host literal. Corrección mínima
autorizada: `Debug` manual que redacta la clave
(`Some("<redacted>")`; sin clave, `None`) y test
`sandbox_config_debug_redacts_provider_key`. Tras la corrección:

```
cargo test -p editor-application --lib sandbox → 10 passed
(9 de validación/recibo preexistentes + 1 nuevo de redacción)
```

Las demás superficies revisadas no derivan `Debug` con la clave:
`ProviderConfig` y `ControlClient` en `editor-code-mode.rs` no
derivan `Debug` y el sobre nunca incluye la clave (hay test que
lo aserta, PASS en §1). Residual declarado, sin cambio por
alcance mínimo: el `Cli` privado de `editor-code-mode` sí deriva
`Debug` (exigencia de la deriva de clap) pero ningún camino del
árbol lo formatea (0 usos de `{:?}` sobre él), y `sandbox.rs`
pasa la clave al harness como argumento `--opensandbox-api-key=`
(visible en `ps` para el mismo uid local; despliegue loopback
documentado). Ambos quedan registrados como límites, no PASS.

## 3. Veredicto por los 39 AC originales de R3

Revisión `cbfd034` (+ corrección §2). Comandos focales con
`CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p <crate>
--test <suite>`; conteos observados en esta sesión. «Atribuido»
= resultado de TASK-246 sobre el mismo código (diff sin
`crates/`), no re-ejecutado aquí. Los AC #3 de cada tarea son la
verificación del supervisor: desde el asiento de evidencias son
**NOT_RUN** (fuera de alcance; corresponden a TASK-261 AC2), igual
que el AC3 de TASK-246 en su propia auditoría. Nadie se
autoaprueba.

| Tarea | AC | Veredicto | Evidencia vigente (comando → resultado) |
|---|---|---|---|
| TASK-234 | #1 Pose rechazada conserva Transforms, sin éxito | PASS | `-p editor-bevy --test rig_pose_atomicity` → 6 passed (shim ALSA) |
| TASK-234 | #2 Prueba focal Bevy pose válida/fallo sin mutación + Rustdoc | PASS | Idem anterior; atomicidad documentada en `crates/editor-bevy/src/rig.rs` (`apply_rig_pose`/`spawn_rig`, fases validate-all→write-all) |
| TASK-234 | #3 Supervisor | NOT_RUN | Fuera de alcance (§3 cabecera) |
| TASK-235 | #1 Dos instancias comparten definición, poses independientes | PASS | `--test rig_studio_roundtrip` → 1 ok; `--test rig_studio_command` (bevy) → 2 ok; divergencia de variante asertada en `composition_lab` → 13 ok |
| TASK-235 | #2 Roundtrip legado, undo, refs estables | PASS (muestra) | Roundtrip + command arriba + reapertura con rig en `composition_lab` |
| TASK-235 | #3 Supervisor | NOT_RUN | — |
| TASK-236 | #1 Servicio nativo completo; conflicto no muta | PASS | `--test rig_service` → 3 ok |
| TASK-236 | #2 WASM mismo servicio, undo/errores | PASS acotado | `--test rig_service_path` (bevy, puente wasm) → 1 ok en nativo; verificación WASM viva NOT_RUN sin `frontend/src/wasm/` |
| TASK-236 | #3 Supervisor | NOT_RUN | — |
| TASK-237 | #1 Personaje animado preview/offscreen, 2 instancias | PASS | `--test rig_runtime` → 4 ok; testigo en `composition_lab` |
| TASK-237 | #2 Headless == preview; guardar/reabrir; despawn limpio | PASS | `--test rig_fk` → 5 ok (FK puro == propagación Bevy); `composition_lab` (reapertura + restart) |
| TASK-237 | #3 Supervisor | NOT_RUN | — |
| TASK-238 | #1 Mismo escenario por adaptadores, estado/errores equivalentes | PASS acotado | `--test rig_parity` → 1 ok (servicio/puerto/CLI/MCP reales). WebMCP de rig, métodos TS tipados, ejecución Code Mode de `rig.*` y GUI navegador: NOT_RUN declarados en la matriz |
| TASK-238 | #2 Matriz generada con evidencia; huecos reconciliados | PASS acotado | `capability_inventory` → 4 ok + `capability_passport` → 6 ok (editor-protocol). Recuento 133 (91/24/18) atribuido a TASK-246 §2; los tests de passport verdes aquí fijan el inventario |
| TASK-238 | #3 Supervisor | NOT_RUN | — |
| TASK-239 | #1 Generador real entrega artefacto validado sin stdout; rechazo/cancelación no publican | PASS | §1: `generators --ignored` 5/5 con servidor propio + validación de recibo en `--lib sandbox` 10/10 |
| TASK-239 | #2 Aislamiento y presupuestos; sin fallback; recibo | PASS | §1: límites, `host_secrets…`, egress deny-all, fail-closed siempre-activo (3 + 1) |
| TASK-239 | #3 Supervisor | NOT_RUN | — |
| TASK-240 | #1 Cambio de apariencia no regenera; geometría invalida | PASS | `-p editor-model --test atlas_derivatives` → 8 ok |
| TASK-240 | #2 Fallo conserva revisión; override reproducible | PASS | Misma suite (bump de versión de algoritmo invalida; reconstrucción) |
| TASK-240 | #3 Supervisor | NOT_RUN | — |
| TASK-241 | #1 Bípedo/criatura por SDK con semillas, editables en GUI | PASS acotado | `--test character_blueprint` → 4 ok. «Editables en GUI»: NOT_RUN navegador (ver §4) |
| TASK-241 | #2 Rig compartido entre variantes; Bevy real | PASS | `character_blueprint_composable` → 2 ok + `character_blueprint_bevy` → 1 ok (bevy) + testigo Lab |
| TASK-241 | #3 Supervisor | NOT_RUN | — |
| TASK-242 | #1 Detecta defectos controlados; no confunde arte con garantía | PASS | `--test doctor` → 30 ok |
| TASK-242 | #2 Accesible desde SDK y GUI; corrección autorizada | PASS acotado | SDK/CLI por la suite; GUI del Doctor NOT_RUN declarado en la matriz (sin bridge handler) |
| TASK-242 | #3 Supervisor | NOT_RUN | — |
| TASK-243 | #1 Invalidación y empaquetado detectan cambio/obsoleto | PASS | `node --test tools/wasm-build/wasm-build.test.mjs` → 10 pass / 0 fail |
| TASK-243 | #2 Medir frío/caliente con método y baseline | PASS acotado | Método y frío histórico (69,4 s) de TASK-243; gate caliente 37 s atribuido a TASK-246 §4. Frío **no** medido en esta sesión: NOT_RUN |
| TASK-243 | #3 Supervisor | NOT_RUN | — |
| TASK-244 | #1 Detecta fallos deliberados; preserva cobertura | PASS | `differential_contract` → 2 ok, exec 47,09 s; `shared_runtime_equivalence -- --ignored` → 2 ok (divergencia deliberada detectada); `orphans.mjs` PASS (182 en disco, 181 ejecutadas, 1 exclusión conocida TASK-126) |
| TASK-244 | #2 Medir antes/después; selección por impacto | PASS acotado | Duraciones medidas aquí: composition_lab 48,01 s, differential 47,09 s, production_render 5,88 s, generators ignorados 20,67 s, code_mode ignorados 15,17 s. Baseline «antes» versionado: NOT_RUN (L-17 heredado) |
| TASK-244 | #3 Supervisor | NOT_RUN | — |
| TASK-245 | #1 Escenario jugable con entradas reales; GUI | PASS acotado | `composition_lab` → 13 passed / 1 ignored, exec 48,01 s (WIN/fallos/gate/restart, re-corrido aquí porque la corrección §2 toca el crate). GUI navegador: NOT_RUN (§4) |
| TASK-245 | #2 Exportar y ejecutar fuera del editor; fricciones | PASS con caveat | BSN compilada reproduce el WIN dentro del focal; `verify.py` 5/5 atribuido a TASK-246 §1.2 (mismo código). Caveat L-06/CL9: la `.bsn` no es ejecutable autónomo (sin `main`/`App`) |
| TASK-245 | #3 Supervisor | NOT_RUN | — |
| TASK-246 | #1 Revisión independiente: Lab, paridad, OpenSandbox, runtime, GUI, exportación | PASS con caveat | Lab §3 (TASK-245), paridad §3 (TASK-238), OpenSandbox §1 (ahora con batería completa de proveedor), runtime: `production_render -- --ignored` → 1 ok GPU real + equivalencias arriba; exportación con caveat L-06. GUI navegador NOT_RUN (§4) |
| TASK-246 | #2 PASS/FAIL/NOT_RUN por criterio, benchmark, huecos | PASS como registro | TASK-246 §2/§3/§4/§6 + esta tabla; sin aceptación global (§0) |
| TASK-246 | #3 Supervisor | NOT_RUN | Corresponde al supervisor (TASK-261 AC2) |

Resumen: 26 AC sustantivos — PASS/PASS-acotado/PASS-con-caveat
salvo los NOT_RUN acotados citados por superficie (GUI, WASM
vivo, frío del quick gate, baseline) — y 13 AC #3 NOT_RUN por
alcance. Ningún AC resultó FAIL nuevo en esta sesión.

## 4. Límites declarados (lo que este informe NO afirma)

- **GUI de navegador: NOT_RUN.** Este worktree limpio no tiene
  `frontend/node_modules`, `frontend/dist` ni
  `frontend/src/wasm/` (gitignored): no hay sesión GUI ejecutable
  sin construir el frontend, fuera del alcance focal. La edición
  nativa por sesión SDK sí está probada (Lab) y no la sustituye
  como paridad GUI. Mismo NOT_RUN honesto que TASK-246 §3.
- **Bundle TS en sandbox: NOT_RUN** (§1): sin `node_modules` no
  hay SDK compilado; el canal `--bundle-dir` queda probado por
  los tests de `generators` (bundle propio del generador), no por
  el roundtrip TS de TASK-195.
- **`.bsn` standalone: FAIL heredado (L-06/CL9)** — se ejecuta
  compuesta por harness/adaptador, sin `main`/`App`.
- **Frío del quick gate y baseline porcentual: NOT_RUN** aquí
  (datos de TASK-243/246 atribuidos, §3 TASK-243 #2/#244 #2).
- **Huecos §6 de TASK-246 vigentes sin cambio:** WebMCP y métodos
  TS tipados de rig, Code Mode de `rig.*` en sandbox, paneles GUI
  de física/mundo/audio/localización/material, formatos GPU de
  atlas, dinámica con backend y gravedad (L-03/L-05/L-07/L-08).
  Ninguno se cierra con esta evidencia.
- **Residuales de secreto (§2):** `Debug` derivado del `Cli`
  privado sin ningún uso en el árbol; clave como argumento argv
  al harness local (mismo uid, loopback). Registrados, no PASS.

## 5. Veredicto global

**R3: evidencia PASS acotada, aceptación global NO declarada.**
El hueco de proveedor de TASK-246 está cerrado con evidencia
primaria propia (§1) y la fuga de `Debug` corregida y testada
(§2); todo lo demás re-derivado en verde donde era ejecutable
(§3). Persisten huecos críticos para una aceptación plena del
evolutivo —GUI de navegador no ejecutable en worktree limpio,
`.bsn` sin ejecutable autónomo (L-06) y, si el supervisor lo
eleva, gravedad/dinámica (L-07/L-08)—, así que, por la regla del
encargo, no se declara aceptación global mientras queden
criterios críticos sin PASS. **TASK-261 AC2 queda para el
supervisor**: reverificar commit/comandos/artefactos de §1–§3 y
decidir si acepta la condición o eleva algún hueco a bloqueante
antes de cerrar.
