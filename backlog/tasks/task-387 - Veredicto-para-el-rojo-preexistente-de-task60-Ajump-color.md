---
id: TASK-387
title: Veredicto para el rojo preexistente de task60 (A@jump color)
status: Done
assignee: []
created_date: '2026-12-25T04:29:22Z'
updated_date: '2026-12-25T09:19:56Z'
labels:
  - testing
  - area:testing
  - clase:task
  - oleada:post-audit
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 387000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Detectado por TASK-340 al correr las rutas afectadas: frontend/tests/task60*.spec.ts falla en la asercion A@jump color (null), y reproduce identico sobre HEAD limpio sin los cambios de 340 (verificado por el worker con stash). Hay que determinar la verdad: o el comportamiento del producto cambio y el spec codifica un contrato viejo (actualizar spec con evidencia del componente real), o es un bug real de producto en el color de la accion A@jump (arreglar producto). Sin maquillaje: el veredicto queda en el spec/producto segun la evidencia, y la ruta_ofuscada afectada vuelve a verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 task60 en verde por la causa raiz correcta (spec alineado con evidencia o bug de producto corregido)
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Veredicto spec rancio por dos causas (reverificado 1 passed por supervision): pin de viewport 1600x1000 perdido al correr en lane 1280x720 y fixture sin suelo (gravedad TASK-147 documentada: sin floors la entidad cae hasta parar Play). Producto correcto; predicados intactos, sin relajacion
<!-- SECTION:FINAL_SUMMARY:END -->
