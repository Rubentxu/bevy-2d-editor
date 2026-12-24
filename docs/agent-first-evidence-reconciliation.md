# Reconciliación de evidencias R3 + Creative Composition (TASK-273)

Tabla por criterio de los 73 criterios de aceptación sin marcar de
las 13 tareas R3 (TASK-234..246, 39 AC) y del evolutivo F+PG
(TASK-247..262, 34 AC), todos Done con 0 AC marcados. Cada fila
enlaza la evidencia primaria ya existente (documento, comando
focal, conteo observado, revisión) o declara NOT_RUN con su
causa. Ningún AC se marca sin respaldo: las casillas las marca el
supervisor al integrar, solo donde esta tabla acredita evidencia
procedimiento §2, al final).

Fuentes primarias (ninguna se reabre ni se repite aquí):

- A246: `docs/agent-first-r3-acceptance.md` — aceptación
  independiente R3 @`965188b` (§2 criterios R01–R12, §3 frentes,
  §4 benchmark, §6 huecos, §7 veredicto por AC de TASK-246).
- E261: `docs/agent-first-r3-evidence.md` — evidencia R3 y
  proveedor real @`cbfd034` (§1 OpenSandbox propio 10/10, §3
  tabla por los 39 AC).
- A257: `docs/agent-first-pg11-acceptance.md` — aceptación
  independiente PG11 @`3679458` (§1 composiciones/exportación,
  §2 OpenSandbox 11/11 con bundle TS, §3 muestra focal PG01–PG10
  + F01–F05 + muestra R3, §4 matriz por interfaz, §5 benchmark,
  §6 huecos, §7 veredicto por AC de TASK-257).

Vigencia sobre el HEAD actual (`a252190`): el diff
`3679458..HEAD` en `crates/`, `tools/`, `examples/` y
`frontend/src` es vacío (solo backlog/docs desde la auditoría
PG11), así que la evidencia de A257 es del código vigente. Los
diffs entre revisiones fuente ya están declarados en cada
documento (p. ej. E261: `965188b..cbfd034` sin `crates/`; A257
re-ejecuta la muestra R3 sobre `3679458`).

Única re-ejecución de esta reconciliación (hueco puntual,
declarada): las suites `rig_studio_command`,
`character_blueprint_composable` y `character_blueprint_bevy`
de `editor-bevy` cambiaron entre `cbfd034` y `3679458` y no
estaban en la muestra de A257; se re-corrieron focales @`a252190`
con `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p
editor-bevy --test <suite>` (shim ALSA) → 2 + 2 + 1 ok. Ninguna
otra suite se ha repetido: constan verdes en la misma revisión
de código.

Leyenda: **PASS** = comando ejecutado en la sesión fuente con
resultado observado; **PASS-acotado** = PASS sobre lo ejecutado
con sub-superficies NOT_RUN declaradas en la última columna
(no se convierten en PASS); **PASS-con-caveat** = PASS con un
FAIL heredado declarado que no se oculta (`.bsn` standalone);
**NOT_RUN (supervisor)** = AC meta de verificación del
supervisor: la evidencia atribuida existe y se cita, pero solo
el supervisor puede marcarlo, tras su propia reverificación
(convención de A246 §7, E261 §3 y A257 §7: nadie se
autoaprueba).

