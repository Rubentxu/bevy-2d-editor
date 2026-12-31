# Bevy 2D Studio · Autoría para personas y agentes con BSN

**Decisión propuesta.** Una operación Rust para cada intención editable. Un único resultado que pueda revisar una persona o interpretar un agente. BSN compone la parte del juego que se puede instanciar con tipos conocidos. El editor conserva las identidades, el historial y los cambios por instancia en el modelo de autoría. Ningún agente necesita escribir macros para colocar un arma.

## El experimento que cambia el diseño

En la CLI real generé un bípedo de 17 huesos y pedí que la mano alcanzase (−15, 70). El comando cambió pose, objetivos e instancias y confirmó la escritura. El solver informó UnreachableTooFar. La mano acabó en (−17,44, 82,13), a 12,37 unidades. Una segunda escritura con la revisión anterior produjo revision_conflict, código 4, sin alterar un byte del documento. Con la revisión vigente y el objetivo (−35, 93) se obtuvo Reached y error cero. El segundo objetivo es un control de la prueba. En producción no se cambiaría el objetivo de un usuario para aparentar éxito.

En una aplicación Bevy 0.20.1 sin ventana compuse dos instancias con la función BSN del ejemplo Rust. Usé las posiciones **alcanzadas** de esos dos intentos como transformación local de un hijo. Un parche de equipamiento alteró un único campo y conservó el valor 7 de la capa. Las dos raíces y sus dos hijos recibieron Ready. Se validaron identidad, parentesco y coordenadas locales. El componente de equipamiento es de prueba. La conversión directa de coordenadas presupone espacio local coincidente y padres sin transformación. No hay piel, render ni juego exportado en este ensayo. El ejemplo usa la CLI como cliente externo para comprobar el contrato. Dentro de Studio se llama al servicio en proceso.

## Cómo usar BSN en los cuatro editores

| Espacio | Responsabilidad que ya existe | Aportación de BSN | Comprobación para aceptar |
|---|---|---|---|
| Escena | SceneAssetDocument, SceneInstance, scene_instance_overrides.rs e instance_projection.rs resuelven definiciones, referencias y variantes. | Componer una sala con actores repetidos. Definir plantillas Rust revisadas y parchear los campos de instancia ya validados. Conservar un componente de procedencia con ID de documento, instancia e ID local. | Dos actores comparten definición. Cambiar solo el segundo, invertir el orden de creación, recargar y comprobar ambos por ID. |
| Sprite y Atlas | sprite.compose_export y atlas.pack producen derivados. | La escena enlaza el recurso y el anclaje. Bevy carga la imagen y la proyección resuelve el rectángulo vigente. | Cambiar de página y recortar sin cambiar la identidad del dibujo. Verificar contacto del pie. Una pieza ausente bloquea el destino afectado. |
| Animación | anim.clip_upsert y rig.edit_clip_rotation_key tienen semánticas distintas. | Instanciar el vínculo inicial al clip y su reproductor. Conservar los sistemas que evalúan las curvas y emiten eventos. | A 60 Hz contrastar los ticks 0, 3, 35 y 36. La marca en cero aparece al cerrar el bucle, sin emisión al buscar. La exposición variable propuesta sigue pendiente de contrato. |
| Rigging | character_blueprint.rs ya genera slots, mallas, pesos y clips. rig_runtime.rs materializa las instancias y evalúa poses. | Componer la raíz y los puntos de conexión. Enlazar la pieza al hueso que ya crea el runtime. Evitar crear dos esqueletos o dos manos a partir de la misma definición. | Dos personajes con el mismo rig. El cambio de mano solo afecta a uno. Comprobar anclaje mundial con actor girado, reinicio y exportación. |

**Uso en la propia interfaz.** Probar un bloque Bevy UI reutilizable para la transformación, el estado del solver y los botones de confirmar y revertir. BSN compone los widgets y sus valores iniciales. Un mismo sistema enlaza la selección activa y el servicio de dominio. No regenerar el árbol al mover el ratón ni construir una escena por tick. Mantener el foco durante el arrastre y el campo activo al actualizar el inspector. Probar primero en E1 y reutilizar en E4 si reduce código y mantiene accesibilidad.

