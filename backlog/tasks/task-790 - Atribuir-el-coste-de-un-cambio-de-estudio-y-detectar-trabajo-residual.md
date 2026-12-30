---
id: TASK-790
title: Atribuir el coste de un cambio de estudio y detectar trabajo residual
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:05Z'
updated_date: '2026-12-30T06:44:59Z'
labels:
  - estudios-2d
  - rendimiento
  - agent-first
dependencies:
  - TASK-761
references:
  - frontend/src/components/RuntimePreviewInspector.tsx
  - frontend/src/components/ConsoleTab.tsx
priority: medium
ordinal: 790000
workflow_history:
  - at: '2026-12-29T10:46:05Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Las vistas ocultas pueden mantener listeners, muestreos, renderizado y consultas al puente.

Reutilizar TASK-161, TASK-736, TASK-756. Punto de entrada en frontend/src/components/RuntimePreviewInspector.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Diagnóstico mostrar solo métricas observables con unidad, intervalo y origen. Separar carga inicial de cambio en caliente.
- [ ] #2 Medir sobre el mismo equipo y escena en dos revisiones el p50 y p95 de apertura, llamadas al puente, tamaño de respuesta y fotogramas lentos durante 30 alternancias. Adjuntar datos legibles por agente.
- [ ] #3 Tras cerrar no quedan suscripciones o muestreos del estudio. Una regresión reproducible se atribuye a una fase antes de aceptar. No afirmar tiempo GPU sin medición.
<!-- AC:END -->
