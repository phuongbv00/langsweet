#!/usr/bin/env bash
# Puts the LangSweet signing certificate in a throwaway keychain, so that codesign
# (through `APPLE_SIGNING_IDENTITY="LangSweet Self-Signed"`) signs with it. CI and
# scripts/build-app.sh both use it, so release and local builds carry the same
# signature, and macOS keeps the Accessibility permission across updates.
#
#   keychain="$(scripts/signing-keychain.sh create)"   # prints the keychain's path
#   scripts/signing-keychain.sh delete "$keychain"
#
# The .p12 and its password come from LANGSWEET_SIGNING_P12 (base64) and
# LANGSWEET_SIGNING_PASSWORD (the CI secrets), else from ~/.langsweet-signing/
# (langsweet-signing.p12, p12-password.txt). `create` exits with 3 when there is none.
#
# Tauri's own import (APPLE_CERTIFICATE) is not used: it only accepts certificates
# named like Apple's ("Developer ID Application: …"). The login keychain is not touched;
# the throwaway keychain is only added to the search list until `delete`.
set -euo pipefail

identity="LangSweet Self-Signed"
dir="$HOME/.langsweet-signing"

case "${1:-}" in
  create)
    work="$(mktemp -d)"
    trap 'rm -rf "$work"' EXIT
    if [[ -n "${LANGSWEET_SIGNING_P12:-}" ]]; then
      printf '%s' "$LANGSWEET_SIGNING_P12" | base64 --decode > "$work/cert.p12"
      password="${LANGSWEET_SIGNING_PASSWORD:?LANGSWEET_SIGNING_PASSWORD is not set}"
    elif [[ -f "$dir/langsweet-signing.p12" ]]; then
      cp "$dir/langsweet-signing.p12" "$work/cert.p12"
      password="$(cat "$dir/p12-password.txt")"
    else
      echo "No LangSweet signing certificate (LANGSWEET_SIGNING_P12 or $dir)." >&2
      exit 3
    fi

    keychain="$(mktemp -d)/langsweet-signing.keychain-db"
    keychain_password="$(openssl rand -hex 16)"
    security create-keychain -p "$keychain_password" "$keychain"
    security set-keychain-settings "$keychain" # no auto-lock
    security unlock-keychain -p "$keychain_password" "$keychain"
    security import "$work/cert.p12" -k "$keychain" -P "$password" -T /usr/bin/codesign >/dev/null
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$keychain_password" "$keychain" >/dev/null
    # codesign looks for the identity in the keychains of the search list.
    current=()
    while IFS= read -r line; do
      line="${line//\"/}"
      line="${line#"${line%%[![:space:]]*}"}"
      [[ -n "$line" ]] && current+=("$line")
    done < <(security list-keychains -d user)
    security list-keychains -d user -s "${current[@]}" "$keychain"

    security find-identity -p codesigning "$keychain" | grep -q "\"$identity\"" ||
      { echo "The certificate holds no identity named \"$identity\"." >&2; exit 1; }
    echo "$keychain"
    ;;
  delete)
    keychain="${2:?usage: $0 delete <keychain>}"
    # Also takes it off the search list.
    security delete-keychain "$keychain" 2>/dev/null || true
    rm -rf "$(dirname "$keychain")"
    ;;
  *)
    echo "usage: $0 create | delete <keychain>" >&2
    exit 2
    ;;
esac