## Qué conservar de los tres caminos actuales

1. **Autoría.** La ADR-0046 aceptada establece el modelo semántico como autoridad. JSON es una serialización. El ID de un Entity solo sirve dentro del World que lo asignó. Un nombre BSN tampoco identifica por sí mismo dos instancias de una misma plantilla.
2. **Intercambio.** bsn_export.rs y bsn_import.rs intercambian un subconjunto propio en texto. bsn_ir.rs documenta pérdidas de asset_id, role, versión, metadata, capas, overrides, relaciones personalizadas, entidades inalcanzables y duplicados. Hay tipos desconocidos que sí sobreviven al texto. El adaptador bsn.export.v1 es de salida y su etiqueta SemanticLossless tiene alcance limitado. Añadir un informe por campo y destino antes de ofrecer una conversión reversible.
3. **Ejecución.** bsn_codegen.rs genera Rust para un subconjunto. Las macros se compilan. Para Studio instalable, elegir funciones de escena ya compiladas y pasarles datos validados al instanciar. Un proyecto común no necesita Cargo al editar. Dejar la generación Rust como opción explícita para desarrolladores. Nunca compilar expresiones recibidas de un documento o agente en la ruta normal de apertura.

La [ADR-0062](https://github.com/Rubentxu/bevy-2d-editor/blob/8af863e7c8141cc924b224e19c2c96f0dad559f5/docs/adr/0062-bsn-anti-corruption-layer.md) sigue propuesta. Adoptaría la separación que describe. Resolver primero las modificaciones de instancia con la lógica de negocio existente. Proyectar el resultado una vez. Si el mismo campo se resuelve en el servicio y se vuelve a parchear durante el spawn, un reordenamiento puede aplicar el ajuste dos veces. Probar ese caso expresamente.

## Contrato de agente propuesto

**Descubrir según la selección.** Consultar el inventario de editor-protocol y sus pasaportes por ID o intención, efecto y destino. Mostrar solo operaciones compatibles con el documento, la selección y permisos vigentes. En la compilación local el catálogo completo serializado sin espacios ocupó 74 996 bytes y el pasaporte de rig.set_ik_target, 323. Esta comparación mide bytes de datos, no tokens ni el coste de una llamada. La CLI actual entrega el catálogo completo. Filtrar antes del contexto del agente es trabajo pendiente.

**Ensayar.** Usar RigService::apply_op sobre el documento vigente con el principal real. RigOutcome ya proporciona state, envelope, delta e ik_report. Proyectar el candidato en la sesión de previsualización, sin guardar. Pedir una tolerancia explícita cuando importe el contacto. Permitir que el artista vea una aproximación y que el agente rechace automáticamente una distancia excesiva. El ejemplo de la CLI escribe en un directorio desechable y no implementa ese modo de ensayo.

**Confirmar.** Aplicar una sola operación reversible mediante la vía común de sesión una vez autorizado el cambio. Comparar de nuevo la revisión del rig, la identidad de la instancia y las dependencias leídas. No sustituir rig_revision por la revisión de escena. Si cambia un atlas del que depende el anclaje, recalcular y volver a comparar. Ante conflicto devolver la diferencia mínima. No reenviar a ciegas con la revisión nueva.

**Comprobar.** Separar en la respuesta la aceptación del comando, la persistencia, la calidad de la solución y lo observado en cada destino. Ready indica disponibilidad de la escena creada. Para afirmar paridad exigir que el paso de transformación y animación haya terminado y comprobar estado e imagen. Enviar el primer tick divergente y una referencia a la captura. Solo solicitar la traza completa si el diagnóstico lo requiere.

Ejemplo de respuesta **propuesta** para un ensayo que debe evitar una mala escritura. Los valores geométricos vienen del primer intento. Este formato aún no pertenece a la CLI.

```json
{
  "operation": "rig.set_ik_target",
  "instance": "biped_rig_default_instance",
  "mode": "preview",
  "persisted": false,
  "goal_met": false,
  "solver": {"status":"UnreachableTooFar","error":12.37427,"tolerance":0.5},
  "changed": ["pose","ik_goals","instances"],
  "evidence": {"solver":"PASS","contact":"FAIL","play":"NOT_RUN","export":"NOT_RUN"},
  "next": ["revisar posición del objeto","comprobar límites de la articulación"]
}
```

**Superficies.** La GUI nativa y SDK Rust usan el mismo servicio. CLI y MCP adaptan la operación. Code Mode compone tareas conocidas sin convertir cada gesto en una llamada. Separar lectura, simulación y escritura autorizada. No asumir atomicidad de runtime.batch ni compatibilidad de WebMCP por analogía. El catálogo remoto declara rig.set_ik_target para GUI, CLI, SDK, MCP y Code Mode. La palabra GUI no demuestra implementación nativa. El inventario consultado no incluye una operación cuyo ID contenga bsn. Añadir un informe de compatibilidad a la operación de exportación antes de plantear herramientas BSN independientes.

## Integración en Consolidación 02

| Tarea | Cambio de alcance propuesto | Control negativo |
|---|---|---|
| B03 y A01 | Una aplicación del dominio, ensayo sobre candidato, revisión esperada y respuesta compacta por finalidad. | No guardar un objetivo obligatorio inalcanzable. Rechazar una revisión antigua y comprobar el documento por bytes. |
| B04 y B05 | Procedencia estable, informe de pérdidas antes de emitir y composición de instancia BSN compartida. | Dos nombres iguales en instancias distintas y un recurso sin resolver. El diagnóstico debe localizar solo la instancia afectada. |
| E1-02, E2-02 y E3-02 | Inspector común, enlace a la imagen derivada y reproducción por ID tras reempaquetar. | Cambiar el índice físico del dibujo y mantener el marcador y pivote. |
| E4-01 y E4-02 | Primer flujo completo de edición y equipamiento. Aprovechar el rig existente y aplicar una única corrección de instancia. | Cambiar de perfil, verificar mano anatómica y asegurarse de que el segundo actor no cambia. |
| A02 y D04 | Comparar en la misma revisión el resultado observado por cliente, Play y ejecutable distribuido. | Un juego con anclaje incorrecto debe fallar incluso cuando todas las entidades reciban Ready. |

No se crean altas ni se modifican los cierres de TASK-37, 64 o 705. Esta propuesta amplía los recorridos de aceptación. Primer corte recomendado para decidir si merece la pena adoptar el patrón en más sitios: mano, objeto y dos instancias. Medir operaciones, bytes, reconstrucciones de entidades y primer tick distinto. Si la composición no reduce duplicación frente a la ruta existente, mantener la más sencilla.

## Fuentes y alcance

- [Bevy 0.20 y cambios de sintaxis de BSN](https://bevy.org/news/bevy-0-20/) y [bevy_scene 0.20.1](https://docs.rs/bevy_scene/0.20.1/bevy_scene/). También se inspeccionó el código de la dependencia local 0.20.1.
- [Modelo de autoría](https://github.com/Rubentxu/bevy-2d-editor/blob/8af863e7c8141cc924b224e19c2c96f0dad559f5/docs/adr/0046-semantic-editor-model-authority.md), [IR](https://github.com/Rubentxu/bevy-2d-editor/blob/8af863e7c8141cc924b224e19c2c96f0dad559f5/crates/editor-bevy/src/bsn_ir.rs), [servicio](https://github.com/Rubentxu/bevy-2d-editor/blob/8af863e7c8141cc924b224e19c2c96f0dad559f5/crates/editor-application/src/rig_service.rs) y [catálogo](https://github.com/Rubentxu/bevy-2d-editor/blob/8af863e7c8141cc924b224e19c2c96f0dad559f5/crates/editor-protocol/capabilities.json).
- El código y las pruebas locales pertenecen a 0038a7e. Se revisó el [avance posterior de main](https://github.com/Rubentxu/bevy-2d-editor/compare/54024fa4d16fd214a09ae8c0200d7bc8df716da9...8af863e7c8141cc924b224e19c2c96f0dad559f5). El catálogo remoto tiene 134 entradas y el ejecutado localmente, 132. Resultados de prueba limitados a la compilación local.
