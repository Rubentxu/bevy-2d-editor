---
id: TASK-618
title: Evitar reconstrucciones por preferencias visuales del editor
status: Done
assignee: []
created_date: '2026-12-27T20:16:30Z'
updated_date: '2026-12-27T21:31:09Z'
labels: []
dependencies: []
priority: medium
ordinal: 618000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-17 · Dos entradas iguales salvo la mención de dock-prefs.json en la lista de excluidos generaron huellas de plan distintas. El recibo de entrega está dentro de data.
game_plan.rs, game_build.rs y build-export-handoff.ts
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-585, TASK-586, TASK-589
R17 · logs/identidad.json y GUI frente a API Rust. Separar procedencia de datos consumidos al jugar.
Fuente: Bevy-2D-R22-Rust.zip (L17-17), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Excluir el recibo de transferencia del plan jugable y del paquete. Conservar su trazabilidad externa.
- [ ] #2 Mismas escenas y opciones con o sin preferencias de panel generan la misma identidad jugable. Cambiar una escena la invalida.
- [ ] #3 Reportar si Play usó una instantánea normalizada o la última escena guardada. Verificar los valores físicos tras normalizar.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
La identidad jugable ya no depende de preferencias del editor: dock-prefs.json y los recibos de transferencia (build-export-handoff, play-window-handoff, backup-manifest; raíz exacta, espejo frontend/Rust) quedan fuera de inputs, fingerprint y data/ del paquete. RED previo: huellas aa8610… (con prefs) vs 32ee28… (sin); tras el fix, iguales. Cambiar un valor físico de una escena sí invalida (test x 12.5→13). La trazabilidad del recibo queda externa: intacto junto al proyecto y en la raíz del zip, nombrado en excluded_non_playable/excluded. AC3: el plan reporta source_kind=saved y BUILD-INFO scene_source=saved; en modo snapshot los valores físicos tras normalizar se conservan (sonda TS 21 aserciones, no commiteada por reserva). Verificado supervisor: game_build (integración) 7/7 y unitarios game_plan nuevos 3/3, LaunchMode de TASK-598 intacto. Commit 3c563f8. NOT_RUN: Play integrado en GUI y spec Playwright real (solo handoffs node), gates PipelineK. Preexistente ajeno: lumi_campana_resolves_real_project 16 vs 8 escenas, reproducido sin este cambio sobre el árbol sucio.
<!-- SECTION:FINAL_SUMMARY:END -->
