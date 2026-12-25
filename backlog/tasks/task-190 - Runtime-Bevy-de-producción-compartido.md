---
id: TASK-190
title: Runtime Bevy de producción compartido
status: Done
assignee: []
created_date: '2026-12-23T17:10:29Z'
updated_date: '2026-12-25T09:19:25Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 190000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Compartir sistemas reales de gameplay entre preview, headless y exportación; reloj e inputs controlados.

Anclajes: crates/examples-bevy-harness/src/headless.rs; crates/editor-bevy/src/preview_runtime.rs.

Sucesora propuesta de TASK-173 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/examples-bevy-harness/src/headless.rs; crates/editor-bevy/src/preview_runtime.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B04 de bevy2d-agent-first-r2.zip (proposals/B04.md, intake.json). La clave B04 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Misma escena y entradas producen resultados equivalentes con tolerancias explícitas; fallo deliberado detectado en ambos perfiles; sin simulador paralelo.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Nuevo crate crates/gameplay-runtime como unica fuente de gameplay (componentes y parsers game.* con defaults de esquema, sistemas movement/jump/enemy_patrol/collision movidos verbatim, construccion desde documento, plugins, reloj manual dt=0.1, inputs por tick y snapshots/compare); el harness queda como shims de re-exportacion con API intacta y la preview registra los mismos sistemas via add_preview_gameplay_systems invocado desde start_engine. Equivalencia medida (reejecutada por el supervisor con bld): gameplay-runtime PASS 8/8 y shared_runtime_equivalence PASS 2/2 — headless y exportacion BSN identicos bajo compare(1e-4) en el escenario de 5 ticks (jugador (60,40), enemigo patrullando, pickup despawned), preview nativa con el mismo estado analitico y gateada en Edit; fallo deliberado (jump deshabilitado / expectativa falsa) detectado nombrando a Player en ambos perfiles. wasm32 check de editor-bevy PASS (worker). Commit 0c2d7dd en main local, sin push. LIMITES: ejecucion wasm en navegador NOT_RUN (sin navegador por recursos; cuerpo type-chequeado y ruta de registro ejercida nativamente); equivalencia de preview transitiva (sin compare tripartito en un proceso); la exportacion depende de llamar insert_missing_gameplay_markers compartido; scheduling de preview gateado a Play declarado por perfil.
<!-- SECTION:FINAL_SUMMARY:END -->
