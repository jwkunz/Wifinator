#!/bin/sh
# Joins a real Wi-Fi station (wpa_supplicant) to the Wifinator access point on this computer, through the kernel's
# simulated radios (mac80211_hwsim), and exchanges traffic. No radio signal is transmitted.
#
#     cargo build --release -p wifi-ap
#     sudo scripts/hwsim-test.sh            # WPA2
#     sudo scripts/hwsim-test.sh open       # an open network
#
# Needs root, wpa_supplicant, iw, and the module. It loads the module, puts the simulated station in its own network
# namespace so that traffic really crosses the "air", and removes everything again. Your own Wi-Fi is not touched.
# Logs stay in target/hwsim/.
set -eu

mode=${1:-wpa2}
case $mode in wpa2 | open) ;; *) echo "usage: $0 [wpa2|open]" >&2; exit 2 ;; esac

root=$(cd "$(dirname "$0")/.." && pwd)
daemon=$root/target/release/wifinator-ap
logs=$root/target/hwsim
namespace=wifinator-sta
tap=wfn-tap0
ssid=wifinator-test
passphrase="only for the simulation"
daemon_pid=
supplicant_pid=
loaded=

fail() {
    echo "FAIL: $*" >&2
    echo "--- access point log (end)" >&2
    tail -n 30 "$logs/ap.log" >&2 2>/dev/null || true
    echo "--- wpa_supplicant log (end)" >&2
    tail -n 40 "$logs/supplicant.log" >&2 2>/dev/null || true
    exit 1
}

[ "$(id -u)" = 0 ] || { echo "run this with sudo" >&2; exit 1; }
[ -x "$daemon" ] || { echo "build first: cargo build --release -p wifi-ap" >&2; exit 1; }
for tool in modprobe ip iw wpa_supplicant wpa_cli ping; do
    command -v "$tool" >/dev/null || { echo "$tool is not installed" >&2; exit 1; }
done
if [ -d /sys/module/mac80211_hwsim ]; then
    echo "mac80211_hwsim is already loaded; unload it first (modprobe -r mac80211_hwsim) if nothing else uses it" >&2
    exit 1
fi
if ip -4 addr show | grep -q 'inet 10\.99\.0\.'; then
    echo "10.99.0.0/24 is in use on this computer" >&2
    exit 1
fi
if ip netns list | grep -qw "$namespace"; then
    echo "network namespace $namespace already exists" >&2
    exit 1
fi

cleanup() {
    [ -z "$supplicant_pid" ] || kill "$supplicant_pid" 2>/dev/null || true
    [ -z "$daemon_pid" ] || kill "$daemon_pid" 2>/dev/null || true
    sleep 0.5
    ip netns del "$namespace" 2>/dev/null || true
    [ -z "$loaded" ] || modprobe -r mac80211_hwsim 2>/dev/null || true
    # The logs belong to whoever ran sudo.
    [ -z "${SUDO_UID:-}" ] || chown -R "$SUDO_UID:${SUDO_GID:-$SUDO_UID}" "$logs" 2>/dev/null || true
}
trap cleanup EXIT
trap 'exit 130' INT TERM

rm -rf "$logs"
mkdir -p "$logs"

before=$(ls /sys/class/ieee80211 2>/dev/null || true)
modprobe mac80211_hwsim radios=1
loaded=yes
sleep 1
phy=
for candidate in $(ls /sys/class/ieee80211); do
    echo "$before" | grep -qx "$candidate" || phy=$candidate
done
[ -n "$phy" ] || fail "the simulated radio did not appear"

ip netns add "$namespace"
iw phy "$phy" set netns name "$namespace"
station=$(ip netns exec "$namespace" iw dev | awk '$1 == "Interface" { print $2; exit }')
[ -n "$station" ] || fail "no station interface in the namespace"

if [ "$mode" = open ]; then
    WIFINATOR_PASSPHRASE='' "$daemon" --ssid "$ssid" --open --channel 1 --tap "$tap" >"$logs/ap.log" 2>&1 &
    security='key_mgmt=NONE'
else
    WIFINATOR_PASSPHRASE="$passphrase" "$daemon" --ssid "$ssid" --channel 1 --tap "$tap" >"$logs/ap.log" 2>&1 &
    security="key_mgmt=WPA-PSK
    proto=RSN
    pairwise=CCMP
    group=CCMP
    psk=\"$passphrase\""
fi
daemon_pid=$!
sleep 1
kill -0 "$daemon_pid" 2>/dev/null || fail "the access point did not start"
command -v nmcli >/dev/null && nmcli device set "$tap" managed no 2>/dev/null || true
ip addr add 10.99.0.1/24 dev "$tap"
ip link set "$tap" up

cat >"$logs/supplicant.conf" <<CONF
ctrl_interface=$logs/control
network={
    ssid="$ssid"
    scan_freq=2412
    freq_list=2412
    $security
}
CONF
ip netns exec "$namespace" wpa_supplicant -i "$station" -c "$logs/supplicant.conf" -d -t -f "$logs/supplicant.log" &
supplicant_pid=$!

joined=
for _ in $(seq 60); do
    if ip netns exec "$namespace" wpa_cli -p "$logs/control" -i "$station" status 2>/dev/null |
        grep -qx 'wpa_state=COMPLETED'; then
        joined=yes
        break
    fi
    sleep 0.5
done
[ -n "$joined" ] || fail "the station did not join within 30 s"
echo "ok: the station joined ($mode)"

ip netns exec "$namespace" ip addr add 10.99.0.2/24 dev "$station"
ip netns exec "$namespace" ip link set "$station" up
sleep 1

ip netns exec "$namespace" ping -c 20 -i 0.1 -W 2 10.99.0.1 >"$logs/ping-small.txt" || fail "ping to the host"
echo "ok: station to host, $(grep 'packet loss' "$logs/ping-small.txt")"
ip netns exec "$namespace" ping -c 20 -i 0.1 -W 2 -s 1400 10.99.0.1 >"$logs/ping-large.txt" || fail "large frames"
echo "ok: large frames, $(grep 'packet loss' "$logs/ping-large.txt")"
ping -c 10 -i 0.1 -W 2 10.99.0.2 >"$logs/ping-back.txt" || fail "ping to the station"
echo "ok: host to station, $(grep 'packet loss' "$logs/ping-back.txt")"
# Forget the station's address so that the host must ask everyone again: a group frame under the group key.
ip neigh flush dev "$tap"
ping -c 3 -W 2 10.99.0.2 >"$logs/ping-arp.txt" || fail "broadcast (ARP) to the station"
echo "ok: broadcast to the station"

echo "PASS ($mode)"
