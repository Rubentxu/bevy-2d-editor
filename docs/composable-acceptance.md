# Aceptación independiente de plataforma y demo componible (TASK-206)

> El criterio 9 (GUI de navegador) quedó cerrado por TASK-233
> sobre el HEAD final: ver `docs/composable-fitness.md` §4
> (specs rig/atlas/sprite PASS tras reconstruir el WASM).
> Este documento se conserva como capa R2 histórica.

Auditor independiente, mandato adversarial como en TASK-202
(`docs/agent-first-r2-acceptance.md`): ningún cierre de
TASK-202/203/204/205 se acepta sin re-derivación. Cada PASS se
apoya en un comando ejecutado en esta sesión sobre el HEAD
auditado; lo no ejecutable aquí es NOT_RUN con motivo exacto,
nunca PASS por fe. Sin corrección de código de producto: los
FAIL son hallazgos para tareas nuevas.

- HEAD auditado: `8ec72f4` (cierre de alcance TASK-206, sobre
  `f36cdf3`, cierre de TASK-205).
- Fecha: 2026-12-24. Máquina: Linux `bazzite-rubentxu` x86_64,
  GPU NVIDIA RTX 4060 Ti (Vulkan 620.85.02, observado en
  `production_render`).
- Aislamiento: worktree Git propio; `CARGO_TARGET_DIR=$PWD/target`
  (raíz del worktree) en **cada** build vía `bld rust`. Jamás
  `cargo --workspace` a pelo ni el target-dir global compartido.
  Builds en frío en este worktree salvo indicación (sccache
  caliente de la máquina sí aplica).
- Script reproducible: `tools/task206-benchmark.sh` versionado
  junto a este informe (legs del demo y `play-scene`; los tests
  focales se citan con comando exacto en §3).

## 1. Demostrador componible (TASK-205) — re-ejecución propia

### 1.1 Construcción desde vacío vía SDK persistente

```
md5sum examples/composable-demo/scenes/*.scene.json   (commiteado)
  b289ff8b… hop-pickups   14026773… patrol-dodge   d0462bfb… score-gate
python3 examples/composable-demo/build_demo.py \
  --project-dir /tmp/task206-demo-RbuknW \
  --server $PWD/target/debug/editor-sdk-server      (directorio vacío)
→ COMPOSABLE-DEMO BUILD PASS: 30 steps, 3 scenarios   wall 0,198 s
cmp escenas commiteadas vs reconstruidas → IDENTICAL ×3
Segunda corrida sobre el mismo dir (idempotencia) → md5 idénticos ×3
```

**PASS.** Autoría desde vacío determinista byte-idéntica,
re-derivada (no heredada del md5 de TASK-205).

### 1.2 WIN y fallo deliberado por escenario (`play-scene` de producto)

```
python3 examples/composable-demo/verify.py --play-scene $PWD/target/debug/play-scene
→ 7/7 PASS, wall 0,446 s:
  hop-pickups-win             win        2/2 ticks=11  exit 0
  hop-pickups-lose-hazard     lose_hazard 1/2 ticks=6   exit 1
  patrol-dodge-win            win        2/2 ticks=15  exit 0
  patrol-dodge-lose-enemy     lose_enemy 1/2 ticks=11  exit 1
  score-gate-win              win        1/1 ticks=15  exit 0
  score-gate-gate             playing    0/1 ticks=9   exit 2
  score-gate-lose-enemy       lose_enemy 0/1 ticks=15  exit 1
play-scene sobre la escena RECONSTRUIDA en /tmp (no la commiteada):
  hop win → win 2/2 ticks=11 exit 0 · lose → lose_hazard ticks=6 exit 1
bld rust cargo test -p editor-application --test composable_demo
→ 6 passed, 1 ignored (regenerador BSN), exec 44,58 s, wall 48,09 s
  (incluye bsn_exports_reproduce_each_win y persistencia hop-pickups
   con reapertura tras reinicio de servidor SDK)
```

