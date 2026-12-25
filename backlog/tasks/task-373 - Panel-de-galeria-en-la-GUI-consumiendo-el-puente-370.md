---
id: TASK-373
title: Panel de galeria en la GUI consumiendo el puente 370
status: Done
assignee: []
created_date: '2026-12-24T21:14:06Z'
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
ordinal: 373000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-353/370. El puente de lectura ya existe: scene_gallery_list/describe/preview en crates/editor-wasm/src/scene_facade.rs:143 delegando en gallery_bridge.rs:126, manifests servidos por repoStaticPlugin en vite.config.ts:43 (/gallery/index.json generado escaneando el directorio, /gallery/*.gallery.json, /kits/...), metodos listGallery/describeGallery/previewGallery en EditorGateway.ts:1280. Las 4 entradas reales: gallery.character-creature, gallery.composition-lab, gallery.platformer-fragment, gallery.platformer-kit. Falta: pestana/panel en BottomDock con lista real y preview legible (datos del describe/preview del puente, con sus notas de honestidad por fila: validacion SceneDocument completa NOT_RUN en lectura, test_ref/artefactos NOT_RUN). Instanciar sigue diferido: exige op de ChangeSet nueva en editor-model (crear fichero de escena / instalar kit o generador) con inverso; si esta tarea la implementa debe cubrir undo del procesador como el resto de ops, y si no, el panel lo declara sin fingir el boton.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El panel lista las 4 entradas reales y abre la preview de una entrada en el navegador
- [x] #2 Instanciar o bien propone por el flujo de aprobacion existente con su op tipada, o bien no se ofrece y el panel declara el limite
<!-- AC:END -->
