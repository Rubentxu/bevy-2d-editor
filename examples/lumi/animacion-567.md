# TASK-567 [LUMI-13, draft] — Molino animado y guardián articulado

Objetivo observable (AC1): sobre la escena GUI existente de
«El despertar» (`examples/lumi/gui/project`), dos rutas aplicables
para animar, probadas por recorrido, sin motor nuevo:

| Ruta | Molino | Guardián | Veredicto |
|---|---|---|---|
| **A. Rig + bone clips** (`RigStudioState` persistido en `extension_data`, TASK-210/214/237) | Hueso `rotor` con clip Loop 0→2π en 4 s | Instancia biped (template C10) con clip «patrulla»: raíz ping-pong por el carril + muslos/espinillas/brazos oscilando en oposición | **Elegida: completa en Play GUI y headless** |
| B. Raster clips (TASK-556) | Imposible: el atlas no tiene frames de aspas y `advance_animation_clips` (preview_runtime.rs) solo cambia el rect de textura, nunca la rotación (`Query` sin `Transform`) | Débil: la celda `enemigo` es una única pose; alternar con celdas de Lumi («paso») deformaría el personaje | Descartada con evidencia |

Ruta C (componentes nuevos `Spin`/`Oscillate` + jerarquía):
descartada por coste — no existe sistema de spin en el runtime y
el spawner de preview ignora `entity.parent` del documento.
Sería un segundo mecanismo junto a EnemyPatrol para lo que la
ruta A ya resuelve con el sistema rig existente.

## Qué se animó y por qué mecanismo

Todo vive en la clave `rig_studio` de la escena GUI
(`examples/lumi/gui/project/scenes/el-despertar.scene.json`),
construida por APIs del modelo en
`crates/editor-bevy/tests/task567_lumi_animation.rs` (payload
intermedio versionado: `examples/lumi/rig-studio-567.json`):

- **Molino** (definición `molino_def`, instancia `molino_inst`):
  esqueleto mínimo `torre` (raíz en la base, x=250 sobre el suelo)
  → `rotor` a +105. Slots Region tintados: torre marrón, 4 aspas
  crema de 56×10 rotadas 0/90/180/270° sobre el pivote y buje.
  Clip «rotor» (Loop, 4000 ms): claves de rotación cada 90°
  (la interpolación es por arco más corto; 0→2π directo no
  giraría). Seamless verificado.
- **Guardián articulado** (template `Biped`, instancia
  `biped_rig_default_instance`): el rest de la raíz se desplaza
  para apoyar los pies en el suelo (y=−170) y centrar el carril
  (x=200). Clip «patrulla» (Loop, 7333 ms = ciclo completo de
  `EnemyPatrol` 60 uds/s ±110):
  - canal de traslación de la raíz: (0 ms, x=90) → (3666.5, x=310)
    → (7333, x=90), lineal = misma velocidad que la patrulla;
  - muslos ±0.55 rad, espinillas ±0.40, brazos ∓0.45 (contra-
    oscilación con la pierna del mismo lado), cabeza ±0.06,
    8 ciclos de marcha por ciclo de patrulla, claves cada
    ~114 ms alrededor del rest de cada hueso.
  - Los slots del template biped son `Point` (spawnean sin mesh:
    invisibles en Play, verificado en captura); se autoraron
    slots `Region` por hueso (cuad a lo largo de +x local del
    hueso, tintes por rol) y se retiró la skinned mesh default.
- **La entidad `Enemy` conserva** `game.EnemyPatrol{speed:60,
  patrol_range:110}` y su nombre-marcador (la derrota por
  contacto en headless/Play no cambia: tests TASK-559 en verde
  sobre esta escena). Su sprite queda con alfa 0 porque el
  guardián visible es la instancia rig; sin esto habría dos
  guardianes (quad rojo patrullando + figura articulada).

## Evidencia

Rust (headless, `bld rust cargo test -p editor-bevy --test task567_lumi_animation`):

```text
test molino_rotor_clip_rotates_full_circle ... ok
test guardian_clip_articulates_and_patrols_the_lane ... ok
test authored_scene_has_rig_and_preserves_gameplay ... ok
test reopen_roundtrip_preserves_rig_state ... ok
test play_advance_rotates_molino_and_moves_guardian ... ok
test result: ok. 5 passed; 0 failed; 1 ignored
```

Play GUI (`frontend/tests/task567-lumi-animation.spec.ts`, puerto
propio 53167, controles visibles; la evidencia de píxel usa
máscaras por tinte autorado —crema aspas, púrpura torso— porque
el encuadre de la preview deriva entre corridas):

