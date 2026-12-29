---
id: TASK-755
title: 'style(frontend): aplicar prettier a los ficheros con deriva de formato'
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T03:57:43Z'
updated_date: '2026-12-29T04:00:33Z'
labels:
  - quality
  - frontend
dependencies: []
priority: high
ordinal: 755000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El gate Contracts run 10 (revision 13bbbdb) supero 20 etapas (incluida editor-bevy-tests) y eslint-ratchet (sh-2 OK: baseline=86 known=86 new=0) y fallo en frontend-static-gates sh-3 (npm run format:check = prettier --check src/**/*.{ts,tsx}) con Code style issues found in 27 files. El glob directo de Prettier (citado, sin expansion de shell) marca 29 ficheros: los 27 del script mas src/App.tsx y src/engine-bridge.ts, que el glob sin globstar de bash no alcanza. Es deriva de formato de cambios recientes (ficheros tocados por TASK-518/550/628/699 etc.) sin ejecutar prettier, no un cambio de configuracion (frontend/.prettierrc ya existia; prettier 3.9.6 del node_modules). Remediacion mecanica: aplicar npx prettier --write con la config del repo a los 29 ficheros listados por npx prettier --list-different src/**/*.{ts,tsx}; sin editar configuracion, scripts ni semantica. Verificar format:check, prettier citado, lint (eslint-ratchet), tsc --noEmit y el tsc estricto de sh-5 con los .js/.d.ts generados de wasm copiados temporalmente (gitignored).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Los 29 ficheros con deriva (npx prettier --list-different src/**/*.{ts,tsx}) quedan formateados con la config del repo; solo cambios de formato, sin editar configuracion, scripts, baseline ni semantica.
- [x] #2 En worktree limpio con node_modules enlazados: npm run format:check exit 0 y npx prettier --check src/**/*.{ts,tsx} exit 0; npm run lint (eslint-ratchet) exit 0 con new=0.
- [x] #3 Con los artefactos generados de wasm copiados temporalmente (solo .js y .d.ts, gitignored, retirados despues) y tras npx prettier --write src/wasm/*.d.ts: npx tsc --noEmit exit 0 y el comando tsc estricto de sh-5 exit 0; git status solo muestra los 29 ficheros formateados.
- [x] #4 Evidencia registrada en Backlog y cambios integrados y publicados en origin/main.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-755 (gate Contracts run 10, revision 13bbbdb: 20 etapas verdes incluyendo editor-bevy-tests completa y eslint-ratchet sh-2 OK new=0; fallo en frontend-static-gates sh-3 npm run format:check con 27 ficheros). El glob directo de Prettier citado marcaba 29 (los 27 mas src/App.tsx y src/engine-bridge.ts no alcanzados por el glob sin globstar de bash); deriva de formato de cambios recientes sin ejecutar prettier, no cambio de configuracion (frontend/.prettierrc y prettier 3.9.6). Remediacion en commit 39049dd (worker 293edaf): npx prettier --write con la config del repo sobre los 29 ficheros de frontend/src, solo cambios de formato (29 files, 1105 inserciones, 756 borrados). Mensaje chore(frontend) en lugar de style(frontend) porque el hook git-control deniega el tipo style (GCTL-CONV-002); sin bypasses. Verificacion en /var/tmp/mcode-755 (PATH sin shims .minimax, TMPDIR=/var/tmp/mcode-verify-tmp, node_modules enlazados): npx prettier --list-different previo 29; npm run format:check exit 0 (All matched files use Prettier code style); npx prettier --check src/**/*.{ts,tsx} exit 0; npm run lint (eslint-ratchet) exit 0 con 303 debt, baseline=86, known=86, new=0, increased=0, orphans=0; simulacion de la etapa con artefactos wasm .js/.d.ts copiados temporalmente desde /var/tmp/mcode-final (gitignored, retirados despues): npx prettier --write src/wasm/*.d.ts exit 0, npx tsc --noEmit exit 0, tsc estricto de sh-5 exit 0; git diff/status solo los 29 ficheros de frontend/src (mas symlinks node_modules preexistentes no commiteados); configuracion, scripts, baseline y Rust sin cambios. Siguiente paso: relanzar gate Contracts completo sobre la revision integrada.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T03:58:02Z

---

Reserva mcode-goal: gate Contracts run 10 fallo en frontend-static-gates sh-3 (prettier --check) con 27 ficheros (29 con el glob directo) por deriva de formato en fuentes frontend; eslint-ratchet ya pasa tras TASK-753. Se aplica prettier con la config del repo y se verifican lint, tsc normal y estricto con wasm generado temporal; worktree aislado /var/tmp/mcode-755. No duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Los 29 ficheros frontend con deriva prettier quedan formateados con la config del repo; format:check, prettier citado, eslint-ratchet y ambos tsc (normal y estricto de sh-5) verificados en verde, solo cambios de formato; integrado en main 39049dd y pendiente de gate Contracts completo.
<!-- SECTION:FINAL_SUMMARY:END -->
