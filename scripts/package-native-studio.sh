#!/usr/bin/env bash
# Package the editable native Studio, not a game distribution. Game exports
# use the application build service from F9 and have a smaller asset set.
set -euo pipefail
die() { printf '%s\n' "$*" >&2; exit 1; }
[[ $# == 3 ]] || die 'usage: package-native-studio.sh PLAY_WINDOW PROJECT_DIR NEW_FOLDER'
repo=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
player=$(realpath -e -- "$1")
project=$(realpath -e -- "$2")
folder=$(realpath -m -- "$3")
archive="$folder.tar.gz"
[[ -x $player && -f $player ]] || die 'Missing executable player'
[[ -f $project/project.json && ! -L $project/project.json ]] || die 'Missing regular project.json'
[[ $folder != "$project" && $folder != "$project/"* ]] || die 'Choose a destination outside the project'
[[ ! -e $3 && ! -L $3 && ! -e $archive && ! -L $archive ]] || die 'Output already exists'
mkdir -p -- "$(dirname -- "$folder")"
mkdir -- "$folder"
strip --strip-all -o "$folder/Bevy-2D-Studio" -- "$player"
chmod 755 "$folder/Bevy-2D-Studio"
cp -- "$repo/LICENSE-MIT" "$repo/LICENSE-APACHE" "$folder/"
mkdir "$folder/project"
# Do not include receipt files, hidden paths, symlinks, local caches,
# binaries, editor backups or unrelated files from the developer machine.
(
    cd -- "$project"
    install -m 644 project.json "$folder/project/"
    if [[ -f campana.json && ! -L campana.json ]]; then
        install -m 644 campana.json "$folder/project/"
    fi
    for dir in scenes schemas resources scripts; do
        [[ -d $dir && ! -L $dir ]] || continue
        find "$dir" -name '.*' -prune -o -type f -print0 |
        while IFS= read -r -d '' file; do
            case "$file" in
                scenes/*.scene.json|schemas/*.schema.json|scripts/*.txt|resources/*.png|resources/*.json|resources/*.wav)
                    install -D -m 644 -- "$file" "$folder/project/$file" ;;
            esac
        done
    done
)
[[ -d $folder/project/scenes ]] || die 'Project has no scene files'
cat > "$folder/LEEME.txt" <<'END'
Bevy 2D Studio · Linux
Extrae la carpeta completa en una ruta donde puedas escribir.
Abre Bevy-2D-Studio con doble clic. El proyecto editable está en project/.
Ctrl+S lo modifica. Conserva una copia si quieres recuperar el original.

Tab selecciona. Las flechas mueven. Mayús acelera el desplazamiento.
F6 recarga. Av Pág y Re Pág cambian de escena.
F5 inicia o detiene Play. Usa izquierda/derecha y espacio para jugar.
F9 exporta una carpeta de juego Linux junto a project/ con el proyecto guardado.
Esc sale de la aplicación.

Necesitas un entorno gráfico Linux con Vulkan y las bibliotecas de sistema
requeridas por Bevy. La aplicación no usa navegador ni servidor local.
END
# Refuse to overwrite any existing archive, even if a concurrent run raced us.
( set -o noclobber; tar -C "$(dirname -- "$folder")" -czf - -- "$(basename -- "$folder")" > "$archive" )
printf '%s\n' "$archive"
