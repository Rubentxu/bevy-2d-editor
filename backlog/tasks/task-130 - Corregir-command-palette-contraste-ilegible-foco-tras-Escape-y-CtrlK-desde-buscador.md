---
id: TASK-130
title: >-
  Corregir command palette: contraste ilegible, foco tras Escape y Ctrl+K desde
  buscador
status: Done
assignee: []
created_date: '2026-12-16T12:41:24Z'
updated_date: '2026-12-25T09:19:22Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:bug
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: bug
ordinal: 130000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos TASK-129: D1 (defecto alta) titulos de comando en gris oscuro sobre azul marino, ilegibles salvo fila seleccionada (evidencia /tmp/ux-audit-129/44-palette-800.png, 44-palette-1280.png); F8 foco queda en BODY tras cerrar palette con Escape en una secuencia (run-supp.log; TASK-95 AC2 exige retorno al invocador); F9 Ctrl+K no abre la palette con foco en el input de busqueda global (13-palette-1920.png). Alcance: componente command palette y su guard de atajo global. Verificar: captura 800/1280 legible (contraste AA en titulos y subtitulos), Escape devuelve foco al invocador, Ctrl+K abre desde el buscador o el guard queda documentado en UI, specs de palette verdes.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Titulos y subtitulos de la lista legibles a 800 y 1280 (captura antes/despues)
- [x] #2 Escape desde palette restaura foco al invocador (verificado en secuencia de la auditoria)
- [x] #3 Ctrl+K abre la palette tambien con foco en busqueda global, o el guard se muestra en la propia UI
- [x] #4 Specs de command palette en verde
<!-- AC:END -->

## Cierre (supervisor, 2026-12-16)
- Integrado 5871c1f. Verificacion visual del supervisor: after-palette-800.png legible (titulos/subtitulos AA en light; worker midio 16.1:1/6.6:1 light, 14.3:1/6.0:1 dark). F8/F9 con sonda del worker (foco restaurado, Ctrl+K desde buscador abre). Specs palette 25 + task95 4 verdes en worktree del worker (puerto dedicado por contencion 5173).
