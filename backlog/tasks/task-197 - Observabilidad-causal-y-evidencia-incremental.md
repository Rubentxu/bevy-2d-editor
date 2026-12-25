---
id: TASK-197
title: Observabilidad causal y evidencia incremental
status: Done
assignee: []
created_date: '2026-12-23T17:11:30Z'
updated_date: '2026-12-25T09:19:26Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-190
  - TASK-194
priority: medium
type: task
ordinal: 197000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Exponer eventos, revisiones, consultas acotadas y recibos del runtime real; reutilizar lenses.

Anclajes: crates/examples-bevy-harness/src/headless.rs; frontend/src/components/RuntimeCausalityPanel.tsx.

Sucesora propuesta de TASK-178 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/examples-bevy-harness/src/headless.rs; frontend/src/components/RuntimeCausalityPanel.tsx.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B11 de bevy2d-agent-first-r2.zip (proposals/B11.md, intake.json). La clave B11 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Diagnóstico de fallo identifica hechos observados; evidencia ligada a revisión, artefacto y entorno; consulta incremental medida frente a snapshot; no afirmar causalidad inferida como observada.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Evidencia causal incremental sobre el runtime real sin segundo sistema: el servidor persistente B08 expone runtime.events (consulta acotada sobre el query_event_log TASK-178 con cursor next_offset), runtime.diagnose_jump, runtime.receipt y runtime.verify_receipt, reutilizando la clave de entidad de la lens testing TASK-181 (nota de lens debug actualizada); launch acepta jump_enabled:false para provocar el fallo via sesion real. Procedencia etiquetada en modelo/wire/diagnostico: inputs y snapshots=observed; movement/jump_impulse/patrol/pickup/grounded/airborne=inferred por diff entre snapshots observados — nunca presentados como observados. Recibo ligado a revision SHA-256 de escena + artefacto (SHA-256 del ejecutable en curso, unavailable:<motivo> si no legible, nunca inventado) + entorno (versiones de stack/protocolo, dt, tolerancias, hash de inputs); verify_bound rechaza divergencias como stale. Medicion declarada: run idle 500 ticks, full=221215 bytes vs pagina incremental de 1 tick=439 bytes (2 eventos, query 14us; la ganancia es de volumen transferido, el escaneo en memoria no se maquilla). Diagnostico de salto fallido por etapas con impulse/airborne inferred=MISSING. Evidencia: causal_observability PASS 8/8 reejecutado por el supervisor con bld (lib harness 15 y sdk_persistent_server 2 del worker en verde). Commit 14bf1ff en main local, sin push. LIMITES: hash de artefacto = binario en ejecucion (en tests, el de test; no hash de commit); superficie solo en servidor persistente B08 (sin cliente Node nuevo).
<!-- SECTION:FINAL_SUMMARY:END -->
