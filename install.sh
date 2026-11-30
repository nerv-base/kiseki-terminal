#!/usr/bin/env sh
# Kiseki Terminal v2 installer entrypoint (delegates to scripts/install.sh).
#
# Usage (local checkout):
#   ./install.sh
#   ./install.sh --lang zh --skip-fonts
#
# Usage (recommended remote one-liner):
#   curl -fsSL https://kisekiterm.dev/install.sh | sh

set -eu

SCRIPT_DIR=""
if [ -n "${0:-}" ] && [ -f "$0" ]; then
  SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
fi

if [ -n "$SCRIPT_DIR" ] && [ -f "$SCRIPT_DIR/scripts/install.sh" ]; then
  exec sh "$SCRIPT_DIR/scripts/install.sh" "$@"
fi

TMP_INSTALLER=$(mktemp "${TMPDIR:-/tmp}/kiseki-install.XXXXXX")
trap 'rm -f "$TMP_INSTALLER"' EXIT HUP INT TERM

if command -v curl >/dev/null 2>&1; then
  curl -fsSL https://kisekiterm.dev/install.sh -o "$TMP_INSTALLER"
elif command -v wget >/dev/null 2>&1; then
  wget -qO "$TMP_INSTALLER" https://kisekiterm.dev/install.sh
else
  printf '%s\n' "Error: curl or wget is required. Visit https://kisekiterm.dev for install instructions." >&2
  exit 1
fi

sh "$TMP_INSTALLER" "$@"
