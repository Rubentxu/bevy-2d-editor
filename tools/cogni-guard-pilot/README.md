# Piloto CogniCode / Guard en Bevy — medición y decisión (TASK-740)

Piloto acotado y reproducible sobre el módulo segregado de `editor-bevy`
(`preview_*` y `runtime_service/*`) más las fronteras de `editor-application`
y `editor-model`. Pregunta: ¿las señales de diseño de CogniCode y CogniCode
Guard aportan sobre este repo por encima del fitness nativo ya existente
(`tools/archcheck`, `tools/archcheck-cargo`, clippy, tests)?

**Guard es asesor no bloqueante por política del proyecto.** Nada de lo
versionado aquí se conecta a pipelines, hooks ni gates; los packs son
artefactos de medición ejecutables a mano (`run-pilot.sh`).

## Decisión por señal

| Señal | Decisión | Motivo en una línea |
|---|---|---|
| ARCH (fronteras entre crates) | **Descartar adopción** | Duplica D1–D6/B1/B2/B7/B8 nativos con menos granularidad (sin kind Cargo ni target cfg) y sin scope por crate |
| ARCH intra-crate (`preview_*` sin `std::process`/`std::fs`) | **Descartar adopción** | Preciso en comentarios, ciego a paths cualificados; ganancia marginal frente a coste de mantener pack |
| SRP (proxy métrico) | **Seleccionar solo como asesoría manual** | `cyclomatic`/`lines` por símbolo ordenan hotspots; no prueban SRP y el harness ni los autocertifica |
| SEM-DUP | **Descartar / NOT_RUN** | No existe detector en Guard 0.27.5 (sin backend de duplicación semántica) |
| ONTO | **Descartar** | `ontology build` emite conteos y 0 aristas tipadas sobre el piloto, con y sin pack |
| EFFECT | **NOT_RUN** | Sin kind de efectos; la revisión manual de `std::fs` queda adjudicada abajo |
| PORT/EXPORT | **Descartar** | El proxy namespace hereda la ceguera a paths cualificados y a exports `#[wasm_bindgen]` |
| GATE (policy `check`) | **Descartar por política** | Guard nunca bloquea en este proyecto; `check` no ejecutado a propósito |
| TEST | **NOT_RUN** | Guard no mide cobertura de tests; la verificación es nativa (abajo) |
| CogniCode `overview`/`audit`/`impact` | **No adoptar en workflow** | En modo tree-sitter: audit 0/3 precisión en la muestra piloto, impact con falso negativo peligroso en `RuntimeService` |

Integración realizada: **ninguna en pipelines ni código de producción**.
Solo quedan versionados este informe, los dos packs del piloto y
`run-pilot.sh` como evidencia reproducible. Sin pin nuevo en Bevy (la ficha
lo prohíbe explícitamente) y sin tocar `backlog/`.

## Identidad y cobertura de los proveedores (AC#1)

| Proveedor | Identidad observada | Cobertura |
|---|---|---|
| CogniCode CLI | `0.109.0`, `sha=d28d1882`, `features=none` (`cognicode identity`) | `doctor`: rust-analyzer presente pero **no usado** (sin `--trust-workspace` todo va por fallback tree-sitter); `capabilities`: `analyze_impact` declara `precision_floor: ast-heuristic` |
| CogniCode Guard | `0.27.5` (`cognicode-guard --version`); binario en `~/.local/opt/cognicode-guard/v0.27.5/` | `capabilities`: rust/linux-x86_64 `certified` (3 campañas); `doctor` marca rotos paths por defecto del repo Guard (`examples/packs/demo.arch.json`, campañas) que no aplican a Bevy |

Regla AC#1 aplicada: **solo se escaneó Bevy tras autocertificar fixtures**.

- Pack `demo.arch` (repo Guard): `rules test` → `self-cert ok (3 rules, 6 fixtures)`, 6/6.
- Pack `self-host` (repo Guard): `self-cert ok (3 rules, 6 fixtures)`, 6/6.
- Pack `bevy.pilot` (este piloto, arquitectura): `self-cert ok (5 rules, 10 fixtures)`, 10/10.
- Pack `agent-target` (repo Guard): `self-cert failed: … has no fixture` → **no usado** para escaneos.
- Pack `bevy.pilot.metrics`: `rules test` → exit 3, `has no backend: non-architecture rule kind MetricThreshold cannot be translated` → fixtures **documentales**; el disparo se probó empíricamente con el workspace sintético `ws-evil` (abajo).

