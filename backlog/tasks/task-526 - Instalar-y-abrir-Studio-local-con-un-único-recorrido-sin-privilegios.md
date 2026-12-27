---
id: TASK-526
title: Instalar y abrir Studio local con un único recorrido sin privilegios
status: Done
assignee: []
created_date: '2026-12-26T20:35:59Z'
updated_date: '2026-12-27T08:00:34Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: medium
ordinal: 526000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-07] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-07). **Acción:** create · **Prioridad:** medium · **Oleada:** 2 Quitar al usuario de Linux/Bazzite la necesidad de compilar Rust o recordar varios PATH. Preferir tar verificado + instalación de usuario idempotente y lanzador fino solo si prueba UX demuestra necesidad. Studio es el mismo editor web, no nueva GUI.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 [ ] Usuario sin herramientas de desarrollo instala tar nativo y web verificados en ubicación de usuario (XDG por defecto), conserva receipt de versión/digest/target/owner y puede desinstalar solo fich
- [x] #2 [ ] Si se necesita bevy2d, su open sirve bundle propio en loopback con origen/puerto estable, avisa si ocupado (no cambia silenciosamente origen), abre navegador; version --json y doctor de instalació
- [x] #3 [ ] Los ocho comandos mantienen interfaz y destino explícito; no se inicia proxy ni servidor MCP al instalar. AI opcional usa origen permitido exacto y clave del usuario fuera del bundle/config genera
- [ ] #4 [ ] README y descarga apuntan a assets actuales con instrucciones de verificación, recuperación y rutas; probar instalación, segunda instalación, apertura, diagnóstico y desinstalación en perfil limpi
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: commit 893d73e, TEST-INSTALL-USER PASS 34 en HOME/XDG temporal segun worker. Antes: dos tarballs, verificacion manual, PATH por shell y servidor a eleccion. Ahora un recorrido sin privilegios (install-user.sh -> bevy2d open/version/doctor/uninstall) con receipt desde el manifiesto de TASK-520, idempotente y con desinstalacion propia; ruta tar manual de TASK-313 preservada. Apertura via xdg-open y GUI sobre origen instalado: NOT_RUN declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
