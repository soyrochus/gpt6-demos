#!/bin/sh
set -eu

usage='Usage: start-client.sh [studio|home]
Starts one local desktop client. The default profile is studio.'
if [ "$#" -gt 1 ]; then
    printf '%s\n' "$usage" >&2
    exit 2
fi
location=${1-studio}
case "$location" in
    studio) label=Studio ;;
    home) label=Home ;;
    -h|--help) printf '%s\n' "$usage"; exit 0 ;;
    *) printf '%s\n' "$usage" >&2; exit 2 ;;
esac

export TCC_PROFILE="${TCC_PROFILE:-${XDG_DATA_HOME:-$HOME/.local/share}/tcc-$location}"
export TCC_LABEL="${TCC_LABEL:-$label}"
manifest="$(dirname -- "$0")/Cargo.toml"
exec cargo run --offline --locked --manifest-path "$manifest" -p tincanclub-desktop -- --local
