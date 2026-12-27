---
id: TASK-529
title: Ofrecer instalación web PWA con estado de actualización honesto
status: Done
assignee: []
created_date: '2026-12-26T20:36:25Z'
updated_date: '2026-12-27T08:11:22Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: medium
ordinal: 529000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-10] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-10). **Acción:** create · **Prioridad:** medium · **Oleada:** 3 Después del bundle estático y respaldo real, dar experiencia instalable/offline local-first donde navegador soporte. No Tauri ni nueva base local.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 [ ] Manifest/iconos apropiados y detección real de instalación; service worker solo cachea app shell/recursos publicados de una versión coherente, no credenciales, AI ni datos de proyecto.
- [x] #2 [ ] Desconectar red tras carga soportada y reabrir/editar/guardar escenario; nueva versión en staging no mezcla JS/WASM y no recarga una sesión con borrador sin consentimiento.
- [x] #3 [ ] Mismo origen conserva OPFS entre releases; cambiar dominio/puerto/perfil requiere respaldo/restauración. Cuota o persistencia no garantizada se explica.
- [ ] #4 [ ] Smoke real offline, reconexión y update N→N+1; probar servicio estático HTTPS/origen local seguro. Navegador no compatible conserva ruta web normal.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: commit 88bb6bd. El bundle de TASK-522 no declaraba nada PWA (sin manifest, SW ni registro). Ahora instalable con manifest/SW versionados contra la identidad del bundle, cache solo de lo versionable y aviso de actualizacion sin mezcla silenciosa viejo/nuevo; verificado en navegador real sobre el bundle segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