**PASS** en los 6 frentes: construcción desde vacío, WIN×3, fallo
deliberado×3 + gate sin-pickup, test focal (loader headless +
runtime persistente + exportación BSN compilada).

### 1.3 OpenSandbox (servidor propio, puerto 18189)

Servidor levantado **por esta sesión** según
`docs/code-mode-opensandbox.md` (binario `opensandbox-server`
1.3.1 de la caché `uv`, clave sintética local, rango de puertos
propio 45200–45300; 18089/18189 libres verificados con `ss`
antes). Programa versionado `opensandbox_program.js` sobre
proyecto vacío:

```
EDITOR_CODEMODE_OPENSANDBOX_API_KEY=… editor-code-mode --project-dir <vacío> \
  --program examples/composable-demo/opensandbox_program.js \
  --opensandbox-url http://127.0.0.1:18189
→ outcome=completed, mcp_calls=4 (scene.create/scene.save/inspect/
  scene.get), stdout "OPENSANDBOX_SCENE_SAVED entities=4", exit 0
play-scene --scene <vacío>/scenes/sandbox-hop.scene.json --inputs "R,R,R,R,R"
→ RESULT outcome=win score=1/1 ticks=5 player=(100,0)  exit 0
GET /sandboxes tras la corrida → items [] (autoborrado)
Servidor parado por su grupo (pid propio): puerto 18189 libre,
diff de contenedores antes/después IDÉNTICO (4 ajenos intactos,
cero residuos; filtro ancestor=execd sin resultados nuevos).
```

**PASS** vía OpenSandbox, con el mismo límite honesto de
TASK-205 (CD7): composición por `scene.save` de documento
completo; la autoría granular por entidad es la vía SDK
persistente de §1.1 (30 ops). Ambas vías verificadas por mí.

### 1.4 GUI — ver §2, criterio 9 (NOT_RUN de navegador en este
### worktree; sesión nativa PASS como sustituto, no como paridad)

### 1.5 Exportación ejecutada

`bsn_exports_match_emitter_output` + `bsn_exports_reproduce_each_win`
ok dentro del test focal (§1.2). Caveat heredado CD4/D8: cada
`.bsn` exportado contiene solo `pub fn spawn_*` por entidad
(hop-pickups: 8; level1 de Forest: 10) y **sin `main`/`App`**
(grep vacío por mí): la exportación se ejecuta compuesta por el
harness/adaptador, no como ejecutable autónomo. **PASS con
caveat** (mismo plano que el criterio 8).

## 2. Release Gate R2 — 12 criterios re-verificados tras TASK-203/204

