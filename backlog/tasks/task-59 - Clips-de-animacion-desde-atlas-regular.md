---
id: TASK-59
title: Clips de animacion desde atlas regular
status: Done
assignee: []
created_date: '2026-12-12T23:25:59Z'
updated_date: '2026-12-25T09:19:01Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-57
type: task
ordinal: 59000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: crear clips con nombre desde un atlas regular, con fotogramas, duracion por fotograma y bucle. Primer corte acotado: no se promete el flujo Aseprite completo (trim, rotacion, direccion de tags, PNG materializado); el importador actual solo aporta metadatos/drafts y eso no demuestra un reproductor. La herramienta conserva datos simples en el modelo y el adapter elige la reproduccion que los respeta. Depende de B20-02. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-04.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Se pueden crear clips con nombre sobre un atlas regular definiendo fotogramas, duracion por fotograma y bucle.
- [x] #2 La reproduccion avanza fotogramas segun la duracion, respeta el bucle y al parar vuelve al estado visual de autoria.
- [x] #3 Dos entidades que usan la misma definicion de clip mantienen reproduccion independiente.
- [x] #4 Los clips se guardan y recargan con la escena conservando nombre, fotogramas, duraciones y bucle.
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-59)**: clips de atlas regular como datos puros del modelo (nombre, fotogramas, duracion por fotograma, bucle) con reproduccion efimera en preview; al parar se restaura el estado de autoria. El puerto `SetAnimation` queda sin cablear a proposito: lo conecta TASK-60.
- **Evidencia**: spec task59 en verde (creacion por Inspector, avance/bucle/parada, independencia entre dos entidades, hold sin bucle, restore save/reload); regresion TASK-57 y TASK-58 en verde sobre el mismo arbol; editor-model y editor-bevy en verde; CI 13/13 en PR #259 (incluido gate dedicado).
- **Incidencia corregida**: la spec tenia una asercion fragil (muestra unica de un clip en bucle de 16 s de ciclo contra plazo de sondeo de 12 s); se sustituyo por sondeo con plazo de 20 s y doble ejecucion local en verde antes del merge.
- **Residual**: creacion de clips solo para entidades sin instancia; metadatos Aseprite sin adaptar (fuera de alcance, atlas regular).
- **Merge**: PR #259 squash `f07ab3f` en `origin/main`.
