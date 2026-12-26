---
id: TASK-461
title: Conservar el foco si falla su devolución a la sesión
status: Done
assignee: []
created_date: '2026-12-26T00:59:45Z'
updated_date: '2026-12-26T01:16:01Z'
labels:
  - deuda-tecnica
  - consolidacion-r8
  - area:session
  - clase:task
  - oleada:consolidacion-r8
dependencies: []
priority: high
type: task
ordinal: 461000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R8-C · TASK-337, TASK-439, TASK-441. scene_session.rs:211–288. Primero caracterizar la contención con una barrera determinista.
Origen: revision R8 (auditoria sobre 6ae2700, sondas en el paquete); hallazgos reproducidos por el auditor, no por ejecucion propia al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Forzar fallo de devolución tras éxito y tras error, verificando el propietario original
- [x] #2 Preservar escena e historial sin repetir mutaciones ni bloquear indefinidamente
- [x] #3 Aplicar, deshacer y rehacer dejan resultado inequívoco y recuperación verificable. Si se demuestra imposible el fallo documentar el invariante con prueba
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: scene_session_focus_writeback 11/11 sobre abf2b75. El fallo SI era alcanzable en nativo (sonda con barrera: exito perdido, error que implicaba nada cambio con sesion vacia, undo perdia escena+historial). Ahora take atomico peek+take, write-back como punto de commit con reintento acotado 250ms y FocusNotRestored tipado que devuelve el foco en el error sin repetir el comando; recuperacion restore_focused_scene. Alcance acotado: replace_active_doc/swap/discard/replace_with_empty quedan fuera del ancla (declarado por el worker).
<!-- SECTION:FINAL_SUMMARY:END -->
