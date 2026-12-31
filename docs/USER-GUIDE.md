<p align="center"><img src="header/icon.png" width="96" alt=""></p>

<h1 align="center">Pro Internet Manager user guide</h1>

<p align="center">For version 0.8.1 on Windows, Linux and Mac.</p>

**New here?** Install the [browser extension](#browser-extension), open a page with a file or video, and click the
globe. That is all you need for a first download. Something not clear? Look at the [questions](#questions-and-answers).

- [Add downloads](#add-downloads)
- [Torrents and magnet links](#torrents-and-magnet-links)
- [RSS feeds](#rss-feeds)
- [Watch while it downloads](#watch-while-it-downloads)
- [Use your phone](#use-your-phone)
- [Browser extension](#browser-extension)
- [Work with the list](#work-with-the-list)
- [When a link has expired](#when-a-link-has-expired)
- [Check a download (SHA-256)](#check-a-download-sha-256)
- [Sleep or shut down when everything is finished](#sleep-or-shut-down-when-everything-is-finished)
- [Limits and slow mode](#limits-and-slow-mode)
- [Folders](#folders)
- [Proxy](#proxy)
- [File browser](#file-browser)
- [Updates](#updates)
- [Where files are](#where-files-are)
- [When something goes wrong](#when-something-goes-wrong)
- [Questions and answers](#questions-and-answers)

## Add downloads

- **One link:** paste it in the **URL** field and click **Add download**.
- **Many links:** **File > Import links**. Paste a text or open a text file; every http(s) link in it is found, and links that are already in the list are left out.
- **Copied links:** switch on **Options > General > Offer to download links that I copy**. When you copy a link to a file, video or torrent in any program, a small window asks if you want to download it. It closes by itself after 20 seconds.
- **Videos:** paste the address of the YouTube page. Streams (`.m3u8`, `.mpd`) work too, except when they are protected (DRM).

If a file with the same name exists, the new one is called `name (2).zip`. An existing file is never replaced.

## Torrents and magnet links

![The Torrents tab with a list of torrents](screenshots/torrents.png)

Torrents have their own tab at the top left. The buttons, the categories and the search box work on the list you are looking at.

1. Paste a magnet link in the **Link** field and click **Add torrent**. For a `.torrent` file: click **Open file**, or drop the file on the window.
2. The app gets the list of files. For a magnet link it comes from other people, which can take a minute.
3. Choose the files and the folder, and click **Add torrent**.

![The window to choose the files of a torrent](screenshots/torrent-add.png)

**Good to know:** with a torrent you download from other people, and they can see your IP address. While you download, parts are also uploaded to others. That stops when the download is finished.

**Open magnet links with this app:** click **Options > Torrents > Open magnet links and torrent files with this app**. After that, a click on a magnet link in your browser opens Pro Internet Manager.

| Right-click a torrent | What it does |
| --- | --- |
| Choose files | Add files that you skipped, or leave files out |
| Check files again | Reads everything from the disk, and downloads what is damaged or missing |
| Ask for peers again | When a download is slow or stands still |
| Share with others / Stop sharing | For a finished torrent |
| Move in the list | The place in the queue |
| Copy | Name, magnet link, info hash or folder |
| Save the torrent file | To use it somewhere else |
| Remove | From the list; tick the box to delete the files too |

**Options > Torrents**

![Options, Torrents tab](screenshots/options-torrents.png)

- **Upload to others:** while downloading, keep sharing until a ratio (1 x = as much as you downloaded), or never.
- **Limit the upload speed.** The limit for the download speed is in **Options > Connection** and counts for everything together.
- **Let others connect through the router (UPnP):** more people can connect, so downloads can be faster.
- **Only use this connection** (Linux and Mac): with a VPN, choose its connection, for example `tun0` or `wg0`. When the VPN is off, torrents stop with an error and nothing goes out another way.

## RSS feeds

![The window with the RSS feeds](screenshots/rss-feeds.png)

Some sites have a feed: a list of their newest torrents that programs can read.

1. Click **RSS** on the Torrents tab (or **Torrents > RSS feeds**), paste the address of the feed and click **Add feed**.
2. Click **Download** next to a title, or tick **Add new torrents from this feed by itself**.
3. Say what you want with **With these words** and **Without**. All words must be in the title; `a|b` means a or b.

The app looks every 30 minutes while it runs. What was in the feed already is never added by itself, only what comes after.

A torrent from a feed or from your phone first has to send its list of files. Until then it is shown at the top of the Torrents tab, and is tried again when that fails. **Remove** there gives it up.

## Watch while it downloads

Right-click a video or song that is downloading and choose **Play while downloading**. This works for normal downloads and for torrents. You can jump to another place: that part is fetched first.

On Linux this needs a video player, for example VLC or mpv.

The app uses mpv, VLC or another player that it finds. **Options > Connection > Player** sets your own. For this, new videos and songs are downloaded from front to back; the same page can switch that off. It doesn't work for streams and YouTube.

## Use your phone

![The page on a phone, with active and finished downloads](screenshots/phone.png)

There is nothing to install on the phone: it opens a page of your own computer in its browser.

![Options, Phone tab, with the code to scan](screenshots/options-phone.png)

1. Tick **Options > Phone > Let my phone connect at home**.
2. Click **Connect a phone** and scan the code with the camera of the phone. The phone must be on the same Wi-Fi.
3. The browser of the phone warns about the certificate. That is normal: your computer made it itself. Choose **Advanced** (iPhone: **Show Details**) and continue. This is needed once.
4. Bookmark the page.

**It doesn't open?** The firewall of the computer probably stops it. On CachyOS: `sudo ufw allow 18543/tcp`. On Windows: allow the app for private networks when Windows asks.

**From outside your home:** tick **Also from outside my home**. The app asks your router to open the port. If the router can't do that, forward TCP port 18543 to your computer yourself and fill in your address. Then choose the outside address in the list and connect the phone once more, because a phone is connected to one address.

If the app says that your provider shares one address between customers (CGNAT), nobody can reach your home directly. Use a VPN such as Tailscale: its address appears in the list by itself, and you don't need the outside switch.

The app knows Tailscale, WireGuard (connections whose name starts with `wg`) and ZeroTier. With another VPN that uses addresses starting with 100, switch the outside option on.

**Is it safe?**

- It is off until you switch it on, and always encrypted.
- A code works once and for 10 minutes. After that the phone has its own key. **Remove** next to a phone stops it at once.
- A phone can add links, pause, resume, and see the list. It can't delete anything, change options or look at your files.
- After five wrong tries an address is locked out for 15 minutes.
- To be sure that you reach your own computer, compare the certificate that the browser shows with the one in **Options > Phone**. Do this especially when you connect from a network that is not yours.

## Browser extension

![Options, Browser extension tab, with the steps for each browser](screenshots/options-browser-bridge.png)

With the extension you send downloads straight from the browser, together with your login for that site.

- **Firefox, Zen, LibreWolf, Floorp:** install [Pro Internet Manager Bridge](https://addons.mozilla.org/en-US/firefox/addon/pro-internet-manager-bridge/).
- **Chrome, Edge, Brave, Vivaldi:** download [the extension](https://github.com/Triwarr/Pro-Internet-Manager/raw/main/extensions/download/browser-extension-chromium-0.8.1.zip) and unpack it in a folder that stays, for example in your documents. Open `chrome://extensions`, switch on Developer mode, click **Load unpacked** and choose that folder. Do you still see an older version there? Remove it first.
- **Safari:** there is no extension.

**Start the app by itself:** open the settings of the extension and tick **Start Pro Internet Manager when it is not running** . A download then starts the app in the tray. This doesn't work with browsers installed as Flatpak or Snap.

**A safe connection:** the extension and the app share a secret key, so another program can't add downloads or read your logins. Your browser passes the key on by itself: start the app once, then **Options > Browser extension** says **Safe connection**. Only a browser from Flatpak or Snap needs your help: click **Copy the key** there, and paste it in the settings of the extension.

![The question for a download that came without the key](screenshots/add-question.png)

**"Add this download?"** appears when a download comes from an older extension or from another program. Did you just start it yourself? Then choose **Add**, and update the extension to 0.5.0 or newer. Otherwise choose **Don't add**. In Chrome, Edge, Brave and Vivaldi, remove the old extension once and load the new one from its own folder, as above.

Right-click a link or magnet link and choose **Download with Pro Internet Manager**, or click the globe that appears on pages with video or audio.

## Work with the list

![Two downloads selected, with the buttons for the selection above the list](screenshots/selection.png)

| To do this | Do this |
| --- | --- |
| Find a download | Type in the search box (Ctrl+F). It looks at the name, the site and the status, for example `example.org paused` |
| Select several | Ctrl-click (Command on a Mac) adds one, Shift-click selects everything in between, Ctrl+A selects all that are shown |
| Resume, pause, retry or remove the selection | The buttons above the list, the right-click menu, or Delete |
| See the connections of a download | Double-click it |

The list is saved. After a restart, unfinished downloads come back as **Paused**. Your logins (cookies) are not saved, so a site that needs one may ask for a new link: see the next part.

Streams (HLS, DASH) continue where they stopped too, also with a new link. Only a live stream starts again: the past isn't on the server any more.

## When a link has expired

![The window for a new download address](screenshots/refresh-address.png)

Many sites give links that only work for a short time. The download then stops with HTTP 401, 403 or 410.

1. Click **Refresh address** in the download window, or the link icon in the list.
2. Your browser opens the page the download came from. Start the same download there again. With extension 0.3.5 or newer that is enough; with an older one, right-click the link and choose **Download with Pro Internet Manager**. You can also paste the new link.
3. The app checks that it is the same file and continues where it stopped.

If it is another file, your download is left alone and the new link is added as a separate download.

## Check a download (SHA-256)

![The window with the calculated and the expected checksum](screenshots/checksum.png)

Many sites show a checksum next to a download. Click **Checksum** in the download window and paste it.

- During the download: it is compared as soon as the file is complete.
- Afterwards: the app calculates the checksum, and you can also copy it.

## Sleep or shut down when everything is finished

![Options, Scheduler tab](screenshots/options-scheduler.png)

**Downloads > When the queue finishes**, or **Options > Scheduler**. A countdown of 30 seconds appears first, and you can cancel it. The choice is used once and is not saved. If you pause the last download yourself, nothing happens.

On a Mac, the first shutdown asks for permission to control System Events.

## Limits and slow mode

![Options, Connection tab](screenshots/options-connection.png)

**Options > Connection**:

- **Limit the total download speed:** for all downloads together. YouTube downloads take a change over at their next start.
- **Limit the connections per server:** for sites that refuse too many connections at once.
- **Slow mode:** a second, lower limit for when you need the internet for something else. Switch it with **Slow mode** in the menu of the tray icon, or let it go on and off every day at fixed times. It also counts for uploading.

## Folders

![Options, Folders tab](screenshots/options-folders.png)

**Options > Folders** puts every type of file in its own folder, for example videos in `Videos`. Each line is a rule:

- **Types:** the endings of the files, for example `mp3 flac`. Empty means all types.
- **Only from these websites:** for example `example.org`. Empty means all websites. A rule for a website goes before a rule for a type.
- **Folder:** a name inside the download folder, or a complete path.

For a torrent the largest file decides, and you can still change the folder in the window.

## Proxy

![Options, Proxy tab](screenshots/options-proxy.png)

**Options > Proxy** sends downloads, streams, YouTube, feeds and updates through an HTTP or SOCKS5 proxy. Torrents need SOCKS5, and find fewer people that way. What can't use the proxy stops with an error: nothing goes around it.

With SOCKS5, live videos on YouTube cannot be downloaded.

## File browser

![The file browser of the app](screenshots/file-browser.png)

**View > File browser** shows your files inside the app. Double-click to open a folder or file, and right-click to rename or delete. Only empty folders can be deleted. The same browser opens for **Browse** and **Open file**; its button **System dialog** opens the window of your system instead. **Options > General** has a setting for which one you get first (on Linux the app's own, on Windows and Mac the system's).

On a Linux without a file manager, **Open folder** opens this browser too.

## Updates

The app looks for a new version at every start. Click **Update**, then **Apply update**: it closes, replaces itself and starts again. **Changelog** shows what is new. The old version is kept as a backup.

An update is only installed when it is signed with the key of the publisher.

## Where files are

| | Settings, log and list of downloads |
| --- | --- |
| Windows | `%APPDATA%\Pro Internet Manager` |
| Linux | `~/.config/Pro Internet Manager` |
| Mac | `~/Library/Application Support/Pro Internet Manager` |

Up to version 0.4.0 this folder was called `Pro Internet Downloader`; it is renamed at the first start.

Unfinished parts are in a hidden folder `.pim` in your download folder. It disappears when all downloads are finished or removed. A file of 0 bytes with the name of your download is normal: it keeps the name free until the download is complete.

## When something goes wrong

- **Open log** in the download window shows the full reason. Logins are never written to it.
- **"Extension not connected":** start the app first, then wait 30 seconds. **Options > Browser extension > Test connection** shows what is missing.
- **Chrome, Edge, Brave or Vivaldi forgets the extension when it closes:** that happens in the `chromium-extension` folder of the app, after an update from an older version. Download [the extension](https://github.com/Triwarr/Pro-Internet-Manager/raw/main/extensions/download/browser-extension-chromium-0.8.1.zip), unpack it in another folder and load that folder once. Then it stays.
- **"No connection key" in the browser:** start the app (0.8.0 or newer) once, then try again. With Flatpak or Snap, paste the key: see [Browser extension](#browser-extension).
- **"Your settings could not be saved"** or **"The list of downloads could not be saved"** at the bottom of the window: the disk is full, or the settings folder can't be written. The app keeps trying, and the message goes away when it works again.
- **The download starts again from 0:** the file on the server changed, or the server cannot continue downloads. The app never mixes an old and a new file.
- **"No connection, check Options > Proxy":** the proxy is off, or its address or login is wrong.
- **YouTube errors:** **Options > Streams > Update yt-dlp now** often helps.

Still stuck? [Open an issue](https://github.com/Triwarr/Pro-Internet-Manager/issues) and add the last lines of the log.

## Questions and answers

<details>
<summary><b>Is it free?</b></summary>

Yes. It is free software under the GNU GPL v3, without an account, ads or a paid version.

</details>

<details>
<summary><b>I closed the window. Where is the app?</b></summary>

It keeps running in the system tray, or in the menu bar on a Mac. Click the icon to open it again. To quit, choose **Exit** there.

</details>

<details>
<summary><b>Can I close the window of a download?</b></summary>

Yes, the download goes on. Double-click it in the list to open the window again. **Options > General** can switch these windows off.

</details>

<details>
<summary><b>Why does a download use only one connection?</b></summary>

The server decides: some servers don't allow more than one connection, or don't tell how large the file is. Such a download may also start again after a pause.

</details>

<details>
<summary><b>Can I move an unfinished download to another computer?</b></summary>

No. Copy the link and start it there.

</details>

<details>
<summary><b>My torrent does not start. What can I do?</b></summary>

It needs people who share it. Right-click it and choose **Ask for peers again**. If it keeps **Looking for peers**, probably nobody shares it now. With a VPN, check that the connection in **Options > Torrents** is on.

</details>

<details>
<summary><b>Is there an app for my phone?</b></summary>

No, you don't need one: [the page](#use-your-phone) works in the browser of every phone.

</details>

<details>
<summary><b>Can I download a film from Netflix or another streaming service?</b></summary>

No. Those videos are protected (DRM), and the app doesn't remove protection.

</details>

<details>
<summary><b>Windows or macOS warns me about the app. Is that normal?</b></summary>

Yes. The app isn't signed with a paid certificate. The [main page](../README.md#download) shows what to click, and how to check that you have the real file.

</details>

<details>
<summary><b>Is there a Safari extension?</b></summary>

No. On a Mac you can use Firefox, Zen, Chrome, Edge or Brave, or paste links in the app.

</details>

<details>
<summary><b>What does the app send over the internet?</b></summary>

Only what it needs: the downloads themselves, a question to GitHub for the newest version, and updates of yt-dlp. **Options > Streams** can switch the updates of yt-dlp off. Feeds are read every 30 minutes, if you added any. With **Options > Phone** your computer also answers your phone. Torrents also contact other people, the trackers of the torrent, and the public network that finds peers (DHT).

</details>
