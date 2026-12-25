---
id: TASK-67
title: Editor de campos del nodo de logica seleccionado (field_values)
status: Done
assignee: []
created_date: '2026-12-13T08:02:30Z'
updated_date: '2026-12-25T09:19:11Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 67000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
sensor.animation_marker y actuator.set_animation existen con evaluadores reales (logic_evaluator.rs:747,768) pero nacen con field_values:{} y no hay editor de nodo en el frontend (LogicGraphEditor.tsx:130,137): el circuito GUI nunca dispara porque nadie nombra marcador ni clip. Errores de conexion/anadir van solo a consola.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Al seleccionar un nodo, un editor muestra sus campos segun el descriptor (texto/numero/select) y los guarda en field_values
- [x] #2 Un sensor.animation_marker configurado por GUI escucha el marcador elegido y un actuator.set_animation cambia el clip nombrado, demostrado en Play o edicion
- [x] #3 La paleta de nodos es operable por teclado y con testid/nombre accesible por nodo
- [x] #4 Errores de conexion o de guardado de campos se muestran en la UI, no solo en consola
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-67)**: el frontend declara los campos de cada nodo desde lo que los evaluadores Rust leen realmente (`logicNodeFields.ts`), sin canal nuevo: inspector del nodo seleccionado que escribe en `field_values`, paleta operable por teclado con nombre accesible/testid por nodo y errores de conexion/guardado visibles en la UI.
- **Evidencia**: spec dedicada TASK-67 en verde por UI (sensor.animation_marker y actuator.set_animation configurados por GUI disparan y cambian el clip en Play); gates frontend limpios en el worker. CI 13/13 en PR #265.
- **Residuales**: la demo completa aun exige el paso de registro del grafo (`register_logic_graph_wasm`) para entidades directas; la superficie de binding directo la cubre TASK-73. Incidente de trazabilidad: el commit de cierre de TASK-66 (`2bd5c08`) dejo este fichero vacio en `origin/main`; restaurado desde `85a1824` en este cierre.
- **Merge**: PR #265 squash (`9790edf`) en `origin/main`.
