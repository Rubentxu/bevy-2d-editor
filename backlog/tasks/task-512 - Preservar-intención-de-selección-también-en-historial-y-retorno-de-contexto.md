---
id: TASK-512
title: Preservar intención de selección también en historial y retorno de contexto
status: Done
assignee: []
created_date: '2026-12-26T18:06:35Z'
updated_date: '2026-12-26T19:22:26Z'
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
- [x] #1 Cambio de documento real/reutilización de id no permite que una respuesta anterior cambie selección ni foco.
- [x] #2 Definir política de retorno A→B→A y de focus-only; demostrar en prueba controlada. Si intención de valor es deseada, documentarla y limitar refactor.
- [x] #3 Delete, Create, Undo/Redo respetan selección posterior compatible y no seleccionan entidad inexistente; smoke representativo.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre c905d60 (worker: matriz pura extendida + E2E). handleUndo/Redo y el retorno de contexto pisaban la seleccion vigente con la capturada en el despacho. El mismo token de intencion de TASK-496 gobierna ahora historial y retorno: si la intencion se movio, el documento se restaura pero tu seleccion manda.
<!-- SECTION:FINAL_SUMMARY:END -->
