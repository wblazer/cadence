#!/bin/sh
set -eu
out=$(realpath "${1:?pass the renderer and driver build directory}")
cd "$(dirname "$0")/../../.."
${CC:-cc} ${CPPFLAGS:-} -O2 -I"$out" blood/device/check/monitor.c \
    -Wl,--wrap=cadence_device_render,--wrap=cadence_device_submit \
    -L"$out" -lcadence_device -lcadence_renderer ${LDFLAGS:-} \
    -lasound -lm -ldl -pthread -o "$out/monitor"
"$out/monitor" blood/catalog/assets/apricot-radio.cadence
