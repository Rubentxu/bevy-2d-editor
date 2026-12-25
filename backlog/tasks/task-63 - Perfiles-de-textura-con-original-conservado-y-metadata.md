---
id: TASK-63
title: Perfiles de textura con original conservado y metadata
status: Done
assignee: []
created_date: '2026-12-12T23:26:10Z'
updated_date: '2026-12-25T09:19:01Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-57
type: task
ordinal: 63000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: preparar pixel art e ilustracion mediante perfiles sobre el recurso original. La escena sigue referenciando el original; el perfil se relaciona por metadata (referencia a la fuente, huella de contenido, perfil y version, referencia al derivado si existe). Primer incremento: el perfil cambia parametros efectivos de muestreo sin transformar pixeles; los fingerprints identifican derivados obsoletos, no renombran recursos. Si la fuente cambia o falta el derivado, se sigue trabajando con el original. Depende de B20-02. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-08.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Existen perfiles pixel-art e ilustracion como metadata del asset: fuente, fingerprint de contenido, perfil/version y referencia al derivado cuando exista.
- [x] #2 Un perfil aplicado cambia los parametros efectivos de muestreo sin transformar los pixeles en este incremento, y la escena conserva la referencia al original.
- [x] #3 Si la fuente cambia o el derivado falta, el sistema lo detecta y sigue trabajando con el original sin perdida.
- [x] #4 Guardar y recargar conserva perfiles y metadata; no se atribuye al proyecto una identidad por contenido que hoy no tiene.
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-63)**: perfil de textura como metadata del asset (pixel_art/illustration, version y huella del contenido) que se traduce en parametros efectivos de muestreo sin transformar los pixeles; la escena sigue referenciando el original (id=path). Derivado ausente o fuente cambiada -> diagnostico y fallback visible al original.
- **Evidencia**: spec task63 en verde con comportamiento observable (metadata contrastada con SHA-256 real, borde duro nearest frente a mezclado linear, fallback tras reimportar, persistencia tras guardar/recargar); regresion TASK-57/58/59/60 en verde sobre el arbol fusionado; editor-model/editor-bevy en verde; CI 13/13 en PR #260 (incluido gate dedicado).
- **Incidencias corregidas**: puente WASM devolvia Maps sin propiedades (sondeado y pasado a envelope JSON); la reimportacion borraba el perfil (haciah inalcanzable la deteccion de cambio); la scanline de la spec caia sobre el gizmo de origen del editor (muestreo desplazado fuera del gizmo + pin de viewport efectivo).
- **Residuales**: no se producen derivados (referencia y deteccion de ausencia si); el mismo defecto de envelope existe en funciones vecinas preexistentes fuera de esta tarea.
- **Merge**: PR #260 squash `1fd5836` en `origin/main`.
