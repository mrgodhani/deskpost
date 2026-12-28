# A user session with a bus, a virtual screen, GNOME Keyring and the portal.
sudo loginctl enable-linger "$USER"; sleep 2
export XDG_RUNTIME_DIR=/run/user/$(id -u) DISPLAY=:99 XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=x11
export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus
pgrep Xvfb > /dev/null || { Xvfb :99 -screen 0 1400x900x24 -ac > /dev/null 2>&1 & sleep 2; }
mkdir -p ~/.config/xdg-desktop-portal
printf '[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.Secret=gnome-keyring\n' > ~/.config/xdg-desktop-portal/portals.conf
systemctl --user import-environment DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
dbus-update-activation-environment --systemd DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
keyring() { echo -n made-up | gnome-keyring-daemon --daemonize --unlock --components=secrets > /dev/null; sleep 1; }
