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

## TASK-621 (KIT-01 R22): plataforma jugable y qué controla el salto

Segundo escenario sobre el mismo contrato in-process (sin romper
TASK-620): el módulo `rust_consumer::kit` crea una escena
plataforma jugable con el generador Rust nativo existente
(`build_fragment`, TASK-215; sin motor paralelo ni fork) y deja
visible, consultable y medible qué controla el salto.

### Superficie de parámetros del salto (nombrada)

| Parámetro | Unidad | Defecto | Procedencia al consultar |
|---|---|---|---|
| `game.PlatformProfile.jump_velocity` | world units/s (velocidad de despegue) | 650 | `authored:game.PlatformProfile.jump_velocity` si está en la escena; si no, `runtime-default:PlatformProfile::default()` |
| `game.PlatformProfile.gravity` | world units/s² | 1400 | autoría o defecto runtime |
| `game.PlatformProfile.max_fall_speed` | world units/s | 900 | autoría o defecto runtime |
| `game.PlayerController.jump_force` (legado) | impulsos/pulso (`y += jump_force * 0.1`) | 400 (schema) | `legacy-authored:…`; **inactivo** si hay perfil |

El ápice de un salto de perfil es `jump_velocity² / (2 · gravity)`:
subir `jump_velocity` con `gravity` fija sube el ápice
cuadráticamente. La consulta `jump_control_report(doc, entity_id)`
devuelve modo (`Profile`/`Legacy`), valor activo, unidad y
procedencia; el valor legado se reporta **verbatim y nunca se
convierte** a velocidad (sin perfil, `jump_velocity` queda `None`:
no se inventa ninguna). La resolución de defectos es la misma del
runtime (`parse_platform_profile`): campo a campo, ante ausencia,
no-finito o no-positivo.

Parámetros declarados del generador (misma semilla + parámetros ⇒
bytes idénticos): `seed` (defecto 42), `platform_count` (2),
`pickup_count` (1), `level_width` (800), `enemy_speed` (60; 0 =
enemigo congelado) y versión de fragmento `1.0.0`.

### Superficies (AC1)

Asignadas por la capa kit sobre el fragmento: `ground` **sólida**
(`one_way=false`: aterriza arriba, golpea el envés al subir),
`platform_0` **atravesable** (`one_way=true`: aterriza desde
arriba, atraviesa desde abajo), resto de plataformas sólidas y
`decoration` **decorativa sin `game.PlatformCollider`** (se cae a
través). El héroe nace de pie sobre el suelo con perfil +
collider + `PlayerController` legado visible.

### Uso y evidencia medida

```sh
cargo run --manifest-path examples/rust-consumer/Cargo.toml --bin kit-platformer -- \
  --project-dir /ruta/al/proyecto --jump-velocity 1000 --enemy-speed 0
# opciones: --seed --gravity --max-fall-speed --platform-count
#           --pickup-count --level-width --scene-path --scene-id
```

Medido (integrador compartido `platform_step`, subpaso 1/60 s,
gravedad 1400): `jump_velocity=650` ⇒ ápice **145.50** u;
`jump_velocity=1000` ⇒ **348.83** u (Δ +203.33; teoría
v²/2g: 150.9 / 357.1). La escena también se juega headless con el
runner de producción ya compilado en el workspace (no reconstruido
aquí: fuera de reserva):

```sh
play-scene --scene <proyecto>/scenes/kit621.scene.json \
  --inputs ".,J,.,.,.,.,.,.,.,.,.,.,.,.,.,.,.,.,.,.,." --trace
```

El primer tick `.` asienta al actor (`grounded` lo mantiene el
integrador; el lanzamiento exige suelo, como en TASK-578). Con
650 el ápice tickeado es y=-79.83; con 1000, y=124.83 (salida del
suelo y=-224): mismo salto, otro parámetro, otro ápice. Ambos
aterrizan de vuelta y quedan de pie sobre `platform_0`
(pies -148 = su cara superior).

Tests focales: `cargo test --manifest-path examples/rust-consumer/Cargo.toml`
(7 del kit: superficies aterriza/atraviesa/golpea/cae-a-través
sobre rects parseados de la escena creada, ápice cuadrático,
undo+reapertura, legado sin conversión, corpus congelado con
pin del fragmento semilla 42, smoke del binario desde otro cwd).

