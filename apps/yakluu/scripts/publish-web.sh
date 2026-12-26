#!/usr/bin/env bash
# Publishes the phone web app by hand: builds all of it and pushes it to a clone of the
# Pages repository (https://github.com/YaKStudios/yakstudios.github.io).
# Use: apps/yakluu/scripts/publish-web.sh <the clone>
set -euo pipefail
pages="$(cd "$1" && pwd)"
cd "$(dirname "$0")/.."
[ -z "$(git status --porcelain)" ] || { echo "Commit your changes first." >&2; exit 1; }
# Without it the page opens, but a phone can't connect.
scripts/build-wasm.sh
npm run build
ls dist-web/assets/*.wasm >/dev/null || { echo "The connection module is missing from the build." >&2; exit 1; }
git -C "$pages" pull -q --ff-only
find "$pages" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
cp -r dist-web/. "$pages/"
touch "$pages/.nojekyll"
git -C "$pages" add -A
git -C "$pages" diff --cached --quiet || git -C "$pages" commit -qm "${MESSAGE:-Publish YaKluu web app $(git rev-parse --short HEAD)}"
git -C "$pages" push
