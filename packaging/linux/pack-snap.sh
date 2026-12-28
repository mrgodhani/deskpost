#!/usr/bin/env bash
# Makes the snap from the .deb, so that both have the same program.
#   packaging/linux/pack-snap.sh <package.deb> <folder for the snap>
# It needs dpkg-deb and snap. Only our own files go in: the browser engine and
# GTK come from the snap gnome-46-2404, which offers its own source code.
set -euo pipefail

[ $# = 2 ] || { echo "Usage: $0 <package.deb> <folder for the snap>" >&2; exit 2; }
deb=$(realpath "$1") out=$(realpath "$2") here=$(cd "$(dirname "$0")" && pwd)

stop() {
  echo "${CI:+::error::}$1 See packaging/linux/pack-snap.sh." >&2
  exit 1
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$work/root
mkdir -p "$root/meta/gui" "$root/bin"
dpkg-deb -x "$deb" "$work/deb"
version=$(dpkg-deb -f "$deb" Version)

install -Dm755 "$work/deb/usr/bin/sortwren" "$root/usr/bin/sortwren"
install -Dm644 "$work/deb/usr/share/doc/sortwren/copyright" "$root/usr/share/doc/sortwren/copyright"
install -m755 "$here/snap/start.sh" "$root/bin/start.sh"
sed "s/@VERSION@/$version/" "$here/snap/snap.yaml" > "$root/meta/snap.yaml"
install -m644 "$here/snap/snapshots.yaml" "$root/meta/snapshots.yaml"
install -m644 "$here/snap/sortwren.desktop" "$root/meta/gui/sortwren.desktop"
install -m644 "$here/../../src-tauri/icons/icon.png" "$root/meta/gui/icon.png"
chmod -R go+rX "$root"

grep -q 'Licences of other software' "$root/usr/share/doc/sortwren/copyright" ||
  stop "The package has no list of licences."

snap pack "$root" "$out" > /dev/null
file=$out/sortwren_${version}_amd64.snap
"$here/check-snap.sh" "$file"
