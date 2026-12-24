# Composition Lab — defectos y límites registrados (TASK-245)

Hallados construyendo y jugando este Lab desde un proyecto vacío
por interfaces públicas. Los sistémicos ya registrados en
`examples/forest-adventure/DEFECTS.md` (D1–D10) y en
`examples/composable-demo/DEFECTS.md` (CD1–CD7) se referencian;
aquí solo se anota lo nuevo o cómo muerden en este Lab. **Ningún
crate del core se editó para hacer pasar la aceptación**: cada
fricción quedó registrada con su workaround del lado del Lab
(código del Lab: `build_lab.py` y el test focal
`composition_lab.rs`) o declarada NOT_RUN.

## CL1 — La 2ª criatura solo patrulla si se llama exactamente `Enemy`

- **Evidencia:** `gameplay-runtime/src/components.rs`:
  `is_enemy_entity_name` es `name == "Enemy"` exacto, y solo bajo
  ese nombre `GameplayComponents::from_components` /
  `insert_missing_gameplay_markers` siembran `EnemyDirection`.
  La query de patrulla exige `EnemyDirection`, pero el contacto
  de derrota (`match_state.rs`) consulta solo el componente
  `EnemyPatrol`: una criatura con otro nombre y
  `game.EnemyPatrol` mataría al tocarla pero **no se movería
  nunca**. Es la misma familia que forest D6 (identidad por
  nombre), extendida a la dirección de patrulla.
- **Workaround del Lab:** las dos instancias de criatura se
  llaman ambas `Enemy` (ids `creature_a`/`creature_b`, mismo
  componente, parámetros distintos). El test
  `lab_both_creature_instances_patrol` aserta que ambas viajan
  (x: −300→−260 y −120→−60 en 10 ticks idle).
- **Coste del workaround:** `snapshot_scene` indexa por `Name`
  en un `BTreeMap`, así que las dos criaturas colapsan a una
  clave `Enemy` en el snapshot de presentación (residuo ya
  declarado en forest D6). No afecta a score/win/lose/restart;
  sí a cualquier consumidor que lea posiciones por nombre.
- **Severidad:** MEDIA-ALTA (un autor que nombre a su criatura
  `CriaturaB` obtiene un enemigo inmóvil sin diagnóstico).

## CL2 — Sin gravedad ni suelo: el «salto» es un carril aéreo (hereda D1/CD1)

- Hereda forest D1 (`gameplay-runtime/src/jump.rs`: impulso
  `jump_force * 0.1` en flanco de subida, sin gravedad ni
  ground-check). Tras saltar, el explorador nunca baja:
  pickups, hazard y meta van a dos alturas (y=0 / y=40) y el
  orden de salto importa en cada guion.
- **Severidad:** ALTA (de producto; ya registrada como D1).

## CL3 — Plataformas decorativas y sin capa de tiles (hereda residuo D3/CD2/CD3)

- `Ground`/`Platform*` son sprites sin AABB (residuo de forest
  D3, ya registrado): no hay apoyo, bloqueo ni empuje. Este Lab
  tampoco siembra capa de tiles (forest D4: `runtime.launch`
  descarta layers y no hay op pública de crear capas): el
  terreno jugable son entidades.
- **Severidad:** MEDIA (residuo ya registrado).

## CL4 — Behaviours del Gameplay Lab no alcanzables desde escena (nuevo)

- **Evidencia:** `grep` vacío de `MovingPlatform|LabRule|Door|
  ResourcePickup|Projectile` en
  `crates/examples-bevy-harness/src/loader.rs` y
  `crates/editor-bevy/src/bsn_ir.rs`; `GameplayComponents::
  from_components` solo resuelve `game.PlayerController`,
  `game.EnemyPatrol` y marcadores por nombre. Los behaviours de
  `crates/gameplay-runtime/src/lab.rs` (plataforma móvil con
  rider-carry, puertas/recursos, reglas, proyectiles) corren en
  el runtime compartido y en la preview, pero **ningún `type_id`
  de escena los instancia** en el loader headless ni en la
  exportación BSN.
- **Workaround del Lab:** el «mecanismo» jugable se compone con
  las primitivas alcanzables (gate de score + hazard + patrulla
  de criatura); el tercer facet «mecanismo» como pieza de rig es
  la plantilla mechanical (ver README), no un behaviour Lab.
- **Severidad:** MEDIA (superficie declarada vs alcanzable).

## CL5 — Sin op pública para ejecutar/publicar generadores ni aplicar el blueprint vestido a una escena (nuevo)

- **Evidencia:** `grep` vacío de `execute_candidate` /
  `execute_and_publish` en `crates/editor-application/src/bin/`
  y en `scene_cli.rs`: la superficie CLI/SDK ofrece
  `generator-install/list/describe/uninstall` (descubrimiento),
  pero **ejecutar un candidato y publicarlo como derivado solo
  existe como API Rust del registro** (`editor-application::
  extension::generator`). Tampoco hay op que materialice el
  candidato `gen.character.biped`/`gen.character.creature`
  (RigStudioState con capas de apariencia, TASK-241) en una
  escena: la vía CLI equivalente, `rig-create --slug`, crea la
  plantilla desnuda (TASK-238), no el blueprint vestido.
