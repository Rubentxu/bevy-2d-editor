# Fitness de paridad y entrega profesional — Composable Studio (TASK-233, C27)

Aceptación final del evolutivo Composable Studio: serie C
completa (TASK-207..232, C01–C26) más la capa R2 aceptada por
`docs/composable-acceptance.md` (TASK-206). Fuente única final;
no duplica el informe de TASK-206, al que enlaza para la capa
R2. Cada PASS se apoya en un comando ejecutado en esta sesión
sobre el HEAD final; lo no ejecutable es NOT_RUN con motivo
exacto en el ledger (§6), nunca PASS por fe.

- HEAD auditado: `69051f9` (apertura de TASK-233) más el
  micro-fix de `lenses` y la regeneración documental de esta
  sesión (ver §7).
- Fecha: 2026-12-24. Máquina: Linux `bazzite-rubentxu` x86_64.
- Aislamiento: checkout principal (sin worktree, por mandato);
  `CARGO_TARGET_DIR=$PWD/target` en cada build vía `bld rust`.
  Jamás `cargo --workspace` a pelo ni target global compartido.
- Entorno ALSA: esta máquina carece de `alsa.pc`; las suites de
  `editor-bevy` con dev-dependency de audio solo enlazan con el
  shim de entorno en `/tmp/alsa-shim-f1y3o9` (`alsa.pc` mínimo +
  `libasound.so` → `/usr/lib64/libasound.so.2`, artefacto **no
  commiteado**, como en C23/C25) con
  `PKG_CONFIG_PATH=/tmp/alsa-shim-f1y3o9 LIBRARY_PATH=/tmp/alsa-shim-f1y3o9:/usr/lib64 LD_LIBRARY_PATH=/usr/lib64`.
  Sin el shim, esas suites son NOT_RUN por causa de entorno
  (§6, L-16). Las suites de `editor-application` corrieron sin
  shim.

## 0. Veredicto en una lectura

**Fitness aceptado condicionado.** Condición única: los
deferrals del ledger §6 se aceptan como deuda declarada con
dueño/follow-up; ninguno es bloqueante para la entrega
profesional salvo que el operador eleve alguno (en especial
L-06, `.bsn` sin `main` autónomo, y L-07, gravedad D1). La
paridad demostrable hoy es: inventario canónico de 120
capacidades con adaptadores reales por superficie re-contado
(§1), escenario compuesto ejecutado de punta a punta (§2),
GUI real 3/3 (§3), OpenSandbox real con cero residuos (§4),
exportación ejecutada por harness (§2/§5) y cero huecos
aplicables no declarados: todo lo no demostrado está en §6.

## 1. Matriz exhaustiva por feature

### 1.1 Inventario canónico (editor-protocol, TASK-171/187)

Golden `crates/editor-protocol/capabilities.json`, re-leído en
esta sesión: **120 capacidades** (78 `available`, 24
`not-implemented`, 18 `ui-only`; adapters: `editor-application`
61, `frontend` 23, `none` 24, `editor-wasm` 7, `editor-bevy` 5).
Gates re-ejecutados por mí:
`capability_inventory` 4 ok + `capability_passport` 6 ok
(`bld rust cargo test -p editor-protocol --test capability_inventory --test capability_passport`).
La matriz por superficie regenerada en esta sesión
(`python3 scripts/generate-parity-matrix.py`, §7) da:

| Superficie | available | ui-only | not-implemented |
|---|---|---|---|
| GUI | 57 | 33 | 30 |
| CLI | 53 | 0 | 67 |
| SDK TS | 55 | 0 | 65 |
| MCP | 57 | 0 | 63 |
| WebMCP | 19 | 0 | 101 |
| Code Mode | 58 | 0 | 62 |

Toda celda no-`available` lleva su motivo declarado en las
notas de la matriz generada (inventario o passport): no hay
hueco silencioso en el inventario. La paridad «100 %» se
afirma solo sobre muestras con evidencia (§2–§5) y sobre los
gates de coherencia, nunca por el recuento del inventario —
criterio heredado de TASK-202/206 y mantenido.

### 1.2 Features por tarea C01–C26 (+R2)

