---
id: TASK-704
title: Un único vocabulario de diagnósticos de planes nativo y WASM
status: To Do
assignee: []
created_date: '2026-12-28T21:41:55Z'
labels:
  - r26
  - r26-b37
  - model
dependencies: []
priority: medium
ordinal: 704000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b37 · P1 · fuentes: R26-17
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El espejo wasm32 temporal de TASK-591 duplica PlanDiagnosticKind/Severity y mapping.

Propietario funcional: model. Alcance candidato: crates/editor-bevy/src/player_presentation.rs, crates/editor-application/src/doctor/game_plan.rs, crates/editor-model/src/, crates/editor-protocol/src/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-591, TASK-602, TASK-605.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/player_presentation.rs#L81
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-application/src/doctor/game_plan.rs#L245

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Unitarios del vocabulario, cargo check target wasm y native; plan contract tests.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mover vocabulario puro a módulo target-neutral existente; no importar doctor FS en wasm.
- [ ] #2 Constructores conservan code/severity/blocking y wire de todos variants; sin divergencia entre targets.
- [ ] #3 Golden de plan bloqueado y diagnóstico nativo/WASM; consumidor MCP/Code Mode conserva semántica.
<!-- AC:END -->
