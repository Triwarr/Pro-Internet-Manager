<p align="center">
  <img src="docs/header/pim.gif" width="100%" alt="Pro Internet Manager in 20 seconds: grab, speed up, continue, verify, organize, anywhere">
</p>

<h1 align="center">Pro Internet Manager</h1>

<p align="center">
  <b>Download manager for Windows, Linux and Mac</b><br>
  Files, videos, streams and torrents, straight from your browser. Written in Rust.
</p>

<p align="center">
  <a href="https://github.com/Triwarr/Pro-Internet-Manager/actions/workflows/build-check.yml"><img src="https://github.com/Triwarr/Pro-Internet-Manager/actions/workflows/build-check.yml/badge.svg?branch=main" alt="Build check"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPLv3-blue.svg" alt="GNU GPL v3 license"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-informational.svg" alt="Windows, Linux and macOS">
  <a href="https://github.com/Triwarr/Pro-Internet-Manager/releases/latest"><img src="https://img.shields.io/github/v/release/Triwarr/Pro-Internet-Manager?label=download" alt="Latest release"></a>
</p>

Pro Internet Manager is free and open source, and everything runs on your own computer: no account,
no ads, no cloud. It is made by Triwar Design.

It works the way you know from Internet Download Manager (IDM), but it is an independent clean-room
implementation: no code, assets or branding from IDM or any other download manager.

![The main window of Pro Internet Manager with the Pro Lime theme: the address field at the top and a list of downloads with their progress](docs/screenshots/main-pro-lime.png)

> **New to Pro Internet Manager?** The [**user guide**](docs/USER-GUIDE.md) shows step by step how to do
> things, and answers the most common questions.

## Highlights

- **Grab** files, videos and streams from the page you are on, with the extension for Firefox, Chrome,
  Edge, Brave and Vivaldi. It lists what can be downloaded, with type and quality.
- **Torrents** have a tab of their own: magnet links and `.torrent` files, with a choice of files.
- **Speed up**: several connections for every file, and a window that shows what each of them does.
- **Continue** after a pause, a restart or an expired link. A new link is taken from your browser, and the
  download goes on where it stopped.
- **Verify**: every part is checked, so a download is complete and correct or it ends with a clear error.
  Paste a SHA-256 checksum to be sure that it is the right file.
- **Watch while it downloads**: play a video or song right away, and jump to any place in it.
- **From your phone**: add links, pause and follow downloads in the browser of your phone, at home and outside.
- **Organize**: every type of file in its own folder, search, a list of links at once, feeds that add new torrents,
  download at night, and let the computer sleep or shut down when everything is finished.
- **Anywhere**: the same app on Windows, Linux and Mac, in six themes, with signed updates.

## Download

