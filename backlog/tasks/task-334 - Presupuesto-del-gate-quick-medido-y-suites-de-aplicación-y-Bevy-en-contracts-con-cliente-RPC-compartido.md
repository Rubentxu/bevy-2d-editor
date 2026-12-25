---
id: TASK-334
title: >-
  Presupuesto del gate quick medido y suites de aplicación y Bevy en contracts
  con cliente RPC compartido
status: In Progress
assignee: []
created_date: '2026-12-24T19:29:04Z'
updated_date: '2026-12-25T02:47:24Z'
labels:
  - audit-2026-12-r2
  - testing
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
- [ ] #2 #2 Un único cliente RPC de test compartido con timeouts configurables; los 7 tests lentos bajan de 5 s cada uno o la causa de la espera queda documentada como inherente
- [ ] #3 #3 Tiempo de contracts medido antes y después con el mismo método y registrado en docs/testing/pyramid.md
<!-- AC:END -->
