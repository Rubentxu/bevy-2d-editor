---
id: TASK-137
title: 'Completar la auditoria UX: superficies no verificadas en TASK-129'
status: In Progress
assignee: []
created_date: '2026-12-16T12:42:11Z'
updated_date: '2026-12-16T13:01:04Z'
labels:
  - ux
  - audit
dependencies: []
priority: medium
ordinal: 137000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Pendientes declarados en el informe de TASK-129 seccion 4 (no afirmados como defectos): dialogo de confirmacion con cambios sin guardar (no reproducido; secuencia contaminada — forzar dirty en limpio y probar New Scene/close); busqueda de entidad sembrada en command palette devolvio vacio frente a TASK-95 AC1 (aclarar si es indice sin persistir o defecto); lienzo de pintado del TilesetPanel completo en asset-authoring (abrir asset de nivel); tab Workbench inferior; prompt dialog; import dialog; schema authoring panel; vista asset-authoring. Mismo metodo que TASK-129: solo lectura, acciones reales, capturas y mediciones. Entregable: informe con hallazgos o confirmacion limpia por superficie; los defectos confirmados pasan a tareas de correccion.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Informe por superficie con veredicto (limpio/defecto/ambiguo con evidencia)
- [ ] #2 Confirmacion sin guardar y busqueda en palette resueltos con evidencia en limpio
- [ ] #3 Cero ediciones de producto
<!-- AC:END -->
