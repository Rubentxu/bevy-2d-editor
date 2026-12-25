---
id: TASK-401
title: >-
  Accesores mutables restantes de sesión: asset, logic, runtime y pending
  ChangeSets
status: Done
assignee: []
created_date: '2026-12-25T11:45:19Z'
updated_date: '2026-12-25T12:42:43Z'
labels:
  - deuda-tecnica
dependencies: []
priority: medium
ordinal: 401000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residual declarado de TASK-393 (incremento scene completado): quedan consumidores inherent mutables en session.rs — asset (asset_state_mut/asset_focus_mut/focused_asset_mut), logic (logic_state_mut), runtime (runtime_delta_buffer_mut/source_files_mut/preview_inspector_mut) y pending_change_sets_mut (session-wide, consumido por editor-wasm). Migrar por dominio reutilizando el patron de TASK-393 (operaciones semanticas del puerto, retirar solo sin consumidores, compatibilidad preservada o migrada explicitamente) con tests de aislamiento y regresion por dominio.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Accesores mutables migrados o retirados por dominio con consumidores actualizados
- [x] #2 Tests de aislamiento de sesiones y regresion de los dominios tocados en verde
- [x] #3 Sin consumidores rotos en SDK/CLI/MCP/wasm32 (checks literales)
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: session_domain_ports 5/5 y wasm32 Finished sobre 3c59b56. Asset/logic/runtime migrados a sus puertos; pending via PendingChangeSetsSessionPort nuevo (fuera del composite a proposito: supertrait romperia impls dyn); choke point wasm migrado. Restan solo el accesor del estado de dominio ChangeSetsSessionState y history_scope_mut semantico, declarados.
<!-- SECTION:FINAL_SUMMARY:END -->
