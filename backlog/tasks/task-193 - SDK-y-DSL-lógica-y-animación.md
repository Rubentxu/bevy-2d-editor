---
id: TASK-193
title: 'SDK y DSL: lógica y animación'
status: Done
assignee: []
created_date: '2026-12-23T17:10:55Z'
updated_date: '2026-12-25T09:19:26Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-191
priority: high
type: task
ordinal: 193000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Exponer grafos, sensores, actuadores, clips, marcadores y transiciones mediante SDK y CLI; DSL como composición de primitivas.

Anclajes: frontend/src/sdk; crates/editor-protocol/src/capabilities.rs.

Sucesora propuesta de TASK-174 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: frontend/src/sdk; crates/editor-protocol/src/capabilities.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B07 de bevy2d-agent-first-r2.zip (proposals/B07.md, intake.json). La clave B07 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear y modificar grafo y animación reales; validar undo, errores y persistencia; ningún parser ni motor paralelo.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Logica y animacion reales via servicio+CLI+SDK sin parser ni motor paralelo: grafos logic_graphs/*.logic.json mutados con logic_operation_log::apply del modelo (create/open/list, catalogo de 15 node-types builtin espejo de seed_builtin_evaluators, add/remove node, set-field, connect con validate_logic_graph (tipos/ciclos), disconnect, validate, apply Batch atomico, bind/unbind editor.LogicBinding) y animacion sobre extension_data.animation_clips (clip upsert/remove/rename/list, markers add/remove, Sprite2D.clip assign) con validacion del modelo; DSL = builders tipados que componen primitivas. Errores por operacion con codigos B05 probados en Rust y SDK (26 asserts node). Undo ejercido por inversas del modelo (cada mutacion devuelve inverse; replay restaura la MISMA revision SHA-256 byte a byte en Rust y node) con limite declarado: no es el undo de sesion GUI (vive en editor-bevy, no alcanzable desde el servicio nativo) y RemoveNode no restaura aristas (limitacion del modelo, orden correcto documentado). Excepciones en pasaporte: transiciones de clip no representadas en el modelo (solo CSS frontend; cambio runtime via actuator.set_animation), sin MCP/WebMCP/CodeMode aun (B09), LogicApi de trait sigue not-implemented. Evidencia: logic_animation_cli PASS 2/2 reejecutado por el supervisor con bld; editor-application/editor-protocol completos, tsc SDK y golden regenerado (+20 entradas logic.*/anim.*, 96->capacidades con matriz sin huecos) del worker. Commit 5f4b19f en main local, sin push.
<!-- SECTION:FINAL_SUMMARY:END -->
