---
id: TASK-487
title: Resolver el testigo focal desde la configuración que realmente lo contiene
status: In Progress
assignee: []
created_date: '2026-12-26T10:02:29Z'
updated_date: '2026-12-26T11:32:40Z'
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
- [ ] #1 Añadir testigos de puente y mismo mapa spec/config/rutas para cambios de cualquiera de ellos; deduplicar e incluir solo los recorridos afectados
- [ ] #2 Comprobar --list por configuración para cada par nuevo con casos no nulos, detectar error al listar y escalar si no se puede determinar cobertura
- [ ] #3 No duplicar inventario de R9-J ni ampliar Quick. Medir duración de la cohorte real y reutilizar boot cuando se preserve aislamiento
<!-- AC:END -->
