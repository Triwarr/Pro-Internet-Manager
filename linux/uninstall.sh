#!/usr/bin/env bash
# Removes the per-user install made by install.sh. Settings and logs in
# ~/.config/Pro Internet Manager are kept (delete that folder yourself if you want).
set -euo pipefail
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
DEST="$HOME/.local/opt/pro-internet-manager"
if pgrep -x pro-internet-ma >/dev/null 2>&1; then
    echo "Pro Internet Manager is running. Exit it first (tray icon > Exit), then run uninstall.sh again."
    exit 1
fi
rm -f "$DATA/applications/pro-internet-manager.desktop" \
      "$DATA/icons/hicolor/128x128/apps/pro-internet-manager.png" \
      "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/pro-internet-manager.desktop"
[ -L "$HOME/.local/bin/pro-internet-manager" ] && rm -f "$HOME/.local/bin/pro-internet-manager"
[ -d "$DEST" ] && rm -rf "$DEST"
# "Start the app from the browser" (browser extension).
CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
for d in "$HOME"/.mozilla "$HOME"/.librewolf "$HOME"/.zen "$HOME"/.floorp "$HOME"/.waterfox "$CONF"/{mozilla,zen,librewolf,google-chrome,google-chrome-beta,chromium,microsoft-edge,BraveSoftware/Brave-Browser,vivaldi,opera}; do
  rm -f "$d"/{native-messaging-hosts,NativeMessagingHosts}/io.github.triwarr.pro_internet_manager.json
done
update-desktop-database "$DATA/applications" >/dev/null 2>&1 || true
echo "Pro Internet Manager removed. Settings kept in ${XDG_CONFIG_HOME:-$HOME/.config}/Pro Internet Manager"
