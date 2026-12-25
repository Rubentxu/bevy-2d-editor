---
id: TASK-146
title: >-
  Informe de feedback de la demo: que fue facil, fricciones, carencias, bugs y
  propuestas
status: Done
assignee: []
created_date: '2026-12-16T14:54:19Z'
updated_date: '2026-12-25T09:19:18Z'
labels:
  - demo
  - ux
  - report
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-145
priority: high
type: task
ordinal: 146000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Consolida el diario de construccion (TASK-144) y el playtest (TASK-145) en un informe unico: (1) que resulto facil y bien resuelto; (2) fricciones de workflow ordenadas por impacto; (3) carencias (capacidades que el editor no ofrece para hacer un plataformas y su coste); (4) bugs confirmados con reproduccion; (5) UX/layout/perf en lo observado durante el uso real; (6) propuestas de mejora priorizadas (impacto/esfuerzo) listas para convertirse en tareas del backlog. El informe es el entregable; las propuestas no se implementan en esta tarea. Ubicacion: /tmp/demo-plataformas/informe-feedback.md + resumen en la ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Informe completo con las seis secciones y evidencia enlazada por hallazgo
- [x] #2 Propuestas priorizadas con impacto/esfuerzo, listas para crear tareas
<!-- AC:END -->

## Revision independiente (skill goldfish-review, anadida 2026-12-16)
- Antes de convertir propuestas en tareas: un revisor de contexto nuevo y solo lectura contrasta el informe (afirmaciones sin evidencia, severidades infladas, fricciones que son artefacto del procedimiento, contradicciones entre diario y playtest).
- Cada candidato se clasifica: KEEP_AS_IS / CORREGIR / EXPERIMENTO / ACEPTAR_RIESGO / FALTA_EVIDENCIA. Sin evidencia suficiente no se crea tarea de correccion; se deja como experimento o falta de evidencia.
- El diario de friccion (TASK-144) etiqueta cada hallazgo por principio UX (heuristicas clasicas) con pregunta falsable.

## Metodo ux-research + goldfish (anadido 2026-12-16)
- Estructura: objetivo -> intento (inicial vs asistido) -> contraste independiente del resultado -> mejoras.
- Hasta tres mejoras prioritarias destacadas, cada una con evidencia, consecuencia y comprobacion que la verificaria; el resto de hallazgos va catalogado con su certeza (observado/inferido/pendiente).
- Revision goldfish independiente antes de convertir propuestas en tareas (ver seccion previa): cada candidato KEEP_AS_IS/CORREGIR/EXPERIMENTO/ACEPTAR_RIESGO/FALTA_EVIDENCIA.

## Cierre (supervisor, 2026-12-16)
- Informe consolidado: examples/demo-plataformas/feedback/informe-feedback.md (21 hallazgos H-01..H-21, top-3 propuestas con comprobacion falsable, resto catalogado por impacto/esfuerzo; observado/inferido/pendiente distinguido).
- Revision goldfish independiente: examples/demo-plataformas/feedback/goldfish-review.md. Veredicto: sintoma central cierto, causalidad incompleta (faltan causas d gate/integrador en H-01; ruta GUI platformer-minimal por sampleLoader que ambos pases pasaron por alto; causa FPS refutada -> try_lock anidado en ports).
- TASKs creadas desde clasificaciones CORREGIR/EXPERIMENTO: 147 teclado en Play (a-e+foco), 148 abrir demo por GUI, 149 spike sensores posicionales, 150 primer frame Edit, 151 aviso reload, 152 cheatsheet honesto, 153 metricas FPS, 154 Enter en inspector, 155 import por lotes, 156 Open Logic destino, 157 drag entidades picking, 158 renombrar From Recipe, 159 spike actuator.translate.
- Sin tarea (KEEP_AS_IS): toolbar -10000px legacy deliberado (SS5.10); 'Import image...' en Scene ya funciona (SS5.14 refutado). Sin tarea (FALTA_EVIDENCIA): contador Scenes SS5.16 (una observacion; definir que cuenta antes de corregir).
- PLAYTEST.md archivado junto al informe en feedback/.
