---
id: TASK-820
title: Studio E2-01 | Pintar y regenerar un sprite en Sprite y Atlas
status: In Progress
assignee:
  - '@mcode-goal'
created_date: '2026-12-31T17:20:02Z'
updated_date: '2027-01-02T11:59:12Z'
labels:
  - studio-nativo
  - studio-e2-01
dependencies:
  - TASK-818
  - TASK-798
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - frontend/src/components/SpriteStudioPanel.tsx
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - docs/studio-consolidacion/prototipos/index.html#arte
  - docs/studio-consolidacion/paridad/E2-01.md
priority: medium
ordinal: 820000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en sprites. Abrir la fuente desde la selección de Escena en E2. Usar sprite.compose_export y mantener las herramientas de atlas en este espacio.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y fuente y comparación de píxeles por cuadro. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En dos cuadros y dos capas, pintar sobre el segundo y alternar visibilidad actualiza vista y PNG compuesto sin descarga manual. El primero sigue igual.
- [ ] #2 Cancelar una pincelada no crea cambios. Confirmarla, deshacer y rehacer conserva capas, transparencia y selección. Reabrir recupera fuente y PNG coherentes.
- [ ] #3 Control negativo. Una fuente rota o no editable señala la ruta y deja el último PNG válido intacto. Un derivado solo no se presenta como fuente multicapa.
- [ ] #4 En la celda 24 pintar un píxel fuera del dibujo. Ocultar el retoque, borrarlo y deshacer devuelve exactamente los píxeles esperados sin alterar la celda 25 ni la fuente original.
- [ ] #5 Verificar en la revisión candidata las filas activas de E2-01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar fuente y comparación de píxeles por cuadro y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T05:08:14Z

---

Claim on branch mcode/task-820 (base f07a193=origin/main B01-B05+E1-01) in isolated worktree /var/tmp/mcode-820. Reserve: wasm_sprite_studio/AtlasStudioPanel + SpriteStudioPanel + sprite/atlas domain + sprite_cli/atlas_sprite service (ops 798/799 in main). Blocked lanes untouched: play-window studio.rs/studio_ui.rs (E1-02 mcode-818), loader/game_plan (B04), playtest_app (TASK-816). No push, no close.

---

created: 2027-01-01T06:01:17Z

---

Evidence E2-01 on branch mcode/task-820 (claim 850201d, feat 2d9f41d, tests 5a60566, base f07a193=origin/main). No push, no close; AC boxes left unchecked for the independent verifier.

What changed (reserve only): editor-model sprite.rs (derived_only flag, skip-if-false byte-compat; SpriteSession apply_stroke/preview_stroke single-entry buffered strokes); editor-application sprite_cli.rs (regenerate_sprite_frame reusing TASK-798 guarded-load/atomic-write/read-back helpers extracted from compose_export, whose behavior is unchanged) + scene-cli sprite-regenerate (--ops-file typed SpriteOp JSON, no new passport like sprite-batch); wasm_sprite_studio (stroke preview/commit bridge fns, duplicate/move layer) + engine-bridge wrappers; SpriteStudioPanel (buffered stroke with Rust preview, commit-once on release, cancel on pointercancel/capture-loss/blur, eyedropper Pick, palette auto-pencil + active border, layer Dup/up/down, derived-source badge). Untouched: play-window studio.rs/studio_ui.rs (TASK-818), loader/game_plan (B04), playtest_app (TASK-816).

