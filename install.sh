#!/usr/bin/env bash
# Compila e instala o applet para o usuário atual (sem sudo).
#   ./install.sh            compila (release) e instala em ~/.local
#   ./install.sh --remover  desinstala
set -euo pipefail
cd "$(dirname "$0")"

APPID=io.github.LucasCelli.cosmic-ext-applet-futebol
BIN_NAME=cosmic-ext-applet-futebol
PREFIX="${PREFIX:-$HOME/.local}"
BIN="$PREFIX/bin/$BIN_NAME"
DESKTOP="$PREFIX/share/applications/$APPID.desktop"
METAINFO="$PREFIX/share/metainfo/$APPID.metainfo.xml"
ICON="$PREFIX/share/icons/hicolor/scalable/apps/$APPID-symbolic.svg"

if [[ "${1:-}" == "--remover" ]]; then
    rm -f "$BIN" "$DESKTOP" "$METAINFO" "$ICON"
    echo "Removido. Dados locais (se quiser apagar):"
    echo "  ~/.config/cosmic/$APPID   ~/.cache/$APPID"
    exit 0
fi

# Ambiente de build local opcional (pkg-config/xkbcommon extraídos sem sudo).
if [[ -f .build-deps/env.sh ]]; then
    source .build-deps/env.sh
fi
export PATH="$HOME/.cargo/bin:$PATH"

cargo build --release --locked

install -Dm0755 "target/release/$BIN_NAME" "$BIN"
install -Dm0644 "data/$APPID-symbolic.svg" "$ICON"
install -Dm0644 "data/$APPID.metainfo.xml" "$METAINFO"
mkdir -p "$(dirname "$DESKTOP")"
# Caminho absoluto no Exec: o painel nem sempre tem ~/.local/bin no PATH.
sed "s#^Exec=.*#Exec=$BIN#" "data/$APPID.desktop" > "$DESKTOP"
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$PREFIX/share/applications" 2>/dev/null || true
fi

echo "Instalado: $BIN"
echo "Adicione em Configurações → Área de trabalho → Painel → Applets → Adicionar applet → Futebol Cosmic"
