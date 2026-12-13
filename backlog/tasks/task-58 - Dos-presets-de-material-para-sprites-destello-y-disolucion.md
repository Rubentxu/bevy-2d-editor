---
id: TASK-58
title: 'Dos presets de material para sprites: destello y disolucion'
status: In Progress
assignee: []
created_date: '2026-12-12T23:25:56Z'
updated_date: '2026-12-13T02:56:49Z'
labels: []
dependencies:
  - TASK-57
ordinal: 58000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: aplicar destello de dano y disolucion a un sprite con imagen real, editar parametros, deshacer y guardar. Un efecto se describe como datos (preset, parametros, defaults) que el Inspector edita y el adapter traduce al SpriteMaterial/MaterialExtension2d de Bevy 0.20; la misma descripcion alimenta preview y, cuando exista, exportacion. El tinte basico ya existe como Sprite.color. Verificar en WebGL2. Depende de B20-02. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-03.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Los presets destello y disolucion se aplican sobre un sprite con imagen real y se ven en edicion y en Play (WebGL2).
- [ ] #2 Los parametros se editan desde el Inspector como datos del proyecto; los cambios son reversibles con Undo.
- [ ] #3 Guardar y recargar conserva preset y parametros; la escena sigue referenciando el recurso original.
- [ ] #4 Sin imagen asignada o con preset no soportado se muestra diagnostico explicito en lugar de silencio.
<!-- AC:END -->