Evidence by criterion (candidate 5a60566; bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-820/target, TMPDIR=/var/tmp/mcode-820-tmpdir):
- AC1 PASS service+CLI+web: sprite_regenerate_820 (2 frames/2 layers, paint frame1 + hide base -> PNG decodes to oracle flatten, pixels_hash/revisions verified, frame0 byte-identical) + playwright task820 AC1 test (flatten/canvas update with no export step).
- AC2 PASS domain+web: sprite_studio_stroke (preview/cancel leaves doc+history+revision+selection identical; commit = ONE history entry; undo/redo exact) + playwright AC2 (capture-loss cancel doc-identical; one Undo reverts whole stroke; layer/frame selection preserved). Escape is NOT stroke-cancel: StudioWindow owns it as guarded-leave key (existing contract); cancel paths are pointercancel/lostcapture/blur.
- AC3 PASS service; badge render NOT_RUN in browser: broken sidecar -> InvalidInput naming the sidecar path, missing -> OriginMissing(path), stale -> RevisionConflict, invalid op -> InvalidInput; last-valid PNG bytes and sidecar untouched in every case (asserted). derived_only: sheet import true (sidecar roundtrip), authored + legacy no-field sidecars false with byte-identical serialization; regenerate outcome reports flag + layers_per_frame.
- AC4 PASS domain+service+web legs: model retouch sequence (paint outside drawing, hide, erase, undo x3 -> exact pixels; neighbour frame and base layer untouched at every step), service sheet-cell isolation, playwright hide/erase/undo leg. Literal native 160x128 celdas 24/25 fixture NOT_RUN (TASK-818 lane).
- AC5 OPEN per its own rule: matrix below; every native-window leg NOT_RUN (below), so the criterion stays open for those legs.

Matrix E2-01 (20 rows) on 5a60566:
INT-E2-01 PASS service/web legs, native NOT_RUN. UI-T01 NOT_RUN (native clip explorer, 818 lane). UI-T02 PARTIAL (web absolute frame index PASS; native wrap strip NOT_RUN). UI-T03 PARTIAL (web checker+zoom and exact PNG PASS; 160x128 native fixture NOT_RUN). UI-T04 NOT_RUN (native atlas inspector; panel shows plan only). UI-T05 PASS web (auto-pencil, 2px active border, exact color), native NOT_RUN. UI-T06 PASS web+domain (11 continuous px, next frame intact), native NOT_RUN. UI-T07 PASS (domain AC4 sequence + web erase/undo, source color exact). UI-T08 PASS web visibility (hide keeps data, re-show restores flatten); native pivot-tool leg NOT_RUN. UI-T09 PARTIAL (canvas+thumb PASS; atlas stale->refresh PASS via task765 rerun 3/3 on candidate; native scene projection NOT_RUN, B04 lane).
REF-ASE-01 PASS (web drag-out + service). REF-ASE-02 PASS (web 8x paints exactly (3,4)). REF-ASE-03 PASS domain (enclosed 3x3 fill = 9 px, new test). REF-ASE-04 PASS domain+web. REF-ASE-05 PASS (existing flatten contract tests + service visibility regenerate + web opacity via 763 rerun). REF-ASE-06 PASS web (duplicate/move/reopen persists) + domain layer CRUD. REF-ASE-07 PASS domain symmetry (existing) + web mirror (763 rerun). REF-ASE-08 PARTIAL (domain tags PASS existing; no tags UI exposed, NOT_RUN UI leg). REF-ASE-12 PARTIAL (domain selection PASS existing+new stroke test; no selection-tool UI, NOT_RUN). REF-ASE-13 PASS web eyedropper exact RGB, native NOT_RUN.

Runs (exact): cargo focal set 86 passed / 0 failed across 9 suites (editor-model sprite_studio+sprite_studio_stroke+atlas_packing+atlas_derivatives; editor-application sprite_compose_export+sprite_cli+sprite_regenerate_820+sprite_studio_command+atlas_case_799) + editor-bevy atlas_studio_command 2/2 + wasm_sprite_studio lib 2/2; playwright task820 5/5, task763 3/3 (AC2 rerun after building editor-scene-cli dep binary; AC3 mid-stroke poll adapted to buffered semantics: preview asserted on canvas + doc-untouched asserted, final-pixel asserts unchanged and capture-loss now also asserts whole-stroke discard), task765 3/3; tsc --noEmit clean; eslint-ratchet OK 0 new; clippy 0 warnings on changed lines (pre-existing sprite.rs warnings untouched). Release wasm rebuilt via tools/wasm-build ensure.

