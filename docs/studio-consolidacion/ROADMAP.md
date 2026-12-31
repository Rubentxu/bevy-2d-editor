# Consolidación de Studio por recorridos de autoría

La etapa seleccionada abarca **cuatro espacios**. El resultado que permite evaluarlos es editar una pieza, verla actuar en una sala, deshacer la edición y ejecutar una copia distribuida sin servicios auxiliares. La [decisión técnica](DECISION.md) explica el encaje en el repositorio. Este mapa orienta la adopción. Los estados, responsables y evidencias se mantienen exclusivamente en Backlog.md.

## Punto de partida común

El parche de `feat/native-studio` corresponde a `0038a7e02a662ac18aa5bec0ba1ef9124fc5ec0b` sobre `89acb0a5de1288869aff74fae483a953703314f7`. El [avance observado de main](https://github.com/Rubentxu/bevy-2d-editor/compare/89acb0a5de1288869aff74fae483a953703314f7...54024fa4d16fd214a09ae8c0200d7bc8df716da9) comprende seis commits hasta `54024fa4d16fd214a09ae8c0200d7bc8df716da9`. Actualizar la comparación al integrar. Conservar los cambios de ambos lados en una revisión candidata y volver a caracterizar el resultado. Una aplicación limpia del parche solo comprueba compatibilidad textual.

En concreto, TASK-798 ya figura cerrada en ese remoto aunque aparezca pendiente en la base local. Revisar [la operación Rust](https://github.com/Rubentxu/bevy-2d-editor/blob/54024fa4d16fd214a09ae8c0200d7bc8df716da9/crates/editor-application/src/scene_cli/atlas_sprite.rs), [su prueba](https://github.com/Rubentxu/bevy-2d-editor/blob/54024fa4d16fd214a09ae8c0200d7bc8df716da9/crates/editor-application/tests/sprite_compose_export.rs), los catálogos y TASK-799 antes de abrir trabajo. La necesidad nueva es conectar esas operaciones a la sesión nativa y verificar el resultado jugable.

Preparar copias recuperables de Islas de Bronce y LUMI. Identificar proyecto raíz, escena activa, recursos y grafos realmente enlazados. Las subcarpetas de LUMI no equivalen automáticamente a proyectos completos. Guardar inventario inicial y elegir un actor por ID. Comparar una copia intacta y otra con una alteración conocida. Mantener el formato, los identificadores públicos y los comandos que consumen los proyectos existentes.

## Etapa seleccionada

| Espacio y resultado | Reutilizar | Demostración en la aplicación nativa y contraejemplo |
|---|---|---|
| **E1 · Escena**. Crear o abrir una sala y conservar el contexto | TASK-575, 758, 759 y 783. `play-window/{studio,studio_ui,room_camera,export}.rs`, servicios de sesión y proyecto | Desde una carpeta vacía, crear sala, importar PNG, colocar suelo y colisión, guardar, reabrir, jugar, detener y distribuir. Leer el movimiento desde Rust y deshacer una vez. Un escritor con revisión anterior no sobrescribe la edición. Volver de otro espacio conserva selección y cámara. |
| **E2 · Sprite y Atlas**. Una fuente y sus derivados en el mismo espacio | TASK-763–766, 798 y 799. `SpriteStudioPanel.tsx`, `AtlasStudioPanel.tsx`, `crates/editor-application/src/{reimport,scene_cli/atlas_sprite}.rs`, `sprite.compose_export` y `atlas.pack` | Editar el segundo de dos fotogramas, ajustar pivote, regenerar, comparar píxeles decodificados y volver al original. Una pieza que cambie de tamaño conserva referencias, tiempos y marcas. Interrumpir la escritura o usar una fuente caducada mantiene la última versión coherente. |
| **E3 · Animación de clips**. Dar movimiento observable a Stanley | TASK-767 y 795. `Inspector/AnimationClipSection.tsx`, `crates/editor-application/src/scene_cli/animation.rs` y `crates/editor-bevy/src/native_sprite_projection.rs` | Asignar un clip de rejilla a dos actores, cambiar duración, buscar, pausar, cruzar una marca por actor y detener en un solo fotograma. Reabrir y comparar el primer evento con Play y el juego. Un clip corrupto produce un diagnóstico con campo y actor. |
| **E4 · Rigging**. Editar y ejecutar al guardián de LUMI | TASK-218, 237, 758 y 760–762. `RigStudioPanel.tsx`, `crates/editor-model/src/rig_studio.rs`, `RigService` y `crates/editor-bevy/src/rig_runtime.rs` | Seleccionar una mano desde el árbol, editar una clave de rotación y comprobar pose, anclaje y cuerpo al girar y reiniciar. Repetir tras exportar. Un hueso inexistente no muta. Eliminar deliberadamente la extensión del cargador debe hacer fallar la comparación. |

Los paneles citados viven en `frontend/src/components/`. Sirven para recuperar gestos y pruebas. Los controles nativos invocan el dominio Rust. La primera dependencia de E2–E4 es la sesión y el retorno de E1. E3 necesita una fuente direccionable de E2. E4 comparte el transporte temporal de E3, manteniendo separados los fotogramas de sprite y las pistas de huesos. El rig se puede caracterizar sobre LUMI mientras se desarrolla la edición de clips.

**Dos límites relevantes para la prueba.** Las cuatro salas de referencia asignan una imagen de Stanley sin clip. Primero demostrar que se detecta el vínculo ausente y después crearlo explícitamente. Un atlas empaquetado con recortes o páginas irregulares no garantiza compatibilidad con el reproductor de rejilla. Probar una hoja regular y una pieza irregular. Si el destino carece de soporte, identificar la incompatibilidad antes de exportar y conservar el original.

## Evidencia para pasar de un espacio al siguiente

- **Contexto y accesibilidad.** Probar entrada desde menú y teclado, cambio de herramienta con borrador sucio, Escape sobre dos diálogos y vuelta al invocador. Repetir a 1280 × 720 y 1500 × 960, en ancho compacto y con escala real del 200 %. Registrar por separado lector real y comprobación estructural. Cambiar tema, panel o foco no ensucia la escena.
- **Integridad.** Diferenciar ID persistente, revisión de fuente, parámetros de importación, hash de derivado y usos. `AssetServer`, `Assets<T>` y `Handle<T>` resuelven la carga en ejecución. Guardar y abrir en otra ruta debe conservar identidad y campos desconocidos. Simular conflicto entre atlas y clip, comprobar ausencia de escrituras parciales y verificar deshacer tras una regeneración completa.
- **Fidelidad.** Correlacionar ID, revisión, entrada y paso fijo entre edición, Play, ejecución sin ventana y juego. Contrastar documento, estado y regiones de imagen. Incluir una entidad oculta, un cambio de orden en El vivero y un grafo desconectado. [TASK-807](https://github.com/Rubentxu/bevy-2d-editor/blob/54024fa4d16fd214a09ae8c0200d7bc8df716da9/examples/lumi/comparativa-807.md) motiva exigir el primer paso donde cambia el guardián. Cinco escrituras del mismo grafo no demuestran ese efecto.
- **Distribución.** Probar con escena reutilizable, grafo y mundo reales referenciados. Contrastar inventarios, integridad, apertura del editable y ejecución del juego por separado. El ensayo previo del filtro omitió tres controles y un recibo utilizando un ejecutable sustituto. Repetir con el binario real y F9 antes de atribuir el defecto a ambos destinos.
- **Canales.** En `docs/agentic-parity-matrix.md` distinguir GUI web y nativa. Registrar por operación y destino disponibilidad, permiso, persistencia, efecto observado y resultado exportado. Devolver revisión, cambios, primera diferencia y referencias de evidencia. Mantener fuera de la ruta de autoría los transportes opcionales. Un canal no ejercitado queda sin verificar.

## Opciones posteriores condicionadas

Estas opciones recogen capacidades existentes y preguntas abiertas. No se crean tareas por fila ni se alteran las ya abiertas en el tablero. Reconsiderar solo al detectar una necesidad y localizar primero la cobertura vigente.

| Cuándo reconsiderar | Capacidad existente y prueba que justificaría ampliarla |
|---|---|
| Una sala real necesita capas o continuidad entre niveles | Mapa, tiles, terreno y Mundo, TASK-757 y 768–771. Pintar una celda, reabrir, cruzar el enlace y comprobar textura, orden y contacto. Separar jerarquía, profundidad y cámara. Evaluar otro render de tiles solo frente a una limitación medida. |
| El cuerpo del juego no respeta la silueta editada | Física, TASK-772–773 y 800. Contrastar un contorno asimétrico con contactos interiores y exteriores frente a `PlatformCollider`. Evitar dos simulaciones para el mismo cuerpo. |
| El actor exige comportamiento más allá de los clips | Logic Bricks, recetas, esquemas, código y componentes reutilizables, TASK-780–785. Probar remapeo, salto cancelado, un bumerán por lanzamiento, reinicio en vuelo y vuelta a la definición correcta sin perder el cursor. |
| Se necesita comprobar el aspecto o el sonido en ejecución | Iluminación, materiales y audio, TASK-774–776, 801 y 803. Verificar luz sobre material real, Flash y Dissolve al mismo paso y receta de recogida reproducida en dispositivo. Separar generación de WAV y escucha. |
| Una campaña requiere navegación y traducciones | HUD, localización y pantallas, TASK-777–779, 802 y 805. Probar «Raíces», texto largo, pausa, ajustes, foco y mando en el juego independiente. |
| Una divergencia requiere inspección durante Play | TASK-786–790. Pausa, paso fijo y causa del cambio. Aplicar solo el parámetro elegido, deshacer y comprobar que marcador, posición e inventario vuelven al origen. |
| Un proyecto externo requiere las herramientas | Probar `examples/rust-consumer` con un componente propio y una compilación sin autoría. Evaluar portabilidad con un puzle cenital sin gravedad ni reglas específicas de plataformas. |
| Una segunda escena exige parallax o un segundo efecto necesita partículas | Medir desplazamiento relativo de capa sin deriva tras reinicio. Conservar `PickupBurst` y TASK-806. Desactivar el efecto debe mantener contactos y puntuación. Medir GPU antes de incorporar dependencias. |

## Criterio de continuidad y retirada

Conservar la web y sus pruebas hasta que cada recorrido equivalente abra proyectos anteriores, respete los datos ajenos a la edición, complete la tarea y permita volver atrás. Comparar tiempo hasta la primera sala jugable, ayuda necesaria, pasos externos y fallos de reapertura. Diez minutos es una hipótesis de usabilidad pendiente de línea base.

Antes de distribuir, verificar instalación limpia con y sin herramientas externas, actualización, reversión y datos del usuario. Comparar juego independiente, Play y edición con paneles visibles y ocultos en la misma GPU física, controlador, resolución, entradas y perfil optimizado. Separar calentamiento y arranque. Propuesta de medición de tres recorridos de 60 s por modo, con mediana, p95, p99, fotogramas tardíos, CPU, GPU y memoria. A 60 Hz cada fotograma dispone de 16,67 ms. Las muestras previas de CPU en desarrollo no certifican ese presupuesto.

Si una prueba falla, mantener la ruta anterior disponible, localizar el primer dato divergente y corregir el tramo afectado antes de ampliar superficie. La retirada de un contrato público o un cambio de formato exige una decisión específica con evidencia de compatibilidad y recuperación.
