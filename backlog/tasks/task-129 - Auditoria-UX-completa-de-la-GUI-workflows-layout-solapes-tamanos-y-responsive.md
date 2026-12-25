---
id: TASK-129
title: >-
  Auditoria UX completa de la GUI: workflows, layout, solapes, tamanos y
  responsive
status: Done
assignee: []
created_date: '2026-12-16T11:51:51Z'
updated_date: '2026-12-25T09:19:16Z'
labels:
  - ux
  - audit
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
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

## Cierre (supervisor, 2026-12-16)
- Informe: /tmp/ux-audit-129/informe.md (70 capturas, 59 mediciones DOM). Cobertura 1920/1280/1024/800 en superficie x viewport segun seccion 1.
- Hallazgos: 7 DEFECTO (D1 palette ilegible, D2 logic strip 320px, D3 menu contextual Escape, D4 recipe picker, D5 Validation detalle, D6 dock collapse secuencia, D7 Add Component desborde), 11 FRICCION (F1 banner, F2 panel IA, F3 code editor, F4 targets <24px, F5 truncacion, F6 vinetas export, F7 consola %c, F8 foco palette, F9 Ctrl+K, F10 headers palidos, F11 asset browser), 5 RESPONSIVE (R1 compacto, R2 welcome 800, R3 status bar, R4 cheatsheet 800, R5 truncacion ids).
- Verificacion del supervisor: D1 y D2 confirmadas visualmente en captura; auditoria sin elementos fuera de viewport ni scroll horizontal de documento en 54 medidas.
- Correcciones derivadas: TASK-130 (palette), TASK-131 (logic editor), TASK-132 (jerarquia/inspector), TASK-133 (contraste/targets), TASK-134 (dock/banner/code editor), TASK-135 (responsive), TASK-136 (fricciones menores), TASK-137 (superficies no verificadas).
