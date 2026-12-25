---
id: TASK-34
title: Ajustar adyacencias de GraphKernel solo cuando el benchmark lo justifique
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
  - TASK-33
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H7.02
type: task
ordinal: 34000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Grafos grandes evitan escanear todas las aristas por nodo si es el cuello de botella.

## Evidencia real requerida
Tests de graph traversal + microbench medido y comparación IR del grafo real.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-model/src/graph_kernel.rs#Graph

Clave de migración: H7.02 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Bench antes/después muestra mejora neta y documenta coste de memoria adicional. *(Verificado: harness TASK-33 release — topo 168.40->3.68 ms, in+out 168.23->2.30-3.65 ms, validacion 162.77->4.75-7.09 ms, descendants 82.31->3.66-5.21 ms; memoria +134.328 B por dialecto logic en el corpus (formula documentada).)*
- [x] #2 Orden determinista; edge payload y tests de invariante se preservan. *(Verificado: golden pre-cambio reproducido byte-identico (topo/descendants/ancestors/roots/in-out, dangling y duplicados); 8 tests golden + invalidacion Mut; falsacion invirtiendo el llenado CSR -> 5 tests en rojo; checksums del harness sin cambio.)*
- [x] #3 Si no existe mejora significativa; se cierra como KEEP_AS_IS sin refactor. *(N/A por mejora reproducida: la base re-medida coincidio con TASK-33 (topo 168.4 ms) y la mejora neta es de dos ordenes de magnitud.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-34)**: CSR de adyacencia compartido construido en construccion (dialecto RO: el borrow prohibe mutar) o reconstruido en los call-sites de mutacion existentes (Mut). Llenado en orden ascendente de edge = orden de bucket identico al scan viejo, incluidos dangling y duplicados. Fixes declarados de TASK-33 dentro de la ruta: sin clon de NodeId por llamada, BFS con Vec<bool>.
- **Residual preexistente (no cambiado)**: ids duplicados hacen que topological_sort decremente in-degree por bucket duplicado (panic debug / wrap release); documentado en el test golden de world.
- **Evidencia**: editor-model 399 lib + integracion verdes (12 tests nuevos); bench antes/despues arriba; wasm32 check ok. NOT_RUN: suite nativa de editor-bevy (solo compile wasm32); UAT navegador.
- **Merge**: PR #229 squash `0d1a6b7` en `origin/main`; CI 12/12 pass.
