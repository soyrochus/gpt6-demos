#!/bin/sh
set -eu

usage='Usage: start-client.sh [studio|home] [--profile DIR]
Starts one local desktop client. The default is studio.
--profile DIR opens or creates a profile at DIR and overrides TCC_PROFILE.'
usage_error() {
    printf '%s\n%s\n' "$1" "$usage" >&2
    exit 2
}

location=
profile_dir=
while [ "$#" -gt 0 ]; do
    case "$1" in
        studio|home)
            [ -z "$location" ] || usage_error 'Choose one location per client.'
            location=$1
            ;;
        --profile)
            [ -z "$profile_dir" ] || usage_error 'Specify --profile only once.'
            [ -n "${2:-}" ] || usage_error 'Provide a directory after --profile.'
            case "$2" in -*) usage_error 'Use ./ or an absolute path for a directory starting with a dash.' ;; esac
            profile_dir=$2
            shift
            ;;
        -h|--help) printf '%s\n' "$usage"; exit 0 ;;
        *) usage_error "Unknown argument: $1" ;;
    esac
    shift
done

location=${location:-studio}
case "$location" in
    studio) label=Studio ;;
    home) label=Home ;;
esac
if [ -n "$profile_dir" ]; then
    TCC_PROFILE=$profile_dir
fi
export TCC_PROFILE="${TCC_PROFILE:-${XDG_DATA_HOME:-$HOME/.local/share}/tcc-$location}"
export TCC_LABEL="${TCC_LABEL:-$label}"
manifest="$(dirname -- "$0")/Cargo.toml"
exec cargo run --offline --locked --manifest-path "$manifest" -p tincanclub-desktop -- --local
