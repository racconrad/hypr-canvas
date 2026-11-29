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
hl.monitor({ output = "", mode = "1600x900@60", position = "0x0", scale = 1 })
hl.config({
    general = { gaps_in = 0, gaps_out = 0, border_size = REAL and 2 or 0 },
    decoration = REAL and { rounding = 0, shadow = { enabled = true, range = 18, render_power = 3 }, blur = { enabled = true, size = 4, passes = 2, new_optimizations = true, ignore_opacity = true } }
        or { rounding = 0, shadow = { enabled = false }, blur = { enabled = false } },
    animations = { enabled = REAL },
    misc = { disable_hyprland_logo = true, disable_splash_rendering = true, background_color = 0xff202020 },
})
if REAL then -- the window animations of a real desktop: a spring on every move
    hl.curve("easy", { type = "spring", mass = 1, stiffness = 238.1191, damping = 24.21279333 })
    hl.animation({ leaf = "windows", enabled = true, speed = 10, spring = "easy" })
    hl.animation({ leaf = "windowsIn", enabled = true, speed = 9, spring = "easy", style = "popin 87%" })
end
hl.window_rule({ name = "float", match = { class = ".*" }, float = true })
hl.bind("mouse:272", hl.dsp.window.drag(), { mouse = true })
hl.window_rule({ name = "nomax", match = { class = ".*" }, suppress_event = "maximize fullscreen" })
EOF

before=$(ls "$RT/hypr" 2>/dev/null; ls "$RT" | grep '^wayland-[0-9]*$')
AQ_BACKENDS=headless Hyprland -c "$TMP/h.lua" --i-am-really-stupid >"$TMP/hl.log" 2>&1 &
HPID=$!
cleanup() { pkill -f "kitty --class t[ABC]" 2>/dev/null; kill $HPID 2>/dev/null; wait $HPID 2>/dev/null; rm -rf "$TMP"; }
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
# A virtual pointer on the nested compositor (wlr-virtual-pointer), fed through a fifo.
PTR_OK=
if (cd "$ROOT/tests/plugin" && wayland-scanner client-header vptr.xml "$TMP/vptr-client.h" && wayland-scanner private-code vptr.xml "$TMP/vptr-code.c" &&
    gcc -I"$TMP" -o "$TMP/vptr" vptr.c "$TMP/vptr-code.c" $(pkg-config --cflags --libs wayland-client)) 2>/dev/null; then
    mkfifo "$TMP/ptr"; WAYLAND_DISPLAY=$ND "$TMP/vptr" <"$TMP/ptr" & exec 9>"$TMP/ptr"; PTR_OK=1
fi
ptr() { echo "$@" >&9; sleep 0.05; }
at() { ptr abs "$1" "$2" "$W" "$H"; }
winpos() { # waits for the window's spring animation to end
    local cur prev=""
    for _ in $(seq 40); do
        cur=$(hc clients -j | python3 -c "import json,sys;c=next(c for c in json.load(sys.stdin) if c['address']=='$1');print(c['at'][0],c['at'][1])")
        [ "$cur" = "$prev" ] && break; prev=$cur; sleep 0.25
    done
    echo "$cur"
}
active() { hc activewindow -j | python3 -c "import json,sys;print(json.load(sys.stdin).get('address',''))"; }
# Drags window $1 by (dx,dy) screen pixels from its drawn center at zoom $2 and checks it follows the cursor.
drag_test() { # name addr zoom
    local x y px py f=$3 dx=90 dy=60 nx ny
    read -r x y <<<"$(winpos "$2")"
    px=$(sx $f $((x + BW / 2))); py=$(sy $f $((y + BH / 2)))
    at "$px" "$py"; sleep 0.3
    ptr down; sleep 0.2
    for _ in 1 2 3 4 5 6; do ptr rel $((dx / 6)) $((dy / 6)); done
    sleep 0.3; ptr up; sleep 0.5
    read -r nx ny <<<"$(winpos "$2")"
    local ex ey; ex=$(python3 -c "print(round($x + $dx / $f))"); ey=$(python3 -c "print(round($y + $dy / $f))")
    if [ "${nx:-x}" -ge $((ex - 3)) ] && [ "$nx" -le $((ex + 3)) ] && [ "$ny" -ge $((ey - 3)) ] && [ "$ny" -le $((ey + 3)) ]; then assert "$1" ok
    else assert "$1" "window went from $x,$y to $nx,$ny, expected $ex,$ey"; fi
}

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

