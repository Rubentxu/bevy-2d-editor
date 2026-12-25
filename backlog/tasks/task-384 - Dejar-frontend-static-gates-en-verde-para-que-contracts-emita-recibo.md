---
id: TASK-384
title: Dejar frontend-static-gates en verde para que contracts emita recibo
status: Done
assignee: []
created_date: '2026-12-25T00:53:51Z'
updated_date: '2026-12-25T09:19:55Z'
labels:
  - testing
  - area:testing
  - clase:task
  - oleada:post-audit
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 384000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-326 (AC4 happy path NOT_RUN). El stage record-contracts-receipt no puede emitir target/pipeline-receipts/contracts.json porque frontend-static-gates sale rojo en prettier --check (25 ficheros en la corrida de TASK-326; deuda de formato preexistente, no de los cambios de 326). Hay que dejar el gate estatico de frontend en verde: aplicar el formato del repo (prettier --write sobre los ficheros que marca su propio check, sin cambios semanticos) y verificar que el stage pasa; despues, una corrida de contracts que llegue al final y emita el recibo, cerrando el camino feliz de scripts/backlog-close.mjs (dry-run con ambos recibos validos para HEAD+arbol). Si otro stage rojo ajeno al formato bloquea la emision (p. ej. timeouts bajo carga de differential_contract), registralo con su corrida y no lo maquilles.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 frontend-static-gates en verde (prettier --check sin ficheros marcados)
- [x] #2 contracts emite target/pipeline-receipts/contracts.json y backlog-close --dry-run valida ambos recibos
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 4f482177fb9f tree 2afe6b1e1f6e (dry-run OK verificado por supervision); prettier 25 ficheros cero semantica; contracts emitio recibo tras frontend-static-gates verde
<!-- SECTION:FINAL_SUMMARY:END -->
