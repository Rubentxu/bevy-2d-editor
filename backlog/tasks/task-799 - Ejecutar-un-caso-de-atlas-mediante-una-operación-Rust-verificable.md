---
id: TASK-799
title: Ejecutar un caso de atlas mediante una operación Rust verificable
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:07Z'
updated_date: '2026-12-31T12:40:22Z'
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

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 8c9acc068110 tree 8e48573542c9; closed via scripts/backlog-close.mjs 2026-12-31. Integrado sobre origin/main 9186318, rebase sin conflictos. Focal reejecutada: atlas_case_799 5/5, atlas_cli_pack 5/5, capability_channels_793 4/4, editor-protocol 28/28, binario MCP 11/11 y tools/list con atlas.pack (96). Smoke Code Mode REAL con proveedor: completed mcp_calls=1, plan.json identico al CLI fp 16b4bc3fa4e728e8fd9e86a96c7218398b47921a2556e23cbafc327983f1a615 occupancy 0.6428571428571429; el test atlas_case mantiene su boundary fail-closed sin proveedor por diseno (no contado como ejecucion). Gates bld+provider.env: quick SUCCESS (npm ci en worktree por esbuild ausente, sello caducado retirado, fix catalog TS 7a0e4a4) y contracts SUCCESS attempt3 RUST_TEST_THREADS=1 tras attempt1 pin scene_cli 78->79 fix 8c9acc0 y attempt2 flake EAGAIN generators (huerfanos DELETE x5); lane opensandbox-provider-tests REAL 16/16 executed=16 notRun=0 (generators 5 + code_mode 11), nunca NOT_RUN. Limites: WebMCP navegador real NOT_RUN sin Chromium (host-delivery asertado, sin surface WebMcp), revision caducada N/A (batch sin revision/CAS), GUI no conducida. Pin fundado CAPABILITIES 131->132 atlas.pack.
<!-- SECTION:FINAL_SUMMARY:END -->
