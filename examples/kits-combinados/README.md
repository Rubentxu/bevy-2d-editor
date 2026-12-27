# Kits combinados (TASK-597 · KIT-02 R22)

Dos kits distintos que reutilizan la **misma receta builtin**
(`platformer_jump`, publicada solo por `builtin.logic-recipes`)
combinados en un solo proyecto, con dos instancias jugables y
estado independiente. Patrón Defold del R22: una receta genera
contenido (el generador nativo platformer, TASK-215), un prefab
lo materializa (dos escenas desde la misma receta con semillas
y perfiles distintos); dos instancias comparten receta sin
compartir estado, y mutar una no muta la otra.

Crate consumidor **nuevo y aislado** (workspace propio, sin
miembros añadidos al workspace del editor; mismo contrato
in-process que `examples/rust-consumer`, TASK-620): enlaza por
path `editor-model`, `editor-application` y `gameplay-runtime`
(`default-features = false`, sin Bevy en el grafo). Sin Node,
sin proceso hijo, sin render y sin motor paralelo: la física
por tick es el `platform_step` compartido que ejecutan el
preview, `play-scene` y `play-window`.

## Layout

- `kits/kit-uno/kit.json` — `kit.combinados.uno` v1.0.0:
  reutiliza `platformer_jump` + `proximity_trigger`.
- `kits/kit-dos/kit.json` — `kit.combinados.dos` v1.2.0:
  reutiliza `platformer_jump` + `coin_collision`.
  Funciones, assets (rutas lógicas) e ids distintos: lo único
  compartido es el consumo de la receta builtin.
- `gallery/combinados-dos.gallery.json` — vista de galería
  sobre kit-dos con una dependencia extra ininstalable
  (`kit.fantasma`) para probar el informe de dependencias
  ausentes (AC2). Esta carpeta es la raíz de galería.
- `src/lib.rs` — escenario completo por AC (ver mapa abajo).
- `src/bin/kits-combinados.rs` — CLI fino que imprime `RESULT`.
- `tests/combinacion.rs` — tests focales in-process.
- `proyecto-generado/` — proyecto producido por el binario
  (escenas y manifiesto instalado final); regenerable.

## Uso

```sh
cargo test --manifest-path examples/kits-combinados/Cargo.toml

bld rust cargo run --manifest-path examples/kits-combinados/Cargo.toml -- \
  --project-dir examples/kits-combinados/proyecto-generado
```

Salida `RESULT` (ejecución registrada):

```text
RESULT ac1_compatibles=ok kits=kit.combinados.dos,kit.combinados.uno receta_compartida=platformer_jump
RESULT ac1_incompatible=ok conflicto="AssetPath combinados/uno/hero shared by [\"kit.combinados.clash\", \"kit.combinados.uno\"]" sin_escritura=true
RESULT instancia_a escena=scenes/instancia-a.scene.json id=combinados-a entidades=6 velocity=650.0 apex=145.50 pasos_aire=44 aterriza=true y_final=-132.00
RESULT instancia_b escena=scenes/instancia-b.scene.json id=combinados-b entidades=6 velocity=900.0 apex=281.83 pasos_aire=71 aterriza=true y_final=-148.00
RESULT independencia=ok mutada_a_velocity=1100.0 apex_a_tras_mutar=423.00 b_bytes_intactos=true b_apex_intacto=true
RESULT ac2_historico=ok version=0.9.0
RESULT ac2_galeria_sin_deps=bloqueada faltante="dependency 'kit.fantasma' is not installed or available (>= 1.0.0)" sin_escritura=true
RESULT ac3_retiro=ok escena_a_intacta_tras_retirar_uno=true kits_finales=kit.combinados.dos
RESULT ac3_dependiente=protegido rechazo="incompatible kit: kit 'kit.combinados.dos' cannot be uninstalled: installed kit(s) kit.combinados.tres depend on it"
OK combinados: una receta builtin, dos kits, dos instancias que saltan y aterrizan con estado independiente
```

## Mapa AC → evidencia

