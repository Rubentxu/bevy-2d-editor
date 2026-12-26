---
id: TASK-507
title: Separar autoridad del historial y comandos públicos de edición
status: Done
assignee: []
created_date: '2026-12-26T18:05:52Z'
updated_date: '2026-12-26T19:04:05Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:rust
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: high
type: task
ordinal: 507000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Las operaciones internas de restauración tienen representación serializable compartida con comandos públicos. Reforzar frontera de validación y procedencia sin cambiar semántica Undo/Redo ni exportar datos internos como capacidades. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-D y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Entrada pública admite comandos de edición autorizados y rechaza operaciones reservadas al historial sin modificar estado, incluso agrupadas; test local defensivo.
- [x] #2 Restauración interna legítima conserva orden, metadata, relaciones y documentos legacy; no debilitar cardinalidad de nuevas creaciones.
- [x] #3 Compatibilidad de historial persistido y recibos, tipado explícito de operaciones internas y resumen coherente; tests de inversa y contrato de permisos, sin exponer detalles innecesarios. Alinear resumen de lotes anidados y documentación de validación independiente frente a secuencial; sin alterar semántica por el nombre.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: task491_exact_restore 11 passed sobre 7aaeb51 (la restauracion legitima sigue intacta). Seis agujeros confirmados por sonda: un cliente publico podia emitir RestoreEntity/RestoreComponent/RemoveComponentAt directamente, por Batch o via kernel, saltandose singleton y corrompiendo el historial. Ahora la autoridad vive en la frontera de despacho con gating por origen y rechazo tipado sin mutar; documentos guardados compatibles.
<!-- SECTION:FINAL_SUMMARY:END -->
