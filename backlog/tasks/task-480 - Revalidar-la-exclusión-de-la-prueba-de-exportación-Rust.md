---
id: TASK-480
title: Revalidar la exclusión de la prueba de exportación Rust
status: Done
assignee: []
created_date: '2026-12-26T09:50:23Z'
updated_date: '2026-12-26T11:02:43Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:testing
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 480000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-L · TASK-126, TASK-367. code-export.spec.ts y KNOWN_EXCLUDED. El antiguo diagnóstico de grafo vacío ya se trata aparte. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado L y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Descubrir y ejecutar todos los casos del fichero con WASM real y registrar revisión, recuento y errores de consola
- [x] #2 Conservar ScenePlugin y las aserciones de consola. Si falla, precisar la causa vigente sin ignorar errores del puente
- [x] #3 Si pasa, retirar la excepción, incluir en Full y verificar descubrimiento e inventario. Si no pasa, dejar el criterio pendiente y vincular el fallo
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: KNOWN_EXCLUDED vaciado en spec-coverage.mjs y code-export cableado a Full sobre def0543 (worker: 3/3 casos con WASM reconstruido, cero errores de consola, ScenePlugin y aserciones intactas). La causa TASK-126 la resolvio TASK-367. El trio de inventario sigue rojo solo por huerfanas concurrentes de esta oleada (sucesora al final, patron TASK-468); frase obsoleta en docs/testing/pyramid.md anotada alli.
<!-- SECTION:FINAL_SUMMARY:END -->
