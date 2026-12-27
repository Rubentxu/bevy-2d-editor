# TASK-619 (QA-02) — Repetir crear/jugar/corregir/exportar (usuario + agente)

Laboratorio UX: cada fricción real encontrada sobre la revisión se
convierte en un caso pequeño reproducible; los duplicados del
inventario existente se descartan con referencia. Un bloqueo
registrado nunca cuenta como éxito.

- Revisión: HEAD `2c911c8` sobre árbol sucio de otras sesiones
  (backlog y crates ajenos sin commitear). Las corridas de este
  laboratorio no modifican esos archivos; el veredicto aplica a
  esta revisión mixta, no a un checkout limpio.
- Máquina: misma en todas las corridas (sesión TASK-619).
- Presupuesto: focal por cambio (2 invocaciones GUI + 2 agente);
  sin GPU ni campaña completa (ningún cambio relevante los exige).

## Las seis líneas repetidas sobre la misma revisión

| # | Línea | Superficie | Veredicto | Evidencia |
|---|-------|-----------|-----------|-----------|
| 1 | crear | GUI (controles reales) | PASS | `TASK619[L1-crear]` 1686/1751 ms, 4 acciones, entidad en documento |
| 2 | jugar | GUI (superficie preview) | PASS_SURFACE_ONLY | `TASK619[L2-jugar-surface]` 6/4 ms, 0 errores nuevos. Ticks: NOT_RUN en GUI por diseño (ver abajo) |
| 3 | corregir | GUI (picker + Ctrl+Z/Y) | PASS | `TASK619[L3-corregir]` 1329/1117 ms, 4 acciones, undo/redo observados en snapshot |
| 4 | exportar | GUI (File→Export Rust…) | PASS | `TASK619[L4-exportar]` 1198/1265 ms, 5 acciones, fuente 1623 chars + botón descarga |
| 5 | E-014 | GUI (puente degradado) | PASS (bloqueo + recuperación) | `TASK619[L5-E014]` 6046/5945 ms; toast «Add component unavailable: wasm export not available», documento intacto byte a byte; recuperación sin recargar |
| 6 | crear→jugar→corregir→exportar | Agente (CLI + play-scene) | PARTIAL (exportar BLOCKED) | `scripts/task619-agent-loop.mjs`: crear/jugar/corregir PASS con efecto observado; exportar BSN BLOCKED con causa (ver F1) |

Waits en la spec GUI: 0 `waitForTimeout` (higiene TASK-332);
toda espera es poll de señal (`expect.poll`/`waitForFunction`).

## Tiempos frío/caliente (misma máquina, mismo método)

| Ruta | Frío | Caliente |
|------|------|----------|
| GUI completa (`npx playwright test tests/task619-ux-loop.spec.ts --config=playwright.task619.config.ts --workers=1`, incluye arranque vite en :53619) | wall 18,9 s (test 15,3 s; boot 5018 ms) | wall 18,1 s (test 14,9 s; boot 4754 ms) |
| Agente (`node scripts/task619-agent-loop.mjs`, binarios precompilados) | wall 0,292 s | wall 0,302 s |

El binario en frío (rebuild) no se midió: NOT_RUN con causa
(rebuild tocaría la revisión de otras sesiones en curso).
Reintentos: 0 en ambas rutas (primera invocación verde GUI y
agente). Fallos reales: el BLOCKED de F1 (declarado, no reintentado
como éxito).

## Fricción promovida

### F1 — El agente no puede exportar `.bsn` desde una superficie pública

- Caso mínimo reproducible: `node scripts/task619-agent-loop.mjs`
  (paso `exportar-bsn`) o, a mano,
  `editor-scene-cli bsn-export --project-dir <tmp> --path scenes/main.scene.json --out main.bsn`
  → exit 2 (subcomando inexistente).
- Antes (evidencia): `TASK619AGENT[exportar-bsn] {"ms":19,"exit":2,"status":"BLOCKED",…}`
  — la emisión BSN vive en `crates/editor-bevy/src/bsn_export.rs`,
  consumida por el diálogo GUI de export y por el test Rust
  ignorado que regenera `examples/composition-lab/export/*.bsn`;
  `editor-scene-cli` no tiene subcomando de export (verificado
  contra `--help` y `scene_cli.rs` sin referencias `bsn`).
