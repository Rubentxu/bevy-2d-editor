---
id: TASK-752
title: 'test(lumi): tolerar redondeo f32 en player de task559_lumi_cross'
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T02:27:28Z'
updated_date: '2026-12-29T02:33:05Z'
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
- [x] #1 check_play en crates/editor-bevy/tests/task559_lumi_cross.rs compara el RESULT semanticamente (outcome, score y ticks exactos; player f32 con tolerancia numerica <= 1e-2) manteniendo todas las expectativas fijadas del journey.
- [x] #2 cargo test -p editor-bevy --test task559_lumi_cross --locked pasa completo (6 passed, 0 failed, 1 ignored) en worktree limpio con PATH sin shims de sandbox, TMPDIR fuera de repo y CARGO_TARGET_DIR calido.
- [x] #3 La produccion (play-scene.rs y play-window.rs) no se modifica; rustfmt --edition 2024 --check del test clean y clippy del target test sin warnings nuevos.
- [x] #4 Evidencia registrada en Backlog y cambios integrados y publicados en origin/main.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-752 (fallo del gate Contracts run 7, etapa editor-bevy-tests, revision 5baf2a6: 5/6 tests activos de task559_lumi_cross fallaban por comparacion literal de player=(x,y) frente a la posicion f32 acumulada 300.00003/316.00003; outcome/score/ticks ya coincidian). Causa raiz: el runtime acumula la velocidad por dt en f32 y play-scene imprime la posicion con Display; el formato player=(x,y) es contrato documentado del CLI (examples/lumi/sdk/README.md, docs, DEFECTS.md) y otros tests dependen de el, por lo que no se cambia produccion. Remediacion en commit 56bcd33 (worker e1d3ad7): check_play parsea expected y la linea RESULT real (helper PlayResult/parse_result_line, ignora claves extra como scene=...), compara outcome, score y ticks exactos y player con tolerancia f32 PLAYER_POS_TOLERANCE=1e-2 en x e y; API, call sites, strings esperados y retorno out intactos. Verificacion en /var/tmp/mcode-752 (cargo real /home/rubentxu/.cargo/bin/cargo, PATH sin shims .minimax, TMPDIR=/var/tmp/mcode-verify-tmp, CARGO_TARGET_DIR calido): cargo test -p editor-bevy --test task559_lumi_cross --locked -> exit 0, 6 passed 0 failed 1 ignored (regenerate_task559_bsn); la suite tiene 6 tests activos, no 5; valores reales (300.00003,40) y (316.00003,102) dentro de tolerancia; rustfmt --edition 2024 --check del fichero exit 0; cargo clippy -p editor-bevy --test task559_lumi_cross --locked -- --cap-lints warn exit 0 con 2 warnings preexistentes en lineas 553-554 (clippy::cmp_owned en codigo no tocado), sin warnings nuevos; probado que la asercion rechaza outcome distinto (lose_enemy vs win) y posicion fuera de tolerancia (301 vs 300) mediante probes temporales restaurados; git status del worktree solo con node_modules preexistente. Produccion sin cambios. Logs: /var/tmp/mcode-verify-tmp/t752-test.log, t752-clippy.log. Siguiente paso: relanzar el gate Contracts completo sobre la revision integrada.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T02:28:08Z

---

Reserva mcode-goal: fallo del gate Contracts run 7 (editor-bevy-tests) en task559_lumi_cross por comparacion literal de player=(x,y) frente a la posicion f32 acumulada (300.00003). Se corrige la asercion del test con comparacion numerica tolerante preservando outcome/score/ticks exactos; worktree aislado /var/tmp/mcode-752. No duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
task559_lumi_cross compara el RESULT semanticamente (outcome/score/ticks exactos, player f32 con tolerancia 1e-2) sin tocar produccion ni debilitar el journey; 6 passed 0 failed 1 ignored, rustfmt/clippy limpios, discriminacion verificada; integrado en main 56bcd33 y pendiente de gate Contracts completo.
<!-- SECTION:FINAL_SUMMARY:END -->
