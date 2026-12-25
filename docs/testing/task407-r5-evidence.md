# TASK-407 — Evidencia residual de consolidación R5 (revisión exacta)

Aceptación de la revisión integrada R5: reconciliación de evidencias
existentes y ejecución de solo las garantías pendientes sobre la
revisión exacta, sin repetir suites vigentes ni cambiar la aceptación
de nadie. Ningún NOT_RUN se declara PASS.

## Revisión exacta medida

- HEAD: `99e31a5b40cf932ade311bdd271c527cf2141d57`
  (`chore(backlog): close 410, start 407`; incluye TASK-402..419).
- treeKey ( `tools/pipeline-receipts/tree-key.sh` ):
  `ed2e26d3ee858234a1134cc80a7f89285810108ba0c5c6f6e7d26f873eb20415`.
- Composición del árbol sucio en la medición (preexistente, ajena a
  TASK-407, no creada por esta tarea): 163 ficheros `backlog/`
  modificados sin commitear (trabajo abierto del supervisor) y 4
  untracked preexistentes (`.guard/graph-cache/…json`, `PROJECT.json`,
  `frontend/tests/task36-measurements-run.json`,
  `scripts/__pycache__/…pyc`). El diff tracked fuera de `backlog/` es
  vacío: el código medido es byte-idéntico a HEAD.
- Recibos previos inválidos para esta revisión (no reutilizados):
  `quick.json` head=`faf2ff53…` (TASK-403), `contracts.json`
  head=`9754bf56…`. La reutilización solo aplica con HEAD+treeKey
  exactos (contrato TASK-402); `check-quick-receipt` lo confirmó:
  `invalid: head mismatch (receipt faf2ff53e682 != expected 99e31a5b40cf)`.
- Dev server `:5173` vivo (pid 30063) reutilizado por Playwright
  (`reuseExistingServer`), no detenido. Logs de corrida fuera del repo
  (`/tmp/task407-*.log`) para no perturbar el treeKey durante las
  ejecuciones. Builds pesados vía `bld` (presente:
  `/home/rubentxu/.local/bin/bld`).

> Advertencia de invalidación: el commit de este documento es
> posterior a las mediciones y, por el contrato TASK-402, invalida los
> recibos acuñados en `99e31a5…` (HEAD y treeKey cambian). El delta es
> solo este fichero de evidencia (sin código). Antes de cerrar
> TASK-407 con `scripts/backlog-close.mjs` hay que re-ejecutar quick
> (y contracts, tras resolver el FAIL de §3) sobre el HEAD resultante.

## Tabla de garantías sobre 99e31a5

| Garantía | Veredicto | Evidencia (§) |
| --- | --- | --- |
| WebMCP real (navegador fijado) | NOT_RUN | §1: spec corrido, 2 skipped, binario 151 ausente |
| Quick frío | PASS (medido) | §2: 40.04 s SUCCESS, recibo acuñado |
| Quick caliente (steady) | PASS (medido) | §2: 9.42 s SUCCESS steady (1ª corrida 35.40 s) |
| Contracts completo | PASS (con NOT_RUN declarado) | §3b/§3c: 15/15 stages verdes, recibo acuñado; `opensandbox-provider-tests` NOT_RUN 0/16 visible en recibo/summary |
| Full | NOT_RUN | §4: diferido por política incremental; no exigido en R5 |
| Release | NOT_RUN (no exigido) | §4: no construida ni exigida; no generada |
| Maintenance/performance | NOT_RUN | §4 |
| OpenSandbox provider (16) | NOT_RUN | §4: sin `TASK189_TEST_OPENSANDBOX_URL` en esta máquina/revisión |
| AC históricos residuales | Reconciliados | §5: cada hueco citado o declarado, sin cambiar aceptaciones |

## §1 WebMCP real — NOT_RUN (bloqueo explícito, sin PASS)

Sonda del binario fijado en esta máquina:

