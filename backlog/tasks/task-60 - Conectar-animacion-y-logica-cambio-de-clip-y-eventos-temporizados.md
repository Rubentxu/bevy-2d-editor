---
id: TASK-60
title: 'Conectar animacion y logica: cambio de clip y eventos temporizados'
status: Done
assignee: []
created_date: '2026-12-12T23:26:02Z'
updated_date: '2026-12-25T09:19:07Z'
labels:
  - area:rust
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-59
type: feature
ordinal: 60000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: cambiar de clip mediante una intencion real de logica y consumir eventos temporizados de un marcador del clip. PreviewActuatorOutput::SetAnimation ya existe como intencion; esta tarea lo conecta con un actuador registrado y un consumidor que reproduce el clip, y define la semantica temporal al pausar, repetir y cruzar un marcador con un salto temporal grande. No amplia la creacion de SceneInstance desde UI. Depende de B20-04. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-05.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una intencion de logica cambia el clip en runtime a traves de SetAnimation conectado a un actuador registrado con consumidor real.
- [x] #2 Un marcador temporizado emite un evento consumible por la logica existente, con semantica definida y probada al pausar, al repetir y al cruzar con un salto temporal grande.
- [x] #3 La aceptacion comprueba comportamiento observable (clip reproducido y evento recibido), no solo la existencia de tipos o funciones.
- [x] #4 Sin clip o sin actuador registrado el comportamiento es explicito (no-op diagnosticado), nunca un cambio silencioso.
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-60)**: cableado por el registro de evaluadores existente (`sensor.animation_marker` y `actuator.set_animation`), sin canal paralelo. Semantica temporal definida: pausar congela el reloj y reanudar continua sin perder el cruce; bucle emite una vez por vuelta; seek grande no emite (teletransporte) y el siguiente cruce natural emite una vez. Detalle en docs/specs/animation-logic-events.md.
- **Evidencia**: spec task60 en verde con comportamiento observable (clip cambiado por logica visible en canvas, contador de eventos +1 por vuelta, pausa congelada sin disparos, seek sin rafaga, diagnosticos sin clip/sin consumidor); regresion TASK-59 en verde; editor-model/editor-bevy en verde; CI 13/13 en PR #261 (incluido gate dedicado).
- **Residuales**: eventos pendientes se consumen por nombre de marcador, no por entidad (el SensorEvent si va dirigido); sin editor visual de marcadores todavia; la exportacion es TASK-62.
- **Merge**: PR #261 squash `ff0daa7` en `origin/main`.
