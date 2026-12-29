---
id: TASK-752
title: 'test(lumi): tolerar redondeo f32 en player de task559_lumi_cross'
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T02:27:28Z'
updated_date: '2026-12-29T02:28:08Z'
labels:
  - quality
  - testing
dependencies: []
priority: high
ordinal: 752000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El stage editor-bevy-tests del gate Contracts (run 7, revision 5baf2a6) falla en crates/editor-bevy/tests/task559_lumi_cross.rs: 5 de 6 tests fallan porque check_play exige subcadena exacta como RESULT outcome=win score=3/3 ticks=31 player=(300,40) y el binario play-scene imprime la posicion f32 acumulada como player=(300.00003,40) (tambien 316.00003). Outcome, score y ticks coinciden exactos. El formato player=(x,y) es contrato documentado del CLI (docs y examples lumi/sdk/README.md, DEFECTS.md) y otros tests dependen de el: no cambiar la produccion. Corregir la asercion del test para comparar el RESULT de forma semantica: outcome, score y ticks exactos; coordenadas player parseadas como f32 con tolerancia numerica (abs <= 1e-2) manteniendo las expectativas fijadas. No debilitar la semantica del journey (win/lose/incomplete/restart y cross-ruta scene vs BSN).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 check_play en crates/editor-bevy/tests/task559_lumi_cross.rs compara el RESULT semanticamente (outcome, score y ticks exactos; player f32 con tolerancia numerica <= 1e-2) manteniendo todas las expectativas fijadas del journey.
- [ ] #2 cargo test -p editor-bevy --test task559_lumi_cross --locked pasa completo (5 passed, 1 ignored) en worktree limpio con PATH sin shims de sandbox, TMPDIR fuera de repo y CARGO_TARGET_DIR calido.
- [ ] #3 La produccion (play-scene.rs y play-window.rs) no se modifica; rustfmt --edition 2024 --check del test clean y clippy del target test sin warnings nuevos.
- [ ] #4 Evidencia registrada en Backlog y cambios integrados y publicados en origin/main.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T02:28:08Z

---

Reserva mcode-goal: fallo del gate Contracts run 7 (editor-bevy-tests) en task559_lumi_cross por comparacion literal de player=(x,y) frente a la posicion f32 acumulada (300.00003). Se corrige la asercion del test con comparacion numerica tolerante preservando outcome/score/ticks exactos; worktree aislado /var/tmp/mcode-752. No duplicar.

---
<!-- COMMENTS:END -->
