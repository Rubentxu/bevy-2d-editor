---
id: TASK-474
title: Unificar el cálculo de campos mixtos del inspector
status: In Progress
assignee: []
created_date: '2026-12-26T09:49:37Z'
updated_date: '2026-12-26T10:24:33Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 474000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-F · TASK-31, TASK-247. useMultiSelectSummary, InspectorPanel y handleSetFieldOnMultiple. Vincular con E-010 sin dar por reproducido su gesto. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado F y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 AB y BA producen los mismos campos y cantidades. Una clave ausente se diferencia de null y se muestra como no editable en grupo salvo política explícita
- [ ] #2 Resumen y filas se derivan de una proyección única, sin búsqueda lineal por cada seleccionado. Medir con 1, 100 y 1000 seleccionados
- [ ] #3 Editar un solo eje conserva el resto de valores y un único Undo restaura cada valor original. Verificar orden y destinos
<!-- AC:END -->
