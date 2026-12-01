#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
set -eu

usage() { echo "Usage: $0 [http(s)://server/]"; }
if [ "$#" -gt 1 ]; then usage >&2; exit 2; fi
url=${1-http://127.0.0.1:3015/}
case "$url" in
    -h|--help) usage; exit 0 ;;
    http://*|https://*) ;;
    *) usage >&2; exit 2 ;;
esac

case $(uname -s) in
    Darwin) exec open "$url" ;;
    Linux)  exec xdg-open "$url" ;;
    *) echo "Open $url in a WebGPU-capable browser." >&2; exit 1 ;;
esac