| Tarea | AC | Veredicto | Evidencia primaria | Límites / NOT_RUN de superficie |
|---|---|---|---|---|
| TASK-234 | #1 Una pose rechazada conserva todos los Transform y no emite éxito. | **PASS** | E261 §3: `-p editor-bevy --test rig_pose_atomicity` 6 passed (@cbfd034, shim ALSA); A246 §2 R01 6 ok @965188b; A257 §3 muestra 6 ok @3679458 | — |
| TASK-234 | #2 Prueba focal Bevy verifica pose válida y fallo sin mutación; corregir Rustdoc. | **PASS** | Idem anterior; atomicidad validate-all→write-all en `crates/editor-bevy/src/rig.rs` (`apply_rig_pose`/`spawn_rig`), E261 §3 | — |
| TASK-234 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-235 | #1 Dos instancias comparten definición y tienen poses independientes. | **PASS** | E261 §3: `rig_studio_roundtrip` 1 ok + `rig_studio_command` 2 ok + divergencia de variante en `composition_lab` 13 ok; `rig_studio_command` re-ejecutado TASK-273 @a252190 → 2 ok | — |
| TASK-235 | #2 Roundtrip de documento legado, undo y referencias estables sin pérdida. | **PASS-acotado** | Roundtrip + command (re-ejecutado TASK-273 → 2 ok) + reapertura con rig en `composition_lab` (E261 §3) | Muestra focal por suites; el «11» del cierre no es un único binario (A246 §5.4) |
| TASK-235 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-236 | #1 Crear rig, editar hueso, IK, pesos, skin y clip mediante servicio nativo; conflicto no muta. | **PASS** | E261 §3 / A257 §3: `--test rig_service` 3 ok | — |
| TASK-236 | #2 WASM usa mismo servicio; undo/redo y errores estructurados comprobados. | **PASS-acotado** | `--test rig_service_path` (bevy, puente wasm) 1 ok en E261 §3; 2 ok en muestra A257 §3 @3679458 | WASM vivo en navegador: NOT_RUN (sin `frontend/src/wasm/` en worktrees A246/E261; A257 §4) |
| TASK-236 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-237 | #1 Personaje visible animado en preview y offscreen; dos instancias independientes. | **PASS** | `--test rig_runtime` 4 ok (E261 §3; A257 §3 F01) + testigo en `composition_lab` | — |
| TASK-237 | #2 Headless y preview coinciden en poses y eventos dentro de tolerancia declarada; guardar/reabrir y despawn sin residuos. | **PASS** | `--test rig_fk` 5 ok (FK puro == propagación Bevy) + `composition_lab` reapertura/restart (E261 §3) | `rig_fk` sin diff cbfd034..3679458 (comprobado en TASK-273); no re-ejecutado en A257 |
| TASK-237 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-238 | #1 Mismo escenario de rigging por adaptadores aplicables produce estado equivalente y errores equivalentes. | **PASS-acotado** | `--test rig_parity` 1 ok: servicio/puerto/CLI/MCP reales, errores byte-iguales (E261 §3; A257 §3) | WebMCP de rig, métodos TS tipados, Code Mode de `rig.*`, GUI navegador: NOT_RUN declarados (A246 §2/§6; A257 §6) |
| TASK-238 | #2 Matriz generada con evidencia por capacidad, perfil e interfaz; huecos aplicables se reconcilian antes de aceptación. | **PASS-acotado** | `capability_inventory` 4 ok + `capability_passport` 6 ok (E261 §3; A257 §4); recuento 133 @965188b (A246 §2) → 150 @3679458 (A257 §4) | Matriz `.md`: FAIL documental en A257 §4; resuelto tras PG11 por `6f3bf5f` (atribuido por commit, no re-ejecutado aquí) |
| TASK-238 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-239 | #1 Generador real en OpenSandbox entrega artefacto validado sin depender de stdout_tail; rechazo y cancelación no publican. | **PASS** | E261 §1: `generators -- --ignored` 5/5 con servidor OpenSandbox propio + `--lib sandbox` 10/10; re-ejecutado A257 §2 5/5 @3679458 | — |
| TASK-239 | #2 Verificar aislamiento y presupuestos con pruebas defensivas autorizadas; sin fallback host; recibo atribuible. | **PASS** | E261 §1 / A257 §2: límites de artefacto/salida/llamadas/timeout/cgroup, egress deny-all, fail-closed 3+1, secreto del proveedor ausente del sandbox | — |
| TASK-239 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-240 | #1 Cambiar apariencia compatible no regenera rig ni clip; cambios geométricos invalidan dependientes correctos. | **PASS** | `-p editor-model --test atlas_derivatives` 8 ok (E261 §3; A257 §3) | Formatos GPU BC/DXT/KTX2/Basis: NOT_RUN (A246 §6, L-03) |
| TASK-240 | #2 Fallo conserva revisión publicada; prueba de override y reconstrucción reproducible. | **PASS** | Misma suite: bump de versión de algoritmo invalida + reconstrucción reproducible (E261 §3) | — |
| TASK-240 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-241 | #1 Bípedo y criatura generados mediante SDK con semillas y editables en GUI. | **PASS-acotado** | `--test character_blueprint` 4 ok (E261 §3; A257 §3 F01) | Edición del blueprint en GUI: NOT_RUN específico; el panel de rig en GUI sí se ejecutó en A257 §4 (1 passed, con caveat de artefactos preexistentes) |
| TASK-241 | #2 Compartir rig entre variantes; reproducir animación y comportamiento en Bevy real. | **PASS** | `character_blueprint_composable` 2 ok + `character_blueprint_bevy` 1 ok (E261 §3); re-ejecutado TASK-273 @a252190 → 2+1 ok | — |
| TASK-241 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-242 | #1 Detectar defectos controlados de rig, pesos, contacto y referencias; no confundir evaluación artística con garantía. | **PASS** | `--test doctor` 30 ok (E261 §3; A257 §3) | — |
| TASK-242 | #2 Diagnóstico accesible desde SDK y GUI; corrección autorizada y verificación focal. | **PASS-acotado** | Suite `doctor` por SDK/CLI (E261 §3) | GUI del Doctor: NOT_RUN (sin bridge handler; matriz, A246 §6) |
| TASK-242 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-243 | #1 Pruebas de invalidación y empaquetado detectan cambio relevante y artefacto obsoleto. | **PASS** | `node --test tools/wasm-build/wasm-build.test.mjs` 10 pass/0 fail (E261 §3; A257 §3 vía r13-benchmark) | Verificación viva contra árbol empaquetado: NOT_RUN (A257 §6) |
| TASK-243 | #2 Medir frío/caliente con método y baseline; pipeline legible sin comentarios multilínea. | **PASS** | Método y baseline: frío 54 s y caliente 19 s ≤60 s medidos en A257 §5 contra baseline TASK-262; único frío previo 69,4 s (A246 §5.2) | — |
| TASK-243 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-244 | #1 Pruebas detectan fallos deliberados y preservan cobertura previa; comparar resultados entre perfiles. | **PASS** | `differential_contract` 2 ok + `shared_runtime_equivalence -- --ignored` 2 ok (divergencia deliberada detectada) + `orphans.mjs` PASS 182/181/1 (E261 §3; A257 §3) | — |
| TASK-244 | #2 Medir duración y coste de suites antes/después; selección por impacto con fallback completo si incertidumbre. | **PASS-acotado** | Duraciones medidas: E261 §3 (Lab 48,01 s, differential 47,09 s…) y A257 §5 (Lab 49,20 s, differential 49,05 s) | Baseline «antes» y objetivos % R2 (tiempo/tokens): NOT_RUN, L-17 (A246 §4; A257 §5) |
| TASK-244 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-245 | #1 Escenario técnico jugable con entradas reales, objetivo y fallo; personajes visibles y editables en GUI. | **PASS-acotado** | `composition_lab` 13 passed/1 ignored re-corrido (E261 §3; A257 §1/§3): WIN/fallos/gate/restart/reapertura con rig | GUI de navegador del Lab: NOT_RUN (A246 §3; paneles PG sin código frontend, A257 §4) |
| TASK-245 | #2 Exportar y ejecutar fuera del editor; demostrar composición y registrar fricciones y límites. | **PASS-con-caveat** | `verify.py --play-scene` 5/5 (A246 §1.2; re-ejecutado A257 §1.1, md5 idéntico `ff59ca20…`) + BSN compilada reproduce el WIN en harness | `.bsn` como ejecutable autónomo (sin `main`/`App`): FAIL heredado L-06/CL9 (A246 §1.4; A257 §1.3) |
| TASK-245 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-246 | #1 Revisión independiente ejecuta Composition Lab y comprueba paridad aplicable, OpenSandbox, runtime, GUI y exportación. | **PASS-con-caveat** | Lab/paridad/runtime/exportación: A246 §1–§3 + E261 §3; OpenSandbox completo tras E261 §1 y A257 §2 (11/11 con bundle TS) | GUI navegador: NOT_RUN en A246/E261; solo parcial (panel de rig) en A257 §4 |
| TASK-246 | #2 Registrar PASS/FAIL/NOT_RUN por criterio, benchmark real y huecos restantes de atlas, física, material, mundo, audio y localización; no declarar aceptación global con huecos críticos. | **PASS** | Registro PASS/FAIL/NOT_RUN por criterio + benchmark con método + huecos: A246 §2/§3/§4/§6 y tabla E261 §3; sin aceptación global (A246 §0; E261 §5) | — |
| TASK-246 | #3 Supervisor verifica destino, evidencia y criterios; no cerrar con aceptación pendiente. | **NOT_RUN (supervisor)** | E261 §3 (fila propia NOT_RUN por alcance) + A246 §7; paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-247 | #1 Selección GUI y SDK resuelve el mismo objeto; referencia obsoleta devuelve conflicto; anotación no modifica el proyecto. | **PASS-acotado** | A257 §3 @3679458: `-p editor-application --test selection_service` 4 passed | Superficie GUI de selección semántica: NOT_RUN (sin paneles PG en frontend, A257 §4/§6) |
| TASK-247 | #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-248 | #1 Proponer, inspeccionar, rechazar y aplicar desde SDK y GUI; conflicto o fallo conserva estado; undo/redo y permisos comprobados. | **PASS** | A257 §3: `--test changeset_service` 6 passed (proponer/inspeccionar/rechazar/aplicar, undo/redo, permisos) | — |
| TASK-248 | #2 ChangeSet usa revisión base observada, actor autorizado y operaciones tipadas; rechazo no publica candidatos ni altera el original. | **PASS** | `changeset_service` 6: revisión base observada, actor autorizado, ops tipadas; rechazo no publica ni altera el original (A257 §3) | — |
| TASK-248 | #3 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-249 | #1 Consulta paginada devuelve referencias resolubles y capacidades disponibles; plan con capacidad ausente informa bloqueo sin inventar operaciones; SDK/MCP equivalentes. | **PASS-acotado** | A257 §3: `--test discovery` 4 passed (consulta paginada, capacidad ausente = bloqueo declarado) | WebMCP: NOT_RUN ejecutado (A257 §4/§6) |
| TASK-249 | #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-250 | #1 Tres variantes reproducibles cuando deterministas, sin modificar base; cancelar limpia recursos; ejecución no confiable solo OpenSandbox; publicar variante seleccionada por ChangeSet. | **PASS-acotado** | A257 §3: `--test experiments` 8 passed (variantes reproducibles, cancelar limpia, publicar variante) | Ejecución de experimentos dentro del sandbox: NOT_RUN específico; el canal sandbox está probado en A257 §2 vía generators/bundle/Lab |
| TASK-250 | #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-251 | #1 Remix de personaje y escena conserva referencias y licencia; cambio de apariencia compatible no reconstruye rig; conflicto de override explícito; export/import roundtrip. | **PASS** | A257 §3: `-p editor-model --test remix` 11 passed (remix personaje/escena, licencia, override, export/import) | — |
| TASK-251 | #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-252 | #1 Humano señala plataforma y propone trayectoria, agente recibe referencia y revisión; cambio visible en Bevy tras aprobación; misma operación headless; smoke GUI real. | **PASS-acotado** | A257 §3: `--test semantic_canvas` 2 passed (anotación referencia+revisión, misma operación headless) | GUI Semantic Canvas: NOT_RUN, sin código frontend (A257 §4) |
| TASK-252 | #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-253 | #1 Boceto de plataformas y pose genera candidato editable; ambigüedad requiere revisión; IK y geometría validados; sin proveedor IA funciona entrada vectorial. | **PASS-acotado** | A257 §3: `-p editor-model --lib sketch` 18 passed; sin proveedor IA funciona la entrada vectorial | GUI de sketch: NOT_RUN (A257 §6) |
| TASK-253 | #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-254 | #1 Entradas reales reproducen escenario sobre Bevy; fallo deliberado detectado y localizado; corrección propuesta no aplicada sin permiso; replay GUI y headless contrastados. | **PASS** | A257 §1.3/§3: `--test playtest` 8 passed + `-p gameplay-runtime --test replay` 19 passed; corrección propuesta, nunca aplicada sin permiso | — |
| TASK-254 | #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-255 | #1 Descubrir, previsualizar, instanciar y remixar dos composiciones distintas desde GUI y SDK; conflicto de dependencias no altera proyecto. | **PASS-acotado** | A257 §1.2/§3: `--test gallery` 5 passed (descubrir/previsualizar/instanciar/remixar 2 composiciones; conflicto no altera proyecto) | GUI de galería: NOT_RUN declarado por pasaporte y asertado en la propia suite (A257 §4) |
| TASK-255 | #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-256 | #1 Desde proyecto vacío componer escena técnica, comparar variantes, anotar, aprobar y probar; repetir flujo por SDK/Code Mode sin navegador; abrir y editar mismo proyecto. | **PASS-acotado** | A257 §1.2/§3: `--test playground` 4 passed; flujo SDK ≡ CLI byte-idéntico, snapshot MCP coincidente | Panel GUI del playground: NOT_RUN declarado en el snapshot y asertado en suite (A257 §4) |
| TASK-256 | #2 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-257 | #1 Ejecutar dos composiciones reutilizando piezas, fallo deliberado, exportación ejecutable, OpenSandbox real y GUI; matriz PASS/FAIL/NOT_RUN por interfaz; benchmark frío/caliente con baseline y límites; no cerrar con huecos críticos. | **PASS-con-caveat** | Documento propio A257 §1–§6 @3679458: 2 composiciones reutilizando piezas, fallo deliberado localizado, exportación en harness, OpenSandbox real 11/11, GUI de rig real, matriz por interfaz, benchmark frío/caliente | Caveats A257 §0/§6: GUI PG NOT_RUN, `.bsn` standalone FAIL, tokens NOT_RUN, `rig.*` en sandbox sin test específico |
| TASK-257 | #2 Reejecutar Composition Lab con SDK/OpenSandbox, GUI y exportación real; contrastar huecos R3 y regresiones, medir llamadas, bytes y tiempos; tokens solo si disponibles. | **PASS-con-caveat** | A257 §2/§3/§5: Lab por SDK/OpenSandbox/exportación real, huecos R3 fila a fila (§6), regresiones focales en verde, llamadas/bytes/tiempos medidos | Tokens: NOT_RUN (sin bucle LLM; `payload_bytes` como proxy declarado, A257 §5) |
| TASK-257 | #3 Evidencia primaria atribuida a revisión, comando, artefacto, resultado PASS/FAIL/NOT_RUN y límites; supervisor comprueba destino y AC. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-258 | #1 Dos instancias comparten definición sin contaminar poses; migración preserva IDs y undo; roundtrip de documentos anteriores. | **PASS** | A257 §3 (F01, sin suite propia): `rig_studio_roundtrip` 1 + `doctor` 30 + `character_blueprint` 4 + `rig_runtime` 4 (bevy), todo ok | Evidencia por regresión de las suites existentes de rig; declarado así en A257 §3 |
| TASK-258 | #2 Supervisor verifica evidencia primaria: commit, comando, artefacto, PASS/FAIL/NOT_RUN y límites; no cerrar con AC pendiente. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-259 | #1 Editar un hueso conserva entidades no afectadas; candidato inválido conserva runtime anterior; equivalencia headless y preview y render real. | **PASS** | A257 §3: `-p editor-bevy --test rig_runtime_incremental` 7 passed (shim ALSA) | — |
| TASK-259 | #2 Supervisor verifica evidencia primaria: commit, comando, artefacto, PASS/FAIL/NOT_RUN y límites; no cerrar con AC pendiente. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-260 | #1 Dos consumidores con misma revisión: segundo cambio incompatible rechazado sin pérdida; medir bytes y latencia; errores tipados. | **PASS** | A257 §3/§5: `--test rig_incremental` 3 passed; `RIG260` delta 532 B vs snapshot 24999 B, latencia/op 33,3 ms vs 40,8 ms (n=15) | — |
| TASK-260 | #2 Supervisor verifica evidencia primaria: commit, comando, artefacto, PASS/FAIL/NOT_RUN y límites; no cerrar con AC pendiente. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-261 | #1 Veredicto por los 39 AC originales con evidencia vigente o NOT_RUN; proveedor real y Composition Lab ejecutados o bloqueo explícito; no declarar aceptación si falta criterio crítico. | **PASS-acotado** | Documento propio E261 §3 (veredicto por los 39 AC) + E261 §1 proveedor 10/10 con servidor propio; bundle TS cerrado después en A257 §2 (11/11) | GUI de navegador NOT_RUN en E261 §4; la mejora de A257 §4 cubre solo el panel de rig |
| TASK-261 | #2 Supervisor verifica evidencia primaria: commit, comando, artefacto, PASS/FAIL/NOT_RUN y límites; no cerrar con AC pendiente. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación + E261 (cabecera y §5) | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |
| TASK-262 | #1 Inventario sin huérfanos, fallos deliberados detectados, baseline y comparación reproducibles; no reducir cobertura. | **PASS** | A257 §3 (F05): `node tools/pipeline-inventory/budget.mjs --check` PASS + `orphans.mjs` PASS (specs 181/182, rust 183 sobre baseline 171, tools 8, configs 69, huérfanos 0); baseline en `tools/pipeline-inventory/budget-baseline.json` | — |
| TASK-262 | #2 Supervisor verifica evidencia primaria: commit, comando, artefacto, PASS/FAIL/NOT_RUN y límites; no cerrar con AC pendiente. | **NOT_RUN (supervisor)** | A257 §3/§7 (atribución a revisión `3679458`, comando focal, resultado y límites); paquete a reverificar por el supervisor en esta reconciliación | NOT_RUN hasta la reverificación del supervisor: solo él marca este AC (el implementador/auditor no se autoaprueba; convención A246 §7, E261 §3, A257 §7) |