- `CHROME_151_PATH`: unset.
- Ruta fijada por el spec
  (`~/.cache/ms-playwright/chromium-1234/chrome-linux64/chrome`):
  inexistente (`ls: No existe el fichero o el directorio`).
- Builds presentes e inservibles para la superficie 151 (no
  sustituidos, patrón TASK-385): `chromium-1259` →
  `Google Chrome for Testing 160.0.8195.19`; `chromium-1260` →
  `Google Chrome for Testing 161.0.8219.4`. Sonda TASK-196/TASK-385:
  160/161 no exponen `navigator.modelContext` bajo los flags 151.

Spec ejecutado igualmente (veredicto literal honesto, no asertado):

```sh
cd frontend && bld e2e npx playwright test tests/webmcp-real-session.spec.ts --workers=1
```

```text
Running 2 tests using 1 worker

NOT_RUN: Chrome 151 binary not found (looked at $CHROME_151_PATH and pinned path /home/rubentxu/.cache/ms-playwright/chromium-1234/chrome-linux64/chrome; no substitution with other chromium builds — probed 160/161 lack the WebMCP surface)
  -  1 [full] › tests/webmcp-real-session.spec.ts:227:3 › WebMCP real session (TASK-196) › real Chromium discovers and invokes WebMCP tools on the graphic session @full
NOT_RUN: Chrome 151 binary not found (looked at $CHROME_151_PATH and pinned path /home/rubentxu/.cache/ms-playwright/chromium-1234/chrome-linux64/chrome; no substitution with other chromium builds — probed 160/161 lack the WebMCP surface)
  -  2 [full] › tests/webmcp-real-session.spec.ts:348:3 › WebMCP real session (TASK-196) › without WebMCP flags the GUI still boots and edits (fallback) @full

  2 skipped
WALL webmcp 2.02 s
```

Exit 0 con `2 skipped` = NOT_RUN por anotación (patrón TASK-332 vía
TASK-385), nunca PASS. La suite node falsa-cliente sí corre verde
dentro de quick (§2, 131 aserciones WebMCP), pero eso no certifica la
sesión real.

Reconciliación histórica: el PASS 2/2 de TASK-196 se mantiene como
verdad de su revisión (`2944b79`, Chrome 151.0.7922.34). El código
WebMCP cambió desde entonces (`bfe11bb` TASK-269 playground,
`59652db` TASK-329, `4f48217` TASK-384, `f1122b1` TASK-385, verificado
con `git log 2944b79..HEAD -- <rutas webmcp>`), así que ese PASS no se
extiende a R5: en `99e31a5…` WebMCP real = NOT_RUN ambiental.

Siguiente acción: instalar Chrome for Testing 151.0.7922.34 en la
ruta fijada `chromium-1234` o exportar `CHROME_151_PATH` apuntando a
un 151, y re-correr el spec anterior. Sin binario 151 no hay PASS
posible; prohibido sustituir por 160/161.

## §2 Quick frío y caliente — medidos (método declarado)

Comando (el de `scripts/backlog-close.mjs`):
`bld rust pipelinek run pipelines/ci/quick.pipeline.kts`.
Wall con `/usr/bin/time -f`. HEAD y árbol constantes
(`HEAD_AFTER` = `99e31a5…` en las tres corridas).

Método frío: `CARGO_TARGET_DIR` = directorio `mktemp -d` vacío nuevo
(`/tmp/task407-cold.gnU9BQ`, borrado tras medir). Se purga **solo** el
target de Cargo (compilación completa desde cero: el log muestra
compilación de dependencias + `editor-model` y
`Finished test profile … in 33.58s`). Compartidos y **no** purgados
(declarado): registry `~/.cargo`, `frontend/node_modules`, caché de
compilación de pipelines PipelineK. Sin presupuesto (propiedad de
caché de compilación, estilo TASK-243/262).

