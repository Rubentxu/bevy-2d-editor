---
id: TASK-754
title: >-
  test(sidecar): espera de arranque robusta y diagnosticable en
  runtime_sidecar628
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T03:30:05Z'
updated_date: '2026-12-29T03:35:04Z'
labels:
  - quality
  - testing
dependencies: []
priority: high
ordinal: 754000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El gate Contracts run 9 (revision 0e02bd0) supero 11 etapas y fallo en editor-bevy-tests en runtime_sidecar628::sidecar_runtime_recorrido_and_guards: sidecar never issued a token: None tras 20.27s (0 passed, 1 failed). En run 7 el mismo test paso y en diagnostico aislado sobre el mismo binario pasa 5/5 veces en ~3.7s con memoria disponible (65Gi libres, sin OOM); no hay bug de produccion en editor-mcp-server (arranque HTTP simple). Causa raiz: fragilidad del arnes del test: deadline fijo de 20s para el arranque del binario debug (470MB) sin diagnostico de salida temprana ni stderr capturado (el heredado no dejo banner ni error en el log del gate), y http_try usa read_timeout de 120s durante el sondeo de arranque, por lo que un bloqueo podria exceder el deadline. Remediacion en el test: presupuesto de arranque mas holgado (60s) con constante documentada, captura de stderr del sidecar en fichero temporal e informe en el panic, deteccion de salida temprana con child.try_wait() para fallar rapido con exit status + stderr, y timeout de lectura acotado en el sondeo de arranque respetando el deadline; sin tocar aserciones semanticas ni produccion.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 crates/editor-bevy/tests/runtime_sidecar628.rs usa un presupuesto de arranque documentado de 60s, detecta salida temprana del sidecar con try_wait y captura su stderr en un fichero temporal para incluirlo con el exit status en el panic.
- [x] #2 El sondeo HTTP de arranque usa un timeout de lectura acotado que respeta el deadline (no el read_timeout de 120s de las peticiones normales), manteniendo intactas todas las aserciones semanticas del recorrido y los guards.
- [x] #3 cargo test -p editor-bevy --test runtime_sidecar628 --locked pasa 10/10 ejecuciones consecutivas con PATH sin shims .minimax, TMPDIR=/var/tmp/mcode-verify-tmp y CARGO_TARGET_DIR calido; rustfmt --edition 2024 --check del test clean; clippy -p editor-bevy --test runtime_sidecar628 --locked -- --cap-lints warn sin warnings nuevos; produccion sin cambios.
- [x] #4 Evidencia registrada en Backlog y cambios integrados y publicados en origin/main.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-754 (gate Contracts run 9, revision 0e02bd0, editor-bevy-tests: runtime_sidecar628::sidecar_runtime_recorrido_and_guards fallo con sidecar never issued a token: None tras 20.27s, 0 passed 1 failed). Diagnostico: el mismo test paso en run 7; en aislado sobre el binario 421bdc7-parent paso 5/5 en ~3.7s con 65Gi de memoria disponible y sin OOM; el arranque HTTP de editor-mcp-server no tiene bloqueo conocido y en run 7 imprimio su banner, mientras en run 9 no hubo banner ni error en stderr heredado. Causa raiz: fragilidad del arnes del test (deadline fijo 20s para arrancar binario debug de 470MB sin captura de stderr ni deteccion de salida temprana, y http_try con read_timeout de 120s tambien en el sondeo de arranque). Remediacion en commit a15ecf2 (worker 421bdc7): constantes STARTUP_TIMEOUT=60s (presupuesto del arnes, no latencia de producto), STARTUP_READ_TIMEOUT=2s y REQUEST_READ_TIMEOUT=120s; http_try delegado en http_try_with_timeout manteniendo firma y semantica de http/dispatch; stderr del sidecar redirigido a TempDir/sidecar.stderr y helper read_stderr; bucle de espera con guard.0.try_wait() para fallo rapido (exit status + ultimo sondeo + stderr) y sondeo con timeout acotado que respeta el deadline; aserciones semanticas del recorrido y guards intactas. Verificacion en /var/tmp/mcode-754 (cargo real, PATH sin shims .minimax, TMPDIR=/var/tmp/mcode-verify-tmp, CARGO_TARGET_DIR calido, . tools/alsa-prelude.sh): cargo test -p editor-bevy --test runtime_sidecar628 --locked 10/10 exit 0 (run1 22.7s con rebuild incremental, runs 2-10 pared 4.19-4.35s, test 3.69-3.87s, SUMMARY total=10 failures=0); rustfmt --edition 2024 --check exit 0; cargo clippy -p editor-bevy --test runtime_sidecar628 --locked -- --cap-lints warn exit 0 con 305 warnings preexistentes de la lib (codigo no tocado) y cero del test; git status solo el fichero del test; produccion sin cambios. Logs: /var/tmp/mcode-verify-tmp/t754-test.log, t754-clippy.log. Siguiente paso: relanzar gate Contracts completo sobre la revision integrada.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T03:30:24Z

---

Reserva mcode-goal: fallo del gate Contracts run 9 (editor-bevy-tests) en runtime_sidecar628 por espera de arranque del sidecar agotada a 20s sin diagnostico (binario debug 470MB; paso en run 7 y 5/5 en aislado a ~3.7s). Se robustece el arnes del test (deadline 60s documentado, captura stderr, deteccion de salida temprana, timeout acotado en sondeo) sin tocar produccion ni aserciones; worktree aislado /var/tmp/mcode-754. No duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El arnes de runtime_sidecar628 espera el arranque del sidecar con deadline documentado de 60s, captura stderr, detecta salida temprana y acota el timeout de cada sondeo sin tocar produccion ni aserciones; 10/10 ejecuciones verdes, rustfmt/clippy limpios; integrado en main a15ecf2 y pendiente de gate Contracts completo.
<!-- SECTION:FINAL_SUMMARY:END -->