| # | Criterio | TASK-202 | TASK-206 (evidencia propia) |
|---|----------|----------|------------------------------|
| 1 | Paridad API real | PASS (muestra) | **PASS (muestra).** `capability_inventory` 4 ok + `capability_passport` 6 ok. Inventario actual: 120 capacidades (78 available, 24 not-implemented, 18 ui-only) — creció +2 desde las 118 de TASK-202. Muestra independiente por zancada (n=12 de las 78 available) contra código real: las 12 existen fuera del inventario (p. ej. `SceneAssetApi.place_instance` → `authoring.rs:629`; `CodeApi.write_source_file` → `editor-bevy/src/lib.rs:1421`; `editor-mcp.scene.save` → `editor-mcp-server.rs:545`; `scene.create`/`logic.disconnect`/`anim.clip_rename` → dispatch en `editor-mcp-server.rs`/`editor-code-mode.rs`). Cruce con la muestra TASK-202 (`RuntimeApi.enter_play_mode` → `editor-wasm/src/lib.rs:906`, `editor-codemode.run` → binario real ejecutado en §1.3): sin huecos en ninguna de las dos muestras. La paridad se afirma solo sobre muestras, nunca por inventario. |
| 2 | CLI/SDK/DSL/MCP/WebMCP | PASS caveat | **PASS con caveat.** `scene_cli` 5 ok, `sdk_persistent_server` 2 ok (22,97 s), `logic_animation_cli` 2 ok (DSL/lógica), `mcp_stdio` 5 ok, derivación WebMCP→catálogo dentro de `capability_passport` 6 ok. Sesión gráfica WebMCP real: NOT_RUN aquí (sin frontend construido en este worktree; ver crit. 9). |
| 3 | Code Mode en OpenSandbox real | NOT_RUN | **PASS.** Servidor propio (§1.3): 10 tests ignored ok (11,86 s: egress, límites de salida/llamadas/tiempo/recursos, secretos ausentes, path-escape, medición composed-vs-direct, composed crea y valida escena, allowlist) + `sdk_bundle_program_runs_inside_sandbox` ok con bundle TS compilado por mí (`tsc` del checkout principal usado solo como herramienta; fuentes de este worktree), 3,63 s. Total **11/11**. `/sandboxes` vacío tras las pruebas; servidor apagado por grupo, puerto libre, cero contenedores residuales (diff antes/después idéntico). Sin servidor, el gate fail-closed sigue verde: `code_mode` sin `--ignored` → 3 ok. |
| 4 | Runtime headless compartido | PASS | **PASS.** `shared_runtime_equivalence -- --ignored` → 2 ok (0,12 s, incluye detección de divergencia deliberada); `differential_contract` (en `editor-application`) → 2 ok (44,78 s). |
| 5 | Videojuego completo por agente | FAIL | **PASS con caveat** (base del FAIL refutada en §4.1). Desde el binario de producto construido en esta sesión: `play-scene --scene examples/forest-adventure/scenes/level1.scene.json --script …/win.txt` → `RESULT outcome=win score=3/3 ticks=21 player=(300,40)`, exit 0. Ticks idénticos a TASK-201/203 (pickups 4/11/19, WIN 21). Caveats que persisten y no se ocultan: (a) L2/L3 solo con aserción estructural (`committed_levels_are_structurally_complete`); el playthrough es L1; (b) D1 sin gravedad (carriles planos, meta aérea a y=40); (c) el `.bsn` exportado no es ejecutable autónomo (§1.5). Como partida completa ejecutada por runtime de producto sin driver de test: demostrado. Como producto standalone cerrado: no. |
| 6 | Partida + negativos | PASS caveat | **PASS con caveat.** `play-scene` propio: WIN ticks=21 exit 0; `lose-hazard` → `lose_hazard 0/3 ticks=7` exit 1; `lose-enemy` → `lose_enemy 0/3 ticks=35` exit 1; sonda `RESTART` (`R,R,RESTART,…`) → `playing 0/3` (estado restaurado, exit 2). `forest_adventure` → 5 ok (45,09 s): los tres adaptadores (headless, persistente SDK, BSN compilada) deciden WIN/LOSE/score/restart con el runtime compartido; el test aserta restauración exacta del snapshot tras restart. Caveat: D1/D5 (sin gravedad, sin cámara/HUD) y plataformas sin colisión sólida (residuo D3). |
| 7 | Render offscreen/animación | PASS | **PASS.** `production_render -- --ignored` → 1 ok en 5,72 s sobre RTX 4060 Ti / Vulkan 620.85.02 (animación por píxeles, replay y export con diff 0,0, según el harness). |
| 8 | Exportación compilada+ejecutada | PASS harness / FAIL standalone | **PASS con caveat.** Compilada y ejecutada en los adaptadores de test (Forest: `bsn_export_level1_matches_emitter_output` ok; demo: `bsn_exports_reproduce_each_win` ok, §1.2/§1.5). Standalone: los `.bsn` no arrancan nada por sí solos (sin `main`/`App`, §1.5) — D8/CD4 sigue abierto como limitación de producto, correctamente registrado por TASK-203/205. |
| 9 | Editable desde GUI | NOT_RUN | **NOT_RUN (navegador) en este worktree, con evidencia.** Este worktree virgen no tiene `frontend/node_modules`, ni `frontend/dist`, ni `frontend/src/wasm/` (gitignored): la preview exige build wasm + dev server + Playwright local, no reutilizable sin coste ni sin tocar árboles ajenos/paralelos; el Chromium 151 de `~/.cache/ms-playwright` sí existe (`--version` ok). Sustituto nativo PASS (no paridad GUI): `sdk_persistent_server` 2 ok, persistencia de Forest tras reinicio ok, y §1.2 (apertura `open` + relaunch con snapshot idéntico). TASK-204 probó la GUI real en el checkout principal @`da6055f` (2 passed); esa corrida **no** es re-ejecutable desde un worktree sin frontend y no la heredo como PASS. |
| 10 | Caché WASM invalidada | PASS discrep. | **PASS con caveat.** Mecanismo presente en los 3 pipelines (`full`, `contracts`, `performance`: stage `wasm-artifact`, grep por mí). En este worktree: `cargo build -p editor-wasm --target wasm32-unknown-unknown --locked` ok (158,30 s en frío; artefacto sha256 `191861083e…`) y `source_files_cache` 8 ok. Pata de empaquetado/stamp: NOT_RUN aquí — `frontend/src/wasm/` no existe en un checkout limpio (gitignored); el stamp realineado de TASK-204 quedó en su árbol local, no versionable (la propia TASK-204 lo nota). |
| 11 | Regresiones PipelineK | NOT_RUN parc. | **PASS acotado (quick gate).** Gate creado por TASK-204, re-ejecutado por mí: `bld rust pipelinek run pipelines/ci/quick.pipeline.kts` → `Pipeline finished with SUCCESS`, wall **40,94 s ≤ 60 s** (ver §3 para método). `orphans.mjs` → PASS (181 specs, 180 ejecutadas, 1 exclusión conocida TASK-126). Gates integrales `contracts`/`full`: NOT_RUN en esta auditoría (fuera de alcance proporcional; el PASS se limita al quick gate, igual que en TASK-204). |
| 12 | Aceptación independiente | PASS | **PASS.** Este informe con comandos, salidas y tiempos propios por criterio y frente del demo. |

