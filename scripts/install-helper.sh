#!/bin/bash
set -euo pipefail
[[ $EUID -eq 0 ]] || { echo "Administrator approval required." >&2; exit 1; }
# Invoked by the app through the system administrator authorization panel.
helper="$1"
rules="$2"
owner="$3"
[[ "$owner" =~ ^[0-9]+$ ]]
base="/Library/Application Support/Nomore"
plist="/Library/LaunchDaemons/io.github.rezayov.nomore.plist"
service="system/io.github.rezayov.nomore"
/usr/bin/install -d -o root -g wheel -m 755 "$base"
# Keep a visible recovery command if the user discards the GUI first.
/usr/bin/install -o root -g wheel -m 755 "$(dirname "$0")/uninstall-helper.sh" "$base/uninstall-helper.sh"
/usr/bin/install -o root -g wheel -m 755 "$helper" "$base/fokus-helper.next"
/bin/mv -f "$base/fokus-helper.next" "$base/fokus-helper"
if [[ ! -f "$base/rules.json" ]]; then
  /usr/bin/install -o root -g wheel -m 600 "$rules" "$base/rules.json"
fi
/bin/launchctl bootout "$service" 2>/dev/null || true
/bin/cat > "$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>io.github.rezayov.nomore</string>
<key>ProgramArguments</key><array><string>/Library/Application Support/Nomore/fokus-helper</string><string>$owner</string></array>
<key>RunAtLoad</key><true/><key>KeepAlive</key><true/>
</dict></plist>
PLIST
/bin/chmod 644 "$plist"
/bin/launchctl enable "$service"
/bin/launchctl bootstrap system "$plist"
