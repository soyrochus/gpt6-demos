#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
set -eu

exec "$(dirname "$0")/play-native" "$@"
