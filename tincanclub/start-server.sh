#!/bin/sh
set -eu

usage='Usage: start-server.sh
Starts the local rendezvous server in the foreground (default 127.0.0.1:8787).'
case "$#:${1:-}" in
    0:) ;;
    1:-h|1:--help) printf '%s\n' "$usage"; exit 0 ;;
    *) printf '%s\n' "$usage" >&2; exit 2 ;;
esac

manifest="$(dirname -- "$0")/Cargo.toml"
exec cargo run --offline --locked --manifest-path "$manifest" -p tincanclub-rendezvous
