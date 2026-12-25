---
id: TASK-422
title: Conformidad de persistencia y CAS
status: In Progress
assignee: []
created_date: '2026-12-25T17:37:21Z'
updated_date: '2026-12-25T18:19:12Z'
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
- [ ] #1 Filesystem, memoria y OPFS declaran y cumplen garantías aplicables de CAS y creación.
- [ ] #2 Pruebas de concurrencia y conflictos según contrato; OPFS en navegador real o bloqueo explícito sin PASS.
- [ ] #3 No degradar CAS nativo ni duplicar almacenamiento.
<!-- AC:END -->
