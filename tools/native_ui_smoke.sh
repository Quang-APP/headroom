#!/usr/bin/env bash
set -euo pipefail
app=$(realpath "$1")
out=$(realpath -m "$2")
mkdir -p "$out"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/home" "$tmp/config" "$tmp/data" "$tmp/library"
python3 - "$tmp/vocal-fixture.wav" <<'PY'
import sys,wave,math,struct
with wave.open(sys.argv[1],"wb") as w:
 w.setnchannels(1);w.setsampwidth(2);w.setframerate(48000)
 w.writeframes(b"".join(struct.pack("<h",round(math.sin(i*.03)*2100)) for i in range(48000*4)))
PY
cat > "$tmp/script" <<EOF
wait 1
ask none
size 1360 850
import $tmp/vocal-fixture.wav
wait 3
import-status
shot $out/01-import.ppm
ask export
wait .4
shot $out/02-export.ppm
ask settings
wait .4
shot $out/03-settings.ppm
lang vi
size 980 620
wait .4
shot $out/04-settings-vi-compact.ppm
ask none
wait .2
shot $out/05-editor-vi-compact.ppm
quit
EOF
timeout 60 xvfb-run -a -s '-screen 0 1440x960x24' env HOME="$tmp/home" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" HEADROOM_LIBRARY="$tmp/library" HEADROOM_SCRIPT="$tmp/script" LIBGL_ALWAYS_SOFTWARE=1 RUST_BACKTRACE=1 "$app" >"$out/native.log" 2>&1 || { status=$?; cat "$out/native.log" >&2; exit "$status"; }
grep -q 'imported audio channels: 1' "$out/native.log"
python3 - "$out" <<'PY'
import pathlib,sys
out=pathlib.Path(sys.argv[1]);images=list(out.glob("*.ppm"));assert len(images)==5,images
for p in images:
 data=p.read_bytes();assert data.startswith(b"P6 "),p
 _,w,h,rest=data.split(b" ",3);assert int(w)>=900 and int(h)>=600,p
 header,pixels=rest.split(b"\n",1);assert header==b"255" and len(pixels)==int(w)*int(h)*3,p
 assert len(set(pixels[:min(len(pixels),200000)]))>20,p
 print(p.name,int(w),int(h))
PY
