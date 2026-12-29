---
id: TASK-749
title: >-
  chore(quality): rebaseline clippy-ratchet tras split de preview_runtime
  (TASK-744)
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T01:04:49Z'
updated_date: '2026-12-29T01:05:02Z'
labels:
  - quality
  - release
dependencies: []
priority: high
ordinal: 749000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El stage clippy-ratchet del gate Contracts falla en la revision 1475c22: modo native reporta 4 pares nuevos (preview_composition.rs collapsible_if=2, type_complexity=6; preview_movement.rs collapsible_if=6, type_complexity=4) y 2 huerfanos (preview_runtime.rs collapsible_if max=16, type_complexity max=10). Causa: TASK-744 (dd75328) dividio preview_runtime.rs en nuevos ficheros despues de que TASK-746 midiera el baseline en 405f96d; los totales bajan (collapsible_if 16->8, type_complexity 10->10). Hay que remedir los 3 modos (native, wasm, no-bevy) en el arbol limpio y actualizar tools/archcheck/clippy-ratchet-baseline.json re-clavando las entradas a los ficheros actuales, sin bump ceremonial y sin ocultar deuda real.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 node tools/archcheck/clippy-ratchet.mjs --mode native --run, --mode wasm --run y --mode no-bevy --run terminan exit 0 (0 new, 0 increased) en worktree limpio.
- [ ] #2 clippy-ratchet-baseline.json actualizado: entradas huerfanas de preview_runtime.rs (collapsible_if/type_complexity) re-clavadas a preview_composition.rs/preview_movement.rs con max medidos; sin duplicados; validateBaseline sin problemas.
- [ ] #3 El campo method documenta la remedicion y la causa (TASK-744 tras baseline de TASK-746 en 405f96d).
- [ ] #4 cd tools/archcheck && npm run check && npm test exit 0.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T01:05:02Z

---

Reserva mcode-goal: fallo del stage clippy-ratchet del gate Contracts en main 1475c22 por deriva de claves del baseline tras TASK-744 (split preview_runtime.rs). Remedicion de los 3 modos y actualizacion de clippy-ratchet-baseline.json en worktree aislado /var/tmp/mcode-749. No duplicar.

---
<!-- COMMENTS:END -->