# A frame that kept stale pixels differs from the same scene after a forced full redraw (re-sending the zoom damages every monitor).
shot() { WAYLAND_DISPLAY=$ND grim -t ppm "$1"; }
stale() { # name: settle, screenshot, force a full redraw, screenshot, compare
    local prev=""
    for _ in $(seq 30); do sleep 0.4; shot "$TMP/a.ppm"; [ -n "$prev" ] && cmp -s "$prev" "$TMP/a.ppm" && break; cp "$TMP/a.ppm" "$TMP/p.ppm"; prev=$TMP/p.ppm; done
    zoom "$ZF"; sleep 0.4; shot "$TMP/b.ppm"
    local r
    r=$(python3 -c '
import sys
a=open(sys.argv[1],"rb").read(); b=open(sys.argv[2],"rb").read()
if len(a)!=len(b): print("size differs"); sys.exit()
w=int(a.split(b"\n",3)[1].split()[0]); n=sum(1 for i in range(0,len(a),3) if a[i:i+3]!=b[i:i+3] and i//3//w>60)  # rows above 60 hold the warning banner
print("ok" if n<20 else f"{n} px differ from a full redraw")' "$TMP/a.ppm" "$TMP/b.ppm")
    [ -n "${SHOTS:-}" ] && cp "$TMP/a.ppm" "$SHOTS/stale-$1.ppm" && cp "$TMP/b.ppm" "$SHOTS/full-$1.ppm"
    assert "no stale pixels: $1" "$r"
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
if [ -n "$PTR_OK" ]; then
    zoom $F
    put "$A" $AX $AY; put "$B" $((W - BW - 10)) $((H - BH - 10)); sleep 0.6
    hc dispatch "hl.dsp.focus({ window = \"address:$B\" })" >/dev/null; sleep 0.3
    at 5 5; sleep 0.2; at "$(sx $F $((AX + 150)))" "$(sy $F $((AY + 100)))"; sleep 0.4
    [ "$(active)" = "$A" ] && assert "hit-test: pointer over a zoomed window focuses it" ok || assert "hit-test: pointer over a zoomed window focuses it" "active is $(active), expected $A"
    # The pointer must flip between window and background within 1 px of each drawn edge.
    edge_test() { # zoom
        local f=$1 x0 y0 x1 y1 mx my bad=""
        local ax=$((CX - BW / 2)) ay=$((CY - BH / 2)) # centered, so every edge stays on screen at any zoom
        put "$A" $ax $ay; sleep 0.5
        x0=$(python3 -c "print($CX + ($ax - $CX) * $f)"); x1=$(python3 -c "print($CX + ($ax + $BW - $CX) * $f)")
        y0=$(python3 -c "print($CY + ($ay - $CY) * $f)"); y1=$(python3 -c "print($CY + ($ay + $BH - $CY) * $f)")
        mx=$(python3 -c "print(round(($x0 + $x1) / 2))"); my=$(python3 -c "print(round(($y0 + $y1) / 2))")
        probe() { # name x y expected(A|other)
            hc dispatch "hl.dsp.focus({ window = \"address:$B\" })" >/dev/null; at 5 5; sleep 0.1; at "$2" "$3"; sleep 0.25
            local a; a=$(active); { [ "$4" = A ] && [ "$a" = "$A" ]; } || { [ "$4" = other ] && [ "$a" != "$A" ]; } || bad="$bad $1(active=$a)"
        }
        probe left-in  "$(python3 -c "print(int($x0) + 2)")" "$my" A;  probe left-out  "$(python3 -c "print(int($x0) - 3)")" "$my" other
        probe right-in "$(python3 -c "print(int($x1) - 3)")" "$my" A;  probe right-out "$(python3 -c "print(int($x1) + 3)")" "$my" other
        probe top-in   "$mx" "$(python3 -c "print(int($y0) + 2)")" A;  probe top-out   "$mx" "$(python3 -c "print(int($y0) - 3)")" other
        probe bot-in   "$mx" "$(python3 -c "print(int($y1) - 3)")" A;  probe bot-out   "$mx" "$(python3 -c "print(int($y1) + 3)")" other
        at 5 5; sleep 0.2
        [ -z "$bad" ] && assert "pointer edges at zoom $f" ok || assert "pointer edges at zoom $f" "$bad"
    }
    for ef in ${EDGE_ZOOMS-0.5 0.8 1.25 1.5}; do zoom $ef; edge_test $ef; done
    zoom $F; put "$A" $AX $AY; sleep 0.5
    drag_test "mouse drag at zoom 0.5 follows the cursor" "$A" $F
    zoom 1.5; put "$A" 300 150; sleep 0.6
    drag_test "mouse drag at zoom 1.5 follows the cursor" "$A" 1.5
    zoom $F; put "$A" $AX $AY; sleep 0.5
    drag_test "mouse drag at zoom 0.5 again" "$A" $F
    put "$A" $AX $AY; sleep 0.5

    # The real daemon, isolated from the running one (own runtime dir and config), pushes the canvas while a window is dragged to the edge.
    BIN=$ROOT/target/release/hypr-canvas
    if cargo build --release -q --manifest-path "$ROOT/Cargo.toml" 2>/dev/null; then
        mkdir -p "$TMP/rt" "$TMP/cfg"; ln -s "$RT/hypr" "$TMP/rt/hypr"
        cv() { XDG_RUNTIME_DIR=$TMP/rt XDG_CONFIG_HOME=$TMP/cfg HYPRLAND_INSTANCE_SIGNATURE=$SIG "$BIN" "$@"; }
        cv daemon >"$TMP/daemon.log" 2>&1 & DPID=$!
        for _ in $(seq 20); do cv status >/dev/null 2>&1 && break; sleep 0.2; done
        cv zoom set $F >/dev/null; sleep 0.8; ZF=$F
        EX=$((W - 120))
        put "$A" $(python3 -c "print(round($CX + ($EX - $CX) / $F - $BW / 2))") $(python3 -c "print(round($CY + ($CY - $CY) / $F - $BH / 2))"); winpos "$A" >/dev/null
        at "$EX" "$CY"; sleep 0.3
        cv drag-start edge >/dev/null; ptr down; sleep 0.2
        for _ in $(seq 20); do ptr rel 5 0; sleep 0.03; done
        ptr up; cv drag-end >/dev/null; sleep 0.5
        off=$(cv status | sed -n 's/.*offset=\(-\?[0-9]*\),.*/\1/p')
        [ "${off:-0}" -gt 20 ] && assert "edge drag at zoom 0.5: canvas pushed" ok || assert "edge drag at zoom 0.5: canvas pushed" "offset x is ${off:-none}"
        check "edge drag at zoom 0.5: window stays under the cursor" "$((EX + 100))" "$CY" red
        stale "after edge drag"
        cv zoom reset >/dev/null; sleep 0.6
        cv quit >/dev/null 2>&1; wait $DPID 2>/dev/null
    else
        echo "SKIP edge drag: daemon did not build"
    fi
else
    echo "SKIP hit-test and mouse drag: virtual pointer helper did not build"
fi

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

ZF=$F
zoom $F
put "$A" $AX $AY; stale "settled"
hc dispatch "hl.dsp.focus({ window = \"address:$B\" })" >/dev/null; stale "focus change"
hc dispatch "hl.dsp.focus({ window = \"address:$A\" })" >/dev/null; stale "focus back"
lua "hl.dsp.window.resize({ window = \"address:$A\", x = 500, y = 350, exact = true })"; stale "resize bigger"
lua "hl.dsp.window.resize({ window = \"address:$A\", x = $BW, y = $BH, exact = true })"; stale "resize smaller"
put "$A" -100 400; stale "move partly off screen"
put "$A" $AX $AY
C=$(spawn tC '#00aa00'); put "$C" 700 300; stale "window opened"
lua "hl.dsp.window.close({ window = \"address:$C\" })"; stale "window closed"
ZF=1.5; zoom 1.5; put "$A" 300 150; stale "zoom in settled"
ZF=$F

zoom $F
hc dispatch "hl.dsp.focus({ window = \"address:$A\" })" >/dev/null
lua "hl.dsp.window.fullscreen({ window = \"address:$A\", mode = \"fullscreen\", action = \"set\" })"; sleep 0.6
check "fullscreen window ignores zoom: fills the corner" 5 5 red
check "fullscreen window ignores zoom: fills the far corner" $((W - 5)) $((H - 5)) red
lua "hl.dsp.window.fullscreen({ window = \"address:$A\", mode = \"fullscreen\", action = \"unset\" })"; sleep 0.6
check "leaving fullscreen: zoom applies again" 5 5 bg

zoom 1
put "$A" $AX $AY; sleep 0.5
check "zoom reset: window back at its place" $((AX + 150)) $((AY + 100)) red

echo "$pass passed, $fail failed"
[ "$fail" -eq 0 ]
