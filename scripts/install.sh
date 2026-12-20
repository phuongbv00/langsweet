#!/usr/bin/env bash
# Builds LangSweet and installs it to /Applications (replacing any older copy), then launches it.
set -euo pipefail
cd "$(dirname "$0")/.."

scripts/build-app.sh
pkill -f "LangSweet.app/Contents/MacOS/" 2>/dev/null || true
# `open` fails with -600 while the old copy is still quitting, so wait for it (up to 5 s).
for _ in $(seq 50); do
  pgrep -f "LangSweet.app/Contents/MacOS/" >/dev/null || break
  sleep 0.1
done
rm -rf /Applications/LangSweet.app
cp -R build/LangSweet.app /Applications/
open /Applications/LangSweet.app
echo "Installed /Applications/LangSweet.app"
