---
id: TASK-133
title: >-
  Legibilidad por contraste y targets: Validation, panel IA, cabeceras y botones
  pequenos
status: Done
assignee: []
created_date: '2026-12-16T12:41:41Z'
updated_date: '2026-12-25T09:19:17Z'
labels:
  - ux
  - gui
  - a11y
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 133000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos TASK-129: D5 (defecto media) detalle de Validation Center ilegible texto oscuro sobre oscuro (22-validation-1920.png); F2 (friccion media) panel IA con pestanas de modo concatenadas, etiquetas oscuras y input URL blanco inconsistente (23-ai-panel-1920.png); F10 encabezados Tilesets/Authoring en azul palido sobre claro (21-tileset-toggle-1920.png); F11 cabecera de Project Asset Browser con acciones concatenadas (25-floating-1920.png); F4 (friccion baja) targets <24px extendidos: dock collapse/close 20x20, Float 20px, Move 17px, jump-to-source 12px, checkboxes clip 13x13, Import image 18px (mediciones measure-*.json). Alcance: tokens/CSS de esas superficies y tamanos minimos de targets interactivos (>=24px) sin redisenar layouts. Verificar: capturas antes/despues de cada superficie; axe del panel afectado sin nuevas violaciones; specs de esas superficies en verde.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Detalle de Validation legible (contraste AA) en captura
- [x] #2 Panel IA con pestanas separadas, etiquetas legibles e input URL consistente
- [x] #3 Cabeceras de tileset y acciones del asset browser separadas y legibles
- [x] #4 Targets interactivos de dock/inspector/estado >=24px o justificados en la tarea
- [x] #5 Specs de las superficies afectadas en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado: 0671478 (merge CSS con TASK-135 resuelto conservando ambos bloques).
- Verificacion visual supervisor: detalle Validation legible (14.35:1 medido por worker); 0 targets <24px en superficies medidas; 67 specs verdes (worker).
