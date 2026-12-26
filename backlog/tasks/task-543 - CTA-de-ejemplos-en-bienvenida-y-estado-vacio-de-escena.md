---
id: TASK-543
title: CTA de ejemplos en bienvenida y estado vacio de escena
status: Done
assignee: []
created_date: '2026-12-26T20:38:53Z'
updated_date: '2026-12-26T21:50:31Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 543000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-1 shots 00/09/49): primer uso aterriza en escena vacia sin guia; los ejemplos existen y cargan completos pero estan escondidos en File y el tour no los menciona.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Bienvenida y/o estado vacio de escena ofrecen abrir un ejemplo con un clic
- [x] #2 El ejemplo abierto es navegable y el tour menciona la opcion
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 29f4520. Bienvenida y estado vacio sin guia y ejemplos escondidos en File. Ahora ambas superficies ofrecen abrir un ejemplo con un clic reutilizando handleOpenSample con su guardia de TASK-538 (sin bypass). Spec focal segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
