#!/bin/sh
# TASK-348: shim pkg-config mínimo para ALSA en máquinas con el runtime
# (libasound.so.2) pero sin el paquete -devel (paquete alsa.pc + libasound.so).
#
# alsa-sys (vía cpal/bevy_audio, sin feature use-bindgen) solo necesita que
# `pkg-config --exists alsa` tenga éxito y que el enlazador encuentre
# -lasound; no compila contra cabeceras. Este script genera ambos en
# target/alsa-shim/ (directorio ignorado por git, dentro del repo):
#
#   target/alsa-shim/pkgconfig/alsa.pc
#   target/alsa-shim/lib/libasound.so -> libasound.so.2 del sistema
#
# Uso:
#   tools/alsa-shim.sh                      # genera el shim (idempotente)
#   eval "$(tools/alsa-shim.sh)"            # además exporta PKG_CONFIG_PATH
#
# Con .cargo/config.toml ([env] PKG_CONFIG_PATH relativo) los builds de
# cargo encuentran el shim sin variables manuales una vez generado; el
# export es para otros consumidores de pkg-config. Si el sistema ya tiene
# un alsa.pc real (alsa-lib-devel / libasound2-dev instalados), el script
# no genera nada y el shim es innecesario.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
shim_dir="$root/target/alsa-shim"
pc_dir="$shim_dir/pkgconfig"
lib_dir="$shim_dir/lib"

if ! command -v pkg-config >/dev/null 2>&1; then
    echo "alsa-shim: no se encuentra 'pkg-config'; instálalo (Fedora: pkgconf-pkg-config, Debian: pkg-config)." >&2
    exit 1
fi

# ¿Ya resuelve alsa el sistema (real -devel o shim previo en la ruta)?
if pkg-config --exists alsa 2>/dev/null; then
    echo "alsa-shim: alsa.pc ya resuelve ($(pkg-config --modversion alsa)); shim innecesario." >&2
    case ":${PKG_CONFIG_PATH:-}:" in
        *":$pc_dir:"*) echo "# PKG_CONFIG_PATH ya incluye $pc_dir" ;;
        *) echo "# sin cambios en PKG_CONFIG_PATH" ;;
    esac
    exit 0
fi

# Localizar la librería runtime del sistema (sin rutas de esta máquina a mano).
soname=$(ldconfig -p 2>/dev/null | awk '/libasound\.so\.2[[:space:]]/{print $NF; exit}')
if [ -z "$soname" ] || [ ! -e "$soname" ]; then
    for cand in /usr/lib64/libasound.so.2 /lib64/libasound.so.2 /usr/lib/libasound.so.2 /lib/libasound.so.2; do
        if [ -e "$cand" ]; then soname=$cand; break; fi
    done
fi
if [ -z "$soname" ] || [ ! -e "$soname" ]; then
    echo "alsa-shim: no se encuentra libasound.so.2; instala alsa-lib-devel (Fedora: dnf install alsa-lib-devel) o libasound2-dev (Debian/Ubuntu)." >&2
    exit 1
fi

# Versión cosmética (alsa-sys no exige versión mínima): rpm/dpkg si existen.
version=""
if command -v rpm >/dev/null 2>&1; then
    version=$(rpm -q --qf '%{VERSION}\n' alsa-lib 2>/dev/null | head -n 1 || true)
fi
if [ -z "$version" ] && command -v dpkg-query >/dev/null 2>&1; then
    version=$(dpkg-query -W -f '${Version}' libasound2 2>/dev/null || true)
fi
[ -n "$version" ] || version="1.2.0"

mkdir -p "$pc_dir" "$lib_dir"
ln -sf "$soname" "$lib_dir/libasound.so"
cat > "$pc_dir/alsa.pc" <<EOF
prefix=/usr
exec_prefix=\${prefix}
libdir=$lib_dir
includedir=\${prefix}/include

Name: alsa
Description: Advanced Linux Sound Architecture (shim TASK-348: solo enlace, sin cabeceras -devel)
Version: $version
Libs: -L\${libdir} -lasound
Libs.private: -lpthread -ldl -lm
Cflags: -I\${includedir}
EOF

echo "alsa-shim: generado $pc_dir/alsa.pc (libasound $version -> $soname)" >&2
case ":${PKG_CONFIG_PATH:-}:" in
    *":$pc_dir:"*) echo "# PKG_CONFIG_PATH ya incluye $pc_dir" ;;
    *) printf 'export PKG_CONFIG_PATH="%s${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"\n' "$pc_dir" ;;
esac
