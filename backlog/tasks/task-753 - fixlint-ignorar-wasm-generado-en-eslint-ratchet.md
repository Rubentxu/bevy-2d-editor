---
id: TASK-753
title: 'fix(lint): ignorar wasm generado en eslint-ratchet'
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T03:02:50Z'
updated_date: '2026-12-29T03:06:48Z'
labels:
  - quality
  - testing
  - frontend
dependencies: []
priority: high
ordinal: 753000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El gate Contracts (run 8, revision 86bf5cb) supero 20 etapas hasta frontend-static-gates y fallo con eslint-ratchet: FAIL (8 new, 0 increased, 0 baseline problems). Las 8 entradas NEW son disable:<rule> (4 reglas del ratchet) en frontend/src/wasm/editor_application.d.ts y frontend/src/wasm/editor_application_bg.wasm.d.ts, generados por el stage wasm-artifact inmediatamente anterior (wasm-bindgen emite /* eslint-disable */ en la cabecera). Ese directorio es salida generada y gitignored (frontend/src/wasm/ en .gitignore) y ya esta en frontend/.eslintignore, pero scanInlineDisables en tools/archcheck/eslint-ratchet.mjs recorre todo frontend/src y cuenta el disable generico como deuda nueva. La medicion baseline de TASK-746 se hizo sin el arbol wasm generado, por eso no estaba contemplado. No rebaselinear ni anadir entradas wasm al baseline: el arreglo correcto es que el ratchet ignore la salida generada frontend/src/wasm/ (al menos en el escaneo de directivas inline; coherencia con eslint que ya la ignora), manteniendo intacto el escaneo de codigo fuente autorado y anadiendo test de regresion.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 tools/archcheck/eslint-ratchet.mjs ignora la salida generada frontend/src/wasm/ (comentario breve y exclusion explicita alineada con .gitignore/.eslintignore) sin alterar el escaneo de codigo autorado ni el baseline.
- [x] #2 Test de regresion en tools/archcheck/eslint-ratchet.test.mjs: un .d.ts generado en frontend/src/wasm/ con /* eslint-disable */ no suma deuda (0 entradas) mientras los disables de codigo autorado siguen contandose; el test falla con el codigo previo y pasa con el arreglo.
- [x] #3 Con el arbol wasm real copiado de /var/tmp/mcode-final/frontend/src/wasm (gitignored, retirado despues): node tools/archcheck/eslint-ratchet.mjs exit 0 (OK, sin 8 NEW); node --test tools/archcheck/eslint-ratchet.test.mjs exit 0; cd tools/archcheck && npm test exit 0.
- [x] #4 Solo se modifican tools/archcheck/eslint-ratchet.mjs y tools/archcheck/eslint-ratchet.test.mjs (sin cambios en baseline, produccion ni Rust); evidencia registrada en Backlog e integrada y publicada en origin/main.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-753 (gate Contracts run 8, revision 86bf5cb, etapa frontend-static-gates: eslint-ratchet FAIL 8 new, 0 increased, 0 baseline problems tras 20 etapas verdes). Las 8 NEW eran disable:<rule> (4 reglas del ratchet) en frontend/src/wasm/editor_application.d.ts y editor_application_bg.wasm.d.ts, generados por wasm-artifact justo antes (wasm-bindgen emite /* eslint-disable */ en cabecera). Causa raiz: frontend/src/wasm/ es salida generada gitignored (.gitignore) y ya estaba en frontend/.eslintignore, pero scanInlineDisables en tools/archcheck/eslint-ratchet.mjs recorria todo frontend/src y contaba el disable generico como deuda nueva; la medicion baseline TASK-746 se hizo sin el arbol wasm generado. No se rebaselineo ni se anadieron entradas wasm al baseline. Remediacion en commit bf817c2 (worker 4595a4e): constante GENERATED_WASM_DIR=frontend/src/wasm y helper isGeneratedWasmFile; parseEslintJson descarta resultados de esa ruta generada y scanInlineDisables salta esos ficheros manteniendo intacto el escaneo autorado; test de regresion TASK-753 en eslint-ratchet.test.mjs cubriendo scanInlineDisables, gatherDebt y parseEslintJson. Verificacion en /var/tmp/mcode-753 (PATH sin shims .minimax, TMPDIR=/var/tmp/mcode-verify-tmp): reproduccion pre-fix con los .d.ts reales copiados de /var/tmp/mcode-final/frontend/src/wasm -> 283 violations + 28 disables = 311 debt, baseline=86 known=86 new=8 increased=0 orphans=0, FAIL exit 1; test nuevo en RED antes del arreglo (5 !== 1); post-fix con wasm presente -> 283 violations + 20 disables = 303 debt, baseline=86 known=86 new=0 increased=0 orphans=0, OK exit 0; node --test tools/archcheck/eslint-ratchet.test.mjs -> 7/7 pass exit 0; cd tools/archcheck && npm test -> archcheck tests all pass + 12 tests pasan, exit 0; retirado el arbol wasm temporal, ratchet sin el -> OK exit 0; git status solo los 2 ficheros permitidos (symlinks node_modules preexistentes no commiteados); baseline intacto. Integrado en main bf817c2 (el borrado staged ajeno de clippy-ratchet.test.mjs en el worktree principal quedo intacto). Siguiente paso: relanzar gate Contracts completo sobre la revision integrada.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T03:03:06Z

---

Reserva mcode-goal: fallo del gate Contracts run 8 (frontend-static-gates) por 8 entradas NEW disable:<rule> en los .d.ts generados de frontend/src/wasm que wasm-artifact crea antes del lint; el directorio es gitignored y esta en .eslintignore pero scanInlineDisables no lo excluye. Se excluye la salida generada en eslint-ratchet con test de regresion; worktree aislado /var/tmp/mcode-753. No duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
eslint-ratchet excluye la salida generada frontend/src/wasm (gitignored/eslint-ignored) del computo de deuda con test de regresion; pre-fix new=8 reproducido, post-fix new=0 OK con wasm real presente, 7/7 tests del ratchet y npm test de archcheck verdes, baseline sin cambios; integrado en main bf817c2 y pendiente de gate Contracts completo.
<!-- SECTION:FINAL_SUMMARY:END -->
