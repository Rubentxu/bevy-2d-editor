---
id: TASK-389
title: Censo y destino de los 64 worktrees detached sin rama
status: Done
assignee: []
created_date: '2026-12-25T09:37:16Z'
updated_date: '2026-12-25T10:01:20Z'
labels:
  - infra
dependencies: []
priority: medium
ordinal: 389000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residual de TASK-348: tras eliminar los 43 worktrees con rama integrada (equivalencia de parche), quedan 64 worktrees detached en .muse/worktrees (252G) mas 11 con commits sin equivalente y 2 sucios con rama. Para cada detached: determinar si su HEAD esta integrado en origin/main (ancestro literal o equivalencia de parche del sha), si esta limpio, sin proceso vivo con cwd dentro y sin actividad reciente. Solo con las cuatro condiciones verificadas en el acto cabe eliminarlo (la rama no existe: verificar antes que ningun commit unico se perderia, o registrar el sha). Los que no cumplan quedan censados con su causa. Otra sesion puede estar usando arboles: ante cualquier duda, conservar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Censo completo de los 64 detached con veredicto por worktree (integrado/conservado + causa)
- [x] #2 Eliminados solo los que cumplen las cuatro condiciones; espacio liberado registrado
- [x] #3 Commit unico en HEAD de cualquier conservado queda registrado
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Censo completo en docs/worktree-detached-census-task389.md (2115f27): 78->60 registros. Eliminados 18 (patch-equivalentes, limpios, 208-220h inactivos; 4.21GiB). Conservados 46: 41 recientes de la sesion viva del 24-dic (candidatos tras 72h), 8 no integrados con commit unico registrado, 2 sucios. Umbral de actividad declarado: 72h por mtime del arbol.
<!-- SECTION:FINAL_SUMMARY:END -->
