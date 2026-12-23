# Aceptación independiente del evolutivo Agent-First R2 (TASK-202)

Auditor independiente, mandato adversarial: ningún veredicto de los
cierres B01–B15 (TASK-187..201) se acepta sin re-derivación. Cada
PASS de este informe se apoya en un comando ejecutado en esta
sesión sobre el HEAD auditado; lo no ejecutable es NOT_RUN con
motivo exacto, nunca PASS por fe.

- HEAD auditado: `6a1399e` (sobre `dc6e885`, cierre de TASK-201).
- Fecha: 2026-12-23. Máquina: Linux `bazzite-rubentxu`
  7.3.6-ogc4.1 x86_64, 64 cores, 94 GiB RAM, GPU NVIDIA RTX 4060 Ti
  (Vulkan 620.85.02, observado en `production_render`).
- Caché: `target-dir` compartido en
  `/var/mnt/DiscoChino2-fast/cargo-targets` (5,3 GiB visibles en
  `target/` local; artefactos calientes salvo que se diga lo
  contrario). Todos los `cargo` vía `bld rust` (slice acotada).
  Jamás `cargo test --workspace`.
- Script reproducible: `tools/r2-benchmark.sh` versionado junto a
  este informe.

## 1. Release Gate R2 — 12 criterios