## Resumen de conteos

| Veredicto | R3 (TASK-234..246) | Evolutivo (TASK-247..262) | Total |
|---|---|---|---|
| PASS | 16 | 8 | 24 |
| PASS-acotado | 8 | 8 | 16 |
| PASS-con-caveat | 2 | 2 | 4 |
| NOT_RUN (supervisor) | 13 | 16 | 29 |
| **Total** | **39** | **34** | **73** |

Los 44 AC sustantivos tienen evidencia primaria enlazada. Los
29 NOT_RUN son todos AC meta («el supervisor verifica…»): esta
tabla es el paquete que el supervisor reverifica al integrar y
marcar; no son huecos de comportamiento. Las sub-superficies
NOT_RUN dentro de filas PASS-acotado/PASS-con-caveat siguen
siendo deuda declarada, no criterios cerrados: GUI de las
superficies PG y del Doctor/Lab en navegador, `.bsn` standalone
(FAIL L-06/CL9), WebMCP y métodos TS tipados ejecutados,
`rig.*` dentro del sandbox sin test específico, WASM vivo en
los worktrees limpios de A246/E261, formatos GPU de atlas,
baseline «antes» y % R2/tokens (L-17), gravedad/dinámica
(L-07/L-08). El FAIL documental de la matriz de paridad
detectado en A257 §4 quedó resuelto tras PG11 por el commit
`6f3bf5f` (atribuido, no re-ejecutado aquí).

