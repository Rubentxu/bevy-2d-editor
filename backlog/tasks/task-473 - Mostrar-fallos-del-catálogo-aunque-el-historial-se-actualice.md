---
id: TASK-473
title: Mostrar fallos del catálogo aunque el historial se actualice
status: In Progress
assignee: []
created_date: '2026-12-26T09:49:29Z'
updated_date: '2026-12-26T10:19:02Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 473000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-E · TASK-340, TASK-435. useSceneAssets.refresh y App. Mantener éxito o error por recurso y consumir el formato normalizado del gateway. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado E y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Los seis órdenes de finalización con catálogo fallido y otras dos lecturas válidas producen el mismo diagnóstico
- [ ] #2 El panel identifica el recurso, mantiene la última versión correcta y solo borra el aviso cuando se recupera ese recurso
- [ ] #3 Una respuesta antigua no sobrescribe la nueva y los refrescos idénticos no fuerzan render extra
<!-- AC:END -->
