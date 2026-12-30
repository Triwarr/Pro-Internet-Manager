//! Streams through the gateway, with a real ffmpeg when there is one.

use std::process::Command;
use std::time::Instant;

use super::*;
use crate::{Status, find_ffmpeg, start};

#[test]
fn playlists() {
    let base = reqwest::Url::parse("https://a.test/v/index.m3u8?t=1").unwrap();
    let text = "#EXTM3U\r\n#EXT-X-KEY:METHOD=AES-128,URI=\"/key?id=1\",IV=0x1\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:4,\nseg 1.ts?x=1\n#EXTINF:4,\nhttp://b.test:81/s2.ts\n#EXT-X-KEY:METHOD=AES-128,URI=\"data:text/plain;base64,AAAA\"\n#EXTINF:1,\nfile:///etc/passwd\n#EXT-X-ENDLIST";
    let mut places = Vec::new();
    let new = hls(text, &base, &mut places);
    assert_eq!(places.iter().map(|(u, p)| format!("{p} {u}")).collect::<Vec<_>>(), ["t0 https://a.test/key?id=1", "t1 https://a.test/v/init.mp4", "s0 https://a.test/v/seg%201.ts?x=1", "s1 http://b.test:81/s2.ts"]);
    assert_eq!(new.lines().collect::<Vec<_>>(), [
        "#EXTM3U", "#EXT-X-KEY:METHOD=AES-128,URI=\"http://pim.invalid/https/a.test/key?id=1\",IV=0x1", "#EXT-X-MAP:URI=\"http://pim.invalid/https/a.test/v/init.mp4\"",
        "#EXTINF:4,", "http://pim.invalid/https/a.test/v/seg%201.ts?x=1", "#EXTINF:4,", "http://pim.invalid/http/b.test:81/s2.ts",
        "#EXT-X-KEY:METHOD=AES-128,URI=\"data:text/plain;base64,AAAA\"", "#EXTINF:1,", "file:///etc/passwd", "#EXT-X-ENDLIST"]);
    assert_eq!(outside("http://pim.invalid/http/b.test:81/s2.ts").unwrap(), "http://b.test:81/s2.ts");
    assert!(outside("http://pim.invalid/file/etc/passwd").is_none() && outside("https://b.test/").is_none() && inside("file:///x").is_none());

    let mut bases = Bases::default();
    let mpd = r#"<?xml version="1.0"?><MPD xmlns="urn:mpeg:dash:schema:mpd:2011" xmlns:x="http://www.w3.org/1999/xlink"><BaseURL>https://cdn.test/a&amp;b/</BaseURL><Period><SegmentTemplate media="/s/$Number$.m4s?a=1&amp;b=2" initialization="init-$RepresentationID$.mp4"/><BaseURL>rel/</BaseURL></Period></MPD>"#;
    let new = dash(mpd, &base, &mut bases).unwrap();
    assert!(new.contains("<BaseURL>http://pim.invalid/https/cdn.test/a&amp;b/</BaseURL>") && new.contains("media=\"http://pim.invalid/https/a.test/s/$Number$.m4s?a=1&amp;b=2\""), "{new}");
    assert!(new.contains("initialization=\"init-$RepresentationID$.mp4\"") && new.contains("<BaseURL>rel/</BaseURL>") && new.contains("http://www.w3.org/1999/xlink"));
    assert_eq!(bases.list, ["https://cdn.test/a&b/", "https://a.test/s/"]);
    assert_eq!(bases.place("https://a.test/s/7.m4s?a=1&b=2").unwrap(), "b1/7.m4s");
    assert_eq!(bases.place("https://cdn.test/a&b/rel/init-0.mp4").unwrap(), "b0/rel/init-0.mp4");
    assert!(bases.place("https://other.test/x").is_none());
    // Here the part after the ? is the piece itself.
    let mut bases = Bases::default();
    dash("<MPD><BaseURL>https://a.test/</BaseURL><SegmentTemplate media='v?n=$Number$'/></MPD>", &base, &mut bases).unwrap();
    assert_ne!(bases.place("https://a.test/v?n=1"), bases.place("https://a.test/v?n=2"));
    let mut bases = Bases::default();
    dash("<MPD><R><BaseURL>https://a.test/v?itag=1</BaseURL></R><R><BaseURL>https://a.test/v?itag=2</BaseURL></R></MPD>", &base, &mut bases).unwrap();
    assert!(bases.place("https://a.test/v?itag=1") != bases.place("https://a.test/v?itag=2") && bases.place("https://a.test/v?itag=3").is_none_or(|p| p.starts_with("b0/")));

    let new = dash("<MPD a='b'><Period/></MPD>", &base, &mut Bases::default()).unwrap();
    assert_eq!(new, "<MPD a='b'><BaseURL>http://pim.invalid/https/a.test/v/</BaseURL><Period/></MPD>");
    assert!(dash("<MPD><BaseURL>x/</BaseURL></MPD>", &base, &mut Bases::default()).unwrap().contains(">http://pim.invalid/https/a.test/v/x/<") && dash("<MPD><b", &base, &mut Bases::default()).is_none());
}