| # | Criterio | Veredicto | Evidencia primaria (comando → resultado) |
|---|----------|-----------|------------------------------------------|
| 1 | Paridad funcional con la API real demostrada | PASS (muestra) | `bld rust cargo test -p editor-protocol --test capability_inventory --test capability_passport` → 4+6 ok. Auditoría independiente: 118 capacidades en `capabilities.json` (76 available, 24 not-implemented, 18 ui-only; 94/118 passports implementados). Muestra de 12 available (`scene.get`, `scene.create`, `entity.create`, `component.add`, `asset.paint_tile`, `logic.bind`, `anim.clip_list`, `editor-mcp.scene.create`, `editor-codemode.run`, `capabilities.list`, `SceneAssetApi.place_instance`, `RuntimeApi.enter_play_mode`): las 12 existen en código real de dispatch (`editor-mcp-server.rs`, `authoring.rs`, `scene_cli.rs`, `editor-code-mode.rs`, `editor-bevy/processor.rs`, `editor-wasm/lib.rs`…), ninguna vive solo en el inventario. Emisiones por superficie (passports implementados): gui 85, cli 51, sdk 53, mcp 55, code-mode 56, web-mcp 18. La paridad 100% se afirma solo sobre esta muestra (n=12): sin huecos detectados en ella. |
| 2 | CLI, SDK, DSL, MCP y WebMCP operativos | PASS con caveat | CLI: `--test scene_cli` → 5 ok (incl. `capabilities_command_serves_task171_inventory`). SDK: `--test sdk_persistent_server` → 2 ok. DSL/lógica: `--test logic_animation_cli` → 2 ok. MCP: `--test mcp_stdio` → 5 ok (incl. `mcp_stdio_catalog_derived_surface`). WebMCP: `derived_webmcp_tools_match_passport_surfaces` ok (derivación desde catálogo verificada); la sesión gráfica real de TASK-196 es NOT_RUN aquí (exige navegador, ausente). |
| 3 | Code Mode ejecutado dentro de OpenSandbox real | NOT_RUN | `--test code_mode` (sin `--ignored`) → 3 ok (fail-closed sin provider, fail-closed con provider inalcanzable, allowlist derivada = catálogo), 11 ignored. Los 11 ignored exigen servidor OpenSandbox: en esta sesión NO hay servidor escuchando en 18089, 18099 ni 18195 (`ss -tln` sin esas entradas; `curl /health` → HTTP 000 en los tres; `docker ps` vacío). Sin servidor preexistente no se puede re-ejecutar la evidencia de TASK-189/TASK-195. |
| 4 | Runtime headless compartido con producción | PASS | `bld rust cargo test -p examples-bevy-harness --test shared_runtime_equivalence -- --ignored` → 2 ok (`headless_and_export_profiles_are_equivalent`, `deliberate_failure_is_detected_in_both_profiles`), exec 0,11 s. Corroborado por `differential_contract` (abajo). |
| 5 | Videojuego completo creado por un agente | FAIL | Ver §2 y §4: el juego se autoró desde vacío vía SDK público y se simula hasta WIN en el driver del test, pero la exportación BSN standalone no es un juego ejecutable: sin `main`, sin `App`, sin sistemas de juego y sin win/lose propios. L2/L3 solo están asertados estructuralmente, sin playthrough. |
| 6 | Partida completa y caminos negativos verificados | PASS con caveat | `--test forest_adventure` → 5 ok: WIN L1 (pickups en ticks 4/11/19, meta tick 21), LOSE por hazard (tick 7), LOSE por enemigo (≤ tick 40), restart y persistencia tras reinicio de servidor. Caveat: win/lose/score/restart los evalúa `ForestDriver` en el test sobre el estado simulado real (DEFECTS D2/D3); el runtime compartido no los implementa. |
| 7 | Render offscreen y animaciones comprobados | PASS | `--test production_render -- --ignored` → 1 ok en 5,37 s sobre GPU real: animación con conteos de píxeles por frame (t0 red=1024, t1 blue=1024, t2 wrap red=1024), replay con `diff_fraction=0.00000`, loader vs export ejecutado con `diff_fraction=0.00000`, héroe exportado con 9986 px azules. |
| 8 | Exportación compilada y ejecutada | PASS en harness / FAIL standalone | Compilada y ejecutada dentro del harness del test (`bsn_export_level1_matches_emitter_output` ok; `run_bsn_profile` registra `ImagePlugin`, `add_gameplay_plugins` y las 10 funciones spawn). Standalone (sin harness): el artefacto no arranca nada — ver §2. El criterio literal se cumple en harness; como producto autónomo, no. |
| 9 | Proyecto editable desde la GUI | NOT_RUN | Sin navegador en la máquina (`command -v chromium/firefox/google-chrome` vacío; preview es `#[cfg(target_arch="wasm32")]` en `preview_runtime.rs:229`). Vía nativa sustituta SÍ verificada: carga/apertura y relanzamiento por sesión del servidor SDK (`sdk_persistent_server` 2 ok; persistencia de Forest Adventure tras reinicio ok). Eso prueba carga nativa, no edición GUI. |
| 10 | Caché WASM correctamente invalidada | PASS con discrepancia | Mecanismo TASK-188 presente en los 3 pipelines (`bld rust cargo build -p editor-wasm --target wasm32-unknown-unknown` + verificación del artefacto empaquetado contra el hash cargo; ya no existe `.pipeline-key`). Mi build wasm32: ok en 24 s. Discrepancia: el hash cargo actual (`ee2c676…`) difiere de la 1ª línea del `.pipeline-stamp` (`b2dd742…`): el empaquetado commiteado está obsoleto respecto al HEAD y el próximo gate re-empaquetará — la invalidación detecta el desajuste (falla hacia rebuild), pero hoy el artefacto servido no corresponde al fuente actual. Adyacente: `--test source_files_cache` → 8 ok. |
| 11 | Regresiones críticas verificadas con PipelineK | NOT_RUN (parcial PASS) | PASS parcial ejecutado: `node tools/pipeline-inventory/orphans.mjs` → PASS (178 specs, 177 ejecutadas, 1 exclusión conocida); `pipelinek validate --compile-only` sobre `contracts`, `full` y `performance` → VALIDATION SUCCESSFUL en los tres. Gate completo (quick gate) NOT_RUN: no existe pipeline `quick` en `pipelines/`; el gate `contracts` exige `npm ci`, build WASM y suites frontend — no ejecutado en esta auditoría. |
| 12 | Aceptación independiente con evidencias primarias | PASS | Este informe (`docs/agent-first-r2-acceptance.md`, TASK-202) con comandos, salidas resumidas, tiempos y commit por criterio. |

