---
id: TASK-35
title: Revisar contratos GraphMut para eliminar endpoints duplicados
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
  - docs/roadmaps/v1.0-stabilization.md#B2D-H7.03
type: task
ordinal: 35000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
No puede almacenarse una arista cuya topología contradiga su payload.

## Evidencia real requerida
Rust contract tests con ambos dialectos y fixtures JSON.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-model/src/graph_kernel.rs#GraphMut

Clave de migración: H7.03 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Prueba construye arista con src/dst discordantes y debe rechazarla. *(Verificado: `crates/editor-model/tests/graph_mut_contracts.rs` — RED previo 5 FAILED (`got Ok(EdgeIndex(0))`); post-fix 5 rechazos EndpointMismatch con cero aristas almacenadas en logic/scene/world, 3 controles concordantes aceptados.)*
- [x] #2 Solo se segregan traits por capability si evita errores reales de dialectos; sin degradar ergonomía. *(Verificado: sin segregacion ni cambio de firma — el defecto era validacion ausente (args validados y descartados; topologia reconstruida desde el payload), no forma del trait; ~25 call-sites ya consistentes.)*
- [x] #3 Verificar compatibilidad de serialización de LogicGraph y SceneAsset. *(Verificado: sin tipos serde tocados; 2 tests nuevos de round-trip byte-estable (LogicGraphAsset, SceneAssetDocument con Custom) verdes mas la suite existente.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-35)**: rechazar, no normalizar. Cada add_edge Mut compara los endpoints del payload contra los nodos en src/dst por id (duplicados correctos) y devuelve EndpointMismatch sin importar strictness(); Scene ademas rechaza payloads no-Child.
- **Evidencia**: RED 5 failed -> GREEN 10/10 nuevos; editor-model 399 lib verdes; logic_session_cycle 6; wasm32 ok; falsacion con mutacion del chequeo de Logic. Bench sin regresion (topo precomputed 0.706 ms vs 0.71 de TASK-34).
- **Residuales**: update_edge reemplaza payloads sin strictness (follow-up); inconsistencia edge_count Child vs edge() crudo en Scene Mut (preexistente, intacta).
- **Merge**: PR #231 squash `8c9bf3f` en `origin/main`; CI 12/12 pass.