Método caliente: `CARGO_TARGET_DIR` por defecto
(`$PWD/target` precompilado del workspace), corrida steady = segunda
consecutiva tras una primera de asentamiento (re-enlace incremental
tras los commits R5). Presupuesto: `quickWarmMaxS` 30 s (baseline
TASK-334) y objetivo `Warm target <= 15 s` del header de
`quick.pipeline.kts`.

| Corrida | Wall | Resultado |
| --- | --- | --- |
| Frío (target nuevo) | 40.04 s | SUCCESS |
| Caliente 1 (asentamiento) | 35.40 s | SUCCESS |
| Caliente 2 (steady) | **9.42 s** | SUCCESS |

Literales decisivos:

```text
RECEIPT recorded: target/pipeline-receipts/quick.json head=99e31a5b40cf932ade311bdd271c527cf2141d57 tree=ed2e26d3ee858234a1134cc80a7f89285810108ba0c5c6f6e7d26f873eb20415
Pipeline finished with SUCCESS
WALL quick-cold 40.04 s
```

```text
test result: ok. 683 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.35s
RECEIPT recorded: target/pipeline-receipts/quick.json head=99e31a5b40cf932ade311bdd271c527cf2141d57 tree=ed2e26d3ee858234a1134cc80a7f89285810108ba0c5c6f6e7d26f873eb20415
Pipeline finished with SUCCESS
WALL quick-hot2 9.42 s
```

Recibo final de la serie (el de la corrida steady):

```json
{"head":"99e31a5b40cf932ade311bdd271c527cf2141d57","treeKey":"ed2e26d3ee858234a1134cc80a7f89285810108ba0c5c6f6e7d26f873eb20415","checks":["inventory","pipelines-validate","frontend-node-tests","editor-model-lib"],"source":"pipelines/ci/quick.pipeline.kts"}
```

Notas: `editor-model --lib` = 683 passed (frío y caliente).
`frontend-node-tests` PASS incluye `WEBMCP NODE PROOF: PASS (131 assertions)`.
Inventario en frío: `playwright specs: 203/204 executed` (1 exclusión
conocida `code-export.spec.ts`, TASK-126), `rust test targets: 196
(0 orphans)`, `suite inventory: PASS`. La 1ª caliente (35.40 s) no es
steady-state (re-enlace); es comparable a la primera corrida warm de
TASK-395 (35.296 s bajo carga, declarada no-steady allí también).

## §3 Contracts completo — FAIL (baseline de ignorados sin cablear)

Comando: `bld rust pipelinek run pipelines/gates/contracts.pipeline.kts`
(sin `TASK189_TEST_OPENSANDBOX_URL` ni `TASK195_SDK_BUNDLE_DIR` en el
entorno). Wall 6.47 s: aborta en el 2º de 15 stages.

La reutilización por recibo funcionó (mecanismo TASK-390/396/402):

```text
REUSE spec-inventory: quick receipt target/pipeline-receipts/quick.json valid for head=99e31a5b40cf932ade311bdd271c527cf2141d57 tree=ed2e26d3ee858234a1134cc80a7f89285810108ba0c5c6f6e7d26f873eb20415; inventory superset already green for this exact revision, skipping orphans.mjs
```

Fallo (único ✖ de `suite-inventory-tool-tests`; el resto de pruebas de
herramientas pasó):

```text
✖ real repo counts do not drop below the versioned TASK-262 baseline (362.523275ms)
    actual: [ 'rustIgnoredUnwired: 12 > baseline 10 (ignored tests without --ignored wiring)' ]
[PipelineK] ERROR: step 'suite-inventory-tool-tests/sh-0' failed [SCRIPT]: shell exited with code 1
Pipeline finished with FAILURE
WALL contracts 6.47 s
```

Confirmación standalone con el mismo veredicto:

