---
id: TASK-323
title: 'Reparar tools/docs-check: cwd en git tag y mensaje convencional en el fixture'
status: Done
assignee: []
created_date: '2026-12-24T17:04:41Z'
updated_date: '2026-12-24T19:34:44Z'
labels:
  - audit-2026-12
  - testing
dependencies: []
references:
  - docs/audit-2026-12-testing.md
priority: high
ordinal: 323000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Defecto destapado por TASK-292 al cablear por fin npm test de docs-check (nunca ejecutado antes, hallazgo H3): (1) check.ts:99 ejecuta git tag sin cwd, así que el test lee los tags del repo real (v0.110.12) en vez de los del fixture (esperaba v0.86.0) y el happy-path falla por regla 3; (2) el fixture hace git commit -m init (check.test.ts:27), que el wrapper git-control del entorno deniega por no ser convencional (GCTL-CONV-001), y como el wrapper sombrea a todo PATH el gate full real también lo golpea. Arreglo natural: cwd: root en ese execSync de check.ts y mensaje convencional (p. ej. chore: init) en el fixture. Sin tocar la lógica de reglas de check.ts salvo el cwd.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 npm test en tools/docs-check sale 0 (4/4 casos) en este entorno, sin shim diagnóstico
- [ ] #2 El stage docs-check del pipeline full queda verde en su comando focal (npm run check + npm test) y el inventario sigue en exit 0
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Auditoría 2026-12-24 (ejecutado): AC#2 está sin marcar aquí, pero se sostiene por TASK-324: en tools/docs-check sobre HEAD 31e9d0f, npm run check sale 0 (0,6 s) y npm test sale 0 (4 de 4, 6,4 s).
<!-- SECTION:NOTES:END -->