Sobre las «7 fixtures piloto» de la ficha: en Guard 0.27.5 no existe un set
de 7 localizable; los packs distribuidos traen 6 (demo), 6 (self-host) y 0
(agent-target). Se revisaron esas 12 + las 10 propias del piloto. Queda
registrado como discrepancia ficha/distribución, no como equivalencia.

Deriva fuente/binario detectada: el `CERTIFIED_METRICS` del repo Guard
(`file_nonblank_lines`, `mccabe_per_function`, …) **no** coincide con la
lista del binario 0.27.5 (`cyclomatic, cognitive, nesting, fan_out, lines,
code_lines, parameters`), que es la que manda al escanear. Todo lo medido
aquí usa la lista del binario.

## Método

Alcance: `crates/editor-bevy/src/preview_*.rs` (7 ficheros, 14 173 líneas
con `runtime_service*`), `runtime_service.rs` + `runtime_service/*.rs`
(extracción TASK-627), y como contraste de fronteras `editor-application/src`
(81 ficheros) y `editor-model/src` (94). Revisión base: `ad5b6ca`.

Packs:

- `bevy-pilot.arch.json` (5 reglas `namespace_boundary`/`layer_dependency`,
  severidad `warning`, fixtures pass/fail por regla).
- `bevy-pilot.metrics.json` (2 reglas `metric_threshold` por símbolo:
  `lines_max1200`, `cyclomatic_max25`).

Contraejemplos deliberados (`ws-evil`, fuera del repo): `use bevy::…` vs
path cualificado `bevy::app::App` sin `use`; `use std::process::Command` vs
`std::fs::read` cualificado; función única de 1 302 líneas vs fichero de
1 201 funciones diminutas. Cada observación del piloto se adjudicó leyendo
el código marcado (TP / FP / candidato), nunca como equivalencia automática.

## Resultados Guard

### ARCH entre crates: preciso por raíz, inútil como regla global

Escaneando **solo** `crates/editor-application/src` con `bevy.pilot`:
0 observaciones, `complete`, 81/81 ficheros parseados. Verdad del terreno:
sin `use bevy` (solo comentarios que mencionan `editor_bevy::…`) y con
`bevy`/`editor-bevy` únicamente como dev-dependencies. Ídem
`editor-model/src`: 0 observaciones en 94 ficheros.

Pero `caller_namespace: ""` casa con todo (`starts_with("")`), y el
`module_path` que asigna Guard es crate-relativo (recorta
`crates/<crate>/src`), así que la misma regla **no puede expresar
«solo en editor-application»**. Escaneando `crates/editor-bevy/src`
dispara 181 observaciones `app_no_bevy_import`/`model_no_bevy_wasm_import`
(78 + 103; 34 dentro del módulo piloto, p. ej. `preview_runtime.rs:23`
`use bevy::prelude::*`) que son correctas como imports y falsas como
violación: el crate sí usa Bevy a propósito. El checker nativo
`archcheck-cargo` opera sobre el grafo Cargo (arista crate→crate, con
kind dev/build/normal) y no tiene este problema: ver «Contraste» abajo.

### ARCH intra-crate y la sonda de capas

- `preview_no_std_process` y `preview_no_std_fs` sobre
  `editor-bevy/src` (106 ficheros): **0 observaciones**. Adjudicación:
  verdadero negativo (ningún `preview_*` usa `std::process`/`std::fs`).
- `layer_vocabulary_probe` (`application` ↛ `infrastructure`): autocertificada
  sobre su propio vocabulario (2/2 fixtures), **0 observaciones y vacuidad
  total en Bevy**: las capas Guard se reconocen por segmento inicial
  `domain|application|infrastructure|interface|bin` del module path
  crate-relativo; `preview_runtime`, `registry::user_schemas`, etc. son
  `Unknown`. Las reglas por capa nunca dispararán en este layout.

### Ceguera a paths cualificados (medida, no opinada)

Workspace sintético `ws-evil` contra el pack de arquitectura:

| Construcción | Resultado |
|---|---|
| `use bevy::prelude::*;` en `editor-application` | Dispara en línea 1 ✔ |
| `pub fn f() -> bevy::app::App` sin `use` | **Silencio** ✘ |
| `use std::process::Command;` en `preview_evil.rs` | Dispara ✔ |
| `std::fs::read("y")` cualificado en la misma función | **Silencio** ✘ |

