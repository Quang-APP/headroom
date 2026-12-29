#!/bin/sh
# Makes the files for Linux out of a finished build.
# usage: packaging/linux.sh <folder of the sound library> <folder to write to> [sounds]
# With "sounds", also the two big files that change seldom.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd); lib=$1; out=$2; exe="$root/target/release/headroom"
v=$("$exe" --version | cut -d' ' -f2); name="headroom-$v-linux-x86_64"; work=$(mktemp -d)
trap 'rm -rf "$work"' 0
mkdir -p "$out" "$work/$name"
cp "$exe" "$root/target/release/headroom-mcp" "$root/MCP.md" "$root/packaging/install.sh" "$root/packaging/headroom.desktop" "$root/packaging/headroom.xml" "$root/LICENSE" "$root/LICENSES.md" "$work/$name/"
"$exe" --icon "$work/icon.pam"
python3 - "$work/icon.pam" "$work/$name/headroom.png" <<'P'
import sys, zlib, struct
b = open(sys.argv[1], 'rb').read(); h, d = b.split(b'ENDHDR\n', 1); n = int(h.split(b'WIDTH ')[1].split()[0])
c = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d))
raw = b''.join(b'\0' + d[y * n * 4:(y + 1) * n * 4] for y in range(n))
open(sys.argv[2], 'wb').write(b'\x89PNG\r\n\x1a\n' + c(b'IHDR', struct.pack('>IIBBBBB', n, n, 8, 6, 0, 0, 0)) + c(b'IDAT', zlib.compress(raw, 9)) + c(b'IEND', b''))
P
cp -R "$lib/Examples" "$work/$name/"
# Airwindows is small, so it comes with the app. It is made with tools/airwindows.
[ ! -f "$lib/Plugins/Airwindows.clap" ] || { mkdir "$work/$name/Plugins"; cp "$lib/Plugins/Airwindows.clap" "$work/$name/Plugins/"; }
tar -C "$work" -czf "$out/$name.tar.gz" "$name"
if [ "${3:-}" = sounds ]; then
    (cd "$lib" && tar -cf "$out/headroom-sounds-1.tar" --exclude=./Plugins --exclude=./Examples --exclude='./.*' .)
    (cd "$lib" && tar -cf - --exclude=Airwindows.clap ./Plugins | xz -5 -T0 >"$out/headroom-surge-1.tar.xz")
fi
ls -la "$out"
