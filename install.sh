#!/bin/sh
# Crabwatch installer for macOS and Linux.
#   curl -fsSL https://raw.githubusercontent.com/sikalosstef/crabwatch/main/install.sh | sh
#
# Downloads the latest release binary for this machine, installs it to ~/.crabwatch,
# adds observer hooks for Claude Code (and Codex / Gemini CLI if installed), sets it to
# start at login, then starts the overlay.
set -e

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)          asset=crabwatch-macos-arm64 ;;
  Darwin-x86_64)         asset=crabwatch-macos-x64 ;;
  Linux-x86_64|Linux-amd64) asset=crabwatch-linux-x64 ;;
  *) echo "Sorry, no Crabwatch build for $(uname -s) $(uname -m) yet."; exit 1 ;;
esac

url="https://github.com/sikalosstef/crabwatch/releases/latest/download/$asset"
tmp="$(mktemp)"
echo "Downloading Crabwatch ($asset)..."
curl -fsSL "$url" -o "$tmp"
chmod +x "$tmp"

pkill -x crabwatch 2>/dev/null || true
sleep 0.5
echo "Installing..."
"$tmp" install
rm -f "$tmp"

nohup "$HOME/.crabwatch/crabwatch" >/dev/null 2>&1 &
echo
echo "Crabwatch is running. Open its settings with: ~/.crabwatch/crabwatch settings"
echo "Restart any open Claude Code / Codex / Gemini sessions so they load the hooks."
echo "Codex only: approve the new hooks once with /hooks inside Codex."
