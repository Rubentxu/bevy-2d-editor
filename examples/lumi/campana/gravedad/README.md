# Campaña Lumi con gravedad — ocho niveles (TASK-590 / PG-15 R16)

Caso nuevo y separado de la campaña histórica de TASK-569 (directorio
padre, fixtures intactos: mismo marcador «no reabrir»). El solver de
TASK-569 solo asciende (impulso legacy sin gravedad); esta campaña
reautoriza los ocho niveles con el perfil de plataformas compartido
de TASK-578 y los juega en el paquete exportado (build TASK-580 +
export TASK-582) sin runner externo: la transición puerta→siguiente
nivel es el `CampaignRunner` in-engine de TASK-583 dentro del propio
player empaquetado.

## Qué hay aquí

| Parte                                           | Ruta                                                                                                     |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| Proyecto construible                            | `project/` (`project.json`, escenas, scripts, `resources/lumi.png`, `schemas/`, catálogo `campana.json`) |
| Generador de escenas (byte-idéntico, `--check`) | `generar.py`                                                                                             |
| Evidencia de la pasada de validación            | `resultados-590.json`                                                                                    |
| Validador (4 rutas + sondas AC3)                | `scripts/validar-campana-590.mjs` (raíz del repo)                                                        |

Controller fijado por nivel (idéntico en los 8, declarado en el
catálogo): `game.PlayerController` {speed 200, jump_force 400} +
`game.PlatformProfile` {gravity 1400, max_fall_speed 900,
jump_velocity 650} + `game.PlatformCollider` {16×16, ancla 0,0} en el
héroe; suelo sólido (top −260, origen de pie −244); plataformas
flotantes one-way (origen de pie = centro_y+28); semillas centradas
en el origen de pie de su superficie; enemigo patrullando el carril
de suelo (y=−244); puerta en el carril de suelo (y=−244).
Subpasos de 1/60 dentro del tick de 0,1 s; arco de salto ≈151 u.

Scripts ganadores (`project/scripts/nivel-N.win.txt`): búsqueda por
haz (beam search) sobre un simulador de tick exacto validado línea a
línea contra la traza del oráculo `play-scene`, y verificados en el
oráculo real antes de commitear. Escenas regenerables con
`python3 generar.py --check`.

## Resultados (pasada registrada en `resultados-590.json`)

Las cuatro rutas ganan los ocho niveles con resultado normalizado
idéntico y trazas sin divergencia (sdk↔replay comparadas tick a
tick; paquete contra sdk por RESULT):

| Nivel   | Seed | sdk (=replay)      | paquete      | Ápex salto |
| ------- | ---- | ------------------ | ------------ | ---------- |
| nivel-1 | 17   | win 3/3 · 37 ticks | win 3/3 · 37 | 10,2       |
| nivel-2 | 23   | win 3/3 · 36       | win 3/3 · 36 | −9,8       |
| nivel-3 | 31   | win 4/4 · 73       | win 4/4 · 73 | 10,2       |
| nivel-4 | 41   | win 3/3 · 36       | win 3/3 · 36 | −99,8      |
| nivel-5 | 53   | win 5/5 · 35       | win 5/5 · 35 | −99,8      |
| nivel-6 | 62   | win 2/2 · 29       | win 2/2 · 29 | −99,8      |
| nivel-7 | 71   | win 2/2 · 35       | win 2/2 · 35 | −99,8      |
| nivel-8 | 83   | win 4/4 · 45       | win 4/4 · 45 | −99,8      |

Cadena in-engine en paquete: 8 RESULT + 7 `CAMPAIGN_ADVANCE` +
`CAMPAIGN_COMPLETE campaign=lumi-gravedad completed=8/8`, progreso
guardado fuera del paquete (`<save>/lumi-gravedad/progreso.json`).
Sondas AC2/AC3 en el player empaquetado: salto observado en traza
(ápex ≫ carril −244); fallo por enemigo `lose_enemy` (exit 1,
tick 28); puerta bloqueada sin todas las semillas: `playing 2/3`
en la puerta (exit 2); reinicio por token `RESTART` con línea de
traza y vuelta al spawn. Mutación de recurso (semilla de nivel-3
fuera de su plataforma): solo nivel-3 diverge (`playing 3/4`);
nivel-1 intacto. Ventana nativa: launcher y campaña `--from
nivel-5` vivos al timeout (exit 124). Cadena Play del preview:
test precompilado `shared_gameplay_preview` PASS (2/2).

