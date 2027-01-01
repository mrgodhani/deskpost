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

# In the order of `LC_ALL=C sort`, as the list is compared as one text.
files='bin/start.sh
meta/gui/deskpost.desktop
meta/gui/icon.png
meta/snap.yaml
meta/snapshots.yaml
usr/bin/deskpost
usr/share/doc/deskpost/copyright'
# Not password-manager-service: it opens the passwords of every app. Not home or
# removable-media: the desktop's file window gives access to what a person picks.
allowed='apps: deskpost: command: usr/bin/deskpost
apps: deskpost: command-chain: - bin/start.sh
apps: deskpost: plugs: - desktop
apps: deskpost: plugs: - desktop-legacy
apps: deskpost: plugs: - gsettings
apps: deskpost: plugs: - network
apps: deskpost: plugs: - opengl
apps: deskpost: plugs: - wayland
apps: deskpost: plugs: - x11
apps: deskpost: slots: - single-instance
architectures: - amd64
base: core24
confinement: strict
layout: /usr/lib/x86_64-linux-gnu/webkit2gtk-4.1: bind: $SNAP/gnome-platform/usr/lib/x86_64-linux-gnu/webkit2gtk-4.1
layout: /usr/share/drirc.d: symlink: $SNAP/gpu-2404/drirc.d
layout: /usr/share/libdrm: bind: $SNAP/gpu-2404/libdrm
plugs: gnome-46-2404: default-provider: gnome-46-2404
plugs: gnome-46-2404: interface: content
plugs: gnome-46-2404: target: $SNAP/gnome-platform
plugs: gpu-2404: default-provider: mesa-2404
plugs: gpu-2404: interface: content
plugs: gpu-2404: target: $SNAP/gpu-2404
slots: single-instance: bus: session
slots: single-instance: interface: dbus
slots: single-instance: name: app.deskpost.desktop.SingleInstance'

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unsquashfs -quiet -no-progress -dest "$work/root" "$1" > /dev/null
found=$(cd "$work/root" && find . ! -type d -printf '%P\n' | LC_ALL=C sort)
[ "$found" = "$files" ] || stop "$1 does not have the files that were reviewed: $(diff <(echo "$files") <(echo "$found") | grep '^[<>]' | tr '\n' ' ')"

permissions=$(python3 -I - "$work/root/meta/snap.yaml" << 'PY'
import json, sys, yaml
snap = yaml.safe_load(open(sys.argv[1]))
# These say what the snap is, not what it may do.
for name in ('name', 'version', 'title', 'summary', 'description', 'license', 'grade'):
    snap.pop(name, None)
def lines(value, path):
    if isinstance(value, dict) and value:
        for key in sorted(value):
            yield from lines(value[key], f'{path}{key}: ')
    elif isinstance(value, list):
        for one in value:
            yield f'{path}- {one}'
    else:
        yield f'{path}{json.dumps(value) if value is None else value}'
print('\n'.join(lines(snap, '')))
PY
)
[ "$permissions" = "$allowed" ] || stop "$1 does not have the permissions that were reviewed: $(diff <(echo "$allowed") <(echo "$permissions") | grep '^[<>]' | tr '\n' ' ')"
echo "$1 is ready."
