---
id: TASK-480
title: Revalidar la exclusión de la prueba de exportación Rust
status: In Progress
assignee: []
created_date: '2026-12-26T09:50:23Z'
updated_date: '2026-12-26T10:55:05Z'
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
- [ ] #1 Descubrir y ejecutar todos los casos del fichero con WASM real y registrar revisión, recuento y errores de consola
- [ ] #2 Conservar ScenePlugin y las aserciones de consola. Si falla, precisar la causa vigente sin ignorar errores del puente
- [ ] #3 Si pasa, retirar la excepción, incluir en Full y verificar descubrimiento e inventario. Si no pasa, dejar el criterio pendiente y vincular el fallo
<!-- AC:END -->
