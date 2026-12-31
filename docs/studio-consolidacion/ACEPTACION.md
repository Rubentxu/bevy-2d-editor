# Referencia de aceptación · Studio 2D · 02

[Revisión de Rigging, Animación y Atlas](REVISION-02.md) · [Estudio de los ocho referentes](REFERENTES.md)

**Objetivo de la primera entrega.** Un artista corrige el contacto del pie del personaje, comprueba cuándo suena el paso, ve el resultado en la sala y entrega un juego instalable. Un agente puede reproducir los cambios por identidad sin buscar coordenadas de botones. Otro usuario abre el proyecto, entiende los cambios y puede revertirlos.

Abrir [Escena](prototipos/index.html#escena) · [Sprite y Atlas](prototipos/index.html#arte) · [Animación](prototipos/index.html#animacion) · [Rigging](prototipos/index.html#rig). Para conservar los cambios de ensayo usar las pestañas de una sola ventana. Las capturas son referencias de composición. El HTML representa interacciones con datos locales en memoria y almacenamiento del navegador. Una captura, el fichero de cambios de la maqueta o una prueba de navegador jamás acreditan integración en Bevy.

## Qué se debe preservar

| Contrato | Criterio observable en el producto |
|---|---|
| Orientación | Siempre se reconoce proyecto, herramienta activa, objeto o recurso, cambios sin guardar y acción principal. Un espacio de trabajo ocupa toda la ventana. Al volver se recuperan cámara, zoom, foco y borrador por documento. No abrir una pila de modales. |
| Distribución | En 1440 × 900 y 1280 × 800 a escala 1, mantener navegación arriba, exploración lateral, superficie central, propiedades a la derecha y contexto abajo. Ningún control esencial cortado. Probar también 125 % de escala con paneles plegables y desplazamiento dentro de cada región. |
| Interacción | Selección visible en lista, vista e inspector. Teclado, puntero y entrada numérica coinciden. Cancelar un arrastre restaura el valor previo. Confirmarlo crea una sola operación. Tab y Mayús+Tab alcanzan controles activos, con foco visible. Editar un nombre no mueve al personaje ni dispara Play. |
| Estado | Distinguir vacío, cargando, seleccionado, modificado, conflicto, error y solo lectura. Identificar qué falta, dónde se usa y cómo repararlo. Conservar el trabajo al fallar un guardado. No mostrar éxito antes de recibir confirmación. |
| Fidelidad | Usar la misma transformación para el picking y la representación. Mantener nítida la textura a escala entera. Al girar el personaje, ni pivote ni puntos de sujeción cambian de identidad anatómica. El zoom de autoría nunca se exporta. |
| Semántica | Separar previsualización local, simulación F5 y ejecución del juego exportado. No asignar F9 a dos acciones. Migrar explícitamente el atajo de pantalla completa al adoptar F9 para exportar. Mostrar la asignación efectiva y mantener acceso por menú. |

La propuesta conserva las regiones de ADR-0021 pero permite cambiar el contenido izquierdo según la herramienta. Si se mueve el árbol desde la derecha o se reemplaza un menú con pestañas, documentar esa variación antes de consolidar el layout. Conservar acceso a recursos, teclado, colapso de paneles y preferencias antiguas. Los controles que faltan en una maqueta siguen sujetos al contrato. La comparación visual no exige copiar un navegador píxel a píxel.

## Cuatro recorridos de aceptación en Bevy

Usar una copia de Islas de Bronce. Las coordenadas de escena son del documento, las de articulaciones son locales al fotograma. Acordar y comprobar origen, signo Y y escala en cada conversión. Guardar evidencia antes, después y tras reabrir. **Todos los siguientes recorridos nativos quedan por ejecutar en la integración.**

### E1 · Escena y sesión

1. Abrir la sala del muelle. Comprobar seis entidades y seleccionar `player` en la lista y sobre la imagen. Se parte de (−270, −116). Mover X a −254 dejando Y intacta. Deshacer y rehacer. Guardar y abrir en otra sesión.
2. Cambiar a otra herramienta y volver. El jugador, la selección y la cámara siguen donde estaban. Ejecutar F5 y Stop. El movimiento de la partida no debe sobrescribir el documento. Volver a Play con las mismas entradas produce los mismos primeros pasos.
3. Intentar escribir desde un agente sobre la revisión anterior. Debe devolver conflicto identificable y conservar el cambio del artista. Comprobar también que una operación sobre un recurso independiente no se pierde.

### E2 · Sprite y Atlas

1. Abrir la fuente del personaje desde su uso. Localizar la primera celda de Correr (índice 24, base cero). Editar un píxel en una capa de prueba y desplazar dos píxeles el pivote horizontal de esa celda. Ver la diferencia en E3 y en la vista previa de E1.
2. Reempaquetar cambiando la posición física de la celda. El fotograma debe seguir enlazado por identidad. Comparar origen, transparencia, duración y marcadores. Deshacer el empaquetado como unidad sin perder la edición anterior.
3. Renombrar la fuente y reimportar. Intentar borrarla con usos activos y provocar un recorte fuera de límites. Deben aparecer los usos y la reparación posible. Conservar fuente y último derivado válido.

### E3 · Animación

1. Correr tiene 12 fotogramas de tres ticks en bucle y evento `paso` en el primero. Revisar a velocidad normal y paso a paso. Comprobar índices relativos 0, 1, 11 y 0 en los ticks 0, 3, 35 y 36. Acreditar el primer evento una vez por cruce (tick 36, nunca al cargar el tick 0), sin duplicados al pausar ni efectos de juego al arrastrar el cursor.
2. Crear un marcador diferenciado en el segundo fotograma, modificar la duración y volver a E1. Validar en Play y en el juego la secuencia completa resultante. No confundir la imagen estática de la entidad con la vinculación efectiva del clip.
3. Referenciar una celda inexistente. Indicar clip e índice, conservar la edición y bloquear la exportación afectada. Un clip vacío silencioso invalida la entrega.

### E4 · Rigging

1. En el primer fotograma de Correr identificar pelvis (−1, −26), muñeca derecha (−17, −38) e izquierda (29, −32). Mover solo el extremo derecho dos unidades y comprobar que el izquierdo se conserva. Verificar distinción entre lado anatómico y orientación de pantalla.
2. Verificar el resultado con una instancia articulada real, jerarquía, transformación local, pose de reposo y clave. En LUMI comprobar que la piel del guardián sigue al cuerpo al girar y reiniciar. Una articulación dibujada encima de un PNG no comprueba deformación ni cinemática.
3. Introducir un ciclo de parentesco o una referencia huérfana. Exigir diagnóstico antes de aplicar. Volver a E3 en el mismo instante, sin convertir claves de hueso en fotogramas de atlas.

## Protocolo para aceptar o rechazar un cambio

- **Diseño.** Abrir la ruta y la captura de la misma resolución. Capturar el binario con el mismo documento, selección, instante y escala. Adjuntar ambas imágenes y un recorte de la zona cambiada. Revisar navegación, superficie de edición, inspector, zona inferior y estado por separado. Falla si hay texto inaccesible, superposición, acción sin respuesta, pérdida de selección o de contexto. Una diferencia de suavizado tipográfico aislada no bloquea. Para variar la propuesta, incluir motivo, comparación de uso, revisión del diseño y actualización expresa de la referencia. No actualizar capturas para ocultar regresiones.
- **Función.** Ejecutar el caso desde la GUI nativa y, cuando proceda, desde el SDK Rust y sus clientes declarados. Comparar por ID semántico, revisión, valores y derivaciones. Reservar un gesto de interfaz a la GUI. Informar como no compatible una capacidad ausente en un canal. Usar descubrimiento por operación, paginar usos y pedir imágenes solo en caso de discrepancia.
- **Juego.** Fijar versión, escena, semilla, entrada por tick, cámara y perfil. Comparar en Play y juego independiente el primer paso y los límites de cada cambio mediante posición, estado, textura, marcador y contacto. En edición comparar la composición de la escena al instante inicial, aislando gizmos. Para el muelle existe una comprobación acotada en scripts/check-native-parity.sh del parche, a 960 × 640 y máscara de Stop. No ampliar la máscara a la escena. Repetir con cuadro incorrecto y con el fondo ausente para comprobar que la prueba detecta ambos errores.
- **Instalación.** En Linux limpio abrir desde lanzador, crear proyecto en una ruta con espacios y caracteres acentuados, guardar, actualizar y revertir. Ejecutar el juego en otra carpeta sin Studio, repositorio, Cargo, Node o conexión. Comprobar el inventario de dependencias y que no se distribuyen fuentes privadas por accidente. Repetir con herramientas de agentes opcionales.
- **Evidencia.** Adjuntar a la tarea existente commit y estado del árbol, plataforma, GPU, hashes del proyecto y binario, destino, comando o gestos, esperado, observado, resultado por criterio y referencia al primer fallo. Separar PASS, FAIL y NOT_RUN. Para una prueba destructiva, usar siempre copias desechables. Registrar la recuperación y verificarla. Un caso sin ejecutar queda pendiente.

## Alcance de las maquetas

El ensayo visual trabaja con el muelle, la hoja de movimiento y sus anotaciones. Los datos de pivote y articulaciones de la interfaz se muestran en píxeles de celda. La lista de clips corresponde únicamente a esa hoja. Los lanzamientos pertenecen a otras hojas y se verifican en el producto. LUMI actúa como segundo proyecto independiente. La maqueta no abre ni modifica sus archivos. Quedan fuera del HTML gestión arbitraria de capas, empaquetado productivo, resolución de conflictos, reproducción de física, deformación de piel, exportación F9 y despliegue. Estos límites no reducen los criterios de las tareas.
