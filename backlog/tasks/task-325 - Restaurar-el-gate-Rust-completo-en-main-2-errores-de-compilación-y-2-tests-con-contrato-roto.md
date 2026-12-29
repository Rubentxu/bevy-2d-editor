---
id: TASK-325
title: >-
  Restaurar el gate Rust completo en main: 2 errores de compilación y 2 tests
  con contrato roto
status: Done
assignee: []
created_date: '2026-12-24T19:26:50Z'
updated_date: '2026-12-25T09:19:43Z'
labels:
  - audit-2026-12-r2
  - testing
  - area:testing
  - clase:bug
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - crates/editor-application/src/bin/editor-code-mode.rs
  - crates/editor-bevy/tests/kernel_legacy_parity.rs
  - crates/editor-bevy/tests/scene_session_contract.rs
priority: high
type: bug
ordinal: 325000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoría 2026-12-24 sobre HEAD 31e9d0f, ejecutado con cargo (nextest, perfil debug): main tiene 4 rojos, todos del lado de los tests; el producto pasa 3129 tests. (1) crates/editor-application/src/bin/editor-code-mode.rs:2582 — E0063: al inicializador de Cli del test cli_debug_redacts_provider_key le falta allow_external_write, campo añadido por TASK-305 (2fea50a, 18:54). Deja sin ejecutar los 2 tests de seguridad de TASK-301 (redacción de la clave en Debug, URL loopback). (2) crates/editor-bevy/tests/kernel_legacy_parity.rs:492 — E0599: log.get_log().to_vec() sobre &VecDeque<LogEntry> tras TASK-309 (3b34bca, 19:23); OperationLog::get_log filtra el tipo del contenedor interno. Sin compilar, la paridad kernel↔legacy no tiene evidencia en HEAD. (3) crates/editor-application/tests/semantic_canvas.rs:210 falla siempre (3 de 3): assert!(!cs_json.contains("990")) busca en todo el JSON y el hash de la revisión base (…a3f990019f7c…) contiene «990»; las traducciones de los ops son coordenadas de mundo correctas (verificado parseando el changeset). (4) crates/editor-bevy/tests/scene_session_contract.rs:309 — «undo after failed redo»: rojo desde TASK-264 (b30f819, 15:34), que cambió redo a «aplicar antes de avanzar el cursor» (la semántica correcta) sin actualizar el test de TASK-48, que codifica la anterior. Ni quick ni contracts compilan o ejecutan estos targets.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 bld rust cargo test --workspace --all-targets --locked sale 0 en el commit de cierre, incluidos cli_debug_redacts_provider_key y todo kernel_legacy_parity
- [x] #2 #2 semantic_canvas.rs afirma la ausencia de píxeles de pantalla sobre los ops tipados (traducciones), no por subcadena del JSON
- [x] #3 #3 scene_session_contract.rs expresa el contrato vigente de redo (un redo fallido no mueve el cursor; tras reparar, redo vuelve a funcionar) y undo sigue simétrico
- [ ] #4 #4 Evidencia pegada en esta tarea y en TASK-305, TASK-309 y TASK-264: comando, commit y conteo de tests
<!-- AC:END -->