### Declaraciones honestas (NOT_RUN)

- **ChangeSet contra el store**: aplicar vía `apply_change_set_at`
  exige el borde `ApplyCommandFn` de `editor-bevy` (fuera de este
  consumidor sin Bevy). Verificado el equivalente store sí
  soportado: edición guardada por revisión de `jump_velocity` +
  undo por edición inversa (payload = valor anterior) + reapertura.
- **Corpus nativo vs WASM y retirada del gemelo JS**: fuera de la
  reserva de esta entrega (`kits/generators/platformer-sandbox/`
  y host WASM). Lado nativo congelado y fijado por pin
  (`366d516d…`, semilla 42 + parámetros declarados); igualdad
  cruzada y retirada: **NOT_RUN** aquí.
- **Inspector GUI / ventana real**: inspector de `editor-bevy`
  fuera de reserva; la consulta in-process `jump_control_report`
  es el equivalente para consumidores Rust. Juego verificado por
  `play-scene --trace` headless; ventana interactiva: **NOT_RUN**.

## TASK-624 (RS-03 R22): LUMI y los ejemplos desde Rust

Tercer escenario sobre el mismo contrato in-process: la
generación de niveles y los recorridos de autoría/exportación
hoy en TS pasan a Rust. Los productores TS (`sdk/build.mjs`,
`sdk/verify-cli.mjs`, `arte/check-sdk-import.mjs`,
`campana/run-campana.mjs`) y el generador Python
(`campana/gravedad/generar.py`, `arte/generar.py`) quedan como
**referencia sin ejecución**: sus fixtures versionados son el
oráculo y no se escriben.

### Qué se porta

| Productor TS/Py | Puerto Rust | Superficie |
|---|---|---|
| `examples/lumi/sdk/build.mjs` (autoría) | `rust_consumer::lumi` + bin `lumi-despertar` | `import_asset_file`, `create`, `create_entity` ×10, corrección `jump_force` 300→400, `upsert_animation_clip` ×6, `assign_animation_clip` ×10, sondas (tipo erróneo, revisión obsoleta, id duplicado), undo por edición inversa |
| `examples/lumi/sdk/verify-cli.mjs` (estructural) | reapertura en `run_lumi` | servicio nuevo: `open`×2 idénticos, `get`, roles/posiciones/clips, `game.*`, sidecar |
| `examples/lumi/arte/generar.py` (arte procedural) | `rust_consumer::arte` | atlas RGBA por semilla + PNG (zlib); LCG idéntico |
| `examples/lumi/arte/check-sdk-import.mjs` | test `atlas_replacement_under_same_name_preserves_id` | importar 4201 y reimportar 4202 bajo el mismo nombre conserva el id |
| `examples/lumi/campana/gravedad/generar.py` | `rust_consumer::campana::gravity_scene_json` | las 8 escenas de gravedad como documentos |
| `examples/lumi/campana/run-campana.mjs` | `rust_consumer::campana::run_campaign` + bin `lumi-campana` | cadena nivel-1..8 por `play-scene`, `progreso.json` tras cada nivel |

```sh
cargo run --manifest-path examples/rust-consumer/Cargo.toml --bin lumi-despertar -- \
  --project-dir /ruta/al/proyecto-lumi            # atlas procedural (semilla 4201)
# opciones: --atlas <png> (importar otro fichero)  --seed <u32>

cargo run --manifest-path examples/rust-consumer/Cargo.toml --bin lumi-campana -- \
  --play-scene <bin play-scene> --scenes-dir <…/scenes> \
  --scripts-dir <…/scripts> --out <progreso.json> [--force] [--campaign lumi]
```

### Comparativa con la versión congelada (medida, TASK-624)

Referencia TS reproducida antes del puerto: `build.mjs` fresco
en temporal (51 ops, PASS), `verify-cli.mjs` (PASS) y
`run-campana.mjs` (8/8). Oráculo: fixtures de
`examples/lumi/sdk/project/` y `R22/consumidores.md` +
`sustitucion.csv` (zip `Bevy-2D-R22-Rust.zip`).

