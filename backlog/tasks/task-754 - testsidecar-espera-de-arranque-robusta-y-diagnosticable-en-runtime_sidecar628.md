---
id: TASK-754
title: >-
  test(sidecar): espera de arranque robusta y diagnosticable en
  runtime_sidecar628
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T03:30:05Z'
updated_date: '2026-12-29T03:30:24Z'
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
- [ ] #1 crates/editor-bevy/tests/runtime_sidecar628.rs usa un presupuesto de arranque documentado de 60s, detecta salida temprana del sidecar con try_wait y captura su stderr en un fichero temporal para incluirlo con el exit status en el panic.
- [ ] #2 El sondeo HTTP de arranque usa un timeout de lectura acotado que respeta el deadline (no el read_timeout de 120s de las peticiones normales), manteniendo intactas todas las aserciones semanticas del recorrido y los guards.
- [ ] #3 cargo test -p editor-bevy --test runtime_sidecar628 --locked pasa 10/10 ejecuciones consecutivas con PATH sin shims .minimax, TMPDIR=/var/tmp/mcode-verify-tmp y CARGO_TARGET_DIR calido; rustfmt --edition 2024 --check del test clean; clippy -p editor-bevy --test runtime_sidecar628 --locked -- --cap-lints warn sin warnings nuevos; produccion sin cambios.
- [ ] #4 Evidencia registrada en Backlog y cambios integrados y publicados en origin/main.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T03:30:24Z

---

Reserva mcode-goal: fallo del gate Contracts run 9 (editor-bevy-tests) en runtime_sidecar628 por espera de arranque del sidecar agotada a 20s sin diagnostico (binario debug 470MB; paso en run 7 y 5/5 en aislado a ~3.7s). Se robustece el arnes del test (deadline 60s documentado, captura stderr, deteccion de salida temprana, timeout acotado en sondeo) sin tocar produccion ni aserciones; worktree aislado /var/tmp/mcode-754. No duplicar.

---
<!-- COMMENTS:END -->
