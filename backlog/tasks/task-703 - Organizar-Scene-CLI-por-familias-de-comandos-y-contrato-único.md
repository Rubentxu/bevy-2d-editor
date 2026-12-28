---
id: TASK-703
title: Organizar Scene CLI por familias de comandos y contrato único
status: To Do
assignee: []
created_date: '2026-12-28T21:41:43Z'
labels:
  - r26
  - r26-b35
  - cli
dependencies: []
priority: medium
ordinal: 703000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b35 · P1 · fuentes: R26-10
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
TASK-279 ya separó handlers run_* y CliError; residual enum gigante y command-name mapping por familia.

Propietario funcional: cli. Alcance candidato: crates/editor-application/src/scene_cli.rs, crates/editor-application/src/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-279, TASK-660, TASK-661, TASK-662, TASK-665.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-application/src/scene_cli.rs#L78
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-application/src/scene_cli.rs#L1536

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests scene CLI y help/JSON golden, builds de bins relevantes.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Familias de comandos/parseo se organizan por dueño, conservar handlers y errores existentes.
- [ ] #2 Golden help, nombres, opciones, JSON, códigos y rutas de dispatch idénticos salvo corrección explícita.
- [ ] #3 No duplicar catálogo MCP ni tablas de descubrimiento.
<!-- AC:END -->