## 2. Forest Adventure: re-derivación y sonda standalone

### 2.1 Idempotencia de `build_game.py` (crit. 5–6, 8)

```
python3 examples/forest-adventure/build_game.py --project-dir /tmp/r2-forest-yTaZmB \
  --server /var/mnt/DiscoChino2-fast/cargo-targets/debug/editor-sdk-server
→ exit 0, wall 1 s, "FOREST-ADVENTURE BUILD PASS: 194 steps, 3 levels"
cmp scenes/level{1,2,3}.scene.json (commiteado vs reconstruido) → IDENTICAL ×3
cmp assets-src/*.png (7 PNGs) → IDENTICAL ×7
```

Las escenas y los PNGs son byte-idénticos entre la corrida
commiteada y una reconstrucción desde cero en un directorio vacío.
(El catálogo `project.json` sí varía en ids/timestamps, como
declara el propio README.)

### 2.2 Test del juego

`bld rust cargo test -p editor-application --test forest_adventure`
→ 5 passed, 1 ignored (regenerador BSN), exec 41,70 s, wall 43 s.

### 2.3 Exportación BSN standalone (sin el driver de TASK-201)

Evidencia cruda sobre `examples/forest-adventure/export/level1.bsn`
(103 líneas):

- Contiene exactamente 10 funciones `pub fn spawn_forest_adventure_level1_*`
  (player, ground, platform_a/b, enemy, pickup_1/2/3, hazard, goal)
  y nada más ejecutable: `grep "fn main|App::|add_plugins|add_systems"`
  → sin coincidencias. Solo importa `bevy::prelude::*` y `Anchor`;
  usa `PlayerController`/`EnemyPatrol` sin definirlos (los aporta
  `gameplay-runtime` solo si un host los registra).
- Para ejecutarlo, el test de TASK-201 debe aportar TODO el
  programa: `MinimalPlugins`, `InputPlugin`, `AssetPlugin`,
  `ImagePlugin`, `add_gameplay_plugins(&mut app, true)`, el sistema
  `spawn_all_bsn` en `Startup`, reloj manual y ticks con input —
  y aun así win/lose/score los decide `ForestDriver` en el test,
  tick a tick, fuera del artefacto.
- **Conclusión standalone:** el `.bsn` por sí solo no crea un
  `App`, no registra sistemas de juego, no lee input, no mueve al
  jugador, no detecta meta/enemigo/hazard y no termina. Ejecutado
  sin harness, no ejecuta juego alguno: es una lista de spawns.
  Por eso el criterio 5 («videojuego completo») es FAIL como
  producto autónomo, aunque la autoría vía agente/SDK y la
  simulación en harness sean reales y estén verificadas (crit. 6).

### 2.4 DEFECTS D1–D10: confirmación sonda en mano

| Defect | Estado | Sonda |
|--------|--------|-------|
| D1 Sin gravedad ni salto real | CONFIRMADO | `gameplay-runtime/src/jump.rs`: «no gravity, no ground check, no variable jump height»; impulso `jump_force * 0.1`. |
| D2 Sin win/lose/score/restart | CONFIRMADO | `runtime.rs::add_gameplay_systems` registra solo movimiento, salto, patrulla y despawn de pickup. |
| D3 Sin colisión enemigo/hazard/plataformas sólidas | CONFIRMADO | `collision.rs`: única colisión = proximidad pickup (`PICKUP_HITBOX_HALF = 16`). |
| D4 Tilemaps no llegan al runtime; sin op pública de capas | CONFIRMADO | `loader.rs` cuenta desconocidos como skipped; `editor-sdk-server.rs:269` construye con `layers: Vec::new()`; `LayerNotFound` en `asset_operation_log.rs:640`. |
| D5 Sin cámara ni HUD | CONFIRMADO | `grep Camera/HUD/Text` en `gameplay-runtime/src/*.rs` → sin coincidencias. |
| D6 Identidad por nombre exacto | CONFIRMADO | `components.rs:133-140`: `is_enemy_entity_name == "Enemy"`, `is_pickup_entity_name == "Pickup"`. |
| D7 Grafos lógicos no despachan en gameplay-runtime | CONFIRMADO | El binding vive en `editor-bevy` (`bevy_logic_binding.rs`), fuera del bundle compartido de 4 sistemas. |
| D8 Emisor BSN solo emite la primera entidad | CONFIRMADO | `editor-bevy/src/bsn_ir.rs:196`: `doc.entities.first()` como raíz; de ahí la exportación por-entidad (10 funciones). |
| D9 Texturas/animación no ejecutan en loader headless | CONFIRMADO | `loader.rs:66` guarda la ruta en `EditorSpriteAsset` sin decodificar; `parse_sprite` solo traduce color. |
| D10 Vista GUI NOT_RUN | CONFIRMADO | Sin navegador en esta máquina; `preview_runtime.rs:229` `#[cfg(target_arch = "wasm32")]`. |

