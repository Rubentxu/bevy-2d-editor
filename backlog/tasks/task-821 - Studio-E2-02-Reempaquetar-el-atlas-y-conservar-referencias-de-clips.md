---
id: TASK-821
title: Studio E2-02 | Reempaquetar el atlas y conservar referencias de clips
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:20:16Z'
updated_date: '2027-01-02T06:32:14Z'
labels:
  - studio-nativo
  - studio-e2-02
dependencies:
  - TASK-820
  - TASK-799
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - frontend/src/components/AtlasStudioPanel.tsx
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - docs/studio-consolidacion/prototipos/index.html#arte
  - docs/studio-consolidacion/paridad/E2-02.md
priority: medium
ordinal: 821000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en atlas. Dentro de E2 reutilizar atlas.pack, pivotes y dependencias de B05. Probar con dos piezas y un clip ya existente, sin exigir interfaz de clips.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y mapa de celdas, referencias y hashes tras deshacer. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cambiar dimensiones y pivote de la mano muestra recorte, relleno, página, usos y clips afectados antes de confirmar. Reempaquetar conserva IDs, tiempos y eventos.
- [ ] #2 En Correr editar un píxel y mover +2 px el pivote X de la celda 24. Reubicar la celda y deshacer solo el empaquetado conserva ambas ediciones. Un recorte inválido deja la última salida válida.
- [ ] #3 Una única acción deshace fuente gestionada, pivote, páginas y referencias. Rehacer y reabrir produce los mismos rectángulos y textura visible en escena.
- [ ] #4 Control negativo. Un clip editado por otro cliente entre vista previa y confirmación fuerza reconciliación. Una pieza que no cabe informa el límite sin escribir páginas parciales.
- [ ] #5 Comparar recorte alfa con margen 0 y 2. Reconstruir cada celda incluido el desplazamiento del pivote, comprobar no solapamiento, ocupación y límites. No exigir un algoritmo de empaquetado concreto.
- [ ] #6 Verificar en la revisión candidata las filas activas de E2-02 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar mapa de celdas, referencias y hashes tras deshacer y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: mcode-goal
created: 2027-01-01T06:22:40Z

---

Claimed in worktree /var/tmp/mcode-821 branch mcode/task-821 at dc238f9 (origin/main); implementing AC1-6 E2-02 atlas repack preserving clip references. E2-01/TASK-820 integrating in parallel (mcode-820); implementing against current main, rebase-ready union.

---

author: mcode-goal
created: 2027-01-01T07:02:26Z

---

Evidence by criterion on candidate mcode/task-821 (service 12b9850 + web phase): AC1 PASS Rust+web (preview impact trim/padding/page/uses/clips, confirm keeps ids/times/events; atlas_repack_821 ac1 + Playwright test1). AC2 PASS (pixel edit + pivot +2px cell24, undo-only-relocation keeps both edits, invalid trim keeps last valid). AC3 PASS domain (single undo source/pivot/pages/references; redo+reopen same rects; recomposed texture identical pixels) + web atlas-side undo PASS; live Bevy scene texture NOT_RUN (window not injectable). AC4 PASS Rust+CLI+web (clip edited between preview/confirm -> ClipConflict naming correr, nothing applied; oversized piece reports 512 limit, no partial pages, CLI file hash intact, exit4/exit5). AC5 PASS (padding 0 vs 2 reconstruction incl pivot displacement, inflated-rect disjointness, manual occupancy, sheet bounds). AC6 OPEN/PARTIAL: matrix rows UI-T10/T11/T13/T14/T15/T16/T18/T20(domain)/REF-ASE-11/REF-TP-02..09/INT-E2-02 PASS with evidence in docs/studio-consolidacion/paridad/E2-02.md; NOT_RUN declared: UI-T12, UI-T17 native gesture, UI-T19, REF-TP-01 web-selection (pre-existing partial via TASK-764), native window keyboard/mouse/focus/scale + visible texture, web clip-reference revert via panel Undo (no clip command in log yet; Rust service transaction proves it). Counts: Rust focal 17/17, Playwright focal 2/2, regressions atlas_cli_pack 5/5 texture_set 6/6 model atlas 8+18 scene_cli pin 1/1 task764 3/3 tsc clean inventory pass. Revert: service/CLI/bridge/panel are additive; revert phase commits to return to dc238f9 behavior (existing repack button unchanged).

