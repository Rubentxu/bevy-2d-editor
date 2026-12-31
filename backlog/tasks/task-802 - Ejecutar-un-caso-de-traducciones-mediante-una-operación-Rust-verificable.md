---
id: TASK-802
title: Ejecutar un caso de traducciones mediante una operación Rust verificable
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:08Z'
updated_date: '2026-12-31T07:15:14Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-application/src/localization_service.rs
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: medium
ordinal: 802000
workflow_history:
  - at: '2026-12-29T10:46:08Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Falta una garantía común de extremo a extremo para validar y aplicar un lote bilingüe con variables. Aprovechar las órdenes, generadores o lotes existentes antes de añadir identificadores.

Reutilizar TASK-227, TASK-238, TASK-625. Punto de entrada en crates/editor-application/src/localization_service.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un consumidor Rust puede validar y aplicar un lote bilingüe con variables sin conducir la GUI. Descubrimiento describe entrada, efecto, permisos y restricciones. Una solicitud de dominio por lote y una lectura bastan en la ruta normal.
- [ ] #2 Con el mismo caso comparar claves, variables y fallback entre servicio Rust, CLI, servidor SDK, MCP y Code Mode. En WebMCP verificar la sesión compatible o la entrega al host cuando requiere archivos. Acreditar por separado cada canal aplicable.
- [ ] #3 Repetir con entrada inválida, revisión caducada cuando proceda y permisos insuficientes. Sin escrituras parciales ni nuevas capacidades de filesystem en navegador. Rechazos equivalentes y lectura posterior independiente.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T07:15:14Z

---

Claim mcode-goal in worktree /var/tmp/mcode-802 branch mcode/task-802 from origin/main 97fe0df; implementing AC1-3 (bilingual batch with variables, multi-channel comparison, equivalent rejections) in Rust domain; no push/close by implementer.

---
<!-- COMMENTS:END -->
