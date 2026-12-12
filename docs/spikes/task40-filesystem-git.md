# TASK-40 — Spike filesystem/Git sin imponer companion prematuro

- **Fecha**: 2026-12-12. **Rama**: `task-40-filesystem-spike` (base `origin/main` `bb77171`).
- **Naturaleza**: spike de investigación + prueba de concepto acotada. No es una feature.
- **Pregunta**: ¿cuál es la solución mínima para editar y versionar proyectos desde filesystem?

## Decisión: ADAPT

1. **ADOPTAR ya** export/import zip determinista sobre el `ProjectStore` actual
   (OPFS sigue siendo el almacén por defecto; zip es el puente universal a Git).
2. **ADAPTAR después**, detrás del mismo puerto `ProjectStore`, un adaptador
   File System Access (FSA) con feature-detection: directorio real elegido por
   el usuario solo donde exista `showDirectoryPicker` (Chromium).
3. **APLAZAR (DEFER)** el companion nativo/Tauri: no hay evidencia de que
   zip+FSA se quede corto; impondría instalación, firma, actualización y
   superficie de seguridad antes de necesitarlos.

El workflow local OPFS **no se bloquea**: nada de lo anterior lo sustituye ni
lo modifica; cada paso es aditivo y reversible.

### Justificación en una frase por alternativa

| Alternativa | Veredicto | Motivo decisivo |
|---|---|---|
| Zip export/import | **ADOPT** | Funciona en todo navegador (Blob + `<a download>` / `<input type=file>`), sin permisos nuevos; UAT byte-transparente (abajo). |
| File System Access API | **ADAPT** | Única vía a «editar sobre la carpeta Git» sin instalar nada, pero Chromium-only; solo puede ser mejora progresiva, nunca el único camino. |
| Companion nativo | **DEFER** | Coste fijo alto (distribución/seguridad) sin demanda demostrada; el puerto ya prevé `FileSystemProjectStore` «when native/desktop/companion access is introduced» (ADR-0033). |

## Qué existe hoy (verificado en código, no en intención)

- **Persistencia OPFS real.** `crates/editor-storage-web` implementa
  `OpfsProjectStore` sobre `OpfsCore` (espejo en memoria + cola `PendingOp`) y
  el puente JS `frontend/src/opfs-bridge.ts` (namespace `bevy-2d-editor`:
  `opfsSaveFile/LoadFile/ListTree/SaveBinary/LoadBinary/SaveAtomic/DeleteFile`).
  Rust habla con ese puente vía `window.opfs_*` (`wasm_bridge.rs`).
  Atomicidad por fichero: shadow `<path>.tmp` + commit-on-close; los huérfanos
  `.tmp` se barren en `hydrate()` (`OpfsCore::classify_paths`).
- **Puerto síncrono.** `ProjectStore` (`crates/editor-model/src/ports.rs`,
  ADR-0048): `list/read/write/delete/exists/flush`. ADR-0033 ya diseña el
  segundo adaptador filesystem; ADR-0045 exige formato texto determinista.
- **Layout del proyecto.** `project.json` en raíz; `schemas/*.schema.json`,
  `scenes/*.scene.json`, `assets/**/*.asset.json`, `logic_graphs/*.logic.json`
  (mapeo canónico en `frontend/src/services/sampleLoader.ts`, `OPFS_FILES`).
- **No existe export/import zip de proyecto.** Sin dependencia zip en
  `Cargo.toml`/`frontend/package.json`, sin `showDirectoryPicker` en todo el
  repo. Lo más parecido: `code-export.ts` exporta el código Rust de **una
  escena** (no el proyecto) e `importers.ts` importa fuentes externas
  (Aseprite/LDtk/Tiled, ADR-0041), no proyectos. La spec
  `docs/specs/project-storage-and-migrations.md` lo declara soportado, pero
  hoy es aspiracional.
- **Evidencia G2 previa.** `frontend/tests/git-friendly-roundtrip.spec.ts`
  prueba en Chromium/Playwright que `project.json` re-guardado es
  byte-idéntico y que todo documento OPFS parsea con campo `version`. Prueba
  dentro de OPFS; no prueba filesystem ni Git.

## Evidencia real de la UAT (repo Git local en `/tmp`)

Script sin dependencias nuevas: `/tmp/task40-poc/uat_filesystem_git.py`
(stdlib Python; reutilizable y borrable). Simula el camino de producción sin
navegador: snapshot `path->bytes` equivalente a `list("")`+`read(path)` sobre
el proyecto `examples/platformer-minimal` (9 ficheros `OPFS_FILES` + 1 binario
sintético `assets/textures/hero.png` para probar la vía binaria).

Resultados (12/12 PASS, salida en `exec-2004` de la sesión del spike):

