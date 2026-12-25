---
id: TASK-58
title: 'Dos presets de material para sprites: destello y disolucion'
status: Done
assignee: []
created_date: '2026-12-12T23:25:56Z'
updated_date: '2026-12-25T09:19:01Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-57
type: task
ordinal: 58000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: aplicar destello de dano y disolucion a un sprite con imagen real, editar parametros, deshacer y guardar. Un efecto se describe como datos (preset, parametros, defaults) que el Inspector edita y el adapter traduce al SpriteMaterial/MaterialExtension2d de Bevy 0.20; la misma descripcion alimenta preview y, cuando exista, exportacion. El tinte basico ya existe como Sprite.color. Verificar en WebGL2. Depende de B20-02. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-03.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Los presets destello y disolucion se aplican sobre un sprite con imagen real y se ven en edicion y en Play (WebGL2). *(Verificado: sonda de pixeles — Flash (255,0,0)->(255,237,237) con intensidad 0.85; Dissolve 12850->5161->98 pixeles coloreados segun threshold 0.5/0.95; ambos persisten en Play.)*
- [x] #2 Los parametros se editan desde el Inspector como datos del proyecto; los cambios son reversibles con Undo. *(Verificado: seccion de preset en ComponentCard sobre editor.Sprite2D con SetComponentField e inverso del procesador; la spec edita intensidad/threshold y undo() revierte snapshot y pixeles. Claves materializadas al cargar y al crear para escenas heredadas.)*
- [x] #3 Guardar y recargar conserva preset y parametros; la escena sigue referenciando el recurso original. *(Verificado: save + reload de pagina conserva preset/parametros y la referencia asset; pixeles tras reload identicos.)*
- [x] #4 Sin imagen asignada o con preset no soportado se muestra diagnostico explicito en lugar de silencio. *(Verificado: thread_local de diagnosticos declarado en inventario + sonda JS + lineas visibles en Inspector para preset sin imagen y preset no soportado.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-58)**: receta como datos opcionales en editor.Sprite2D.values (material_preset/intensity/threshold/edge_width con defaults y clamp en el modelo); shaders WESL de fragmento sobre la base de Bevy; parametros en uniform Vec4 (binding 20).
- **Evidencia**: spec task58 en verde (1,1 min, sonda de pixeles viable headless); editor-model 415 y editor-bevy 391 en verde; regresion TASK-57 verde; fmt/tsc/eslint/prettier limpios; archcheck-globals 27 declaraciones verdes. CI 13/13 en PR #258 (gate dedicado nuevo).
- **Residuales**: edicion multi-entidad del preset sin seccion propia (el comando soporta la ruta); preset en hijos de instancia via overrides no verificado (el adapter si renderiza); defaults sin registro FieldDef (el alta por UI funciona igual por normalizacion).
- **Merge**: PR #258 squash `9d621bb` en `origin/main`; CI 13/13 pass.
