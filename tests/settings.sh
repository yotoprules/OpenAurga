#!/bin/sh
# Tries the settings commands against mock_settings.py, over the network and over a made-up Bluetooth service.
# Needs openssl, dbus-daemon, python3-dbus and python3-gi. Takes about two minutes, most of it for the firmware.
set -eu
cd "$(dirname "$0")/.."
cargo build -q -p openaurga-bluetooth --example settings
try=${CARGO_TARGET_DIR:-target}/debug/examples/settings
work=$(mktemp -d)
cat > "$work/bus.conf" <<X
<busconfig><type>system</type><listen>unix:path=$work/bus</listen><auth>EXTERNAL</auth>
<policy context="default"><allow own="*"/><allow send_destination="*"/><allow receive_sender="*"/><allow eavesdrop="true"/></policy></busconfig>
X
dbus-daemon --config-file="$work/bus.conf" --nofork & bus=$!
export DBUS_SYSTEM_BUS_ADDRESS="unix:path=$work/bus"
sleep 2
${PYTHON:-/usr/bin/python3} tests/mock_settings.py --passcode hunter22 --bind 127.0.0.2 --bluetooth & bluetooth=$!
${PYTHON:-/usr/bin/python3} tests/mock_settings.py --passcode hunter22 --bind 127.0.0.1 & network=$!
trap 'kill $bluetooth $network $bus' EXIT
sleep 2
"$try" bluetooth & one=$!
"$try" 127.0.0.1 & two=$!
wait $one
wait $two
