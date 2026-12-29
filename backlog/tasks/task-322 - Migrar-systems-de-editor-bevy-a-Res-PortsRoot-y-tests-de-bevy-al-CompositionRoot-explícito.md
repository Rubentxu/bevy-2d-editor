---
id: TASK-322
title: >-
  Migrar systems de editor-bevy a Res<PortsRoot> y tests de bevy al
  CompositionRoot explícito
status: Done
assignee: []
created_date: '2026-12-24T16:29:33Z'
updated_date: '2026-12-25T09:19:35Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies:
  - TASK-278
references:
  - docs/audit-2026-12-architecture.md
priority: medium
type: task
ordinal: 322000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resto declarado de TASK-278 tras aterrizar 0ed3d87: la producción de editor-bevy ya lee el contenedor único solo vía ports_bridge (con PortsRoot Resource instalado), pero los systems reales (process_play_mode_request, process_hot_reload_requests) siguen resolviendo vía puente en vez de Res<PortsRoot>, y los tests de editor-bevy (23 ficheros en tests/ + cfg(test) en src) siguen usando register_editor_session/with_session_mut legacy. Migrar los systems a SystemParam Res<PortsRoot> verificando en runtime que Option<Res<..>> no cambia el comportamiento con la App nativa de playtest, y migrar los tests al root explícito. Entorno: los tests de editor-bevy requieren el shim ALSA (PKG_CONFIG_PATH al shim local, ver memoria del proyecto) para enlazar; sin él, cargo check --tests no es evidencia suficiente y debe declararse NOT_RUN.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Los systems de play-mode/hot-reload resuelven el root vía Res<PortsRoot> con comportamiento verificado en tests de bevy que enlazan (shim ALSA) o NOT_RUN declarado con el error exacto
- [x] #2 Ningún test de editor-bevy depende de register_editor_session legacy para funcionar; los que queden legacy están justificados uno a uno
<!-- AC:END -->
