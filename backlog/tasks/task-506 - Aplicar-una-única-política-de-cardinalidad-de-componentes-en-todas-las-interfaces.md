---
id: TASK-506
title: >-
  Aplicar una única política de cardinalidad de componentes en todas las
  interfaces
status: In Progress
assignee: []
created_date: '2026-12-26T18:05:43Z'
updated_date: '2026-12-26T18:25:58Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:rust
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: high
type: task
ordinal: 506000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
authoring.rs:317–344,464–539 conserva política distinta a processor.rs. Regla singleton y edición inequívoca en modelo puro compartido; preservar documentos heredados y rechazo semántico. Usar differential_contract existente como precedente, sin dependencia Bevy en editor-model. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-C y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 GUI/WASM y CLI/MCP/SDK rechazan alta duplicada con causa compatible y sin cambio de documento/revisión; alta válida produce valores equivalentes.
- [ ] #2 Edición de componente ambiguo no modifica primera copia por accidente; reconciliación legacy es explícita y preserva la capacidad de restauración. Para multiselección con no propietarios, documentar si el prefiltrado es deliberado y compartir regla, causas y atomicidad.
- [ ] #3 Un escenario diferencial autoría de un fixture por interfaz aplicable compara snapshot normalizado, efecto de rechazo y persistencia; Code Mode usa MCP autorizado, si no está disponible NOT_RUN. Cada interfaz tiene su sesión documentada.
<!-- AC:END -->
