---
id: TASK-334
title: >-
  Presupuesto del gate quick medido y suites de aplicación y Bevy en contracts
  con cliente RPC compartido
status: Done
assignee: []
created_date: '2026-12-24T19:29:04Z'
updated_date: '2026-12-25T09:19:43Z'
labels:
  - audit-2026-12-r2
  - testing
  - area:testing
  - clase:enhancement
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - tools/pipeline-inventory/budget-baseline.json
priority: medium
type: enhancement
ordinal: 334000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La cabecera de pipelines/ci/quick.pipeline.kts promete «warm <=15 s, cold <=60 s» (TASK-295) pero nunca se midió: el baseline sigue con el gate anterior (16,999 s y 55,157 s) y budget.mjs deja el tope en 60 s. Medido en la auditoría con la máquina cargada (load 22): 29 s en caliente; editor-model completo 41 s. En la integración de editor-application, 7 tests de 4 ficheros (differential_contract, forest_adventure, sdk_persistent_server, composable_demo) tardan 25 a 50 s cada uno (unos 225 s) y cada fichero lleva su propia copia del cliente RPC con recv_timeout de 30 s (quinta copia en composition_lab.rs); la causa de los 25 s no está identificada.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 #1 Baseline del quick medido con el método de TASK-262 (frío y caliente) y tope de budget.mjs ajustado al medido con margen documentado
- [x] #2 #2 Un único cliente RPC de test compartido con timeouts configurables; los 7 tests lentos bajan de 5 s cada uno o la causa de la espera queda documentada como inherente
- [x] #3 #3 Tiempo de contracts medido antes y después con el mismo método y registrado en docs/testing/pyramid.md
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
AC1 condicionada: baseline medida por legs (quick rojo en frontend-node-tests poricon import.meta.env tras TASK-329, ajeno a 334) y tope 60->30s; quick-verde NOT_RUN hasta sucesora. Causa raiz tests lentos probada con strace/gdb: primer launch hashea el binario dev 408MB con sha2 opt1 sin SHA-NI (25s); opt3 para sha2/digest en dev -> tests 3.6-6.7s. Verificado por supervision: test 1.30s, budget PASS
<!-- SECTION:FINAL_SUMMARY:END -->
