---
id: TASK-422
title: Conformidad de persistencia y CAS
status: Done
assignee: []
created_date: '2026-12-25T17:37:21Z'
updated_date: '2026-12-25T18:27:17Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:store
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: high
type: task
ordinal: 422000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
ProjectStore tiene defaults check-then-write; garantías dependen del adaptador. Caracterizar garantías reales y compartir suite de conformidad, sin prometer concurrencia no soportada.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Persistencia
Referencias: crates/editor-model/src/ports.rs, crates/editor-storage-web, crates/editor-application/src/adapters/filesystem.rs
Antecedentes: TASK-416, TASK-417
Verificación: Suite común y navegador focal
Sucesora residual de TASK-416, TASK-417 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Filesystem, memoria y OPFS declaran y cumplen garantías aplicables de CAS y creación.
- [x] #2 Pruebas de concurrencia y conflictos según contrato; OPFS en navegador real o bloqueo explícito sin PASS.
- [x] #3 No degradar CAS nativo ni duplicar almacenamiento.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: task422 4/4 (suite project_store_contract completa en verde) sobre 6f56437. Garantias declaradas y cumplidas por adaptador: filesystem inter-proceso con flock+durable; memorias por instancia con lock; OPFS una instancia (no entre pestanas; durable tras flush); default solo secuencial. Hallazgo corregido: memory_bridge/OPFS usaban el default check-then-write y ahora sobrescriben con lock. OPFS en navegador real NOT_RUN explicito: no existe superficie wasm CAS (desbloqueo: export wasm nuevo, fuera de alcance); evidencia nativa sobre el mismo nucleo wasm32.
<!-- SECTION:FINAL_SUMMARY:END -->
