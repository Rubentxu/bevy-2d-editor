---
id: TASK-589
title: Validar y solicitar un build de la sesión gráfica mediante WebMCP
status: To Do
assignee: []
created_date: '2026-12-27T14:56:18Z'
labels: []
dependencies:
  - TASK-581
  - TASK-587
priority: medium
ordinal: 589000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-12 · Respetar las capacidades del navegador y la acción que el usuario autoriza.
Catálogo WebMCP, adaptador de sesión y UI de consentimiento.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-196, TASK-385, TASK-407, TASK-498, TASK-499, TASK-508
Reutilizar webmcp-real-session.spec.ts. GUI y agente observan mismo resultado y el build se verifica en destino.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-12), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Navegador sin host ofrece plan local, Play integrado y preparación de entrada descargable según permisos. Nunca declara haber construido un ejecutable si solo produjo datos.
- [ ] #2 Con Studio vinculado, anunciar únicamente operaciones efectivas de la sesión. Confirmar destino y ejecución por separado, mostrar progreso y cancelar desde GUI. Identidad de proyecto y revisión en cada resultado.
- [ ] #3 Probar ida y vuelta por CDP real, cambio de proyecto, revocación y host desconectado. WebMCP ausente no interrumpe uso manual. Sin pruebas simuladas como aceptación real.
<!-- AC:END -->
