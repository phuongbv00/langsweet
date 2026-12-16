#!/usr/bin/env bash
# Builds qTranslate and installs it to /Applications (replacing any older copy), then launches it.
set -euo pipefail
cd "$(dirname "$0")/.."

scripts/build-app.sh
pkill -f "qTranslate.app/Contents/MacOS/" 2>/dev/null || true
# `open` fails with -600 while the old copy is still quitting, so wait for it (up to 5 s).
for _ in $(seq 50); do
  pgrep -f "qTranslate.app/Contents/MacOS/" >/dev/null || break
  sleep 0.1
done
rm -rf /Applications/qTranslate.app
cp -R build/qTranslate.app /Applications/
open /Applications/qTranslate.app
echo "Installed /Applications/qTranslate.app"
