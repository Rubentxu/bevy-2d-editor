---
id: TASK-798
title: Ejecutar un caso de sprites mediante una operación Rust verificable
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:07Z'
updated_date: '2026-12-31T06:51:41Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-bevy/src/wasm_sprite_studio.rs
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: medium
ordinal: 798000
workflow_history:
  - at: '2026-12-29T10:46:07Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Falta una garantía común de extremo a extremo para componer dos fotogramas y exportar el segundo. Aprovechar las órdenes, generadores o lotes existentes antes de añadir identificadores.

Reutilizar TASK-222, TASK-238, TASK-625. Punto de entrada en crates/editor-bevy/src/wasm_sprite_studio.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un consumidor Rust puede componer dos fotogramas y exportar el segundo sin conducir la GUI. Descubrimiento describe entrada, efecto, permisos y restricciones. Una solicitud de dominio por lote y una lectura bastan en la ruta normal.
- [ ] #2 Con el mismo caso comparar píxeles y duraciones entre servicio Rust, CLI, servidor SDK, MCP y Code Mode. En WebMCP verificar la sesión compatible o la entrega al host cuando requiere archivos. Acreditar por separado cada canal aplicable.
- [ ] #3 Repetir con entrada inválida, revisión caducada cuando proceda y permisos insuficientes. Sin escrituras parciales ni nuevas capacidades de filesystem en navegador. Rechazos equivalentes y lectura posterior independiente.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: mcode-goal
created: 2026-12-31T06:18:04Z

---

Claimed by mcode-goal in worktree /var/tmp/mcode-798 on branch mcode/task-798 for TASK-798 implementation (AC1-3).

---

author: mcode-goal
created: 2026-12-31T06:51:41Z

---

Implementation evidence (branch mcode/task-798, worktree /var/tmp/mcode-798): claim 4a09486, feat d7ddd42 (sprite_cli compose_export_sprite_frame + scene-cli sprite-compose-export + inventory passport sprite.compose_export + MCP generic tool + regenerated capabilities.json and parity matrix), tests 00e1a6c. Focal proof on this revision: sprite_compose_export 4 passed (Rust service + CLI happy, rejections service+CLI, discovery/WebMCP-NOT_RUN), mcp_stdio sprite test 1 passed, sdk_persistent_server sprite test 1 passed, code_mode data-plan sprite test 1 passed; regressions: editor-protocol inventory 4 + passport 11 passed, editor-mcp-server catalog 7 passed, sprite_cli 7 + sprite_studio_command 2 passed, scene_cli capabilities pin 1 passed, mcp catalog surface 1 passed. WebMCP declared NOT_RUN for this operation (native project files delivered to host; channel_view NotOnSurface/last-effect not-run pinned in tests). No PipelineK closing gates run here per delegation; task left In Progress for integrator close.

---
<!-- COMMENTS:END -->
