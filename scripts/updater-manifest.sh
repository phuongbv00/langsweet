#!/usr/bin/env bash
# Writes the updater manifest (latest.json) of release TAG from its .sig assets and
# uploads it to that release, replacing any earlier one. Run by CI's publish job once
# every build has uploaded its installers; the app reads
# https://github.com/<repo>/releases/latest/download/latest.json (tauri.conf.json).
#
#   scripts/updater-manifest.sh v0.1.3 [owner/repo]
#
# tauri-plugin-updater looks for "<os>-<arch>-<installer>" first (so a .deb install
# updates with the .deb), then "<os>-<arch>". Fails, so nothing is published, when one
# of the five targets has no signed update.
set -euo pipefail

tag="${1:?usage: $0 TAG [owner/repo]}"
repo="${2:-${GITHUB_REPOSITORY:-phuongbv00/langsweet}}"
dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT

# gh resolves a draft release by its tag too.
gh release download "$tag" --repo "$repo" --pattern '*.sig' --dir "$dir"

platforms='{}'
add() { # add <platform key> <.sig file>
  local name
  name="$(basename "$2" .sig)"
  platforms="$(jq --arg key "$1" --arg url "https://github.com/$repo/releases/download/$tag/$name" \
    --rawfile signature "$2" '. + {($key): {url: $url, signature: $signature}}' <<<"$platforms")"
}

for sig in "$dir"/*.sig; do
  case "$(basename "$sig" .sig)" in
    *_aarch64.app.tar.gz) add darwin-aarch64-app "$sig"; add darwin-aarch64 "$sig" ;;
    *_x64-setup.exe) add windows-x86_64-nsis "$sig"; add windows-x86_64 "$sig" ;;
    *_x64_*.msi) add windows-x86_64-msi "$sig" ;;
    *_arm64-setup.exe) add windows-aarch64-nsis "$sig"; add windows-aarch64 "$sig" ;;
    *_amd64.AppImage) add linux-x86_64-appimage "$sig"; add linux-x86_64 "$sig" ;;
    *_aarch64.AppImage) add linux-aarch64-appimage "$sig"; add linux-aarch64 "$sig" ;;
    *_amd64.deb) add linux-x86_64-deb "$sig" ;;
    *_arm64.deb) add linux-aarch64-deb "$sig" ;;
    *.x86_64.rpm) add linux-x86_64-rpm "$sig" ;;
    *.aarch64.rpm) add linux-aarch64-rpm "$sig" ;;
    *) echo "Skipping $(basename "$sig"): no updater target" >&2 ;;
  esac
done

missing=()
for key in darwin-aarch64 windows-x86_64 windows-aarch64 linux-x86_64 linux-aarch64; do
  jq -e --arg key "$key" 'has($key)' <<<"$platforms" > /dev/null || missing+=("$key")
done
if (( ${#missing[@]} )); then
  echo "No signed update for: ${missing[*]}" >&2
  exit 1
fi

notes="$(gh release view "$tag" --repo "$repo" --json body --jq .body)"
jq -n --arg version "${tag#v}" --arg notes "$notes" --arg date "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
  --argjson platforms "$platforms" \
  '{version: $version, notes: $notes, pub_date: $date, platforms: $platforms}' > "$dir/latest.json"
jq '.platforms | keys' "$dir/latest.json"
gh release upload "$tag" "$dir/latest.json" --repo "$repo" --clobber
