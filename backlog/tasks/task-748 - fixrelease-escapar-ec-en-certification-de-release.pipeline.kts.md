---
id: TASK-748
title: 'fix(release): escapar $ec en certification de release.pipeline.kts'
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T00:50:55Z'
updated_date: '2026-12-29T00:54:25Z'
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
- [x] #1 pipelinek validate --compile-only pipelines/release/release.pipeline.kts termina con VALIDATION SUCCESSFUL y exit 0.
- [x] #2 La cadena shell del stage certification conserva la semantica: ec=$?; [ $ec -eq 0 ] || [ $ec -eq 3 ] || exit $ec (sin referencias de plantilla Kotlin a ec).
- [x] #3 pipelinek validate --compile-only de full, quick, contracts, performance y release terminan con exit 0.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-748 (bloqueo del gate Contracts en revision 8a71aa2, stage pipelines-validate). Fix en commit 08dd7c0 (aplicado a main): pipelines/release/release.pipeline.kts:118 pasaba \\$ a $ en Kotlin; ahora $ escapa los literales de shell: ec=$?; [ $ec -eq 0 ] || [ $ec -eq 3 ] || exit $ec. Evidencia de compilacion Kotlin 2.4.10 (pipelinek 0.103.0): el literal antiguo reproducia los 3 errores unresolved reference 'ec' (cols 103/122/144); el nuevo compila exit 0 e imprime: bash scripts/certify-candidate.sh "$(cat dist/.candidate-dir)"; ec=$?; [ $ec -eq 0 ] || [ $ec -eq 3 ] || exit $ec. Validaciones en worktree /var/tmp/mcode-748 sobre 08dd7c0: pipelinek validate --compile-only pipelines/release/release.pipeline.kts -> VALIDATION SUCCESSFUL exit 0; full, quick, contracts y performance -> VALIDATION SUCCESSFUL exit 0. Semantica shell intacta (tolera exit 0 o 3 del certificador, propaga el resto).
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T00:51:07Z

---

Reserva mcode-goal: bloqueo del gate Contracts detectado en revision 8a71aa2 (stage pipelines-validate). Fix acotado solo en pipelines/release/release.pipeline.kts; worktree aislado /var/tmp/mcode-748. No duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Corregido el escapado Kotlin de la linea 118 de release.pipeline.kts: la cadena shell renderizada es ahora ec=$?; [ $ec -eq 0 ] || [ $ec -eq 3 ] || exit $ec y los cinco pipelines validan compile-only con exit 0.
<!-- SECTION:FINAL_SUMMARY:END -->