| Recurso | Congelado (TS/fixture) | Rust (esta entrega) | Igualdad |
|---|---|---|---|
| Escena `el-despertar` | `f6fb7f77…d9a9` | `f6fb7f77…d9a9` (atlas fixture **y** procedural) | byte a byte (`diff` vacío) |
| Sidecar `lumi.png.meta.json` | 1331 B | idéntico con atlas fixture | byte a byte |
| Atlas RGBA semilla 4201 | `0a7c9bc5…706` (receta) | `0a7c9bc5…706` | píxeles idénticos |
| Atlas PNG contenedor | `3918f59e…` (zlib del entorno) | otro zlib ⇒ otros bytes | **no canónico**: la receta fija el RGBA |
| Semilla 4202 | solo difiere celda `tierra` | solo celda 5 (x∈[160,192)) | por píxel |
| Mapa + grafos | 10 entidades, 6 clips | 10 entidades, 6 clips tras reapertura | idénticos |
| Sondas build.mjs | `abc`→invalid_input, stale→revision_conflict, duplicado→already_exists | los tres rechazados sin escribir | verificado en `run_lumi` |
| `play-scene` sobre la escena Rust | win 3/3·31, lose 1/3·30, puerta 1/3·34 playing, RESTART→win·31 | exactamente iguales (exit 0/1/2/0) | salida RESULT idéntica |
| Campaña gravedad (8 niveles) | ticks 37,36,73,36,35,29,35,45 (resultados-590) | 8/8 win, mismos ticks | idéntico |
| Campaña histórica (8 niveles) | ticks 35,57,55,35,47,30,36,99 (runner TS) | 8/8 win, mismos ticks | idéntico |
| Escenas gravedad generadas | `generar.py --check` byte-idéntico (orden de inserción Python) | igualdad canónica de valor JSON + `revision_of_json_value` | canónica, no byte a byte (el puerto ordena claves) |

Tests focales: `cargo test --manifest-path examples/rust-consumer/Cargo.toml`
(7 nuevos RS-03 en `tests/lumi_rs03.rs`: atlas 4201/4202,
reemplazo mismo nombre, build byte-idéntico al fixture,
build procedural, 8 escenas canónicas, smoke del binario).

### NOT_RUN (declarado)

- **Runtime persistente in-process** (`launchRuntime`/`stepRuntime`
  de build.mjs): métodos privados de `editor-sdk-server`; sin
  extracción a librería no hay equivalente sin proceso. Las
  cuatro rutas jugables se verificaron con `play-scene` sobre
  la escena construida (arriba), que es la vía de producto.
- **Rutas MCP y CodeMode** de `compare-560.mjs`: transporte MCP
  y proveedor OpenSandbox fuera de reserva (RS-04). La edición
  comparada (semilla_3 x 120→160) sí está cubierta in-process
  por las sondas de autoría de RS-01/621.
- **Vista web / GUI del kit y de LUMI**: frontend fuera de
  reserva (el inspector ya quedó NOT_RUN en TASK-621); el
  consumo web de estos proyectos no se ejercita aquí.
- **Sondas `--con-huecos`** de build.mjs: desechables por
  diseño (sin borrado público de escenas/assets); no portadas.
- **Descubrimiento** (`capabilities`, `listGenerators`,
  `describeGenerator`): inventario del servidor NDJSON; el
  consumidor in-process no lo necesita para construir.

## TASK-622 (KIT-03 R22): nivel editable con héroe, tres semillas y salida

Cuarto escenario sobre el mismo contrato in-process: el módulo
`rust_consumer::nivel` deriva un **blueprint parametrizado** y
crea el nivel editable componiendo las recetas actuales, sin
generador paralelo ni cambios en el core.

### Slots del blueprint (semilla única obligatoria)

| Slot | Receta reutilizada | Fija |
|---|---|---|
| `heroe` | Character Blueprint (`gen.character.biped`, TASK-219/241) | params de rig, `build`, paleta, y ajustes manuales de apariencia registrados |
| `arte` | Atlas packer (TASK-220) + tileset World Studio | frames `hero_frame`, `semilla_frame`, `tile_*`; tileset `world_tileset` |
| `recorrido` | Fragmento plataforma (TASK-215) + World Studio (TASK-225) | suelo/plataformas/enemigo congelado del fragmento; mundo tile procedural 20×12 con celdas pintadas a mano |
| `objetivo` | Gameplay Lab (TASK-229) | recurso `semilla` ×3; puerta de salida con coste 3; spawns de jugador/semillas |

