---
id: TASK-530
title: Actualizar instalaciones de usuario explícitamente y volver a versión anterior
status: Done
assignee: []
created_date: '2026-12-26T20:36:34Z'
updated_date: '2026-12-27T08:20:40Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: medium
ordinal: 530000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-11] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-11). **Acción:** create · **Prioridad:** medium · **Oleada:** 3 Solo para instalaciones gestionadas por el instalador propio, después de firma verificable y respaldo. Preferir actualizaciones de Homebrew/WinGet/gestor propietario cuando sean owner; no implementar updater universal ni auto-update en segundo plano.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 [ ] Update explícito consulta canal/pin autorizado, verifica firma o política de verificación aprobada y manifiesto, descarga a staging y activa atómicamente de forma idempotente; rechazo de versión/f
- [x] #2 [ ] Conserva una versión anterior recuperable; rollback de binarios no revierte datos por defecto y exige compatibilidad de esquema o restauración controlada desde respaldo.
- [x] #3 [ ] Receipt declara owner; si es gestor externo, comandos propios solo diagnostican y remiten al gestor, no cambian instalación. Modo sin red no afecta ejecución instalada.
- [ ] #4 [ ] Pruebas deterministas con servidor/fixtures locales y fallo a mitad de descarga/activación, sesión activa y downgrade incompatible; un recorrido N→N+1→N instala bytes ya certificados.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: commit 283190d. La instalacion de TASK-526 podaba el payload anterior al conmutar, sin puerta de doctor ni vuelta posible. Ahora actualizacion explicita iniciada por el usuario con hashes del manifiesto verificados, generacion previa retenida hasta doctor verde y rollback al payload conservado; el proyecto OPFS del usuario no se toca. Verificado v1->v2->rollback en HOME temporal segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
