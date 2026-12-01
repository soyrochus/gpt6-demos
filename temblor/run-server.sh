#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
set -eu

project_dir=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
case ${1:-} in
    -h|--help) ;;
    *) set -- --assets "$project_dir/release" "$@" ;;
esac
exec cargo run --locked --release --manifest-path "$project_dir/Cargo.toml" -p temblor-server -- "$@"
