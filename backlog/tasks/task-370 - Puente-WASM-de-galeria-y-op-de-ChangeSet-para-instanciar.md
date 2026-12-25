---
id: TASK-370
title: Puente WASM de galeria y op de ChangeSet para instanciar
status: Done
assignee: []
created_date: '2026-12-24T20:42:53Z'
updated_date: '2026-12-25T09:19:52Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 370000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-353. Medido: el nucleo gallery esta excluido de wasm32 por cfg(not(wasm32)) en crates/editor-application/src/gallery.rs (load_gallery_manifests:419, resolve_entry:512, describe:798, instantiate:1153, remix:1309, impl SceneService::gallery_*:1411); cero exports gallery en editor-wasm (lib.rs y scene_facade.rs) y cero en EditorGateway; Vite solo sirve /examples/ en dev, un fetch a /gallery/ cae al fallback SPA. Solo quedan en WASM sin exportar las funciones puras parse/preview/list. Ademas las ops del ChangeSet son Command de documento (pending_change_set.rs:82): no existe op crear fichero de escena ni instalar kit/generador, que es lo que gallery.instantiate hace en nativo. Entrega: manifests servidos en dev al estilo examplesStaticPlugin o via OPFS, exports scene_gallery_list/describe/preview en scene_facade, y una op de ChangeSet fiel por tipo de entrada; con eso, panel minimo en BottomDock.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde el navegador se listan las 4 entradas reales de gallery/ y se abre su preview
- [ ] #2 Instanciar deja una propuesta en el flujo de aprobacion existente, nunca aplica directo
<!-- AC:END -->
