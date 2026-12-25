---
id: TASK-389
title: Censo y destino de los 64 worktrees detached sin rama
status: In Progress
assignee: []
created_date: '2026-12-25T09:37:16Z'
updated_date: '2026-12-25T09:57:48Z'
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
- [ ] #1 Censo completo de los 64 detached con veredicto por worktree (integrado/conservado + causa)
- [ ] #2 Eliminados solo los que cumplen las cuatro condiciones; espacio liberado registrado
- [ ] #3 Commit unico en HEAD de cualquier conservado queda registrado
<!-- AC:END -->
