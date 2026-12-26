---
id: TASK-539
title: Escena nueva vacia por defecto (o aviso explicito de copia)
status: In Progress
assignee: []
created_date: '2026-12-26T20:38:19Z'
updated_date: '2026-12-26T21:26:30Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 539000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-1 shot 45): la escena nueva nace clonando las entidades de la actual sin avisar; el dialogo solo pide Scene name. Esperado: vacia, o copia ofrecida explicitamente.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Crear escena produce escena vacia salvo que el usuario elija copiar contenido
- [ ] #2 El dialogo nombra la eleccion en lenguaje claro, sin jerga
<!-- AC:END -->
