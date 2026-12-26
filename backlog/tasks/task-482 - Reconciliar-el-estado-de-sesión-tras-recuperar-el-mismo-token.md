---
id: TASK-482
title: Reconciliar el estado de sesión tras recuperar el mismo token
status: Done
assignee: []
created_date: '2026-12-26T10:01:49Z'
updated_date: '2026-12-26T11:15:27Z'
labels:
  - deuda-tecnica
  - r10-backlog
  - area:frontend
  - clase:task
  - oleada:r10-backlog
dependencies: []
priority: high
type: task
ordinal: 482000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R10-B · TASK-462, 463. scene-state-controller.ts:256–267. Prueba Node reproducida con token igual y aviso persistente. Evidencia y alcance completo: paquete Bevy-2D-R10-backlog.zip, plan.md apartado R10-B y anexos. Oleada consolidada R9+R10: las 12 de R9 ya estan en el tablero como TASK-469..480.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Desde observación válida provocar contención, conservar documento y avisar una vez. Recuperar sin mutar ni cambiar token y borrar aviso
- [x] #2 Tras error persistente el dato se conserva con estado explícito; deduplicar notificaciones, rechazar parejas antiguas y conservar Empty legítimo
- [x] #3 Mantener consulta escalar sin clonar en ruta sana; solo releer observación completa al recuperar o cambiar revisión
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: SCENE-OBSERVATION PASS 211 aserciones sobre 61a3924. Residuo de TASK-462 reproducido: tras contencion, con el mismo token recuperado no releia y el aviso busy persistia; ahora checkRevision relee la observacion completa solo mientras haya error expuesto, ruta sana sigue escalar sin clonar. Sin navegador/WASM real contra bloqueo de sesion real: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
