# Auditoría de la pirámide de tests — diciembre 2026

Auditoría independiente de eficiencia, calidad y cobertura real de
contratos. Sin cambios de código, pipelines ni backlog: este
documento es el único entregable.

- HEAD auditado: `8c76389` (cierre TASK-274). Fecha: 2026-12-24.
- Método: lectura de código + comprobaciones baratas ejecutadas en
  esta sesión (scripts node de inventario y **una** suite focal con
  `bld` + `CARGO_TARGET_DIR=$PWD/target`). Prohibido por mandato:
  `cargo test --workspace` a pelo y baterías completas. Lo no
  re-ejecutado se cita de TASK-274 (`docs/agent-first-cc-acceptance.md`)
  y se marca como heredado.
- Exit codes propios de esta sesión: `orphans.mjs` **1**,
  `inventory.mjs` **1**, `budget.mjs --check` **1**,
  `inventory.test.mjs` **1** (9 pass / 2 fail),
  focal `editor-model` **0** (33 s wall en caliente).

## 0. Contraste de D-CC1 (TASK-274 §5/§7) con evidencia propia

| Punto TASK-274 | Veredicto | Evidencia de esta sesión |
|---|---|---|
| `task269-playground.spec.ts` nunca cableado | **Confirmado** | `git grep task269 HEAD -- pipelines/` vacío (exit 1); `grep -rn task269 pipelines/` en árbol vacío (exit 1); la spec (16 546 B) y su config existen en disco |
| `budget.mjs --check` EXIT 1 | **Confirmado** | `BUDGET FAIL spec orphans: 1 (must be 0)`; conteos 181/183 specs, rust 187, tools 8, gallery 4, configs 70 |
| `orphans.mjs` / `inventory.mjs` EXIT 1 | **Confirmado** | `ORPHAN task269-playground.spec.ts tags=-`; 2 configs info sin referenciar (`playwright.config.ts`, `playwright.task269.config.ts`) |
| `r13-benchmark.sh` aborta en orphans | **Confirmado por lectura** (no re-ejecutado: sus legs compilan) | `set -eu` (línea 8) + `orphans.mjs` en línea 34 con exit 1 → aborto antes de `wasm-build.test.mjs` (línea 35) |
| Quick gate muere en su primer stage | **Confirmado por lectura** (no se lanzó PipelineK por mandato) | Stage 1 de `quick.pipeline.kts` = `orphans.mjs` (exit 1 propio); idéntico en `contracts.pipeline.kts` stage 1 |
| `composition_lab` ~48,54 s | **No re-medido** (una sola suite focal por mandato; se usó en `editor-model`) | Heredado TASK-274 §1.3/§5 (48,54 s, wall 51 s). Mecanismo verificado en código: §2-H4 |

Hallazgo adicional propio: `inventory.test.mjs` sale **1** (9 pass /
2 fail). Los 2 fallos son las guardas «real repo»
(`inventory.test.mjs:81` espera 0 huérfanos; la comparación contra
el baseline TASK-262 falla por el mismo huérfano). Es decir, el
stage `suite-inventory-tool-tests` de contracts también está rojo:
D-CC1 envenena **cuatro** superficies, no tres.

## 1. Forma de la pirámide

Conteos propios por `#[test]` (atributos, no tests únicos ejecutados).
Los `#[ignore]` no corren en ningún gate salvo el harness (§2-H2).

| Capa | Dónde | Tests | Ignored |
|---|---|---|---|
| L0 puro | `editor-model` (637 en `src/` + 283 en 19 ficheros `tests/`) | 920 | 0 |
| L0 — | `editor-wasm` | **0** (sin tests Rust propios) | 0 |
| L1 headless | `editor-bevy` | 896 | 7 (regeneradores) |
| L1 headless | `editor-application` | 476 | 28 (12 `code_mode` + 6 `generators` + regeneradores) |
| L1 headless | `ai-proxy` 85, `editor-storage-web` 48, `gameplay-runtime` 42, `editor-protocol` 14 | 189 | 0 |
| L2 render | `examples-bevy-harness` | 54 | 52 (explícitos `--ignored` en full:102) |
| L3 browser | 183 specs Playwright / 70 configs | 181 cubiertas + 1 exclusión + **1 huérfana** | — |
| Tools | 8 suites `tools/**/*.test.*` | 7 ejecutadas + 1 falsa (§2-H3) | — |