**Resumen R2 TASK-206: 11 de 12 en PASS/PASS-con-caveat re-derivados;
1 NOT_RUN (crit. 9, navegador, por ausencia de frontend construido
en este worktree); 0 FAIL.** Frente demo (§1): construcción,
WIN/fallos, OpenSandbox y exportación PASS (exportación con
caveat D8/CD4); GUI de navegador NOT_RUN por la misma causa.

## 3. Benchmark reproducible actualizado

Método: `/usr/bin/time -f "WALL %e s"` alrededor de cada comando
y el tiempo `finished in` del propio harness cuando existe.
Todo `cargo` vía `bld rust` con `CARGO_TARGET_DIR=$PWD/target`
de **este worktree** (target en frío al inicio de la sesión;
sccache de máquina caliente). Reproducible con
`bash tools/task206-benchmark.sh` (legs demo/play-scene) y los
comandos de la tabla.

| Medición | Wall | Exec (harness) | Notas |
|----------|------|----------------|-------|
| Build `editor-sdk-server` + `editor-code-mode` (frío) | 178 s aprox. | — | cargo informó 2m58s; target virgen del worktree |
| Build `play-scene` (frío, tras lo anterior) | 95 s aprox. | — | cargo informó 1m35s |
| `build_demo.py` desde vacío (30 ops SDK) | 0,198 s | — | Servidor SDK recién compilado; `/tmp` vacío |
| `verify.py` 7/7 vía `play-scene` | 0,446 s | — | Binario propio; escenas commiteadas |
| `composable_demo` (focal) | 48,09 s | 44,58 s | 6 passed, 1 ignored |
| `forest_adventure` (focal) | 48,37 s | 45,09 s | 5 passed, 1 ignored |
| `differential_contract` | 47,92 s | 44,78 s | 2 passed |
| `sdk_persistent_server` | 23,98 s | 22,97 s | 2 passed |
| `capability_inventory`+`passport` | 26,53 s | 0,01 s | 4+6 ok (wall = compilación primera vez) |
| `code_mode` sin servidor (fail-closed) | 1,29 s | 0,01 s | 3 ok, 11 ignored |
| `code_mode --ignored` (10, sin bundle) | 12,39 s | 11,86 s | Servidor propio 18189 |
| `sdk_bundle_…_inside_sandbox` (1) | — | 3,63 s | Bundle TS compilado en sesión |
| `production_render --ignored` | 9,43 s | 5,72 s | GPU real RTX 4060 Ti |
| `shared_runtime_equivalence --ignored` | 2,99 s | 0,12 s | 2 ok |
| `scene_cli` / `logic_animation_cli` / `mcp_stdio` / `source_files_cache` | 1,06 / 1,21 / 1,31 / 0,90 s | ≤0,23 s | 5 / 2 / 5 / 8 ok |
| Gate quick PipelineK | 40,94 s | — | Objetivo ≤60 s ✓ (TASK-204 midió 19 s con target compartido templado; aquí target de worktree, sccache caliente) |
| `editor-wasm` wasm32 `--locked` (frío) | 158,30 s | — | TASK-202 midió 24 s con caché caliente compartida |
| `orphans.mjs` | <1 s | — | PASS: 181 specs / 180 ejecutadas / 1 exclusión |

