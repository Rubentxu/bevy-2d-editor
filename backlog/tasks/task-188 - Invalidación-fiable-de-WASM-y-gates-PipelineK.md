---
id: TASK-188
title: Invalidación fiable de WASM y gates PipelineK
status: Done
assignee: []
created_date: '2026-12-23T17:10:11Z'
updated_date: '2026-12-25T09:19:29Z'
labels:
  - agent-first
  - r2
  - area:tooling
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 188000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Eliminar clave manual incompleta; aprovechar fingerprints Cargo y entorno real del worker; reutilizar instalaciones y artefactos sin falsear evidencia.

Anclajes: pipelines/gates/contracts.pipeline.kts; pipelines/ci/full.pipeline.kts.

Sucesora propuesta de TASK-183 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: pipelines/gates/contracts.pipeline.kts; pipelines/ci/full.pipeline.kts.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B02 de bevy2d-agent-first-r2.zip (proposals/B02.md, intake.json). La clave B02 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cambios en editor-bevy, protocol, storage y configuración relevante invalidan el artefacto; comparar frío/caliente y detectar regresión deliberada; conservar cobertura GUI y no usar GitHub Actions.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Invalidacion WASM delegada en fingerprints de Cargo en los 3 pipelines: el stage wasm-artifact siempre ejecuta bld cargo build -p editor-wasm --locked (Cargo decide recompilacion para todo el grafo transitivo, features, perfil, rustflags y toolchain) y localiza el artefacto con cargo metadata (entorno real del worker); el paquete solo se reutiliza si un sello coincide con hashes recalculados (artefacto cargo, versiones rustc/wasm-pack, package.json, todos los manifests por glob crates/*/Cargo.toml + raiz + .cargo/config, y bytes empaquetados). Auditoria previa con prueba: la clave manual TASK-183 no cubria editor-bevy/editor-protocol/editor-storage-web/gameplay-runtime ni Cargo.toml raiz/.cargo/config — tocar los 4 crates excluidos no cambiaba la clave y servia WASM obsoleto en silencio. Medicion (gate de contratos, caches de maquina calientes): frio 115s->74s PASS, caliente 30s->32s PASS con skip verificado; probes por superficie (editor-bevy/protocol/storage/gameplay-runtime/config/rustflags) invalidan y reempaquetan segun corresponda, con hash pre-probe restaurado tras revertir; regresion deliberada archcheck en rojo y revertida a verde. Inventario 177/176/1 y 84 pasos Playwright intactos; validate --compile-only PASS en los 3 pipelines (reejecutado por el supervisor junto al inventario). Commit 42b0845 en main local, sin push. LIMITES: full/performance solo validados en compilacion (NOT_RUN como gate); un entorno nuevo paga una compilacion la primera vez.
<!-- SECTION:FINAL_SUMMARY:END -->
