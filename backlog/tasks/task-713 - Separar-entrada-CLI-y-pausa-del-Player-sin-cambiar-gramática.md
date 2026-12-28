---
id: TASK-713
title: Separar entrada, CLI y pausa del Player sin cambiar gramática
status: Done
assignee: []
created_date: '2026-12-28T21:43:40Z'
updated_date: '2026-12-28T22:23:56Z'
labels:
  - r26
  - r26-b33
  - player
dependencies:
  - TASK-702
priority: medium
ordinal: 713000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b33 · P1 · fuentes: R26-09
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
CLI/teclado/pausa motivos de cambio distintos; gramática y avance ya compartidos.

Propietario funcional: player. Alcance candidato: crates/editor-bevy/src/bin/play-window.rs, crates/editor-bevy/src/play_script.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-659, TASK-676, TASK-684, TASK-685, TASK-693.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bin/play-window.rs#L531
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bin/play-window.rs#L781

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests play-script, input/foco y bin native; escenario teclado real si disponible, no sustituye TASK-638.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Parser/entrada/pausa se extraen a seams claros conservando flags y códigos de salida.
- [x] #2 A/D+flechas, flanco de salto, pérdida de foco, pausa/reinicio y cadencia se conservan.
- [x] #3 Consumir corpus de guion compartido, sin duplicar extractor TASK-684/693.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit f7a31e3 (verificado por supervisor: play-window.rs + doc en play_script.rs; parse_cli_args presente). Tres módulos inline cli/keyboard/pause sin cambiar flags, errores ni comportamiento; precedencia de errores y wording históricos intactos. Evidencia en árbol aislado sobre HEAD (compartido roto por WIP ajeno): play-window bin 43 passed, play_script 12 passed; smoke --help exit 0, --bogus exit 3, headless win 3/3. NOT_RUN honesto: teclado real en ventana (no sustituye TASK-638) y gates PipelineK. Base lista para b34/b39.
<!-- SECTION:FINAL_SUMMARY:END -->
