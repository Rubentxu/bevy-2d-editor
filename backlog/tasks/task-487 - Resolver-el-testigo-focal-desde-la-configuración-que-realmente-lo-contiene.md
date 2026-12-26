---
id: TASK-487
title: Resolver el testigo focal desde la configuración que realmente lo contiene
status: Done
assignee: []
created_date: '2026-12-26T10:02:29Z'
updated_date: '2026-12-26T11:40:51Z'
labels:
  - deuda-tecnica
  - r10-backlog
  - area:testing
  - clase:task
  - oleada:r10-backlog
dependencies:
  - TASK-478
priority: medium
type: task
ordinal: 487000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R10-G · TASK-466,468. selection.mjs. Cuatro rutas ya seleccionan 447; engine-bridge.ts/bridge-call.ts quedan fuera. Cambiar spec 455/459 elige config genérica sin sus tags. Evidencia y alcance completo: paquete Bevy-2D-R10-backlog.zip, plan.md apartado R10-G y anexos. Oleada consolidada R9+R10: las 12 de R9 ya estan en el tablero como TASK-469..480.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Añadir testigos de puente y mismo mapa spec/config/rutas para cambios de cualquiera de ellos; deduplicar e incluir solo los recorridos afectados
- [x] #2 Comprobar --list por configuración para cada par nuevo con casos no nulos, detectar error al listar y escalar si no se puede determinar cobertura
- [x] #3 No duplicar inventario de R9-J ni ampliar Quick. Medir duración de la cohorte real y reutilizar boot cuando se preserve aislamiento
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tests TASK-487 6/6 en verde sobre 7e0a45b. Huecos medidos con planes reales: engine-bridge/bridge-call sin testigo de navegador y specs 455/459 resolviendo a config generica con 0 tests. Ahora mapa spec/config/rutas derivado de la declaracion TASK-478 con verificacion --list real y escalado a full sin fugas; Quick intacto. Fichero completo 59 pass/3 fail preexistentes de la oleada -> TASK-489.
<!-- SECTION:FINAL_SUMMARY:END -->