Integration notes: no passport added (CLI-only like sprite-batch; CAPABILITIES 139 and served-86 pins untouched, sprite.compose_export contract unchanged); compose_export refactor guarded by 798 tests green; derived_only skip-if-false keeps every pre-existing sidecar revision byte-identical; TASK-818 still off main (expected additive rebase, disjoint files). NOT_RUN express: native Bevy window pointer/keyboard/focus/scaling legs (818 reserve; headless sandbox, no live window), UI-T01/UI-T04 wholly, web selection-tool and tags UI legs, derived badge browser render, literal celda-24/25 native fixture. Revert: git revert 5a60566 2d9f41d (claim board-only). Tmpdirs: /var/tmp/mcode-820 (worktree+target), /var/tmp/mcode-820-tmpdir (TMPDIR, clippy-820.txt). One stray snapshot PNG from an aborted unscoped playwright run was removed (own artifact, frontend/tests/keyboard-shortcuts.spec.ts-snapshots/).

---

created: 2027-01-01T22:23:34Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Integración técnica: servicio sprite/atlas probado fuera de la ventana distribuida; la ventana de producto no abre Sprite/Atlas (2,3,4 mantienen Escena). Aceptación funcional (paridad.csv): UI-T01..UI-T09 BLOQUEADO (9); AC5 abierto por su regla. Certificación: pendiente en ventana real; dimensiones de ventana: visible, teclado, estado, efecto, persistencia.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-820", "obligations": [{"id": "UI-T01", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T02", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T03", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T04", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T05", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T06", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T07", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T08", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "UI-T09", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---

created: 2027-01-02T02:32:49Z

---

Claim R07 reopen (native window leg) on branch mcode/task-820 (base a32c41c=origin/main) in isolated worktree /var/tmp/mcode-820. Reserve: NEW module crates/editor-bevy/src/bin/play-window/studio_spaces/sprite_atlas.rs (space-2 panel, own state/logic/tests) + minimal bounded registration in studio_ui.rs (mod decl, panel swap at the SpriteAtlas shell site, input branch/params). Consume-only: editor-application sprite_cli regenerate/load + editor-model SpriteSession/SpriteOp. Untouched: studio.rs, room_camera.rs, editor-application/editor-model sprite+atlas domain, other lanes (817b studio_ui regions, 822 animation, 824 rigging). No push. No close: native-studio acceptance (UI-T01..T09) pending independent verification.

---

created: 2027-01-02T03:03:53Z

---

Evidence R07 native-space-2 lane (candidate 9f36618 claim, ffea381 feat, eb774b4 refactor; base a32c41c=origin/main). No push, no close; AC boxes unchecked; native-studio acceptance pending independent verification.

What changed: NEW module crates/editor-bevy/src/bin/play-window/studio_spaces/sprite_atlas.rs (1791 lines incl. 8 tests) owns space 2: session-backed panel over the selected entity's sidecar (resources/ convention via default_sidecar_path), checker-composited canvas ImageNode, mouse strokes (preview_stroke while dragging, commit as ONE history entry on release inside, cancel whole on release outside), keyboard cursor + P/E dabs, palette swatches (doc palette else fallback six) with active border, frame/layer nav, eye toggle, sprite undo/redo, Regenerate (diff vs loaded base -> sprite_cli::regenerate_sprite_frame with expected_revision; identity = sidecar path conserved; rejections name the path and leave PNG+sidecar untouched), Reload. studio_ui.rs registration only: 10 hunks / +123-4 (mod decl, State insert in setup, panel swap at the SpriteAtlas shell site, InputRes ResMut+identity, input params, tools-loop Button branch, SpriteAtlas arm before the generic space return). Untouched: studio.rs, room_camera.rs, editor-application/editor-model domain (consume-only), spaces 3/4 shells.

Tests (bld rust, TMPDIR=/var/tmp/mcode-820-tmpdir, CARGO_TARGET_DIR=worktree target): bin play-window suite 102/102 (94 pre-existing incl. 819 space tests + 8 new: pointer_pixel, segment_cells, stroke preview/cancel/commit-one-entry, pending_ops replay+undo-shrink, display checker/cursor, load missing/broken/derived/empty, regenerate roundtrip+negative-keeps-PNG, App twin keyboard paint+regenerate+negative reload). clippy: no warnings in changed files. rustfmt clean on both files. No PipelineK run (per lane scope).