## 2. Procedimiento de cierre con garantías

Regla para que un Done futuro no vuelva a dejar AC sin marcar
ni marcarlos sin respaldo:

1. **Evidencia exigible por AC antes de Done.** Cada AC lleva
   enlazada, en el documento de aceptación/evidencia de su
   tarea, su revisión Git, el comando focal exacto
   (`CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p
   <crate> --test|--lib <suite>`; suites `editor-bevy` con el
   shim ALSA del entorno cuando aplique), el artefacto o
   salida observada, el resultado PASS/FAIL/NOT_RUN por
   criterio y los límites. PASS por inventario, por confianza
   en el cierre anterior o sin comando no vale.
2. **Vigencia sin repetir suites verdes.** La evidencia de una
   revisión sigue vigente en otra solo si el diff entre ambas
   no toca el código ejercitado; esa comprobación de diff se
   declara en el documento que la reutiliza. Si el diff toca
   lo ejercitado, se re-ejecuta solo el focal afectado (T0/T1
   focal; nunca la batería completa para «refrescar» evidencia
   ya verde sobre código idéntico).
3. **NOT_RUN honesto.** Lo no ejecutable se declara NOT_RUN
   con la causa exacta (entorno, superficie, dependencia) y
   qué lo cerraría. PASS-acotado y PASS-con-caveat nombran sus
   sub-superficies NOT_RUN/FAIL en la misma fila; ninguna se
   da por cerrada por estar dentro de una fila verde.
4. **Marcado con la CLI, por el integrador.** Las casillas se
   marcan solo al integrar la evidencia ya revisada, con
   `backlog task edit <TASK> --check-ac <n>` (1-based;
   repetible por AC) y se comprueba con `backlog task view
   <TASK>`. Nunca a mano sobre el `.md` ni por el
   implementador/auditor de la propia evidencia. Los AC meta
   de supervisor se marcan únicamente tras la reverificación
   del supervisor (muestreo de destinos/comandos declarados
   en la tabla); el resto, solo donde la tabla acredita
   evidencia primaria vigente.
5. **Sin reabrir Done por reconciliar.** Marcar AC tras el
   cierre registra la evidencia que faltaba; no cambia el
   estado de la tarea ni convierte sub-superficies NOT_RUN en
   PASS. Si la reverificación encuentra un FAIL nuevo, se
   registra como hueco con follow-up, no se marca PASS.

Aplicación inmediata: esta tabla deja aplicadas las reglas
1–3 y 5 a las 29 tareas; la regla 4 la ejecuta el supervisor al
integrar (marcar las filas PASS/PASS-acotado/PASS-con-caveat y,
tras reverificar la atribución citada, los 29 AC meta).
