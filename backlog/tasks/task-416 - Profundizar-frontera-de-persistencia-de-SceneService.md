---
id: TASK-416
title: Profundizar frontera de persistencia de SceneService
status: Done
assignee: []
created_date: '2026-12-25T14:53:53Z'
updated_date: '2026-12-25T16:34:40Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:store
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: medium
type: task
ordinal: 416000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Caracterizar operaciones nativas y semánticas; reutilizar ProjectStore sin debilitar CAS.
Reserva: STORE
Referencias: crates/editor-application/src/scene_service.rs, crates/editor-application/src/ports/project_store.rs
Antecedentes: TASK-191, TASK-283, TASK-392
Verificación: Contrato store y concurrent_writers
Sucesora residual de TASK-191, TASK-283, TASK-392 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un caso de uso semántico probado con store en memoria sin dependencia concreta.
- [x] #2 CAS y errores de persistencia preservados; fachada nativa conserva contrato.
- [x] #3 No crear trait genérico si puerto existente basta.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: cohorte in-memory 1/1 y concurrent_writers 5/5 sobre 815a624. Antes create/save esquivaban el puerto hacia FilesystemProjectStore concreto; ahora el CAS vive en ProjectStore (defaults check-then-write; filesystem conserva flock entre procesos, in-memory conserva RwLock) y SceneService es Arc<dyn ProjectStore> con fachada identica. Runtime OPFS/WASM no ejercitado: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
