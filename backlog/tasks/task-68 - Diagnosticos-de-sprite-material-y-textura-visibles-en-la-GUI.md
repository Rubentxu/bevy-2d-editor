---
id: TASK-68
title: Diagnosticos de sprite, material y textura visibles en la GUI
status: Done
assignee: []
created_date: '2026-12-13T08:02:34Z'
updated_date: '2026-12-25T09:19:12Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 68000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Los puentes WASM get_sprite_image_diagnostics/get_sprite_material_diagnostics/get_texture_profile_diagnostics existen (engine-bridge.ts:428,432,553) con cero consumidores en componentes: el fallback magenta, el preset no aplicado y el perfil degradado no tienen texto en la GUI. El error de perfil solo vive en title (TextureProfileControl.tsx:91).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La tarjeta Sprite2D muestra una linea de estado con el diagnostico vigente (imagen no encontrada, preset sin imagen/no soportado, perfil aplicado o motivo de fallback)
- [x] #2 source_changed y derived_missing del perfil de textura se nombran como texto accesible (no solo title)
- [x] #3 Los diagnosticos alimentan tambien el ValidationCenter o ProblemsTab, o se documenta por que quedan solo en la tarjeta
- [x] #4 Al corregir la causa (ruta valida, imagen presente) el aviso desaparece sin recargar la pagina
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-68)**: consumir los getters WASM existentes sin tocar `engine-bridge.ts` ni Rust. Linea de estado en la tarjeta Sprite2D (`sprite-diagnostic-status`, role=alert) con polling de 1500 ms + evento `bevy-scene-changed`; texto visible del perfil en `TextureProfileControl`; espejo en ProblemsTab como issues (los perfiles aplicados se omiten: estado sano). ValidationCenter queda sin espejo por la rama «o» del AC#3.
- **Evidencia**: spec `task68-sprite-diagnostics` verde por UI (ghost sin imagen+material, espejo en Problems, correccion sin reload, textos `applied (nearest)`/`derived_missing`/`source_changed`); regresion TASK-65 verde; tsc/eslint/prettier/vite build limpios en el worker. CI 13/13 en PR #266.
- **Residuales**: la advertencia de `SpriteAssetField` (TASK-65) coexiste con la linea nueva para imagen no encontrada; el badge de la pestana Problems del dock es estatico y no suma estos issues; el match de material en hijos de instancia usa heuristica `endsWith(entityId)` sobre la etiqueta `instance <stable> local <local>`, verificada por inspeccion, sin spec E2E de instancia.
- **Merge**: PR #266 squash (`32dd4da`) en `origin/main`.
