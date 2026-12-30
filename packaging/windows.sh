#!/bin/sh
# Makes the installers for Windows on Linux: the app, and with "sounds" the big one that changes seldom.
# usage: packaging/windows.sh <folder of the sound library> <folder to write to> [sounds]
# Needs mingw-w64, nsis and: rustup target add x86_64-pc-windows-gnu
# The build itself: RUSTFLAGS="-C target-feature=+crt-static -C link-arg=-static" cargo build --release --target x86_64-pc-windows-gnu
# HEADROOM_EXE names another finished program.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd); lib=$(cd "$1" && pwd); mkdir -p "$2"; out=$(cd "$2" && pwd)
exe=${HEADROOM_EXE:-$root/target/x86_64-pc-windows-gnu/release/headroom.exe}; mcp=${HEADROOM_MCP_EXE:-$(dirname "$exe")/headroom-mcp.exe}; v=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
cd "$root/packaging/windows"
# AIRWINDOWS names the plugin file built for Windows with tools/airwindows.
[ -f "$exe" ] && [ -f "$mcp" ]
examples=""
if [ -d "$lib/Examples" ] && [ -n "$(find "$lib/Examples" -type f -print -quit)" ]; then examples="$lib/Examples"; fi
makensis -V2 -INPUTCHARSET UTF8 ${AIRWINDOWS:+"-DAIR=$AIRWINDOWS"} ${examples:+"-DEXAMPLES=$examples"} "-DEXE=$exe" "-DMCP=$mcp" "-DMCPDOC=$root/MCP.md" "-DLICENSE=$root/LICENSE" "-DREADME=$root/README.md" "-DLICENSES=$root/LICENSES.md" "-DOUT=$out/headroom-$v-windows-x64-setup.exe" "-DVERSION=$v" headroom.nsi
if [ "${3:-}" = sounds ]; then
    work=$(mktemp -d); (cd "$lib" && tar -cf - --exclude=./Plugins --exclude=./Examples --exclude='./.*' .) | tar -xf - -C "$work"
    makensis -V2 -INPUTCHARSET UTF8 "-DLIB=$work" "-DOUT=$out/headroom-sounds-1-windows-setup.exe" sounds.nsi
fi
ls -la "$out"
