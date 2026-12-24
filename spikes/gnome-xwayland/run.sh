#!/bin/bash
# Runs the test in a throwaway headless GNOME session. The real desktop,
# clipboard, settings and system bus are not used.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/tmp/rclipboard-spike-target}
"${CARGO:-$HOME/.cargo/bin/cargo}" build --release -q --manifest-path "$here/Cargo.toml"
box=$(mktemp -d /tmp/rclip-spike.XXXXXX); mkdir -m700 "$box/run" "$box/home"
trap 'rm -rf "$box"' EXIT
timeout -k 5 100 env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$box/home" XDG_RUNTIME_DIR="$box/run" \
  XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=wayland LIBGL_ALWAYS_SOFTWARE=1 DRIVER="${DRIVER:-driver.py}" APP="${APP:-}" SHOT="${SHOT:-}" GSETTINGS_BACKEND=memory \
  dbus-run-session -- bash -c '
    export DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
    gnome-shell --headless --virtual-monitor 1280x720 --wayland-display=spike-0 >"$1/shell.log" 2>&1 & sh=$!
    for i in $(seq 100); do
      [ -S "$XDG_RUNTIME_DIR/spike-0" ] && gdbus wait --session --timeout 1 org.gnome.Mutter.RemoteDesktop 2>/dev/null && break; sleep .2; done
    disp=$(grep -oE "X11 display :[0-9]+|DISPLAY.*:[0-9]+" "$1/shell.log" | grep -oE ":[0-9]+" | head -1)
    auth=$(ls "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth* 2>/dev/null | head -1)
    echo "shell alive: $(kill -0 $sh && echo yes) X display: ${disp:-unknown}"
    if [ -z "$disp" ]; then tail -20 "$1/shell.log"; kill $sh; exit 1; fi
    WAYLAND_DISPLAY=spike-0 GDK_BACKEND=wayland DISPLAY=$disp XAUTHORITY=$auth timeout 80 python3 -I "$2/${DRIVER:-driver.py}" "$3" 2>&1 || { echo "driver exit $?"; tail -15 "$1/shell.log"; }
    kill $sh; wait $sh 2>/dev/null || true
  ' _ "$box" "$here" "$CARGO_TARGET_DIR/release/gnome-xwayland-spike"