#[derive(Default)]
struct Site {
    root: PathBuf,
    /// Requests without this cookie get 403.
    cookie: &'static str,
    delay: Duration,
    /// Closes the connection halfway through this many answers.
    cuts: usize,
    /// Path of a file that is not there.
    missing: &'static str,
    log: Vec<String>,
}

fn serve(root: &Path) -> (String, Arc<Mutex<Site>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let site = Arc::new(Mutex::new(Site { root: root.to_path_buf(), ..Default::default() }));
    let shared = site.clone();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let site = shared.clone();
            std::thread::spawn(move || -> std::io::Result<()> {
                let mut lines = BufReader::new(stream.try_clone()?).lines();
                let first = lines.next().unwrap_or(Ok(String::new()))?;
                let headers: Vec<String> = lines.map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
                let get = |name: &str| headers.iter().find_map(|h| h.split_once(':').filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
                let path = first.split(' ').nth(1).unwrap_or("/").split('?').next().unwrap().to_string();
                let (file, delay, cut) = {
                    let mut s = site.lock().unwrap();
                    // `/token-1/a.ts` is `/a.ts`; `/other-1/...` is another video.
                    let path = match path[1..].split_once('/') {
                        Some((first, rest)) if first.starts_with("token-") => format!("/{rest}"),
                        _ => path,
                    };
                    s.log.push(format!("{path} {}", get("range").unwrap_or_default()));
                    if path == s.missing {
                        return write!(stream, "HTTP/1.1 404 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                    if path == "/moved/index.m3u8" || path == "/moved/dash.mpd" {
                        return write!(stream, "HTTP/1.1 302 -\r\nLocation: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", path.replace("/moved", ""));
                    }
                    if !s.cookie.is_empty() && !get("cookie").is_some_and(|c| c == s.cookie) {
                        return write!(stream, "HTTP/1.1 403 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                    let cut = s.cuts > 0 && !path.contains(".m");
                    s.cuts -= cut as usize;
                    (s.root.join(&path[1..]), s.delay, cut)
                };
                let Ok(body) = fs::read(file) else { return write!(stream, "HTTP/1.1 404 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n") };
                let len = body.len();
                let range = get("range").and_then(|r| r.strip_prefix("bytes=")?.split_once('-').map(|(a, b)| (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap_or(len - 1).min(len - 1))));
                let (a, b) = range.unwrap_or((0, len - 1));
                if a > b {
                    return write!(stream, "HTTP/1.1 416 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                }
                if range.is_some() {
                    write!(stream, "HTTP/1.1 206 P\r\nContent-Range: bytes {a}-{b}/{len}\r\n")?;
                } else {
                    write!(stream, "HTTP/1.1 200 OK\r\n")?;
                }
                write!(stream, "ETag: \"{len}\"\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b + 1 - a)?;
                let part = &body[a..=b];
                for chunk in part[..if cut { part.len() / 2 } else { part.len() }].chunks(8192) {
                    stream.write_all(chunk)?;
                    std::thread::sleep(delay);
                }
                Ok(())
            });
        }
    });
    (address, site)
}

fn wait(what: &str, secs: u64, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(secs), "too slow: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn run(ffmpeg: &Path, folder: &Path, args: &str) {
    fs::create_dir_all(folder).unwrap();
    let out = Command::new(ffmpeg).current_dir(folder).args(["-v", "error", "-y"]).args(args.split(' ')).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// Hash of the decoded video and sound.
fn content(ffmpeg: &Path, file: &str) -> String {
    let out = Command::new(ffmpeg).args(["-v", "error"]).args(if file.ends_with("m3u8") { &["-allowed_extensions", "ALL"][..] } else { &[] }).args(["-i", file, "-map", "0:v:0", "-f", "framemd5", "-"]).output().unwrap();
    // The times differ by a constant; the pictures must be the same.
    String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect::<Vec<_>>().join("\n")
}

#[test]
fn streams_with_ffmpeg() {
    let _turn = crate::download::LIMIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
    let Some(ffmpeg) = find_ffmpeg() else { return println!("no ffmpeg here") };
    let dir = std::env::temp_dir().join(format!("pim-stream-{}", crate::download::new_uuid()));
    let (src, dl) = (dir.join("src"), dir.join("dl"));
    fs::create_dir_all(&dl).unwrap();
    let source = "-f lavfi -i testsrc2=size=640x360:rate=25:duration=24 -f lavfi -i sine=duration=24 -c:v libx264 -preset ultrafast -b:v 1500k -g 25 -c:a aac";
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("k.key"), [7u8; 16]).unwrap();
    fs::write(src.join("info"), "/k.key\nk.key\n").unwrap();
    run(&ffmpeg, &src, &format!("{source} -f hls -hls_time 2 -hls_playlist_type vod -hls_key_info_file info index.m3u8"));
    run(&ffmpeg, &src, "-f lavfi -i testsrc2=size=640x360:rate=25:duration=12 -c:v libx264 -preset ultrafast -b:v 1500k -g 25 -f dash -seg_duration 2 dash.mpd");
    let (site_url, site) = serve(&src);
    // The key was meant for the server.
    let expected = { let list = fs::read_to_string(src.join("index.m3u8")).unwrap().replace("\"/k.key\"", "\"k.key\""); fs::write(src.join("local.m3u8"), list).unwrap(); content(&ffmpeg, src.join("local.m3u8").to_str().unwrap()) };
    assert!(expected.lines().count() > 590, "{}", expected.lines().count());
    let job = |path: &str, name: &str| {
        let name = crate::download::reserve(&dl, name).unwrap();
        Job::new(format!("{site_url}{path}"), dl.clone(), name, 4, vec![("Cookie".into(), "sid=topsecret".into()), ("User-Agent".into(), "Test".into())], true, false, None)
    };
    let served = |part: &str| site.lock().unwrap().log.iter().filter(|l| l.contains(part)).count();
    let set = |f: &dyn Fn(&mut Site)| f(&mut site.lock().unwrap());
    set(&|s| s.cookie = "sid=topsecret");

    // Slow server, paused halfway, and lost connections: every piece comes over the line once.
    set(&|s| s.delay = Duration::from_millis(12));
    let one = job("/moved/index.m3u8", "one.mp4");
    start(&one);
    wait("some pieces", 60, || served(".ts") >= 5);
    #[cfg(target_os = "linux")]
    {
        // Nobody sees the cookie or the address on the command line of ffmpeg.
        let lines: Vec<String> = fs::read_dir("/proc").unwrap().flatten().filter_map(|p| fs::read(p.path().join("cmdline")).ok()).map(|c| String::from_utf8_lossy(&c).replace('\0', " ")).filter(|c| c.contains("pim.invalid")).collect();
        assert!(!lines.is_empty() && lines.iter().all(|l| !l.contains("topsecret") && !l.contains(&site_url) && !l.contains("pim:")), "{lines:?}");
    }
    one.pause();
    let pieces = one.work_dir().join(crate::PIECES);
    wait("ffmpeg has stopped", 10, || one.run.try_lock().is_ok());
    let on_disk = kept(&pieces);
    assert!(on_disk > 0 && one.done.load(Ordering::Relaxed) == on_disk && one.status() == Status::Paused);
    site.lock().unwrap().log.clear();
    set(&|s| { s.delay = Duration::ZERO; s.cuts = 3 });
    start(&one);
    wait("the rest", 60, || matches!(one.status(), Status::Done | Status::Error));
    assert_eq!(one.error().unwrap_or_default(), "");
    let log = site.lock().unwrap().log.clone();
    assert!(served(".ts") <= 12 - 4 + 3, "the first pieces are not downloaded again: {log:?}");
    assert_eq!(content(&ffmpeg, dl.join("one.mp4").to_str().unwrap()), expected);
    assert!(!one.work_dir().exists());

    // 0.8.1: the link expires during a pause. The new one has other addresses for every piece, but
    // the pieces on the disk are still used; only their last bytes are compared.
    let other = src.join("other");
    let whole = || site.lock().unwrap().log.iter().filter(|l| (l.contains(".ts") || l.contains(".m4s")) && (l.ends_with(' ') || l.contains("bytes=0-"))).count();
    let new_link = |from: &str, to: &str, name: &str, enough: usize| {
        set(&|s| { s.delay = Duration::from_millis(12); s.log.clear() });
        let mut six = job(from, name);
        start(&six);
        wait("some pieces of a link that expires", 60, || whole() >= enough);
        six.pause();
        wait("ffmpeg has stopped again", 10, || six.run.try_lock().is_ok());
        set(&|s| { s.delay = Duration::ZERO; s.log.clear() });
        six.url = format!("{site_url}{to}");
        start(&six);
        wait("the rest with the new link", 60, || matches!(six.status(), Status::Done | Status::Error));
        assert_eq!(six.error().unwrap_or_default(), "");
        whole()
    };
    let count = new_link("/token-1/index.m3u8?t=1", "/token-2/index.m3u8?t=2", "six.mp4", 7);
    assert!(count <= 12 - 5, "{count} pieces came again: {:?}", site.lock().unwrap().log);
    assert_eq!(content(&ffmpeg, dl.join("six.mp4").to_str().unwrap()), expected);
    // The new link is another video of the same length: nothing of the first one may be in it.
    run(&ffmpeg, &other, "-f lavfi -i testsrc=size=640x360:rate=25:duration=24 -f lavfi -i sine=duration=24 -c:v libx264 -preset ultrafast -b:v 1500k -g 25 -c:a aac -f hls -hls_time 2 -hls_playlist_type vod index.m3u8");
    new_link("/token-1/index.m3u8", "/other/index.m3u8", "seven.mp4", 5);
    assert_eq!(content(&ffmpeg, dl.join("seven.mp4").to_str().unwrap()), content(&ffmpeg, other.join("index.m3u8").to_str().unwrap()));

    // DASH, also with a redirect. The ffmpeg of Homebrew cannot read DASH; ours can.
    let known = String::from_utf8_lossy(&Command::new(&ffmpeg).args(["-v", "error", "-demuxers"]).output().unwrap().stdout).contains(" dash ");
    if known {
        let expected = content(&ffmpeg, src.join("dash.mpd").to_str().unwrap());
        let two = job("/moved/dash.mpd", "two.mp4");
        start(&two);
        wait("dash", 60, || matches!(two.status(), Status::Done | Status::Error));
        assert_eq!(two.error().unwrap_or_default(), "");
        assert!(expected.lines().count() > 290 && content(&ffmpeg, dl.join("two.mp4").to_str().unwrap()) == expected);
        let pieces = fs::read_dir(&src).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("chunk")).count();
        let count = new_link("/token-1/dash.mpd", "/token-2/dash.mpd?t=2", "eight.mp4", 5);
        assert!(count <= pieces - 2, "{count} of {pieces} came again: {:?}", site.lock().unwrap().log);
        assert_eq!(content(&ffmpeg, dl.join("eight.mp4").to_str().unwrap()), expected);
    } else {
        println!("this ffmpeg has no DASH");
    }

    // The speed limit: about 4.5 MB at 1.5 MB per second.
    let size: u64 = fs::read_dir(&src).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "ts")).map(|f| f.metadata().unwrap().len()).sum();
    crate::download::SPEED_LIMIT.store(size / 3, Ordering::Relaxed);
    let three = job("/index.m3u8", "three.mp4");
    let began = Instant::now();
    start(&three);
    wait("limited", 60, || matches!(three.status(), Status::Done | Status::Error));
    crate::download::SPEED_LIMIT.store(0, Ordering::Relaxed);
    assert_eq!(three.status(), Status::Done, "{:?}", three.error());
    assert!((2.5..12.0).contains(&began.elapsed().as_secs_f64()), "{:?}", began.elapsed());

    // An expired login says so, and a missing piece is never a "done" video.
    set(&|s| s.cookie = "sid=new");
    let four = job("/index.m3u8", "four.mp4");
    start(&four);
    wait("refused", 60, || matches!(four.status(), Status::Done | Status::Error));
    assert!(four.link_expired(), "{:?}", four.error());
    set(&|s| { s.cookie = ""; s.missing = "/index5.ts" });
    let five = job("/index.m3u8", "five.mp4");
    start(&five);
    wait("missing", 60, || matches!(five.status(), Status::Done | Status::Error));
    assert_eq!(five.status(), Status::Error);
    // "Retry" only needs that piece.
    set(&|s| { s.missing = ""; s.log.clear() });
    start(&five);
    wait("retry", 60, || five.status() != Status::Downloading);
    assert_eq!((five.status(), served(".ts")), (Status::Done, 1), "{:?} {:?}", five.error(), site.lock().unwrap().log);

    // Another program without the password gets nothing.
    let gateway = Gateway::start(&job("/index.m3u8", "six.mp4"), &dir.join("x")).unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", gateway.port)).unwrap();
    write!(stream, "GET http://pim.invalid/start.m3u8 HTTP/1.1\r\n\r\n").unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    assert!(text.starts_with("HTTP/1.1 407"), "{text}");
    drop(gateway);
    fs::remove_dir_all(dir).unwrap();
}