Get the latest version from the [**Releases page**](https://github.com/Triwarr/Pro-Internet-Manager/releases/latest):

| | Install | Portable (nothing to install) |
|---|---|---|
| **Windows** (x64) | `ProInternetManager-VERSION-Setup.exe` | `ProInternetManager-VERSION-portable.zip`: unzip, run `Pro Internet Manager.exe` |
| **Linux** (x86-64) | `ProInternetManager-VERSION-linux-x86_64.tar.gz`: unpack and run `./install.sh` | the same file: unpack and run `./pro-internet-manager` |
| **Mac** (macOS 11 or newer) | `ProInternetManager-VERSION-macos-apple-silicon.dmg` (M1 or newer) or `-macos-intel.dmg`: open it, drag the app to Applications | |

yt-dlp, ffmpeg and Deno, which are used for videos, are included. More about each system: [Install](#install).

**The browser extension** is on [addons.mozilla.org](https://addons.mozilla.org/en-US/firefox/addon/pro-internet-manager-bridge/)
for Firefox, Zen, LibreWolf and Floorp. For Chrome, Edge, Brave and Vivaldi,
download [the extension](https://github.com/Triwarr/Pro-Internet-Manager/raw/main/extensions/download/browser-extension-chromium-0.8.1.zip),
unpack it in a folder that stays, and load it with *Load unpacked* on `chrome://extensions`. There is no Safari extension.

**Windows says "Windows protected your PC"?** The app isn't signed with a paid certificate, so SmartScreen
doesn't know it. Choose *More info*, then *Run anyway*. To be sure you have the real file, compare it with
`SHA256SUMS.txt` on the Releases page (`certutil -hashfile FILE SHA256`).

**macOS says it can't check the app?** It isn't registered with Apple (that needs a paid developer account).
Click *Done*, open **System Settings > Privacy & Security** and choose *Open Anyway*. This is needed once.

**Updates:** the app looks for a newer release when it starts and offers to install it: *Update*, then
*Apply update*. It installs only updates that are signed by the publisher, and goes back to the old version if
something fails. *Help > Changelog* shows what is new; it is also in the [changelog](CHANGELOG.md).

**Something wrong?** *Open log* shows the full reason; logins are never written to the log. You can
[open an issue](https://github.com/Triwarr/Pro-Internet-Manager/issues) and add the last lines. The app never sends a report by itself.

## Screenshots

The downloads in these pictures are samples.

<table>
  <tr>
    <td width="50%" valign="top"><img src="docs/screenshots/torrents.png" alt="Torrents"><br><b>Torrents</b>: the second tab, with peers and the speed down and up</td>
    <td width="50%" valign="top"><img src="docs/screenshots/torrent-add.png" alt="Add a torrent"><br><b>Add a torrent</b>: choose the files and the folder first</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/file-browser.png" alt="File browser"><br><b>File browser</b>: in the app, so it works without a desktop environment too</td>
    <td valign="top"><img src="docs/screenshots/options-torrents.png" alt="Torrent options"><br><b>Torrent options</b>: sharing, upload speed, and which app opens magnet links</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/phone.png" alt="The page on a phone"><br><b>On your phone</b>: add, pause and follow downloads in its browser</td>
    <td valign="top"><img src="docs/screenshots/options-phone.png" alt="Connect a phone"><br><b>Connect a phone</b>: scan a code that works once</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/rss-feeds.png" alt="RSS feeds"><br><b>RSS feeds</b>: new torrents that fit your words, added by themselves</td>
    <td valign="top"><img src="docs/screenshots/options-folders.png" alt="Folders"><br><b>Folders</b>: by type of file, or for one website</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/options-connection.png" alt="Speed"><br><b>Speed</b>: limits, slow mode with daily hours, and playing while downloading</td>
    <td valign="top"><img src="docs/screenshots/options-proxy.png" alt="Proxy"><br><b>Proxy</b>: HTTP or SOCKS5</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/download-window.png" alt="Download window"><br><b>Download window</b>: progress, speed, time left, and what every connection is doing</td>
    <td valign="top"><img src="docs/screenshots/checksum.png" alt="SHA-256 check"><br><b>SHA-256 check</b>: paste the checksum from the website and see if the file is right</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/refresh-address.png" alt="Expired link"><br><b>Expired link</b>: get a new one from the browser and continue where it stopped</td>
    <td valign="top"><img src="docs/screenshots/selection.png" alt="Selection"><br><b>Selection</b>: resume, pause, retry or remove several downloads together</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/import-links.png" alt="Import links"><br><b>Import links</b>: add many downloads at once</td>
    <td valign="top"><img src="docs/screenshots/options-scheduler.png" alt="Scheduler"><br><b>Scheduler</b>: download in a daily time window; sleep or shut down when the queue is finished</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/link-copied.png" alt="Copied link"><br><b>Copied link</b>: the app offers to download it, when you switch that on</td>
    <td valign="top"><img src="docs/screenshots/options-browser-bridge.png" alt="Browser extension"><br><b>Browser extension</b>: connection status, and the steps for every browser</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/options-general.png" alt="Options"><br><b>Options</b>: download folder, queue, windows and log file</td>
    <td valign="top"><img src="docs/screenshots/help-updates.png" alt="Updates"><br><b>Updates</b>: your version, the newest one, and what changed</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/update-available.png" alt="New version"><br><b>New version</b>: the app asks before it installs anything</td>
    <td valign="top"><img src="docs/screenshots/updated.png" alt="After an update"><br><b>After an update</b>: what is new, shown once</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/theme-midnight.png" alt="Midnight"><br><b>Midnight</b>: dark blue</td>
    <td valign="top"><img src="docs/screenshots/theme-graphite.png" alt="Graphite"><br><b>Graphite</b>: neutral grey</td>
  </tr>
  <tr>
    <td valign="top"><img src="docs/screenshots/theme-azeroth.png" alt="Azeroth"><br><b>Azeroth</b>: warm brown and gold</td>
  </tr>
</table>

## Features

**Downloading**
- Several connections for every file (8 by default), with pause and resume, also after a restart
- Videos from YouTube and other sites through yt-dlp and ffmpeg; yt-dlp keeps itself up to date
- Streams (HLS and DASH), also with pause and resume, except protected ones (DRM)
- The **real name** of a file, also from a link such as `download.php?id=1`, and the title of a YouTube video
- **Refresh download address**: when a link has expired (HTTP 401, 403 or 410), the app opens the page it came from,
  takes the new link and checks that it is the same file
- **Play while downloading**: opens mpv, VLC or your own player; the part you want to see is fetched first
- **Copied links**: the app can offer to download a link that you copy
- **Import links**: paste a text or open a text file, and every link in it is found
- An existing file is never replaced: the new one is called `name (2).zip`

**Torrents**
- Magnet links and `.torrent` files, from the browser, the file manager, the command line, or dropped on the window
- Choose the files before the download, or later; files you don't want leave nothing on the disk
- **RSS feeds**: new torrents that fit your words are added by themselves
- Every part is checked. **Check files again** repairs what was damaged or deleted
- Uploading stops when the download is finished; or keep sharing up to a ratio, or never upload
- Limits for the speed down and up, the scheduler, and *sleep when finished* work for torrents too
- Linux and Mac: **only use one connection**, such as a VPN; torrents stop when it is off
- Right-click for the rest: ask for peers again, move in the list, copy the magnet link or info hash, save the `.torrent` file

**Browser**
- Extension for Firefox-based browsers (signed by Mozilla) and for Chromium-based ones
- **Private line**: the extension and the app share a secret key, and everything between them is encrypted. No other program
  can add downloads or read your logins
- The browser stops its own download only when the app really has it
- A globe on pages with video or audio lists the sources, with type and quality
- Right-click a link or magnet link: *Download with Pro Internet Manager*
- Can **start the app** when it is not running
- Your login for a site goes along with the download, and isn't kept afterwards

**Safe files**
- Every download has its own folder for its parts, and every part is checked before the file gets its name
- A file that changed on the server starts again: an old and a new version are never mixed
- **SHA-256**: compare with the checksum from the website, before or after the download, or copy the calculated one

**The list**
- A window for every download: status, speed, time left and all connections. Close it, and the download goes on
- Search by name, site or status; resume, pause, retry or remove several downloads together
- Saved after every change: unfinished downloads come back as paused
- Clear finished downloads, failed ones, or both; delete their files too, if you tick that box
- **File browser** in the app: open, rename and delete files, make folders, and choose where downloads go

**Phone**
- A web page for the browser of your phone: add links and magnet links, pause, resume, and see the progress
- At home, or also from outside: the router can open the port by itself (UPnP). Works over Tailscale and other VPNs too
- Off until you switch it on. Always encrypted (HTTPS), and every phone gets its own key with a code that works once
- A phone can't delete anything, change options or see your files, and you can remove it at any time

**Automatic**
- **Folders**: every type of file in its own folder, with own rules for websites
- **Slow mode**: with one click in the tray menu, or every day between two times
- **Scheduler**: download in a daily time window
- **When the queue finishes**: sleep or shut down, after a countdown that you can cancel
- Limits for the total speed and for the connections per server
- **Proxy**: HTTP or SOCKS5. What can't use it stops with an error; nothing goes around it
- Start on login, and keep running in the system tray (the menu bar on a Mac)

**Looks**
- Six themes: Pro Lime, Midnight, Graphite, Azeroth, *Paper* and *Compact*

## Install

### Windows

- **Setup** installs to `C:\Program Files\Pro Internet Manager` (Windows asks for permission once), adds shortcuts
  and an uninstaller, and can put the Chromium extension in place.
- **Portable**: unpack it to any folder. Close a running Pro Internet Manager first, also in the system tray.
- Settings and log, for both: `%APPDATA%\Pro Internet Manager`.

### Linux

Made for CachyOS / Arch with KDE Plasma. It should run on other x86-64 distributions with glibc 2.39 or newer;
the automatic tests run on Ubuntu 24.04 (X11).

```sh
tar -xzf ProInternetManager-VERSION-linux-x86_64.tar.gz
cd ProInternetManager-VERSION-linux-x86_64
./install.sh        # for your user only: ~/.local/opt, a menu entry and an icon; no root needed
```

- You can delete the included yt-dlp, ffmpeg and Deno and use the ones of your system: `sudo pacman -S yt-dlp ffmpeg deno`.
- The tray icon works out of the box on KDE Plasma. GNOME needs the AppIndicator extension.
- If a version also changes the included tools, the updater downloads the full tar.gz: unpack it and run `./install.sh` again.
- Settings and log: `~/.config/Pro Internet Manager`. Start on login: `~/.config/autostart`.

### Mac

- Closing the window keeps the app running in the menu bar (top right). To quit, choose *Exit* there.
- Settings and log: `~/Library/Application Support/Pro Internet Manager`.
- Tested automatically on macOS 15 (Intel) and macOS 26 (Apple silicon).

## Keyboard shortcuts

(On a Mac: Command instead of Ctrl.)

| Key | Action |
| --- | --- |
| Ctrl+F | Search the list |
| Ctrl+A | Select all downloads that are shown |
| Ctrl+click / Shift+click | Add one to the selection / select everything in between |
| Delete | Remove the selected downloads (asks first) |
| Esc | Clear the selection, or cancel a question or the countdown |
| Double-click | Open the window of a download |

## How it works

| Folder or module | Role |
| --- | --- |
| `app/src/download.rs` | The download engine: connections, resuming, checking and joining the parts |
| `app/src/torrents.rs`, `torrent_ui.rs`, `default_app.rs` | Torrents: the engine (librqbit) and its files, the tab and windows, and opening magnet links from the system |
| `app/src/files_ui.rs` | The file browser |
| `app/src/queue.rs`, `refresh.rs`, `verify.rs` | The saved list; new links for expired ones; SHA-256 |
| `app/src/play.rs`, `feeds.rs`, `more.rs`, `more_ui.rs` | Playing while downloading; RSS feeds; folders, slow mode and copied links; their windows and options |
| `app/src/remote.rs`, `app/src/phone/` | Control from the phone: the small HTTPS server and its page |
| `app/src/link.rs`, `native.rs`, `browser_ui.rs` | The private line to the browser extension: encryption, passing on the key and starting the app, the question for requests without the key |
| `app/src/gateway.rs` | Streams: gets the pieces for ffmpeg and keeps them for a pause |
| `app/src/names.rs`, `proxy.rs` | Real names of downloads; the proxy |
| `app/src/power.rs`, `import_ui.rs` | Sleep and shut down; importing links and the limits |
| `app/src/main.rs`, `ui.rs`, `progress_ui.rs`, `extras_ui.rs` | The app and its state, the main window, the download window, and the Help and exit windows |
| `app/src/theme.rs` | Themes and controls (egui) |
| `app/src/update.rs`, `ytdlp_update.rs` | Updates: check, download, signature, install, roll back; updates of yt-dlp |
| `app/src/tray.rs`, `tray_linux.rs`, `tray_mac.rs`, `platform.rs`, `autostart.rs`, `paths.rs` | What differs per system |
| `extensions/firefox/`, `extensions/chromium/` | The browser extension "Pro Internet Manager Bridge" |
| `installer/`, `linux/`, `macos/` | Packages for the three systems. `installer/signatures/` has the public key and the signature of every release |
| `docs/` | The [user guide](docs/USER-GUIDE.md), the pictures (`tests/screenshots_windows.ps1`, `tests/screenshot_phone.py`) and the animation at the top (`docs/header/film.py`) |
| `tests/` | Tests of the finished packages |

**A download.** Every download has a folder `.pim/<uuid>/` with one file per connection and a manifest (size, ETag, Last-Modified, ranges). Resuming uses `If-Range`, checks `Content-Range` exactly and compares the last bytes on disk with the server; if anything differs the download starts again from byte 0. The file gets its name only when every part is complete and written to the disk.

**The browser.** The app writes a random key (256 bits) to a file that only you can read. The browser gets it through *native messaging*: it starts a second copy of the app, and only passes the answer on to this extension. Every request and answer on port 18500 is encrypted with that key (AES-256-GCM), counts for two minutes and works once. The app answers when the download is in its list. A request without the key, from an older extension or another program, only does something after you say yes. Programs that run under your own account can read the key file, just like your other files.

**A stream.** ffmpeg gets every piece from a small gateway in the app. The gateway adds your login, only for exactly the website it belongs to, so it is never on a command line. It also keeps to the speed limit and the proxy, and it saves the finished pieces, so a stream continues after a pause, also with a new link: every piece is then compared with the server first.

**A torrent.** The engine writes to numbered files in the same `.pim/<uuid>/` folder and never sees a real name; names from a torrent are made safe first. When all chosen files are complete and checked, they get their names. `app/vendor/` has one small library of the engine with two changes: it works on computers without IPv6, and it does not use UDP trackers when there is a proxy.

**The phone.** `remote.rs` is a small HTTPS server (port 18543) with a certificate that is made on your computer. A phone sends a code (128 bits, once, 10 minutes) and gets its own key (256 bits); only a SHA-256 of that key is saved. Without the option *Also from outside my home*, connections from public addresses are refused. Five wrong keys lock an address out for 15 minutes.

**An update.** At every start the app reads the releases of this repository and offers the newest one (tag `v<version>`) that has a file for its system. The small update files (`-patch.zip` for Windows, `-update.zip` for Linux and Mac) are installed by the app itself; without one it downloads the Setup, tar.gz or dmg. `SHA256SUMS.txt` must have a valid Ed25519 signature, see [`installer/signatures`](installer/signatures/README.md). For your own fork, set `PIM_VERSION_URL` to `https://api.github.com/repos/<owner>/<repo>/releases` and `PIM_UPDATE_KEY` to your own public key (hex) when you build.

## Known limitations

- A live stream starts again after a pause: the past isn't on the server any more.
- A stream needs twice its size on the disk until it is finished, because its pieces are kept for a pause.
- Protected videos (DRM) can't be downloaded.
- Torrents: magnet links that are only for BitTorrent v2 don't work yet, and tying torrents to one connection isn't possible on Windows.
- With a proxy, torrents need SOCKS5, and they then find fewer people.
- Copied links: on GNOME with Wayland the app only sees them while its window is active.
- The phone page shows a warning about the certificate once, because it isn't from a paid company.
- The app needs a graphical screen (X11 or Wayland); it has no text-only mode.
- YouTube downloads take a change of the speed limit over at their next start.
- Logins aren't saved. After a restart, a site that needs one may ask for a new link.
- The builds for Windows and Mac aren't signed with a paid certificate, so both systems ask once if you trust the app.

## Build it yourself

**Windows**

1. Install Rust (stable, MSVC toolchain, via rustup) and the Visual Studio Build Tools with the Windows SDK.
2. `cd app` and run `cargo build --release`, or run `build-restyle.bat`, which builds and copies the result to `Pro Internet Manager_restyle.exe` (log in `build.log`). Optional variables such as `VCVARS`, `PIM_SDKROOT` and `CARGO` are described at the top of the script.
3. yt-dlp, ffmpeg and Deno are not in this repository. Put `yt-dlp.exe`, `ffmpeg.exe` and `deno.exe` next to the built exe.

**Linux**

Install Rust (stable) and ImageMagick, then run `linux/build-linux.sh`. It builds the app, downloads yt-dlp, ffmpeg and Deno, and writes `linux/dist/ProInternetManager-<version>-linux-x86_64.tar.gz` and a small `-update.zip` for the built-in updater. On CachyOS / Arch: `sudo pacman -S rustup imagemagick unzip && rustup default stable`.

**Mac**

Install Rust (stable) and the Xcode command line tools, and then run `macos/build-macos.sh`.

**A complete release for Windows, Linux and Mac**

Run the "Release" workflow in the Actions tab. It builds and tests everything. After you sign the checksums, the "Publish" workflow puts the files on one GitHub release. The steps are at the top of `.github/workflows/release.yml`.

**Only the Windows installer**

Run `installer\build.ps1` in PowerShell after building the app. Put `yt-dlp.exe`, `ffmpeg.exe`, `deno.exe`, `FFMPEG-NOTICE.txt` and `YT-DLP-NOTICE.txt` in `installer\payload-src` (or set `PIM_PAYLOAD_DIR`). The background picture of the official installer is not included; without `installer\assets\background.jpg` Setup uses a plain background.

## Tests

```sh
cd app
cargo test          # the download engine, against a small local server that misbehaves on purpose
```

GitHub Actions compiles the app for Windows, Linux and Mac after every change to it. The *Release* workflow also installs, starts,
updates and removes the finished packages on all three.

## License

Copyright (C) Triwar Design.

Pro Internet Manager is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version. It is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See [LICENSE](LICENSE) for the full text of the GNU GPL v3.

## Credits

- [yt-dlp](https://github.com/yt-dlp/yt-dlp) (Unlicense), [FFmpeg](https://ffmpeg.org) (GPL) and [Deno](https://deno.com) (MIT) come with the app and run as separate programs.
- Torrents work with [librqbit](https://github.com/ikatson/rqbit) (Apache 2.0).
- The app is built with [egui](https://github.com/emilk/egui) and the other Rust crates in `app/Cargo.lock`, each under its own license.

---

<p align="center">
  <a href="https://www.opensourcealternatives.to"><img src="https://www.opensourcealternatives.to/badge-osa.svg" alt="As seen on Open Source Alternatives"></a>
</p>
