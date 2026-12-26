#!/usr/bin/env bash
set -euo pipefail

input=$1
output=$2
root=$(mktemp -d "$RUNNER_TEMP/deb.XXXXXX")
dpkg-deb --raw-extract "$input" "$root/package"

# Tauri 2.13 ships this prebuilt plugin unconditionally. The viewer has no
# asset protocol or media player. Keep the upstream runner paths out of the deb.
plugin=usr/lib/AgentTrace/gstreamer-1.0/libgsttauriasset.so
if [[ ! -f "$root/package/$plugin" ]]; then
  cp "$input" "$output"
  exit 0
fi

mv "$root/package/$plugin" "$root/"
rmdir "$root/package/${plugin%/*}"
(
  cd "$root/package"
  find usr -type f -print0 | LC_ALL=C sort -z | xargs -0 md5sum > DEBIAN/md5sums
  size=$(du --apparent-size -ks usr | cut -f1)
  sed -i "s/^Installed-Size:.*/Installed-Size: $size/" DEBIAN/control
)
dpkg-deb --build --root-owner-group -Zgzip "$root/package" "$output"
