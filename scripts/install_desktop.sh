#!/usr/bin/env bash
# Install the FORMO · 方墨 launcher + icons for the current user (Linux).
# On Wayland/GNOME the dock and app-grid icon come from the .desktop entry
# and the hicolor icon theme — setWindowIcon alone is not enough.
#
# It also registers branded *document* icons for the file types FORMO · 方墨
# works with (.fm / .igz / .dae / .skp) via a freedesktop MIME package. This is
# purely cosmetic: it makes the file manager show the icons, it does NOT
# change which program opens those files.
#
#   scripts/install_desktop.sh              install
#   scripts/install_desktop.sh --uninstall  remove everything it installed
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

APPS="$HOME/.local/share/applications"
ICONS_HICOLOR="$HOME/.local/share/icons/hicolor"
MIME_DIR="$HOME/.local/share/mime"
MIME_PKG="$MIME_DIR/packages/formo.xml"
APP_SIZES=(16 32 48 64 128 256 512)
# freedesktop MIME icon names for each document type (see resources/mime).
MIME_ICONS=(application-x-formo model-vnd.collada+xml application-vnd.sketchup.skp)

refresh_caches() {
  command -v update-desktop-database >/dev/null && \
    update-desktop-database "$APPS" 2>/dev/null || true
  command -v update-mime-database >/dev/null && \
    update-mime-database "$MIME_DIR" 2>/dev/null || true
  command -v gtk-update-icon-cache >/dev/null && \
    gtk-update-icon-cache -f "$ICONS_HICOLOR" 2>/dev/null || true
}

if [[ "${1:-}" == "--uninstall" ]]; then
  rm -f "$APPS/formo.desktop" "$MIME_PKG"
  for size in "${APP_SIZES[@]}"; do
    rm -f "$ICONS_HICOLOR/${size}x${size}/apps/formo.png"
  done
  for name in "${MIME_ICONS[@]}"; do
    find "$ICONS_HICOLOR" -name "${name}.png" -path '*/mimetypes/*' -delete 2>/dev/null || true
  done
  refresh_caches
  echo "FORMO · 方墨 desinstalado del lanzador."
  exit 0
fi

# ── Launcher ────────────────────────────────────────────────────────────────
mkdir -p "$APPS"
# Point Exec at this checkout's venv + main.py.
sed "s|^Exec=.*|Exec=$ROOT/venv/bin/python $ROOT/main.py %f|" \
    "$ROOT/packaging/formo.desktop" > "$APPS/formo.desktop"

# ── Application icon (dock / app grid) ──────────────────────────────────────
for size in "${APP_SIZES[@]}"; do
  dir="$ICONS_HICOLOR/${size}x${size}/apps"
  mkdir -p "$dir"
  cp "$ROOT/resources/icons/formo_${size}.png" "$dir/formo.png"
done
# The scalable SVG too, since 2026-08-07 there is one: a theme that prefers
# scalable gets it crisp at any size the shell asks for, instead of upscaling
# the 512 PNG.
if [ -f "$ROOT/resources/icons/formo.svg" ]; then
  mkdir -p "$ICONS_HICOLOR/scalable/apps"
  cp "$ROOT/resources/icons/formo.svg" "$ICONS_HICOLOR/scalable/apps/formo.svg"
fi

# ── Document icons for .fm / .igz / .dae / .skp ───────────────────────────────────
# Copy the hicolor mimetype PNGs and register the MIME package so the file
# manager paints the branded icon on those files.
HICOLOR_SRC="$ROOT/resources/icons/hicolor"
if [ -d "$HICOLOR_SRC" ] && [ -f "$ROOT/resources/mime/formo.xml" ]; then
  cp -r "$HICOLOR_SRC/." "$ICONS_HICOLOR/"
  mkdir -p "$(dirname "$MIME_PKG")"
  cp "$ROOT/resources/mime/formo.xml" "$MIME_PKG"
fi

refresh_caches

# ── Default opener: double-click opens FORMO · 方墨 ────────────────────────────
# .fm and .igz are our own format; .skp now opens natively (openskp backend), so both
# get FORMO · 方墨 as the default handler. .dae stays "Open with" only — we do
# not steal it from Blender & friends.
if command -v xdg-mime >/dev/null; then
  xdg-mime default formo.desktop application/x-formo 2>/dev/null || true
  xdg-mime default formo.desktop application/vnd.sketchup.skp 2>/dev/null || true
fi

echo "FORMO · 方墨 instalado en el lanzador. Búscalo como 'FORMO · 方墨'."
echo "Doble clic en .fm, .igz y .skp abre FORMO · 方墨; .dae queda en 'Abrir con'."