Los 10 defectos declarados son reales y están correctamente
acotados al trabajo del juego (solo `build_game.py` y el test).
Ninguna sonda los refuta.

## 3. Benchmark reproducible

Método: `date +%s` alrededor de cada comando (wall) + tiempo de
ejecución que reporta el propio harness de tests. Caché caliente
salvo indicación. Reproducible con `bash tools/r2-benchmark.sh`.

| Medición | Wall | Exec (harness) | Notas |
|----------|------|----------------|-------|
| `build_game.py` desde vacío (194 pasos) | 1 s | — | Servidor SDK precompilado; proyecto temporal vacío |
| forest_adventure | 43 s | 41,70 s | Caché caliente (comp. 0,42 s) |
| differential_contract | 86 s | 41,82 s | Comp. 43,9 s en esta corrida |
| code_mode (no-ignored) | 52 s | 0,01 s | Dominado por compilación (52,3 s) |
| shared_runtime_equivalence (--ignored) | 1 s | 0,11 s | |
| production_render (--ignored) | 6 s | 5,37 s | Incluye init GPU/Vulkan |
| mcp_stdio / scene_cli / source_files_cache / logic_animation_cli | 1 s c/u | ≤0,17 s | |
| sdk_persistent_server | 22 s | 21,51 s | |
| capability_inventory+passport | 69 s | 0,01 s | Comp. 68 s (primera de la sesión) |
| editor-wasm wasm32 build | 24 s | — | `--locked` |
| pipelinek validate ×3 | 1–5 s c/u | — | Compile-only |

Objetivos R2 (≥50 % tiempo, ≥70 % tokens) y R1 (quick gate 60 s):

- **Tiempo:** sin baseline «antes» medido y versionado en el repo
  (no se encontró receipt R1/R2 con cifras previas comparables),
  el porcentaje de mejora es **no verificable**. No se inventa el
  antes. Las cifras absolutas de arriba sí son reproducibles.
- **Tokens:** **NOT_RUN**. No hay LLM en el bucle de medición y
  los bytes transferidos no son tokens. La medición de
  `composed_vs_direct_mcp_measurement` (TASK-189) exige además el
  servidor OpenSandbox ausente (§1, crit. 3).
- **Quick gate 60 s:** **NOT_RUN** — no existe pipeline `quick`
  en `pipelines/` (solo `ci/full`, `gates/contracts`,
  `maintenance/performance`); sin gate definido no hay medida.
  `validate --compile-only` + orphans sí ejecutados (crit. 11).

## 4. Discrepancias respecto a los cierres B01–B15

1. **crit. 3 / TASK-189:** el mandato de esta auditoría presupone
   un servidor OpenSandbox preexistente en el puerto 18099. En
   esta sesión no escucha nada en 18089/18099/18195 ni hay
   contenedores (`docker ps` vacío). La evidencia de ejecución
   real en sandbox de TASK-189/TASK-195 no es reproducible ahora:
   queda NOT_RUN, no PASS heredado.