El evaluador solo ve statements `use` (`parse_dependency_paths`). El
checker nativo por regex sí caza la forma cualificada (`bevy::`), a cambio
de marcar comentarios (abajo). Ninguno domina.

### SRP por métricas: semántica por símbolo, no por fichero

Primer intento con `file_nonblank_lines` (nombre del repo): el binario lo
rechaza (`metric not certified`, exit 3, `partial`). Con `code_lines` en
perfil por defecto: 0 observaciones con `nodes=0` (provider no invocado
sin grafo). Con `--graph-from-source --profile deep_graph|metrics_per_symbol`:
grafo construido (8 570 nodos, 3 859 aristas en `editor-bevy/src`) y aun
así 0 observaciones para `lines>1200` y `code_lines>1200`.

`ws-evil` fija la semántica: la función de 1 302 líneas **dispara**
(`value: 1302`); el fichero de 1 201 funciones diminutas **no**. Es decir,
no existe señal de tamaño-de-fichero en 0.27.5 para replicar el gate
documentado en `docs/architecture/05` (>30 KiB aviso, >50 KiB fallo), que
hoy además **no está implementado** en `tools/` (verificado por búsqueda):
`preview_runtime.rs` pesa 268 376 B (262 KiB), `runtime_service.rs`
100 567 B y `preview_animation.rs` 61 666 B sin que ningún checker nativo
los marque.

`cyclomatic_max25` sobre `editor-bevy/src`: 20 observaciones; 4 en el
piloto, todas adjudicadas como hotspots plausibles (candidatos, no
defectos): `runtime_service.rs:1362 runtime_verify_receipt` (37),
`preview_attempt_session.rs:210 process_play_mode_request` (31, ya con
`#[allow(clippy::too_many_arguments)]`), `runtime_service.rs:1610
runtime_batch` (28) y `preview_runtime.rs:2334
apply_actuator_outputs_in_preview` (26). Útil para ordenar una
descomposición; no demuestra SRP (tamaño/complejidad no prueban razones
de cambio, como advierte la propia skill de Guard).

### EFFECT / PORT / EXPORT / SEM-DUP / ONTO / GATE / TEST

- **EFFECT**: sin kind de efectos en el catálogo (9 acciones en
  `next-actions`; kinds: `ArchitectureConstraint`, `MetricThreshold`,
  `GraphRelation`). Adjudicación manual sustituta: el único `std::fs` en
  producción del piloto es el método de export de `runtime_service.rs`
  (líneas 1843–1858: crear directorio, escribir y releer el `.rs`
  exportado verificando hash); efecto intencional y acotado, no una fuga.
  Los demás `std::process`/`std::fs` están en doc-comments de ejemplo.
- **PORT/EXPORT**: sin detector específico; el proxy namespace hereda la
  ceguera cualificada medida arriba.
- **SEM-DUP**: sin detector; **NOT_RUN** (gap del motor, no «sin
  duplicación»).
- **ONTO**: `ontology build` sobre `runtime_service/` (con y sin pack):
  `component_count: 5, dependency_count: 36, edges: []` — inventario sin
  una sola arista tipada. Sin valor demostrado.
- **GATE**: `guard check` (policy) existe pero **no se ejecutó**: por
  política nunca bloquea; usarlo habría violado la ficha.
- **TEST**: sin señal de cobertura; `rules test` solo autocertifica packs.

### Formato de salida frente a AC#2

El JSON de `scan` emite por observación: `rule_id`, `file_path`, `line`,
`kind`, `source`, `provenance.grounding=grounded` y
`evidence_id` (sha256 de fuente @L). **No emite** `symbol`, `confidence`
ni span (`column: null`), y **no emite fingerprint**, así que
`guard explain` no es alcanzable desde la salida (probado: «no observation
matches fingerprint …; run scan / check first» pidiendo re-escanear).
La cobertura sí es explícita: `summary.completeness`, ficheros
walked/eligible/parsed, `unsupported` con motivo y `graph_precision`.
Limitación reproducible adicional: escanear un fichero suelto falla con
`CG-ERR-PATH-OUTSIDE-ROOT` (exit 2); hay que escanear directorios.

## Resultados CogniCode (sin LSP, fallback tree-sitter)

