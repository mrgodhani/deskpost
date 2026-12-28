#!/bin/bash
# Starts Sortwren in its snap. The shared GNOME snap has a script that sets the
# paths to its libraries. It is called where it is and not copied, because it
# belongs to that snap.
set -euo pipefail

platform=$SNAP/gnome-platform
if [ "${SORTWREN_READY:-}" != yes ]; then
  if [ ! -x "$platform/command-chain/desktop-launch" ]; then
    echo 'Sortwren needs the snap gnome-46-2404. Install it with: sudo snap install gnome-46-2404' >&2
    exit 1
  fi
  export SORTWREN_READY=yes SNAP_DESKTOP_RUNTIME=$platform GTK_USE_PORTAL=1
  gpu=$SNAP/gpu-2404/bin/gpu-2404-provider-wrapper
  set -- "$platform/command-chain/desktop-launch" "$0" "$@"
  # First, because the launcher's own helpers need libraries from there. Without
  # them it would find no input methods and no SVG icons.
  if [ -x "$gpu" ]; then set -- "$gpu" "$@"; fi
  exec "$@"
fi

# Snapd copies the usual place at every update. Mail and its key must not be in
# old copies, so everything goes where it makes none.
export XDG_DATA_HOME=$SNAP_USER_COMMON/data XDG_CONFIG_HOME=$SNAP_USER_COMMON/config
export XDG_CACHE_HOME=$SNAP_USER_COMMON/cache
mkdir -p -m 700 "$XDG_DATA_HOME" "$XDG_CONFIG_HOME" "$XDG_CACHE_HOME"
unset SORTWREN_READY
exec "$@"