Live window PASS legs (podman localhost/mcode-live, Xvfb :99 1280x800, never host DISPLAY; worktree debug binary; fixture = copy of proyecto-1280 + hero entity 64x48 sidecar in /var/tmp/mcode-820-tmpdir/proyecto820): screenshots capturas820/820kb-space2-hero.png (panel renders, hero loaded, canvas+palette), 820kb-regenerado.png (status Regenerado with revision/pixels), 820ms-trazo-raton.png (mouse drag stroke along canvas row). Disk-verified: retouch row0 x0-1 magenta after keyboard paint (P, Right, P) + R regenerate; row0 x0-13 continuous magenta after mouse drag + R; base layer pixel intact; hero.png rewritten as real PNG (single-frame in place). ASCII fix after first shots (default font lacks middot/times glyphs) re-verified in mouse run.

NOT_RUN / gaps (AC5 stays open; never counted PASS): UI-T01 clip explorer 17 clips NOT_RUN (info line shows doc tags only; atlas manifest/clip wiring pending); UI-T02 wrap cell strip NOT_RUN (prev/next + counter only, no absolute atlas index); UI-T04 atlas crop/use inspector NOT_RUN; UI-T05 swatch-click live leg NOT_RUN (tint/border logic in input loop, keyboard paint verified); UI-T07 eraser live leg NOT_RUN (wired, domain-tested); UI-T08 eye-toggle live leg NOT_RUN (wired); UI-T09 Escena representation refresh NOT_RUN (canvas/sidecar/PNG disk PASS; loader texture cache/B04 lane may show stale sprite until reload); REF-ASE-03 fill, REF-ASE-07 symmetry, REF-ASE-08 tags UI, REF-ASE-12 selection UI, REF-ASE-06 dup/move, REF-ASE-05 opacity NOT_RUN in this panel (domain/service legs pre-existing); F-key fit not bound in space 2 (zoom buttons/keys instead); brush fixed 1px; multi-frame sheet rewrite NOT_RUN (frame PNG beside sidecar; sheet repack is TASK-821); literal 160x128 celda-24/25 fixture NOT_RUN (64x48 live fixture).

