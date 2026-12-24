---
id: TASK-298
title: Cablear selection.mjs en contracts como planificador o marcarlo experimental
status: In Progress
assignee: []
created_date: '2026-12-24T15:46:26Z'
updated_date: '2026-12-24T17:35:30Z'
labels:
  - audit-2026-12
  - testing
dependencies: []
references:
  - docs/audit-2026-12-testing.md
priority: low
ordinal: 298000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo BAJA H9: tools/pipeline-inventory/selection.mjs (selección por impacto documentada en docs/testing/pyramid.md) no la referencia ningún pipeline ni el justfile (grep exit 1); es infraestructura muerta a efectos de gate, aunque sus tests pasan (inventory.test.mjs 9/11). Cablearla en contracts como planificador que imprime el plan (no ejecuta: seguro) o marcarla experimental en cabecera si se decide no usarla.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 selection.mjs tiene wiring declarado en contracts (imprime plan sin ejecutar) o cabecera experimental explícita
- [ ] #2 Si se cablea, su salida en CI no altera el veredicto del gate (solo informa)
<!-- AC:END -->
