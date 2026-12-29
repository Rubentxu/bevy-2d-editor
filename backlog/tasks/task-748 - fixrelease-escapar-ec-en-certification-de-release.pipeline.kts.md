---
id: TASK-748
title: 'fix(release): escapar $ec en certification de release.pipeline.kts'
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T00:50:55Z'
updated_date: '2026-12-29T00:51:07Z'
labels:
  - release
  - quality
dependencies: []
priority: high
ordinal: 748000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El gate Contracts falla en pipelines-validate: pipelines/release/release.pipeline.kts linea 118 no compila con Kotlin (3 errores Unresolved reference 'ec'). La cadena Kotlin contiene referencias de plantilla a ec en lugar de '$ec' literal. Corregir el escapado para que la cadena shell renderizada sea: bash scripts/certify-candidate.sh "$(cat dist/.candidate-dir)"; ec=$?; [ $ec -eq 0 ] || [ $ec -eq 3 ] || exit $ec
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 pipelinek validate --compile-only pipelines/release/release.pipeline.kts termina con VALIDATION SUCCESSFUL y exit 0.
- [ ] #2 La cadena shell del stage certification conserva la semantica: ec=$?; [ $ec -eq 0 ] || [ $ec -eq 3 ] || exit $ec (sin referencias de plantilla Kotlin a ec).
- [ ] #3 pipelinek validate --compile-only de full, quick, contracts, performance y release terminan con exit 0.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T00:51:07Z

---

Reserva mcode-goal: bloqueo del gate Contracts detectado en revision 8a71aa2 (stage pipelines-validate). Fix acotado solo en pipelines/release/release.pipeline.kts; worktree aislado /var/tmp/mcode-748. No duplicar.

---
<!-- COMMENTS:END -->
