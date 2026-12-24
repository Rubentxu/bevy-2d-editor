---
id: TASK-360
title: 'Doble bienvenida: el modal reaparece tras Skip sin marcar Don''t show again'
status: In Progress
assignee: []
created_date: '2026-12-24T19:38:37Z'
updated_date: '2026-12-24T19:39:56Z'
labels:
  - ux
dependencies: []
priority: medium
ordinal: 360000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real: primer arranque muestra modal Welcome to Bevy 2D Editor sin aspa (solo Skip/Take the tour); al saltarlo aparece una segunda barra Welcome con Dismiss. Si no se marca Dont show again el modal reaparece en la siguiente carga; marcandolo desaparece. Dos sistemas de onboarding solapados. Hay que dejar una sola bienvenida cuyo Skip/Dismiss deje claro si volvera a salir, con persistencia coherente por usuario.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Hay una sola superficie de bienvenida en el primer arranque
- [ ] #2 Tras Skip o Dismiss, la bienvenida no reaparece en la siguiente carga salvo que quede explicitado en el propio control
<!-- AC:END -->
