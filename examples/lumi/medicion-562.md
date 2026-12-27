# TASK-562 (LUMI-08) · Medición antes/después de una fricción de descubrimiento

## Fricción elegida y por qué

**Encontrar y añadir un componente de gameplay (patrulla/movimiento) en un
proyecto vacío a través de controles visibles, sin conocer ids exactos.**

Es la mayor fricción de descubrimiento medida en LUMI-1: en el intento puro
de TASK-557, buscar `patrol` en Add Component devolvió `No matches` (el
catálogo solo ofrecía `editor.*`) y el intento puro quedó bloqueado ahí
(primer bloqueo registrado). TASK-570 entregó la corrección (catálogo
`game.*` descubrible en GUI/SDK); esta tarea la verifica midiendo.

## Causa raíz (clasificación)

- Pre-TASK-570, `UserSchemaRegistry::with_builtins`
  (`crates/editor-application/src/registry/user_schemas.rs`) sembraba solo
  los 6 schemas `editor.*`. Los `game.*` existían como ficheros de kit que
  nadie sembraba: el picker GUI y el SDK leían el mismo registro vacío de
  gameplay (557: G1 catálogo vacío, G5 picker sin coin ni patrulla, G7
  `+ New Schema` escondido en la sección colapsada AI Actions).
- TASK-570 (`332d41f`): siembra `game.PlayerController` y
  `game.EnemyPatrol` en `with_builtins`, añade propósitos y búsqueda por
  propósito (`frontend/src/components/addComponentCatalog.ts`) y nombra en
  superficie la regla de marcadores por nombre exacto (Pickup/Goal/Hazard)
  y, en la fila de patrulla, la regla `Enemy`.

## Método y definición de conteo

Spec repetible con perfil nuevo (sin estado heredado):
`frontend/tests/task562-discovery-measure.spec.ts` +
`frontend/playwright.task562.config.ts` (puerto propio 53162).

```sh
cd frontend && npx playwright test tests/task562-discovery-measure.spec.ts \
  --config=playwright.task562.config.ts --reporter=line
```

- Dos tests = dos perfiles frescos independientes (contraste AC1):
  (1) necesidad de patrulla, término ciego fijado antes de ver resultados:
  `patrol`; (2) necesidad de movimiento, término ciego: `move`. Nunca se
  teclean ids exactos (`game.*`); la fila se elige tras leer el propósito
  visible en el desplegable. Escrituras solo por controles visibles;
  `evaluate`/snapshot solo leen.
- **Acción** = un input GUI discreto (clic, fill, tecla). **Setup** =
  boot→escena creada→entidad creada y seleccionada. **Encuentro** =
  picker abierto→componente verificado en snapshot; cada búsqueda cuenta
  como un intento y su texto de desplegable se registra literal.
  **FollowUp** = acciones que la propia superficie nombra tras el
  encuentro (renombrar a `Enemy`), contadas aparte.
- Los tiempos son reloj de pared de la corrida automatizada e incluyen
  esperas fijas de la spec (600 ms de asentado de búsqueda + 800 ms tras
  clic); no son tiempo de pensamiento humano. Esto es una medición de
  agente sobre controles GUI reales; no se infiere facilidad humana.

## Baseline pre-TASK-570 (documental, desde la evidencia de TASK-557)

El baseline en vivo pre-570 **no es reproducible sin revertir código**: la
siembra de `game.*` es global en `with_builtins`, no por proyecto; no
existe estado de proyecto (p. ej. "sin kit instalado") que la oculte en la
revisión actual. Se mide por tanto como contraste documental con las
acciones contadas del código de la spec de TASK-557
(`frontend/tests/task557-lumi-gui.spec.ts`, fases E2/F1) y su registro UAT.

Intento puro (encuentro de patrulla):

- Acciones del encuentro: abrir Add Component (1) + buscar `patrol` (1) =
  **2 acciones, 1 intento, resultado `No matches`** (literal del informe
  557: «catalog holds only editor.Sprite2D/Transform2D/Locked/LogicBinding/Name/Visible»).
- El intento puro siguió quemando intentos: `collision` y `health` también
  `No matches`, y el picker de Logic Binding sin receta de patrulla ni de
  moneda → **3 búsquedas fallidas** antes de declarar el bloqueo.
- **Tiempo: NOT_MEASURED.** TASK-557 no registró marcas de tiempo del
  encuentro; no se fabrica un tiempo antes.

Completar con oráculo (ruta asistida de 557, coste mínimo para dejar la
patrulla funcionando):

