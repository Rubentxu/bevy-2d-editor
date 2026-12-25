---
id: TASK-385
title: Veredictos honestos para atlas-texture-set y webmcp-real-session
status: Done
assignee: []
created_date: '2026-12-25T02:47:04Z'
updated_date: '2026-12-25T09:19:56Z'
labels:
  - testing
  - area:testing
  - clase:task
  - oleada:post-audit
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 385000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Residuales declarados por TASK-329 al no poder declarar la cohorte full verde en corrida fresca: (1) atlas-texture-set falla igual en baseline sin los cambios de 329: el panel llama atlas_studio_set_texture_set, que nunca fue binding del puente; el spec debe alinearse con la superficie real (via __editorTest__/gateway segun corresponda tras la migracion de 329) o el panel debe exponer la accion, con evidencia de cual es la verdad. (2) webmcp-real-session x2 falla en existsSync(CHROME_151) antes de cargar la app: sin binario Chrome 151 en el entorno debe declararse NOT_RUN ambiental visible (patron TASK-332), nunca rojo opaco ni verde falso; con binario presente debe ejecutar de verdad. Criterio: ambos specs con veredicto honesto y reproducible en este entorno.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 atlas-texture-set pasa contra la superficie real o queda corregido a ella con evidencia
- [x] #2 webmcp-real-session sin Chrome 151 se declara NOT_RUN visible; con binario, ejecuta y pasa
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Bug real encontrado y corregido: wrappers atlas_studio_set/clear_texture_set nunca registrados en el puente (Apply siempre fallaba); spec reverificado 1 passed por supervision. webmcp-real-session NOT_RUN visible sin Chrome 151 (160/161 sondados sin la superficie)
<!-- SECTION:FINAL_SUMMARY:END -->