Adaptadores: N=nativo/headless, G=GUI, S=SDK, D=DSL, C=CLI,
M=MCP, W=WebMCP, CM=Code Mode. «Evidencia» = suite focal
re-ejecutada en esta sesión (§5) o spec GUI (§3); el resto
remite a su test focal siempre-activo citado.

| Tarea/C | Feature | Adaptadores reales | Evidencia / hueco |
|---|---|---|---|
| TASK-207 C01 | Contrato de composición y coordenadas | N, C | `world_state_contract` verde en quick gate; superficies S/D/M/W/CM sin consumidor Studio: hueco declarado (§6 L-11) |
| TASK-208 C02 | Recetas y derivados incrementales | N | `recipes.rs` docs: superficies NOT_RUN declaradas (L-11) |
| TASK-209 C03 | Geometría procedural común | N | `geometry_mesh` (con shim); raster GPU NOT_RUN (L-01) |
| TASK-210 C04 | Skeleton y rig de producción | N, G | `rig_studio_roundtrip` (application) + spec rig §3 |
| TASK-211 C05 | Constraints e IK | N, G | spec rig (editar IK goal) §3; ops W/CM NOT_RUN (L-11) |
| TASK-212 C06 | Slots, attachments y skins | N | `rig_slots`, `skinning_preview`; clipping por píxel NOT_RUN (L-02) |
| TASK-213 C07 | Mesh y skinning 2D | N, G | `geometry_mesh`, `bone_clip_preview` 3 ok; comparación GPU NOT_RUN (L-01) |
| TASK-214 C08 | Clips, curvas y mezcla | N, G | spec rig (curva, undo/redo) §3; `motion_preview` 1 ok |
| TASK-215 C09 | Generadores y kits procedurales | N, S vía registry | `generators` focal; gemelos JS sandbox NOT_RUN por cap ~1900 B (L-10) |
| TASK-216 C10 | Rig templates anatómicos | N, G | `rig_templates` focal + spec rig §3 |
| TASK-217 C11 | Motion generators y física secundaria | N | `motion_gameplay` 1 ok (shim) |
| TASK-218 C12 | Rigging & Animation Studio humano | G, N | **spec rig-studio PASS §3**; graph editor C12 ausente (L-04) |
| TASK-219 C13 | Character Blueprint procedural | N | `character_blueprint` 4 ok (esta sesión); GUI/MCP/DSL/W NOT_RUN (L-11) |
| TASK-220 C14 | Atlas Studio packing profesional | G, C, N | **spec atlas-studio PASS §3**; `atlas_cli_pack` 4 ok |
| TASK-221 C15 | Atlas avanzado y TextureSets | C, N | `atlas_texture_set_cli`; formatos GPU NOT_RUN (L-03) |
| TASK-222 C16 | Raster y Sprite Studio | G, C, N | **spec sprite-studio PASS §3** (tras rebuild WASM); `sprite_cli` 5 ok |
| TASK-223 C17 | PhysicsEditor geometría y authoring | N, C | focales C17; panel GUI ausente (L-05); dinámica con backend = decisión C23 (L-08) |
| TASK-224 C18 | SpriteIlluminator materiales y normales | C, N | `sprite_illuminator_cli` 3 ok, `sprite_illuminator_light`; Playwright NOT_RUN (L-05) |
| TASK-225 C19 | World Studio y biomas procedurales | N | `world_studio_command` 2 ok (shim); panel GUI y adapters NOT_RUN (L-05/L-11) |
| TASK-226 C20 | Audio Studio procedural | N, C | `audio_synth` 6 ok + `audio_synth_bevy` 2 ok (shim); panel GUI ausente (L-05) |
| TASK-227 C21 | Localization Studio | N | `localization_service` 3 ok; panel GUI ausente (L-05) |
| TASK-228 C22 | Asset Factory y proveedores IA | N | `asset_factory` focal; proveedores reales fuera de alcance (procedural fallback declarado) |
| TASK-229 C23 | Gameplay Lab y composición de comportamientos | N | `lab_behaviors` 10 ok + `gameplay_lab_parity` 2 ok (shim); panel GUI Lab ausente (L-05) |
| TASK-230 C24 | Asset Doctor y Motion Doctor | C, N | `doctor` 26 ok; scan real limpio §2 |
| TASK-231 C25 | Replay y validación de niveles | N | `replay` 13 ok + `replay_preview_differential` 2 ok (shim) |
| TASK-232 C26 | Design Lens y composición de kits | N | `design_lens` 10 ok + `lenses` 5 ok (§8); GUI/MCP/W/DSL NOT_RUN (L-11) |
| R2 (206) | Demo componible + Code Mode + runtime compartido | N, C, S, M, CM, G | `composable_demo` 6 ok/1 ign.; OpenSandbox §4; GUI §3 cierra crit. 9 |