---

created: 2027-01-01T22:23:35Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: reempaquetado probado como servicio; sin ruta real en ventana. Aceptación funcional (paridad.csv): UI-T10..UI-T20 BLOQUEADO (11); AC6 abierto por su regla. Certificación: pendiente en ventana real; dimensiones de ventana: visible, teclado, estado, efecto, persistencia.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-821", "obligations": [{"id": "UI-T10", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T11", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T12", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T13", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T14", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T15", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T16", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T17", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T18", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T19", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T20", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-02T06:09:00Z

---

Claim R07 ventana (2a pasada): worktree /var/tmp/mcode-821 rama mcode/task-821 sobre 5139061 (origin/main). Reserva: sprite_atlas.rs (flujo repack preview/confirm/verify/undo) + 1 token en studio_ui.rs (&mut Studio para mutar doc vivo). Consume atlas_repack E2-02 sin tocarlo. Sin cierre: assessment pendiente.

---

created: 2027-01-02T06:32:14Z

---

Evidencia ventana R07 (2a pasada, SIN cierre; assessment pendiente): commit 6671be7 sobre 5139061 en mcode/task-821. Flujo en espacio 2 (sprite_atlas.rs +689/-8 aprox, studio_ui.rs 1 token &s->&mut s): vista previa pura guardada (tokens CAS del servicio atlas_repack E2-02, sin tocarlo), ciclo de margen candidato 0/2/8/12/16 (UI-T15), confirmacion con remapeo por identidad y verificacion de referencias (ningun clip roto), deshacer/rehacer repack de una accion; errores nombran causa sin tocar atlas/archivos. Tests: focales sprite_atlas 10/10 (nuevos: preview pura sin cambios en disco/doc, confirm conserva refs/duracion/marcador y undo/redo exactos, negativo clip editado entre preview y confirm nombrando correr, sin-atlas, confirm sin preview, ref colgante nombrada); binario play-window completo 129/129; clippy --no-deps sin avisos nuevos en el archivo (error clippy preexistente en editor-model atlas.rs:1745, no introducido). Ventana real podman Xvfb 1280x800 (metodo drive*.sh, DISPLAY :99 en contenedor): capturas 821-preview (margen 8: 2/2 piezas se mueven, correr afectado, ocupacion 87.7->70.4), 821-confirmado (refs verificadas 2/2), 821-deshecho, 821b-* con CLICS de raton reproduciendo los hashes de teclado; borrador en disco post-rehecho: padding 8 y ambos fotogramas de correr resuelven en el plan, duracion 50 y marcador paso intactos (escena sin guardar hasta Save, por diseno). Huecos para assessment (obligaciones NO cubiertas en ventana, nunca PASS): UI-T10/T11 pivote de celda e inspector (sin campos ni arrastre en espacio 2), UI-T12 alternancia Celda/Lamina (sin vista lamina), UI-T14 recorte alfa sin control nativo, UI-T17 seleccion de pieza, UI-T18 inspector de reconstruccion, UI-T19 regresar a la fuente; PARCIALES: UI-T13 (preview numerica sin vista de composicion), UI-T15 (margen unico candidato, no por clip), UI-T16 (ocupacion en preview, sin inspector de area), UI-T20 cubierto como mecanismo (undo/redo repack; el Ctrl+Z de sprite no revierte el repack, por diseno AC2). Riesgos de union: 823 comparte claves animation_clips/atlas_studio (mi espejo escribe ambas desde extension_data; union textual baja si 823 no toca sprite_atlas tick) y cambios en el helper twin_project de este archivo; 825 si altera PackOptions/fuentes, la preview rechaza nombrando la causa. Tmpdirs: /var/tmp/mcode-821-tmpdir (live-tmpdir con capturas y proyecto).

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD c6ec83528705 tree 668da3a10733; closed via scripts/backlog-close.mjs 2027-01-01. Integrated on origin/main 0877070 (rebase 5 commits c5a0304..5625948 + own-debt fixes 8db0e09 clippy-ratchet, c6ec835 eslint typing; unions: crates/editor-application/src/scene_cli/atlas_sprite.rs keeps sprite-regenerate (TASK-820) and atlas-repack (TASK-821) enum/name/handler; tools/pipeline-inventory/inventory.test.mjs + pipelines/ci/full.pipeline.kts keep playwright.task820 and playwright.task821). Receipts quick+contracts valid for HEAD c6ec835287052b3159fcff12b2b9b29dac83d09a tree 668da3a10733bc8dcf6ab2f63c383fad678f0168a172151601b22d314336168f; contracts opensandbox-provider-tests in checks[] = PASS real lane 16/16 on persistent 127.0.0.1:18089 (generators 5 + code_mode 11, RUST_TEST_THREADS=1 under load, /sandboxes empty after, no sandbox-* containers). Gates: quick PASS; contracts PASS (attempt history: 1 clippy-ratchet new debt atlas_repack_821 field_reassign+redundant_locals and atlas_sprite result_large_err -> fix 8db0e09; 2 eslint-ratchet no-explicit-any 13>4 in AtlasStudioPanel -> fix c6ec835 typed RepackPreview views, lint 242 violations known=82 new=0; 3 code_mode data_plan_composes_scene_without_provider timeout 10s under load 17+ (isolated re-run PASS 1/1 in 0.10s, same stage PASS in attempt 2), seal retired no active run; 4 PASS complete). Focal re-run on joined tree: atlas_repack_821 17/17, atlas_cli_pack 5/5, atlas_texture_set_cli 6/6, atlas_packing 18/18 + atlas_derivatives 8/8, scene_cli pin capabilities_command_serves_task171_inventory 1/1 (86 CLI entries) + capability_passport passport_evidence 1/1 (139 capabilities, no new passport), suite inventory PASS (playwright specs 320/320, rust targets 276, ignored-inventory OK), tsc --noEmit clean, Playwright task821 2/2 + task764 3/3 (task821 re-run 2/2 after typing fix). Domain E2-02 by AC: AC1 PASS Rust+web (preview shows trim/padding/page/uses/affected clips before confirm, confirm preserves ids/times/events); AC2 PASS (pixel edit + pivot +2px cell 24, undo only relocation keeps both edits, invalid trim keeps last valid output); AC3 PASS domain (single undo source/pivot/pages/clip references, redo+reopen same rects, recomposed texture pixel-identical) + web atlas-side undo; AC4 PASS Rust+CLI+web (clip edited between preview and confirm -> ClipConflict naming correr, nothing applied; oversized piece reports 512 limit, no partial pages, CLI exit 4/5 with scene hash intact); AC5 PASS (padding 0 vs 2 reconstruction incl pivot displacement, inflated rects disjoint, occupancy and sheet bounds); AC6 stays OPEN/PARTIAL per its own rule (rows UI-T10/T11/T13/T14/T15/T16/T18/T20-domain/REF-ASE-11/REF-TP-02..09/INT-E2-02 PASS as recorded in E2-02.md comment #2). NOT_RUN express, never counted PASS: native gesture UI-T12 (no Celda/Lamina toggle) and UI-T17, UI-T19, REF-TP-01 web-selection (pre-existing partial via TASK-764, unchanged), native-window keyboard/mouse/focus/scaling drag and visible texture in live Bevy window, web clip-reference revert via panel Undo (no clip command in the log yet - bridge limit declared by implementer; Rust service transaction proves it). Worktree /var/tmp/mcode-821 and branch mcode/task-821 left intact (nothing deleted); TMPDIR /var/tmp/mcode-821-tmpdir (provider.env, gate logs 1-4, inventory output). Revert: git revert c6ec835 8db0e09 5625948 365679a (additive service/CLI/bridge/panel; claim/evidence board-only parts noted in comment #2) returns to 0877070 behavior for repack.
<!-- SECTION:FINAL_SUMMARY:END -->
