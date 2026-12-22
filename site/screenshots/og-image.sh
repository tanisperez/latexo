#!/usr/bin/env bash
# Renders og.html into site/img/og.png with Chrome, after the hero screenshot changes.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
profile=$(mktemp -d)
trap 'rm -rf "$profile"' EXIT
"${CHROME:-google-chrome-stable}" --headless=new --user-data-dir="$profile" --hide-scrollbars \
    --allow-file-access-from-files --window-size=1200,630 --virtual-time-budget=3000 \
    --screenshot="$PWD/../img/og.png" "file://$PWD/og.html" 2>/dev/null
