---
id: TASK-81
title: 'Editor de logica: no se puede borrar un nodo ni desconectar una arista'
status: Done
assignee: []
created_date: '2026-12-13T17:17:45Z'
updated_date: '2026-12-25T09:19:20Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: feature
ordinal: 81000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: el modelo implementa RemoveNode y DisconnectPorts con inversas y tests (logic_operation_log.rs:62,71,326-416) pero frontend tiene 0 hits: ningun dispatch los emite. Supr borra solo en el canvas local de ReactFlow y el nodo reaparece al resincronizar. Abrir/crear grafo desde RecipePicker tampoco muestra error (sin catch visible).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Borrar un nodo seleccionado (boton o tecla) despacha RemoveNode y no reaparece tras resync ni recarga
- [x] #2 Desconectar una arista despacha DisconnectPorts y persiste tras recargar; undo restaura ambos
- [x] #3 Errores al abrir/crear grafo se muestran en la UI, no solo en consola
<!-- AC:END -->


## Notas de implementacion

- **Decision (2026-12-13, TASK-81)**: todo el borrado/desconexion va por el canal de despacho existente (`dispatch_logic_command`) con los payloads exactos del modelo (`RemoveNode {node_id}`, `DisconnectPorts {from_node, from_port, to_node, to_port}`). React Flow ya no borra en local (`deleteKeyCode={null}` + filtro de cambios `remove`). Boton y tecla Delete/Backspace comparten handler; arista seleccionable por endpoints del modelo con boton "Disconnect edge"; Undo/Redo visibles con estado del log.
- **Persistencia (hueco real)**: el backend de logica nunca reescribia el cuerpo del grafo (solo mutaba en sesion), asi que AC1/AC2 "tras recargar" eran imposibles. El hook persiste el cuerpo en OPFS tras cada dispatch/undo/redo (error visible si la escritura falla) y lo restaura al crear via replay `Batch` por el mismo canal, deduplicando el doble disparo del RecipePicker.
- **AC3**: los fallos al abrir/crear grafo se capturan y muestran en banner `role="alert"` manteniendo el picker abierto (antes: rechazo no manejado, solo consola).
- **Limitaciones preexistentes**: la inversa de `RemoveNode` no restaura aristas incidentes; reabrir desde picker en la misma sesion lee el espejo Rust previo a los dispatch (bug de backend); el log de undo se pierde al recargar.
- **Evidencia**: spec task81 (2 passed, recorrido 100% UI con reload); regresion task67 (1 passed) y persistencia/picker de logica (8 passed). CI completo en PR #278.
- **Merge**: PR #278 squash (`98f6568`) en `origin/main`.
