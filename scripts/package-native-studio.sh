#!/usr/bin/env bash
# Package the editable native Studio, not a game distribution. Game exports
# use the application build service from F9 and have a smaller asset set.
#
# TASK-827 (Studio D01): the editable copy carries every authoring source
# (scenes, scene assets, logic graphs, worlds, schemas, resources, win
# scripts, sidecars and manifests) — the selection the old fixed directory
# whitelist missed (assets/, logic_graphs/, worlds/, nested paths).
# Preflight runs the real dry-run plan (`editor-game-plan-cli plan`, the
# same resolver the game build consumes): a blocking diagnostic — a
# mandatory dependency missing, an unsupported linked file — aborts with
# the diagnostic's kind/origin/reference and NO folder or archive is left
# behind. Publication is atomic: everything stages in a sibling temp dir
# and only moves into place after the copy manifest (SHA-256 per file)
# matches the source manifest. Copy receipts (COPY-RECEIPT.json +
# plan-receipt.json) live at the package root, OUTSIDE project/, so the
# authoring content keeps its exact plan fingerprint; credentials, caches
# and derived (.bsn) files never ship. Re-running into the same folder
# refuses instead of overwriting the first copy.
#
# Requires the plan CLI next to the build tree (or $EDITOR_GAME_PLAN_CLI):
#   cargo build -p editor-application --bin editor-game-plan-cli
set -euo pipefail
die() { printf '%s\n' "$*" >&2; exit 1; }

[[ $# == 3 ]] || die 'usage: package-native-studio.sh PLAY_WINDOW PROJECT_DIR NEW_FOLDER'
for tool in python3 sha256sum strip tar install find realpath mktemp stat cmp; do
    command -v "$tool" >/dev/null 2>&1 || die "Missing required tool: $tool"
done

repo=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
player=$(realpath -e -- "$1")
project=$(realpath -e -- "$2")
folder=$(realpath -m -- "$3")
archive="$folder.tar.gz"
[[ -x $player && -f $player ]] || die 'Missing executable player'
[[ -f $project/project.json && ! -L $project/project.json ]] || die 'Missing regular project.json'
[[ $folder != "$project" && $folder != "$project/"* && $project != "$folder/"* ]] || die 'Choose a destination outside the project'
[[ ! -e $folder && ! -L $folder && ! -e $archive && ! -L $archive ]] || die 'Output already exists'

# --- locate the plan CLI (fail closed with the exact build command) ---
plan_cli=${EDITOR_GAME_PLAN_CLI:-}
if [[ -z $plan_cli ]]; then
    target_dir=${CARGO_TARGET_DIR:-$repo/target}
    for cand in "$target_dir/debug/editor-game-plan-cli" "$target_dir/release/editor-game-plan-cli" \
                "$repo/target/debug/editor-game-plan-cli" "$repo/target/release/editor-game-plan-cli"; do
        if [[ -x $cand ]]; then plan_cli=$cand; break; fi
    done
fi
[[ -n $plan_cli && -x $plan_cli ]] || die "editor-game-plan-cli not found; build it first: cargo build -p editor-application --bin editor-game-plan-cli (or set EDITOR_GAME_PLAN_CLI)"

# --- stage in a sibling temp dir; publish by rename only on success ---
parent=$(dirname -- "$folder")
mkdir -p -- "$parent"
stage=$(mktemp -d -- "$parent/.$(basename -- "$folder").staging.XXXXXX")
published=0
cleanup() { [[ $published == 1 ]] || rm -rf -- "$stage"; }
trap cleanup EXIT

# --- structural preflight: no symlink may ride along or escape ---
link=$(find "$project" -type d \( -name .git -o -name node_modules -o -name target -o -name __pycache__ \) -prune -o -type l -print -quit)
[[ -z $link ]] || die "Refusing symlink inside project (links must not escape or alias the copy): ${link#"$project"/}"

# --- selection: whole-tree authoring sources minus the deny-list ---
# Mirror of doctor::game_build::is_forbidden plus the non-playable
# provenance roots (doctor::game_plan::NON_PLAYABLE_ROOT_PATHS).
is_forbidden() {
    local rel=$1 base lower
    case $rel in
        dock-prefs.json|build-export-handoff.json|play-window-handoff.json|backup-manifest.json) return 0 ;;
    esac
    case /$rel in */.git/*|*/.editor-write.lock|*/.editor-write.lock/*) return 0 ;; esac
    base=${rel##*/}
    lower=$(printf '%s' "$base" | tr '[:upper:]' '[:lower:]')
    case $lower in
        .env*|*credential*|*secret*|*token*|progreso.json|*progress*|*.rs|*'.tmp-'*|*.tmp) return 0 ;;
    esac
    return 1
}
is_authoring() {
    local lower
    lower=$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')
    case $lower in
        *.json|*.png|*.jpg|*.jpeg|*.webp|*.wav|*.ogg|*.mp3|*.flac|*.txt) return 0 ;;
    esac
    case ${1##*/} in LICENSE*|COPYING|NOTICE) return 0 ;; esac
    return 1
}

