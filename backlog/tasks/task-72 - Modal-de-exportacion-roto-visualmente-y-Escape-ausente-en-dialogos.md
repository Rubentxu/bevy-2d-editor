---
id: TASK-72
title: Modal de exportacion roto visualmente y Escape ausente en dialogos
status: Done
assignee: []
created_date: '2026-12-13T08:39:58Z'
updated_date: '2026-12-25T09:19:12Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 72000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX automatizado 2026-12-13 (/tmp/ux-walkthrough.md, capturas /tmp/ux-shots/): el modal Export Rust se renderiza como bloque blanco al final de pagina, botones pegados, fuente vacia a 1,5 s y sin avisos ni alcance; Escape no cierra ni Export ni ImportDialog. TASK-71 cubre rol/testid/navegacion de avisos; esta tarea cubre el render y el cierre por teclado de ambos dialogos.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El modal de exportacion se renderiza como dialogo centrado y usable (codigo legible, botones separados, avisos visibles) a 1280x720 y en ventana estrecha
- [x] #2 Escape cierra Export e ImportDialog y devuelve el foco al elemento que los abrio
- [x] #3 Sin seleccion que exportar o con errores, el modal lo dice en texto visible en lugar de quedarse en blanco
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-72)**: causa raiz del render: ExportRustModal usaba clases CSS inexistentes (modal-overlay/modal-content/modal-actions/export-source sin definir), montando un div estatico al final de pagina; ahora usa el patron compartido dialog-overlay/dialog con bloque acotado .export-dialog en styles.css (ancho min(720px, 100vw-32px), scroll interno, textarea mono). Escape+foco: extension aditiva opcional de useDialogKeyboard (guarda el enfocado al montar, restaura al desmontar, openerRef con prioridad; sin cambio para llamantes actuales); ImportDialog gana listener Escape a nivel documento, foco inicial y retorno a su opener (ProjectAssetBrowser); Export vuelve al trigger del menu File porque el item se desmonta al cerrar. Estados: error role=alert visible y «Nothing to export…» si la fuente viene vacia.
- **Evidencia**: reproducción inicial a 1280x720 y 420x700 con bounding boxes y captura (overlay static en y=532, dialogo 1280x164 pegado abajo, botones pegados; Escape en Import no cerraba). Spec task72 5 passed (centrado ≤24px, botones disjuntos, sin overflow estrecho, Escape+foco en ambos, textos de error/vacio forzados via puente documentado en el spec); regresiones TASK-71, TASK-76 y TASK-42 (16) verdes; tsc/eslint/prettier limpios en lo tocado. CI 13/13 en PR #275 (flake F7 de TASK-42 en el primer intento, ajena; verde al relanzar solo ese job).
- **Residuales**: el foco de Export vuelve al trigger del menu File y no al item pulsado (el item se desmonta; no puede recibir foco). Ajuste de una linea en el spec de TASK-71 (descartar banner de bienvenida antes de abrir) incluido en este PR.
- **Merge**: PR #275 squash (`ca262de`) en `origin/main`.
