---
id: TASK-426
title: Confirmación de guardado y durabilidad explícitas
status: Done
assignee: []
created_date: '2026-12-25T17:37:52Z'
updated_date: '2026-12-25T18:41:05Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:store
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: high
type: task
ordinal: 426000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El resultado tras confirmar una escritura puede ser incierto; directorios nuevos tienen limitaciones documentadas. Caracterizar resultados y reconciliación; conservar garantías y medir coste de guardado.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Persistencia
Referencias: crates/editor-application/src/adapters/filesystem.rs, crates/editor-model/src/ports.rs
Antecedentes: TASK-417, TASK-416
Verificación: Integración focal y contrato de guardado
Sucesora residual de TASK-417, TASK-416 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Distinguir conflicto, fallo sin cambios, confirmación y resultado incierto cuando corresponda.
- [x] #2 Consumidores reconcilian revisión y dirty sin reintentos ciegos; pruebas de fallos controlados.
- [x] #3 Documentar límites reales por adaptador y medir coste; no sincronizar por frame.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: task426 3/3 y project_store_contract 7/7 sobre 03c1084. Taxonomia por adaptador documentada en el puerto; StoreError::UncertainCommit + reconciliacion por relectura (Landed/NotLanded) cableada en save/create/mutate/assets/logic/rig sin reintentos ciegos; el test fija que un reintento ciego tras incierto aterrizado choca con revision_conflict. Sync solo en guardados explicitos (bench TASK-417 reutilizado). wasm32/navegador y power-loss real NOT_RUN declarados.
<!-- SECTION:FINAL_SUMMARY:END -->
