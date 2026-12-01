#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
set -eu

case ${1:-} in
    -h|--help) echo "Usage: $0 [http(s)://server/]"; exit 0 ;;
    "") set -- --server http://127.0.0.1:3015/ ;;
    http://*|https://*) set -- --server "$@" ;;
esac
cd "$(dirname "$0")"
if command -v cargo >/dev/null 2>&1; then
    exec cargo run --locked --release -p temblor-desktop -- "$@"
fi
exec ./play-native "$@"
