---
id: TASK-493
title: >-
  Confirmar el primer guardado mediante identidad registrada y una observación
  coherente
status: In Progress
assignee: []
created_date: '2026-12-26T14:04:39Z'
updated_date: '2026-12-26T14:33:28Z'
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
- [ ] #1 Lectura previa en vuelo y Save: no devolver éxito hasta observar identidad registrada y estado persistido, o devolver fallo tipado y preservar dirty.
- [ ] #2 Igual nombre con ids diferentes y cambio de registro entre lecturas no eligen destino por heurística; una pestaña provisional no se duplica.
- [ ] #3 Ctrl+S y guardar-al-cambiar comparten política de primer nombre y Cancel; guardar/reabrir real conserva documento.
<!-- AC:END -->