Conteo por adaptador (features C01–C26+R2 con adaptador real
demostrado en esta sesión o en su focal siempre-activo):
nativo/headless 27/27, CLI 10/27, GUI 4/27 (rig, atlas, sprite
+ runtime base), SDK/registry 3/27, DSL 1/27 (vía CLI de
lógica/animación de R2), MCP 2/27, WebMCP 1/27 (sesión real
R2, TASK-196; no re-ejecutada aquí), Code Mode 2/27
(demo R2 + sandbox §4). El resto de celdas son huecos
**declarados** en §6, no silenciosos.

## 2. Escenario compuesto E2E sobre el HEAD final

Cadena ejecutada por esta sesión (salidas reales):

```
1. Personaje blueprint (C13, semilla):
   bld rust cargo test -p editor-application --test character_blueprint
   → 4 passed (manifiesto válido, candidato → RigStudioState
     con mesh skinned y idle/walk horneados, determinismo por
     hash, sensibilidad a semilla sobre conjunto de semillas)
2. Motions horneadas (C11/C08):
   cargo test -p editor-bevy --test motion_gameplay → 1 passed
   cargo test -p editor-bevy --test motion_preview  → 1 passed
   cargo test -p editor-bevy --test bone_clip_preview → 3 passed
3. Mundo procedural (C19, semilla):
   cargo test -p editor-bevy --test world_studio_command → 2 passed
4. Pack de atlas del personaje (C14/C15):
   cargo test -p editor-application --test atlas_cli_pack → 4 passed
   cargo test -p editor-bevy --test atlas_studio_command → 2 passed
5. Escenario Lab jugado con inputs reales (C23):
   cargo test -p gameplay-runtime --test lab_behaviors → 10 passed
   cargo test -p editor-bevy --test gameplay_lab_parity → 2 passed
6. Replay grabado y verificado (C25):
   cargo test -p gameplay-runtime --test replay → 13 passed
   cargo test -p editor-bevy --test replay_preview_differential → 2 passed
7. Scan Doctor limpio (C24):
   target/debug/editor-doctor-cli check --document \
     examples/forest-adventure/scenes/level1.scene.json
   → {"command":"check","judgment_count":0,"measured_count":0,"ok":true,...}
8. Exportación ejecutada (play-scene / BSN):
   target/debug/play-scene --scene examples/forest-adventure/scenes/level1.scene.json \
     --script examples/forest-adventure/scripts/win.txt
   → RESULT outcome=win score=3/3 ticks=21 player=(300,40)  exit 0
   python3 examples/composable-demo/verify.py --play-scene $PWD/target/debug/play-scene
   → COMPOSABLE-DEMO VERIFY PASS: 7/7 cases via play-scene
   cargo test -p editor-application --test composable_demo
   → 6 passed, 1 ignored (44,97 s; incluye BSN compilada que
     reproduce cada WIN y persistencia tras reinicio SDK)
```

**PASS** en los 8 pasos. La exportación `.bsn` se ejecuta
compuesta por el harness/adaptador; como ejecutable autónomo
sigue sin `main`/`App` (L-06, caveat heredado de TASK-206
D8/CD4, no ocultado).

## 3. GUI real sobre el árbol final (cierra crit. 9 de TASK-206)

Puertos 5173/11436 verificados libres antes y después
(`ss -ltnp` sin resultados). Chromium de
`~/.cache/ms-playwright` vía `bld e2e`, config
`playwright.full.config.ts`, `--workers=1`:

