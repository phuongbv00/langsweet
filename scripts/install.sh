#!/usr/bin/env bash
# Builds qTranslate and installs it to /Applications (replacing any older copy), then launches it.
set -euo pipefail
cd "$(dirname "$0")/.."

scripts/build-app.sh
pkill -f "qTranslate.app/Contents/MacOS/" 2>/dev/null || true
rm -rf /Applications/qTranslate.app
cp -R build/qTranslate.app /Applications/
open /Applications/qTranslate.app
echo "Installed /Applications/qTranslate.app"
