---
id: TASK-639
title: Ejecutar build.execute en Studio real y acreditarlo
status: To Do
assignee: []
created_date: '2026-12-27T21:09:18Z'
labels: []
dependencies: []
priority: high
ordinal: 639000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-581 y TASK-589 AC2-AC3 (reconciliación TASK-608). Hoy build.execute solo está cableado con fakes; no hay canal host real desde GUI/WebMCP. Acreditar con el proveedor Studio real: ejecución, cambio de proyecto y revocación.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 build.execute se ejecuta contra Studio real y el resultado (éxito o error tipado) queda registrado con revisión exacta.
- [ ] #2 Cambio de proyecto y revocación probados en el canal real, no solo con fakes.
- [ ] #3 Si el canal host no existe aún, la tarea entrega el diseño mínimo del canal o declara el bloqueo con evidencia, sin marcar PASS.
<!-- AC:END -->
