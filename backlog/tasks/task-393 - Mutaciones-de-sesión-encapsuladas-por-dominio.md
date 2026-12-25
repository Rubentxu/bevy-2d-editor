---
id: TASK-393
title: Mutaciones de sesión encapsuladas por dominio
status: Done
assignee: []
created_date: '2026-12-25T11:00:25Z'
updated_date: '2026-12-25T11:45:19Z'
labels:
  - deuda-tecnica
  - consolidacion-r4
  - area:editor
  - clase:task
  - oleada:consolidacion-tecnica
dependencies: []
priority: medium
type: task
ordinal: 393000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
session.rs:409-736 conserva accesores mutables; migrar consumidores de un dominio por incremento.
Ámbito: crates/editor-application/src/session.rs; session/
Referencias: TASK-282, TASK-339, TASK-344
Verificación: tests del dominio y archcheck
Sucesora residual de TASK-282, TASK-339, TASK-344 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mutaciones del dominio elegido pasan por operaciones semánticas que preservan límites e invalidación.
- [ ] #2 Eliminar accesores residuales solo sin consumidores; compatibilidad pública preservada o migrada explícitamente.
- [x] #3 Pruebas de aislamiento de sesiones y regresión del dominio pasan.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: session 14/14 y world_state_contract 5/5 sobre a4778ae; 16 accesores scene retirados (grep 0), mutaciones por SceneSessionPort con create-on-write/invalidacion preservadas. Condicion: quedan accesores mutables inherent de asset/logic/runtime y pending_change_sets_mut (consumido por editor-wasm) -> sucesora por dominios.
<!-- SECTION:FINAL_SUMMARY:END -->
