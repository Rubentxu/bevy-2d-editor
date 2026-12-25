---
id: TASK-43
title: Validar presupuesto de uso con corpus real antes de declarar v1
status: Done
assignee: []
created_date: '2026-11-11T20:13:00Z'
updated_date: '2026-12-25T09:18:58Z'
labels:
  - area:rust
  - clase:feature
  - oleada:roadmap-v1
milestone: m-9
dependencies:
  - TASK-6
  - TASK-41
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H9.03
type: feature
ordinal: 43000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Performance, recuperación y operaciones repetidas cumplen límites observados o se renegocian explícitamente.

## Evidencia real requerida
Browser production trace + cargo benchmarks y cold/warm reload con OPFS.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- docs/roadmaps/v1.0-stabilization.md#Performance

Clave de migración: H9.03 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Se compara startup/hydrate; 10k entities; level tile y graph de prueba con baseline H0.06. *(Verificado: reconciliacion H0.06 = TASK-6 sin objetivos numericos, entidades cap 2000, sin corpus tile; medidas produccion x2 — startup establecido 1056 ms, 10k save 1187 ms/reopen 1139 ms count 10000, topo 3.7 ms post-CSR.)*
- [x] #2 Se registra p95/fallos/entorno y regresiones sin inventar objetivos numéricos antes de medir. *(Verificado: tabla completa en crates/editor-model/examples/task43_results.md — p50/p95, fallos, entorno Chromium 151/Xeon, metodo; nada regresado mas alla de ruido entre maquinas.)*
- [x] #3 Si una métrica falla se abre un slice correctivo que aporte valor; sin convertir aprobación documental en bloqueo. *(Verificado: unico FAIL = corpus tile que nunca pinta (paint_tile falla por cache/layers vacios) -> slice correctivo TASK-43-S1 propuesto con causa y sospecha de coste (serializa el doc por paint). Hallazgo H0.06 de save platformer ya no reproduce: 5779->~830 ms.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-43)**: validacion por medicion, sin optimizaciones. Harness nuevo con config dedicada (sin colision con worktrees paralelos); solo ficheros nuevos, cero diffs en tracked.
- **Evidencia**: spec navegador 32/32 (x2 devserver + x2 produccion); bench TASK-33 x2 checksums PASS. NOT_RUN: replicas G6 exactas, coste de pintado tile exitoso (= el slice S1), render React 10k completo (suelo algoritmico medido), perfiles throttled/movil.
- **Slice correctivo propuesto TASK-43-S1**: corpus tile con un LevelLayer real + tarifar la serializacion completa por paint en wasm_tile.rs.
- **Merge**: PR #234 squash en `origin/main`; CI 12/12 pass.