Total Rust: 2 535 atributos `#[test]`, 87 `#[ignore]`, 187 targets
(179 `tests/*.rs` + 8 lib) frente a 171 del baseline TASK-262:
crecimiento válido (+16); el único rojo es la spec huérfana.

Dónde se concentra el tiempo (medido o heredado, sin inventar):

| Leg | Tiempo | Naturaleza |
|---|---|---|
| Scripts node de inventario | 0,2–0,35 s c/u (baseline TASK-262; corridas propias instantáneas) | Despreciable frente al gate |
| Stage `editor-model` del quick | **33 s wall en caliente (medido, exit 0)**; cuerpos de test <1 s por binario | Frescura cargo + link de ~21 binarios (lib + 19 tests + doctests) + overhead `bld` |
| `composition_lab` (debug, focal) | 48,54 s (heredado TASK-274) | Suite única más lenta conocida: §2-H4 |
| `code_mode` + `generators` sandbox | 15,36 s + 16,17 s (heredado TASK-274 §3) | Solo manual, fuera de gates (§2-H2) |
| Spec TASK-269 en navegador | 33,2 s / 2 tests (heredado TASK-274 §4) | Arranque Vite+Chromium+WASM por proceso |
| Full gate | Orden de magnitud superior por construcción (workspace `--release` + ~140 procesos Playwright, uno por línea `sh()` de la cohorte) | No medido por mandato |

## 2. Hallazgos

