---
id: TASK-753
title: 'fix(lint): ignorar wasm generado en eslint-ratchet'
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T03:02:50Z'
updated_date: '2026-12-29T03:03:06Z'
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
- [ ] #1 tools/archcheck/eslint-ratchet.mjs ignora la salida generada frontend/src/wasm/ (comentario breve y exclusion explicita alineada con .gitignore/.eslintignore) sin alterar el escaneo de codigo autorado ni el baseline.
- [ ] #2 Test de regresion en tools/archcheck/eslint-ratchet.test.mjs: un .d.ts generado en frontend/src/wasm/ con /* eslint-disable */ no suma deuda (0 entradas) mientras los disables de codigo autorado siguen contandose; el test falla con el codigo previo y pasa con el arreglo.
- [ ] #3 Con el arbol wasm real copiado de /var/tmp/mcode-final/frontend/src/wasm (gitignored, retirado despues): node tools/archcheck/eslint-ratchet.mjs exit 0 (OK, sin 8 NEW); node --test tools/archcheck/eslint-ratchet.test.mjs exit 0; cd tools/archcheck && npm test exit 0.
- [ ] #4 Solo se modifican tools/archcheck/eslint-ratchet.mjs y tools/archcheck/eslint-ratchet.test.mjs (sin cambios en baseline, produccion ni Rust); evidencia registrada en Backlog e integrada y publicada en origin/main.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T03:03:06Z

---

Reserva mcode-goal: fallo del gate Contracts run 8 (frontend-static-gates) por 8 entradas NEW disable:<rule> en los .d.ts generados de frontend/src/wasm que wasm-artifact crea antes del lint; el directorio es gitignored y esta en .eslintignore pero scanInlineDisables no lo excluye. Se excluye la salida generada en eslint-ratchet con test de regresion; worktree aislado /var/tmp/mcode-753. No duplicar.

---
<!-- COMMENTS:END -->
