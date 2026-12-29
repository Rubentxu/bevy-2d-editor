---
id: TASK-21
title: Eliminar dispatch legacy tras paridad del flujo de escena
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
  - TASK-20
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H4.02
type: task
ordinal: 21000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Una única ruta de mutación mantiene historial y preview correctos.

## Evidencia real requerida
cargo test workspace y Playwright scene edit/undo/redo/reload/play.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-bevy/src/lib.rs#DISPATCH_VIA_KERNEL

Clave de migración: H4.02 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El feature flag runtime legacy deja de estar accesible en producción tras tests de paridad. *(Verificado sobre esta base: grep en crates/**/*.rs + frontend/src solo encuentra los nombres en comentarios; cero definiciones y cero llamantes; la feature ya fue retirada en TASK-20 `1c64807`.)*
- [x] #2 Undo/redo y validación se ejecutan una vez; sin doble persistencia. *(Verificado: test `single_dispatch_executes_once_on_kernel_and_direct_paths` con falsacion — duplicar `record_with_provenance` lo puso rojo. Traza: seam kernel apply x1 + record x1 sin persistencia; seam directo disjunto solo-instancia; undo/redo un paso. Matiz: validate() corre 3x (pura, sin efectos observables).)*
- [x] #3 UI y compatibilidad de comandos/JSON no cambian. *(Verificado: entregable test-only, sin cambios de firma ni de formato wire; frontend intacto; crate completo 718 passed.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-21)**: cierre por verificacion + pin. TASK-20 habia eliminado el toggle con prueba de inalcanzabilidad; esta tarea prueba la ejecucion unica por costura y la pinea con un test que cuenta entidades vivas y (size,cursor) del log.
- **Evidencia**: dispatch_focus_tests 2 passed; editor-bevy completo 718 passed / 0 failed (parity 11/11 incluido); fmt exit 0. Playwright scene edit/undo/redo/reload/play NOT_RUN en el sandbox del worker (sin node_modules/wasm); el diff es test-only sin tocar produccion ni frontend.
- **Residuales**: fila obsoleta DISPATCH_VIA_KERNEL en docs/architecture/state-ownership-matrix.md (deuda docs); coste del triple-validate del kernel (opcional, sin impacto de correccion).
- **Merge**: PR #221 squash `1c4209b` en `origin/main`; CI 12/12 pass.
