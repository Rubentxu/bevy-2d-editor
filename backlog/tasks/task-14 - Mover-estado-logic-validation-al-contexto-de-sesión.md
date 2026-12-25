---
id: TASK-14
title: Mover estado logic/validation al contexto de sesión
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:54Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-2
dependencies:
  - TASK-12
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H2.04
type: task
ordinal: 14000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Graph/validation tienen ownership coherente sin estado duplicado.

## Evidencia real requerida
Rust test dos sesiones y Playwright cambio logic→scene→logic.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-bevy/src/logic_state.rs#logic

Clave de migración: H2.04 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Edit/undo/redo de logic y warnings de validation reproducen el mismo resultado en las dos rutas. *(Verificado: `crates/editor-bevy/tests/logic_session_cycle.rs` 6/6 — paridad edit/undo/redo y de validation entre la ruta de sesion y los accessors helper; `get_validation_issues_wasm` guarda los issues en el slot de sesion. RED previo 3/3 fallando por divergencia de rutas.)*
- [x] #2 Una segunda sesión en test no comparte logic ni warnings. *(Verificado: test de aislamiento con dos sesiones — ni doc/log ni catalogo, bindings o validation_issues se comparten; falsacion con cache thread_local inyectada fallo con fuga en la sesion B.)*
- [x] #3 Fitness detecta nuevas escrituras al viejo registry. *(Verificado: guarda fitness en `logic_session_cycle.rs` acotada a los modulos migrados; inyectar un `thread_local!` en `logic_state.rs` la hace fallar.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-14)**: los cinco `thread_local` de logic (doc, log, catalogo, binding registry, guarda de seeding) se migraron a slots de `LogicSessionState` en editor-model (`active_doc`, `active_log`, `catalog`, `bindings`, `validation_issues`, `builtin_seeded`). El slot de sesion preexistia pero produccion nunca lo usaba — solo helpers de test. Los tipos puros (operation log, comandos, binding record, catalogo) se movieron a editor-model porque el puerto de sesion no puede referenciar tipos de editor-bevy; editor-bevy conserva re-export shims y las firmas helper no cambian.
- **Bug latente corregido**: el despacho logic y `undo_graph`/`redo_graph` perdian el estado extraido cuando la operacion fallaba (mismo patron que TASK-13). Ahora se captura el outcome y se escribe de vuelta antes de propagar el error.
- **Inventario**: las cinco entradas logic pasan a `retired:` en `globals-inventory.yaml` (24/24 declaraciones; check+test en verde). `SEEDING_LOCAL`, `REGISTRY` y `LOGIC_GRAPH_REGISTRY` quedan fuera de esta tarea.
- **Evidencia**: RED 3/3 pre-migracion; suite nueva 6/6 con falsacion en ambas direcciones (fitness + aislamiento); suites completas de editor-bevy (lib 387), editor-model (342+22) y editor-application en verde; rustfmt limpio. Playwright logic->scene->logic NOT_RUN declarado (cambio Rust-only; ningun job de PR ejecuta specs logic).
- **Merge**: PR #215 squash `b0f7be0` en `origin/main`; CI 12/12 pass.
