#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
ICON_DIR="${HOME}/.local/share/icons/hicolor/scalable/apps"

echo "==> Building gamerun and gamerun-gui (release)..."
cargo build --release --manifest-path "${SCRIPT_DIR}/Cargo.toml" --workspace

echo "==> Installing binaries to ${BIN_DIR}..."
mkdir -p "${BIN_DIR}"
install -m 0755 "${SCRIPT_DIR}/target/release/gamerun" "${BIN_DIR}/gamerun"
install -m 0755 "${SCRIPT_DIR}/target/release/gamerun-gui" "${BIN_DIR}/gamerun-gui"

echo "==> Installing icon to ${ICON_DIR}/gamerun-gui.svg..."
mkdir -p "${ICON_DIR}"
install -m 0644 "${SCRIPT_DIR}/assets/gamerun-gui.svg" "${ICON_DIR}/gamerun-gui.svg"

echo "==> Installing desktop entry to ${APP_DIR}/gamerun-gui.desktop..."
mkdir -p "${APP_DIR}"
sed "s|^Exec=gamerun-gui$|Exec=${BIN_DIR}/gamerun-gui|" \
    "${SCRIPT_DIR}/assets/gamerun-gui.desktop" > "${APP_DIR}/gamerun-gui.desktop"

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "${HOME}/.local/share/icons/hicolor" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${APP_DIR}" >/dev/null 2>&1 || true
fi

echo "==> Installation complete!"
echo "    CLI:           ${BIN_DIR}/gamerun"
echo "    GUI:           ${BIN_DIR}/gamerun-gui"
echo "    Icon:          ${ICON_DIR}/gamerun-gui.svg"
echo "    Desktop entry: ${APP_DIR}/gamerun-gui.desktop"

case ":${PATH}:" in
    *":${BIN_DIR}:"*) ;;
    *)
        echo ""
        echo "NOTE: ${BIN_DIR} is not currently in your PATH."
        echo "Add the following to your shell profile (~/.bashrc, ~/.zshrc, etc.):"
        echo "  export PATH=\"\${HOME}/.local/bin:\${PATH}\""
        ;;
esac