```text
$ node tools/pipeline-inventory/budget.mjs --check
test budget: specs 203/204, rust 196, tools 9, node 2, gallery 4, configs 7, rust ignored-unwired 12, opensandbox provider wired 16/16 executed-in-last-gate 0 not-run 16 (receipt-derived, informational)
BUDGET FAIL rustIgnoredUnwired: 12 > baseline 10 (ignored tests without --ignored wiring)
BUDGET_EXIT=1
```

Causa raíz (12 ignorados sin cableado `--ignored` en 9 targets;
baseline versionado = 10, último refresco TASK-395 `aace0b8`).
El exceso de +2 sobre el baseline procede de dos lanes manuales
deliberadas añadidas en R5 sin refrescar el baseline ni cablearlas:

1. `crates/editor-application/tests/task410_snapshot_bench.rs:180`
   `#[ignore = "bench: run with --ignored --nocapture …"]`
   (añadido en `9069442`, TASK-410).
2. `crates/editor-application/src/adapters/filesystem.rs:799`
   `#[ignore = "benchmark: measures save latency; run explicitly with --ignored --nocapture"]`
   (añadido en `f4c141f`, TASK-417).

Los otros 10 son las lanes manuales preexistentes ya contadas en el
baseline (regeneradores `composable_demo`/`forest_adventure`/
`bsn_codegen_canonical_sample`×4/`code_export_*`, GPU
`sprite_illuminator_light`, benchmarks `editor-application/src` y
`source_files` en `editor-bevy/src`). Verificado con
`git diff aace0b8 HEAD -U0 -- crates/ | grep '+.*#[ignore'`: solo
esos dos atributos nuevos.

Consecuencias declaradas:

- Stages no alcanzados (NOT_RUN por aborto, no PASS):
  `test-budget` (fallaría igual, confirmado standalone),
  `impact-selection-plan`, `pipelines-validate` (dentro del gate),
  `editor-model-tests`, `workspace-check`,
  `editor-application-tests`, `editor-bevy-tests`, `gallery-corpus`,
  `opensandbox-provider-tests`, `architecture-fitness`,
  `wasm-build-tool-tests`, `wasm-artifact`, `frontend-static-gates`,
  `record-contracts-receipt`.
- Recibo contracts **no** acuñado: en disco sigue el stale
  `head=9754bf56…` (inválido para `99e31a5…`; no reutilizable ni
  citable como evidencia de esta revisión).
- Sí verificado: `pipelinek validate --compile-only
  pipelines/gates/contracts.pipeline.kts` → `VALIDATION SUCCESSFUL`.

TASK-407 no corrige el baseline: subir `rustIgnoredUnwired` 10→12 o
cablear las lanes cambia la aceptación de otras tareas y exige la
autoridad del procedimiento TASK-262 (refresco manual justificado),
fuera del alcance de esta aceptación. Siguiente acción para el
supervisor (tarea/procedimiento dueño): cablear ambas lanes
`--ignored` en un gate o refrescar el baseline con justificación, y
re-correr contracts completo sobre la nueva revisión.

### §3b Resolución supervisada: baseline refrescado; contracts FAIL en `frontend-static-gates`

Decisión del supervisor (2026-12-25): refrescar la baseline por el
procedimiento establecido (notas TASK-291/383 del campo `method`),
**sin** cablear los benches a un gate (lanes manuales deliberadas que
no deben correr en CI).

Cambio aplicado en `tools/pipeline-inventory/budget-baseline.json`:
`rustIgnoredUnwired` 10→12 y nota TASK-407 en `method` (+2 lanes
manuales deliberadas: `task410_snapshot_bench` de TASK-410 y bench de
fsync/save-latency en `filesystem.rs` de TASK-417; conteos medidos
con `inventory()`; resto de counts sin refrescar porque
`budget.mjs --check` exige no-pérdida y los conteos actuales crecen
sobre la baseline — solo el cap de ignorados ligaba el refresco—;
legs TASK-262 sin re-medir).

Verificación literal tras el refresco (HEAD `6b6d21a…` + refresco en
árbol):

