# Validar una implementación sin perder el contexto

[Índice de casos](MATRICES.md) · [Panel](Paridad-Studio.html) · [Contrato común](ACEPTACION.md) · [Composición en Bevy](bsn/Studio-Agent-First-BSN.md)

La columna de situación inicial es una valoración del encaje y del código inspeccionado. «Parcial» puede significar que hay un servicio Rust o una vista web aprovechable. No constituye prueba de la GUI nativa. Los 156 compromisos requieren evidencia nueva sobre el mismo candidato. Las funciones adicionales de otras aplicaciones solo se consideran incluidas si tienen una fila. No se presupone equivalencia completa con los productos comerciales.

## Matriz de comparación visual

| Vista base | Panel de exploración | Área de trabajo | Inspector | Zona inferior | Caso que debe fallar |
|---|---|---|---|---|---|
| [Escena](prototipos/referencias/escena-1440.png) | Seis entidades, jugador activo y orden | Jugador sobre el muelle, fondo y guías legibles | X −270, Y −116 y textura correcta | Recursos con miniaturas | El jugador se mueve al escribir en X o el fondo aparece oscuro. |
| [Celda](prototipos/referencias/arte-1440.png) | Hoja y rango de Correr | Transparencia, pivote y eje | Capa de retoque, pincel y posición | 12 miniaturas y celda 24 activa | Se pinta la siguiente celda al soltar. |
| [Lámina](prototipos/referencias/lamina-1440.png) | Misma selección | Rectángulos identificados sin solape | Margen, origen, ocupación y pivote local | Selector Celda / Lámina | Recortar desplaza el punto de contacto. |
| [Animación](prototipos/referencias/animacion-1440.png) | Lista y cantidad de cuadros | Vecinos alineables y dibujo activo | Ticks de exposición y marcador | Transporte, barra temporal y eventos | Cambiar velocidad altera la duración de autoría. |
| [Pose](prototipos/referencias/rig-1440.png) | Huesos con lado anatómico | Esqueleto y piel con controles separados | Reposo, pose y alcance | Instante compartido con Animación | Seleccionar otra muñeca cambia la anterior. |
| [IK](prototipos/referencias/ik-1440.png) | Cadena activa identificada | Objetivo, referencia y flexión | Longitudes y aviso de alcance | Mismo instante tras volver | El hueso crece para alcanzar el objetivo o la piel queda inmóvil en la entrega. |

1. Capturar en 1440 × 900 y 1280 × 800, escala 1. Repetir con escala 125 % para comprobar acceso real y desplazamiento. Los archivos terminados en -1280.png están junto a cada referencia. La captura de IK y la de lámina son estados editados. Reproducir su secuencia en verificacion/prototipos.cjs antes de comparar.
2. En cada región anotar **visible**, **alcanzable por teclado**, **estado correcto**, **acción con efecto**, **persistencia**. Guardar imagen y valor semántico. Comprobar foco del primer campo y del último, una cancelación, un error recuperable y vuelta al documento anterior. Una imagen estática no acredita interacción.
3. Exigir cero controles esenciales ocultos o solapados, cero selección ambigua y cero acciones simuladas. Aceptar cambios de tipografía y controles si conservan el flujo. Para cambiar el flujo, adjuntar comparación, razón, prueba con el recorrido y aprobación registrada antes de cambiar la referencia.
4. Si el manual del programa y el HTML divergen, mantener la intención del manual en la ubicación acordada por Studio. Ejemplo: usar pesos para la deformación real aunque el prototipo solo muestre puntos. Ante conflicto de atajos, reservar F9 a la exportación nativa, mantener pantalla completa accesible y documentar la migración de preferencias.

## Matriz de pruebas cruzadas