| Sev. | Hallazgo | Evidencia | Arreglo propuesto |
|---|---|---|---|
| **ALTA** | **H1. D-CC1 confirmado y ampliado**: la spec TASK-269 (verde a mano, TASK-274 §4) sigue sin cablear; tumba quick y contracts en el stage 1, el tool-test de inventario y el leg final de r13 | `orphans/inventory/budget/inventory.test` exit 1 (propios); `git grep task269 HEAD -- pipelines/` vacío; quick/contracts stage 1 = `orphans.mjs`; r13 `set -eu` línea 8 + orphans línea 34 | Cablear la spec en la cohorte browser de full (`--workers=1`, como `webmcp-real-session.spec.ts:230`) o exclusión visible como `code-export.spec.ts`; refrescar baseline (specs 183, configs 70) y re-medir frío/caliente |
| **ALTA** | **H2. Cobertura por target ≠ por test**: el inventario cuenta un target como ejecutado si hay texto `cargo test --workspace`, pero 18 tests sandbox `#[ignore]` (`code_mode` 12, `generators` 6) no corren en **ningún** gate: el único `--ignored` en pipelines es el harness (full:102). El contrato OpenSandbox real solo se ejercitó a mano (TASK-274 §3, servidor propio) | `grep ignored pipelines/` = 1 línea (full:102); `inventory.mjs:33,63-69` razona por target; conteos propios `code_mode.rs:12`, `generators.rs:6` ignored | Stage en contracts gated por env (`TASK189_TEST_OPENSANDBOX_URL`) con skip **visible** si falta entorno (nunca verde silencioso), o continuación `-- --ignored` acotada a esos dos targets; el inventario debería contar tests ignored sin wiring `--ignored` |
| MEDIA | **H3. Falsa cobertura en tools**: `tools/docs-check/check.test.ts` nunca se ejecuta (el stage solo corre `npm run check`, full:12-17), pero el inventario lo declara cubierto porque matchea el directorio + cualquier `npm test` del pipeline | `full.pipeline.kts:15` único `npm run check` en ese stage; `inventory.mjs:76-80` (dir + `npm test` global); los 4 `npm test` reales son de los archcheck (full:45,53,61,69) | Añadir `npm test` al stage docs-check (1 línea); endurecer el check a dir+`npm test` **en el mismo bloque** `dir(...)` |
| MEDIA | **H4. `composition_lab` lenta por construcción** (48,54 s heredado, no re-medido): spawnea el binario real `editor-sdk-server` dos veces con restart para reapertura (líneas 843/873), RPC síncrona con timeout de 30 s/llamada (línea 530), Apps Bevy en **debug** por cada test de blueprints (línea 979+), y exige el binario sibling junto al target (líneas 470-482). En full va `--release` dentro del workspace; el coste lo pagan el loop focal y r13 en debug | Código leído: `SdkClient::spawn:492`, `recv_timeout(30s):530`, `build_rig_app:979`, `spawn_lab_all:319` (+ App por run BSN:333) | Partir la suite: headless+BSN (rápida) en gate normal; authored-from-empty + blueprints (lenta) en stage `--release` explícito o nocturno; el timeout RPC puede bajar a diagnóstico (sigue siendo guardián, no presupuesto) |
| MEDIA | **H5. Flake por reloj en cancelación**: `cancel_during_active_generation` exige `elapsed < 600ms` cuando lo no cancelado tarda ~1000ms (margen ×1,67) bajo un slice `bld` con tope de CPU; un solo stall de scheduling >500ms lo pone rojo sin defecto. Orquesta con sleeps fijos de 100/80/120ms | `experiments.rs:1254-1285` (assert 600ms + ticks<25 + sleeps); patrón atenuante propio ya presente: `wait_started` por canal (línea 1259) y assert estructural de ticks | Dejar `ticks<25` como assert primario (determinista) y degradar elapsed a medición no bloqueante o umbral <900ms; sondear el tick counter en vez de sleeps fijos |
| MEDIA | **H6. El quick gate no se recorta por stages node: se recorta por binarios**. Medido: el stage `editor-model` solo = 33s wall en caliente (exit 0) con cuerpos <1s. Es decir, frescura+link de ~21 binarios (lib + 19 `tests/*.rs` + doctests) domina sobre los 3 scripts node (~0,7s sumados). El baseline TASK-262 daba 17s para el gate completo: la varianza es de máquina/caché, señal de que el gate mide infraestructura, no tests | Focal propio con el comando exacto del gate; `ls crates/editor-model/tests/*.rs` = 19; baseline `budget-baseline.json` (17,0s/55,2s) | Ver §3. Objetivo honesto: ≤15s caliente / ≤60s frío, con re-medición obligatoria contra TASK-262 antes de adoptar |
| BAJA | **H7. Duplicación cross-gate sin reutilización de evidencia**: `orphans`+`inventory` corren en quick y contracts (full solo `orphans`); budget solo en contracts; `editor-model` se testea **dos veces** en full (stage propio línea 38 + workspace línea 101); archcheck/wasm/static se repiten contracts↔full sin compartir receipt | `quick.pipeline.kts:8-16`, `contracts.pipeline.kts:14-31`, `full.pipeline.kts:38,101` | Aceptar el receipt del quick en contracts (misma revisión); retirar el stage `editor-model-purity` duplicado de full (el workspace ya lo incluye) conservando sus builds de pureza |
| BAJA | **H8. Fragmentación Playwright**: 70 configs (~68, una por tarea histórica); la cohorte de full lanza un proceso `playwright test` por línea (~140 `sh()`), con arranque de navegador repetido. Además, specs **fake browser-free por diseño** (`task17-sceneapi-fake`, `task18-asset-logic-fake`) corren dentro de la cohorte browser pagando Vite+Chromium para no usarlos | `ls frontend/playwright*.config.ts` = 68 (+2 en `tests/`); full:107-245; cabecera `task17-sceneapi-fake.spec.ts` («browser-free», AC3: complemento, no sustituto) | Consolidar configs por cohorte (smoke/domain/full ya existen); mover las specs fake a step node/tsc sin navegador (el check de tipos ya existe: full:88, contracts:70) |
| BAJA | **H9. `selection.mjs` sin cablear**: la selección por impacto documentada en `pyramid.md` no la referencia ningún pipeline ni el justfile; es infraestructura muerta a efectos de gate (sus tests sí pasan: `inventory.test.mjs` 9/11, fallan solo las guardas de repo real) | `grep -rn selection pipelines/ci pipelines/gates pipelines/maintenance justfile` exit 1 | Cablearla en contracts como planificador (imprime, no ejecuta: seguro) o marcarla experimental en cabecera |
| BAJA | **H10. Duplicación parcial acotada (no defecto urgente)**: `gallery.rs` (subproceso SDK/CLI/MCP, 5 tests) y `gallery_corpus.rs` (servicio in-process, 6 tests) solapan el happy-path resolve/preview/instantiate de platformer-kit y composition-lab, pero con adaptadores y asertos distintos (divergencia, CLI≡MCP, drift, fragmento bloqueado). En cambio, rig L0/L1/L3 y task18 fake/real son **multi-oráculo deliberado**: `pyramid.md` registra que cada nivel caza una clase de fallo distinta (mutación FK: L0 falla, diferencial pasa) | `gallery.rs:173,359,427,469,627` vs `gallery_corpus.rs:188,220,267,313,368,442`; `differential_contract.rs` cabecera (1 escenario × 3 adaptadores) | Sin poda urgente. Si se poda, recortar solo asserts happy-path duplicados en `gallery.rs`, conservando su valor diferencial |
| INFO | **H11. Huecos NOT_RUN persistentes** (menos H2, ya contado): `.bsn` standalone sin `main`/`App` — sonda propia: 9 `pub fn spawn`, grep `fn main\|App::` vacío (FAIL L-06 heredado, sigue abierto); generación y playtest `not_run` en lane wasm (declarado en la propia spec TASK-269:259-268,378-441); `rig.*` dentro del sandbox sin test específico (heredado TASK-257, no reejecutado); tokens sin bucle LLM | Sonda propia sobre `examples/composition-lab/export/composition-lab.bsn`; greps citados | Decisiones del supervisor (TASK-274 §7): L-06, test `rig.*` sandbox si se quiere cerrar la acotación |
| INFO | **H12. Lo que está bien** (para no podarlo por error): puertos efímeros `:0` y `closed_loopback_port` (sin puertos fijos en tests Rust; el 18371 de TASK-274 fue elección manual verificada); asserts de tiempo generosos <10s solo como humo de cancelación (`asset_factory.rs:819`, `generators.rs:415`); `rig_incremental` mide sin asertar reloj | Greps de esta sesión citados en §2-H5 | Ninguno; proteger en refactors |

