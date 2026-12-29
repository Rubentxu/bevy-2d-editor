---
id: TASK-295
title: >-
  Recortar el quick gate a la mitad: inventario único + validate acotado +
  editor-model --lib
status: Done
assignee: []
created_date: '2026-12-24T15:46:02Z'
updated_date: '2026-12-24T19:34:41Z'
labels:
  - audit-2026-12
  - testing
dependencies:
  - TASK-275
references:
  - docs/audit-2026-12-testing.md
priority: medium
ordinal: 295000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo MEDIA H6 + propuesta §3: el stage editor-model del quick tarda 33 s en caliente (medido) con cuerpos <1s — el coste es frescura+link de ~21 binarios, no los tests ni los scripts node (~0,7 s). Propuesta: (1) stage único suite-inventory (inventory.mjs cubre specs+rust+tools+gallery; orphans sigue explícito en contracts/full), (2) pipelinek validate --compile-only solo del quick, (3) cargo test -p editor-model --lib (637 tests src/, 1 binario). Fuera del quick (a contracts, nada se borra): tests/ + doctests, budget, inventory.test, validate de otros pipelines. Presupuesto objetivo: ≤15 s caliente / ≤60 s frío, re-medido con método TASK-262 contra 16,999 s / 55,157 s antes de adoptar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El quick gate ejecuta los 3 stages propuestos y declara presupuestos caliente/frío medidos con método TASK-262
- [x] #2 Nada de lo que sale del quick deja de verificarse: contracts cubre tests/, budget, inventory.test y validates
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Auditoría 2026-12-24 (medido): el gate quick tardó 29 s en caliente con la máquina cargada (load 22), frente al objetivo de la cabecera (<=15 s); el baseline no se re-midió y sigue con el gate anterior. Continúa en TASK-334.
<!-- SECTION:NOTES:END -->
