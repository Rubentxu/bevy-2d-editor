---
id: TASK-809
title: Ver las plataformas de la campaña con gravedad sin distorsionar sus colisiones
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T11:07:19Z'
updated_date: '2026-12-29T13:28:07Z'
labels:
  - estudios-2d
  - agent-first
  - validación
dependencies: []
references:
  - examples/lumi/campana/gravedad/generar.py
  - examples/lumi/campana/gravedad/project/scenes/nivel-1.scene.json
  - crates/editor-bevy/src/actor_reading.rs
  - crates/editor-bevy/src/preview_runtime.rs
priority: high
ordinal: 809000
workflow_history:
  - at: '2026-12-29T11:07:19Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Al abrir nivel-1 de gravedad en la distribución 0.110.13 el suelo ocupa el visor completo aun tras Fit. Ground usa escala 800 × 40, mientras el quad de referencia mide 100. Confirmar la causa en el generador y el destino antes de corregir. Complementa TASK-590 y TASK-792. El problema se reprodujo al hidratar los ficheros en memoria.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Reproducir con el almacén real en una copia limpia. Tras encuadrar, jugador, suelo y plataformas son distinguibles. Registrar límites visuales y físicos para cada tipo de actor.
- [x] #2 Contrastar a través de lectura Rust y agente unidades, pivote y escala entre edición, Play y Player. Conservar trayectoria y ticks de contacto de la cinta de control. Evitar escalar dos veces.
- [x] #3 Ejecutar los ocho niveles y un sprite heredado de escala 1. Comparar área visible, contactos y huellas antes y después. Si se cambia la serialización, probar migración reversible y documentar la restauración.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-809 (goal tg_lm5nlsvtramy8ngr3b). Causa raíz: examples/lumi/campana/gravedad/generar.py escribía scale en unidades mundo cuando el contrato de sprite solo-color es mundo = 100 × scale (quad de referencia 100), y presentation_fixup de play-window no multiplicaba por el quad. Corrección integrada en main 89129fd (feat(lumi): author gravity scenes against the 100-unit reference quad (TASK-809)): generador con QUAD=100 y Ground anclado Center, 8 escenas regeneradas, flags --migrate-scale/--restore-scale, presentation_fixup usa authored * SPRITE_QUAD_SIZE, README, test unitario en play-window.rs, test integración task809_gravity_scale.rs, spec task809-gravedad-scale.spec.ts + config focal playwright.task809.config.ts y paso titular en pipelines/ci/full.pipeline.kts. Evidencia (verificador independiente sobre árbol 071634a = main+809+794): cargo test -p editor-bevy --test task809_gravity_scale -> 2 passed; cargo test -p editor-bevy --bin play-window gravity_visual_bounds_match_colliders_and_scale_one_is_unchanged -> 1 passed; cargo build play-window OK; Playwright focal -> 1 passed (30.6s), greenFraction 0.052511, playerPixels 4331, bounds de ground y 3 plataformas dentro de tolerancia; editor-model lib 805 passed/1 ignored; editor-protocol 8+1 passed; rig_parity 3 passed; tsc 0; node-proofs quick PASS (479 assertions); worker: generar.py --check OK 8 escenas y play-scene/play-window headless conservan trayectorias/contactos. Límites: NOT_RUN PipelineK T4 completo; se recomienda rebuild de editor-mcp-server/play-window en target compartido para evitar binarios stale; migración documentada en README.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T11:59:49Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 1 de ejecucion del backlog importado; worktree aislado /var/tmp/mcode-809; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Escenas de gravedad autoradas contra el quad de referencia 100 (mundo = 100 × scale), fix de presentation_fixup, 8 escenas regeneradas con migración reversible y verificación Rust+Playwright; integrado 89129fd, verificador PASS.
<!-- SECTION:FINAL_SUMMARY:END -->
