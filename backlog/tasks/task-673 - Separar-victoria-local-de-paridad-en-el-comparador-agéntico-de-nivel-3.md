---
id: TASK-673
title: Separar victoria local de paridad en el comparador agéntico de nivel 3
status: Done
assignee: []
created_date: '2026-12-28T12:39:59Z'
updated_date: '2026-12-28T12:55:33Z'
labels:
  - comparadores
  - r25
  - r25-03
dependencies: []
priority: high
ordinal: 673000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-03 · scripts/comparar-nivel3-agentico.mjs:197-242 omite posición ausente y token diferente; el caso sintético conserva victoria y ninguna diferencia. Separar victoria local de paridad con el patrón.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El comparador separa victoria local de paridad con el patrón y exige token, posición finita y paso comparables en cada fila.
- [x] #2 Un campo ausente deja la paridad incompleta y un token distinto identifica su índice; se conserva la tolerancia comprobando posiciones dentro y fuera de ella.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
parityCheck separado de victoryCheck: paridad complete/incomplete (campo ausente = no demostrada, nombra campo/índice/motivo) /divergent (valores con índice); PASS exige victoria local y paridad complete. Evidencia: --self-test 13/13 con casos de sonda (posición ausente, NaN, token cambiado, tolerancia dentro/fuera) y corrida real reverificada por el supervisor con --skip-build --skip-667: verdict PASS, tres rutas victory_accredited=true. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
