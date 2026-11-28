#!/usr/bin/env bash
# Renders zoomed windows in a nested Hyprland and checks screen pixels.
# Needs a running Wayland session (the nested compositor shows up as a window for a few seconds).
set -u
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
SO=${SO:-$ROOT/plugin/hypr-canvas.so}
RT=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
TMP=$(mktemp -d)
pass=0; fail=0

make -s -C "$ROOT/plugin" >/dev/null || { echo "plugin build failed"; exit 1; }

cat >"$TMP/h.lua" <<EOF
local REAL = ${REAL:-false}
EOF
cat >>"$TMP/h.lua" <<'EOF'
hl.monitor({ output = "", mode = "preferred", position = "0x0", scale = 1 })
hl.config({
    general = { gaps_in = 0, gaps_out = 0, border_size = 0 },
    decoration = REAL and { rounding = 0, shadow = { enabled = true, range = 18, render_power = 3 }, blur = { enabled = true, size = 4, passes = 2, new_optimizations = true, ignore_opacity = true } }
        or { rounding = 0, shadow = { enabled = false }, blur = { enabled = false } },
    animations = { enabled = false },
    misc = { disable_hyprland_logo = true, disable_splash_rendering = true, background_color = 0xff202020 },
})
hl.window_rule({ name = "float", match = { class = ".*" }, float = true })
hl.window_rule({ name = "nomax", match = { class = ".*" }, suppress_event = "maximize fullscreen" })
EOF

before=$(ls "$RT/hypr" 2>/dev/null; ls "$RT" | grep '^wayland-[0-9]*$')
Hyprland -c "$TMP/h.lua" --i-am-really-stupid >"$TMP/hl.log" 2>&1 &
HPID=$!
cleanup() { pkill -f "kitty --class t[AB]" 2>/dev/null; kill $HPID 2>/dev/null; wait $HPID 2>/dev/null; rm -rf "$TMP"; }
trap cleanup EXIT

for _ in $(seq 40); do
    after=$(ls "$RT/hypr" 2>/dev/null; ls "$RT" | grep '^wayland-[0-9]*$')
    new=$(comm -13 <(echo "$before" | sort) <(echo "$after" | sort))
    SIG=$(echo "$new" | grep -m1 '_'); ND=$(echo "$new" | grep -m1 '^wayland-[0-9]*$')
    [ -n "$SIG" ] && [ -n "$ND" ] && HYPRLAND_INSTANCE_SIGNATURE=$SIG hyprctl monitors >/dev/null 2>&1 && break
    sleep 0.25
done
[ -n "${SIG:-}" ] && [ -n "${ND:-}" ] || { echo "nested Hyprland did not start"; tail -5 "$TMP/hl.log"; exit 1; }
hc() { HYPRLAND_INSTANCE_SIGNATURE=$SIG hyprctl "$@"; }
lua() { hc dispatch "$1" >/dev/null; }

hc plugin load "$SO" >/dev/null
size() { hc monitors -j | python3 -c 'import json,sys;m=json.load(sys.stdin)[0];print(m["width"],m["height"])'; }
# the nested output follows its host window, which animates open
prev=""; for _ in $(seq 40); do cur=$(size); [ "$cur" = "$prev" ] && break; prev=$cur; sleep 0.5; done
read -r W H <<<"$cur"
CX=$((W / 2)); CY=$((H / 2))
BW=300; BH=200

spawn() { # name color
    WAYLAND_DISPLAY=$ND kitty --config NONE --class "$1" -o background="$2" -o background_opacity=${OPACITY:-1} -o confirm_os_window_close=0 sleep 600 >/dev/null 2>&1 &
    for _ in $(seq 40); do
        addr=$(hc clients -j | python3 -c "import json,sys;print(next((c['address'] for c in json.load(sys.stdin) if c['class']=='$1'),''))")
        [ -n "$addr" ] && { echo "$addr"; return; }
        sleep 0.25
    done
}
put() { # addr x y
    lua "hl.dsp.window.resize({ window = \"address:$1\", x = $BW, y = $BH, exact = true })"
    lua "hl.dsp.window.move({ window = \"address:$1\", x = $2, y = $3, relative = false })"
}
zoom() { lua "function() hl.plugin.canvas.zoom($1, $CX, $CY) end"; sleep 0.6; }
# screen position of a canvas point under zoom $1
sx() { python3 -c "print(round($CX + ($2 - $CX) * $1))"; }
sy() { python3 -c "print(round($CY + ($2 - $CY) * $1))"; }
color() { # x y -> red|blue|bg|other
    local rgb r g b
    rgb=$(WAYLAND_DISPLAY=$ND grim -g "$1,$2 1x1" -t ppm - 2>/dev/null | tail -c3 | od -An -tu1)
    read -r r g b <<<"$rgb"
    if [ "${r:-0}" -gt 180 ] && [ "${g:-255}" -lt 70 ] && [ "${b:-255}" -lt 70 ]; then echo red
    elif [ "${b:-0}" -gt 180 ] && [ "${r:-255}" -lt 70 ] && [ "${g:-255}" -lt 70 ]; then echo blue
    elif [ "${r:-1}" -lt 60 ] && [ "${g:-1}" -lt 60 ] && [ "${b:-1}" -lt 60 ]; then echo bg
    else echo "other($r,$g,$b)"; fi
}
check() { # name x y expected
    local got n
    for n in 1 2 3 4 5 6 7; do got=$(color "$2" "$3"); [ "$got" = "$4" ] && break; sleep 0.3; done
    if [ "$got" = "$4" ]; then pass=$((pass + 1)); echo "PASS $1"
    else fail=$((fail + 1)); echo "FAIL $1: pixel $2,$3 is $got, expected $4"; fi
}
# Reads a PPM on stdin; prints "ok" when the red pixels form one solid rectangle of the expected size.
shape() { # expected_w expected_h
    python3 -c '
import sys
d=sys.stdin.buffer.read(); h=d.split(b"\n",3); w,hh=map(int,h[1].split()); px=h[3]
ys=[];xs=[]
for i in range(0,len(px)-2,3):
    if px[i]>180 and px[i+1]<70 and px[i+2]<70 and i//3//w>60:  # rows above 60 hold the red warning banner
        n=i//3; xs.append(n%w); ys.append(n//w)
if not xs: print("no red"); sys.exit()
bw=max(xs)-min(xs)+1; bh=max(ys)-min(ys)+1; ew,eh=int(sys.argv[1]),int(sys.argv[2])
if len(xs)<0.99*bw*bh: print(f"not a solid rectangle: {len(xs)} red px in a {bw}x{bh} box")
elif abs(bw-ew)>3 or abs(bh-eh)>3: print(f"size {bw}x{bh}, expected {ew}x{eh}")
else: print("ok")' "$1" "$2"
}
assert() { # name condition-result
    if [ "$2" = ok ]; then pass=$((pass + 1)); echo "PASS $1"; else fail=$((fail + 1)); echo "FAIL $1: $2"; fi
}

