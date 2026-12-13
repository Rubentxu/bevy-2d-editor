---
id: TASK-67
title: Editor de campos del nodo de logica seleccionado (field_values)
status: To Do
assignee: []
created_date: '2026-12-13T08:02:30Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 67000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
sensor.animation_marker y actuator.set_animation existen con evaluadores reales (logic_evaluator.rs:747,768) pero nacen con field_values:{} y no hay editor de nodo en el frontend (LogicGraphEditor.tsx:130,137): el circuito GUI nunca dispara porque nadie nombra marcador ni clip. Errores de conexion/anadir van solo a consola.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Al seleccionar un nodo, un editor muestra sus campos segun el descriptor (texto/numero/select) y los guarda en field_values
- [ ] #2 Un sensor.animation_marker configurado por GUI escucha el marcador elegido y un actuator.set_animation cambia el clip nombrado, demostrado en Play o edicion
- [ ] #3 La paleta de nodos es operable por teclado y con testid/nombre accesible por nodo
- [ ] #4 Errores de conexion o de guardado de campos se muestran en la UI, no solo en consola
<!-- AC:END -->
