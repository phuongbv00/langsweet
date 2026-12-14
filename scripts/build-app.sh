#!/usr/bin/env bash
# Builds build/qTranslate.app with the Tauri CLI (macOS only).
#
#   scripts/build-app.sh                       # first "Apple Development" identity, else ad-hoc
#   APPLE_SIGNING_IDENTITY="Apple Development: …" scripts/build-app.sh
#
# With a real signing identity, macOS keeps the Accessibility permission across
# rebuilds; with ad-hoc signing you may need to re-grant it after each build.
# On Windows and Linux run `npm run tauri build` in desktop/ instead.
set -euo pipefail
cd "$(dirname "$0")/.."

# Prefer a stable "Apple Development" identity: macOS ties the Accessibility
# permission to the signature, and ad-hoc signatures change on every build.
if [[ -z "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  APPLE_SIGNING_IDENTITY="$(security find-identity -v -p codesigning | awk -F'"' '/Apple Development/ {print $2; exit}')"
  APPLE_SIGNING_IDENTITY="${APPLE_SIGNING_IDENTITY:--}"
fi
export APPLE_SIGNING_IDENTITY

(cd desktop && npm ci && npm run tauri build -- --bundles app)

rm -rf build/qTranslate.app
mkdir -p build
cp -R desktop/target/release/bundle/macos/qTranslate.app build/
echo "Signed with: $APPLE_SIGNING_IDENTITY"
echo "Built build/qTranslate.app"