Política declarada de ajustes manuales (espejo de la de World
Studio): la regeneración parte de la generación fresca de la
semilla y **reaplica todo ajuste registrado en el blueprint**
(sustituciones/tintes de slot del héroe, skin y clip activos,
celdas pintadas, `jump_velocity` manual). Un ajuste hecho solo
en memoria de sesión y no registrado se pierde al regenerar —
ese es el comportamiento previo, fijado como caso negativo en
los tests (`ac1_manual_...`: la generación fresca no lleva el
tint raster manual; con blueprint, sí, dos veces y byte-idéntica).

### Evidencia por AC

```sh
cargo run --manifest-path examples/rust-consumer/Cargo.toml --bin nivel-editable -- \
  --project-dir /ruta/al/proyecto --seed 42
cargo test --manifest-path examples/rust-consumer/Cargo.toml --test nivel622
play-scene --scene examples/rust-consumer/fixtures/nivel622.scene.json \
  --script examples/rust-consumer/fixtures/nivel622-win.txt    # RESULT win 3/3 tick 36, exit 0
play-scene --scene examples/rust-consumer/fixtures/nivel622.scene.json \
  --script examples/rust-consumer/fixtures/nivel622-lose.txt   # RESULT lose_hazard 3/3 tick 28, exit 1
```

- **AC1**: regenerar con semilla fija preserva sustitución del
  accesorio a raster + tintes manuales, skin rotada y clip
  `idle` activos, y la celda pintada (arena en (5,2)); huesos
  del rig idénticos a la generación fresca (la apariencia no
  mueve el rig). Tras guardar y reabrir con un `SceneService`
  nuevo, atlas (5 frames del plan), rig, animación
  (`idle`/`walk`, activo `idle`) y tilemap (tileset del slot de
  arte, mundo regenerado con la celda manual) validan desde el
  documento almacenado; el registro del blueprint viaja en
  `extension_data[nivel622_blueprint]` y reabre idéntico.
- **AC2**: ruta de victoria (tres semillas en la línea de
  marcha, salto sobre el hazard de x=240 tras pasar el enemigo
  congelado, `Goal` en x=380) y ruta de derrota (marchar sin
  saltar al hazard) repetibles: replay puro idéntico dos veces
  in-process, sobre la escena creada y sobre la instanciada
  desde la galería (`gallery.nivel-editable`, fixture
  `fixtures/nivel622.scene.json`), y en el ejecutable
  `play-scene` dos veces con `RESULT` idéntico (arriba), sobre
  el fixture y sobre la escena recién creada por el binario.
- **AC3**: la salida responde **una vez** al total confirmado
  (3 distintas): el gate confirma por conjunto de ids de
  semilla, así que el mismo evento entregado dos veces cuenta
  una (`duplicados_ignorados=1` en la ruta de victoria), la
  salida prematura queda bloqueada, y tras abrir, nuevos
  intentos responden `YaAbierta` sin segunda respuesta
  (`respuestas_salida=1`). Semilla desconocida: error tipado.

### NOT_RUN (declarado)

- **Ventana interactiva / navegador**: la ruta de galería se
  ejercita in-process (`SceneService::gallery_*`); el panel
  web de galería/blueprint y el `play-window` con display
  quedan fuera de esta reserva.
- **Terreno World Studio jugable en `play-scene`**: el mundo
  tile se valida como referencia (tilemap/tileset/overrides);
  sus colliders de terreno no se cablean a la escena de
  plataformas (el recorrido jugable es el del fragmento).
- **Atlas muestreado en pantalla**: el plan se empaqueta y
  valida; el muestreo raster de attachments sigue siendo el
  placeholder declarado por Character Blueprint (C14).

## TASK-631 (KIT-04): las piezas de LUMI sirven en un segundo juego

Quinto escenario: el módulo `rust_consumer::segundo_juego` crea un
**entrenamiento** (cronómetro, checkpoint y retorno al menú sin
campaña) y **migra la campaña sobre una copia** cotejada escena a
escena, ambos sobre el mismo kit que TASK-622/630. Sin sistemas
copiados y sin que ningún identificador del kit dependa del nombre
del primer juego.

