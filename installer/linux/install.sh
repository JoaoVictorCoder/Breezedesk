#!/bin/sh
# Breezedesk for Linux: installs into your home folder (no root needed).
#
#   sh install.sh               install (or reinstall) and start Breezedesk
#   sh install.sh --uninstall   remove the program (your widgets are kept)
#   sh install.sh --no-start    install without starting it
#
# Files:
#   ~/.local/share/breezedesk/            the program
#   ~/.local/bin/breezedesk               launcher (also breezedesk-editor)
#   ~/.local/share/applications/          menu entries
#   ~/.local/share/icons/hicolor/         icon
#   ~/.config/breezedesk/widgets/         your widgets (never touched here)
set -eu

src="$(cd "$(dirname "$0")" && pwd)"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
case "$data" in /*) ;; *) data="$HOME/.local/share" ;; esac
dest="$data/breezedesk"
bin="$HOME/.local/bin"
apps="$data/applications"
icons="$data/icons/hicolor"
mime="$data/mime"

mode=install
start=1
wait_pid=""
while [ $# -gt 0 ]; do
  case "$1" in
    --uninstall) mode=uninstall ;;
    --update) mode=update ;;
    --no-start) start=0 ;;
    --wait) shift; wait_pid="${1:-}" ;;
    -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

refresh() {
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$apps" 2>/dev/null || true
  command -v update-mime-database >/dev/null 2>&1 && update-mime-database "$mime" 2>/dev/null || true
  command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$icons" 2>/dev/null || true
}

if [ "$mode" = uninstall ]; then
  if [ -x "$dest/breezedesk" ]; then "$dest/breezedesk" --quit >/dev/null 2>&1 || true; fi
  rm -rf "$dest"
  rm -f "$bin/breezedesk" "$bin/breezedesk-editor"
  rm -f "$apps/breezedesk.desktop" "$apps/breezedesk-editor.desktop"
  rm -f "$mime/packages/breezedesk.xml"
  rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/breezedesk.desktop"
  for s in 32 48 64 128 256; do rm -f "$icons/${s}x${s}/apps/breezedesk.png"; done
  rm -f "$icons/scalable/apps/breezedesk.svg"
  refresh
  echo "Breezedesk was removed. Your widgets are still in ${XDG_CONFIG_HOME:-$HOME/.config}/breezedesk."
  exit 0
fi

# An update is started by the running copy: let it close first.
if [ -n "$wait_pid" ]; then
  i=0
  while kill -0 "$wait_pid" 2>/dev/null && [ $i -lt 100 ]; do sleep 0.1; i=$((i + 1)); done
fi
if [ "$mode" = install ] && [ -x "$dest/breezedesk" ]; then
  "$dest/breezedesk" --quit >/dev/null 2>&1 || true
fi

mkdir -p "$dest" "$bin" "$apps" "$icons/scalable/apps" "$mime/packages"
# Copy to a temporary name and rename: a running binary can't be overwritten in place.
for f in breezedesk breezedesk-editor; do
  if [ -f "$src/$f" ]; then
    cp "$src/$f" "$dest/.$f.new"
    chmod 755 "$dest/.$f.new"
    mv -f "$dest/.$f.new" "$dest/$f"
  fi
done
for f in README.md CHANGELOG.md LICENSE breezedesk.svg install.sh; do
  if [ -f "$src/$f" ] && [ "$src" != "$dest" ]; then cp "$src/$f" "$dest/$f"; fi
done

ln -sf "$dest/breezedesk" "$bin/breezedesk"
if [ -f "$dest/breezedesk-editor" ]; then ln -sf "$dest/breezedesk-editor" "$bin/breezedesk-editor"; fi
if [ -f "$src/breezedesk.svg" ]; then cp "$src/breezedesk.svg" "$icons/scalable/apps/breezedesk.svg"; fi

cat > "$apps/breezedesk.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Breezedesk
GenericName=Desktop widgets
Comment=Lightweight widgets for your desktop
Exec=$dest/breezedesk %f
Icon=breezedesk
Terminal=false
Categories=Utility;
Keywords=widgets;desktop;clock;rainmeter;
MimeType=application/x-breezedesk-widget;
StartupNotify=false
Actions=Editor;Toggle;Quit;

[Desktop Action Editor]
Name=Widget editor
Exec=$dest/breezedesk --editor

[Desktop Action Toggle]
Name=Show/hide widgets
Exec=$dest/breezedesk --toggle

[Desktop Action Quit]
Name=Quit
Exec=$dest/breezedesk --quit
EOF

if [ -f "$dest/breezedesk-editor" ]; then
  cat > "$apps/breezedesk-editor.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Breezedesk Editor
Comment=Create and edit Breezedesk widgets
Exec=$dest/breezedesk-editor
Icon=breezedesk
Terminal=false
Categories=Utility;
EOF
fi

cat > "$mime/packages/breezedesk.xml" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-breezedesk-widget">
    <comment>Breezedesk widget package</comment>
    <glob pattern="*.breeze"/>
    <glob pattern="*.plume"/>
  </mime-type>
</mime-info>
EOF

refresh

case ":$PATH:" in
  *":$bin:"*) ;;
  *) [ "$mode" = install ] && echo "note: $bin is not in your PATH; the menu entry works anyway." ;;
esac

if [ "$start" = 1 ]; then
  # Detached, so closing this terminal doesn't close Breezedesk.
  if command -v setsid >/dev/null 2>&1; then
    setsid "$dest/breezedesk" >/dev/null 2>&1 < /dev/null &
  else
    nohup "$dest/breezedesk" >/dev/null 2>&1 < /dev/null &
  fi
fi

[ "$mode" = install ] && echo "Breezedesk is installed. Find it in your app menu, or run: breezedesk --help"
exit 0
