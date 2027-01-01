#!/usr/bin/env bash
# Rebuild the self-contained README images with librsvg. Not needed to build Slime.
set -euo pipefail
cd "$(dirname "$0")"
rsvg-convert wordmark.svg -o ../docs/brand/slime.png
rsvg-convert --stylesheet dark.css wordmark.svg -o ../docs/brand/slime-dark.png