hc plugin list | grep -q hypr-canvas-plugin && assert "plugin loads" ok || assert "plugin loads" "not listed"

A=$(spawn tA '#ff0000'); B=$(spawn tB '#0000ff')
[ -n "$A" ] && [ -n "$B" ] || { echo "test windows did not open"; exit 1; }
lua "hl.dsp.window.move({ window = \"address:$B\", x = $((W - BW - 10)), y = $((H - BH - 10)), relative = false })"
lua "hl.dsp.window.resize({ window = \"address:$B\", x = $BW, y = $BH, exact = true })"

F=0.5
AX=100; AY=80
put "$A" $AX $AY; sleep 0.4
check "zoom 1: window at its place" $((AX + 150)) $((AY + 100)) red

zoom $F
ACX=$(sx $F $((AX + 150))); ACY=$(sy $F $((AY + 100)))
check "zoom out: window drawn scaled around the center" "$ACX" "$ACY" red
check "zoom out: old unscaled spot is background" $((AX + 150)) $((AY + 100 + 70)) bg

put "$A" -150 $AY; sleep 0.6
check "zoom out: part that was off screen is drawn" "$(sx $F -140)" "$(sy $F $((AY + 100)))" red

put "$A" $((W + 150)) $AY; sleep 0.6
OX=$(sx $F $((W + 300)))
if [ "$OX" -lt "$W" ]; then check "zoom out: fully off-screen window appears" "$OX" "$(sy $F $((AY + 100)))" red
else echo "SKIP fully off-screen window (monitor too small)"; fi

put "$A" $AX $AY; sleep 0.6
put "$A" 400 200; sleep 0.6
check "move while zoomed: new spot drawn" "$(sx $F 550)" "$(sy $F 300)" red
check "move while zoomed: old spot cleared (no ghost)" "$ACX" "$ACY" bg

zoom 1.5
put "$A" 300 150; sleep 0.6
check "zoom in: window drawn scaled" "$(sx 1.5 450)" "$(sy 1.5 250)" red

# Pointer hit-testing and the mouse drag need synthetic pointer motion (ydotool or /dev/uinput); cursor.move
# sends no motion event, so focus never follows. Check those two by hand.
echo "SKIP hit-test and mouse drag: no synthetic pointer available"

zoom $F
put "$A" $AX $AY; sleep 0.5
(for x in $(seq 100 25 600) $(seq 600 -25 100); do lua "hl.dsp.window.move({ window = \"address:$A\", x = $x, y = $((AY + x / 4)), relative = false })"; done) &
MOVER=$!
bad=""
for i in 1 2 3 4 5 6 7 8; do
    [ -n "${SHOTS:-}" ] && WAYLAND_DISPLAY=$ND grim "$SHOTS/f$i.png"
    r=$(WAYLAND_DISPLAY=$ND grim -t ppm - | shape $(python3 -c "print(round($BW*$F), round($BH*$F))"))
    [ "$r" = ok ] || bad="$bad [$r]"
    kill -0 $MOVER 2>/dev/null || break
done
wait $MOVER
[ -z "$bad" ] && assert "fast moves: every frame is one clean rectangle" ok || assert "fast moves: every frame is one clean rectangle" "$bad"
sleep 0.5
r=$(WAYLAND_DISPLAY=$ND grim -t ppm - | shape $(python3 -c "print(round($BW*$F), round($BH*$F))"))
[ "$r" = ok ] && assert "fast moves: clean once settled" ok || assert "fast moves: clean once settled" "$r"

zoom 1
put "$A" $AX $AY; sleep 0.5
check "zoom reset: window back at its place" $((AX + 150)) $((AY + 100)) red

echo "$pass passed, $fail failed"
[ "$fail" -eq 0 ]
