---
id: TASK-165
title: >-
  Spec fresca de drag de conexion al handle trigger de Translate (decision
  TASK-159)
status: Done
assignee: []
created_date: '2026-12-16T17:29:08Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-163
priority: medium
type: task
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

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado 6c5a168 + cableado PipelineK (solo tests, sin cambio de producto): spec fresca de drag con raton real (tecnica TASK-73: handles por data-handleid, poll de boundingBox y de .react-flow__connection-path antes de soltar; nunca centros de nodo ni eventos sinteticos). Grafo desde cero por GUI (paleta sensor.key_pressed + actuator.translate/Set Position): arista pressed->trigger aseverada con from/to exactos via get_logic_graph, desconexion por la via implementada (clic en la arista + toolbar, TASK-81; el producto no implementa onReconnect ni arrastre inverso, y el informe F6 no lo prescribe), reconexion y persistencia tras reload con los mismos ids. Corrida verde SOLO bajo bld e2e: 1 passed (1.1m), sin page errors; las dos primeras corridas murieron en arranque en frio del worktree (compilacion WASM), no en el gesto. Capturas /tmp/ux-fix-165/ verificadas (during-drag: linea de conexion visible entre handles). Observacion honesta -> TASK-168: tras soltar, el trazo de la arista persistida no se ve en las capturas aunque el DOM contiene .react-flow__edge y el bridge asevera la arista (mismo fenomeno visible en capturas de TASK-163/156: render previo de todas las aristas logicas, no del handle trigger). Criterio F6 del spike cumplido en fresco.
<!-- SECTION:NOTES:END -->