2. **crit. 5 / TASK-201:** «videojuego completo creado por un
   agente» está sobre-declarado como producto: la partida
   completa existe solo dentro del driver del test
   (`ForestDriver` decide win/lose/score); la exportación
   standalone no ejecuta juego (§2.3) y L2/L3 no tienen
   playthrough, solo aserción estructural (el propio README lo
   admite). Autoría desde vacío: real y byte-idéntica. Juego
   completo autónomo: no demostrado.
3. **crit. 8 / TASK-198+201:** «exportación compilada y
   ejecutada» es cierto en harness (con `ImagePlugin` +
   `add_gameplay_plugins` aportados por el test) y falso como
   artefacto standalone. El cierre no distingue ambos planos.
4. **crit. 10 / TASK-188:** el mecanismo de invalidación es
   correcto, pero el `.pipeline-stamp` commiteado no corresponde
   al artefacto cargo del HEAD auditado (`b2dd742…` vs
   `ee2c676…`): el WASM empaquetado está obsoleto hasta la
   próxima corrida del gate. Correcto por diseño (rebuild), pero
   el estado servido hoy no es el del fuente actual.
5. **crit. 2 / TASK-196 (WebMCP):** la derivación catálogo→tools
   está verificada; la «sesión gráfica real» no es reproducible
   sin navegador. El PASS del cierre no se extiende aquí a la
   sesión gráfica.
6. **crit. 9 / B15 D10:** coincidencia honesta: ya estaba
   declarado NOT_RUN. Se mantiene NOT_RUN (la carga nativa por
   sesión SDK no es edición GUI).

Lo que sí se sostiene tras re-derivar: inventario honesto sin
mentiras en la muestra (crit. 1), superficies CLI/SDK/DSL/MCP
operativas (crit. 2), equivalencia headless/export con detección
de divergencia deliberada (crit. 4), partida y negativos en
harness (crit. 6), render/animación offscreen con diff 0,0
(crit. 7) y los 10 defectos D1–D10 confirmados con sonda.

## 5. Veredicto global

**El evolutivo R2 NO está aceptado en su totalidad.** Resultado:
8 PASS (1, 2 con caveat, 4, 6 con caveat, 7, 8 en harness, 10 con
discrepancia, 12), 1 FAIL (crit. 5) y 3 NOT_RUN (crit. 3, 9 y el
gate integral del crit. 11).

Bloqueos de aceptación, en orden:

1. **Crit. 5 FAIL:** no hay videojuego completo como artefacto
   autónomo. La exportación BSN standalone no arranca (sin main,
   App, sistemas ni win/lose); el juego solo es completo dentro
   del driver del test, y L2/L3 carecen de playthrough. Requiere
   tarea nueva: runtime con win/lose/score/restart, gravedad o
   equivalente, y un ejecutable exportado que arranque sin
   harness (ver D1–D3, D8).
2. **Crit. 3 NOT_RUN:** sin servidor OpenSandbox reproducible en
   esta máquina, «Code Mode ejecutado dentro de OpenSandbox real»
   no se puede re-verificar. Requiere levantar el servidor
   documentado (18089 según `docs/code-mode-opensandbox.md`) y
   repetir los 11 tests ignored.
3. **Crit. 9 NOT_RUN:** sin navegador, la edición GUI no se
   puede verificar; la carga nativa por sesión SDK sí está
   probada y no la sustituye.
4. **Crit. 11 NOT_RUN (gate completo):** solo `validate
   --compile-only` + orphans. Falta definir/ejecutar el quick
   gate (objetivo 60 s) o correr el gate `contracts` acotado.
5. **Benchmark porcentual no verificable:** sin baseline R1
   versionado ni tokens medibles sin LLM, los objetivos ≥50 % /
   ≥70 % quedan NOT_RUN; las cifras absolutas de §3 sí son
   reproducibles con `tools/r2-benchmark.sh`.

