#!/usr/bin/env bash
# Builds the Linux release file in dist/ (next to the Windows files, if any):
#   Breezedesk-linux-ARCH.tar.gz         breezedesk/ folder with install.sh
#   Breezedesk-linux-ARCH.tar.gz.sha256  its checksum (checked by the updater)
#
# Usage: scripts/package-linux.sh [path/to/release/dir] [arch]
# (defaults: target/release and the machine's arch)
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
bin="${1:-$root/target/release}"
arch="${2:-$(uname -m)}"
dist="$root/dist"
name="Breezedesk-linux-$arch.tar.gz"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
pkg="$tmp/breezedesk"
mkdir -p "$pkg" "$dist"
install -m755 "$bin/breezedesk" "$pkg/breezedesk"
if [ -f "$bin/breezedesk-editor" ]; then
  install -m755 "$bin/breezedesk-editor" "$pkg/breezedesk-editor"
else
  echo "note: no editor in $bin, packaging without it" >&2
fi
strip "$pkg"/breezedesk* 2>/dev/null || true
install -m755 "$root/installer/linux/install.sh" "$pkg/install.sh"
cp "$root/installer/linux/breezedesk.svg" "$root/README.md" "$root/CHANGELOG.md" "$root/LICENSE" "$pkg/"

tar -C "$tmp" -czf "$dist/$name" --owner=0 --group=0 breezedesk
(cd "$dist" && sha256sum "$name" > "$name.sha256")
ls -l "$dist/$name"*