```text
$ node tools/pipeline-inventory/budget.mjs --check
test budget: specs 203/204, rust 196, tools 9, node 2, gallery 4, configs 7, rust ignored-unwired 12, opensandbox provider wired 16/16 executed-in-last-gate 0 not-run 16 (receipt-derived, informational)
baseline: commit 2e38bbec0a72e093fa8318c65039b5cb7f815a5b counts {...,"rustIgnoredUnwired":12,...}
test budget: PASS (no orphans, no coverage loss vs baseline)
BUDGET_EXIT=0
```

Contracts completo re-corrido (`bld rust pipelinek run
pipelines/gates/contracts.pipeline.kts`, wall 592.54 s): **13/15
stages SUCCESS**, incluidos `suite-inventory-tool-tests`,
`test-budget`, `editor-model-tests`, `workspace-check`,
`editor-application-tests`, `editor-bevy-tests`, `gallery-corpus`
(el stage OpenSandbox registra su NOT_RUN visible 0/16 por env sin
fijar, exit 0 por diseño TASK-333), `architecture-fitness`,
`wasm-build-tool-tests` y `wasm-artifact`. Aborta en el 14º:

```text
[PipelineK] [stage: frontend-static-gates]
[PipelineK] [step: frontend-static-gates] frontend-static-gates/dir-body-0/sh-0
bash: ../npm-ci-if-stale.sh: No existe el fichero o el directorio
[PipelineK] ERROR: step 'frontend-static-gates/dir-body-0/sh-0' failed [SCRIPT]: shell exited with code 127
Pipeline finished with FAILURE
WALL contracts 592.54 s
```

Causa raíz (preexistente, ajena al refresco): TASK-396 (`26b104c`)
extrajo el script a `tools/npm-ci-if-stale.sh` y reescribió los
sitios como `bash ../npm-ci-if-stale.sh`, ruta correcta solo desde
un subdirectorio de `tools/` (p. ej. `tools/archcheck`, donde
`architecture-fitness` sí pasó). Desde `dir("frontend")` la ruta
resuelve a la raíz del repo, donde el script no existe. El recibo
contracts anterior (`9754bf56…`, 05:14) es anterior a TASK-396
(13:14): por eso nunca se vio el fallo hasta correr contracts
completo tras 396. Sitios rotos con el mismo patrón (6):
`contracts.pipeline.kts:279` (`frontend-static-gates`),
`full.pipeline.kts` (`frontend-static-gates`, `frontend-build`,
`playwright-cohort`), `performance.pipeline.kts`
(`performance`) y `release.pipeline.kts` (`web-bundle`), todos bajo
`dir("frontend")`. Corrección de una línea por sitio:
`bash ../tools/npm-ci-if-stale.sh`. No aplicada en TASK-407: el
alcance autorizado de esta tarea es solo baseline+evidencia.
Recibo contracts **no** acuñado (sigue el stale `9754bf56…`).
Nota: `wasm-artifact` re-empaquetó `frontend/src/wasm` durante la
corrida (build residue en árbol), por lo que el treeKey de la
corrida cambia a mitad de ejecución; tras el refresco de artefactos
la siguiente corrida debería ser estable en ese punto.

Quick re-corrido tras el refresco (HEAD `6b6d21a…`, treeKey
`784e66ee…31c6` con el re-empaquetado wasm ya en árbol): SUCCESS,
10.30 s steady, recibo quick acuñado para esa identidad:

```text
RECEIPT recorded: target/pipeline-receipts/quick.json head=6b6d21aea1148fb04740fcebb07da93da132ca6b tree=784e66eef9825d27b8a0992ba78ca989c58ae689ef1f94829762a97ab40731c6
Pipeline finished with SUCCESS
WALL quick 10.30 s
```

Siguiente acción: commit autorizado de la corrección de rutas de
los 6 sitios `dir("frontend")` (o de los que se decida en su gate),
re-correr contracts completo (los stages pesados ya están verdes
sobre este código; la re-corrida los repetirá en warm) y acuñar el
recibo. Hasta entonces contracts = FAIL declarado, nunca PASS.