## 3. Propuesta: quick gate recortado a la mitad

Principio: el inventario completo **no** baja de nivel; lo que baja
es el número de binarios Rust que el gate refresca/enlaza en cada
pasada. Lo que sale del quick sube a contracts (no desaparece).

| # | Stage propuesto | Comando | Presupuesto |
|---|---|---|---|
| 1 | `suite-inventory` (único) | `node tools/pipeline-inventory/inventory.mjs` | ~0,3 s (cubre specs+rust+tools+gallery; retira el stage `orphans.mjs` duplicado del quick — sigue en contracts/full como check explícito) |
| 2 | `pipelines-validate` acotado | `pipelinek validate --compile-only pipelines/ci/quick.pipeline.kts` | 1 arranque en vez de 4 (el resto valida contracts; un pipeline roto se detecta ahí antes de merge) |
| 3 | `editor-model-lib` | `bld rust cargo test -p editor-model --lib --locked` (637 tests de `src/`) | Dominante: frescura/link de **1** binario en vez de ~21 |

Fuera del quick (a contracts): los 283 tests de `editor-model/tests/`
+ doctests, `budget.mjs --check`, `inventory.test.mjs`, validate de
los otros tres pipelines. Nada se borra; contracts ya ejecuta
budget+inventario, así que el coste marginal allí es una línea.