Merge risks: 817b (studio_ui.rs setup/input regions overlap my 10 hunks; module file disjoint - keep both registrations and my arm before the generic space return on rebase); 822/824 add sibling modules studio_spaces/* with analogous arms beside mine (names are module-scoped, no collision expected). Revert: git revert eb774b4 ffea381 9f36618. Tmpdirs: /var/tmp/mcode-820 (worktree+target), /var/tmp/mcode-820-tmpdir (TMPDIR, capturas820, proyecto820, drive820.sh; podman needed :z relabels on glibc/tmpdir mounts and absolute worktree binary path).

---

created: 2027-01-02T03:06:24Z

---

Addendum: 817b landed on origin/main (ffb9fa6) during this lane; branch rebased cleanly onto it (no conflicts; merge-tree preview clean). Final candidate hashes: 97f77fb claim, b4f6007 feat, 0b6ed26 refactor, 906c327 evidence (pre-rebase SHAs in the evidence comment above were 9f36618/ffea381/eb774b4/eab1cbd). Post-rebase: bin suite 105/105 (817b +3 tests included, mine unchanged 8/8); diff vs origin/main = 3 files (backlog, new sprite_atlas.rs, studio_ui.rs +123-4 in 10 bounded hunks). Post-rebase live run (tag 820rb, fixture reset): capturas820/820rb-regenerado.png viewed - panel renders with 817b DejaVu font, Regenerado status revision ec77189cda/pixeles c1b9f2fa76 identical to pre-rebase run, disk retouch (0,0)(1,0) magenta + base intact + PNG magic. No push, no close.

---

created: 2027-01-02T11:46:55Z

---

Claim lote carga meta-only (2027-01-02): implementador en worktree /var/tmp/mcode-820load rama mcode/task-820load base origin/main 1050d60 (no habian aterrizado 812/819). Objetivo: abrir en el panel del espacio 2 un recurso con .png.meta.json y sin .sprite.json (p. ej. stanley.png de Islas) cargando el PNG visible sin inventar identidad y sin escribir al cargar; regenerar solo desde accion explicita siguiendo el servicio E2-01 ya integrado (sprite_cli). Reserva: solo crates/editor-bevy/src/bin/play-window/studio_spaces/sprite_atlas.rs (loader del panel), consumo de sprite_cli; sin tocar studio_ui.rs salvo imprescindible (preferible cero), animation.rs, rigging.rs, studio.rs, room_camera.rs ni otros worktrees. Sin cambio de estado, sin cierre, sin push. Builds bld, CARGO_TARGET_DIR=$PWD/target, TMPDIR=/var/tmp/mcode-820load-tmpdir.

---

created: 2027-01-02T11:59:12Z

---

Evidencia lote carga meta-only (sin cierre, sin push). Commits: claim 9010e37 + feat 5ad9aea sobre origin/main 1050d60, rama mcode/task-820load, worktree /var/tmp/mcode-820load. Unico fichero de codigo: crates/editor-bevy/src/bin/play-window/studio_spaces/sprite_atlas.rs (+311/-20); studio_ui.rs, studio.rs, animation.rs, rigging.rs, room_camera.rs y editor-application/editor-model intactos (solo consumo de sprite_cli: default_sidecar_path, import_sprite_sheet_file, save_sprite_sidecar, regenerate_sprite_frame). Convencion aplicada: precedencia 1) <stem>.sprite.json autoral si existe (sin cambio), 2) si no, PNG existente con <png>.png.meta.json se importa EN MEMORIA como hoja derivada 1x1 (derived_only, capa Sheet, fps por defecto 12) sin escribir nada al cargar y conservando la identidad existente (asset de la entidad + rutas PNG/meta resueltas; el status nombra PNG, meta y el .sprite.json ausente), 3) sin ninguno, error nombrado como hoy (Fuente sprite no encontrada en <stem>.sprite.json). Regenerar una fuente meta-only crea el <stem>.sprite.json desde la base importada y sigue por el servicio guardado E2-01 (par atomico + read-back); el status dice explicitamente 'sidecar sprite creado explicitamente en ...' y a partir de ahi rige la via autoral. Tests (bld rust, TMPDIR=/var/tmp/mcode-820load-tmpdir, CARGO_TARGET_DIR=$PWD/target, shim tools/alsa-shim.sh generado una vez en target/): suite binaria play-window 153/153, con 4 nuevos load_meta_only_png_derived_without_writing (solo meta: sesion derivada, flip 3x2 exacto, cero escrituras), load_sprite_json_wins_over_meta_sidecar (ambos: gana el autoral 4x3/2 frames), load_without_meta_or_sprite_names_path (ghost nombra ghost.sprite.json; meta+PNG roto nombra el PNG sin inventar sidecar) y regenerate_meta_only_creates_sprite_sidecar_explicitly (pinta, regenera, sidecar creado y nombrado, PNG reescrito coherente, meta intacto, segunda regeneracion autoral sin crear). rustfmt limpio en el fichero (cargo fmt del paquete revertido salvo este fichero); cargo check --bin play-window 0 avisos en sprite_atlas.rs; clippy --bin play-window bloqueado por el error deny preexistente never_loop en editor-model (fichero no tocado), sin llegar al binario. Ventana real podman localhost/mcode-live (Xvfb :99 1280x800, binario debug /wt/target/debug/play-window :ro,z, copia del proyecto Islas en /var/tmp/mcode-820load-tmpdir/proyecto-820, guion drive820.sh derivado de drive815.sh sin el paso ctrl+s para exigir byte-identidad, nunca DISPLAY del host): inicial sha256 98d4804a... (identico al lote UI-S12 de TASK-815); abrir desde Stanley (clic y tecla O) -> 820load-fuente-ida.png 266060b8... muestra el panel con stanley.png CARGADO (titulo derivado sin capas autorales, Entidad player 102x102 fotograma 1/1 capa Sheet visible, lienzo checker con el personaje); Volver a Escena y tecla 1 reproducen el mismo sha256 2906696e... con Player recuperado en (-270,-116). Disco: sha256 de scenes/*.scene.json, stanley.png, stanley.png.meta.json y project.json identicos antes/despues (muelle 4dfc2232...) y NO existe stanley.sprite.json tras cargar (nada escrito al cargar). NOT_RUN honesto: regenerar en vivo desde el panel meta-only no ejecutado (cubierto por el test focal citado); PipelineK completo no ejecutado por consigna; la afirmacion PASS de UI-S12 queda para el assessment de TASK-815. Tarea sigue In Progress, sin cierre. Tmpdirs: /var/tmp/mcode-820load (worktree+target), /var/tmp/mcode-820load-tmpdir (TMPDIR, capturas/, proyecto-820, drive820.sh, logs). Revert: git revert 5ad9aea 9010e37.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD cdf769760452 tree 5561b9bbec2f; closed via scripts/backlog-close.mjs 2027-01-01. Integrated on origin/main dc238f9 (rebase 4 commits 1ec6199..c8e71e0, 0 textual conflicts, disjoint files vs TASK-818/816; own-debt fixes e17c3bd Full-cohort wiring for orphan spec, 880caca TASK-726 config pin, 191ff11 clippy doc_lazy_continuation, cdf7697 prettier). Receipts quick+contracts valid for HEAD cdf769760452b4b72c748f2541155f2d0dce8aa9 tree 5561b9bbec2fa6cd69bba89ee51fa367c5750b395fcd87b6704fcb0111680fb6; contracts opensandbox-provider-tests in checks[] = PASS real lane 16/16 on persistent 127.0.0.1:18089 (generators 5 + code_mode 11, RUST_TEST_THREADS=1 under load, /sandboxes empty after). Gates: quick PASS; contracts PASS (attempt history: 1 inventory pin fail, 2 clippy-ratchet new debt, 3 prettier format fail with lane 16/16 PASS, 4 all stages pass but mint refused by expired stamp headStart e17c3bd, 5 PASS after retiring that stamp with no active run). Focal re-run on final tree: Rust 86/86 across 9 suites (sprite_studio 30, sprite_studio_stroke 7, sprite_compose_export 4, sprite_cli 7, sprite_regenerate_820 5, sprite_studio_command 2, atlas_case_799 5, atlas_packing+atlas_derivatives 26) + editor-bevy atlas_studio_command 2/2 + wasm_sprite_studio lib 2/2; capability pins intact 139 (capability_passport) / 86 (scene_cli) with golden crates/editor-protocol/capabilities.json sha256 702322774d93a6a3fdae4bf64f53be51787088ec190a392fff69052587a63763 identical to dc238f9 (no new passport, CLI-only); inventory 319/319 exit 0 + budget PASS; tsc --noEmit clean; Playwright task820 5/5, task763 3/3, task765 3/3. Domain E2-01 by AC: AC1 PASS service+CLI+web (2 frames/2 layers, paint frame2 + hide base regenerates PNG, frame1 byte-identical); AC2 PASS domain+web (cancel leaves doc/history/revision/selection identical, confirm = ONE undo entry, undo/redo exact); AC3 PASS service negative controls (broken/missing/stale/invalid reject naming path, last-valid PNG+sidecar untouched; derived_only true only for sheet import, skip-if-false byte-compat), derived-source badge browser render NOT_RUN; AC4 PASS domain+service+web legs (retouch outside drawing, hide, erase, undo x3 exact pixels, neighbour cell + base untouched), literal native 160x128 celda 24/25 fixture NOT_RUN; AC5 stays OPEN per its own rule while mandatory legs are NOT_RUN (see below). NOT_RUN express, never counted PASS: native live Bevy-window legs UI-T01 and UI-T04 wholly (TASK-818 lane, already integrated on main, not re-verified here), UI-T02/UI-T03/UI-T09 native legs (web legs PASS/PARTIAL as recorded in comment #2), REF-ASE-08 tags UI leg and REF-ASE-12 selection-tool UI leg (domain PASS, no such UI), UI-T08 native pivot-tool leg, REF-ASE-13 native leg. Matrix rows otherwise as in comment #2 on 5a60566, unchanged by rebase. Worktree /var/tmp/mcode-820 and branch mcode/task-820 left intact (nothing deleted); TMPDIR /var/tmp/mcode-820-tmpdir (gate logs, inventories). Revert: git revert cdf7697 191ff11 880caca e17c3bd c8e71e0 f12ae39 556ce50 1ec6199 (claim/evidence board-only parts noted in comment #2).
<!-- SECTION:FINAL_SUMMARY:END -->
