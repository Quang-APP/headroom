#!/usr/bin/env bash
# Real GUI lifecycle in isolated HOME, including cwd changes and installer updates.
set -euo pipefail
app=$(realpath "$1")
out=$(realpath -m "$2")
repo=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$out"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/home" "$tmp/data" "$tmp/library" "$tmp/first" "$tmp/second" "$tmp/package/Examples"
run() {
    local working=$1 config=$2 bin=$3 script=$4
    (cd "$working" && timeout 60 xvfb-run -a -s '-screen 0 1600x1000x24' env HOME="$tmp/home" XDG_CONFIG_HOME="$config" XDG_DATA_HOME="$tmp/data" HEADROOM_LIBRARY="$tmp/library" HEADROOM_SCRIPT="$script" LIBGL_ALWAYS_SOFTWARE=1 RUST_BACKTRACE=1 "$bin")
}
cat > "$tmp/first-script" <<EOF
ask none
size 1360 850
wait .5
ask settings
lang vi
dark off
wait 1.5
shot $out/01-before-close.ppm
quit
EOF
run "$tmp/first" "" "$app" "$tmp/first-script" >"$out/first.log" 2>&1 || { status=$?; cat "$out/first.log" >&2; exit "$status"; }
settings="$tmp/home/.config/headroom/settings.json"
python3 - "$settings" <<'PY'
import json,sys
p=json.load(open(sys.argv[1])); assert p["lang"]=="Vi" and p["dark"] is False,p
PY
cat > "$tmp/second-script" <<EOF
wait .5
ask settings
wait 1.5
shot $out/02-reopened.ppm
quit
EOF
run "$tmp/second" "relative-config" "$app" "$tmp/second-script" >"$out/second.log" 2>&1 || { status=$?; cat "$out/second.log" >&2; exit "$status"; }
test ! -e "$tmp/second/relative-config"
python3 - "$settings" <<'PY'
import json,sys,pathlib
p=pathlib.Path(sys.argv[1]); data=json.loads(p.read_text()); assert data["lang"]=="Vi" and data["dark"] is False,data
data.update(scale="future-format",frames=512,future_field={"retained":True})
p.write_text(json.dumps(data))
PY
# Actual installer, using previous version if provided. Nothing outside isolated HOME/data.
previous=$(realpath "${HEADROOM_PREVIOUS_BINARY:-$app}")
ln "$previous" "$tmp/package/headroom" 2>/dev/null || cp "$previous" "$tmp/package/headroom"
cp "$repo/packaging/"{install.sh,headroom.desktop,headroom.xml} "$tmp/package/"
"$app" --icon "$tmp/package/icon.pam"
python3 - "$tmp/package/icon.pam" "$tmp/package/headroom.png" <<'PY'
import struct,sys,zlib
h,d=open(sys.argv[1],"rb").read().split(b"ENDHDR\n",1)
n=int(h.split(b"WIDTH ")[1].split()[0])
chunk=lambda t,d:struct.pack(">I",len(d))+t+d+struct.pack(">I",zlib.crc32(t+d))
raw=b"".join(b"\0"+d[y*n*4:(y+1)*n*4] for y in range(n))
open(sys.argv[2],"wb").write(b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",n,n,8,6,0,0,0))+chunk(b"IDAT",zlib.compress(raw))+chunk(b"IEND",b""))
PY
cp "$settings" "$tmp/prior-settings"
for install in install upgrade; do
    if [ "$install" = upgrade ]; then
        rm "$tmp/package/headroom"
        ln "$app" "$tmp/package/headroom" 2>/dev/null || cp "$app" "$tmp/package/headroom"
    fi
    HOME="$tmp/home" XDG_CONFIG_HOME="" XDG_DATA_HOME="$tmp/data" sh "$tmp/package/install.sh" >"$out/$install.log" 2>&1 || { status=$?; cat "$out/$install.log" >&2; exit "$status"; }
    cmp "$tmp/prior-settings" "$settings"
done
cat > "$tmp/third-script" <<EOF
wait .5
ask settings
wait 1.5
shot $out/03-after-upgrade.ppm
dark on
lang en
quit
EOF
run "$tmp/second" "" "$tmp/home/.local/bin/headroom" "$tmp/third-script" >"$out/third.log" 2>&1 || { status=$?; cat "$out/third.log" >&2; exit "$status"; }
python3 - "$settings" "$out" <<'PY'
import json,sys,pathlib
p=json.load(open(sys.argv[1])); assert p["lang"]=="En" and p["dark"] is True,p
assert p["frames"]==512 and p["future_field"]=={"retained":True} and p["scale"]=="future-format",p
out=pathlib.Path(sys.argv[2]); files=sorted(out.glob("*.ppm")); assert len(files)==3,files
for f in files:
    data=f.read_bytes()
    _,w,h,rest=data.split(b" ",3); header,pixels=rest.split(b"\n",1)
    assert header==b"255" and len(pixels)==int(w)*int(h)*3,f
    assert sum(pixels)/len(pixels)>140,f
    print(f.name,int(w),int(h),"light render OK")
print("PASS preferences survive restart, cwd and XDG fallback, installer update, and immediate exit")
PY
