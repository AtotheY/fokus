#!/bin/bash
set -euo pipefail
[[ $EUID -eq 0 ]] || { echo "Administrator approval required." >&2; exit 1; }
base="/Library/Application Support/Nomore"
/bin/launchctl bootout system/io.github.rezayov.nomore 2>/dev/null || true
if /bin/launchctl print system/io.github.rezayov.nomore >/dev/null 2>&1; then
  echo "Service is still loaded. Retry removal." >&2
  exit 1
fi
"$base/fokus-helper" --clear
/bin/rm -f /var/run/io.github.rezayov.nomore.sock /Library/LaunchDaemons/io.github.rezayov.nomore.plist "$base/fokus-helper" "$base/rules.json" "$base/uninstall-helper.sh"
/bin/rmdir "$base" || true
