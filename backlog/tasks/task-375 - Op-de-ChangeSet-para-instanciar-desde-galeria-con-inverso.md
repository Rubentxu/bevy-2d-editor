---
id: TASK-375
title: Op de ChangeSet para instanciar desde galeria con inverso
status: Done
assignee: []
created_date: '2026-12-24T21:22:47Z'
updated_date: '2026-12-25T09:19:52Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 375000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-370/373 dejaron la instanciacion diferida con causa: las ops del ChangeSet son Command de documento (crates/editor-model/src/command.rs, parseadas en pending_change_set.rs) y gallery.instantiate en nativo escribe bytes canonicos al store y registros (install_kit_checked/install_generator_from_dir), para lo que no existe op. El panel de galeria ya declara el limite sin fingir el boton. Entrega: op tipada minima en editor-model para las clases de entrada reales (escena, kit, generador) con su procesador en editor-bevy, su inverso/undo por el patron existente de pending_change_set, y consumo en el panel proponiendo por el Workbench (nunca aplicar directo). Si una clase no es representable con seguridad, declararla fila a fila en vez de forzarla.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Instanciar una entrada de galeria desde su panel deja una propuesta en el Workbench con su op tipada
- [x] #2 Undo de la op restaura el estado previo (sin fichero/registro residual) probado en focal
<!-- AC:END -->
