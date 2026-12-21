#!/usr/bin/env bash
# Builds build/LangSweet.app with the Tauri CLI (macOS only).
#
#   scripts/build-app.sh                       # signing identity chosen as below
#   APPLE_SIGNING_IDENTITY="Apple Development: …" scripts/build-app.sh
#
# Signing, first match: APPLE_SIGNING_IDENTITY if set; the LangSweet certificate in
# ~/.langsweet-signing/ (the one CI signs releases with, see scripts/signing-keychain.sh);
# the first "Apple Development" identity; else ad-hoc. macOS ties the Accessibility
# permission to the signature: with the LangSweet certificate, a local build and a
# release share it; with ad-hoc signing it must be granted again after each build.
# On Windows and Linux run `npm run tauri build` in desktop/ instead.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ -z "${APPLE_SIGNING_IDENTITY:-}" ]]; then
  status=0
  keychain="$(scripts/signing-keychain.sh create)" || status=$?
  if [[ $status -eq 0 ]]; then
    trap 'scripts/signing-keychain.sh delete "$keychain"' EXIT
    APPLE_SIGNING_IDENTITY="LangSweet Self-Signed"
  elif [[ $status -eq 3 ]]; then
    APPLE_SIGNING_IDENTITY="$(security find-identity -v -p codesigning | awk -F'"' '/Apple Development/ {print $2; exit}')"
    APPLE_SIGNING_IDENTITY="${APPLE_SIGNING_IDENTITY:--}"
  else
    exit "$status"
  fi
fi
export APPLE_SIGNING_IDENTITY

(cd desktop && npm ci && npm run tauri build -- --bundles app)

rm -rf build/LangSweet.app
mkdir -p build
cp -R desktop/target/release/bundle/macos/LangSweet.app build/
echo "Signed with: $APPLE_SIGNING_IDENTITY"
echo "Built build/LangSweet.app"
