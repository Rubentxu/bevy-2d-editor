# Matriz de las 75 entradas (AC3 · TASK-620 · RS-01 R22)

Fuente: `sustitucion.csv` del paquete R22 (base congelada `1b8577e`):
66 métodos públicos asíncronos de `EditorSdk` + 9 de `GameSdk`. Los 35
constructores de `builders.ts` (grupo «Construcción» del CSV) no forman
parte de las 75; sus tipos destino son `editor-model` y no se clasifican
aquí.

Criterios aplicados en esta entrega (consumidor `rust-consumer`):

- **cubierta**: ejercida in-process por `run_scenario` en esta entrega
  (salida del binario y tests del crate como evidencia).
- **por verificar**: destino Rust público (o núcleo tipado) localizado,
  pero contratos/permisos/features sin ejercer en esta entrega; nada se
  da por cubierto sin ejecución.
- **retirada**: preocupación de frontera entre procesos sin equivalente
  in-process (enlace en compilación / `drop`), con la razón en la fila.

Las referencias `fichero:línea` de «Destino Rust» son las de la base
congelada R22; los símbolos se verificaron por nombre contra el árbol de
trabajo al implementar TASK-620. Conteo: 7 cubiertas, 65 por verificar,
3 retiradas (total 75).

| # | Entrada TS | Destino Rust (sustitucion.csv) | Clase | Motivo / evidencia |
|---:|---|---|---|---|
| 1 | EditorSdk.validateCompatibility | crates/editor-bevy/src/bin/editor-sdk-server.rs:971 | retirada | Retirada in-process: negociación de versiones entre procesos. Aquí el enlace es en compilación (tipos del crate); la compatibilidad de paquetes históricos se verifica en la frontera de lectura (RS-02/material de release), no en este consumidor. |
| 2 | EditorSdk.capabilities | inventory_file — crates/editor-protocol/src/inventory.rs:1689 | por verificar | INV: `inventory_file()` público en editor-protocol; filtrado existencia/permisos/ejecución comprobada por verificar. |
| 3 | EditorSdk.availableOperations | inventory_file — crates/editor-protocol/src/inventory.rs:1689 | por verificar | INV: `inventory_file()` público en editor-protocol; filtrado existencia/permisos/ejecución comprobada por verificar. |
| 4 | EditorSdk.createScene | create — crates/editor-application/src/scene_service.rs:461 | cubierta | Ejercido: SceneService::create tipado en run_scenario (paso create). |
| 5 | EditorSdk.saveScene | save — crates/editor-application/src/scene_service.rs:496 | cubierta | Ejercido: SceneService::save guardado en run_scenario (paso save) y guardas stale. |
| 6 | EditorSdk.openScene | open — crates/editor-application/src/scene_service.rs:486 | cubierta | Ejercido: SceneService::open en pre-edit y reapertura con instancia nueva. |
| 7 | EditorSdk.getScene | get — crates/editor-application/src/scene_service.rs:480 | cubierta | Ejercido: SceneService::get tras reabrir (summary == open). |
| 8 | EditorSdk.installKit | install_kit — crates/editor-application/src/extension/kit.rs:374 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 9 | EditorSdk.listKits | list_kits — crates/editor-application/src/extension/kit.rs:417 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 10 | EditorSdk.uninstallKit | uninstall_kit — crates/editor-application/src/extension/kit.rs:429 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 11 | EditorSdk.installGenerator | install_generator_from_dir — crates/editor-application/src/extension/generator.rs:1652 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 12 | EditorSdk.listGenerators | list_generators — crates/editor-application/src/extension/generator.rs:1688 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 13 | EditorSdk.describeGenerator | describe_generator — crates/editor-application/src/extension/generator.rs:1702 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 14 | EditorSdk.uninstallGenerator | uninstall_generator — crates/editor-application/src/extension/generator.rs:1734 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 15 | EditorSdk.createEntity | create_entity — crates/editor-application/src/authoring.rs:349 | cubierta | Ejercido: SceneService::create_entity con defaults materializados. |
| 16 | EditorSdk.renameEntity | rename_entity — crates/editor-application/src/authoring.rs:386 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 17 | EditorSdk.deleteEntity | delete_entity — crates/editor-application/src/authoring.rs:402 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 18 | EditorSdk.getEntity | get_entity — crates/editor-application/src/authoring.rs:426 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 19 | EditorSdk.listEntities | list_entities — crates/editor-application/src/authoring.rs:436 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 20 | EditorSdk.reparentEntity | reparent_entity — crates/editor-application/src/authoring.rs:453 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 21 | EditorSdk.renameScene | rename_scene — crates/editor-application/src/authoring.rs:482 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 22 | EditorSdk.addComponent | add_component — crates/editor-application/src/authoring.rs:502 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 23 | EditorSdk.removeComponent | remove_component — crates/editor-application/src/authoring.rs:545 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 24 | EditorSdk.setComponentField | set_component_field — crates/editor-application/src/authoring.rs:573 | cubierta | Ejercido: SceneService::set_component_field (+ valor anterior para undo). |
| 25 | EditorSdk.setComponentFieldOnMultiple | set_component_field_on_multiple — crates/editor-application/src/authoring.rs:630 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 26 | EditorSdk.listComponentSchemas | list_component_schemas — crates/editor-application/src/authoring.rs:725 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 27 | EditorSdk.placeInstance | place_instance — crates/editor-application/src/authoring.rs:761 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 28 | EditorSdk.removeInstance | remove_instance — crates/editor-application/src/authoring.rs:838 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 29 | EditorSdk.importAssetFile | import_asset_file — crates/editor-application/src/authoring.rs:1255 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 30 | EditorSdk.createSceneAsset | create_scene_asset — crates/editor-application/src/authoring.rs:936 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 31 | EditorSdk.listSceneAssets | list_scene_assets — crates/editor-application/src/authoring.rs:1056 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 32 | EditorSdk.openSceneAsset | open_scene_asset — crates/editor-application/src/authoring.rs:919 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 33 | EditorSdk.addSceneAssetEntity | add_scene_asset_entity — crates/editor-application/src/authoring.rs:1111 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 34 | EditorSdk.createTileLayer | create_tile_layer — crates/editor-application/src/authoring.rs:1147 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 35 | EditorSdk.paintTile | paint_tile — crates/editor-application/src/authoring.rs:1197 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 36 | EditorSdk.eraseTile | erase_tile — crates/editor-application/src/authoring.rs:1225 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 37 | EditorSdk.createLogicGraph | create_logic_graph — crates/editor-application/src/logic_animation.rs:417 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 38 | EditorSdk.openLogicGraph | open_logic_graph — crates/editor-application/src/logic_animation.rs:447 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 39 | EditorSdk.listLogicGraphs | list_logic_graphs — crates/editor-application/src/logic_animation.rs:460 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 40 | EditorSdk.listLogicNodeTypes | list_logic_node_types — crates/editor-application/src/logic_animation.rs:493 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 41 | EditorSdk.validateLogicGraph | validate_logic_graph — crates/editor-application/src/logic_animation.rs:499 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 42 | EditorSdk.addLogicNode | add_logic_node — crates/editor-application/src/logic_animation.rs:536 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 43 | EditorSdk.removeLogicNode | remove_logic_node — crates/editor-application/src/logic_animation.rs:588 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 44 | EditorSdk.setLogicNodeField | set_logic_node_field — crates/editor-application/src/logic_animation.rs:613 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 45 | EditorSdk.connectLogicPorts | connect_logic_ports — crates/editor-application/src/logic_animation.rs:653 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 46 | EditorSdk.disconnectLogicPorts | disconnect_logic_ports — crates/editor-application/src/logic_animation.rs:693 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 47 | EditorSdk.applyLogicCommand | apply_logic_command — crates/editor-application/src/logic_animation.rs:515 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 48 | EditorSdk.bindLogicToEntity | bind_logic_to_entity — crates/editor-application/src/logic_animation.rs:736 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 49 | EditorSdk.unbindLogicFromEntity | unbind_logic_from_entity — crates/editor-application/src/logic_animation.rs:783 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 50 | EditorSdk.upsertAnimationClip | upsert_animation_clip — crates/editor-application/src/logic_animation.rs:823 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 51 | EditorSdk.removeAnimationClip | remove_animation_clip — crates/editor-application/src/logic_animation.rs:849 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 52 | EditorSdk.renameAnimationClip | rename_animation_clip — crates/editor-application/src/logic_animation.rs:874 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 53 | EditorSdk.listAnimationClips | list_animation_clips — crates/editor-application/src/logic_animation.rs:813 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 54 | EditorSdk.addAnimationMarker | add_animation_marker — crates/editor-application/src/logic_animation.rs:895 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 55 | EditorSdk.removeAnimationMarker | remove_animation_marker — crates/editor-application/src/logic_animation.rs:918 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 56 | EditorSdk.assignAnimationClip | assign_animation_clip — crates/editor-application/src/logic_animation.rs:952 | por verificar | PUB: función pública Rust localizada; contratos, permisos y features por verificar (no ejercida en esta entrega). |
| 57 | EditorSdk.close | crates/editor-bevy/src/bin/editor-sdk-server.rs:971 | retirada | Retirada in-process: close cerraba el transporte por stdio. In-process no hay transporte: cerrar = soltar el SceneService (drop). |
| 58 | EditorSdk.launchRuntime | runtime_launch — crates/editor-bevy/src/bin/editor-sdk-server.rs:309 | por verificar | SERVER: método privado del bin `editor-sdk-server`; extracción tipada pendiente. Mientras tanto, frontera entre procesos (NDJSON), no in-process. |
| 59 | EditorSdk.stepRuntime | runtime_step — crates/editor-bevy/src/bin/editor-sdk-server.rs:376 | por verificar | SERVER: método privado del bin `editor-sdk-server`; extracción tipada pendiente. Mientras tanto, frontera entre procesos (NDJSON), no in-process. |
| 60 | EditorSdk.runRuntime | runtime_run — crates/editor-bevy/src/bin/editor-sdk-server.rs:397 | por verificar | SERVER: método privado del bin `editor-sdk-server`; extracción tipada pendiente. Mientras tanto, frontera entre procesos (NDJSON), no in-process. |
| 61 | EditorSdk.setRuntimeInput | runtime_input — crates/editor-bevy/src/bin/editor-sdk-server.rs:432 | por verificar | SERVER: método privado del bin `editor-sdk-server`; extracción tipada pendiente. Mientras tanto, frontera entre procesos (NDJSON), no in-process. |
| 62 | EditorSdk.inspectRuntime | runtime_inspect — crates/editor-bevy/src/bin/editor-sdk-server.rs:443 | por verificar | SERVER: método privado del bin `editor-sdk-server`; extracción tipada pendiente. Mientras tanto, frontera entre procesos (NDJSON), no in-process. |
| 63 | EditorSdk.cancelRuntime | runtime_cancel — crates/editor-bevy/src/bin/editor-sdk-server.rs:750 | por verificar | SERVER: método privado del bin `editor-sdk-server`; extracción tipada pendiente. Mientras tanto, frontera entre procesos (NDJSON), no in-process. |
| 64 | EditorSdk.closeRuntime | runtime_close — crates/editor-bevy/src/bin/editor-sdk-server.rs:757 | por verificar | SERVER: método privado del bin `editor-sdk-server`; extracción tipada pendiente. Mientras tanto, frontera entre procesos (NDJSON), no in-process. |
| 65 | EditorSdk.exportScene | runtime_export — crates/editor-bevy/src/bin/editor-sdk-server.rs:765 | por verificar | SERVER: método privado del bin `editor-sdk-server`; extracción tipada pendiente. Mientras tanto, frontera entre procesos (NDJSON), no in-process. |
| 66 | EditorSdk.listScenes | list — crates/editor-application/src/scene_service.rs:529 | cubierta | Ejercido: SceneService::list("scenes") tras reabrir. |
| 67 | GameSdk.validateCompatibility | crates/editor-application/src/bin/editor-build-cli.rs:8 | retirada | Retirada in-process: igual que EditorSdk.validateCompatibility; sin invocación CLI no hay frontera que negociar. |
| 68 | GameSdk.planGame | execute_plan — crates/editor-application/src/doctor/game_build_cli.rs:777 | por verificar | CORE: núcleo tipado público (`build_game_plan`/`build_game`); recibos/diagnósticos por verificar en un consumidor. |
| 69 | GameSdk.buildGame | execute_build — crates/editor-application/src/doctor/game_build_cli.rs:244 | por verificar | CORE: núcleo tipado público (`build_game_plan`/`build_game`); recibos/diagnósticos por verificar en un consumidor. |
| 70 | GameSdk.playGame | execute_play — crates/editor-application/src/doctor/game_build_cli.rs:883 | por verificar | CLI: solo vía `game_build_cli::execute(Vec<String>)` (adaptador privado, serializa args); extracción del caso de uso pendiente. |
| 71 | GameSdk.stopGame | execute_terminate — crates/editor-application/src/doctor/game_build_cli.rs:1190 | por verificar | CLI: solo vía `game_build_cli::execute(Vec<String>)` (adaptador privado, serializa args); extracción del caso de uso pendiente. |
| 72 | GameSdk.gameStatus | execute_status — crates/editor-application/src/doctor/game_build_cli.rs:1092 | por verificar | CLI: solo vía `game_build_cli::execute(Vec<String>)` (adaptador privado, serializa args); extracción del caso de uso pendiente. |
| 73 | GameSdk.cancelGame | execute_terminate — crates/editor-application/src/doctor/game_build_cli.rs:1190 | por verificar | CLI: solo vía `game_build_cli::execute(Vec<String>)` (adaptador privado, serializa args); extracción del caso de uso pendiente. |
| 74 | GameSdk.exportGame | execute_export — crates/editor-application/src/doctor/game_build_cli.rs:1756 | por verificar | CLI: solo vía `game_build_cli::execute(Vec<String>)` (adaptador privado, serializa args); extracción del caso de uso pendiente. |
| 75 | GameSdk.verifyGame | execute_verify — crates/editor-application/src/doctor/game_build_cli.rs:1849 | por verificar | CLI: solo vía `game_build_cli::execute(Vec<String>)` (adaptador privado, serializa args); extracción del caso de uso pendiente. |
