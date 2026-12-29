#!/bin/sh
# Installs Headroom for the current user. No sudo, nothing outside your home folder.
# usage: ./install.sh            install or update
#        ./install.sh --remove   uninstall (your songs and settings stay)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
lib="$data/headroom/library"
refresh() {
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" 2>/dev/null || true
    command -v update-mime-database >/dev/null 2>&1 && update-mime-database "$data/mime" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -qtf "$data/icons/hicolor" 2>/dev/null || true
}
if [ "${1:-}" = "--remove" ]; then
    rm -f "$bin/headroom" "$bin/headroom-mcp" "$data/applications/headroom.desktop" "$data/mime/packages/headroom.xml" "$data/icons/hicolor/256x256/apps/headroom.png"
    refresh
    echo "Headroom is removed. Its sounds are still in $lib, about 700 MB: delete that folder if you don't need them."
    exit 0
fi
mkdir -p "$bin" "$data/applications" "$data/mime/packages" "$data/icons/hicolor/256x256/apps" "$lib"
# Beside the old one first, so that an update works while the app is open.
install -m 755 "$here/headroom" "$bin/.headroom.new"
mv -f "$bin/.headroom.new" "$bin/headroom"
if [ -f "$here/headroom-mcp" ]; then
    install -m 755 "$here/headroom-mcp" "$bin/.headroom-mcp.new"
    mv -f "$bin/.headroom-mcp.new" "$bin/headroom-mcp"
fi
install -m 644 "$here/headroom.png" "$data/icons/hicolor/256x256/apps/headroom.png"
install -m 644 "$here/headroom.xml" "$data/mime/packages/headroom.xml"
# The full path works even when ~/.local/bin isn't on PATH.
sed "s|^Exec=.*|Exec=\"$bin/headroom\" %F|" "$here/headroom.desktop" >"$data/applications/headroom.desktop"
cp -R "$here/Examples" "$lib/"
[ ! -d "$here/Plugins" ] || cp -R "$here/Plugins" "$lib/"
refresh
# The sounds come as files of their own, so that an update of the app stays small.
pack() { # name, what it is
    for d in "$here" "$here/.." "$PWD" "$(command -v xdg-user-dir >/dev/null 2>&1 && xdg-user-dir DOWNLOAD || echo "$HOME/Downloads")"; do
        for f in "$d/headroom-$1"-[0-9]*.tar*; do
            [ -f "$f" ] || continue
            v=$(basename "$f"); v=${v%%.tar*}
            if [ "$(cat "$lib/.$1" 2>/dev/null || true)" = "$v" ]; then return 0; fi
            echo "Unpacking $2, this takes a moment..."
            tar -xf "$f" -C "$lib"
            echo "$v" >"$lib/.$1"
            return 0
        done
    done
    [ -f "$lib/.$1" ] || echo "Not found: the file headroom-$1-1.tar with $2. Put it beside this folder or into Downloads, then run this again."
}
pack sounds "the recorded sounds"
pack surge "the Surge XT synth"
missing=$(ldd "$bin/headroom" 2>/dev/null | awk '/not found/{print $1}')
[ -z "$missing" ] || echo "These libraries are missing: $missing"
echo "Headroom is installed. Open it from the app menu, or run: $bin/headroom"
[ ! -x "$bin/headroom-mcp" ] || echo "MCP is installed at $bin/headroom-mcp (launch from your AI host; it never runs automatically). See MCP.md."