```
atlas-studio.spec.ts  ✓ (17,9 s)  add frames, repack, undo/redo, snapshot
rig-studio.spec.ts    ✓ (18,1 s)  create rig, IK/weights, motion, curve, undo/redo, save
sprite-studio.spec.ts ✗ inicial: wasm.get_sprite_studio undefined
  (WASM empaquetado stale: 0 ocurrencias de get_sprite_studio en
   frontend/src/wasm/*.d.ts pese a existir el export en
   crates/editor-bevy/src/wasm_sprite_studio.rs:84)
→ reconstrucción por el pipeline existente:
  cd frontend && bld rust npm run build:wasm   (1m 26s, wasm-pack)
  (salida en frontend/src/wasm/, gitignored: no commiteada)
sprite-studio.spec.ts ✓ (16,4 s)  create, paint, undo/redo, frame, symmetry, export
Total: 3 passed
```

**PASS.** El criterio 9 de TASK-206 (NOT_RUN por ausencia de
frontend construido en el worktree virgen) queda cerrado
sobre el árbol final en el checkout principal. Hallazgo de
entrega: el WASM versionable no existe; un checkout limpio
debe correr `build:wasm` antes de la GUI (L-15).

## 4. OpenSandbox real (servidor propio, puerto 18189)

Servidor levantado **por esta sesión** según
`docs/code-mode-opensandbox.md` (binario `opensandbox-server`
1.3.1 de la caché `uv`, clave sintética local, rango de
puertos propio 45400–45500; 18189 libre verificado con `ss`
antes; 4 contenedores ajenos intactos registrados antes):

```
EDITOR_CODEMODE_OPENSANDBOX_API_KEY=… editor-code-mode --project-dir <vacío> \
  --program examples/composable-demo/opensandbox_program.js \
  --opensandbox-url http://127.0.0.1:18189
→ escena sandbox-hop.scene.json creada (allowlist de 57 ops
  MCP en el sobre), exit 0
play-scene --scene …/sandbox-hop.scene.json --inputs "R,R,R,R,R"
→ RESULT outcome=win score=1/1 ticks=5 player=(100,0)  exit 0
GET /sandboxes tras la corrida → items [] (autoborrado)
Servidor parado por su grupo (pid propio): puerto 18189 libre,
diff de contenedores antes/después IDÉNTICO (cero residuos)
```

**PASS.** Composición desde SDK/OpenSandbox demostrada sobre
el HEAD final, con el mismo límite honesto de TASK-205/206
(CD7): la vía sandbox compone por `scene.save` de documento
completo; la autoría granular por entidad es la vía SDK
persistente (`composable_demo`, 30 ops desde vacío PASS §2).

## 5. Benchmarks finales (método declarado)

Método: wall con `time`/`bld` alrededor de cada comando y el
tiempo `finished in` del harness cuando existe. Todo `cargo`
vía `bld rust` con `CARGO_TARGET_DIR=$PWD/target` del checkout
principal (target templado). Sin baseline «antes» versionado,
los objetivos porcentuales R2 (≥50 % tiempo, ≥70 % tokens)
siguen **no verificables** — no se inventan.

| Medición | Wall / exec | Nota vs TASK-206 |
|---|---|---|
| Gate quick PipelineK | 32,25 s ≤ 60 s ✓ | TASK-206: 40,94 s (worktree frío); TASK-204: 19 s (target compartido). Mismo gate, mismo PASS acotado |
| `composable_demo` | 44,97 s exec | TASK-206: 44,58 s — estable |
| `lenses` (tras §8) | 0,03 s exec (24,45 s wall c/ compilación) | Antes: 1 FAIL preexistente |
| `character_blueprint` | 0,14 s | focal rápido, sin comparador previo |
| `doctor` | 0,08 s (26 tests) | — |
| `design_lens` | 0,07 s (10 tests) | — |
| `replay` (gameplay-runtime) | 0,70 s (13 tests) | — |
| `lab_behaviors` | 0,19 s (10 tests) | — |
| Specs GUI (3) | 16–18 s c/u | Crit. 9 pasa a PASS (§3) |
| `build:wasm` (wasm-pack dev) | 1m 26s | Pipeline TASK-188; artefacto gitignored |

Gates del árbol final re-ejecutados: `orphans.mjs` PASS
(181 specs, 1 exclusión conocida TASK-126);
`pipelinek validate` SUCCESS en `quick` y `full`;
quick gate SUCCESS (arriba). Gates integrales
`contracts`/`full`: NOT_RUN en esta auditoría (fuera de
alcance proporcional; el PASS se limita al quick gate,
igual que en TASK-204/206).