| Recorrido | Referencia común | Canales y destino | Evidencia necesaria |
|---|---|---|---|
| Seleccionar y mover | entity.get, component.set_field | Studio, SDK y clientes declarados | ID, valor antes y después, revisión y un único deshacer. |
| Trazo y atlas | sprite.compose_export, atlas.pack | Servicio Rust, Studio, CLI y clientes declarados | Hash de píxeles reconstruidos, pivote y referencia de uso. No exigir el mismo orden de empaquetado. |
| Anotar un paso | anim.clip_upsert, anim.marker_add, anim.assign | Autoría, Play, sin ventana y juego | Primer tick distinto, eventos enteros exactos y comparación de imagen con la misma cámara. |
| Equipar dos actores | rig.add_instance, rig.set_ik_target y control por instancia | Inspector, servicio y runtime de Bevy | ID de instancia, objetivo y error, anclaje mundial, mano no afectada y resultado tras girar. Verificar el ámbito real de cada operación antes de usarla. |
| Probar y confirmar | discovery.query, discovery.plan, change_set.preview y change_set.apply | Consultar CANALES.csv y el manifiesto vivo | Revisión consumida, permisos, recursos tocados y conflicto sin escritura. Confirmar cobertura del comando concreto antes de exponerlo por otro adaptador. |
| Distribuir | Instalador y F9 | Perfil Linux limpio y nueva ruta sin repositorio | Manifiesto, comprobación de recursos, reversión y comparación con Play. |

El archivo CANALES.csv es la proyección de las 134 entradas declaradas por editor-protocol en 8af863e7. GUI histórica y Studio nativo son columnas independientes. Cuando una operación tiene adaptadores con otros IDs, resolverlos mediante el catálogo antes de concluir ausencia. Comprobar permiso efectivo y disponibilidad con clientes reales. Reutilizar la lógica de changeset_service.rs y rig_service.rs. No asumir que una operación de varios recursos sea atómica por haber sido enviada en un lote.

## Cierre por evidencia

Desde el paquete descomprimido, crear una plantilla de resultados para una tarea y verificarla una vez completada.

```bash
python3 verificacion/comprobar.py --tarea E4-01 --plantilla resultados.csv
python3 verificacion/comprobar.py --tarea E4-01 --resultados resultados.csv --commit "$(git -C "$REPO" rev-parse HEAD)"
```

Para todo el candidato omitir --tarea. La plantilla general distribuida está vacía de evidencias. No almacenar una segunda copia del estado del backlog. Adjuntar el recibo final y sus archivos a la tarea o al sistema de evidencias. El formato es CSV con separador punto y coma.

- destino debe ser studio-nativo para UI y REF. Para INT identificar el destino bajo prueba y enlazar un informe que cubra todos los canales exigidos.
- En entorno indicar SO, escala, GPU, controlador, build y fixture. En observado registrar resultado concreto y primer tick divergente si procede. Usar una ruta relativa al CSV en evidencia, con SHA-256 del archivo y revisor independiente. Un informe puede contener varios casos si distingue cada ID.
- resultado admite PASS, FAIL o NOT_RUN. control exige DETECTADO cuando la alteración deliberada se detecta correctamente. Un fallo del control invalida el aprobado.
- El verificador comprueba formato, cobertura, integridad, revisión y destino. No lee la calidad visual de los adjuntos, no identifica al autor ni comprueba por sí solo la independencia del revisor. Solo el supervisor acepta y cierra en el tablero. Un porcentaje de aprobados nunca compensa una pérdida de datos.

## Delegación y coste

Una tarea, una reserva confirmada y un único escritor por documento, puerto, GPU, directorio de compilación o recurso compartido. El supervisor entrega la tarea del tablero, su ficha de paridad, base y destino, recursos autorizados y presupuesto. El implementador confirma la ruta y el primer caso reproducible antes de tocar nada. Si el alcance supera el presupuesto, devolver una demostración vertical y los IDs que quedan pendientes, sin cerrar la tarea. Revisar cambios externos antes de reintentar. No reservar ni liberar por inferencia.

Ejecutar primero modelo y casos negativos, después integración en Bevy sin ventana, después GUI del cambio y por último instalación y partida completa en candidato. Reutilizar una evidencia si coinciden revisión, árbol, configuración, entrada y destino. Entregar al verificador el primer fallo con el mínimo contexto. No pasarle el veredicto del implementador.
