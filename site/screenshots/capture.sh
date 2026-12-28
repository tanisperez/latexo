#!/usr/bin/env bash
# Regenerates the screenshots of the website into site/img/, light and dark:
#
#   site/screenshots/capture.sh [SHOT...]      (make screenshots takes them all)
#
# The release binary runs in a headless sway of its own, inside bubblewrap with its own processes,
# network and home folder: a made-up computer (demo.c, demo_tree, demo_history.py). Nothing shows on
# the desktop, and no process, address or name of the real one can appear.
# Needs sway, wtype, grim, jq, bwrap, iproute2, a C compiler, ImageMagick, and the pointer of the UI
# tests (~/.local/share/wl-test/wl-input, section 17 of the shared rules) or WL_INPUT=<its path>.
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
here=$root/site/screenshots
bin=${LATEXO_BIN:-$root/target/release/latexo}
out=$root/site/img
work=$root/target/screenshots
pointer=${WL_INPUT:-$HOME/.local/share/wl-test/wl-input/target/release/wl-input}
# Logical size of the window and its place. At this scale the images are 1800 x 1125.
width=1200 height=750 scale=1.5 left=100 top=75
all=(hero selection cpu processes connections settings)

die() { echo "capture.sh: $*" >&2; exit 1; }
for tool in sway swaymsg wtype grim jq bwrap ip unshare nsenter cc magick python3; do
    command -v "$tool" >/dev/null || die "$tool not found"
done
[[ -x $bin ]] || die "no release binary, run make release first"
[[ -x $pointer ]] || die "no virtual pointer at $pointer"

mkdir -p "$work" "$out"
runtime=$(mktemp -d)
chmod 700 "$runtime"
sway_pid='' app_pid='' pointer_pid=''
cleanup() {
    for pid in $app_pid $pointer_pid $sway_pid; do kill "$pid" 2>/dev/null || true; done
    rm -rf "$runtime"
}
trap cleanup EXIT

# The compositor, 1400 x 900 logical.
cat >"$work/sway.conf" <<CONF
output HEADLESS-1 resolution 2100x1350 position 0 0 scale $scale
default_border none
default_floating_border none
focus_follows_mouse no
for_window [all] floating enable
CONF
export XDG_RUNTIME_DIR=$runtime
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK DBUS_SESSION_BUS_ADDRESS
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 sway -c "$work/sway.conf" >"$work/sway.log" 2>&1 &
sway_pid=$!
for _ in $(seq 50); do
    sleep 0.1
    SWAYSOCK=$(find "$runtime" -name 'sway-ipc.*.sock' | head -n 1)
    WAYLAND_DISPLAY=$(find "$runtime" -name 'wayland-?' -printf '%f\n' | head -n 1)
    [[ -z $SWAYSOCK || -z $WAYLAND_DISPLAY ]] || break
done
[[ -n $SWAYSOCK && -n $WAYLAND_DISPLAY ]] || die "sway did not start, see $work/sway.log"
export SWAYSOCK WAYLAND_DISPLAY

mkfifo "$runtime/pointer"
"$pointer" <"$runtime/pointer" >"$work/pointer.log" 2>&1 &
pointer_pid=$!
exec 3>"$runtime/pointer"

# point X Y: moves the pointer to a place of the window. wl-input counts a screen of 1600 x 1000.
point() {
    echo "move $((($1 + left) * 1600 / 1400)) $((($2 + top) * 1000 / 900))" >&3
    sleep 0.15
}
press() { echo "$1" >&3; sleep 0.15; }

# The programs of the made-up computer: one binary with the name of each.
demo=$work/demo
rm -rf "$demo"
mkdir -p "$demo/bin"
cp "$here/demo_tree" "$demo/tree"
cp "$here/sandbox.sh" "$demo/"
cp -r "$here/icons" "$demo/"
cp "$root/packaging/icons/latexo.svg" "$demo/icons/"
cc -O1 -w -o "$demo/program" "$here/demo.c"
cut -d'|' -f2 "$here/demo_tree" | sort -u | while IFS= read -r name; do
    ln "$demo/program" "$demo/bin/$name"