Presupuesto objetivo: **caliente ≤15 s, frío ≤60 s**, medido con el
método TASK-262 (bash `TIMEFORMAT`, target templado vs `mktemp`) y
contrastado contra 16,999 s / 55,157 s antes de declarar la mitad.
Declaración honesta: el ahorro «21→1 binarios» es **estructural, no
medido** — por mandato solo se corrió una suite focal (`-p
editor-model` completo: 33 s en caliente en esta máquina/sesión, ya
por encima del baseline caliente del gate entero, lo que confirma
que el coste es de infraestructura de build y varía por máquina).
El frío no baja de ~55 s sin caché de compilación compartida; el
`target` compartido `$PWD/target` (53 GB en este checkout) es hoy
la única caché y ya es la política de la casa: no se propone
infraestructura nueva.

## 4. Huérfanos y duplicados (listas nombradas)

**Huérfanos formales (rompen gates hoy):**

- `frontend/tests/task269-playground.spec.ts` — único huérfano de
  specs; su config `playwright.task269.config.ts` queda como info
  sin referenciar.
- Config info: `frontend/playwright.config.ts` (default histórico,
  nunca referenciado por un pipeline; `spec-coverage.mjs` lo trata
  como info, correctamente).

**Exclusión conocida visible (correcta, no es huérfano):**

- `frontend/tests/code-export.spec.ts` — bug de producto TASK-126
  (`refreshGraph` sin grafo abierto), declarado en
  `spec-coverage.mjs:13-16`.

**Falsamente cubiertos (el inventario dice 0 huérfanos y mienten):**

- `tools/docs-check/check.test.ts` — nunca se ejecuta (§2-H3).
- 12 tests `#[ignore]` de `crates/editor-application/tests/code_mode.rs`
  y 6 de `generators.rs` — el contrato sandbox real no corre en
  gates (§2-H2).
- `tools/pipeline-inventory/selection.mjs` — herramienta sin ningún
  wiring (§2-H9); no es una suite, pero su plan de impacto no se
  ejecuta en ningún gate.

**Duplicados entre capas:**

- `gallery.rs` ↔ `gallery_corpus.rs`: solape parcial de happy-path
  con adaptadores distintos (§2-H10). Candidato menor a poda.
- `task17-sceneapi-fake.spec.ts` / `task18-asset-logic-fake.spec.ts`
  ↔ sus homólogos reales y ↔ el `tsc` explícito de
  `full:88`/`contracts:70`: triple verificación del contrato TS
  (fake en navegador + fake tipado + real). El diseño fake/real es
  deliberado (cabeceras AC1–AC3); el desperdicio es solo de capa
  de ejecución (§2-H8).
- Stages `editor-model` ×2 dentro de full (§2-H7) y par
  `orphans`+`inventory` repetido en quick/contracts: duplicación
  de **ejecución**, no de asertos; se resuelve reutilizando
  evidencia por revisión, no podando tests.
- **No duplicados** (protegidos): rig en L0 analítico + L1
  diferencial + L1-vs-Bevy + L3 GUI — cada nivel caza fallos que
  los otros no ven (registro de mutación en `docs/testing/pyramid.md`);
  `differential_contract` (un escenario, tres adaptadores) es el
  patrón correcto a imitar.

## Cierre

D-CC1 queda **confirmado en los cinco puntos** (el sexto, 48,54 s,
heredado con mecanismo verificado), con un sexto síntoma propio:
`inventory.test.mjs` rojo. Los dos hallazgos que el inventario
actual no puede ver — tests `#[ignore]` sandbox fuera de gates
(H2) y el test de docs-check nunca ejecutado (H3) — son cobertura
falsa: el gate puede estar verde mientras esos contratos no se
ejercitan. La pirámide en sí está bien formada (L0 analítico →
L1 diferencial → L2 render → L3 browser, con exclusiones visibles);
su problema en HEAD no es de forma sino de cableado (H1) y de
coste fijo de build por gate (H6), atacable con la propuesta §3
sin perder ninguna garantía: todo lo que sale del quick sigue
verificándose en contracts.