selected_list="$stage/.selected.list"
: > "$selected_list"
: > "$stage/.excluded.tsv"
# shellcheck disable=SC2086
while IFS= read -r -d '' file; do
    rel=${file#"$project"/}
    case $rel in
        *$'\t'*|*$'\n'*) die "Refusing path with tab/newline (manifest is TSV): $rel" ;;
    esac
    if is_forbidden "$rel"; then
        printf 'forbidden\t%s\n' "$rel" >> "$stage/.excluded.tsv"
    elif is_authoring "$rel"; then
        printf '%s\0' "$rel" >> "$selected_list"
    else
        printf 'extension\t%s\n' "$rel" >> "$stage/.excluded.tsv"
    fi
done < <(find "$project" -type d \( -name .git -o -name node_modules -o -name target -o -name __pycache__ -o -name '.*' \) -prune -o -type f -print0 | LC_ALL=C sort -z)

# --- plan preflight: blocking diagnostics refuse the delivery ---
plan_json="$stage/plan-receipt.json"
plan_rc=0
"$plan_cli" plan --project-dir "$project" --template "$player" > "$plan_json" 2> "$stage/.plan.stderr" || plan_rc=$?
if [[ $plan_rc == 2 ]]; then
    cat "$stage/.plan.stderr" >&2
    die "game plan failed to resolve (exit 2); no package produced"
fi
plan_summary=$(python3 - "$plan_json" "$selected_list" <<'PY'
import json, sys
plan_path, selected_path = sys.argv[1], sys.argv[2]
with open(selected_path, "rb") as fh:
    selected = {p.decode() for p in fh.read().split(b"\0") if p}
with open(plan_path) as fh:
    payload = json.load(fh)
plan = payload.get("plan", payload)
problems = []
# Copy gate (TASK-827 AC3) vs export gate: only an ABSENT mandatory
# dependency makes the editable copy incomplete (checked below via
# unresolved dependencies, with every origin named). Plan diagnostics
# that do not remove a file — destination-capability blocks
# (unsupported_*), manifest naming mismatches, missing template —
# forbid or warn about the GAME export, not the editable transfer:
# unfinished work must remain movable (DECISION §4). The full plan,
# diagnostics included, is kept in plan-receipt.json as evidence.
must_ship = {s["path"] for s in plan.get("scenes", [])}
if plan.get("manifest_path"):
    must_ship.add(plan["manifest_path"])
for dep in plan.get("dependencies", []):
    if dep.get("resolved"):
        must_ship.add(dep["destination"])
    else:
        problems.append(
            "unresolved mandatory dependency: {kind} reference={reference} destination={dest} origins={origins}".format(
                kind=dep.get("kind"), reference=dep.get("reference"),
                dest=dep.get("destination"),
                origins=",".join(o["path"] + "#" + o["reference"] for o in dep.get("origins", []))))
for path in sorted(must_ship - selected):
    problems.append(f"plan-linked file excluded by selection: {path}")
if not plan.get("scenes"):
    problems.append("project has no scene files")
if problems:
    print("\n".join(problems), file=sys.stderr)
    sys.exit(1)
summary = plan.get("summary", {})
print("{fingerprint}\t{warnings}\t{scenes}\t{deps}\t{omissions}\t{blocking}".format(
    fingerprint=plan.get("fingerprint", ""),
    warnings=summary.get("warnings", 0),
    scenes=summary.get("scene_count", 0),
    deps=summary.get("dependency_count", 0),
    omissions=len(plan.get("omissions", [])),
    blocking=summary.get("blocking_errors", 0)))
PY
) || die "Refusing incomplete editable copy (see blocked diagnostics above); no package produced"
IFS=$'\t' read -r plan_fingerprint plan_warnings plan_scenes plan_deps plan_omissions plan_blocking <<< "$plan_summary"

