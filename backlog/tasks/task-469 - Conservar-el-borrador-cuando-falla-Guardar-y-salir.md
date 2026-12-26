---
id: TASK-469
title: Conservar el borrador cuando falla Guardar y salir
status: In Progress
assignee: []
created_date: '2026-12-26T09:48:57Z'
updated_date: '2026-12-26T09:51:54Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: high
type: task
ordinal: 469000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-A · TASK-28, TASK-122. useCodeFiles.save, CodeEditor y App. La continuación solo se autoriza tras confirmar el borrador activo. Revisar guardar.patch. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado A y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un rechazo, una excepción o editor no registrado mantienen diálogo, texto y destino con una causa visible
- [ ] #2 Un cambio durante la escritura impide salir y conserva la diferencia frente al texto realmente guardado. Probar también el retorno al texto anterior y dos guardados solapados
- [ ] #3 Guardar correctamente navega una vez y conserva el texto al reabrir. Ctrl+S informa de fallos sin rechazo sin tratar. Verificar en navegador
<!-- AC:END -->