`overview`: 50 331 símbolos, 29 557 aristas, 1 071 ficheros, estado
`partial` con **58 717 referencias pendientes** y 95 ficheros omitidos.
El grafo existe pero la resolución de nombres es mayoritariamente
aproximada: toda conclusión debe reverificarse con grep/rust-analyzer.

`audit` (186 símbolos «muertos» en todo el workspace; 3 en el piloto):
**precisión 0/3 en la muestra adjudicada**, los tres falsos positivos:

1. `preview_animation.rs:647 upsert_animation_clip` — marcada muerta
   siendo entry point `#[wasm_bindgen]` llamado desde
   `frontend/src/engine-bridge.ts:1250` (`wasm.upsert_animation_clip(…)`)
   y `AnimationClipSection.tsx:480,581`. Ceguera a exports WASM.
2. `preview_runtime.rs:360 SpriteDiagnostics::clear_image_and_profile`
   y 3. `preview_runtime.rs:368 …::clear_profile` — usadas vía
   `diagnostics: &mut SpriteDiagnostics` en
   `preview_texture_resolution.rs:124,139,299` (`invalidate`,
   `invalidate_all`, `texture_sampler_for`). La resolución de métodos
   entre módulos no las enlaza en modo fallback.

`impact`:

- `start_engine` → TP útil: encuentra el borde TS→WASM
  (`engine-bridge.ts:1923 wasm.start_engine(canvasId)` →
  `doInitEngine`/`initEngine`, riesgo low). Omite el re-export Rust
  `pub use preview_runtime::start_engine` (`lib.rs:1487`), menor.
- `RuntimeService` → **falso negativo peligroso**: «touches 0 symbol(s)
  in 0 file(s) (risk: low)» frente a 11 ficheros reales que lo nombran
  (bins `editor-mcp-server`/`editor-sdk-server`, tests
  `runtime_batch628`, `runtime_inspect627`, `runtime_sidecar628`,
  `task651_…`, passport de protocolo). Un «riesgo bajo» así, creído,
  es peor que no tener señal.

Modo LSP (`--trust-workspace`, ejecuta `build.rs`/proc-macros vía
rust-analyzer): **NOT_RUN** en este piloto — coste y superficie de
ejecución no compensados para una medición de señales; queda como
re-medición futura si se reabre la adopción.

## Contraste con el fitness nativo de Bevy (AC#3)

Verificación nativa ejecutada sobre la misma revisión (`ad5b6ca`):

- Tests del módulo segregado: `cargo test -p editor-bevy --test
  runtime_batch628 --test runtime_inspect627` (vía `bld`, shim ALSA
  `tools/alsa-shim.sh` generado en el worktree): **3/3 y 30/30 PASS**.
- `tools/archcheck-cargo` (tests propios `check.test.ts` + `cli.test.ts`):
  **PASS**. El workspace, en cambio, sale **rojo preexistente** en
  D4/D5: `editor-application → editor-bevy/editor-storage-web` existen
  solo como dev-dependencies (kind=dev en `cargo metadata`); el grafo
  shipped está limpio y el comentario de `Cargo.toml` declara el ciclo
  dev-legal. El checker cuenta dev-deps deliberadamente
  (`rules.ts`), con 0 excepciones documentadas: contradicción
  checker↔Cargo.toml **anterior a este piloto**, no causada por él.
- `tools/archcheck` (reglas B por regex): **rojo preexistente** con
  2 hits en `editor-model/src/` que son comentarios
  (`session.rs:270` «Free `#[wasm_bindgen]` controls…» y
  `sprite_diagnostics.rs:14` «`#[wasm_bindgen]` probes…»).
  Guard (AST) dio 0 sobre ese mismo árbol: **ahí Guard es más preciso**.
  A la inversa, la regex nativa caza `bevy::` cualificado que Guard
  pierde: **cada motor gana en una dirección**.

| Capacidad | Nativo Bevy | Guard 0.27.5 |
|---|---|---|
| Aristas entre crates con kind/target | Sí (D1–D6, cargo metadata) | No (sin dimensión crate) |
| `use` prohibidos por crate | Parcial (B1/B2/B7/B8 regex) | Sí (AST, por raíz escaneada) |
| Paths cualificados sin `use` | Sí (regex `bevy::`) | **No** |
| Comentarios/doc | Falsos positivos (B8: 2) | Ignorados ✔ |
| Capas hexagonales | Propias (docs 03/05) | Vocabulario fijo incompatible |
| Tamaño de fichero >50 KiB | Documentado, **no implementado** | Tampoco (métricas por símbolo) |
| Hotspots de complejidad por función | Clippy (sin ranking) | `cyclomatic` con valor ✔ |
| Exports `#[wasm_bindgen]` | Tests/bridge TS | Invisible para `audit` |