Objetivos porcentuales R2 (≥50 % tiempo, ≥70 % tokens) y R1:
**no verificables** — sigue sin existir baseline «antes» medido
y versionado en el repo (constatado ya en TASK-202; no se
inventa el antes). Tokens: **NOT_RUN** (no hay LLM en el bucle;
los bytes del sobre de Code Mode no son tokens). Las cifras
absolutas de arriba sí son reproducibles con el método
declarado.

## 4. Discrepancias frente a TASK-202/203/204/205

1. **Crit. 5 — TASK-202 FAIL queda refutado como estado actual.**
   La base del FAIL («la partida solo existe dentro de
   `ForestDriver` del test; la exportación standalone no arranca
   nada») era correcta en `6a1399e`. TASK-203 llevó
   win/lose/score/restart a `gameplay-runtime` y añadió el
   binario de producto `play-scene`; mi re-ejecución (§2 crit. 5)
   reproduce WIN ticks=21/LOSE ticks=7 y 35 **idénticos** con ese
   binario. El FAIL de TASK-202 no se sostiene hoy; subsisten
   los caveats D1 (sin gravedad) y D8 (BSN no autónomo), que
   TASK-203/205 registran honestamente. Ninguna sobre-declaración
   de TASK-203 detectada: sus ticks y exits coinciden con los
   míos al detalle.
2. **Crit. 3 — TASK-202 NOT_RUN, TASK-204 PASS: confirmado.**
   En TASK-202 no había servidor reproducible; TASK-204 levantó
   el suyo y obtuvo 11/11. Yo levanté el mío en 18189 y obtuve
   11/11 (10 + bundle), con la misma limpieza verificada. Sin
   discrepancia.
3. **Crit. 9 — TASK-204 PASS-con-caveat no re-ejecutable aquí.**
   TASK-204 corrió la spec `webmcp-real-session` en el checkout
   principal (con `node_modules`/`dist`/WASM locales) sobre
   `da6055f`. En un worktree virgen ese entorno no existe
   (§2 crit. 9, evidencia de ausencia): mi veredicto es NOT_RUN,
   no una refutación de su corrida ni un PASS heredado. Es la
   única discrepancia material con TASK-204, y es de alcance de
   entorno, no de fondo detectado.
