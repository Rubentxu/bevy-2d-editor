---
id: TASK-465
title: Validar el destino de reparentado en todos los gestos
status: In Progress
assignee: []
created_date: '2026-12-26T01:00:18Z'
updated_date: '2026-12-26T02:14:29Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:hierarchy
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: medium
type: task
ordinal: 465000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-G · TASK-445, TASK-30. HierarchyPanel.tsx:802 y 999. Compartir la validación antes del envío.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Espacio, menú y arrastre rechazan origen o destino proyectado con cero envíos
- [ ] #2 Conservar foco y mostrar motivo al rechazar un ciclo
- [ ] #3 Mover una entidad real y deshacer recupera padre y orden mediante los tres gestos
<!-- AC:END -->
