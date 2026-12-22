#!/usr/bin/env bash
cadence_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ -d /run/current-system && -x "$(command -v nix)" ]]; then
    cadence_env="$cadence_root/.env-local/runtime"
    if [[ ! -r "$cadence_env" || "$cadence_root/nix/env.nix" -nt "$cadence_env.stamp" ]]; then
        mkdir -p "$cadence_root/.env-local"
        nix build --impure --file "$cadence_root/nix/env.nix" --out-link "$cadence_env" || return 1
        touch "$cadence_env.stamp" || return 1
    fi
    source "$cadence_env"
fi
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
