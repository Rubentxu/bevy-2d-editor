# TASK-565 [LUMI-11] — Restaurar el nivel y sus recursos en otro perfil y volver a jugar

Refinamiento sobre TASK-523 (Done; ZIP de proyecto determinista +
guardias), sin reabrirla. Este recorrido comprueba que la copia de
un proyecto **jugable** conserva escenas y recursos y vuelve a
jugarse en otro perfil/origen: no basta con que coincidan los
ficheros, la escena restaurada se juega hasta estados terminales.

Spec: `frontend/tests/task565-lumi-restore.spec.ts` (2 tests,
`2 passed (2.6m)`), config focal `frontend/playwright.task565.config.ts`
(orígenes propios 53175 → 53177; el servidor compartido :5173 no
se tocó). Regresión vecina: `task537-multi-scene` verde (`1 passed
(1.2m)`) con su config propia. Sin cambios de código de producto:
superficie de export/import de TASK-523 reutilizada tal cual.

## Caracterización: qué sobrevive hoy al cambio de perfil (OPFS)

Medido por código (`frontend/src/services/project-backup.ts`,
`useSceneHandlers.ts`) y por las sondas de esta spec:

| Dato | ¿Sobrevive en otro perfil/origen? | Mecanismo / evidencia |
|---|---|---|
| Escenas guardadas (×2) | Sí, bit-exactas | Ficheros OPFS en el ZIP; SHA-256 por fichero iguales A→B |
| PNG importado + sidecar | Sí, bit-exacto | `resources/lumi.png` sha = artefacto versionado |
| Borrador de código sin guardar | Sí, plegado | El texto vivo gana a la fuente persistida en el ZIP |
| Edición de escena sin guardar | **No** (nombrado) | Vive en la sesión; export incluye el último guardado y el toast dice `Excluded: unsaved changes in scene "El despertar"…` |
| `dock-prefs.json` | No (no es proyecto) | Estado UI del editor; excluido de backups y snapshots |
| Directorio MCP/disco | Es otro almacén | La importación GUI exige `project.json` dentro del ZIP y escribe solo OPFS; los hashes del proyecto versionado en disco no cambian (testigo antes/después) |

## Recorrido ejecutado paso a paso (test 1)

1. **Origen A (53175)**: proyecto sembrado en OPFS por el puente
   binario de producción con los bytes versionados exactos de
   `examples/lumi/sdk/project` (escena SDK con hash fijado
   `f6fb7f77…`, `lumi.png` + sidecar), una segunda escena guardada
   `Jardin565` (forma TASK-537) y un `project.json` mínimo
   fabricado como en el intento asistido declarado de TASK-559
   (el directorio versionado no lleva `project.json`: hueco H10,
   sin reabrir). Al recargar, la GUI arranca con 2 pestañas y
   «El despertar» con sus 10 entidades.
2. **Sonda de no-supervivencia**: se añade una entidad sin guardar
   (jerarquía 11, dirty); el OPFS sigue conteniendo la escena de
   10 entidades (hash intacto). Se crea `sources/lumi565.rs` y se
   escribe un borrador sin guardar.
3. **Exportar** (File → Export Project Backup…): descarga
   `bevy2d-project-backup.zip`; toast warning literal:
   `Exported project backup (6 file(s), including your unsaved code draft (sources/lumi565.rs)). Excluded: unsaved changes in scene "El despertar" live only in the editor session until the scene is saved — the last saved scene file is included instead. Save the scene (Ctrl+S) and export again to include it. Keep the zip outside the browser — the project lives in this origin's OPFS and does not follow you to another origin, profile or browser.`
4. **Origen B (53177), perfil limpio**: el árbol OPFS inicial es
   solo `["dock-prefs.json"]`. Importar por el menú restaura sin
   confirmación de reemplazo (destino vacío): `Imported project
   backup: 6 file(s) restored, including the code draft for
   sources/lumi565.rs`.