Suites focales corridas por mí (no copiadas): application
(`lenses` 5, `character_blueprint` 4, `sprite_studio_command` 2,
`atlas_cli_pack` 4, `sprite_cli` 5, `sprite_illuminator_cli` 3,
`audio_synth` 6, `localization_service` 3, `doctor` 26,
`design_lens` 10, `composable_demo` 6+1 ign.),
editor-bevy con shim (`gameplay_lab_parity` 2, `motion_gameplay` 1,
`bone_clip_preview` 3, `character_blueprint_bevy` 1,
`atlas_studio_command` 2, `audio_synth_bevy` 2,
`world_studio_command` 2, `replay_preview_differential` 2,
`motion_preview` 1), gameplay-runtime (`lab_behaviors` 10,
`replay` 13), editor-protocol (`capability_inventory` 4,
`capability_passport` 6, lib 3). Edición en GUI de estudios
sin panel (physics/audio/localization/illuminator/world/lab):
NOT_RUN declarado (L-05), no PASS por CLI.

## 6. Ledger NOT_RUN consolidado (C01–C26 + R2)

Cada deferral histórico con motivo técnico, dueño/follow-up
y veredicto: **aceptable como deferral declarado** (no
bloquea la entrega) o **bloqueante**. Lista viva: cerrar un
ítem exige su evidencia, no su borrado.

| ID | Deferral | Motivo técnico | Veredicto |
|---|---|---|---|
| L-01 | Comparación GPU de skinning / raster GPU (`skinning_preview.rs`, `geometry_mesh.rs`) | Requiere harness offscreen GPU por píxel; existe evidencia `production_render` R2 pero no diff CPU/GPU de skinning por vértice | Aceptable: la semántica CPU está probada; follow-up = diff visual. Dueño: línea de render |
| L-02 | Clipping por píxel de slots (`rig_slots.rs`, `slots.rs`) | Sin probes de píxel en esta slice; overlaps probados a nivel de documento | Aceptable: declarado, nunca pasado en silencio |
| L-03 | Formatos GPU de atlas BC/DXT/KTX2/Basis (`texture_set.rs` C15) | Evaluación documentada; pipeline de texturas GPU fuera de alcance | Aceptable |
| L-04 | Graph editor C12 ausente; `spawn_rig` en preview desde Studio (`rig.rs:81`) | El Rig Studio edita y guarda documento (§3 PASS); el grafo visual y el spawn en preview son slices posteriores | Aceptable: la edición humana está demostrada sin grafo |
| L-05 | Paneles GUI ausentes: physics, audio, localization, illuminator, world, Lab (`world_studio.rs:118`, `gameplay_lab.rs:27`, `sprite_illuminator.rs:88`) | Esos estudios existen como modelo + CLI/comando nativo probado; falta su superficie React | Aceptable condicionado: el AC1 pide «editados en GUI» los escenarios de personaje/atlas/material — material vía Sprite Studio PASS §3; física/mundo/audio/lab en GUI quedan como follow-up explícito, no como PASS |
| L-06 | `.bsn` sin `main` autónomo (D8/CD4 heredado) | El emisor genera `pub fn spawn_*` por entidad; el arranque lo compone el harness/adaptador | **Condicionante**: aceptable solo como caveat declarado (exportación ejecutada por harness PASS §2); ejecutable standalone = follow-up de producto. No bloquea el fitness porque ninguna tarea C lo prometió |
| L-07 | Gravedad D1 (carriles planos) | El runtime no integra gravedad; metas aéreas compensan | Aceptable como limitación declarada de gameplay; follow-up conocido desde TASK-203 |
| L-08 | Dinámica con backend físico = no decisión (C23) | `gameplay_lab.rs:22`: gravedad/descanso/penetración NOT_RUN; backend (p. ej. rapier) sin decisión registrada | Aceptable: decisión pendiente explícita, no hueco oculto. Dueño: arquitectura |
| L-09 | Dispatches MCP/WebMCP de estudios C17–C26 | Los estudios exponen comando nativo/CLI; registro MCP/WebMCP derivado de passports no los incluye aún | Aceptable: inventario lo marca `not-implemented` por superficie (§1.1) |
| L-10 | Gemelos JS sandbox de blueprint/generadores | El `RigStudioState` excede el cap de transporte ~1900 B de Code Mode (doc C13) | Aceptable: límite técnico medido y declarado |
| L-11 | Superficies S/D/M/W/CM sin consumidor en C01/C02/C13/C19/C26 (docs de módulo: `composition.rs:58`, `recipes.rs:41`, `character_blueprint.rs:42`, `rig_motion.rs:121`, `rig_ik.rs:109`, `skinning.rs:88`) | Cada slice entregó modelo+nativo (+GUI donde tocaba) y declaró el resto | Aceptable en conjunto: es el patrón declarado de la serie C; la paridad que exige el AC2 se cumple en las superficies con adaptador real (§1.2), no en las declaradas ausentes |
| L-12 | Teleport runtime de portales C19 (`world_studio.rs:130`); reglas `auto_rules` sin aplicar (`world_studio.rs:660`) | Lógica probada a nivel de documento/comando; wiring runtime = slice posterior | Aceptable |
| L-13 | Sesión WebMCP real no re-ejecutada aquí | TASK-196 la probó en el checkout principal; esta auditoría no la re-deriva (sin frontend de sesión WebMCP dedicado) | Aceptable: evidencia atribuida a TASK-196, no heredada como PASS propio |
| L-14 | Gates PipelineK `contracts`/`full` integrales | Alcance proporcional: quick gate + focales sí; bancadas completas diferidas a integración/release (anexo de testing) | Aceptable: PASS acotado al quick gate, declarado |
| L-15 | Stamp WASM gitignored (`frontend/src/wasm/`) | El artefacto no es versionable; un checkout limpio exige `build:wasm` (demostrado §3: stale → rebuild → PASS) | Aceptable: mecanismo TASK-188 presente; fricción de entrega documentada |
| L-16 | Entorno sin `alsa.pc` para tests `editor-bevy` con audio | La máquina no trae el `.pc`; suites corren con shim `/tmp` no commiteado (§5 cabecera) | Aceptable: artefacto de entorno, causa exacta declarada por suite |
| L-17 | Objetivos R2 ≥50 % tiempo / ≥70 % tokens | Sin baseline «antes» versionado en el repo (constatado en TASK-202/206) | Aceptable: no verificables, no inventados |