### §3c Resolución final: rutas corregidas, contracts SUCCESS con recibo

Autorización supervisada: arreglo de rutas dentro de la aceptación
de TASK-407. Los 6 sitios `bash ../npm-ci-if-stale.sh` bajo
`dir("frontend")` pasan a `bash ../tools/npm-ci-if-stale.sh`,
verificados uno a uno contra su `dir()` (los 6 sitios correctos bajo
`dir("tools/…")` quedan intactos). `pipelinek validate
--compile-only` SUCCESS en los 4 pipelines tocados (contracts, full,
performance, release).

La corrida completa destapó dos bloqueos mecánicos más, preexistentes
en HEAD limpio, corregidos con cambios mínimos declarados aquí
(desviación necesaria sobre “solo rutas+evidencia”, revisable en el
diff del commit):

1. `format:check` rojo en HEAD sin modificaciones:
   `src/services/EditorGateway.ts` e `src/services/importers.ts`
   sin formatear. Arreglo: `prettier --write` acotado a esos dos
   ficheros (11 inserciones, 2 borrados; solo saltos de línea en dos
   literales de tipo, sin cambio semántico).
2. `tsc` explícito (sh-5) rojo:
   `error TS2339: Property 'env' does not exist on type 'ImportMeta'`
   ×4 en `src/engine-bridge.ts` (`import.meta.env.DEV` desde
   TASK-87). La invocación con lista explícita de ficheros no carga
   `tsconfig.json`, así que `src/vite-env.d.ts` nunca entra. Arreglo:
   incluir `src/vite-env.d.ts` en la lista explícita sh-5 de
   contracts y full (probado standalone antes de tocar: ambas
   variantes, flag `--types vite/client` y lista con el `.d.ts`,
   exit 0; se eligió la lista por no restringir `@types`).

Secuencia: corrida 1 tras rutas (313.87 s): 13 stages verdes, FAIL
en `format:check`. Corrida 2 tras formato (314.67 s): FAIL en sh-5
TS2339. Corrida 3 tras `vite-env.d.ts` (308.37 s): **SUCCESS 15/15,
recibo acuñado**. HEAD estable durante la corrida 3
(`50034e6257a7b5845d20674db443fe844daff58f` + arreglo en árbol,
treeKey `656a4c40…eebe`; un commit ajeno del supervisor había
movido HEAD `fd47211…`→`50034e6…` durante la corrida 1, sin tocar
`pipelines/`).

```text
RECEIPT recorded: target/pipeline-receipts/contracts.json head=50034e6257a7b5845d20674db443fe844daff58f tree=656a4c4071a991adc477ea415e15b344165a2ffefd2045604caa11b0268eaebe
SUMMARY contracts: opensandbox-provider-tests=NOT_RUN (0/16 executed; lane: scripts/opensandbox-provider-tests.sh) (full checks in receipt checks[]/notRun[])
[PipelineK] [stage: record-contracts-receipt] -> success
Pipeline finished with SUCCESS
WALL contracts 308.37 s
```

Quick sobre la misma identidad exacta: SUCCESS 9.19 s, recibo
acuñado con el mismo head+treeKey que contracts (ambos gates
válidos a la vez para esa identidad):

```text
RECEIPT recorded: target/pipeline-receipts/quick.json head=50034e6257a7b5845d20674db443fe844daff58f tree=656a4c4071a991adc477ea415e15b344165a2ffefd2045604caa11b0268eaebe
Pipeline finished with SUCCESS
WALL quick 9.19 s
```

El commit de estos arreglos + esta evidencia mueve HEAD e invalida
formalmente ambos recibos (contrato TASK-402): tras commitear se
re-ejecutan contracts+quick sobre el HEAD resultante para dejar
recibos vigentes de la identidad final (mismas entradas, ya
commiteadas); los literales de esa re-corrida van en el reporte al
supervisor.

