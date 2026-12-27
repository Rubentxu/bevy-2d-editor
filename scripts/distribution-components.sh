#!/usr/bin/env bash
# distribution-components.sh — lista unica de componentes de
# distribucion (TASK-604, L17-07).
#
# Fuente unica de la lista de binarios que viajan en el tarball nativo
# y que el manifiesto declara con huella. La consumen, en este orden:
#   * scripts/package-release.sh  (empaqueta exactamente estos bytes)
#   * scripts/install-user.sh     (verifica/detecta huecos contra el
#                                  manifiesto del candidato y vende
#                                  este fichero en el payload)
#   * bevy2d instalado            (scripts/bevy2d-launcher.sh: doctor,
#                                  rollback y delegacion de los
#                                  comandos de juego; importa la copia
#                                  vendorizada en el payload)
# Cada script conserva una copia de reserva identica de estas listas
# para operar cuando se ejecuta como fichero suelto (copia instalada
# anterior a TASK-604, payloads antiguos); la prueba de consumo
# scripts/test-clean-install-consumer-604.sh verifica que las tres
# copias concuerdan con este fichero.
#
# DIST_TOOLS: herramientas enlazadas en el bin-dir del usuario.
# DIST_TEMPLATE_BINS: plantilla de jugador precompilada `play-window`
# (binario de editor-bevy, TASK-575/598): editor-build-cli la copia
# como `player` en cada carpeta de juego y soporta catalogos de
# campana (--campaign). Viaja en bin/ junto a editor-build-cli y se
# enlaza tambien en el bin-dir para jugar campanas directamente.
# DIST_PAYLOAD_BINARIES: todo lo que el tarball nativo debe contener
# y CANDIDATE-MANIFEST.json declarar con version/huella.
# shellcheck disable=SC2034  # variables consumidas por quien sourcea este fichero
DIST_TOOLS=(ai-proxy editor-code-mode editor-doctor-cli editor-mcp-server
            editor-playtest-cli editor-scene-cli editor-sdk-server play-scene
            editor-build-cli)
DIST_TEMPLATE_BINS=(play-window)
DIST_PAYLOAD_BINARIES=("${DIST_TOOLS[@]}" "${DIST_TEMPLATE_BINS[@]}")
DIST_BUILD_CLI="editor-build-cli"
DIST_TEMPLATE_NAME="play-window"
