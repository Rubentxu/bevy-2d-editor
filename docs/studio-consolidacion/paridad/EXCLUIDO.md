# EXCLUIDO

[Índice](../MATRICES.md) · [Validación](../VALIDACION.md) · [Referentes](../REFERENTES.md) · [Agentes y BSN](../bsn/Studio-Agent-First-BSN.md)

| ID y fuente | Función y ubicación | Prueba de aceptación | Debe detectar | Situación inicial |
|---|---|---|---|---|
| UI-C16 · [Prototipo 02](../prototipos/index.html#escena) | **Estado local del ensayo**<br>Pie Estado local o Solo sesión | Recargar tras una edición con almacenamiento habilitado. Bloquear almacenamiento y comprobar aviso Solo sesión sin interrumpir la edición. | Prometer persistencia con almacenamiento bloqueado. | Fuera de alcance · localStorage es exclusivo de la maqueta. La persistencia nativa se verifica en el proyecto. |
| UI-C17 · [Prototipo 02](../prototipos/index.html#escena) | **Restablecer referencia**<br>Flecha circular de la cabecera | Editar, restablecer y comprobar Correr 01, jugador en −270, −116 y vista ajustada. Deshacer recupera ajustes del ensayo. | Borrar archivos del proyecto o impedir recuperar el estado anterior. | Fuera de alcance · Reinicio del conjunto de muestra. No equivale al Reload nativo. |
| UI-C18 · [Prototipo 02](../prototipos/index.html#escena) | **Descarga del ensayo**<br>Botón JSON en cabecera | Exportar y leer islas-referencia.json con formato referencia-ui-2 y ajustes, sin las imágenes originales. | Tratar el fichero como proyecto o juego F9. | Fuera de alcance · Formato auxiliar del navegador sin contrato de carga Bevy. |
| REF-DB-06 · [DragonBones](https://dragonbones.github.io/en/animation.html) | **Reproductor externo de animación esquelética**<br>Sin selector de motor en Studio | Abrir, editar y ejecutar el guardián sin instalar otro reproductor. Verificar un solo sistema de animación activo por actor. | El proyecto requiere una biblioteca externa de DragonBones o un servidor. | Fuera de alcance · Se estudia el comportamiento público. La ejecución permanece en Bevy y se excluye adoptar otro motor. |