Hashes y tiempos por ruta/nivel: ver `resultados-590.json`
(scene/script sha256 por nivel, RESULT y traza por ruta, sha256 de
binarios, BUILD-INFO, tar y player del paquete; duración total de
la pasada ≈66 s, mayor parte build+export y sondas de ventana).

## Reejecutar

```sh
node --check scripts/validar-campana-590.mjs
python3 examples/lumi/campana/gravedad/generar.py --check
bld rust cargo build -p editor-bevy --bin play-scene --bin play-window  # si faltan binarios dev
node scripts/validar-campana-590.mjs            # completo (build+export+ventana)
node scripts/validar-campana-590.mjs --skip-package --out /tmp/ev.json  # solo rutas dev
```

## Escala y pivote de suelo/plataformas (TASK-809)

`editor.Transform2D.scale` multiplica el quad de referencia de
100×100 de un `editor.Sprite2D` solo-color (preview/Play y
`presentation_fixup` del Player). El generador autoriza por tanto
`escala = tamaño_mundo / 100` (suelo 8×0,4 = 800×40 u.; plataformas
`w/100`×0,24) y el pivote del suelo es `Center` sobre
`translation.y = -280`, de modo que la caja visible coincide con la
caja física de `game.PlatformCollider` (suelo `[-400, 400] ×
[-300, -260]`, top −260, origen de pie −244). Antes de TASK-809 el
generador escribía el tamaño mundo directo como escala (el suelo se
renderizaba 80.000×4.000 y cubría el visor) y el suelo usaba
`BottomCenter`, desplazando la caja visible respecto al collider. Los
colliders, las trayectorias y los ticks de contacto no cambian.

Migración reversible de escenas pre-TASK-809 (sobre una copia; las
fixtures históricas de `../scenes` no se tocan):

```sh
python3 examples/lumi/campana/gravedad/generar.py --migrate-scale <dir>
python3 examples/lumi/campana/gravedad/generar.py --restore-scale <dir>
```

`--migrate-scale` reescribe en sitio los `*.scene.json` de `<dir>`:
para cada entidad con `game.PlatformCollider` y sprite solo-color,
escala = `2 × half / 100` y ancla `Center` (mismo translation; los
colliders no se tocan). `--restore-scale` recupera la autoría previa
a TASK-809 byte a byte: escala = `2 × half` en unidades mundo y ancla
`BottomCenter` para `ground` (`Center` en plataformas). Comprobado:
migrar las escenas de `HEAD` produce los ficheros actuales idénticos
byte a byte y restaurar reproduce `HEAD` idéntico byte a byte.

## Límites declarados (no ocultos)

- **Play/preview GUI por una persona: NOT_RUN** con equivalente
  automatizado declarado: entradas por tick sobre los mismos
  sistemas compartidos (rutas sdk/replay/paquete) + sonda de
  ventana nativa viva + test de la cadena Play del preview en
  binario precompilado. La paridad tick a tick ventana↔headless
  quedó fijada en TASK-578.
- **Plantilla del paquete**: el release `play-window` en
  `target/release/` era anterior a TASK-583 (su `--help` no
  anunciaba `--campaign`; la reconstrucción con `bld` no refrescó
  ese artefacto en esta máquina). El validador elige la primera
  plantilla (release→debug) cuyo `--help` responde `--campaign`
  y registra ruta+sha256: en la pasada registrada fue
  `target/debug/play-window`. Mismo binario para dev y paquete.
- **Scripts en el paquete**: el plan de build embarca escenas,
  recursos, esquemas, manifiesto y catálogo (`campana.json` es
  input del plan), pero no los `scripts/*.txt`. El validador los
  copia a `data/scripts/` de la copia extraída verificando hash
  contra el repo (registrado en la evidencia) antes de correr la
  cadena y los replays. El launcher siempre abre la escena inicial
  (`nivel-1`); la campaña completa se juega con el player del
  paquete vía `--campaign`.
- **Audio**: esta campaña no embarca WAVs; la presentación/textura
  `lumi.png` sí viaja (`resources/`). El cableado evento→cue de
  TASK-583/584 no se ejercita aquí (sin assets de audio declarados
  en escena no hay cues que resolver; no es objeto de TASK-590).
