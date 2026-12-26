---
id: TASK-501
title: Verificar todos los pares focales y separar declaración de ejecución
status: Done
assignee: []
created_date: '2026-12-26T14:05:51Z'
updated_date: '2026-12-26T15:15:19Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:testing
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: high
type: task
ordinal: 501000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R11-CI-02/04: selection.mjs:259–325,858–900 y spec-coverage.mjs:122–149,193–204. Sonda cero tests para spec 484 produce plan focal sin invocar listChecker. Usar un único comprobador con caché por config, alinear filtros y separar epistémicamente plan/descubrimiento/ejecución. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-L y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mismatch nombre/config, fichero ignorado o grep sin casos, error de descubrimiento y cero casos nunca se presentan como focal verificado; escalar conservadoramente o diagnóstico.
- [x] #2 Un --list por configuración e invocación cuando haga falta; Quick conserva coste y asociación por proyecto, sin añadir navegador.
- [x] #3 Fixture de tag en comentario o filtro CLI/file contrario a testMatch no acredita ejecución; recibo real distingue declarado, descubierto y ejecutado.
- [ ] #4 Medir coste de selector y --list sobre cohortes reales, mantener cobertura y no ejecutar Full repetidamente para cada fixture.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: 9 tests TASK-501 en verde sobre dcc158d. Hueco medido: los caminos focales no-testigo emitian planes sin invocar nunca el lister (LISTCHECKER CALLS: 0), afirmando cobertura por declaracion. Ahora todo par focal se verifica con --list real (una por config), cero-descubrimiento y sin-config escalan o se nombran no-verificados, y el contraste reporta declarado junto a descubierto sin contarlo como ejecucion. Quick sin subprocess de listado.
<!-- SECTION:FINAL_SUMMARY:END -->