- Crear el schema a mano (`createSchemaViaGui`): expandir AI Actions (1) +
  clic `+ New Schema` (1) + teclear type id (1) + display name (1) +
  2 campos × (añadir campo, nombre, tipo F32, default) (8) + guardar (1)
  = **13 acciones**, más el conocimiento oráculo: id exacto
  `game.EnemyPatrol`, campos `speed`/`patrol_range` F32 y sus defaults —
  nada de ello nombrado en la GUI.
- Añadirlo (seleccionar guardián 1 + abrir 1 + buscar el término exacto 1 +
  clic en fila 1 = 4) y renombrar `Guardian→Enemy` (3) =
  **≈20 acciones + oráculo**. La corrida asistida completa de 557 (2
  schemas, 5 renombres mágicos, 2 altas) ≈ 41 acciones.

## Después (medición en vivo, revisión `e844e3a` + esta spec)

Corrida registrada: `2 passed (29.4s)`. Salidas literales `TASK562[...]`.

Encuentro de patrulla (primer intento, perfil fresco):

- Setup: **5 acciones**, `setupMs=10980` (boot WASM incluido).
- Encuentro: **3 acciones** (abrir picker, buscar `patrol`, clic en fila),
  **`encounterMs=2866`, 1 intento**. Desplegable literal:

  > `Collectible, goal or hazard? They need no component: name the entity exactly Pickup, Goal or Hazard (a hazard name may continue, e.g. HazardB) and Play treats it as such. 🔷 game.EnemyPatrol Enemy patrol: in Play, walks back and forth within patrol_range. Name the entity exactly “Enemy” so Play starts its patrol. ✎`

- Componente verificado con defaults del kit: `speed=60`,
  `patrol_range=150`. FollowUp nombrado por la superficie: leer la regla
  `Enemy` en la fila y renombrar por GUI = **3 acciones** (doble clic,
  fill, Enter). Total para completar: **6 acciones, 0 conocimiento
  oráculo** (antes: ≈20 + oráculo).

Encuentro de movimiento (segundo intento independiente, perfil fresco):

- Setup: **5 acciones**, `setupMs=9401`.
- Encuentro: **3 acciones**, **`encounterMs=2720`, 1 intento** con el
  término `move`. Desplegable literal (la fila correcta se elige leyendo
  el propósito, no el id):

  > `… 🔷 editor.Transform2D Moves, rotates and scales the entity on the canvas. 🔷 game.PlayerController Player movement: in Play, moves and jumps the entity (speed, jump_force). ✎`

- Componente verificado: `speed=200`, `jump_force=400`. Sin followUp.

## Veredicto

| | Antes (557, documental) | Después (562, en vivo) |
|---|---|---|
| Patrulla: acciones del encuentro | 2 (sin resultado) | 3 |
| Patrulla: intentos de búsqueda | 1 fallido (+2 más antes de bloquear) | 1, acierta |
| Patrulla: completar | ≈20 acciones + oráculo (ids, campos, nombre mágico) | 6 acciones, sin oráculo |
| Movimiento: acciones/intentos | sin fila ofrecida (mismo catálogo vacío) | 3 acciones, 1 intento |
| Tiempo del encuentro | NOT_MEASURED (557 no lo registró) | 2866 ms patrulla / 2720 ms movimiento (con esperas fijas de spec) |

**El intento puro ahora completa sin oráculo externo** para la fricción
medida: necesidad enunciada sin ids → término llano → fila ofrecida con
propósito legible → componente con defaults del kit → regla de nombre
`Enemy` leída en la propia fila y aplicada por GUI. Causa clasificada
arriba; corrección real ya existente (TASK-570), sin ticket ficticio:
esta tarea no inventa defecto nuevo ni corrección nueva.

## Lo no verificado / límites

- **Baseline temporal antes: NOT_MEASURED** (sin marcas en 557); el
  contraste de tiempo es solo «después medido», no un delta.
- **Comportamiento en Play no re-assertado aquí**: se verifica componente,
  defaults y nombre en snapshot; que el guardián patrulle en Play ya quedó
  probado en la ruta asistida de 557 y en el cruce de 559, no se repite.
- Medición de agente (Playwright, controles visibles); la facilidad para
  una persona no se infiere — humanos y agentes se informan por separado.
- Los `action` de setup no incluyen el alta de escena distinta entre
  tareas (557 construía el nivel entero en setup); la unidad comparable
  es el encuentro, no el setup total.
