---
id: TASK-462
title: Distinguir sesión ocupada de escena vacía
status: Done
assignee: []
created_date: '2026-12-26T00:59:54Z'
updated_date: '2026-12-26T01:20:04Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:session
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: high
type: task
ordinal: 462000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-D · TASK-438, TASK-439. scene_session.rs:301 y ports_bridge.rs:97. Reutilizar el acceso tipado.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Separar ausencia, contención, fallo de bloqueo y lectura válida con pruebas Rust
- [x] #2 La vista conserva el último documento durante contención e informa del fallo persistente
- [x] #3 La recuperación publica una pareja coherente sin mezclar revisiones ni romper la ruta antigua
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: scene_session_contract 13/13 sobre 83ff640 (worker: scene_observation_access 6/6 y SCENE-OBSERVATION 171 aserciones, tsc 0). Antes Absent/Contended/Poisoned/sin-escena colapsaban en (None,0:) y el Gateway publicaba el vacio como ok; ahora SceneObservationOutcome tipado con sobre WASM access aditivo, la vista conserva el ultimo documento ante contencion con aviso unico y poisoned como error persistente; legacy intacto con paridad fijada. WASM real en navegador NOT_RUN declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
