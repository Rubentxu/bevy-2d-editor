---
id: TASK-329
title: 'Frontera del navegador: CSP mínima y cero funciones del puente en window'
status: Done
assignee: []
created_date: '2026-12-24T19:28:13Z'
updated_date: '2026-12-25T09:19:45Z'
labels:
  - audit-2026-12-r2
  - security
  - frontend
  - area:security
  - clase:enhancement
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - frontend/src/engine-bridge.ts
priority: medium
type: enhancement
ordinal: 329000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
frontend/src/engine-bridge.ts:1022-1075 asigna 199 nombres a window sin condición de build (approve_change_set, submit_pending_change_set, delete_scene_asset, create_world_wasm…), también en producción. 87 no las lee nadie (entre ellas approve_change_set); 109 las usan specs o servicios como API implícita. TASK-19 acotó solo el adaptador de test a window.__editorTest__ (gated por import.meta.env.DEV). No hay Content-Security-Policy en ningún sitio (index.html, vite.config.ts, dist/) y el README recomienda servir con python3 -m http.server. No se encontró ningún sink XSS (0 innerHTML, 0 eval), así que el riesgo actual es bajo: es superficie evitable.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 El build de producción no expone funciones del puente en window; solo queda lo que Rust consume por contrato (__bevyEngineStarted, window.opfs_*, onFrameEnd)
- [x] #2 #2 Los 87 bindings sin lector están eliminados y el resto de la app y de los tests accede por import o por window.__editorTest__
- [x] #3 #3 CSP efectiva en el bundle servido (meta o cabeceras), compatible con WASM y WebMCP, verificada en la cohorte smoke
- [ ] #4 #4 tsc, eslint y la cohorte completa en verde
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Sonda de produccion de supervision sobre dist servido: load_scene_json/dispatch_command/approve_change_set/__editorTest__ undefined, opfs_*/onFrameEnd function, CSP con wasm-unsafe-eval y 0 pageerrors. AC4 condicionada: full no declarada verde en corrida fresca (atlas-texture-set preexistente; webmcp-real-session sin Chrome 151) -> sucesora
<!-- SECTION:FINAL_SUMMARY:END -->