Nada de lo anterior invalida el núcleo verificado (paridad sin
mentiras en muestra, superficies operativas, equivalencia de
runtime, render real y autoría desde vacío byte-idéntica), pero
un Release Gate exige los 12 criterios: con 1 FAIL y 2 NOT_RUN
estructurales, la aceptación total no procede.

## 6. Cierre TASK-204 — evidencia primaria de los NOT_RUN de entorno

Mismo método que §1–§5 (HEAD `da6055f`, sobre el cierre de
TASK-203; todo `cargo` vía `bld rust`, jamás `--workspace` a pelo).
Esta sección actualiza los veredictos de los criterios 3, 9, 10 y
11 con evidencia ejecutada en esta sesión; el dictamen TASK-202 de
arriba queda intacto como registro histórico.

| # | Criterio | Veredicto TASK-202 | Veredicto TASK-204 |
|---|----------|--------------------|--------------------|
| 3 | OpenSandbox real | NOT_RUN | **PASS** |
| 9 | GUI en navegador | NOT_RUN | **PASS con caveat** |
| 10 | Invalidación WASM | PASS con discrepancia | **PASS sin discrepancia** |
| 11 | Gate PipelineK | NOT_RUN (parcial) | **PASS (gate quick)** |

### 6.1 Crit. 3 — OpenSandbox real levantado por esta sesión

Infra reproducible sin red, según `docs/code-mode-opensandbox.md`
(TASK-189): imágenes `opensandbox/execd:release-1.3.0`,
`opensandbox/egress:release-1.3.0` y `node:latest` presentes en
Docker local; binario `opensandbox-server` 1.3.1 en la caché `uv`
(`archive-v0/szbMtQG8oK1n6d9c`); puertos 18089 y 45000–45100
libres; ningún servidor preexistente que tocar. Servidor propio
loopback en `/tmp/task204sb-*` (puerto 18089, clave sintética del
procedimiento documentado):

```
curl http://127.0.0.1:18089/health  → {"status":"healthy"}
curl -H 'OPEN-SANDBOX-API-KEY: …' /version → {"version":"1.3.1"}
TASK195_SDK_BUNDLE_DIR=$OUT bld rust cargo test -p editor-application \
  --test code_mode -- --ignored
→ exit 0, wall 15 s, 11 passed / 0 failed (14,42 s de harness):
  egress_denied_inside_sandbox, output_limit_cuts_abusive_program,
  composed_vs_direct_mcp_measurement,
  composed_program_creates_and_validates_scene,
  allowlist_denial_blocks_tool_and_writes_nothing, call_limit_cuts_program,
  path_escape_denied_at_bridge, host_secrets_and_provider_key_absent_in_sandbox,
  sandbox_resource_limits_enforced, sdk_bundle_program_runs_inside_sandbox,
  timeout_kills_looping_program_in_sandbox
GET /sandboxes tras los tests → {"items":[], … totalItems 0}
```

Limpieza verificada: grupo del servidor detenido por su pid,
puerto 18089 libre, cero contenedores nuevos por diff
antes/después (los 4 parados preexistentes intactos), `docker ps`
vacío. Lo que en TASK-202 era NOT_RUN por ausencia de servidor es
reproducible y pasa en esta máquina.

### 6.2 Crit. 11 — gate `quick` definido y ejecutado (19 s ≤ 60 s)

Nuevo `pipelines/ci/quick.pipeline.kts`, proporcional (sin
workspace): inventario de huérfanos, `pipelinek validate
--compile-only` sobre los 4 pipelines y la suite pura de
`editor-model`. Medición de esta sesión:

```
pipelinek validate --compile-only pipelines/ci/quick.pipeline.kts
→ VALIDATION SUCCESSFUL, exit 0, wall 5 s
bld rust pipelinek run pipelines/ci/quick.pipeline.kts
→ exit 0, wall 19 s (objetivo R1 §6: ≤60 s)
  spec-inventory:      orphan inventory PASS
  pipelines-validate:  VALIDATION SUCCESSFUL ×4
  editor-model-tests:  450+11+3+32+8+8+1 ok, 0 failed (comp. 10,79 s)
```