| AC (ficha TASK-597) | Evidencia |
| --- | --- |
| #1 Dos importaciones compatibles resuelven una misma receta; definiciones incompatibles explican el conflicto sin escrituras parciales | `install_kit_checked` instala uno y dos compartiendo `platformer_jump` (consumo builtin ≠ publicación: ver cambio en `design_lens::find_kit_conflicts` + `BUILTIN_RECIPE_NAMES`); el kit clash que reclama `combinados/uno/hero` devuelve `ComposeError::Conflicts` tipado y el snapshot de kits instalados queda byte-idéntico. Ambas instancias saltan y aterrizan por tick (traza `platform_step` y `play-scene` abajo); mutar la velocidad de salto de A (650→1100) sube su ápice (145.5→423.0) sin tocar los bytes, la revisión ni el ápice de B. |
| #2 Versiones históricas se siguen leyendo; galería sin dependencias informa de lo que falta | Kit histórico v0.9.0 instalado y releído desde el store vía `read_installed_kits`. `gallery_preview` sobre `gallery.combinados-dos` (raíz = esta carpeta) bloquea nombrando `kit.fantasma (>= 1.0.0)` y no escribe nada. |
| #3 Retirar un kit mantiene dependencias de otros consumidores y respeta cambios manuales | Edición manual en la escena A (`translation.x` del héroe) intacta tras desinstalar `kit.combinados.uno` (bytes idénticos; la escena sigue abriendo y jugando); kit-dos sigue instalado porque su dependencia es la receta builtin, no el kit retirado. Con un dependiente vivo (`kit.combinados.tres` → dos), la retirada se rechaza nombrándolo y no se borra nada. |

## Juego en el runner real (`play-scene --trace`)

El primer tick `.` asienta al actor (el lanzamiento exige
suelo); después `J` despega. Salida registrada (120 ticks,
exit 2 = sigue jugando, la escena no declara victoria):

```sh
bld rust cargo build -p editor-bevy --bin play-scene
INPUTS=".,J" + 118 ",."
play-scene --scene proyecto-generado/scenes/instancia-a.scene.json --inputs "$INPUTS" --trace
# tick=2 player=(5,-122.16667) ... tick=10 player=(5,188.50017) (ápice, velocity 1100 mutado)
# tick=120 player=(5,-224) RESULT outcome=playing ... (aterrizó en el suelo)
play-scene --scene proyecto-generado/scenes/instancia-b.scene.json --inputs "$INPUTS" --trace
# tick=2 player=(0,-142.16666) ... ápice player=(0,57.000156) (velocity 900 intacto)
# tick=120 player=(0,-148) RESULT outcome=playing ... (aterrizó en platform_0 one-way)
```

La A de `proyecto-generado/` lleva la mutación aplicada
(1100 u/s): su ápice tickeado (188.5 desde -224) frente al de
B intacta (57.0 desde -224) es la independencia jugada en el
runner, además de la igualdad de bytes de B en el test.

## Cambios mínimos fuera de esta carpeta (declarados)

- `crates/editor-application/src/extension.rs`: constante
  `BUILTIN_RECIPE_NAMES` (las cuatro recetas que publica
  `builtin.logic-recipes`).
- `crates/editor-application/src/design_lens.rs`:
  `find_kit_conflicts` ya no marca conflicto cuando dos kits
  *consumen* el mismo nombre builtin (separación consumo vs
  publicación, TASK-597); una receta no-builtin declarada por
  dos kits sigue siendo conflicto tipado sin escrituras.
- `crates/editor-application/src/extension/kit.rs`:
  `uninstall_kit` rechaza retirar un kit con dependientes
  instalados (error tipado que los nombra, sin borrar nada).

Sin cambios en `editor-bevy`, `gameplay-runtime`, frontend ni
en el generador platformer (consumido tal cual vía
`build_fragment`).

## Tests

```sh
cargo test --manifest-path examples/kits-combinados/Cargo.toml
# combinacion_completa_task597, clash_install_writes_nothing

bld rust cargo test -p editor-application --test design_lens --test gallery
bld rust cargo test -p editor-application --lib kit
```
