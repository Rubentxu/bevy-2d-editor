---
id: TASK-60
title: 'Conectar animacion y logica: cambio de clip y eventos temporizados'
status: To Do
assignee: []
created_date: '2026-12-12T23:26:02Z'
labels: []
dependencies:
  - TASK-59
ordinal: 60000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: cambiar de clip mediante una intencion real de logica y consumir eventos temporizados de un marcador del clip. PreviewActuatorOutput::SetAnimation ya existe como intencion; esta tarea lo conecta con un actuador registrado y un consumidor que reproduce el clip, y define la semantica temporal al pausar, repetir y cruzar un marcador con un salto temporal grande. No amplia la creacion de SceneInstance desde UI. Depende de B20-04. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-05.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una intencion de logica cambia el clip en runtime a traves de SetAnimation conectado a un actuador registrado con consumidor real.
- [ ] #2 Un marcador temporizado emite un evento consumible por la logica existente, con semantica definida y probada al pausar, al repetir y al cruzar con un salto temporal grande.
- [ ] #3 La aceptacion comprueba comportamiento observable (clip reproducido y evento recibido), no solo la existencia de tipos o funciones.
- [ ] #4 Sin clip o sin actuador registrado el comportamiento es explicito (no-op diagnosticado), nunca un cambio silencioso.
<!-- AC:END -->