Caveat honesto: 19 s con la caché templada por el build wasm de
§6.4; una primera compilación en frío no se midió. El gate
integral (`contracts`/`full`) sigue sin ejecutarse en esta
sesión: el PASS del criterio 11 se limita al quick gate definido
y a las validaciones, que es lo que TASK-202 no pudo medir por
inexistencia del pipeline.

### 6.3 Crit. 9 — GUI real en Chromium (con caveat de viewport)

La nota TASK-202 buscó el navegador en el `PATH`; el binario real
vive en la caché de Playwright:
`~/.cache/ms-playwright/chromium-1234/chrome-linux64/chrome` →
`Google Chrome for Testing 151.0.7922.34`, ejecutable. Con él:

```
cd frontend && bld e2e npx playwright test \
  --config=playwright.full.config.ts tests/webmcp-real-session.spec.ts --workers=1
→ 2 passed (10,5 s y 8,4 s), wall 24 s: descubrimiento/invocación
  WebMCP por CDP en la sesión gráfica real + bypass GUI sin flags
```

Sonda adicional con la escena real de Forest Adventure
(`examples/forest-adventure/scenes/level1.scene.json`, spec
temporal retirada tras usarla, patrón de la anterior): la GUI
carga el WASM, `load_scene_json` acepta la escena, `Player` y
`Goal` son visibles en la jerarquía, 0 page errors; la captura
muestra las 10 entidades y «SCENE Level 1: Forest Clearing» en la
barra de estado. Caveat: el viewport de la captura headless
renderiza el fondo magenta sin dibujar las entidades como
sprites; la evidencia cubre carga y edición GUI reales, no el
dibujo de sprites del viewport.

### 6.4 Crit. 10 — stamp realineado con el mecanismo TASK-188

El mecanismo vive en la stage `wasm-artifact` de los tres
pipelines (`full`, `contracts`, `performance`; commit TASK-188
`42b0845` tocó solo esos ficheros: no hay test file dedicado, la
stage es la verificación). Al inicio de esta sesión la
discrepancia de TASK-202 se reprodujo exacta: stamp línea 1
`b2dd742…` frente a hash cargo `ee2c676…`. Ejecutando la lógica
de la stage:

```
cargo rebuilt editor_application.wasm: ee2c676… -> 63d592d…
  (rebuild por los cambios de TASK-203)
packaging inputs changed, rebuilding wasm package  (build:wasm 37,82 s)
→ .pipeline-stamp reescrito: línea 1 = 63d592d… = hash cargo actual
segunda pasada: cargo fresh unchanged +
  'packaged wasm verified against the cargo artifact, skipping build:wasm' (3 s)
source_files_cache → 8 passed
```

La invalidación funciona en ambos sentidos (detecta y reconstruye
cuando diverge; verifica y salta cuando coincide). Nota de
procedencia: `frontend/src/wasm/` está en `.gitignore` (línea 6)
y `git ls-files` está vacío en ese directorio: el stamp
regenerado queda realineado en disco pero no es versionable; la
«discrepancia» de TASK-202 era contra el árbol servido local, no
contra un fichero commiteado.

### 6.5 Estado final de los cuatro criterios

Crit. 3 PASS (11/11 ignored contra OpenSandbox real levantado y
apagado en la sesión), crit. 9 PASS con caveat (GUI real en
Chromium 151: carga, edición WebMCP y escena Forest L1; viewport
magenta sin sprites en headless), crit. 10 PASS sin discrepancia
(stamp = hash cargo vía el mecanismo, verificado en segunda
pasada), crit. 11 PASS acotado al quick gate (definido, validado
y corrido en 19 s ≤ 60 s; gates integrales no ejecutados). Ninguno
de los cuatro queda NOT_RUN por causa de entorno: donde TASK-202
no pudo ejecutar, TASK-204 ejecutó y midió.
