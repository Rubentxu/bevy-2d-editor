---
id: TASK-648
title: Detectar claves reutilizadas para otra orden
status: To Do
assignee: []
created_date: '2026-12-28T09:35:48Z'
labels:
  - r24
  - r24-04
  - sesion
dependencies: []
priority: high
ordinal: 648000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-04 · check_guard devuelve la respuesta anterior por clave sin comparar acción ni argumentos.
Guardar en la caché acotada de confirm una identidad de operación y argumentos normalizados por sesión, separando las precondiciones de revisión de la intención. Devolver idempotency_conflict ante otro comando.
Antecedentes TASK-627
Base 1245cc5 · crates/editor-bevy/src/runtime_service.rs:385
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Repetir la misma intención con campos JSON reordenados y la revisión original devuelve el recibo previo sin avanzar.
- [ ] #2 Reutilizar clave con otra acción o dirección produce conflicto sin cambiar sesión. Dos sesiones pueden usar la misma clave.
<!-- AC:END -->
