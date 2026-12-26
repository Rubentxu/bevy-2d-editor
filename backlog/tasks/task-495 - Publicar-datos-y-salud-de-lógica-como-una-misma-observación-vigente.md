---
id: TASK-495
title: Publicar datos y salud de lógica como una misma observación vigente
status: Done
assignee: []
created_date: '2026-12-26T14:04:58Z'
updated_date: '2026-12-26T14:48:28Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:frontend
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: medium
type: task
ordinal: 495000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
UI-R11-E: useLogicGraph.ts:186–200,247–301. Salud global y payload local en cada hook; la respuesta anterior puede modificar diagnóstico y repetir lecturas. Reusar gateway y epoch de conexión; medir recuentos antes de compartir caché. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-F y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Dos consumidores ven el mismo dato y salud; respuesta obsoleta no limpia error reciente. Empty/unavailable/failure se distinguen por tipo.
- [x] #2 Medir hits de bridge por disparador; compartir single-flight solo cuando el perfil confirme duplicación. Sin caché global de datos arbitrarios.
- [x] #3 E-014: testigo real verifica acción efectiva, error no repetido y recuperación; las otras capacidades permanecen operativas.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre d9fafa5 (worker: 3 instancias montadas hacian 3 lecturas por recurso y una respuesta lenta exitosa limpiaba un fallo reciente dejando App e Inspector divergentes). Ahora observacion unica {datos,salud} por recurso publicada atomicamente con lectura compartida en vuelo y secuencia por recurso. Conteos y latencia medidos por el worker en su resultado.
<!-- SECTION:FINAL_SUMMARY:END -->