### Reproducción previa (qué impedía reusar el kit tal cual)

1. **Pantalla no consumible**: `editor-bevy` no estaba en el grafo
   de este consumidor («sin Bevy», TASK-620/621/622); importar
   `editor_bevy::ScreenStack` fallaba con E0433 (sonda roja antes
   de la entrega). Resuelto con dependencia **opcional** tras el
   feature `pantalla-bevy`: sin el feature, el consumidor sigue
   sin Bevy y compila igual.
2. **Movimiento no aplicable a las escenas originales**: el héroe
   original solo trae `game.PlayerController` legado y
   suelo/plataformas no traen `game.PlatformCollider` →
   `jump_control_report` = `Legacy` y `platform_rects_from_doc`
   = `[]` (fijado por el test `original_lumi_aun_no_usa_el_kit_*`).
   La migración añade exactamente al kit; el original no se toca.
3. **Sin cronómetro/checkpoint/menú**: no existían slots así en el
   blueprint de TASK-622; son estado de consumo sobre el gate
   compartido (`Entrenamiento`), sin tocar el core.

### El kit compartido (una implementación, dos proyectos)

| Pieza | Implementación única | Entrenamiento | Copia derivada |
|---|---|---|---|
| Movimiento | `kit` (`jump_control_report`, `platform_rects_from_doc`, `simulate_actor` sobre `platform_step`) | héroe con perfil 650/1400/900 autorado por el blueprint | perfil + colliders añadidos por la migración (mismos valores) |
| Lógica | `nivel::GateSemillas` vía `Entrenamiento` | `semilla_0..2` | `pickup_*` descubiertos del documento |
| Pausa | `editor_bevy::screen_flow::ScreenStack` (TASK-630) + `configuracion_pantallas()` de este módulo | misma pila, `host:quit_to_menu` → menú | misma pila (misma función) |
| Autoría | `SceneService` (misma superficie que la GUI) | crear/guardar/reabrir + registro en `extension_data[segundo_juego631]` | lectura del original + escritura solo en la copia |

### Entrenamiento (`entrenamiento`)

```sh
cargo run --manifest-path examples/rust-consumer/Cargo.toml \
  --features pantalla-bevy --bin entrenamiento -- --project-dir /ruta/entrenamiento
```

Crea el nivel del blueprint TASK-622 (semilla 631) y registra
`cronometro_hz=60`, `checkpoint_inicial` (spawn del héroe) y la
configuración de pantallas. La sesión (`Entrenamiento`) es
cronómetro por ticks de 1/60 s (se congela con la pausa; el
checkpoint es un split: restaura posición y conjunto confirmado
del gate, **no** rebobina el tiempo; sin checkpoint, el peligro
reinicia el intento), gate de semillas compartido (la salida
responde una vez) y retorno al menú que descarta el intento sin
registrar avance alguno (no hay `CampaignRunner` en este
consumidor). Ruta medida por el binario: 600 ticks → semilla →
checkpoint → semilla → peligro (restaura, total 1) → 300 ticks
(`00:15.00`) → salida bloqueada → 3/3 → `AbiertaUnaVez` →
`YaAbierta` → menú (`00:00.00`, total 0).

### Copia derivada (`lumi-derivado`, `examples/lumi-derivado/`)

```sh
cargo run --manifest-path examples/rust-consumer/Cargo.toml \
  --bin lumi-derivado -- --origen examples/lumi/campana --destino examples/lumi-derivado
```

Copia `campana.json` y `scripts/*.win.txt` byte a byte y migra
cada `scenes/nivel-*.scene.json` añadiendo **solo** esto por
escena (ver `derivacion-631.json` en la copia, con hashes
canónicos origen/derivado por escena): `game.PlatformProfile`
(650/1400/900) y `game.PlatformCollider` (16×16) al héroe,
`translation.y+16` del héroe (las cajas del kit tienen origen en
el centro; la translación legada apoya el origen sobre el suelo
y hundiría al actor medio cuerpo), `game.PlatformCollider` a
suelo/plataformas con la regla de semiejes del kit, y el registro
`segundo_juego631` en la raíz del documento. El resto de
entidades compara **idéntico por valor** (p. ej. nivel-1:
10 entidades, 5 sin cambio, 5 migradas). **Procedencia**: la
copia refleja las escenas **pre-TASK-633** (= HEAD al derivar;
TASK-633 no había modificado `scenes/` — su trabajo en curso
toca `gameplay-runtime` y `gravedad/resultados-590.json`).

