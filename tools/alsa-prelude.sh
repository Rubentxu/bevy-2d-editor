# TASK-396: ALSA prelude for cargo stages linking alsa-sys (bevy audio).
# Source it (`. tools/alsa-prelude.sh`) from the stage shell: it exports
# PKG_CONFIG_PATH when alsa.pc is absent but the runtime lib is present,
# and registers the EXIT trap that removes the temp shim dir (preserved
# from the former inline preludes in contracts). No-op when alsa resolves.
if pkg-config --modversion alsa >/dev/null 2>&1; then
  echo "alsa: pkg-config finds alsa, no shim needed"
else
  SHIM=$(mktemp -d)
  trap 'rm -rf "$SHIM"' EXIT
  LIB=""
  for d in /usr/lib64 /usr/lib /lib64 /lib; do
    if [ -e "$d/libasound.so.2" ]; then LIB="$d/libasound.so.2"; break; fi
  done
  if [ -n "$LIB" ]; then
    ln -s "$LIB" "$SHIM/libasound.so"
    printf 'prefix=/usr\nexec_prefix=${prefix}\nlibdir=%s\nincludedir=${prefix}/include\n\nName: alsa\nDescription: shim for bevy tests (runtime lib present, -dev absent)\nVersion: 1.2.0\nLibs: -L${libdir} -lasound\nCflags: -I${includedir}\n' "$SHIM" > "$SHIM/alsa.pc"
    export PKG_CONFIG_PATH="$SHIM${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
    echo "alsa shim created: PKG_CONFIG_PATH=$SHIM (libasound.so -> $LIB)"
  else
    echo "WARN alsa: alsa.pc missing and no libasound.so.2 found in /usr/lib64 /usr/lib /lib64 /lib; alsa-sys will fail with the real error"
  fi
fi
