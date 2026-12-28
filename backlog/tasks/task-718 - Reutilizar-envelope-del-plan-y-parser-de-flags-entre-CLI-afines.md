---
id: TASK-718
title: Reutilizar envelope del plan y parser de flags entre CLI afines
status: To Do
assignee: []
created_date: '2026-12-28T21:44:35Z'
labels:
  - r26
  - r26-b40
  - cli
dependencies:
  - TASK-703
  - TASK-704
priority: low
ordinal: 718000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b40 · P2 · fuentes: R26-19
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Plan envelope y parser de pares --flag value se repiten; la política de cada comando permanece propia.

Propietario funcional: cli. Alcance candidato: crates/editor-application/src/doctor/game_build_cli.rs, crates/editor-application/src/doctor/game_plan_cli.rs, crates/editor-application/src/doctor_cli.rs, crates/editor-application/src/playtest_cli.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-279, TASK-662.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-application/src/doctor/game_build_cli.rs#L978
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-application/src/doctor/game_plan_cli.rs#L142
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-application/src/playtest_cli.rs#L110

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Unitarios de CLI y golden contrato.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un serializer del plan compatible y parser común solo donde errores/opciones coinciden; reutilizar existente si hay.
- [ ] #2 Golden éxito, bloqueo, flag inesperado y valor ausente; no fusionar Build/Plan.
- [ ] #3 Probar consumidor CLI/SDK y mantener output exacto salvo defecto explícito.
<!-- AC:END -->
