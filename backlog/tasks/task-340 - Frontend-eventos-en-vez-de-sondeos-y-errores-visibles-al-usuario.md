---
id: TASK-340
title: 'Frontend: eventos en vez de sondeos y errores visibles al usuario'
status: Done
assignee: []
created_date: '2026-12-24T19:30:31Z'
updated_date: '2026-12-25T09:19:46Z'
labels:
  - audit-2026-12-r2
  - frontend
  - area:frontend
  - clase:enhancement
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - frontend/src/hooks/useScenes.ts
priority: medium
type: enhancement
ordinal: 340000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hay 22 setInterval en frontend/src; 6 sondean el puente WASM cada 500 ms o menos (useScenes.ts:37, StatusBar.tsx:102, GameOverlay.tsx:44, RuntimePreviewInspector.ts:75, AnimationClipSection.tsx:302, useSceneState.ts:196): CPU y re-renderizados constantes. Además hay fallos que solo llegan a consola mientras la UI parece correcta: useScenes.ts:30-33 (refresh failed) deja la lista anterior. El motor ya emite eventos por onEvent. El caso de ProblemsTab (validación caída mostrada como «sin problemas») lo cubre TASK-343 de la auditoría UX en paralelo: esta tarea no lo duplica.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ningún sondeo periódico al puente WASM por debajo de 1 s; escena y estado se actualizan por evento o invalidación
- [x] #2 Un fallo de refresco de la lista de escenas se muestra al usuario como estado de error, no como datos viejos (ProblemsTab lo cubre TASK-343)
- [x] #3 Ninguna ruta de carga de escenas usa console.error como único canal
- [x] #4 Specs de las rutas afectadas en verde y re-renderizados por minuto medidos antes y después en una escena de ejemplo
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Verificado por supervision: specs nuevas 2 passed (render-count 13 commits/10s en idle = 78/min, antes 540/min); grep console.error en rutas de carga = 0. Residual ajeno: task60 rojo preexistente (A@jump color null, reproduce en HEAD sin este cambio) -> sucesora
<!-- SECTION:FINAL_SUMMARY:END -->
