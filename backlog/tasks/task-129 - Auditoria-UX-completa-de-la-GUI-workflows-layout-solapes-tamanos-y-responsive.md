---
id: TASK-129
title: >-
  Auditoria UX completa de la GUI: workflows, layout, solapes, tamanos y
  responsive
status: In Progress
assignee: []
created_date: '2026-12-16T11:51:51Z'
updated_date: '2026-12-16T11:52:01Z'
labels:
  - ux
  - audit
  - gui
dependencies: []
priority: high
ordinal: 129000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Barrido sistematico de toda la interfaz en modo solo lectura (sin tocar producto): (1) recorridos de usuario completos por superficie — menubar, toolbar, jerarquia, inspector (todos los tipos de componente y sus campos), paneles dock/floating, dialogo de bienvenida/onboarding, command palette, grafo de logica, panel de tiles, navegador de assets, barra de estado, toasts, dialogos modales, panel de exportacion, editor de codigo; (2) en cada superficie: componentes solapados o mal colocados, mal dimensionados, texto cortado, desborde fuera de tarjetas/paneles (comprobar geometria via bounding boxes y scrollWidth>clientWidth), objetivos tactiles/raton minusculos, jerarquia visual rota; (3) responsive: viewports 1920x1080, 1280x720, 1024x600, 800x600 y paneles en anchos extremos (colapsados, minimos, maximizados), dock y floating en cada posicion; (4) flujos que se rompen: acciones sin respuesta visible, estados vacio/error/carga ausentes, foco perdido, orden de tabulacion incoherente en lo visible. Entregable: informe con hallazgos categorizados (defecto/friccion/responsive), severidad, superficie, evidencia (capturas en /tmp y mediciones DOM), sin editar nada. Los hallazgos se convierten despues en tareas de correccion en el backlog (regla del operador).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Informe completo con hallazgos categorizados y evidencia visual/DOM por hallazgo
- [ ] #2 Cobertura explicita de superficies y viewports auditados (matriz superficie x viewport)
- [ ] #3 Cero ediciones de producto; capturas y sondas desechables fuera de git
<!-- AC:END -->
