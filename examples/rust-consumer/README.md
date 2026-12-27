# Consumidor Rust externo in-process (TASK-620 · RS-01 R22)

Crate/binario **nuevo y aislado** (`examples/rust-consumer/`, workspace
propio, sin miembros añadidos al workspace del editor) que crea, edita,
guarda y reabre una escena enlazando por path `editor-model` y
`editor-application` (`default-features = false`, sin Bevy en el grafo).
El editor corre **en el mismo proceso**: sin Node, sin proceso hijo, sin
render y sin CLI/JSON como interfaz de invocación. El JSON canónico en
disco es el formato del proyecto, no el transporte.

Es lo contrario de la sonda R22 (`sonda/` del paquete): aquella es un
cliente NDJSON que lanza `editor-sdk-server` como proceso hijo. Aquí el
borde es una dependencia de crate; no hay binario del editor que lanzar.

## Uso

```sh
cargo run --manifest-path examples/rust-consumer/Cargo.toml -- \
  --project-dir /ruta/al/proyecto

# opciones: --scene-path scenes/rs01.scene.json (defecto)
#           --scene-id rs01-main                (defecto)
#           --scene-name "RS01 consumer scene"  (defecto)
```

Las rutas llegan por argumento: el cwd puede ser cualquier directorio
fuera del árbol y el directorio de proyecto se crea si no existe. Tras
resolver dependencias una vez (con red o caché caliente),
`CARGO_NET_OFFLINE=true` basta para compilar y ejecutar.

Salida (`key=value` + línea `OK`): escena creada, entidad `hero` con
`editor.Transform2D`, edición de `translation.x`, dos rechazos por
revisión antigua, undo que restaura los bytes pre-edición exactos y
reapertura con una instancia nueva del servicio verificando identidad
estable (`scene_id`) y roundtrip byte a byte.

Tests focales: `cargo test --manifest-path examples/rust-consumer/Cargo.toml`
(biblioteca in-process + smoke del binario propio desde otro cwd).

## Contrato mínimo (lo que este consumidor usa)

- `SceneService::open_project(dir)` — servicio sobre el store de
  filesystem del proyecto (o `SceneService::new(Arc<dyn ProjectStore>)`
  para cualquier puerto, p. ej. memoria).
- Ciclo de vida: `create(path, scene_id, name)`, `open(path)`,
  `get(path)`, `list(prefix)`, `save(path, doc, expected_revision)`.
- Autoría tipada sobre la escena almacenada: p. ej.
  `create_entity(...)`, `set_component_field(...)` (devuelve el valor
  anterior: payload de undo). Cada operación es read-modify-write
  guardado por revisión y materializa defaults de schema igual que la GUI.
- Revisiones: SHA-256 hex de los bytes canónicos almacenados. Con
  `expected_revision` vieja, la operación/guardado falla con
  `SemanticError::RevisionConflict` (código `revision_conflict`) y
  **no escribe nada**; los bytes almacenados quedan intactos.
- Errores tipados: `SemanticError` con `code()`/`message()` estables
  (`not_found`, `already_exists`, `revision_conflict`, `invalid_input`,
  `store_error`, `service_unavailable`).

Crear la escena **no exigió ningún comando nuevo ni extracción**: la ruta
pública compartida (`SceneService::create` + operaciones de autoría) ya
es la que usan CLI/MCP. Esta entrega no modifica ninguna API pública de
`editor-model` ni de `editor-application`.

## Cuándo SÍ hace falta fachada (no in-process hoy)

- **`runtime.*`** (`launch/step/run/input/inspect/cancel/close/export`):
  hoy son métodos privados del binario `editor-sdk-server`. Excepción
  explícita a «sin proceso»: mientras no se extraiga su núcleo tipado,
  se consumen por el protocolo NDJSON como frontera entre procesos.
- **GameSdk `play/stop/status/cancel/export/verify`**: solo existen tras
  `game_build_cli::execute(Vec<String>)` (serializa argumentos). En
  cambio `plan`/`build` ya tienen núcleo tipado público
  (`build_game_plan`/`build_game`): por verificar en un consumidor.
- **ChangeSets contra el store** (`apply_change_set_at` y familia):
  exigen un `ApplyCommandFn` del borde (en producción,
  `editor-bevy::ProcessorApply`, el mismo que la GUI inyecta a
  `scene_cli::execute`). Un consumidor sin Bevy no puede aplicarlos; el
  undo de sesión GUI (inversos `Command` + `OperationLog` en memoria)
  tampoco corre en este binario. **NOT_RUN declarado**: ejecución en
  navegador/GUI real. La parte compartida sí verificada aquí es la del
  store: rechazo sin escritura ante revisión antigua y undo persistido
  por edición inversa que restaura los bytes exactos, con las mismas
  políticas puras de cardinalidad/validación que la GUI.
- **`validateCompatibility` / `close`** (TS): retiradas in-process
  (enlace en compilación / `drop`); ver [MATRIZ-75.md](MATRIZ-75.md).

## Clasificación de las 75 entradas (AC3)

[MATRIZ-75.md](MATRIZ-75.md): 7 cubiertas (ejercidas en esta entrega),
65 por verificar, 3 retiradas con razón.

## Fuera del árbol

El crate declara `[workspace]` propio y depende por path relativo
(`../../crates/...`), así que funciona tal cual desde cualquier cwd con
`--manifest-path`. Para copiarlo fuera del checkout basta reescribir esas
dos líneas `path` a rutas absolutas (o a versiones de registro si los
crates se publican); ningún otro cambio es necesario.
