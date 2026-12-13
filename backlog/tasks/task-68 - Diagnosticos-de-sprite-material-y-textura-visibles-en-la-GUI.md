---
id: TASK-68
title: Diagnosticos de sprite, material y textura visibles en la GUI
status: In Progress
assignee: []
created_date: '2026-12-13T08:02:34Z'
updated_date: '2026-12-13T11:01:49Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 68000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Los puentes WASM get_sprite_image_diagnostics/get_sprite_material_diagnostics/get_texture_profile_diagnostics existen (engine-bridge.ts:428,432,553) con cero consumidores en componentes: el fallback magenta, el preset no aplicado y el perfil degradado no tienen texto en la GUI. El error de perfil solo vive en title (TextureProfileControl.tsx:91).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La tarjeta Sprite2D muestra una linea de estado con el diagnostico vigente (imagen no encontrada, preset sin imagen/no soportado, perfil aplicado o motivo de fallback)
- [ ] #2 source_changed y derived_missing del perfil de textura se nombran como texto accesible (no solo title)
- [ ] #3 Los diagnosticos alimentan tambien el ValidationCenter o ProblemsTab, o se documenta por que quedan solo en la tarjeta
- [ ] #4 Al corregir la causa (ruta valida, imagen presente) el aviso desaparece sin recargar la pagina
<!-- AC:END -->
