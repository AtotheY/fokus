#!/bin/bash
set -euo pipefail
[[ $EUID -eq 0 ]] || { echo "Administrator approval required." >&2; exit 1; }
base="/Library/Application Support/Curbox"
/bin/launchctl bootout system/io.github.rezayov.curbox 2>/dev/null || true
if /bin/launchctl print system/io.github.rezayov.curbox >/dev/null 2>&1; then
  echo "Service is still loaded. Retry removal." >&2
  exit 1
fi
"$base/fokus-helper" --clear
/bin/rm -f /var/run/io.github.rezayov.curbox.sock /Library/LaunchDaemons/io.github.rezayov.curbox.plist "$base/fokus-helper" "$base/rules.json" "$base/uninstall-helper.sh"
/bin/rmdir "$base" || true
