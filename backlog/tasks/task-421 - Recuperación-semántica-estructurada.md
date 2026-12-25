---
id: TASK-421
title: Recuperación semántica estructurada
status: Done
assignee: []
created_date: '2026-12-25T17:37:13Z'
updated_date: '2026-12-25T18:19:11Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:history
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: high
type: task
ordinal: 421000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
RECOVERY REQUIRED se interpreta como texto dentro de ApplyFailed. Representar recuperación con tipos existentes o mínimo tipo nuevo; adaptar mensajes en frontera.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Transacciones
Referencias: crates/editor-model/src/pending_change_set.rs, crates/editor-application/src/changeset_service.rs
Antecedentes: TASK-408, TASK-418
Verificación: Contratos de error y pruebas puras
Sucesora residual de TASK-408, TASK-418 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
Verificado al integrar: RECOVERY REQUIRED viaja como texto dentro de ApplyFailed en pending_change_set.rs.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Consumidores distinguen recuperación necesaria y recursos afectados sin interpretar texto.
- [x] #2 Preservar códigos y mensajes públicos compatibles; verificar serialización y paridad.
- [x] #3 Pruebas de fallos controlados preservan estado y diagnóstico.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: wire_contract 1/1 y changeset 11+7 sobre 63f7b54. ProposalError::RecoveryRequired tipado (index/message/cause/divergent + accesores) en los 3 sitios; codigo wire apply_failed y mensaje publico verbatim intactos; error_object aditivo con recovery_required/divergent_resources y parser TS equivalente. Nadie decide por texto en produccion. GUI real en navegador NOT_RUN declarado (proofs node sobre JSON wire real).
<!-- SECTION:FINAL_SUMMARY:END -->
