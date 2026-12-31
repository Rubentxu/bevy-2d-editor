# Revisión 02 · Del dibujo a la pose

[Empezar en Rigging](prototipos/index.html#rig) · [Investigación de ocho referentes](REFERENTES.md) · [Contrato común](ACEPTACION.md)

Esta revisión amplía las referencias de implementación de las tareas E2, E3 y E4. Se mantiene la misma entidad, el mismo fotograma y una sola historia de cambios. Las tres preguntas del inspector son qué se modifica, a quién afecta y cómo volver atrás. El contrato de producto sigue siendo Bevy nativo. La maqueta es un ensayo de interacción offline.

## Probar la experiencia en cinco minutos

1. **Rigging.** En Correr, fotograma 01, activar «Base». Seleccionar la muñeca izquierda y «IK · 2 tramos». Acercar el rombo a la cabeza. Observar las dos longitudes, invertir la flexión y deshacer. Alejar el objetivo más allá del alcance. El brazo debe detenerse al extenderse. Probar también el tobillo de la pierna opuesta. Ocultar Piel para ver la construcción aislada.
2. **Reposo frente a Pose.** En Reposo, desplazar la pelvis dos píxeles. Avanzar una celda. La corrección se suma a la posición de origen de cada dibujo. Volver a Pose y alterar la pelvis de ese único fotograma. Desplazarse un fotograma y volver. Las correcciones de reposo se comparten y las claves absolutas propias prevalecen. Este modelo de anotaciones sirve para evaluar el alcance de una acción. No resuelve la propagación jerárquica de un rig completo.
3. **Animación.** En el primer dibujo de Correr fijar 9 ticks en lugar de 3. La duración pasa de 0,600 a 0,700 s. La barra de exposición se ensancha y el tiempo total se conserva al cambiar la velocidad de previsualización. Activar Alinear para ver el deslizamiento relativo al pivote. La tira de miniaturas sirve para elegir índices y las pistas inferiores representan el tiempo. Los rombos muestran marcadores, sin ejecutar eventos del juego.
4. **Sprite y Atlas.** En Celda elegir Lápiz, ampliar con la rueda y marcar el dibujo. La goma solo elimina el retoque. Alternar el ojo y volver al pivote. En Lámina cambiar recorte y margen. Comparar área y tamaño. Seleccionar una pieza para volver a su fuente. Los píxeles de retoque visibles cuentan en el recorte. Comprobar el resultado temporal en Escena con Probar clip.
5. Exportar JSON para revisar los ajustes de la referencia. El navegador puede bloquear la persistencia local. La flecha circular reinicia el ensayo. El JSON carece de los datos gráficos originales y no es un proyecto cargable en Bevy.

## Qué adoptar y qué validar

| Tarea existente | Interacción comprobable aquí | Para aceptar el producto en Bevy |
|---|---|---|
| E2-01 | Lápiz de 1 px, paleta, goma, visibilidad, deshacer por trazo. | Vincular capa y fotograma de origen durante todo el trazo. Cancelar ante conflicto. Componer en Rust y comprobar el PNG que llega al juego. |
| E2-02 | Vista por clip, recorte alfa, margen por lado, ocupación y selección de pieza. | Usar atlas.pack para el resultado productivo. Comparar píxeles reconstruidos y pivote antes y después de recortar. Probar páginas, IDs, sangrado y bordes filtrados. El margen transparente no sustituye la extrusión del color del borde. |
| E3-01 | Exposición, eventos, bucle y vecinos superpuestos. | Separar duración de autoría y velocidad del monitor. Conservar los clips uniformes antiguos. Antes de admitir duración variable, resolver la representación temporal y la política para marcadores absolutos. Bloquear exportación incompatible en vez de promediar. |
| E3-02 | Previsualización temporal en el muelle. | Vincular el clip de manera persistente. Comparar el actor al cruzar el primer evento en Play y ejecutable, también tras reabrir. |
| E4-01 | Reposo por desplazamiento, pose local por celda, cuatro cadenas independientes y flexión reversible. | Usar RigService. Separar definición e instancia, reposo y clave, transformación local y mundial. Mantener longitudes dentro de la tolerancia con objetivos cercanos, lejanos y coincidentes. |
| E4-02 | Esqueleto y piel de referencia visibles por separado. | Demostrar una deformación real sobre una malla vinculada o el movimiento de una pieza rígida vinculada. Verificar anclaje, orientación, cambio de mano y contacto en el juego. |

**Caso cuantitativo de atlas.** Sin pintar, Correr tiene 12 celdas de 160 × 128. En esta maqueta, con recorte y 2 px de margen por lado, la lámina ocupa 377 × 192 frente a 245 760 píxeles de celdas fuente. Es una reducción de área del 70,5 %. No mide bytes del PNG, memoria de GPU ni rendimiento. No fijar ese tamaño a la implementación Rust. Una distribución diferente es válida si preserva identidad, reconstrucción y pivote.

## Revisiones visuales

Las capturas por defecto usan un navegador limpio. Las capturas ik y lamina muestran estados posteriores al recorrido automatizado, incluido el cambio de duración o el retoque. Cada estado tiene referencia a dos tamaños. El objetivo es que un cambio de herramienta mantenga el foco en el mismo problema.

- [Rig al abrir](prototipos/referencias/rig-1440.png) y [control IK](prototipos/referencias/ik-1440.png).
- [Exposición y eventos](prototipos/referencias/animacion-1440.png).
- [Retoques](prototipos/referencias/arte-1440.png) y [vista de lámina](prototipos/referencias/lamina-1440.png).

No se añaden tareas ni se da por hecho que las extensiones más complejas estén aprobadas. Deformación por pesos, poses correctivas, sustitución de dibujos y curvas deben introducirse mostrando primero la utilidad de la capacidad existente y su coste de integración. La prueba mínima de mayor valor es que la muñeca arrastre una mano vinculada, que esa mano sujete un objeto y que el objeto no salte al cambiar de perfil.
