#!/usr/bin/env bash
# Usage: clean-deb.sh <package.deb>
# Tauri puts a media plugin into every .deb. Sortwren plays no media, and the
# plugin contains about 30 packages that our list of licences does not have.
# This takes it out and makes the checksums and the size again. It stops when
# the package is not as expected, because then somebody has to look at it.
set -euo pipefail
umask 022

package=$1
plugin=usr/lib/Sortwren/gstreamer-1.0/libgsttauriasset.so
# Everything else that belongs in the package.
expected='^usr/(bin/sortwren|share/applications/Sortwren\.desktop|share/doc/sortwren/copyright|share/icons/hicolor/[^/]+/apps/sortwren\.png)$'

stop() {
  echo "${CI:+::error::}$1 See packaging/linux/clean-deb.sh." >&2
  exit 1
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$work/root
dpkg-deb --raw-extract "$package" "$root"

[ -f "$root/$plugin" ] || stop "Tauri's media plugin is not at $plugin in $package."
rm "$root/$plugin"
find "$root/usr/lib" -depth -type d -empty -delete

cd "$root"
files=$(find . -path ./DEBIAN -prune -o ! -type d -printf '%P\n' | LC_ALL=C sort)
unknown=$(grep -vE "$expected" <<< "$files" || true)
[ -z "$unknown" ] || stop "$package has files that nobody has reviewed: ${unknown//$'\n'/, }."
grep -qx usr/share/doc/sortwren/copyright <<< "$files" || stop "$package has no list of licences."
grep -q 'Licences of other software' usr/share/doc/sortwren/copyright || stop "The list of licences in $package is not the right file."

xargs -d '\n' md5sum <<< "$files" > DEBIAN/md5sums
size=$(xargs -d '\n' du --apparent-size --block-size=1K <<< "$files" | awk '{ sum += $1 } END { print sum }')
sed -i "s/^Installed-Size: .*/Installed-Size: $size/" DEBIAN/control
cd - > /dev/null

# Not the default of newer systems, which older ones cannot open.
dpkg-deb --root-owner-group -Zxz --build "$root" "$work/clean.deb" > /dev/null
cat "$work/clean.deb" > "$package"
echo "$package is ready."
