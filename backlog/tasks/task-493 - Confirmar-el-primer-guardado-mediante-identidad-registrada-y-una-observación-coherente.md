---
id: TASK-493
title: >-
  Confirmar el primer guardado mediante identidad registrada y una observación
  coherente
status: Done
assignee: []
created_date: '2026-12-26T14:04:39Z'
updated_date: '2026-12-26T14:48:27Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:frontend
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: high
type: task
ordinal: 493000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
UI-R11-C / R11-N5: useScenes.ts:88–147, useSceneHandlers.ts:733–831,1356–1458. Refresh puede retornar antes de cola trailing y una resolución por nombre confunde título con identidad. Modelar provisional/registered de forma discriminada y no inferir destino persistido. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-D y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Lectura previa en vuelo y Save: no devolver éxito hasta observar identidad registrada y estado persistido, o devolver fallo tipado y preservar dirty.
- [x] #2 Igual nombre con ids diferentes y cambio de registro entre lecturas no eligen destino por heurística; una pestaña provisional no se duplica.
- [x] #3 Ctrl+S y guardar-al-cambiar comparten política de primer nombre y Cancel; guardar/reabrir real conserva documento.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 96aac16 (worker: matriz pura 44/44, spec real 2 passed con gemelo de mismo titulo, regresiones 488/454/458 verdes). La reconciliacion adoptaba por nombre la primera entrada homonima y refresh resolvia sobre snapshot anterior: ahora identidad solo por id registrado devuelto, refresh espera la trailing y saveSceneByName confirma solo con id limpio y vigente. Pins de inventario para la sucesora de la oleada; spec TASK-138 no corrida, declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
