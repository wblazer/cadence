#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
source "${CADENCE_SOURCE:?Set CADENCE_SOURCE to the Cadence checkout}/.env-local/runtime"
work="$(mktemp -d "$PWD/run.XXXXXX")"
export CADENCE_HOME="$work/data" CADENCE_SOCKET="$work/studio.sock"
export FIXTURE_STATE="$work/state" FIXTURE_MIDI="$work/notes" FIXTURE_CALLS="$work/calls"
export ALSA_CONFIG_PATH="$work/no-hardware.conf"
touch "$ALSA_CONFIG_PATH"
mkfifo -m 600 "$FIXTURE_MIDI"
cc -fPIC -Wall -Werror -c -o "$PWD/seq.o" fixture.c $(pkg-config --cflags alsa)
cargo rustc --offline --locked -p cadence -j2 --tests --message-format=json -- -C "link-arg=$PWD/seq.o" > "$work/build.json" || { jq -r 'select(.reason=="compiler-message")|.message.rendered' "$work/build.json"; exit 1; }
bin=$(jq -r 'select(.executable and .target.name=="cadence")|.executable' "$work/build.json")
nm "$bin" | rg ' T snd_seq_' > "$work/symbols"
rg ' T snd_seq_(open|subscribe_port|event_input|query_next_client)$' "$work/symbols"
test "$(rg -c ' T snd_seq_(open|subscribe_port|event_input|query_next_client)$' "$work/symbols")" -eq 4
"$bin" --list | rg '^fixture::mock_alsa_controller_to_agent:'
if [[ "${1:-}" == trace ]]; then
    strace -f -qq -e trace=open,openat,openat2,connect -o "$work/trace" "$bin" --exact fixture::mock_alsa_controller_to_agent --nocapture
    if rg '/dev/snd|/dev/midi|/dev/dsp|pulseaudio|pipewire-0|AF_INET' "$work/trace"; then exit 1; fi
    printf 'No physical MIDI, audio or network access found in traced opens/connects.\n'
else
    "$bin" --exact fixture::mock_alsa_controller_to_agent --nocapture
fi
printf 'Fixture calls:\n'
rg '.' "$FIXTURE_CALLS"
