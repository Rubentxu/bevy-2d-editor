---
id: TASK-500
title: Preparar descubrimiento de Playwright reproducible desde checkout frío
status: In Progress
assignee: []
created_date: '2026-12-26T14:05:42Z'
updated_date: '2026-12-26T14:06:26Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:testing
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: high
type: task
ordinal: 500000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R11-CI-01: full.pipeline.kts:16–18,108–114 y playwright-discovery.mjs:60–68. Discovery corre antes de instalar frontend y npx puede no usar dependencias lockeadas. Reusar helper existente y binario local sin descarga implícita. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-K y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Checkout frío con dependencias disponibles instala desde lock antes de discovery; caliente no reinstala.
- [ ] #2 Binario ausente/fallo al listar produce diagnóstico, nunca adquisición implícita ni falso PASS.
- [ ] #3 Quick intacto y Full conserva inventario, auditorías y resto de gates; medir cold/warm por separado.
<!-- AC:END -->
