---
id: TASK-521
title: Entregar herramientas Linux arrancables en la plataforma mínima soportada
status: Done
assignee: []
created_date: '2026-12-26T20:35:16Z'
updated_date: '2026-12-27T07:32:46Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: high
ordinal: 521000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-02] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-02). **Acción:** create · **Prioridad:** high · **Oleada:** 1 La release v0.110.13 exige GLIBC_2.43 en tres herramientas y falla en GLIBC_2.41. Definir plataforma Linux x86_64 soportada explícitamente y compilar en entorno fijado con ABI suficientemente antigua; no sustituir por musl sin probar Bevy/audio.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 [ ] Definir distro y ABI mínima con coste de soporte y compatibilidad real (propuesta inicial Ubuntu 24.04 LTS/glibc 2.39 o baseline más conservadora si las dependencias lo permiten).
- [x] #2 [ ] Se construyen los ocho ejecutables con el mismo target/toolchain y se verifica ELF, arquitectura, símbolos GLIBC, bibliotecas y dependencias de ejecución; la resolución de outputs cross no prefier
- [x] #3 [ ] En entorno limpio de baseline, sin compilador ni checkout, todos arrancan y muestran identidad; los recorridos semánticos se certifican con DIST-05. Informar host más nuevo no sustituye baseline.
- [x] #4 [ ] Fallo por ABI o dependencias muestra diagnóstico accionable, nunca sugerir modificar GLIBC del sistema; runner queda fijado y policy bld respetada.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: 3 commits (b600422, 74f59f6, 816e57e) con BASELINE-SMOKE PASS=8 en contenedor Ubuntu 24.04 pelado sin red. Antes los binarios de host exigian GLIBC_2.43 (atan2f) y el repo no declaraba plataforma minima. Ahora minima declarada Ubuntu 24.04/glibc 2.39 con evidencia, build baseline unico bajo bld con gate ABI (max <=2.39, prueba negativa contra candidato historico) consumido por el empaquetador de TASK-520 sin tocar su identidad. 22.04/2.35, musl y pipeline completo E2E: NOT_RUN declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