- **Workaround del Lab:** `build_lab.py` equipa la escena jugable
  con `rig-create` (plantilla biped + instancias); el testigo de
  blueprints/derivados (TASK-241) se ejecuta en el test focal
  vía el registro C09 (`execute_candidate` +
  `execute_and_publish` → derivados `lab-explorer-42`,
  `lab-creature-42`, `lab-mechanism-42`) y el modelo. La fusión
  «blueprint vestido → entidad jugable de la escena» no tiene
  vía pública hoy.
- **Severidad:** MEDIA-ALTA (la composición documentada en
  TASK-241 no es consumible desde un script SDK/CLI).

## CL6 — Un `RigStudioState` por documento; sin op de componer definiciones (nuevo)

- **Evidencia:** el estado vive en una sola clave de extensión
  del documento (`rig_studio.rs`: `RIG_STUDIO_KEY`) y
  `rig-create` **reemplaza** el estado (`RigService::
  create_from_template` construye uno nuevo). El comando
  `SetRigStudioState` del procesador Bevy sí permite commitar
  cualquier estado (lo usa el testigo TASK-241 y el test focal
  de este Lab), pero no existe op SDK/CLI para registrar una
  segunda definición (criatura) junto a la del explorador ni
  para fusionar estados.
- **Workaround del Lab:** explorador = rig de la escena jugable
  (build por SDK); criatura y mecanismo = estados candidatos
  derivados y spawneados en runtime Bevy por el test focal
  (tres spawns separados, patrón TASK-241). Composición a nivel
  de runtime demostrada; composición en un único documento,
  no alcanzable por superficie pública.
- **Severidad:** MEDIA.

## CL7 — Doctor: 17 advisories `naming_style` sobre la plantilla biped (nuevo, TASK-242 ejercitado)

- **Evidencia:** `doctor check --document` sobre el documento
  del Lab reabierto (test focal, adaptador 2): exit 0,
  `measured_count=0` (sin hallazgos bloqueantes) y
  `judgment_count=17` — uno por hueso de la plantilla biped,
  todos `category=naming_style`, `severity=advisory`,
  `method=field_scan` («bone name 'Chest' inspected against
  declared snake_case style»): los display names de la
  plantilla (`UpperArm`, `Forearm`…) chocan siempre con el
  estilo declarado por el Doctor.
- **Workaround:** ninguno en el Lab (no se renombran huesos);
  el test fija el conteo exacto como pin observado. Si el
  estilo es contrato, la plantilla lo viola por construcción;
  si no lo es, el juicio es ruido permanente en todo proyecto
  con rig de plantilla.
- **Severidad:** BAJA (advisory; no bloquea, pero ensucia toda
  revisión Doctor de un proyecto con rig).

## CL8 — OpenSandbox, GUI de navegador, wasm32 y píxel GPU: NOT_RUN declarado

- En esta sesión (TASK-245) **no se ejecutó** ningún servidor
  OpenSandbox, ni la GUI de navegador, ni build wasm32, ni
  render por píxeles: quedan NOT_RUN con el procedimiento
  reproducible (`docs/code-mode-opensandbox.md` para el
  sandbox; programa versionado `opensandbox_program.js`). No se
  hereda como PASS ninguna corrida previa.
- Probado en su lugar (sustituto nativo, no paridad GUI): la
  sesión persistente SDK autora desde vacío → WIN →
  reinicio de servidor → `open` (misma sesión que usa la GUI)
  con entidades + rig intactos (definición única, 2 instancias,
  variante poseada divergente) → relaunch con snapshot inicial
  idéntico; y los personajes son spawneados en Bevy real desde
  sus blueprints con FK/deformación coincidentes con el modelo
  puro (test focal, adaptador 4). Editabilidad del explorador
  en GUI = ops de la sesión nativa (`component-set-field`,
  `rig-set-instance-bone-rotation`); la apertura visual en
  navegador sigue NOT_RUN.
- Nota heredada forest D5/CD5: la preview registra el sistema
  de outcome pero sin totales por escena ni HUD; sin cámara.
- **Severidad:** n/a (entorno/decisión de alcance); el hueco
  GUI-visual queda para una corrida con frontend construido.

## CL9 — Export BSN por entidad; sin ejecutable autónomo (hereda D8/CD4)

- `bsn_ir_from_scene_asset` toma la primera entidad: la escena
  exporta un `spawn_*` por entidad (9 en `export/*.bsn`, sin
  `main`/`App`). La exportación se ejecuta compuesta por el
  harness/adaptador del test focal (WIN reproducido), no como
  binario standalone.
- **Severidad:** MEDIA (ya registrada como D8/CD4).

## CL10 — El pickup se cobra un tick después del solape (hereda CD6)

- Observable: el explorador solapa el pickup en el tick T
  (posición pre-movimiento del sistema de pickup) y el `score`
  sube en T+1. Todo guion analítico cuenta el tick de cobro.
- **Severidad:** BAJA (observabilidad; comportamiento heredado).
