---
id: TASK-79
title: >-
  Overrides de instancia sin recorrido GUI: hijos invisibles y editar no crea
  override
status: Done
assignee: []
created_date: '2026-12-13T17:17:38Z'
updated_date: '2026-12-25T09:19:13Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 79000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Inventario 2026-12-13: PlaceInstance no materializa entidades hijas en doc.entities (processor.rs:602-621); jerarquia/inspector solo ven scene.entities, la prop instances solo alimenta badges. Editar un campo de hijo despacha SetComponentField sobre doc.entities y nunca crea UpsertOverride ni llama upsert_override_wasm (servicio sin caller); revertir si existe. try_rebind_wasm tampoco tiene boton. El tour promete overrides por instancia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Colocar una instancia por GUI y ver sus hijos seleccionables en jerarquia e inspector
- [x] #2 Editar un campo del hijo crea el override visible (indicador) y persiste tras guardar/recargar sin siembra manual
- [x] #3 Revertir el override y rehacerlo desde la GUI; boton Rebind donde la UI muestra huerfanos/stale
<!-- AC:END -->


## Notas de implementacion

- **Decision (2026-12-13, TASK-79)**: expansion frontend como vista, sin materializar en backend. Evidencia: la ruta de produccion (scene_session::apply_command -> processor::apply) usa ProcessorContext::empty(), asi que PlaceInstance no recibe el cuerpo del asset en el procesador, y su inversa es un RemoveInstance pelado sin snapshot. Materializar en doc.entities exigiria enhebrar el asset por sesion/kernel y por el comando y romperia el undo/redo simetrico. El modelo declara la instancia no-clon-profundo y effective_values ya proyecta asset+overrides en lectura. Al editar un hijo se crea un ComponentOverride real persistido en doc.instances, que es lo que serializa el guardado.
- **Evidencia**: spec task79 (3 passed: colocar por GUI muestra raiz e hijo seleccionables; editar crea el parche visible y persiste tras guardar/recargar; revert y recreacion; rebind recupera el parche huerfano). Regresion task31 (3 passed). Sin cambios de Rust ni de puente (upsert_override_wasm/try_rebind_wasm ya asignados).
- **Limitaciones preexistentes**: ninguna ruta puenteada ejecuta hoy la clasificacion resync tras cargar (el test de rebind aplica su forma exacta de salida sobre el snapshot vivo, documentado en el spec); ninguna superficie GUI crea relaciones Child (la siembra del asset en el spec usa el puente; colocar/editar/revertir/rebind son acciones de usuario reales).
- **Merge**: PR #282 squash (`e465d55`) en `origin/main`, tras rebase sobre el arreglo de foco de TASK-90 (#283) con CI 13/13.