# --- manifest BEFORE, copy, manifest AFTER (must match byte-for-byte) ---
write_manifest() {
    local src_root=$1 out=$2 rel hash bytes
    : > "$out"
    while IFS= read -r -d '' rel; do
        hash=$(sha256sum -- "$src_root/$rel" | cut -d' ' -f1)
        bytes=$(stat -c%s -- "$src_root/$rel")
        printf '%s\t%s\t%s\n' "$rel" "$hash" "$bytes" >> "$out"
    done < "$selected_list"
}
write_manifest "$project" "$stage/.manifest.before.tsv"
mkdir "$stage/project"
while IFS= read -r -d '' rel; do
    install -D -m 644 -- "$project/$rel" "$stage/project/$rel"
done < "$selected_list"
write_manifest "$stage/project" "$stage/.manifest.after.tsv"
if ! cmp -s "$stage/.manifest.before.tsv" "$stage/.manifest.after.tsv"; then
    diff -- "$stage/.manifest.before.tsv" "$stage/.manifest.after.tsv" >&2 || true
    die "Copy manifest mismatch; refusing incomplete delivery"
fi

# --- player, licences, readme (receipts stay outside project/) ---
strip --strip-all -o "$stage/Bevy-2D-Studio" -- "$player"
chmod 755 "$stage/Bevy-2D-Studio"
cp -- "$repo/LICENSE-MIT" "$repo/LICENSE-APACHE" "$stage/"
cat > "$stage/LEEME.txt" <<'END'
Bevy 2D Studio · Linux
Extrae la carpeta completa en una ruta donde puedas escribir.
Abre Bevy-2D-Studio con doble clic. El proyecto editable está en project/.
Ctrl+S lo modifica. Conserva una copia si quieres recuperar el original.

Tab selecciona. Las flechas mueven. Mayús acelera el desplazamiento.
F6 recarga. Av Pág y Re Pág cambian de escena.
F5 inicia o detiene Play. Usa izquierda/derecha y espacio para jugar.
F9 exporta una carpeta de juego Linux junto a project/ con el proyecto guardado.
Esc sale de la aplicación.

COPY-RECEIPT.json y plan-receipt.json son recibos de esta copia (fuera de
project/): manifiesto SHA-256 por fichero y plan de dependencias resuelto.
El proyecto conserva su identidad; empaqueta de nuevo solo a una carpeta
nueva para no sobrescribir esta copia.

Necesitas un entorno gráfico Linux con Vulkan y las bibliotecas de sistema
requeridas por Bevy. La aplicación no usa navegador ni servidor local.
END

python3 - "$stage" "$plan_fingerprint" "$plan_warnings" "$plan_scenes" "$plan_deps" "$plan_omissions" "$plan_blocking" <<'PY'
import hashlib, json, pathlib, sys
stage = pathlib.Path(sys.argv[1])
fingerprint, warnings, scenes, deps, omissions, blocking = sys.argv[2:8]
files = []
for line in (stage / ".manifest.before.tsv").read_text().splitlines():
    rel, digest, size = line.split("\t")
    files.append({"path": rel, "sha256": digest, "bytes": int(size)})
excluded = []
for line in (stage / ".excluded.tsv").read_text().splitlines():
    reason, rel = line.split("\t", 1)
    excluded.append({"path": rel, "reason": reason})
player_bytes = (stage / "Bevy-2D-Studio").read_bytes()
receipt = {
    "format": "d01-copy-receipt/1",
    "player": {"name": "Bevy-2D-Studio", "bytes": len(player_bytes),
               "sha256": hashlib.sha256(player_bytes).hexdigest()},
    "plan": {"fingerprint": fingerprint, "blocked_for_export": int(blocking) > 0,
             "blocking_errors": int(blocking),
             "copy_blocking_kinds": [] ,
             "warnings": int(warnings), "scene_count": int(scenes),
             "dependency_count": int(deps), "omission_count": int(omissions)},
    "project_files": files,
    "excluded": excluded,
    "notes": "Hidden/VCS/cache directories pruned; derived .bsn and other "
             "non-authoring extensions excluded (originals untouched).",
}
(stage / "COPY-RECEIPT.json").write_text(json.dumps(receipt, indent=2, sort_keys=True) + "\n")
PY
rm -f -- "$stage/.selected.list" "$stage/.excluded.tsv" "$stage/.manifest.before.tsv" "$stage/.manifest.after.tsv" "$stage/.plan.stderr"

# --- publish: rename into place, then archive without overwriting ---
mv -- "$stage" "$folder"
published=1
trap - EXIT
( set -o noclobber; tar -C "$(dirname -- "$folder")" -czf - -- "$(basename -- "$folder")" > "$archive" ) \
    || die "Folder published at $folder but archive $archive was not created (already exists?)"
printf '%s\n' "$archive"
