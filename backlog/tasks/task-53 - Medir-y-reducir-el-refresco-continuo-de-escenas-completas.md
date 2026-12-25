---
id: TASK-53
title: Medir y reducir el refresco continuo de escenas completas
status: Done
assignee: []
created_date: '2026-12-12T23:24:23Z'
updated_date: '2026-12-25T09:19:07Z'
labels:
  - area:rust
  - clase:enhancement
  - oleada:legacy
  - sin-hito
dependencies: []
references:
  - frontend/src/hooks/useSceneState.ts#useSceneState
type: enhancement
ordinal: 53000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Las escenas grandes no se deserializan y reindexan cada 500 ms estando inactivas.

## Evidencia real requerida
Probe navegador 10k: WASM calls/bytes y tiempo 10s idle; test de invalidación y eventos perdidos + una interacción real.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/hooks/useSceneState.ts#useSceneState

Clave de migración: A05 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Comparar mediciones con 100 y 10k entidades antes/después: llamadas WASM; bytes; CPU; interacciones. *(Verificado ADOPT: probe Playwright idle 10s — 100 ent: 42 calls/883554 bytes/82ms -> 0; 10k ent: 37-41 calls/80,5-89,2 MB/5,8-6,0s serialize -> 0 calls, solo 4 escalares (56 bytes). Rename a vista tambien mejora.)*
- [x] #2 Si la medida justifica cambio; revisión/evento del documento + snapshot solo al cambiar; operaciones externas siguen actualizando vista. *(Verificado: revision en SceneFocus (rev:sceneId) + binding escalar get_scene_revision patron TASK-44; snapshot solo al cambiar token; eventos bevy-scene-changed desde wrappers del bridge; bump explicito en ruta kernel.)*
- [x] #3 Mantener mecanismo de recuperación de eventos perdidos y UAT tras cargar/crear/renombrar/undo. *(Verificado ADAPT: recuperacion por token en focus/visibility + poll degradado 5s solo escalar; binding ausente degrada a fetch incondicional. UAT en spec: load/create/rename/undo, dos cambios rapidos, reload — 3/3 x2.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-53)**: ADOPT/ADAPT. Fuera el poll de snapshot de 500ms; revision de documento + snapshot solo al cambiar, con recuperacion degradada.
- **Evidencia**: spec task53-scene-refresh 3/3 antes y despues (2 corridas) + gate dedicado en CI; Rust editor-model 405 + scene_session 9 + kernel regresion/paridad verdes; tsc/eslint/prettier limpios; gateway-contract 9/9. Vecinos delete-key/rename-inline con 5 fallos por overlay reproducidos identicos sin el cambio (ambientales preexistentes).
- **Residuales**: interactuar a 10k sigue pagando snapshot completo al cambiar (~1,2s headless, inherente a dispatch); wrappers sin emision reflejan en <=5s por poll degradado; colision teorica de token mitigada por scene_id en el token.
- **Merge**: PR #248 squash `1b46813` en `origin/main`; CI 12/12 pass.
