Pro Internet Manager Bridge - Chromium (Chrome / Edge / Brave), Manifest V3
by Triwar Design

Install (unpacked):
1. Open chrome://extensions (Edge: edge://extensions, Brave: brave://extensions)
2. Turn on "Developer mode"
3. Click "Load unpacked" and choose this folder (browser-extension)
4. Start Pro Internet Manager (it listens on http://127.0.0.1:18500)

Same functions as the Firefox build: in-page globe/X pill with the slide-out source list
(type + quality), theme sync with the app, popup, settings, right-click menu.
Differences in Chromium:
- Background is a service worker; theme ping runs every 30 s via chrome.alarms (Firefox: 15 s).
- "Take over browser downloads" cancels the download right after it starts; it can briefly
  appear in the download bubble. No tab id for downloads, so the referrer is sent as Referer.
- Cookies come from the default cookie store (no container / cookieStoreId support).
- "Refresh download address" in the app: while the app waits for a new link, the next browser
  download goes to the app by itself (app 0.5.0 or newer).
- Unpacked extensions show a "developer mode" notice at browser start; a permanent install
  needs the Chrome Web Store / Edge Add-ons.

The connection to the app (add-on 0.5.0 with app 0.8.0 or newer):
Every request to the app and every answer is encrypted with a secret key (AES-256-GCM). The
browser gets that key from the app with the permission nativeMessaging, which only this extension
can use. A browser from Flatpak or Snap cannot do that: copy the key in the app (Options >
Browser extension) and paste it in the settings of the extension.
With "take over downloads", the browser stops its own download only after the app has said that it
is in the list.

Start the app when it is not running: a choice in the settings of the extension.

Coming from an older version: remove the old extension once and load this folder. It has a fixed
name (id) since 0.5.0, which the key needs. Since 0.8.2 it is in a new folder, browser-extension:
browsers that knew the old folder (chromium-extension) forgot the extension at every start.
The extension has the version number of the app it came with.
