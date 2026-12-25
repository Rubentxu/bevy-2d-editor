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
| Contracts completo | FAIL | §3: aborta en `suite-inventory-tool-tests`; recibo no acuñado |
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
| TASK-390 | Contracts completo no corrido de principio a fin | **Corrido y FAIL** (§3): ya no es “no corrido”; veredicto real con causa raíz |
| TASK-395 | Frío NOT_RUN; warm 35.296 s solo 1ª corrida bajo carga | **Frío medido** 40.04 s SUCCESS (§2); warm steady 9.42 s (2ª corrida), 1ª 35.40 s declarada no-steady, consistente con 395 |
| TASK-396 | Contracts/full/release/maintenance completos NO ejecutados (compile-only ×5) | Contracts: **FAIL corrido** (§3), compile-only revalidado SUCCESS. Full/release/maintenance: **siguen NOT_RUN** (§4) |
| TASK-400 | Lane WebMCP NOT_RUN (binario `chromium-1234` ausente) | **Sigue NOT_RUN** (§1) con spec corrido en esta revisión; sin binario 151 no hay PASS |
| TASK-402 | Contracts completo NOT_RUN (compile-only + fixtures) | **Corrido y FAIL** (§3); mecanismos de recibo (sello, atomicidad, REUSE) ejercidos en verde por quick ×3 |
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


