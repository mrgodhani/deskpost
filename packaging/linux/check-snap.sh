#!/usr/bin/env bash
# Stops if a snap has a file, a permission or a kind of confinement that nobody
# has reviewed.
#   packaging/linux/check-snap.sh <package.snap>
# It needs unsquashfs and python3 with yaml, which Ubuntu has.
set -euo pipefail

[ $# = 1 ] || { echo "Usage: $0 <package.snap>" >&2; exit 2; }

stop() {
  echo "${CI:+::error::}$1 See packaging/linux/check-snap.sh." >&2
  exit 1
}

files='bin/start.sh
meta/gui/icon.png
meta/gui/sortwren.desktop
meta/snap.yaml
meta/snapshots.yaml
usr/bin/sortwren
usr/share/doc/sortwren/copyright'
# Not password-manager-service: it opens the passwords of every app. Not home or
# removable-media: the desktop's file window gives access to what a person picks.
allowed='confinement: strict
plug: desktop
plug: desktop-legacy
plug: gnome-46-2404 content
plug: gpu-2404 content
plug: gsettings
plug: network
plug: opengl
plug: wayland
plug: x11
slot: single-instance dbus'

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unsquashfs -quiet -no-progress -dest "$work/root" "$1" > /dev/null
found=$(cd "$work/root" && find . ! -type d -printf '%P\n' | LC_ALL=C sort)
[ "$found" = "$files" ] || stop "$1 does not have the files that were reviewed: $(diff <(echo "$files") <(echo "$found") | grep '^[<>]' | tr '\n' ' ')"

permissions=$(python3 -I - "$work/root/meta/snap.yaml" << 'PY'
import sys, yaml
snap = yaml.safe_load(open(sys.argv[1]))
lines = {f"confinement: {snap.get('confinement')}"}
for kind in ('plug', 'slot'):
    for name, value in (snap.get(kind + 's') or {}).items():
        lines.add(f"{kind}: {name} {(value or {}).get('interface', name) if isinstance(value, dict) else value or name}")
    declared = snap.get(kind + 's') or {}
    for app in snap['apps'].values():
        lines.update(f'{kind}: {name}' for name in app.get(kind + 's', []) if name not in declared)
for key in ('hooks', 'system-usernames'):
    if key in snap:
        lines.add(key)
for app in snap['apps'].values():
    if 'daemon' in app:
        lines.add('daemon')
print('\n'.join(sorted(lines)))
PY
)
[ "$permissions" = "$allowed" ] || stop "$1 does not have the permissions that were reviewed: $(diff <(echo "$allowed") <(echo "$permissions") | grep '^[<>]' | tr '\n' ' ')"
echo "$1 is ready."
