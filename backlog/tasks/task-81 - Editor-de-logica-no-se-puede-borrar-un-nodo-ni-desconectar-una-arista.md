---
id: TASK-81
title: 'Editor de logica: no se puede borrar un nodo ni desconectar una arista'
status: In Progress
assignee: []
created_date: '2026-12-13T17:17:45Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 81000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: el modelo implementa RemoveNode y DisconnectPorts con inversas y tests (logic_operation_log.rs:62,71,326-416) pero frontend tiene 0 hits: ningun dispatch los emite. Supr borra solo en el canvas local de ReactFlow y el nodo reaparece al resincronizar. Abrir/crear grafo desde RecipePicker tampoco muestra error (sin catch visible).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Borrar un nodo seleccionado (boton o tecla) despacha RemoveNode y no reaparece tras resync ni recarga
- [ ] #2 Desconectar una arista despacha DisconnectPorts y persiste tras recargar; undo restaura ambos
- [ ] #3 Errores al abrir/crear grafo se muestran en la UI, no solo en consola
<!-- AC:END -->
