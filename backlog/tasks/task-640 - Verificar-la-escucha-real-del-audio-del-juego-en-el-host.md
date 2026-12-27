---
id: TASK-640
title: Verificar la escucha real del audio del juego en el host
status: To Do
assignee: []
created_date: '2026-12-27T21:09:26Z'
labels: []
dependencies: []
priority: medium
ordinal: 640000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-584 AC2 (reconciliación TASK-608): la escucha real quedó NOT_RUN audible en el cierre. Verificar que el audio del paquete suena en el host del usuario (o falla con causa visible), sin confundir síntesis headless con escucha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Escucha real ejecutada en host con salida de audio y resultado registrado, o fallo descrito con causa y recuperación.
- [ ] #2 La síntesis sin dispositivo se reporta como tal y nunca como escucha verificada.
<!-- AC:END -->
