---
id: TASK-512
title: Preservar intención de selección también en historial y retorno de contexto
status: In Progress
assignee: []
created_date: '2026-12-26T18:06:35Z'
updated_date: '2026-12-26T19:04:08Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:frontend
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: medium
type: task
ordinal: 512000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
captureSelectionIntent compara id/set por valor: caso ABA y reutilización de id no distingue eventos; handlers Undo/Redo capturan selección anterior. Caracterizar si se quiere conservar elección manual aunque vuelva a valores iguales, y aplicar generación de documento/intención acordada. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-I y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cambio de documento real/reutilización de id no permite que una respuesta anterior cambie selección ni foco.
- [ ] #2 Definir política de retorno A→B→A y de focus-only; demostrar en prueba controlada. Si intención de valor es deseada, documentarla y limitar refactor.
- [ ] #3 Delete, Create, Undo/Redo respetan selección posterior compatible y no seleccionan entidad inexistente; smoke representativo.
<!-- AC:END -->
