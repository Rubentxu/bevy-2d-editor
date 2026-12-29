---
id: TASK-24
title: Mover un caso Logic/World libre de Bevy y medir blast radius
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:57Z'
labels:
  - area:rust
  - clase:enhancement
  - oleada:roadmap-v1
milestone: m-5
dependencies:
  - TASK-23
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H5.02
type: enhancement
ordinal: 24000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Un vertical semántico se puede ejecutar headless sin efectos colaterales.

## Evidencia real requerida
cargo test al crate puro, cargo check wasm32 y smoke logic/World UI según slice elegido.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-bevy/src/logic_validation.rs#validate_logic_graph

Clave de migración: H5.02 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Se selecciona un único caso por menor blast radius y tests existentes (p. ej. validate LogicGraph). *(Verificado: blast radius medido antes de mover — validate_logic_graph elegible (tipos puros del registry + graph_kernel); dispatch/evaluacion rechazado por radio enorme (bevy::Entity, thread_locals, bus); recipes se queda.)*
- [x] #2 No hay import bevy en lógica movida y API pública original conserva reexport temporal. *(Verificado: logic_registry.rs + logic_validation.rs nuevos en editor-model sin ninguna coincidencia bevy; editor-bevy re-exporta desde logic_evaluator/logic_validation y los llamantes no cambiaron.)*
- [x] #3 Una prueba de contrato demuestra que resultados antes/después son idénticos. *(Verificado: 7 tests de contrato byte a byte (JSON pretty) contra goldens pre-movimiento en editor-model headless y por el shim con registry de produccion; falsacion por mutacion de mensaje cycle -> rojo esperado, revertido.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-24)**: validate_logic_graph + tipos puros del registry (LogicNodeRegistry, PortValueType, PortSpec, NodeDescriptor, ParamSpec, trait NodeEvaluator) a editor-model; se quedan fuera las 12 implementaciones de evaluador, seeding, singleton OnceLock, store thread_local y dispatch (estado de runtime).
- **Residual declarado**: la data de descriptores queda duplicada entre el seeding de produccion y copias fieles en tests headless (4 tipos); candidato natural: builtin_descriptors() en el modelo consumido por el seeding.
- **Evidencia**: editor-model completo ok (27 tests logic_validation); editor-bevy lib 376 passed; logic_session_cycle 6 + logic_dispatch_dirty 4; wasm32 ok. Playwright NOT_RUN (movimiento puro byte-identico probado en Rust).
- **Merge**: PR #224 squash `0647e18` en `origin/main`; CI 12/12 pass.
