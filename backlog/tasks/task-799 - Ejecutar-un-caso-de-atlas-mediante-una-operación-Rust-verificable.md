---
id: TASK-799
title: Ejecutar un caso de atlas mediante una operación Rust verificable
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:07Z'
updated_date: '2026-12-31T06:18:07Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-bevy/src/wasm_atlas_studio.rs
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: medium
ordinal: 799000
workflow_history:
  - at: '2026-12-29T10:46:07Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Falta una garantía común de extremo a extremo para planificar dos fuentes en una hoja y consultar su ocupación. Aprovechar las órdenes, generadores o lotes existentes antes de añadir identificadores.

Reutilizar TASK-220, TASK-221, TASK-238, TASK-625. Punto de entrada en crates/editor-bevy/src/wasm_atlas_studio.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un consumidor Rust puede planificar dos fuentes en una hoja y consultar su ocupación sin conducir la GUI. Descubrimiento describe entrada, efecto, permisos y restricciones. Una solicitud de dominio por lote y una lectura bastan en la ruta normal.
- [ ] #2 Con el mismo caso comparar coordenadas y huella del plan entre servicio Rust, CLI, servidor SDK, MCP y Code Mode. En WebMCP verificar la sesión compatible o la entrega al host cuando requiere archivos. Acreditar por separado cada canal aplicable.
- [ ] #3 Repetir con entrada inválida, revisión caducada cuando proceda y permisos insuficientes. Sin escrituras parciales ni nuevas capacidades de filesystem en navegador. Rechazos equivalentes y lectura posterior independiente.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T06:18:07Z

---

Reserved in worktree /var/tmp/mcode-799 branch mcode/task-799 at ebef5c5; implementing AC1-3 atlas end-to-end case reusing existing orders/generators/batches.

---
<!-- COMMENTS:END -->
