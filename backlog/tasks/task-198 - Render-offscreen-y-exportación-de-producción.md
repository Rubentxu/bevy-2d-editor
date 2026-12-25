---
id: TASK-198
title: Render offscreen y exportación de producción
status: Done
assignee: []
created_date: '2026-12-23T17:11:38Z'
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
priority: high
type: task
ordinal: 198000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Renderizar escena real y animación sin ventana; validar equivalencia visual y exportación ejecutable.

Anclajes: crates/examples-bevy-harness; crates/editor-bevy.

Sucesora propuesta de TASK-179 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/examples-bevy-harness; crates/editor-bevy.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B12 de bevy2d-agent-first-r2.zip (proposals/B12.md, intake.json). La clave B12 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 PNG y fotogramas reales con assets; comparación con GUI bajo tolerancias; exportación compilada y ejecutada; GPU ausente queda NOT_RUN.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Render offscreen de produccion sobre el mismo renderer (sin segundo motor): texturas PNG reales decodificadas via Assets<Image> con Sprite.rect (texture_root declarada; fallback quad solo si falta el fichero), loader con traduccion de anchor (tabla de 9 nombres de preview/BSN: era la divergencia visual loader<->export), ProductionAnimation que avanza clips por delta de tick (poster frame 0) y with_configurer para spawners generados compilados bajo el mismo OffscreenRunner. Evidencia reejecutada por el supervisor con bld en GPU RTX 4060 Ti/Vulkan: production_render PASS 1/1 — atlas rojo|azul alterna frame 0->1->0 por tick sin mover la entidad (diff replay 0.0); exportacion BSN ejecutada 9 ticks con PNG loader-vs-export diff_fraction=0.00000 dentro de tolerancias TASK-179 sin relajar (0.002/2.0); scene_generated de export_rust_source renderizado con imagen stub real (9986 px tintados, estado generado intacto). Commit 673bfc9 en main local, sin push. LIMITES declarados: referencia = mismo renderer en perfil export B04 vs loader al mismo tick (no hay golden GUI/windowed en el repo; igualdad con el rasterizador WASM/navegador NOT_RUN sin navegador); texturas solo PNG por raiz declarada sin hot-reload; markers/intents de playback del preview fuera; del Hero no se reclama equivalence pixel a pixel contra gemelo loader (imagen fuente stub); sesion B08 no cableada (superficie = OffscreenRunner::with_configurer para B15/B16); sin backend wgpu el runner falla por timeout honesto, nunca PNG sintetico.
<!-- SECTION:FINAL_SUMMARY:END -->
