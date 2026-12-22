#!/system/bin/sh
# wifi-up.sh [DIR] [CONF] [RUN] — bring Wi-Fi up on an NW-A50-series player, as root.
#
#   DIR    holds the four modules, wpa_supplicant, wpa_cli and dhcp.sh   (default /tmp/wifi)
#   CONF   wpa_supplicant's network list                                  (default DIR/wpa.conf)
#   RUN    writable state: control socket, DHCP pid, DNS                 (default /tmp/cinder-wifi;
#          DIR may be read-only, as /system/vendor/cinder/wifi is)
#
# Loads compat, cfg80211, mtk_wmt_wifi_soc and wlan_mt (once per boot), powers the Wi-Fi function
# through WMT, gives the interface this player's own address, joins, and leaves udhcpc running for
# renewals. Exit 0 = associated and leased; the last line says what failed otherwise.
D="${1:-/tmp/wifi}"
CONF="${2:-$D/wpa.conf}"
RUN="${3:-/tmp/cinder-wifi}"
mkdir -p "$RUN" && chmod 700 "$RUN"
export WIFI_RUN="$RUN"   # dhcp.sh reads it
say() { echo "wifi-up: $*"; }

# The driver has no calibration file, so it would make up 00:08:22 plus three bytes of the boot
# clock — a new address on every power-on. Give it one derived from this player's eMMC CID instead:
# stable across boots, different per player, and locally administered (02:...), so it can never
# clash with a manufacturer's. wlan_mt takes it as `mac=` (patches/0002), so it is fixed per boot.
cid="$(cat /sys/block/mmcblk0/device/cid 2>/dev/null)"
mac=""
[ -n "$cid" ] && mac="02:$(echo "$cid" | busybox md5sum | cut -c1-10 | busybox sed 's/\(..\)/\1:/g; s/:$//')"
if ! grep -q '^wlan_mt ' /proc/modules; then
    for m in compat cfg80211 mtk_wmt_wifi_soc; do
        grep -q "^$m " /proc/modules || insmod "$D/$m.ko" || { say "insmod $m failed"; exit 1; }
    done
    insmod "$D/wlan_mt.ko" ${mac:+mac=$mac} || { say "insmod wlan_mt failed"; exit 1; }
fi
echo 1 > /dev/wmtWifi || { say "WMT would not power Wi-Fi"; exit 1; }
i=0; while [ ! -e /sys/class/net/wlan0 ] && [ $i -lt 20 ]; do sleep 1; i=$((i + 1)); done
[ -e /sys/class/net/wlan0 ] || { say "no wlan0 after 20 s"; exit 1; }

# The driver runs its transmit thread at real-time priority, and that thread spins for about 1 s when
# the link goes. With one core awake (an idle player) nothing else ran meanwhile: the screen stood
# still for 1.6-1.8 s and `wifi-down.sh` itself waited (2026-12-21). At normal priority it takes its
# turn: 0.5 s to switch off, no freeze. A new thread each power-on, so this is done each time.
for p in $(busybox pgrep soc_tx_thread); do busybox chrt -o -p 0 "$p" >/dev/null 2>&1; done

busybox ifconfig wlan0 up || { say "wlan0 would not come up"; exit 1; }

[ -f "$CONF" ] || { say "no network list at $CONF"; exit 1; }
"$D/wpa_cli" -p "$RUN/ctrl" -i wlan0 status >/dev/null 2>&1 \
    || "$D/wpa_supplicant" -B -D nl80211 -i wlan0 -c "$CONF" >/dev/null   # CONF names RUN/ctrl
# Nothing saved yet: up for Select network to scan, nothing to join.
grep -q 'network=' "$CONF" || { say "up: no saved network"; exit 0; }
# One DHCP client: joining another network runs this again with the last one still asking, and
# wifi-down.sh knows only the newest pid.
dhcp() {
    [ -f "$RUN/udhcpc.pid" ] && kill "$(cat "$RUN/udhcpc.pid")" 2>/dev/null
    busybox udhcpc -i wlan0 -b -p "$RUN/udhcpc.pid" -t 8 -s "$D/dhcp.sh" >/dev/null 2>&1
}

# 60 s, not 30: on 2026-11-11 a player at -69 dBm needed 36.6 s from interface up to link ready
# (five 2 s scans, 5 s apart, before wpa_supplicant tried the network at all), so 30 s said "did
# not join" seconds before it joined. The same player joined in 7 s an hour later: why some joins
# need five scans is not known.
i=0; while [ $i -lt 60 ]; do
    "$D/wpa_cli" -p "$RUN/ctrl" -i wlan0 status 2>/dev/null | grep -q '^wpa_state=COMPLETED' && break
    sleep 1; i=$((i + 1))
done
# A join that comes later still needs an address: wpa_supplicant keeps trying after this gives up,
# and a player that joined at 40 s sat "connected" with no address (11-10). udhcpc -b keeps asking.
[ $i -lt 60 ] || {
    dhcp
    say "did not join a network in 60 s"; exit 1
}

# 802.11 power save: the radio sleeps between beacons while nothing is sent, which is what phones
# do. The driver starts with it off. With it on, internet radio streamed 58 s of 58 without a stall
# (2026-11-05); the battery saving itself is not yet measured.
"$D/iw" dev wlan0 set power_save on 2>/dev/null

dhcp
i=0; while ! busybox ifconfig wlan0 | grep -q 'inet addr' && [ $i -lt 15 ]; do sleep 1; i=$((i + 1)); done
busybox ifconfig wlan0 | grep -q 'inet addr' || { say "joined, but no address from DHCP"; exit 1; }
say "up: $(busybox ifconfig wlan0 | busybox sed -n 's/.*inet addr:\([0-9.]*\).*/\1/p') on $(busybox cat /sys/class/net/wlan0/address)"
