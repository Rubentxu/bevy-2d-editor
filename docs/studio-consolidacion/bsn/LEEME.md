# Ensayo local de autoría con agentes y Bevy BSN

Leer primero [Studio-Agent-First-BSN.md](Studio-Agent-First-BSN.md). Este complemento de Consolidación 02 incluye un ejemplo Rust compilado y probado, su fuente, un recibo real y el resumen de las pruebas. No sustituye el importador, los prototipos ni el instalador.

## Repetir en Linux

Usar un checkout de desarrollo de Rubentxu/bevy-2d-editor con las dependencias nativas de Bevy y el toolchain del proyecto. La referencia ejecutada es 0038a7e02a662ac18aa5bec0ba1ef9124fc5ec0b, rama local del parche incluido en Consolidación 02. La versión de Bevy comprobada es 0.20.1. No hace falta instalar un servidor. Desde la raíz de una copia de trabajo aislada y con la ruta absoluta de la carpeta de este paquete definida en KIT, ejecutar en Bash.

```bash
set -eu
dest=crates/examples-bevy-harness/examples/studio_bsn.rs
test ! -e "$dest"
mkdir -p "$(dirname "$dest")"
cp "$KIT/studio_bsn.rs" "$dest"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo build --locked -p editor-bevy --bin editor-scene-cli
cargo build --locked -p editor-bevy -p examples-bevy-harness --example studio_bsn
"$CARGO_TARGET_DIR/debug/examples/studio_bsn" "$CARGO_TARGET_DIR/debug/editor-scene-cli"
```

El ejercicio requiere una CLI local de confianza. Crea un proyecto temporal nuevo. Si el directorio ya existe aborta sin reutilizarlo. Al finalizar elimina solo la carpeta de ensayo creada en esa ejecución. No edita el proyecto del usuario. La salida solo se emite tras comprobar los invariantes. En esta máquina dos ejecuciones produjeron recibos idénticos. En otra revisión pueden variar el catálogo y el hash de estado.

Para repetir la comprobación de los contratos existentes, ejecutar desde el repositorio.

```bash
cargo test --locked -p editor-bevy -p examples-bevy-harness \
  --test bsn_codegen_canonical_sample --test bsn_roundtrip_corpus --test bsn_ready \
  --test rig_ik --test rig_slots --test rig_runtime -- --include-ignored
```

Se usaron dependencias locales con Cargo offline. Para el resumen se tomaron los resultados BSN de Cargo y los tres ejecutables de prueba de rig lanzados directamente. El resumen cuenta cada prueba una vez. La compilación emitió advertencias en el código existente. No se ejecutó el conjunto entero del repositorio. El artefacto se entrega como código fuente para integrarlo en el arnés de prueba. No se distribuye el ejecutable de desarrollo.

## Interpretar el recibo

- first contiene el resultado del objetivo inicialmente inalcanzable. La operación sí guardó una pose aproximada en la copia desechable.
- stale y stale_unchanged validan el rechazo de la escritura con revisión antigua y la conservación del archivo.
- retry corresponde a otro objetivo alcanzable del ensayo. La prueba comprueba la revisión devuelta y la persistida mediante rig-get.
- bsn refleja dos raíces, dos hijos, procedencia de la instancia y parche de un campo. Se usa una plantilla Rust tipada directamente, sin convertir un archivo de escena de Studio a Rust.
- render permanece NOT_RUN. Los cuatro Ready no acreditan equivalencia visual ni deformación de las piezas de Stanley.
