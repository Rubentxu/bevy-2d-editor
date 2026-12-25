---
id: TASK-36
title: Virtualizar jerarquía únicamente si supera presupuesto de interacción
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:55Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-7
dependencies:
  - TASK-29
  - TASK-33
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H7.04
type: task
ordinal: 36000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
El usuario conserva selección, foco y scroll fluidos en 10k entidades.

## Evidencia real requerida
Playwright real en 10k entidades con CPU throttling controlado, keyboard navigation y screenshot diff.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/components/HierarchyPanel.tsx#HierarchyPanel

Clave de migración: H7.04 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Si H6.05 no cumple el presupuesto medido se virtualizan filas visibles manteniendo semántica de árbol. *(Verificado: presupuesto definido antes de medir (<=100 ms p50 a 4x throttle); antes seleccion p50 3.773 ms (38x) -> virtualizado sobre 250 filas visibles con viewport+overscan; despues seleccion 41 ms, DOM 154 nodos/37 filas. Orden/depthById/busqueda intactos.)*
- [x] #2 Recorrer el árbol con teclado conserva foco aunque se desmonten filas. *(Verificado: ArrowDown x70 cruzando el borde de ventana a 10k bajo throttle — activeElement, .selected y geometria en viewport asertados; roving tabindex en ambas rutas.)*
- [x] #3 Se comparan consumo y latencia antes/después; rechazando cambios sin beneficio. *(Verificado: tabla antes/despues en `frontend/tests/task36-virtualization-results.md` — mount 3843->97 ms, heap +27.1->+4.6 MB, scroll 24->47 ms a 4x dentro de presupuesto como tradeoff aceptado.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-36)**: VIRTUALIZAR medido, no asumido. Umbral 250 filas visibles derivado del coste por fila medido (0.38 ms); la ruta legada queda intacta por debajo. Altura del panel capada al ancestro scrolleable real (sin ello el windowing nunca enganchaba en el dock real).
- **Evidencia**: gate dedicado 4/4 pass; regresion domain acotada 24 pass (2 fallos preexistentes reproducidos sobre la base via stash); tsc/eslint/prettier/build:check limpios. NOT_RUN: diff de pixeles antes/despues (aserciones DOM + captura inspeccionada en su lugar); cohorte @full completa.
- **Residuales**: filas con botones corren mas altas que la fila plana medida (deriva leve de spacers); targets de drag solo en filas montadas; roles semanticos de arbol = alcance de TASK-30.
- **Cableado CI (supervisor)**: paso dedicado con config propia (puerto 5219) en el job playwright-smoke; esta PR ademas restaura el cableado bsn-roundtrip (TASK-37) al paso domain, perdido en su squash.
- **Merge**: PR #235 squash en `origin/main`; CI 12/12 pass.