## §4 Full, release, maintenance y OpenSandbox — NOT_RUN declarados

- **Full** (`pipelines/ci/full.pipeline.kts`): NOT_RUN en TASK-407.
  Causa: por la política incremental vigente (anexo de testing),
  full es gate de integración/release, no garantía pendiente de la
  aceptación R5 por tarea; las tareas R5 ya se integraron con
  verificación focal supervisada por tarea. Además contracts (§3)
  debe quedar verde antes de certificar integración. Siguiente
  acción: correr full completo en el punto de integración/release
  sobre la revisión consolidada (con el baseline ya resuelto).
- **Release** (`pipelines/release/release.pipeline.kts`): NOT_RUN,
  no exigido. No hay release construida ni exigida para esta
  aceptación; por instrucción expresa no se genera ninguna.
  Siguiente acción: solo si el supervisor la exige, correr el
  pipeline de release (candidate + consumer smoke) sobre la
  revisión final.
- **Maintenance/performance**
  (`pipelines/maintenance/performance.pipeline.kts`): NOT_RUN.
  Sin cambios en esta aceptación que lo afecten; ya declarado
  NOT_RUN en TASK-396 y sin nueva evidencia.
- **OpenSandbox provider tests (16)**: NOT_RUN sobre `99e31a5…`.
  Causa: `TASK189_TEST_OPENSANDBOX_URL` no fijado en esta máquina
  (el stage de contracts ni siquiera se alcanzó por el aborto de
  §3). La lane versionada `scripts/opensandbox-provider-tests.sh`
  ejecutó 16/16 el 2026-12-25 según
  `docs/testing/opensandbox-provider-last-run.json`, pero con
  `head=9754bf56…` (stale para R5; no reutilizable como PASS de
  esta revisión). Siguiente acción: fijar la URL (y
  `TASK195_SDK_BUNDLE_DIR` para 16/16; sin ella, 15/16 PARTIAL) y
  ejecutar la lane o re-correr contracts con la variable fijada.

## §5 Reconciliación de AC históricos pendientes

Residuales declarados en los resúmenes finales de tareas Done
predecesoras. No se reabre ninguna Done ni se cambia su aceptación:

| Origen | Residual declarado | Estado en TASK-407 (evidencia primaria vigente) |
| --- | --- | --- |
| TASK-334 | Quick-verde NOT_RUN hasta sucesora (rojo ajeno en `frontend-node-tests`, `import.meta.env`); tope 60→30 s | **Superado**: quick SUCCESS ×3 en `99e31a5…` (§2), steady 9.42 s ≤ 30 s y ≤ objetivo 15 s |
| TASK-390 | Contracts completo no corrido de principio a fin | **Corrido dos veces**: FAIL baseline (§3, ya resuelto por refresco §3b) y FAIL final por ruta TASK-396 en `frontend-static-gates` (§3b) |
| TASK-395 | Frío NOT_RUN; warm 35.296 s solo 1ª corrida bajo carga | **Frío medido** 40.04 s SUCCESS (§2); warm steady 9.42 s (2ª corrida), 1ª 35.40 s declarada no-steady, consistente con 395 |
| TASK-396 | Contracts/full/release/maintenance completos NO ejecutados (compile-only ×5) | Contracts: **corrido, 13/15 verdes, FAIL final por el bug de ruta introducido en TASK-396** (§3b). Full/release/maintenance: **siguen NOT_RUN** (§4) |
| TASK-400 | Lane WebMCP NOT_RUN (binario `chromium-1234` ausente) | **Sigue NOT_RUN** (§1) con spec corrido en esta revisión; sin binario 151 no hay PASS |
| TASK-402 | Contracts completo NOT_RUN (compile-only + fixtures) | **Corrido**: baseline resuelto (§3b); mecanismos de recibo (sello, atomicidad, REUSE) ejercidos en verde por quick ×4; contracts sigue FAIL por ruta (§3b) |
| TASK-385 (AC2) | `webmcp-real-session` NOT_RUN visible sin Chrome 151 | Patrón demostrado en §1 (anotación + skip, `2 skipped`) |
| TASK-196 (límites) | 160/161 cubiertos en detección/suite node, no contra la app | Sigue límite: quick verde incluye detección 160/161 (suite node), app real contra 160/161 no re-ejecutada y no reclamada |

