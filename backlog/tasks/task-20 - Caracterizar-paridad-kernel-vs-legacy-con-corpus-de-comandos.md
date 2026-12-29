---
id: TASK-20
title: Caracterizar paridad kernel vs legacy con corpus de comandos
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:54Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-4
dependencies:
  - TASK-4
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H4.01
type: task
ordinal: 20000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Se conoce exactamente qué comandos faltan antes de quitar dual-dispatch.

## Evidencia real requerida
Tests Rust de equivalencia con fixtures reales y operación fallida.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-bevy/src/lib.rs#DISPATCH_VIA_KERNEL

Clave de migración: H4.01 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Corpus ejecuta create/rename/reparent/batch/undo/redo/invalid command en ambas rutas. *(Verificado: `crates/editor-bevy/tests/kernel_legacy_parity.rs` 11 tests — create/rename/reparent/batch valido e invalido/undo/redo/invalid contra primitiva legacy y applier del kernel, mas asset rename/invalido en la costura del kernel. La ruta legacy de despacho era inalcanzable: cero lectores del flag y cero llamantes del setter en todo el arbol.)*
- [x] #2 Snapshots; logs y errores tienen diferencias clasificadas y regresiones en tests. *(Verificado: equivalentes en snapshots/inversos/log (salvo change_id); divergencias declaradas y pineadas — partial_apply vs todo-o-nada (TASK-4/ADR-0032), kind de error CommandError vs KernelError::Preflight, change_id None vs Some (ADR-0040), prefijo `kernel apply failed:`. Sin mutacion en invalido en ambas rutas. Falsacion con mutacion solo-kernel rompio el corpus; mutacion en la primitiva compartida no (documentado).)*
- [x] #3 No se elimina legacy sin prueba de equivalencia o adaptación explícita. *(Verificado: eliminado el toggle DISPATCH_VIA_KERNEL + setter + feature solo tras probar inalcanzabilidad (grep en crates/frontend/tools + las tres costuras ya eran kernel-only desde v0.91 PR5); las primitivas compartidas permanecen porque los appliers delegan en ellas. Inventario: entrada a retired (23 declaraciones).)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-20)**: la ruta legacy de despacho estaba muerta (flag sin lectores, setter sin llamantes, feature solo sembraba el static). Se elimino el toggle completo con prueba de inalcanzabilidad; queda una sola politica de despacho (kernel) sobre primitivas compartidas (`processor::apply` y hermanos, `scene_session::apply_command` en `apply_envelope_internal`).
- **Corpus**: 11 tests de equivalencia legacy-primitiva vs kernel-applier con snapshots, inversos, log y errores clasificados (4 divergencias DIVERGENT-DECLARED con referencia ADR/tarea, ninguna oculta).
- **Evidencia**: corpus 11/11; crate completo exit 0; `--no-default-features` y wasm32 ok; archcheck-globals 23/23. NOT_RUN: frontend/E2E y build wasm-pack (check wasm32 cubre compilacion; cero llamantes frontend por grep).
- **Residual**: el paso 5 de ADR-0059 ya no esta bloqueado por paridad; inlinear las primitivas en los appliers seria una tarea opcional separada.
- **Merge**: PR #220 squash `1c64807` en `origin/main`; CI 12/12 pass.
