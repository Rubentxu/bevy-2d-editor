---
id: TASK-165
title: >-
  Spec fresca de drag de conexion al handle trigger de Translate (decision
  TASK-159)
status: In Progress
assignee: []
created_date: '2026-12-16T17:29:08Z'
updated_date: '2026-12-16T17:54:21Z'
labels: []
dependencies:
  - TASK-163
priority: medium
ordinal: 165000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivado D-T4 del spike TASK-159: ejecutar una spec Playwright fresca que arrastre con el raton el handle derecho del sensor hasta el nuevo handle trigger izquierdo de actuator.translate (tras TASK-163) y asevere la arista creada via onConnect/ConnectPorts, mas la desconexion por arrastre inverso si el informe la prescribe. Receta preparada en /tmp/ux-fix-159/drag-connect-recipe.ts.txt (del spike; si /tmp ya no existe, reconstruirla desde el informe). Es la evidencia falsable que el spike declaro no haber re-ejecutado. Config playwright propia (patron task138, puerto dedicado) y cableado al gate PipelineK por el supervisor al integrar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La spec arrastra handles reales por la GUI y asevera la arista sensor->trigger de Translate creada (y desconexion si aplica)
- [ ] #2 La spec corre verde SOLO bajo bld e2e con su config dedicada
<!-- AC:END -->
