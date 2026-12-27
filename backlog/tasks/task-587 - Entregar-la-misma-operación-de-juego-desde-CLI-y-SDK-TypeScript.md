---
id: TASK-587
title: Entregar la misma operación de juego desde CLI y SDK TypeScript
status: To Do
assignee: []
created_date: '2026-12-27T14:56:00Z'
labels: []
dependencies:
  - TASK-582
priority: high
ordinal: 587000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-10 · Un agente puede descubrir, validar, ejecutar y exportar sin interpretar texto humano.
Despacho nativo, SDK y pasaportes, serializar cambios de catálogo.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-172, TASK-174, TASK-194, TASK-200, TASK-527, TASK-528
Contrato diferencial de peticiones y respuestas y un recorrido real con release identificada. Sin prometer igualdad binaria entre targets.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-10), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Exponer plan, play, stop, build, status, cancel, export y verify como operaciones tipadas. Mantener runtime.launch como simulación y play-scene para regresión. Salida JSON estable con error, fase, identidad y siguiente acción.
- [ ] #2 CLI y SDK operan sobre proyecto explícito y misma revisión. Probar idempotencia, conflicto, cancelación, progreso y dos proyectos simultáneos. Sin procesos huérfanos.
- [ ] #3 Actualizar inventario y SDK empaquetado. Prueba consumidor TS desde tgz y CLI instalados que genera y verifica el mismo contenido.
<!-- AC:END -->