```text
TASK567[play1-pixels] {"creamDiffs":[0.70,0.84,0.75,0.09,0.37],"purpleDiffs":[1,1,1,-1,-1],"creamCountMax":78,"purpleCountMax":26,"purpleXs":[963,921.46],"purpleTravel":41.5}
TASK567[after-reopen] {"savedInstIds":["biped_rig_default_instance","molino_inst"],"patrol":{"patrol_range":110,"speed":60},"hasRigStudio":true}
TASK567[play2-pixels] {"creamDiffs2":[0.87,0.83,0.89,0.82,0.81],"purpleDiffs2":[1,1,1,1,1],"purpleTravel2":50}
1 passed (4.0m)
```

Es decir: en Play el rotor gira (difusión de máscara crema por
captura), el guardián articula y traslada (máscara púrpura con
recorrido de centroide), y tras **guardar con la UI de la GUI,
recargar la página y reabrir el proyecto**, el fichero OPFS que
escribió la propia GUI (`scenes/El despertar.scene.json`)
conserva `rig_studio` con ambas instancias y la patrulla, y la
animación sigue corriendo en un segundo Play.

Regeneración del payload (si cambian los builders del test):

```sh
bld rust cargo test -p editor-bevy --test task567_lumi_animation -- --ignored regenerate_task567_rig_payload
python3 -c "
import json
scene_p='examples/lumi/gui/project/scenes/el-despertar.scene.json'
doc=json.load(open(scene_p))
doc['rig_studio']=json.load(open('examples/lumi/rig-studio-567.json'))
for e in doc['entities']:
    if e['name']=='Enemy':
        for c in e['components']:
            if c['type_id']=='editor.Sprite2D':
                c['values']['color']['a']=0.0
open(scene_p,'w').write(json.dumps(doc,indent=2,ensure_ascii=False)+'\n')
"
```

## Huecos exactos (resultado válido de draft)

1. **Sin binding rig↔entidad**: la raíz de cada instancia se
   coloca por stagger del preview (`RIG_INSTANCE_STAGGER_X=220`,
   índice de instancia) más el rest local autorado. Reordenar
   instancias desplaza la colocación. La sincronía
   patrulla↔clip es por construcción (mismo periodo, velocidad
   y fase inicial), sin acople mecánico: `EnemyPatrol` integra
   `dt` con reflexión en bordes y el clip es función del
   playhead; comparten reloj en Play, pero el drift por
   overshoot de reflexión no está acotado formalmente.
2. **Solo copia GUI**: la escena SDK (`examples/lumi/sdk/`)
   queda sin rig (paridad pendiente, misma línea que TASK-559).
   `play-scene`/BSN headless ignoran `rig_studio` (juegan solo
   las entidades `game.*`); la animación rig es superficie
   preview/GUI, con equivalencia headless solo a nivel
   FK/clips puros (tests Rust).
3. **Slots de template invisibles**: `generate_rig_template`
   emite attachments `Point` para el biped; en Play no se ve
   nada del rig. Hueco de producto nombrado (arreglado en esta
   escena autorando slots Region en el builder del test).
4. **Spawn ≠ clip en t=0**: al entrar en Play la instancia se
   posa con su pose autorada (rest, carril centrado) y el clip
   aterriza en el primer avance; hay un salto de pose inicial.
5. **Encuadre de preview inestable** entre corridas (zona de
   TASK-568 cámara): el molino puede quedar fuera de cuadro;
   por eso la evidencia GUI usa máscaras de color y no rects
   de mundo. No verificado: encuadre correcto en ventana real.
6. **GUI Rig Studio multi-instancia NOT_RUN** (declarado en
   TASK-235): el frontend edita la instancia seleccionada; que
   ambas convivan y animen en Play está verificado, editar la
   no-seleccionada desde la GUI, no.
7. **Dibujo figurativo mínimo**: slots Region tintados planos
   (sin arte del atlas en las partes). Es capacidad horizontal
   de animación, no una escena de autor nueva.

## No verificado

- Paridad SDK↔GUI del rig, exportación BSN con rig, y derrota
  visible en Play GUI (TASK-559 ya nombró que la preview no
  muestra superficie de victoria/derrota; aquí tampoco).
- Rendimiento del sync con el payload completo junto a
  TASK-568/otros cambios del árbol (solo tests focalizados).
- Que el primer límite obligue a dividir: el recorrido cabe en
  una entrega porque ambas piezas comparten el mismo mecanismo
  rig/clips ya existente; los huecos 1–3 son capacidad
  horizontal pendiente, no bloqueos de esta escena.
