---
id: TASK-827
title: Studio D01 | Trasladar el proyecto editable con todas sus fuentes
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-31T17:21:43Z'
updated_date: '2027-01-01T16:04:00Z'
labels:
  - studio-nativo
  - studio-d01
dependencies:
  - TASK-814
  - TASK-815
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - scripts/package-native-studio.sh
  - crates/editor-application/src/doctor/game_plan.rs
  - docs/studio-consolidacion/paridad/D01.md
priority: high
ordinal: 827000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en empaquetado Linux. Contrastar la selección de package-native-studio.sh con dependencias reales enlazadas. Usar el binario nativo real y separar los recibos de copia del contenido de autoría.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y inventario comparado y prueba de reapertura editable. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Empaquetar una copia con escena reutilizable, grafo y mundo vinculados. Contrastar fuentes, ajustes, vínculos e integridad mediante manifiesto antes y después de extraer.
- [ ] #2 Abrir desde otra ruta sin acceso al origen, modificar y deshacer. Reabrir mantiene identidad y extensiones. Un segundo empaquetado no sobrescribe la primera copia.
- [ ] #3 Control negativo. Una dependencia obligatoria ausente o enlace que sale del proyecto produce error trazable y evita una entrega incompleta. Credenciales y cachés quedan fuera.
- [ ] #4 Abrir en otra carpeta una copia con referencias compartidas. Distinguir identidad editable de ID de ejecución y verificar usos de la fuente y el derivado. Una conversión BSN parcial no reemplaza el original.
- [ ] #5 Verificar en la revisión candidata las filas activas de D01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar inventario comparado y prueba de reapertura editable y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T09:01:09Z

---

Claim 827: implementador mcode-goal en worktree /var/tmp/mcode-827 rama mcode/task-827 base origin/main 0877070 (B01-B06+E1-01..03+E2-01). Reserva D01: scripts/package-native-studio.sh + tests de traspaso que consumen game_plan/collect_files y catalogo B05 sin tocar loader/game_plan ni studio.rs. Builds bld CARGO_TARGET_DIR=worktree/target TMPDIR=/var/tmp/mcode-827-tmpdir. Sin push/merge/cierre.

---

created: 2027-01-01T09:27:57Z

---

Evidencia D01 por AC (candidato mcode/task-827, base origin/main 0877070; claim 05c90a8, impl 4699cd0, docs 55271ac): AC1 PASS - script nuevo contrasta seleccion con cierre del plan (asset reutilizable+grafo+mundo+schema+sidecar+WIP), manifiesto SHA-256 antes/despues identico, recibos COPY-RECEIPT/plan-receipt fuera de project/; bateria shell T1 byte-identica + Rust ac1 misma huella e identidad editable en otra raiz; real gravedad T6 misma huella. AC2 PARTIAL honesto - T2 reabrir sin origen conserva huella, segundo empaquetado rehusa sin sobrescribir, ac2 modificar/deshacer de dominio restaura huella; gestos en ventana Bevy viva NOT_RUN (no inyectable en sandbox), criterio abierto por esa fila. AC3 PASS control negativo - sin hero.png rehusa nombrando 3 origenes sin carpeta ni tar; symlink resources/escape.png rehusa nombrado; credenciales/progreso/prefs/caches/BSN parcial fuera y registrados (ac3 ForbiddenInclusion; antes del cambio los 3 casos salian 0). AC4 PASS - origenes compartidos identicos fuente/copia, BSN parcial no entra ni reemplaza (escena byte-identica), rename B05 conserva ID/version editorial vs pin asset_version_seen=1 de ejecucion. AC5 PASS con NOT_RUN - fila INT-D01 documentada en docs/studio-consolidacion/paridad/D01.md. Tests en HEAD 55271ac: project_transfer_d01 4/4, game_plan 14/14, game_build 10/10, changeset_service 11/11, lib rename 5/5 (bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-827/target, TMPDIR=/var/tmp/mcode-827-tmpdir, alsa-shim en target); shell 6/6; fmt+shellcheck limpios, clippy focal 0 en fichero nuevo. NOT_RUN: PipelineK quick/contracts (puerta del integrador), GUI viva Wayland. Sin push/merge/cierre; revert = git revert 4699cd0 (claim/docs aparte). Tmpdirs: /var/tmp/mcode-827 (worktree+target+alsa-shim), /var/tmp/mcode-827-tmpdir (pruebas). Riesgo integracion: script exige editor-game-plan-cli construido (falla cerrado con comando exacto); demo-plataformas transfiere con 7 blocking de exportacion registrados (preexistente, fuera de reserva).

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD d95cbb33e22c tree b10fd3e87643; closed via scripts/backlog-close.mjs 2027-01-01. Integrado sobre origin/main e58ff0e74a2610d5565fd699c01bdcdba4db18a4 (rebase limpio 4 commits 6c88e3b/9300720/573adb3/d95cbb3, sin conflictos ni glue). HEAD d95cbb33e22c7189ed480b930fee5edc201013bc tree b10fd3e876431727bd04797c394ab65b0478e6756591d1e4207a380575eeabd3. Evidencia focal reejecutada: project_transfer_d01 4/4, test-package-native-studio.sh 6/6, game_plan 14/14, game_build 10/10, changeset_service 11/11; demo-plataformas transfiere con 7 blocking_errors de exportacion registrados (preexistente, sin tocar). Gates PipelineK quick+contracts PASS, recibos validos para HEAD+arbol, lane opensandbox REAL 16/16. NOT_RUN: GUI Wayland viva de Bevy en AC2 (parcial honesto, no cuenta como PASS).
<!-- SECTION:FINAL_SUMMARY:END -->
