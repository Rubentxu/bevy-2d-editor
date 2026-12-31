# Consolidación 03 · Qué merece llegar al usuario

**Primera demostración.** En una instalación limpia, dos exploradores comparten apariencia. Uno sostiene un objeto. Cambiar solo el pivote del objeto, ajustar el agarre de la mano de esa instancia y reproducir un paso. Un agente pide después el mismo cambio sobre la revisión antigua. Studio explica el conflicto y preserva la corrección. La partida exportada reproduce la animación, el contacto y el orden visual. El segundo explorador sigue igual.

## Encaje y decisiones

La [rama principal revisada](https://github.com/Rubentxu/bevy-2d-editor/tree/8af863e7c8141cc924b224e19c2c96f0dad559f5) incorpora [13 cambios desde el ancestro del parche](https://github.com/Rubentxu/bevy-2d-editor/compare/89acb0a5de1288869aff74fae483a953703314f7...8af863e7c8141cc924b224e19c2c96f0dad559f5). Los documentos 01 y 02 conservan su base histórica. Este índice y las fichas de 03 gobiernan el alcance de esta entrega. De los archivos del tablero cambiaron TASK-798 y TASK-801. Conservar ambos cierres y sus pruebas. Validar de nuevo la cabeza antes de integrar B01. No instalar directamente el parche en main.

- **Producto.** Una aplicación Bevy con plugin de autoría opcional. Bevy UI y prueba limitada de Feathers. Adoptar de Jackdaw las interacciones útiles. Conservar la lógica de regiones de Defold. El HTML es referencia de diseño. Mantener React y sus pruebas hasta que la capacidad equivalente supere los recorridos y la migración pueda revertirse.
- **Modelo.** Conservar identidad semántica y ChangeSet. La composición BSN tipada puede crear la raíz, el vínculo y las variantes. No duplicar el esqueleto ya materializado por rig_runtime.rs. Probar pérdidas por destino antes de convertir. No ejecutar código enviado por proyectos o agentes.
- **Entrega.** Studio, herramientas para agentes y juego independiente tienen límites de distribución distintos. Mantener arte editable fuera del juego salvo recursos necesarios. La instalación ordinaria de Studio no requiere el entorno de compilación del laboratorio.

## Orden de demostración

| Corte | Tareas y condición de salida | Evitar |
|---|---|---|
| 1 · Base recuperable | B01 primero. B02, B03 y B04 con reservas disjuntas. B05 y B06 al estar listas sus dependencias. Abrir una copia, ver el cambio desde un segundo cliente y detectar el grafo desconectado. | Cambiar de formato, retirar web o desplegar antes de demostrar reversión. |
| 2 · Escena útil | E1-01 a E1-03. Editar y detener una partida sin contaminar la autoría. Empezar A01 y D01 cuando sus entradas estén disponibles. | Hacer que la GUI invoque procesos para cada gesto. |
| 3 · Arte en el juego | E2-01 y E2-02, E3-01 y E3-02, E4-01 y E4-02. El trabajo inicial de E3 solo requiere E1-02. Primero un clip y una pieza rígida. Después piel real, orientación y reinicio. | Hacer depender las primeras pruebas de toda la suite o declarar la piel lista con una captura de puntos. |
| 4 · Entrega reproducible | D02 y D03 tan pronto como lo permita el grafo. A02 contrasta operaciones. D04 constituye la demostración en limpio. | Usar capturas del prototipo o una declaración del catálogo como resultado nativo. |

Las dependencias exactas se resuelven desde tareas.json al crear en el tablero. Cada ficha acota una entrega. Ejecutar primero la prueba INT y dividir el trabajo de revisión por filas de la misma ficha. Si un riesgo adicional exige una nueva capacidad, proponer refinamiento sin ampliar de forma silenciosa la reserva del agente.

## Seis mejoras de uso que aprovechan lo ya hecho

| Decisión y propietario | Gesto del artista | Equivalente para agentes | Medida |
|---|---|---|---|
| Volver al punto exacto · E1-02 | Saltar desde el pie en la escena al fotograma y regresar. | Resolver la tupla documento, instancia, clip, tick, selección. | Sin volver a buscar el recurso y sin perder cámara o foco. |
| Ver a quién afecta · B05 | Antes de cambiar el pivote, mostrar usos directos y una miniatura del actor afectado. | Consultar IDs dependientes y sus revisiones. | Cambiar una instancia conserva las demás. |
| Dos siluetas · E4-01 | Dibujar el objetivo solicitado y la posición alcanzada, con distancia en unidades del proyecto. | Leer ik_report y decidir contra tolerancia antes de confirmar. | Cero escrituras involuntarias al exigir contacto exacto. |
| Un clic al primer fallo · B06 | Al comparar Play y el juego abrir el primer tick distinto con su entidad seleccionada. | Entregar un delta pequeño y referencia a la traza. | Localizar el primer desacuerdo sin descargar la partida completa. |
| Una edición desde dos clientes · A01 | Revisar en el historial una propuesta de agente igual que un arrastre humano. | Reutilizar discovery.query y change_set.preview donde el contrato lo permita, comprobar versión antes de aplicar. | Una operación reversible y un conflicto reproducible sin sobrescritura. |
| Probar una pérdida a propósito · D04 | Duplicar el proyecto y retirar una pieza obligatoria. | Identificar la dependencia que falta y el campo de origen. | Guardar el borrador es posible. El juego incompleto no se publica. |

## Criterios de aplazamiento y reapertura

Las [18 funciones posteriores](paridad/FUTURO.md) y [4 exclusiones](paridad/EXCLUIDO.md) siguen visibles. Para elevar una función posterior exigir necesidad de un caso real, compatibilidad del modelo, responsable y demostración sobre el mismo proyecto. Pesos de malla existentes se preservan. El pincel manual y el cálculo automático más elaborado esperan a un caso que los precise. Revisar primero deformación de mano y manga en dos perfiles. No crear un editor independiente de cada función.

Para TASK-789 AC2 y TASK-807 AC2 faltaba demostrar el recorrido completo en los informes históricos. Revisar TASK-792 AC2–3 solo si la ausencia sigue afectando a su contrato original. Usar los resultados de B06 y D04, consultar evidencias posteriores y decidir por criterio. Ver backlog-import/README.md. Este paquete no cambia estados ni repite trabajo de los cierres históricos.