Diagrama de owners/dependencias del piloto (revisión `ad5b6ca`):

```text
frontend (TS) ──wasm.start_engine(canvasId)──> editor-bevy
  engine-bridge.ts:1923                         preview_runtime::start_engine
editor-application ──dev-only──> editor-bevy, editor-storage-web (D4/D5)
editor-application ──shipped──> editor-model, editor-protocol, gameplay-runtime

editor-bevy/src/
├─ preview_runtime.rs          262 KiB · god-module histórico (HIGH-1)
│    start_engine, rebuild_preview_world, process_commands,
│    SpriteDiagnostics, apply_actuator_outputs_in_preview
├─ preview_attempt_session.rs   35 KiB · process_play_mode_request (estado Play)
├─ preview_rebuild.rs           38 KiB · rebuild de mundo preview
├─ preview_animation.rs         62 KiB · clips; export WASM upsert_animation_clip
├─ preview_inspector.rs / preview_texture_resolution.rs / preview_diagnostics.rs
├─ runtime_service.rs          100 KiB · servicio de sesión headless (TASK-627)
│    └─ runtime_service/{launch,params,observation,fingerprint,receipts}.rs
└─ consumidores: bin/editor-sdk-server, bin/editor-mcp-server,
   tests/runtime_{batch628,inspect627,sidecar628}, gameplay-runtime, editor-model
```

## Límites y NOT_RUN honestos

- Modo LSP de CogniCode (`--trust-workspace`): **NOT_RUN** (decisión de
  coste/superficie; todo lo medido es fallback tree-sitter, estado
  `partial`).
- `guard check`/policy: **NOT_RUN por política** (nunca gate).
- `guard explain`: **no alcanzable** desde la salida de `scan` en
  0.27.5 (sin fingerprint emitido); probado y registrado.
- `fitness assess`: **NOT_RUN** — exige lens + corpus etiquetado que el
  piloto no autoró; la autocertificación `rules test` cubrió la parte
  de fixtures exigible.
- SEM-DUP, EFFECT, TEST: **NOT_RUN** por ausencia de detector, no por
  limpieza demostrada.
- Métricas `cognitive`/`nesting`/`parameters`/`fan_out`/`code_lines`
  (con grafo): no medidas; solo `lines` y `cyclomatic` por símbolo.
- Ningún hallazgo de este piloto crea tareas ni cierra gates;
  `preview_runtime.rs` >50 KiB y los rojos D4/D5/B8 preexistentes quedan
  como hechos registrados para su autoridad correspondiente.

## Resultado por criterio de aceptación

- **AC#1 PASS con limitaciones**: proveedor real ejecutado solo tras
  identidad registrada (CogniCode 0.109.0 `d28d1882`; Guard 0.27.5) y
  fixtures autocertificados (demo 6/6, self-host 6/6, piloto 10/10).
  Sin pin previo en Bevy que conservar; nada instalado ni actualizado.
  NOT_RUN explícitos: harness de métricas (exit 3), pack sin fixtures
  descartado, LSP no medido.
- **AC#2 PASS**: salida por señal con `rule/path/line/evidence/grounding`
  y contraejemplos antes/después (`ws-evil`: `use` dispara, cualificado
  no; función de 1 302 líneas dispara, fichero de 1 201 fns no).
  Gaps frente al ideal: sin `symbol`/`confidence`/span ni fingerprint.
  Fixtures revisados: 12 distribuidos (no 7) + 10 del piloto; candidatos
  adjudicados uno a uno, jamás tratados como equivalencia.
- **AC#3 PASS**: verificación Bevy nativa ejecutada (tests del módulo
  segregado 3/3 + 30/30 vía `bld`; suites archcheck-cargo verdes;
  rojos preexistentes D4/D5/B8 atribuidos con causa). Este informe es
  el Verified Change Review orientativo: diagrama arriba, resultados
  atribuidos por herramienta, cero efectos automáticos sobre tareas o
  gates.

## Reproducción

```sh
sh tools/cogni-guard-pilot/run-pilot.sh /tmp/pilot740-repro
# Verificación nativa del piloto:
bld rust cargo test -p editor-bevy --test runtime_batch628 --test runtime_inspect627
```


