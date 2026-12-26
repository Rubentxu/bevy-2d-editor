---
id: TASK-479
title: Delimitar los comandos válidos dentro de un lote
status: Done
assignee: []
created_date: '2026-12-26T09:50:15Z'
updated_date: '2026-12-26T10:55:03Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:rust
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 479000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-K · TASK-4, TASK-375. processor.rs y transaction_bridge.rs. Caracterización inicial de operaciones con recursos. No propagar un almacén a la simulación. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado K y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Contrastar operación suelta y agrupada para edición local, reemplazo con cuerpo y escritura de galería con almacén de prueba
- [x] #2 Una simulación y un lote rechazado producen cero escrituras externas. Documentar combinaciones aceptadas y rechazo temprano para las demás
- [x] #3 Mantener inversa, recuperación y causas tipadas de operaciones soportadas. Si la frontera actual es intencionada fijarla mediante pruebas
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: batch_boundary 8 passed sobre 868141c. Dos divergencias reales confirmadas en rojo por el worker: la simulacion del kernel escribia el fichero de galeria en el almacen real (1 escritura) y el lote perdia el cuerpo de reemplazo. Frontera fijada: galeria en Batch rechazada temprano tipado con cero escrituras, el almacen nunca baja a los hijos, simulacion del kernel contra almacen desechable. partial_apply y wasm32 no verificados: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