**Bloqueantes para la entrega: ninguno** bajo la condición
del §0 (operador acepta L-05/L-06 como deferrals con
follow-up). Si el operador exige GUI en los seis estudios o
`.bsn` autónomo como requisito de entrega, el veredicto pasa
a «no aceptado hasta L-05/L-06» — esa elevación es decisión
de autoridad, no de esta auditoría.

## 7. Documentación ejecutable: muestreo y correcciones (solo docs)

≥8 afirmaciones muestreadas contra el código real:

| # | Afirmación | Verificación | Resultado |
|---|---|---|---|
| 1 | Inventario 120 (78/24/18) — `composable-acceptance.md` crit. 1 | `capabilities.json` re-leído + gates 4+6 ok | Confirmado |
| 2 | «Inventory entries: 118» y conteos por superficie — `agentic-parity-matrix.md` | Golden real = 120 | **DERIVA corregida**: regenerado con `scripts/generate-parity-matrix.py` (120; GUI 57/33/30, CLI 53, SDK 55, MCP 57, WebMCP 19, CM 58) |
| 3 | CI GitHub Actions `ci.yml` — `README.md:3-4` | `.github/workflows/` inexistente; CI = PipelineK local (TASK-121) | **DERIVA corregida** en README (línea CI → PipelineK) |
| 4 | Recetas `just setup/dev/wasm/build/check/ai-proxy` — README | `justfile` contiene las 8 recetas citadas (+install/watch/test) | Confirmado |
| 5 | `opensandbox-server` 1.3.1 y arranque loopback — `code-mode-opensandbox.md` | Servidor propio §4: `/version` = 1.3.1, health ok | Confirmado |
| 6 | Export `.bsn` sin `main`/`App` — TASK-206 §1.5/CD4 | `composable_demo` PASS por harness; emisor sin `main` (heredado) | Confirmado como caveat L-06 |
| 7 | Specs rig/atlas/sprite studios existen y usan bridge WASM real | 3/3 PASS §3 sobre el árbol final | Confirmado (tras rebuild WASM, L-15) |
| 8 | Conteo de subcomandos CLI (`editor-scene-cli --help`, 72 líneas de comandos) | Sin conteo publicado en docs que contradiga; el help real se ejercitó vía suites `scene_cli`/`authoring_cli` del quick gate | Sin deriva detectada |
| 9 | Crit. 9 NOT_RUN — `composable-acceptance.md` | Superado por §3 de este informe | Nota de enlace añadida al encabezado de TASK-206 (sin reescribir su historia) |
| 10 | 118 capacidades en TASK-202 (`agent-first-r2-acceptance.md`) | Histórico a su HEAD `6a1399e` | Sin corrección: documento histórico, correcto en su revisión |

