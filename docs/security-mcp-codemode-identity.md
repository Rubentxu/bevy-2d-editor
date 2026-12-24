# Seguridad MCP/Code Mode: identidad por caller y allowlist por defecto (TASK-305)

Residual Baja de `docs/audit-2026-12-security-perf.md` (2026-12-24):
MCP stdio sin identidad por caller y allowlist por defecto de Code
Mode incluyendo tools `external-write`. Este documento registra la
decisión; el código citado es el comportamiento vigente tras TASK-305.

## 1. MCP stdio: sin identidad por caller (decisión: no exigirla)

- El transporte es stdio (`rmcp` `transport-io`, sin HTTP ni auth):
  el proceso cliente es un hijo local que habla por stdin/stdout.
  No existe credencial, handshake de identidad ni concepto de
  caller en ese transporte, y añadirlo sería un sistema nuevo
  (transporte autenticado), no un arreglo de este residual.
  **Decisión: no se exige identidad por caller en MCP stdio.**
- `required_permission` (`project.read` / `project.write` /
  `project.external-write`, derivado del efecto del pasaporte) es
  **annotation advisory**: aparece en `discover`/`describe` y en las
  descripciones de tools para que el cliente declare qué necesita,
  pero nada lo hace cumplir por caller. La declaración honesta vive
  en el doc del binario y del flag `--project-dir` de
  `editor-mcp-server` (TASK-305 la refuerza citando este documento).
- La frontera real sigue siendo el confinamiento de arranque:
  `--project-dir` es la raíz autorizada única; el store rechaza
  rutas absolutas y escapes `..`, y un `project_dir` suministrado
  por el caller debe coincidir con el de arranque. Quien puede
  hablar stdio con el proceso hereda esa autorización — por eso el
  proceso debe lanzarse solo para proyectos que el operador acepta.
- Refuerzos que sí se hacen cumplir: `--read-only` rechaza todo
  tool cuyo efecto no sea `read` y falla cerrado ante un tool sin
  pasaporte (TASK-302); caps de 1 MiB (`scene.save`) y 8 MiB
  (replay) y paginación acotada. En Code Mode, el bridge host-side
  añade allowlist por programa, confinamiento de rutas y
  presupuesto de llamadas antes de reenviar nada al MCP.

Si en el futuro se necesita identidad por caller, el paso es un
transporte con autenticación real (fuera de alcance aquí); no se
simula identidad sobre stdio.

## 2. Code Mode: external-write fuera de la allowlist por defecto

Antes: sin `--allow-tool`, el default era la derivación completa
del catálogo (78 tools), incluidas las de efecto
`external-write` — escrituras al filesystem nativo del proyecto
fuera del proceso.

Ahora (`editor-code-mode`, TASK-305): el default filtra por el
efecto del pasaporte — sin ninguna lista a mano en el binario —
y excluye las tools `external-write`. El default efectivo queda
en 33 tools (efecto `read`/`write`); las 45 excluidas son:

`anim.assign`, `anim.clip_remove`, `anim.clip_rename`,
`anim.clip_upsert`, `anim.marker_add`, `anim.marker_remove`,
`asset.add_entity`, `asset.create`, `asset.erase_tile`,
`asset.import`, `asset.paint_tile`, `component.add`,
`component.remove`, `component.set_field`,
`component.set_field_multiple`, `entity.create`, `entity.delete`,
`entity.rename`, `entity.reparent`, `instance.place`,
`instance.remove`, `logic.add_node`, `logic.apply_command`,
`logic.bind`, `logic.connect`, `logic.create`,
`logic.disconnect`, `logic.remove_node`, `logic.set_node_field`,
`logic.unbind`, `rig.add_instance`, `rig.create`,
`rig.edit_clip_rotation_key`, `rig.generate_walk_clip`,
`rig.select_instance`, `rig.set_active_clip`,
`rig.set_active_skin`, `rig.set_bone_rotation`,
`rig.set_bone_translation`, `rig.set_ik_target`,
`rig.set_instance_bone_rotation`, `rig.set_vertex_weight`,
`scene.create`, `scene.rename`, `scene.save`.

Opt-ins explícitos que devuelven escritura (programas confiados):

- `--allow-external-write` (nuevo en TASK-305): restaura el
  default completo derivado (78 tools). Es un flag de invocación
  del operador/host, nunca algo que el programa en sandbox pueda
  pedir; el envelope de cada run expone `allow_external_write`
  junto a la `allowlist` efectiva.
- `--allow-tool <tool>` repetido (mecanismo preexistente): si se
  da cualquiera, reemplaza el default por completo; nombrar ahí
  una tool `external-write` es opt-in por tool, sin el flag.

Migración: una invocación confiado que escribía apoyándose solo
en el default ahora debe pasar `--allow-external-write` o nombrar
sus tools con `--allow-tool`. Los tests de provider ignorados del
repo que escriben (composed, measurement, path-escape,
sdk-bundle) ya pasan el opt-in explícito. `derived_codemode_tools`
en `editor-protocol` sigue siendo la derivación completa del
catálogo (paridad intacta); el filtro por efecto vive en el
binario de Code Mode.

## 3. Verificación (TASK-305)

- `code_mode` no-ignored: 5/5 (fail-closed ×2 + allowlist
  derivada sin external-write + opt-in restaura el set completo +
  `--allow-tool` explícito). Los 11 de provider siguen `ignored`
  (sin servidor OpenSandbox local en esta verificación).
- `mcp_stdio`: 8/8 (el binario solo cambia su doc; protocolo y
  confinamiento intactos).
- `capability_passport` (editor-protocol): 8/8.
- Grep de la allowlist por defecto: sin tools `external-write`
  (default 33 vs. opt-in 78 medidos sobre el binario real).
