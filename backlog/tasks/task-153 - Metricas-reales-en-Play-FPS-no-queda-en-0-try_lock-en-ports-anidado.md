---
id: TASK-153
title: 'Metricas reales en Play: FPS no queda en 0 (try_lock en ports anidado)'
status: Done
assignee: []
created_date: '2026-12-16T16:02:37Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - bug
  - metrics
  - play
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 153000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: HUD marca 0 FPS/metricas en Play aunque anima (F-12). Causa real segun goldfish (refuta la del informe): las metricas se calculan cada >=0.5s (preview_runtime.rs:2856) pero la escritura anidada bajo el lock de sesion pierde por try_lock (ports.rs:193). Arreglar la escritura sin romper el contrato de locks. Criterio: en Play el HUD muestra FPS/rebuild reales y cambian con la escena.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Play se muestran FPS y metricas reales (>0 y variables)
- [ ] #2 Tests de metricas/puertos en verde
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado c2f49e4: metricas FPS publicadas con el guard retenido; verificado HUD FPS 6 en Play. Causa historica registrada como no confirmada.
<!-- SECTION:NOTES:END -->