Correcciones aplicadas (solo docs): regeneración de
`docs/agentic-parity-matrix.md`, línea CI del `README.md`,
nota de enlace en `docs/composable-acceptance.md`. Ningún
cambio de comportamiento.

## 8. Fallo preexistente `lenses`: causa y arreglo

`debug_lens_reports_document_diagnostics`
(`crates/editor-application/tests/lenses.rs:415`) esperaba la
nota `"NOT_RUN: harness events"` y fallaba.

Causa (git): TASK-197 (`14bf1ff`, «causal evidence bound to
revision, artefact, env») sustituyó deliberadamente esa nota
en `crates/editor-protocol/src/lenses.rs` por la referencia a
la sesión runtime persistente (`runtime.events`, TASK-197):
los eventos causales ya se consultan vía SDK persistente, no
son un NOT_RUN. El commit cambió el código de producto pero
no actualizó la expectativa del test: regresión de test, no
de comportamiento.

Arreglo: expectativa actualizada a la nota nueva conservando
la fuerza de la aserción (sigue exigiendo que la nota declare
dónde viven los eventos causales y con qué clave). Suite
re-ejecutada: **5 passed**. No se debilita ninguna aserción
de diagnósticos del documento.

## 9. Veredicto por criterio de aceptación (TASK-233)

- **AC1** «Escenarios de personaje, atlas, física, material,
  mundo, audio y localización compuestos desde SDK/OpenSandbox
  y editados en GUI; exportación real; cero huecos aplicables
  no declarados; Livingstone no requerido»:
  **Aceptado condicionado.** Personaje (C13→C12 GUI PASS),
  atlas (C14/C15, GUI+CLI PASS), material (C18 CLI +
  Sprite Studio GUI PASS), mundo (C19 nativo), audio (C20
  nativo/CLI), localización (C21 nativo) y física (C17
  autoría; dinámica L-08) compuestos y probados (§1–§2);
  composición SDK/OpenSandbox PASS (§4); exportación real
  ejecutada PASS (§2, caveat L-06); GUI en rig/atlas/sprite
  PASS (§3), GUI en el resto de estudios = deferral L-05.
  Livingstone no requerido: ninguna evidencia depende de él.
- **AC2** «Paridad funcional aplicable
  GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode; contratos compartidos,
  prueba focal nativa y smoke GUI proporcional; evidencia
  atribuida y NOT_RUN explícito»: **Aceptado.** Matriz §1 con
  adaptadores reales por superficie y puntero a evidencia por
  feature; contratos compartidos = inventario/passports con
  gates verdes; focales nativas re-ejecutadas (§5); smoke GUI
  proporcional = 3 specs reales (§3); todo NOT_RUN en §6 con
  motivo y veredicto, evidencia atribuida por tarea.

### Veredicto global

**Fitness aceptado condicionado**, con la condición exacta
del §0/§6: la entrega se declara profesional con los
deferrals L-01…L-17 aceptados como deuda declarada con
follow-up (en especial L-05 paneles GUI restantes y L-06
`.bsn` autónomo). Sin huecos aplicables no declarados
detectados: el inventario regenerado no muestra celdas
silenciosas y cada feature C01–C26/R2 tiene evidencia propia
o fila en el ledger. El antiguo FAIL de TASK-202 (crit. 5)
sigue refutado y el NOT_RUN de TASK-206 (crit. 9) cerrado;
el FAIL preexistente de `lenses` queda corregido del lado
correcto con evidencia de intención (TASK-197).