- Ajustes de geometría con motivo (detalle en `campana.json` →
  `adjustments`): nivel-2 última plataforma acortada (la caída
  sobrevolaba la ventana de la puerta); nivel-5 tercera plataforma
  eliminada y semillas de suelo recolocadas (interceptaba la
  caída y dejaba una semilla fuera de la ventana de aterrizaje).
  Ningún nivel quedó inganable: no se tocaron expectativas de
  TASK-555/578.

## Verificación del paquete tras editar un recurso (TASK-792)

Pasada nueva y separada de la de arriba: edita un recurso de
nivel-1 (`pickup_1.editor.Transform2D.translation.x` −180 → −172,
sigue ganable con el script commiteado) por dos rutas sobre
copias equivalentes y verifica los ocho niveles en el paquete
Linux construido desde la copia editada, extraído en una ruta
nueva sin editor. El dominio del veredicto es Rust
(`crates/gameplay-runtime/src/package_verification.rs`, binario
`package-verification`); el arnés es el adaptador que ejecuta el
paquete (`scripts/validar-campana-792.mjs`) y la evidencia legible
por agente queda en `resultados-792.json`.

```sh
# GUI (Playwright): Inspector + Ctrl+S + export de backup
cd frontend && npx playwright test tests/task792-gravedad-edit.spec.ts --config=playwright.task792.config.ts --reporter=line
# Paquete (build+export+extracción+runs+restore+fallo deliberado)
node scripts/validar-campana-792.mjs        # evidencia en resultados-792.json
node scripts/validar-campana-792.mjs --skip-package   # solo rutas dev, sin paquete
```

Resultado de la pasada registrada: edición agente por
`editor-scene-cli component-set-field` con guardián de revisión
(56b298b3… → 18c42d17…); edición GUI equivalente (snapshot de
carga idéntico; semánticamente idéntico salvo los defaults
`material_*` de Sprite2D que el guardado GUI materializa); la
revisión editada está en el paquete (`data/scenes/nivel-1` sha =
18c42d17…); los 8 scripts de victoria viajan en el paquete.
En el player extraído: victoria observada 8/8 (traza consumida),
salto, aterrizajes en plataforma (nivel-7 ausente por diseño),
contactos de coleccionables completos, derrota por enemigo 8/8
(sonda: caminar a la derecha), reinicio con restauración de
posición 8/8, cadena in-engine 8 RESULT + 7 `CAMPAIGN_ADVANCE` +
`CAMPAIGN_COMPLETE 8/8`, y restauración tras reiniciar el proceso
(nuevo proceso `--from nivel-5` sobre el mismo guardado:
checkpoint de campaña y checkpoint de nivel-5 idénticos por
identidad vía el comparador Rust; las completaciones 1–4 se
conservan sin rejugarlas). Fallo deliberado ejecutado (nivel-3
con `pickup_1` fuera de su plataforma → `playing 3/4`): el
evaluador Rust declara el global `fail` aunque la cadena intacta
registró victoria local en ese mismo nivel.

Conteos del informe Rust (8 niveles × 14 aspectos = 112):
`pass=71 fail=0 not_run=24 absent=17`, veredicto global
`partial` (exit 1, nunca un PASS fingido). Ausencias por nivel:
animación y sonido `absent` en los 8 (ninguna escena autora
componentes/activos de ese tipo; la escucha real es TASK-640,
aparte); plataformas `absent` solo en nivel-7. `not_run` en los
8: cámara, HUD renderizado y pausa — la ruta empaquetada
headless no los publica y la interacción de ventana pertenece a
la prueba humana de TASK-638, que permanece separada y no se
suplanta. Límites: el guardado GUI de Ctrl+S crea un fichero de
escena nuevo con el nombre visible («El despertar
(gravedad).scene.json») en vez de sobrescribir
`scenes/nivel-1.scene.json`; la equivalencia se acredita sobre
ese documento exportado y el paquete se construye desde la
copia agente (misma identidad de carga). El comparador de
primera divergencia tick a tick entre perfiles es dominio de
TASK-789 (se integra antes que esta pasada); aquí el contraste
es por aspecto/nivel sobre el paquete, sin duplicarlo.