- Después: sin corrección — queda como caso rojo reproducible
  (BLOCKED declarado, nunca éxito). Una corrección mínima exigiría
  una superficie nueva en `editor-application`/`editor-bevy`,
  fuera de la reserva de este laboratorio.
- Condición con responsable: cablear la emisión BSN a la
  superficie agente (CLI/SDK) en la lane de game_build/BSN
  (TASK-598 en curso al abrir esta tarea); hasta entonces la
  línea de export del agente es BLOCKED y la de GUI es la única
  ruta de export `.bsn` ejercitable.

## Fricciones observadas no promovidas (error accionable, sin defecto)

- `component-set-field` usa `--value` crudo mientras
  `entity-create` usa `--components` JSON: mi primera sonda con
  `--value-json` falló una vez; el CLI respondió con tip exacto
  (`a similar argument exists: '--value'`) y la ruta correcta
  funcionó. Coste: un round-trip en la caracterización, no un
  defecto repetible de producto.

## Duplicados descartados contra el inventario (no se re-promueven)

| Fricción/línea | Referencia existente | Decisión |
|---|---|---|
| E-014 degradado (logic lane, dispatch ausente, recuperación) | `frontend/tests/task455-add-component-degraded.spec.ts`, `task442-wasm-availability.spec.ts`, `task561-lumi-hybrid-e014.spec.ts`, `task595-logic-degraded-recovery.spec.ts` | Descartado como duplicado; L5 lo reejecuta como línea del bucle reutilizando su arnés, sin nuevo defecto |
| Export GUI (diálogo, source, warnings) | `frontend/tests/task71-export-dialog.spec.ts`, `task72-export-render.spec.ts`, `task76-export-code.spec.ts`, `export.spec.ts` | Descartado; L4 solo recorre el menú real y observa efecto |
| Preview/jugar superficie GUI | `frontend/tests/runtime-preview-v2.spec.ts` | Descartado; ticks GUI quedan NOT_RUN aquí (fuera de alcance focal), cubiertos por `play-scene` del agente y TASK-555 diferencial de salto |
| Crear→jugar→corregir agente (SDK/CLI) | `crates/editor-application/tests/composition_lab.rs` (+ `examples/composition-lab/DEFECTS.md` CL1–CL10), TASK-555 | Descartado en lo ya cubierto; el caso nuevo mínimo es el bucle CLI puro de `task619-agent-loop.mjs`, cuyo paso de export no tiene equivalente agente |

## Declaraciones honestas (NOT_RUN / límites)

- Jugar por ticks en GUI: NOT_RUN en esta spec (superficie ≠
  partida jugada). La partida por ticks sí se ejercita en la
  línea 6 vía `play-scene` (WIN observado, exit 0; tras corregir,
  `outcome=playing`, exit 2 — el exit 2 de «sigue jugando» no se
  cuenta como victoria en ningún paso).
- WebMCP en navegador (Chrome 151): NOT_RUN — no reejecutado
  aquí; el arnés TASK-561 ya lo declara con causa de entorno.
  Las rutas `webmcp-*` están en reserva ajena (TASK-601/606/623).
- Frío con rebuild: NOT_RUN (ver arriba). GPU/campaña completa:
  no aplica a este cambio (sin cambios de producto).
- Cableado en pipelines: la spec nueva
  `frontend/tests/task619-ux-loop.spec.ts` queda declarada y
  orfanizada a propósito; su cableado en
  `tools/pipeline-inventory`/pipelines corresponde a la sucesora
  de inventario (fuera de esta reserva). Reproducir hoy:
  `cd frontend && npx playwright test tests/task619-ux-loop.spec.ts --config=playwright.task619.config.ts --workers=1`
  (puerto propio 53619; el dev server :5173 nunca se tocó).

## Artefactos de esta entrega

- `frontend/tests/task619-ux-loop.spec.ts` (spec focal GUI)
- `frontend/playwright.task619.config.ts` (puerto 53619)
- `scripts/task619-agent-loop.mjs` (caso agente reproducible)
- `docs/testing/task619-ux-loop-evidence.md` (este informe)
