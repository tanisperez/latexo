#!/usr/bin/env bash
# Runs inside the sandbox of capture.sh: brings up a network with nobody in it but another
# namespace, starts the made-up processes and then Latexo.
set -euo pipefail

# The other side of every connection, in a network of its own: the last line of the tree.
DEMO_LINE=$(($(wc -l <"$DEMO/tree") - 1)) unshare --net "$DEMO/bin/dbus-daemon" &
peer=$!
sleep 0.3
ip link add eth0 type veth peer name eth1 netns "$peer"
ip addr add 192.0.2.10/24 dev eth0
ip link set eth0 up
ip route add default dev eth0
nsenter --target "$peer" --net sh -c 'ip addr add 198.51.100.24/24 dev eth1
    ip link set eth1 up; ip route add default dev eth1'

# The interfaces of this network, not the ones of the real computer.
mkdir /tmp/sys
mount -t sysfs sysfs /tmp/sys
for folder in devices/virtual/net class/net; do mount --bind "/tmp/sys/$folder" "/sys/$folder"; done

DEMO_LINE=0 "$DEMO/bin/systemd" &
sleep 1
exec "$@"