- export a directorio: hashes SHA-256 por fichero idénticos a la snapshot.
- zip determinista (entradas ordenadas, fecha fija 1980-01-01): dos builds
  byte-idénticos, `sha256 = 9e6144edbb9f6e92c93a4fc892ed77462a114a418ee55d695a9ab8a0bf8c0122` (15 768 bytes).
- import desde zip: 10/10 ficheros, hashes iguales.
- Git en `/tmp/task40-git-repo`: C1 `198ef29cf0bb88de7786e205888408fc3a2aeb85`
  («export platformer-minimal from OPFS snapshot», 11 tracked = 10 + `.gitattributes`).
- re-export sin cambios (orden de escritura invertido): `git status --porcelain`
  vacío → **cero churn**.
- edición semántica de un valor en `scenes/main.scene.json`: diff limitado a
  ese fichero; C2 `b4058692a149cc5094c1ca8fae6895f363c58142`.
- import desde Git (árbol C1): 10/10 hashes iguales a la snapshot original.
- crash simulado a mitad de escritura atómica (shadow truncado sin rename):
  fichero real intacto; huérfano `.tmp` clasificado y barrido (misma regla que
  `classify_paths`).
- guarda de paths de import: rechaza `../`, `a//b`, `./a`, absolutos y
  backslashes; colisión por mayúsculas: ninguna en el proyecto muestra.

Hashes SHA-256 (prefijo) de la snapshot exportada:

| Path | SHA-256… |
|---|---|
| `project.json` | `2bcca71b19536abd…` |
| `scenes/main.scene.json` | `8cff840313428dfb…` |
| `schemas/game.PlayerController.schema.json` | `a8dd97fb520d23fa…` |
| `schemas/game.EnemyPatrol.schema.json` | `ff4ef78f4168c653…` |
| `assets/characters/player.asset.json` | `133c63224efa9b79…` |
| `assets/characters/enemy.asset.json` | `f4dcbba9bbb85fec…` |
| `assets/environment/ground.asset.json` | `3c43bc14fc9d3130…` |
| `assets/effects/pickup.asset.json` | `fdca0aacaf354c27…` |
| `logic_graphs/contact-death.logic.json` | `8b660a156be35f66…` |
| `assets/textures/hero.png` | `4bece259a349bd9d…` |

Artefactos reproducibles: `/tmp/task40-poc/uat_filesystem_git.py`,
`/tmp/task40-poc/evidence.json`, `/tmp/task40-poc/project-deterministic.zip`,
repo `/tmp/task40-git-repo` (C1/C2 arriba). Nada de esto toca el workspace.

### Hallazgo de formato (riesgo Git-evidente)

Los 9 JSON parsean y llevan `version` (coherente con G2). Pero solo 2/9 son
byte-idénticos a `json.dumps(indent=2)` preservando orden y **0/9** con claves
ordenadas: la muestra usa objetos/arrays inline (`["main"]`,
`{ "x": 0.0, "y": -200.0 }`) que un pretty-printer expande. Consecuencia
medida: la edición C1→C2 tocó 1 fichero pero con 35+/9− líneas por formato, no
por semántica. Es decir: **export/import/Git son byte-transparentes, pero el
primer guardado desde el editor reformatearía** frente a ficheros autorales.
Antes de declarar «Git-friendly» hay que fijar un formateador canónico único
(ver slice mínimo). No es un defecto de zip/FSA; es precondición de ADR-0045.

## Limitaciones

### Por navegador (FSA pickers: *documental*, no medido en vivo)

La máquina del spike no tiene binario de navegador (`chromium/chrome/firefox`
ausentes), así que el picker en vivo queda **NOT_RUN** (ver abajo). Lo
siguiente está verificado contra fuentes primarias:

