---
id: TASK-643
title: Devolver el nivel-3 a victoria tras el barrido de TASK-636
status: To Do
assignee: []
created_date: '2026-12-28T01:09:24Z'
labels: []
dependencies: []
priority: high
ordinal: 643000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora del FAIL de acreditación de TASK-637 (QA-01). Nivel-3 pierde por lose_enemy score=3/4 ticks=55 en play-scene, replay y paquete intacto desde que TASK-636 (f7e88c0) aplicó el barrido relativo; en 77c103c (TASK-633) era 8/8. Diagnóstico ya probado en el oráculo: +1 espera inicial en el script gana 4/4 (ticks=76). Determinar la causa raíz (¿el barrido nuevo mata legítimamente al jugador en la trayectoria del script, o hay un falso positivo del barrido?) y aplicar la corrección mínima coherente: re-autorar el script con la espera extra (patrón TASK-633) si el contacto es legítimo, o corregir el barrido en gameplay-runtime si es falso positivo. No tocar los otros siete niveles si no hace falta.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La campaña completa vuelve a 8/8 en play-scene, replay y paquete intacto (validador 590 sin FAIL; window_interaction NOT_RUN declarado no cuenta como PASS).
- [ ] #2 La causa raíz queda escrita con evidencia (contacto legítimo del barrido o falso positivo corregido) y los tests de TASK-636 siguen verdes.
- [ ] #3 resultados-590.json regenerado sobre binarios de la revisión corregida y sin referencias a targets temporales ajenos.
<!-- AC:END -->
