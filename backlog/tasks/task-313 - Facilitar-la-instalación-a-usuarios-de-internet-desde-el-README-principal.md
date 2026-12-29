---
id: TASK-313
title: Facilitar la instalación a usuarios de internet desde el README principal
status: Done
assignee: []
created_date: '2026-12-24T15:49:08Z'
updated_date: '2026-12-25T09:19:40Z'
labels:
  - distribution
  - docs
  - area:docs
  - clase:docs
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-312
references:
  - docs/distribution-plan.md
priority: high
type: docs
ordinal: 313000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El candidato de distribución existe pero el README raíz no enlaza ninguna descarga: un usuario nuevo tiene que deducir que la release vive en GitHub Releases. Añadir una sección breve de instalación/descarga en el README principal: enlace a la última release, descarga y verificación SHA256 del tarball native (bin/ a PATH) y del bundle web (servidor estático local), plataformas cubiertas hoy (x86_64-unknown-linux-gnu) sin afirmar compatibilidad no probada, y nota de que el editor es web (no hay binario de escritorio). Comandos copiables y verificados contra los nombres reales de asset de v0.110.12.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El README raíz enlaza la release y da los comandos de descarga+verificación+instalación de ambos tarballs, ejecutables tal cual
- [x] #2 La sección declara plataforma y límites honestos (solo Linux x86_64 probado; code-mode exige OpenSandbox) sin prometer macOS/Windows
<!-- AC:END -->
