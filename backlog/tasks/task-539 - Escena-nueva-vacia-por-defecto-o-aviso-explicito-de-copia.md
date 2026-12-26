---
id: TASK-539
title: Escena nueva vacia por defecto (o aviso explicito de copia)
status: Done
assignee: []
created_date: '2026-12-26T20:38:19Z'
updated_date: '2026-12-26T21:43:06Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 539000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-1 shot 45): la escena nueva nace clonando las entidades de la actual sin avisar; el dialogo solo pide Scene name. Esperado: vacia, o copia ofrecida explicitamente.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear escena produce escena vacia salvo que el usuario elija copiar contenido
- [x] #2 El dialogo nombra la eleccion en lenguaje claro, sin jerga
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 042244f (worker: spec 1 passed vacia/copia, regresion 537 verde). La captura de auditoria era el robo de foco pre-TASK-537, no una copia real: Rust ya creaba vacio. Ahora el dialogo nombra la eleccion: desmarcado = escena vacia; marcado = copia explicita (scene_create_copy). Ruta diferida con copia tipada sin E2E y vias rapidas sin dialogo: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