Huecos que permanecen abiertos tras esta reconciliación (sin PASS):
WebMCP real en R5 (§1), contracts completo en verde (§3), full (§4),
release (§4), performance (§4), OpenSandbox 16 en R5 (§4).

## §6 Bloqueos y siguiente acción exacta

1. **Baseline `rustIgnoredUnwired` 12 > 10** (bloquea contracts y el
   cierre con recibos). Acción: decisión del supervisor — cablear
   `--ignored` para `task410_snapshot_bench` (TASK-410) y el bench de
   `filesystem.rs` (TASK-417), o refrescar
   `tools/pipeline-inventory/budget-baseline.json` 10→12 con
   justificación (procedimiento manual TASK-262) — y re-correr
   `bld rust pipelinek run pipelines/gates/contracts.pipeline.kts`.
2. **Chrome 151 ausente** (bloquea WebMCP real). Acción: instalar
   Chrome for Testing 151.0.7922.34 en
   `~/.cache/ms-playwright/chromium-1234/chrome-linux64/chrome` o
   fijar `CHROME_151_PATH`; re-correr §1. Sin sustitución 160/161.
3. **Recibos invalidados por commits posteriores** (incluido este
   documento). Acción al cerrar: re-ejecutar quick + contracts sobre
   el HEAD+árbol finales y cerrar con
   `scripts/backlog-close.mjs TASK-407` (exige ambos recibos válidos
   para HEAD+treeKey exactos).
4. **Full/release/performance/OpenSandbox** (§4): ejecutar solo en
   su gate correspondiente (integración/release/carrier con
   servidor), nunca como PASS heredado de revisiones anteriores.

## §6b Estado tras la resolución supervisada

- Baseline `rustIgnoredUnwired` 10→12: **resuelto** (§3b, budget
  PASS literal). Sin cableado de benches a gates, por decisión.
- Rutas `npm-ci-if-stale` desde `dir("frontend")`, formato y tipos
  `vite/client` en sh-5: **resueltos** (§3c). Contracts SUCCESS con
  recibo sobre `50034e6…`+árbol; tras el commit de cierre, re-corrida
  de ambos gates sobre el HEAD resultante (literales en el reporte)
  y cierre con `scripts/backlog-close.mjs TASK-407`.
- WebMCP real, full, release, performance y OpenSandbox 16 en R5:
  sin cambio, siguen NOT_RUN (§1/§4).

## Anexo — comandos exactos

```sh
git rev-parse HEAD                       # 99e31a5b40cf932ade311bdd271c527cf2141d57
tools/pipeline-receipts/tree-key.sh      # ed2e26d3ee858234a1134cc80a7f89285810108ba0c5c6f6e7d26f873eb20415
cd frontend && bld e2e npx playwright test tests/webmcp-real-session.spec.ts --workers=1
CARGO_TARGET_DIR=$(mktemp -d /tmp/task407-cold.XXXXXX) bld rust pipelinek run pipelines/ci/quick.pipeline.kts   # frío
bld rust pipelinek run pipelines/ci/quick.pipeline.kts   # caliente ×2 (steady = 2ª)
bld rust pipelinek run pipelines/gates/contracts.pipeline.kts   # FAIL §3
node tools/pipeline-inventory/budget.mjs --check          # FAIL §3 standalone
pipelinek validate --compile-only pipelines/gates/contracts.pipeline.kts   # SUCCESS
```


