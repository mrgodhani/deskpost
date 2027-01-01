#!/usr/bin/env bash
# Installs a snap on a build machine and starts it twice, on a virtual screen.
# It passes when the encrypted mailbox is made at the first start and opened
# again at the second, after the keyring and the portal were restarted.
#   packaging/linux/try-snap.sh <package.snap> [folder for screenshots]
# Only for a machine that is thrown away: it sets up a keyring with a password
# that everyone knows. It needs xvfb, imagemagick, dbus-user-session,
# gnome-keyring, xdg-desktop-portal and xdg-desktop-portal-gtk.
set -euo pipefail

[ -n "${CI:-}" ] || { echo 'This is only for a build machine.' >&2; exit 2; }
snap=$(realpath "$1") pictures=${2:-}
mail=~/snap/deskpost/common/data/app.deskpost.desktop

stop() {
  echo "::error::$1 See packaging/linux/try-snap.sh." >&2
  sudo journalctl --no-pager -b | grep DENIED | tail -20 >&2 || true
  exit 1
}

sudo loginctl enable-linger "$USER"
XDG_RUNTIME_DIR=/run/user/$(id -u)
export XDG_RUNTIME_DIR DISPLAY=:99 XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=x11
export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus
for _ in {1..20}; do [ -S "$XDG_RUNTIME_DIR/bus" ] && break; sleep 0.5; done
Xvfb :99 -screen 0 1400x900x24 -ac > /dev/null 2>&1 &
screen=$!
trap 'kill "$screen" 2> /dev/null || true' EXIT
mkdir -p ~/.config/xdg-desktop-portal
printf '[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.Secret=gnome-keyring\n' > ~/.config/xdg-desktop-portal/portals.conf
dbus-update-activation-environment --systemd DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE

login() {
  systemctl --user stop xdg-desktop-portal xdg-desktop-portal-gtk 2> /dev/null || true
  pkill -f gnome-keyring-daemon || true
  sleep 1
  printf made-up | gnome-keyring-daemon --daemonize --unlock --components=secrets > /dev/null
}

# Deskpost has the log of the mailbox open for as long as the mailbox is.
is_open() {
  local id
  id=$(pgrep -x deskpost | head -1) && sudo find "/proc/$id/fd" -lname '*/mail.db-wal' | grep -q .
}

start() {
  login
  deskpost > "deskpost-$1.log" 2>&1 &
  local app=$!
  for _ in {1..60}; do
    is_open && break
    kill -0 "$app" 2> /dev/null || { cat "deskpost-$1.log" >&2; stop 'Deskpost ended by itself.'; }
    sleep 1
  done
  sleep 5
  [ -z "$pictures" ] || import -window root "$pictures/start-$1.png"
  is_open || { cat "deskpost-$1.log" >&2; stop "The mailbox did not open at start $1."; }
  # A second copy hands over to the first one and ends.
  timeout 30 deskpost > /dev/null 2>&1 || stop 'A second copy did not hand over to the first.'
  pkill -x deskpost
  wait "$app" || true
}

sudo snap install --dangerous "$snap"
start 1
# The launcher says this of libproxy in every snap, and the app does without it.
missing=$(grep 'cannot open shared object file' deskpost-1.log | grep -v libpxbackend || true)
[ -z "$missing" ] || stop "Libraries are missing: $missing"
[ -f "$mail/passwords.keyring" ] || stop 'There is no password file.'
# The file begins with a random part that belongs to it.
id=$(head -c 16 "$mail/mail.db" | sha256sum)
# An update, by the same file.
sudo snap install --dangerous "$snap"
start 2
[ "$id" = "$(head -c 16 "$mail/mail.db" | sha256sum)" ] || stop 'The mailbox was made anew.'
copies=$(find ~/snap/deskpost -name 'mail.db*' -o -name 'passwords.keyring*' | grep -v "^$mail/" || true)
[ -z "$copies" ] || stop "There are copies of the mailbox: $copies"
sudo snap save deskpost > /dev/null
sudo snap export-snapshot "$(snap saved deskpost | awk 'END { print $1 }')" "$PWD/snapshot.tar"
sudo tar xf snapshot.tar --wildcards '*deskpost*.zip'
kept=$(for zip in ./*deskpost*.zip; do sudo unzip -p "$zip" 'user/*.tgz' | tar tz; done)
grep -q 'mail\.db$' <<< "$kept" || stop 'The snapshot was not read as expected.'
! grep -q keyring <<< "$kept" || stop 'The password file is in a snapshot.'
echo 'The snap starts, keeps its mailbox over an update, and keeps its passwords out of snapshots.'
