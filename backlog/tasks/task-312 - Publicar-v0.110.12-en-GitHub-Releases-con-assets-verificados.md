---
id: TASK-312
title: Publicar v0.110.12 en GitHub Releases con assets verificados
status: Done
assignee: []
created_date: '2026-12-24T15:48:59Z'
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
priority: high
type: task
ordinal: 312000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Ejecutar §9 del plan de distribución: reconstruir el candidato con árbol limpio (just release sobre HEAD pusheado), crear el tag v0.110.12 en ese commit y publicar la GitHub Release con los assets expresos (tarball native, tarball web y SHA256SUMS; nunca el ZIP de workspace a mano). Verificación remota obligatoria: lista exacta de assets, hashes contra dist/SHA256SUMS y smoke desde los bytes DESCARGADOS de la release (scripts/verify-release-candidate.sh), declarando el SKIP funcional de code-mode sin OpenSandbox. PUBLISHED no equivale a CERTIFIED.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 gh release view v0.110.12 muestra exactamente los 2 tarballs y SHA256SUMS como assets, con tag en el commit reconstruido limpio
- [x] #2 Los hashes descargados coinciden con SHA256SUMS y el smoke desde bytes remotos termina PASS con solo el SKIP declarado de code-mode
<!-- AC:END -->