5. **Identidad restaurada**: mismo conjunto de ficheros y mismo
   SHA-256 por fichero que A para todo lo persistido (incl.
   `lumi.png` = `3918f59e…` ≡ `examples/lumi/arte/lumi.png`);
   B añade solo la fuente del borrador, cuyo contenido restaurado
   es el texto del borrador (marcador `DRAFT565_MARKER`).
   Referencias: `scene_id:"el-despertar"`, ids
   `guardian/lumi/plataforma_1..3/puerta/semilla_1..3/suelo`, los
   seis clips del atlas (`reposo/tierra/plataforma/semilla/
   enemigo/puerta`) y todo `editor.Sprite2D.asset == "lumi.png"`.
   Ambas pestañas cambian en la GUI de B (Jardin565 vacía, El
   despertar con 10: la 11ª entidad no guardada de A no existe).
6. **Jugar lo restaurado hasta el final**:
   - GUI Play en B: entra en Play (`data-outcome="playing"`) y,
     conduciendo a la derecha, el HUD reporta terminal
     `lose_enemy` (guardián). La victoria GUI no se condujo
     (exige saltos temporizados sobre esta geometría); se juega
     por `play-scene`, la superficie determinista de TASK-558.
   - `play-scene` sobre la escena restaurada (materializada
     desde el OPFS de B, hash re contrastado antes de jugar):
     `RESULT outcome=win score=3/3 ticks=31` (exit 0);
     `RESULT outcome=lose_enemy score=1/3 ticks=30` (exit 1);
     `RESTART` + victoria de nuevo (exit 0).
7. **Almacén de disco intacto**: hashes de
   `examples/lumi/sdk/project` idénticos antes y después.

## Bordes en destino con cambios (test 2, AC2)

Sobre un destino dirty (escena `Keep565` guardada + edición sin
guardar), reutilizando las guardias de TASK-523/538:

- Backup corrupto → `Import project backup failed…`, cero
  escrituras (snapshot OPFS idéntico, edición y dirty presentes).
- Importación válida sobre dirty → el diálogo pregunta; **Cancel**
  conserva edición, dirty y todos los bytes OPFS.
- Descartar → confirmación de reemplazo con recomendación literal
  `Export a backup of it first if you may need it back.` →
  **Cancel** conserva todos los bytes persistidos. (Semántica de
  la guardia: el Descartar sí revierte la edición de sesión a lo
  guardado; lo persistido nunca se toca antes de la confirmación.)
- Cuota (superficie TASK-523 AC4): con `navigator.storage.estimate`
  forzado a 1 byte libre, la restauración se niega **antes de
  escribir**: `Not enough browser storage for this backup (needs
  230 bytes, about 1 free in this origin) — free space or export
  the current project first; nothing was imported`. Snapshot
  idéntico. El stub es del lado del test; el chequeo y el toast
  son los del producto.

## Huecos nombrados (sin reabrir TASK-523)

- **Atomicidad ante fallo de almacén a mitad de escritura**
  (TASK-523 AC4, `fallos en store`): la restauración valida el
  conjunto completo y chequea cuota antes de escribir, pero
  escribe fichero a fichero sin rollback; un fallo OPFS a mitad
  no está probado ni garantizado. No ejercitado aquí (exigiría
  una superficie de inyección de fallos o rediseño del restore,
  fuera del alcance de este refinamiento). La cuota pre-chequeo
  sí quedó probada (arriba).
- **H10**: el directorio SDK/CLI versionado no puede abrirse tal
  cual en la GUI (sin `project.json`); la siembra de A fabrica
  ese fichero. La restauración jugable no depende de ello: el
  proyecto exportado desde OPFS sí lleva `project.json` y B lo
  importa por controles visibles.
- **Victoria en GUI Play**: no conducida hasta `win` en la GUI
  (geometría con saltos); terminal GUI observado = derrota por
  guardián. La victoria restaurada se prueba por `play-scene`.

## No verificado

- El spec completo de TASK-523 no se re-ejecutó en esta sesión
  (sus carriles de corrupción/cancelación se re-prueban dentro
  del test 2; la regresión 537 sí se re-ejecutó: verde).
- Agotamiento real de cuota OPFS (solo stub de `estimate`, no
  un origen realmente lleno) y fallo físico a mitad de restore.
- BSN/export Rust de la escena restaurada (fuera del AC; el
  marcador de partida es la escena restaurada misma).
- Árbol de trabajo con cambios ajenos sin commitear al ejecutar
  (declarado como en TASK-559); ningún fichero de producto lo
  toca esta tarea. `play-scene` reconstruido con
  `bld rust cargo build -p editor-bevy --bin play-scene` (58,6 s).
