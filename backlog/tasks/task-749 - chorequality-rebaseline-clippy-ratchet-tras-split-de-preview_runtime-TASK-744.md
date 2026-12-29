---
id: TASK-749
title: >-
  chore(quality): rebaseline clippy-ratchet tras split de preview_runtime
  (TASK-744)
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T01:04:49Z'
updated_date: '2026-12-29T01:10:21Z'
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
- [x] #1 node tools/archcheck/clippy-ratchet.mjs --mode native --run, --mode wasm --run y --mode no-bevy --run terminan exit 0 (0 new, 0 increased) en worktree limpio.
- [x] #2 clippy-ratchet-baseline.json actualizado: entradas huerfanas de preview_runtime.rs (collapsible_if/type_complexity) re-clavadas a preview_composition.rs/preview_movement.rs con max medidos; sin duplicados; validateBaseline sin problemas.
- [x] #3 El campo method documenta la remedicion y la causa (TASK-744 tras baseline de TASK-746 en 405f96d).
- [x] #4 cd tools/archcheck && npm run check && npm test exit 0.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-749 (deriva del stage clippy-ratchet del gate Contracts en main tras TASK-744). Evidencia: commit 68ab49b en worktree limpio /var/tmp/mcode-749 (base d565e2f). Primera remedicion: native exit 1 (4 NEW, 0 increased, 2 ORPHAN), wasm exit 1 (4 NEW, 0 increased, 2 ORPHAN), no-bevy exit 0. Baseline actualizado 790->794 entradas (solo 4 ORPHAN eliminadas de preview_runtime.rs collapsible_if/type_complexity + 8 NEW anadidas para preview_composition.rs/preview_movement.rs con max medidos: native 2/6/6/4, wasm 1/3/3/2; 0 entradas existentes alteradas; method ampliado con la remedicion). Segunda remedicion final: native/wasm/no-bevy exit 0 (0 new, 0 increased, 0 orphans); totales 1619/422/339 warnings sin cambio de total. tools/archcheck npm run check exit 0 y npm test exit 0 (11/11). Logs: /var/tmp/mcode-verify-tmp/task749-clippy-<mode>.log y -final.log. El gate Contracts completo se re-ejecuta como verificacion final.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T01:05:02Z

---

Reserva mcode-goal: fallo del stage clippy-ratchet del gate Contracts en main 1475c22 por deriva de claves del baseline tras TASK-744 (split preview_runtime.rs). Remedicion de los 3 modos y actualizacion de clippy-ratchet-baseline.json en worktree aislado /var/tmp/mcode-749. No duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Baseline clippy-ratchet re-clavado tras el split de preview_runtime.rs (TASK-744): 4 entradas huerfanas sustituidas por 8 pares equivalentes con max medidos; los 3 modos (native, wasm, no-bevy) pasan con exit 0 y npm test de archcheck en verde.
<!-- SECTION:FINAL_SUMMARY:END -->
