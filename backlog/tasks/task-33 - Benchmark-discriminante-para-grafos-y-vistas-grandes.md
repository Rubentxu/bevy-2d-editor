---
id: TASK-33
title: Benchmark discriminante para grafos y vistas grandes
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
  - TASK-6
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H7.01
type: task
ordinal: 33000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Se priorizan solo hot paths realmente costosos en corpus reproducible.

## Evidencia real requerida
Criterion/instrumentación equivalente y Playwright performance trace en browser real.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- docs/roadmaps/v1.0-stabilization.md#Performance

Clave de migración: H7.01 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Comparar GraphKernel topological/incoming/outgoing; jerarquía 10k; logic graph y tile level en dos variantes. *(Verificado: corpus sembrado en codigo — DAG V=2000/E=5916, jerarquia 10k + cadena 1k, tiles 100k con variante densa 1%; harness en `crates/editor-model/examples/task33_bench.rs` con 9 checks de equivalencia entre variantes PASS antes de medir.)*
- [x] #2 Se registran medidas reales de CPU; allocs; memoria y tiempos p50/p95 y método de medición en tarea. *(Verificado: tabla completa en `crates/editor-model/examples/task33_results.md` — kernel topo 166.4->0.71 ms (234x), jerarquia cadena 797->1.3 ms (615x), tiles KEEP; metodo: Instant + warmup + p50/p95 nearest-rank + GlobalAlloc propio; dos corridas concuerdan ~5%. Browser real: jerarquia 10k 98.8 vs 1.8 ms.)*
- [x] #3 La investigación puede cerrar KEEP_AS_IS si cambiar coste supera beneficio. *(Verificado: veredictos por ruta — kernel optimize-later (cachear adyacencia en el dialecto), jerarquia optimize-later (TASK-29 ya aterrizo el indice), validacion optimize-later via fix del kernel, tiles/serialize KEEP_AS_IS (dense reserva W*H*32 B y cambia formato persistido). Sin optimizaciones implementadas aqui.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-33)**: medicion sin optimizacion. Harness std-only (sin Criterion: no existe en el workspace y su dev-dependencia colisionaba con TASK-24 en paralelo). Cero cambios en src/ y Cargo.toml; solo ficheros nuevos en examples/.
- **Evidencia**: tabla arriba; cargo test --release -p editor-model 382 passed; probe de navegador real conservado como task33_browser_probe.mjs (mide el algoritmo en pagina, no el render React completo — declarado).
- **Desbloquea**: TASK-34 y TASK-35 (solo cuando el benchmark lo justifique: adyacencias GraphKernel y contratos GraphMut) y, junto a TASK-29, valida la entrada de TASK-36.
- **Merge**: PR #226 squash `5335543` en `origin/main`; CI 12/12 pass.