### Evidencia por AC

```sh
CARGO_TARGET_DIR=$PWD/target bld rust cargo test \
  --manifest-path examples/rust-consumer/Cargo.toml \
  --test segundo_juego631 --features pantalla-bevy   # 6 passed
```

- **AC1**: entrenamiento y derivado miden `Profile 650` con las
  mismas funciones de `kit`, aterrizan en el suelo simulado
  (`salto_simulado_apoya`), acreditan por el mismo
  `GateSemillas` (duplicado no cuenta, salida una vez, id
  desconocido falla) y recorren la **misma traza de pausa**
  `Playing → Paused → Settings → Paused → EnMenu` conduciendo
  el `ScreenStack` real (Escape, settings vuelve a pausa, quit
  consumido por el host; cronómetro congelado en pausa).
- **AC2**: ambos proyectos se crean/abren en instalaciones
  limpias (directorios temporales inexistentes, que se limpian
  solos); las 8 escenas derivadas abren con servicio nuevo;
  editar el entrenamiento no mueve un byte del derivado ni del
  original, y viceversa; derivar dos veces produce hashes
  idénticos; el original conserva bytes exactos y apertura por
  `SceneService` (solo lectura: derivar nunca escribe en él).
- **AC3**: `crear_entrenamiento` registra los pasos manuales
  con tiempos (`crear-nivel-blueprint-622`,
  `registrar-entrenamiento-y-guardar`,
  `sonda-primer-error-de-autoria`, `reabrir-y-medir-con-kit`),
  el primer error de autoría (`speed="abc"` →
  `invalid_input`, sin escribir: la revisión queda estable; una
  segunda sonda por revisión obsoleta también se rechaza) y los
  tiempos del intento (`00:10.00`/`00:15.00`, checkpoint como
  split). Superficie GUI: las mismas operaciones tipadas que
  emite la GUI, ejercidas in-process (ver NOT_RUN).

### NOT_RUN (declarado)

- **Ventana/`play-window` y navegador**: la pila se consume
  in-process. El Player `play-window` aún no consume la pila de
  TASK-630 (conserva P/Escape/Q propios; cablearlo era contrato
  fuera de reserva y no se fuerza). Sin panel web de galería:
  añadir entrada a la galería exigiría tocar el pin del corpus
  en `editor-application` (zona ajena con trabajo en curso), así
  que la superficie GUI es la API tipada compartida, no el
  navegador.
- **Scripts `*.win.txt` legados sobre la copia derivada**: se
  copiaron byte a byte como referencia, pero la física de perfil
  no reproduce la trayectoria escalonada legada (+40 por pulso):
  `play-scene` sobre el derivado nivel-1 da
  `RESULT outcome=lose_enemy score=2/3 ticks=33` frente a
  `win 3/3 ticks=35` del original. El derivado sí se mueve,
  salta y recoge con el kit en el runner real (2/3 antes de
  tocar el enemigo); una ruta ganadora con inputs re-autorados
  para el arco de perfil queda **NOT_RUN**.
- **`lumi_rs03::gravity_levels_*` en rojo por WIP ajeno**: la
  sesión de TASK-633 está añadiendo `simulation_rules_version`
  (`sim-rules-v2-60hz`) a las escenas generadas desde
  `gameplay-runtime`, lo que rompe esa igualdad canónica
  preexistente. No procede de esta entrega (ninguna ruta 631
  toca `campana.rs`); verificado en el momento del cierre.
- **Arranque del original en ventana**: la apertura/edición del
  proyecto original se conserva por construcción (solo lectura
  en la derivación, bytes idénticos antes/después en tests); el
  arranque interactivo con display no se ejercita.

## Fuera del árbol

El crate declara `[workspace]` propio y depende por path relativo
(`../../crates/...`), así que funciona tal cual desde cualquier cwd con
`--manifest-path`. Para copiarlo fuera del checkout basta reescribir esas
dos líneas `path` a rutas absolutas (o a versiones de registro si los
crates se publican); ningún otro cambio es necesario.