done
cat >"$work/passwd" <<'PASSWD'
root:x:0:0::/root:/usr/bin/bash
alex:x:1000:1000:Alex:/home/alex:/usr/bin/bash
PASSWD
# Its memory modules, and the model of its disks.
cat >"$work/dmi" <<'DMI'
E:MEMORY_ARRAY_NUM_DEVICES=2
E:MEMORY_DEVICE_0_SIZE=17179869184
E:MEMORY_DEVICE_0_TYPE=DDR5
E:MEMORY_DEVICE_0_CONFIGURED_SPEED_MTS=5600
E:MEMORY_DEVICE_1_SIZE=17179869184
E:MEMORY_DEVICE_1_TYPE=DDR5
E:MEMORY_DEVICE_1_CONFIGURED_SPEED_MTS=5600
DMI
echo "Example SSD 512GB" >"$work/model"
hardware=(--ro-bind "$work/dmi" "/run/udev/data/+dmi:id")
for model in /sys/class/block/*/device/model; do
    [[ ! -e $model ]] || hardware+=(--ro-bind "$work/model" "$(readlink -f "$model")")
done

# launch THEME VIEW: a fresh home and the app on it.
launch() {
    local theme=$1 view=$2 home=$work/home
    rm -rf "$home"
    mkdir -p "$home/.config/latexo"
    python3 "$here/demo_history.py" "$home/.config/latexo"
    cat >"$home/.config/latexo/settings.toml" <<TOML
language = "en"
theme = "$theme"
range = "${RANGE:-24h}"
tray_icon = false
check_updates = false
TOML
    # The icons of its programs, drawn for this.
    mkdir -p "$home/.local/share/applications"
    while read -r program icon; do
        printf '[Desktop Entry]\nType=Application\nName=%s\nExec=%s\nIcon=%s\n' \
            "$program" "$program" "/tmp/demo/icons/$icon.svg" >"$home/.local/share/applications/$program.desktop"
    done <<'ICONS'
firefox web
code editor
thunderbird mail
spotify music
syncthing sync
latexo latexo
ICONS
    bwrap --ro-bind / / --dev-bind /dev /dev --proc /proc --tmpfs /tmp --tmpfs /home --tmpfs /run \
        --bind "$home" /home/alex --ro-bind "$bin" /tmp/latexo --ro-bind "$demo" /tmp/demo \
        --ro-bind "$work/passwd" /etc/passwd "${hardware[@]}" --bind "$runtime" /tmp/runtime \
        --unshare-user --unshare-cgroup --uid 1000 --gid 1000 --cap-add ALL --unshare-pid --unshare-net \
        --as-pid-1 --die-with-parent --chdir /home/alex \
        --clearenv --setenv HOME /home/alex --setenv PATH /usr/bin --setenv LANG en_US.UTF-8 \
        --setenv XDG_RUNTIME_DIR /tmp/runtime --setenv WAYLAND_DISPLAY "$WAYLAND_DISPLAY" \
        --setenv DEMO /tmp/demo --setenv LATEXO_OPEN "$view" \
        /tmp/demo/sandbox.sh /tmp/latexo >"$work/app.log" 2>&1 &
    app_pid=$!
    local _
    for _ in $(seq 60); do
        sleep 0.25
        [[ -z $(rect) ]] || break
    done
    [[ -n $(rect) ]] || die "the window did not open, see $work/app.log"
    # The window may still be opening and miss the first one.
    for _ in $(seq 10); do
        swaymsg -q "[app_id=codes.tanis.latexo] resize set $width $height, move position $left $top"
        sleep 0.4
        [[ $(rect) != "$left,$top ${width}x$height" ]] || break
    done
    [[ $(rect) == "$left,$top ${width}x$height" ]] || die "the window has another size: $(rect)"
    sleep "${WAIT:-4}"
}

# The window as grim wants it: X,Y WxH.
rect() {
    swaymsg -t get_tree | jq -r '.. | objects | select(.app_id? == "codes.tanis.latexo")
        | .rect | "\(.x),\(.y) \(.width)x\(.height)"' | head -n 1
}

# save NAME THEME: captures the window and closes it.
save() {
    grim -g "$(rect)" "$work/$1-$2.png"
    magick "$work/$1-$2.png" -quality 88 -define webp:method=6 "$out/$1-$2.webp"
    echo "$1-$2.webp $(magick identify -format '%wx%h' "$out/$1-$2.webp")"
    kill "$app_pid" 2>/dev/null || true
    wait "$app_pid" 2>/dev/null || true
    app_pid=''
    sleep 0.3
}

shot() {
    local name=$1 theme=$2
    case $name in
    hero)
        launch "$theme" charts
        point 690 180
        ;;
    selection)
        RANGE=6h launch "$theme" charts
        point 100 180 && press down
        for x in 130 160 190 220 250 260; do point "$x" 180; done
        press up && point 600 20
        ;;
    cpu)
        RANGE=1m WAIT=${LONG_WAIT:-62} launch "$theme" cpu
        ;;
    processes)
        WAIT=${LONG_WAIT:-62} launch "$theme" processes
        point 100 165 && press click
        point 600 20 && sleep 1
        ;;
    connections)
        WAIT=8 launch "$theme" connections
        point 300 253 && press click
        point 600 20
        ;;
    settings) launch "$theme" settings ;;
    *) die "unknown shot $name (${all[*]})" ;;
    esac
    sleep 0.8
    save "$name" "$theme"
}

[[ $# -gt 0 ]] || set -- "${all[@]}"
for name in "$@"; do
    for theme in ${THEMES:-light dark}; do shot "$name" "$theme"; done
done
