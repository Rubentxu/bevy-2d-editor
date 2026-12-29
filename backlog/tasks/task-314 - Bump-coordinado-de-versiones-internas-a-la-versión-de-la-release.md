---
id: TASK-314
title: Bump coordinado de versiones internas a la versión de la release
status: Done
assignee: []
created_date: '2026-12-24T15:49:16Z'
updated_date: '2026-12-25T09:19:32Z'
labels:
  - distribution
  - release
  - area:tooling
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
references:
  - docs/distribution-plan.md
priority: medium
type: task
ordinal: 314000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Desajuste §3 del plan: el tag va por v0.110.x pero el workspace declara 0.109.0, cada crate 0.1.0, frontend/package.json 0.0.0 y ai-proxy ni expone --version; los binarios clap reportan 0.1.0 pese a estar en v0.110.12. Decidir y ejecutar el bump coordinado (workspace + crates + frontend + atributo version en ai-proxy y demás binarios sin él) o publicar 0.1.0 como decisión consciente registrada. BUILD-INFO.txt ya vincula bytes↔commit; esto cierra la identidad visible para el usuario.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 --version de los 8 binarios y los manifiestos coinciden con la versión de release, o la discrepancia queda aceptada por decisión registrada en la tarea
- [x] #2 Los tests focales de manifiestos/build afectados pasan y el pipeline de release sigue en verde
<!-- AC:END -->
