#!/usr/bin/env bash
# Installs (or updates) the latest LangSweet release on Linux and opens it:
#
#   curl -fsSL https://raw.githubusercontent.com/phuongbv00/langsweet/main/scripts/install-linux.sh | bash
#
# Uses the .deb on Debian and Ubuntu and the .rpm on Fedora and openSUSE, so the system
# installs everything LangSweet needs.
set -euo pipefail

main() {
  local repo="phuongbv00/langsweet" machine pattern url dir file
  machine="$(uname -m)"
  if command -v apt-get > /dev/null; then
    case "$machine" in
      x86_64) pattern='_amd64\.deb' ;;
      aarch64) pattern='_arm64\.deb' ;;
      *) echo "LangSweet has no build for $machine." >&2; exit 1 ;;
    esac
  elif command -v dnf > /dev/null || command -v zypper > /dev/null; then
    case "$machine" in
      x86_64 | aarch64) pattern="\\.$machine\\.rpm" ;;
      *) echo "LangSweet has no build for $machine." >&2; exit 1 ;;
    esac
  else
    echo "No apt, dnf or zypper here: use the AppImage from https://github.com/$repo/releases/latest" >&2
    exit 1
  fi

  url="$(curl -fsSL "https://api.github.com/repos/$repo/releases/latest" |
    grep -oE '"browser_download_url": *"[^"]+"' | cut -d'"' -f4 | grep -E "$pattern\$" | head -n 1)" || true
  if [ -z "$url" ]; then
    echo "Could not find the installer in the latest release of $repo." >&2
    exit 1
  fi

  dir="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$dir'" EXIT
  chmod 755 "$dir" # apt reads the file as another user
  file="$dir/$(basename "$url")"
  echo "Downloading $(basename "$url")…"
  curl -fL --progress-bar -o "$file" "$url"

  local sudo=""
  [ "$(id -u)" -eq 0 ] || sudo="sudo"
  if command -v apt-get > /dev/null; then
    $sudo apt-get update
    $sudo apt-get install -y "$file"
  elif command -v dnf > /dev/null; then
    $sudo dnf install -y "$file"
  else
    $sudo zypper --non-interactive install --allow-unsigned-rpm "$file"
  fi

  if [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ] && [ "$(id -u)" -ne 0 ]; then
    setsid langsweet > /dev/null 2>&1 < /dev/null &
    echo "LangSweet is running: look for its icon in the top bar."
  else
    echo "Installed. Open LangSweet from the app menu."
  fi
}

main