- Pickers (`showOpenFilePicker/showSaveFilePicker/showDirectoryPicker`):
  Chrome/Edge 86+, Opera 72+, Chrome Android 132+; **Firefox: no soportado
  (posición negativa)**; **Safari: no soportado (oposición por seguridad)**.
  Web Platform DX lo clasifica *Limited availability*: «muy improbable que
  llegue a Baseline» (~0,005 % de page loads). Fuentes: MDN
  `Window.showDirectoryPicker` (tabla de compatibilidad) y
  [web-features-explorer/features/file-system-access](https://web-platform-dx.github.io/web-features-explorer/features/file-system-access/),
  que enlaza caniuse `native-filesystem-api` y las posiciones de Mozilla
  (standards-positions#154) y WebKit (standards-positions#28).
- OPFS (`navigator.storage.getDirectory`) sí es amplio (Firefox 111+,
  Safari 15.2+): por eso el mundo actual funciona fuera de Chromium y FSA
  nunca puede ser el único camino.
- **NOT_RUN honesto**: round-trip real con picker + `createWritable()` +
  SHA-256 en Chromium. La PoC aislada está lista en
  `/tmp/task40-poc/fsa-poc.html` (feature-detect + escritura/lectura en el
  directorio elegido + comparación SHA-256 + `queryPermission`); solo falta
  abrirla en un Chromium. Sintaxis validada con Node; ejecución en navegador,
  pendiente de entorno con navegador.

### Por permisos

- FSA exige **activación del usuario** para los pickers y concede permiso por
  handle (`read`/`readwrite`). Los handles no sobreviven tal cual a recargas:
  hay que persistirlos (p. ej. IndexedDB) y re-pedir permiso con gesto;
  `requestPermission` sin gesto se deniega. Iframes sandboxeadas pueden
  bloquear la API.
- OPFS no pide picker (origin-private), pero es **expulsable** bajo presión de
  cuota si no se pide almacenamiento persistente: el zip exportado es la red
  de recuperación que hoy falta.
- Importar (zip o directorio) es escritura arbitraria en la raíz elegida:
  obligatorio validar paths (zip-slip `../`, absolutos, backslashes) y confinar
  a la raíz del proyecto — la UAT incluye la sonda de la guarda (8/8 casos).

### Por formato

- Texto-primero (ADR-0045) + binarios como fichero: demostrado transparente
  (JSON y PNG sintético, hashes idénticos tras zip+Git). Git además hashea
  contenido, así que corrupciones aisladas se detectan al clonar/exportar.
- Riesgos a gobernar en el slice: formateador canónico único (§ hallazgo),
  `.gitattributes` con `eol=lf` (sin él, `autocrlf` en Windows reformatea),
  colisiones de nombre en filesystems case-insensitivos (ninguna en la muestra;
  la guarda debe rechazarlas al importar), y rutas con separador `/` ya
  normalizadas en OPFS (ADR-0008/0033).

### Por recuperación

- OPFS hoy: atomicidad **por fichero** (shadow+commit); multifichero puede
  quedar mezclado tras crash — limitación ya documentada en
  `crates/editor-model/src/ports.rs` (`ProjectStore::write`). La UAT confirma
  que el mismo patrón (tmp+rename) funciona en filesystem real y que el
  barrido de huérfanos `.tmp` se porta tal cual.
- Con zip/Git como salida, la recuperación pasa a ser «descomprimir/clonar la
  última revisión buena e importar», superior al estado actual (proyecto solo
  dentro del origen del navegador).
- Pendiente declarado: atomicidad multifichero coherente (WAL) sigue fuera de
  alcance; el slice mínimo no la promete.

## Slice mínimo recomendado (NO implementado)

En orden, cada paso útil por sí solo y sin tocar el flujo OPFS:

1. **Servicio export/import zip sobre `ProjectStore`** (ADOPT):
   `list("")` + `read` de cada entrada → zip determinista (orden fijo, fechas
   fijas) → descarga; importación inversa con guarda de paths + escritura
   atómica + `flush()`. Elegir UNA librería zip mínima (Rust `zip` o JS `fflate`)
   evaluando presupuesto de bundle; hoy no hay ninguna.
2. **Precondición de formato**: formateador canónico (orden de claves, indent,
   floats, newline final) aplicado por el escritor del editor + plantilla
   `.gitattributes` incluida en el export. Sin esto, Git diffs = ruido en el
   primer guardado aunque el transporte sea perfecto.
3. **Adaptador FSA tras feature-detection** (ADAPT): si
   `showDirectoryPicker` existe, el directorio elegido es raíz alternativa
   servida por un `FileSystemProjectStore` (mismo contrato, tmp+rename);
   si no, OPFS+zip. Persistir handle en IndexedDB y re-pedir `readwrite` con
   gesto al arrancar. Validar primero con la PoC de este spike en Chromium real.
4. **No hacer**: companion nativo, sincronización bidireccional automática,
   ni sustituir OPFS por defecto. Reabrir companion solo con evidencia
   (p. ej. FSA insuficiente en Bazzite/Linux o demanda no-Chromium medida).

## Verificación de este spike (resumen PASS/FAIL/NOT_RUN)

| Comprobación | Resultado |
|---|---|
| Export directorio + zip + import: hashes SHA-256 idénticos | PASS (10/10) |
| Zip determinista (dos builds byte-idénticos) | PASS |
| Git local: commit, re-export cero churn, diff 1 fichero, import C1 | PASS (C1/C2 arriba) |
| Atomicidad tmp+rename y barrido de huérfanos en FS real | PASS |
| Guarda de paths de import + sin colisión case | PASS |
| Formato: `version` en todo JSON; churn de formateador medido | PASS (2/9 preserva, 0/9 ordenado — riesgo registrado) |
| FSA picker en vivo (Chromium real) | **NOT_RUN** — sin navegador en la máquina; compatibilidad documental + PoC lista |
| Export/import zip en el editor (navegador real) | **NOT_RUN** — feature inexistente hoy; la UAT prueba el equivalente `ProjectStore`→FS/zip/Git |

Sin commit, sin push y sin tocar `backlog/`, según lo pedido: este documento
y la evidencia en `/tmp` quedan para revisión.