4. **Crit. 10 — «PASS sin discrepancia» de TASK-204 era
   árbol-local.** El propio §6.4 de TASK-204 reconoce que
   `frontend/src/wasm/` está en `.gitignore` y el stamp no es
   versionable. En un checkout limpio el artefacto empaquetado
   simplemente no existe hasta correr el pipeline completo; mi
   veredicto lo acota a PASS-con-caveat (mecanismo + build wasm32
   verificados; empaquetado NOT_RUN aquí).
5. **Crit. 11 — tiempos no comparables 1:1, ambos ≤60 s.**
   TASK-204: 19 s (target compartido templado). TASK-206: 40,94 s
   (target de worktree). La diferencia es el método declarado
   (§3), no el gate: mismo pipeline, mismo veredicto PASS acotado.
6. **TASK-205 sin sobre-declaraciones detectadas.** Re-derivé:
   30 ops desde vacío, md5 byte-idénticos (su verificación y la
   mía), 7/7 en `verify.py`, focal 6 ok, y la vía OpenSandbox
   (`entities=4`, WIN `ticks=5 score=1/1`, servidor propio
   apagado sin residuos) con idénticas salidas. Su GUI
   NOT_RUN-declarado y su límite CD7 (`scene.save`) se confirman
   como honestos. Matiz: «exportación ejecutada» (AC1) se cumple
   en el plano harness/adaptador; el `.bsn` standalone sigue sin
   `main`/`App` (su propio CD4 lo registra).
7. **Inventario crecido.** 118→120 capacidades (available
   76→78) entre TASK-202 y hoy; los gates de coherencia pasan
   (4+6 ok) y mi muestra independiente no detecta huecos. Se
   registra por trazabilidad, no como defecto.

Lo que se sostiene tras re-derivar: la corrección TASK-203 es
real (partida por runtime de producto, sin driver de test), los
NOT_RUN de entorno de TASK-204 son reproducibles donde el
entorno existe (OpenSandbox 11/11, quick gate ≤60 s), el demo
de TASK-205 es byte-reproducible y jugable por las tres vías
(SDK persistente, `play-scene`, OpenSandbox), y los defectos
abiertos (D1, D4, D5, D8/CD4, CD1–CD7) están correctamente
acotados por sus autores.

## 5. Veredicto global de esta capa

**No aceptado en su totalidad (aceptado condicionado).**
Resultado: 5 PASS (crit. 1 muestra, 3, 4, 7, 12), 6 PASS con
caveat (crit. 2, 5, 6, 8, 10, 11), 1 NOT_RUN (crit. 9, navegador,
por ausencia de frontend construido en este worktree virgen) y
0 FAIL. El frente demo queda aceptado con los caveats de §1
(GUI NOT_RUN; exportación no standalone D8/CD4).

El único bloqueo para la aceptación plena es el crit. 9: fue
probado con evidencia primaria por TASK-204 en el checkout
principal @`da6055f`, pero **no** ha sido re-ejecutado en el
HEAD auditado (`8ec72f4`, con la serie C encima) y este
worktree no puede ejecutarlo. Conforme al mandato (nada PASS
por fe), la aceptación total queda condicionada a re-correr la
spec `webmcp-real-session` (o equivalente) en un árbol con
frontend construido sobre la revisión que se pretenda aceptar.
Si esa re-corrida pasa, esta capa queda aceptada sin más
bloqueos conocidos: el antiguo FAIL del crit. 5 está cerrado
con evidencia propia y los caveats restantes (D1, D4, D5, D8)
son defectos de producto registrados, no veredictos falsos.

Este veredicto cubre solo la capa R2 + demo componible. El
fitness final de la serie C completa corresponde a TASK-233 y
no se anticipa aquí: nada de lo anterior certifica las
capacidades C15–C22 ni el estado del árbol principal.
