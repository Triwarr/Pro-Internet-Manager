//! 0.8.0: ffmpeg gets a stream through this small gateway in the app, and never talks to a website
//! itself. That way:
//! - cookies and other headers are added here, so they are not on the command line of ffmpeg, where
//!   other users of the computer could read them; and only the website they belong to gets them;
//! - the total speed limit counts for streams, and every kind of proxy works;
//! - pieces that are complete stay on the disk, so a stream continues after a pause, also with a new
//!   link (0.8.1): a piece is known by its place in the playlist, not only by its address.
//!
//! ffmpeg uses the gateway as its HTTP proxy, with a password in an environment variable (only this
//! user can read that). A web address `https://site/a.ts` is `http://pim.invalid/https/site/a.ts`
//! there; the playlists are changed to match. That name does not exist outside the gateway.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use reqwest::blocking::{Client, Response};
use reqwest::header;
use serde::{Deserialize, Serialize};
use sha2::Digest;

use crate::download::{Validators, content_range, size_of, step, throttle};
use crate::{Job, link, pimlog, with_headers};

const HOST: &str = "http://pim.invalid/";
const LARGEST_PLAYLIST: u64 = 64 * 1024 * 1024;
const TRIES: usize = 5;

/// `https://site/x` as ffmpeg sees it.
fn inside(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    ["http", "https"].contains(&scheme.as_str()).then(|| format!("{HOST}{scheme}/{rest}"))
}

fn outside(url: &str) -> Option<String> {
    let (scheme, rest) = url.strip_prefix(HOST)?.split_once('/')?;
    (["http", "https"].contains(&scheme) && !rest.is_empty()).then(|| format!("{scheme}://{rest}"))
}

/// Changes the addresses in an HLS playlist (`base` = where it came from).
///
/// `places`: every address in it with its place, such as `s12` (piece 12) or `t0` (the first address
/// in a line with #). A new link to the same stream gives other addresses for the same places.
fn hls(text: &str, base: &reqwest::Url, places: &mut Vec<(String, String)>) -> String {
    let (mut pieces, mut tags) = (0, 0);
    let mut point = |uri: &str, kind: char| {
        let count = if kind == 's' { &mut pieces } else { &mut tags };
        *count += 1;
        let Ok(url) = base.join(uri.trim()) else { return uri.to_string() };
        let Some(new) = inside(url.as_str()) else { return uri.to_string() };
        places.push((url.to_string(), format!("{kind}{}", *count - 1)));
        new
    };
    let mut out = String::with_capacity(text.len() * 2);
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim_start().is_empty() {
        } else if !line.starts_with('#') {
            out.push_str(&point(line, 's'));
        } else {
            let mut rest = line;
            while let Some(at) = rest.find("URI=\"") {
                let (before, after) = rest.split_at(at + 5);
                let Some(end) = after.find('"') else { break };
                out.push_str(before);
                out.push_str(&point(&after[..end], 't'));
                rest = &after[end..];
            }
            out.push_str(rest);
        }
        out.push('\n');
    }
    out
}

/// Changes the complete addresses in a DASH manifest. The others are relative to the first BaseURL,
/// which is added when there is none.
fn dash(text: &str, base: &reqwest::Url, known: &mut Bases) -> Option<String> {
    let tree = roxmltree::Document::parse(text).ok()?;
    let is_query = |a: &str| a.split_once('?').is_some_and(|(_, q)| q.contains('$'));
    known.with_query = tree.descendants().any(|n| n.tag_name().name() == "SegmentURL" || n.attributes().any(|a| ["media", "initialization"].contains(&a.name()) && is_query(a.value())));
    let point = |uri: &str| {
        let uri = uri.trim();
        let full = if uri.contains("://") { uri.to_string() } else if let Some(rest) = uri.strip_prefix("//") { format!("{}://{rest}", base.scheme()) } else if uri.starts_with('/') { format!("{}{uri}", base.origin().ascii_serialization()) } else { return None };
        inside(&full)
    };
    let mut changes = Vec::new();
    let root = tree.root_element();
    let is_base = |n: &roxmltree::Node| n.tag_name().name() == "BaseURL";
    if !root.children().any(|n| is_base(&n)) {
        let folder = base.join(".").ok().and_then(|u| inside(u.as_str()))?.replace('&', "&amp;");
        let at = root.first_child()?.range().start;
        changes.push((at..at, format!("<BaseURL>{folder}</BaseURL>")));
    }
    for node in tree.descendants() {
        if ["BaseURL", "Location"].contains(&node.tag_name().name()) {
            if let Some(child) = node.first_child().filter(|c| c.is_text()) {
                let uri = &text[child.range()];
                let whole = || if is_base(&node) && node.parent() == Some(root) { base.join(uri.trim()).ok().and_then(|u| inside(u.as_str())) } else { None };
                if let Some(new) = point(uri).or_else(whole) {
                    changes.push((child.range(), new));
                }
            }
        }
        for attribute in node.attributes().filter(|a| ["media", "initialization", "sourceURL", "index"].contains(&a.name())) {
            if let Some(new) = point(&text[attribute.range_value()]) {
                changes.push((attribute.range_value(), new));
            }
        }
    }
    changes.sort_by_key(|(range, _)| range.start);
    // What is before the first number in a template is the same for all its pieces.
    known.list = changes.iter().filter_map(|(_, new)| outside(new.trim_start_matches("<BaseURL>").trim_end_matches("</BaseURL>"))).map(|u| u.replace("&amp;", "&").split('$').next().unwrap_or("").to_string()).collect();
    let (mut out, mut at) = (String::with_capacity(text.len() * 2), 0);
    for (range, new) in changes {
        out.push_str(&text[at..range.start]);
        out.push_str(&new);
        at = range.end;
    }
    out.push_str(&text[at..]);
    Some(out)
}

/// The addresses in a DASH manifest, in order. The pieces are not listed there, but made from these.
#[derive(Default)]
struct Bases {
    list: Vec<String>,
    /// The part after the ? tells the pieces apart, so it is not just a login.
    with_query: bool,
}

impl Bases {
    /// `b2/video-7.m4s` for a piece below the third address.
    fn place(&self, url: &str) -> Option<String> {
        if let Some(n) = self.list.iter().position(|b| b == url) {
            return Some(format!("b{n}"));
        }
        let path = |u: &str| u.split('?').next().unwrap_or("").len();
        // The longest one that fits; the first of equal ones.
        let (n, base) = self.list.iter().enumerate().filter(|(_, b)| !b.contains('?') && url.starts_with(b.as_str())).min_by_key(|(n, b)| (usize::MAX - b.len(), *n))?;
        let rest = if self.with_query { &url[base.len()..] } else { &url[base.len()..path(url).max(base.len())] };
        Some(format!("b{n}/{rest}"))
    }
}

/// Only a digest: an address can hold a login.
fn digest(text: &str) -> String {
    link::hex(&sha2::Sha256::digest(text.as_bytes()))
}

/// So much of the end of a piece is compared when its address is new.
const COMPARE: u64 = 4096;

/// A piece on the disk: what the server said about it. It is complete when the file has `len` bytes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Piece {
    status: u16,
    len: Option<u64>,
    /// Where it starts in the file on the server.
    from: u64,
    kind: String,
    range: Option<String>,
    can_continue: bool,
    /// Digest of the address it came from. Empty: from 0.8.0, then the address is in the file name.
    #[serde(default)]
    url: String,
    #[serde(flatten)]
    validators: Validators,
}

struct Inner {
    job: Job,
    client: Client,
    folder: PathBuf,
    password: String,
    closed: AtomicBool,
    live: AtomicBool,
    /// Pieces that are being written now.
    busy: Mutex<HashSet<String>>,
    problem: Mutex<Option<String>>,
    /// Address -> place, from the HLS playlists; and the DASH manifest.
    places: Mutex<HashMap<String, String>>,
    bases: Mutex<Bases>,
}

pub(crate) struct Gateway {
    inner: Arc<Inner>,
    port: u16,
    thread: Option<JoinHandle<()>>,
}

impl Gateway {
    /// `folder`: where the pieces are kept.
    pub(crate) fn start(job: &Job, folder: &Path) -> Result<Self, String> {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("no port for the stream: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let inner = Arc::new(Inner {
            job: job.clone(),
            client: crate::client()?,
            folder: folder.to_path_buf(),
            password: link::random_word()?,
            closed: AtomicBool::new(false),
            live: AtomicBool::new(false),
            busy: Default::default(),
            problem: Default::default(),
            places: Mutex::new([(job.url.clone(), "start".to_string())].into()),
            bases: Default::default(),
        });
        let own = inner.clone();
        let thread = std::thread::spawn(move || {
            let mut threads: Vec<JoinHandle<()>> = Vec::new();
            for stream in listener.incoming() {
                if own.closed.load(Ordering::SeqCst) {
                    break;
                }
                threads.retain(|t| !t.is_finished());
                // ffmpeg needs a few; another program that keeps connecting gets no more.
                if let (Ok(stream), true) = (stream, threads.len() < 64) {
                    let own = own.clone();
                    threads.push(std::thread::spawn(move || {
                        let _ = own.serve(stream);
                    }));
                }
            }
            // Nothing writes to the pieces any more when this ends.
            threads.into_iter().for_each(|t| drop(t.join()));
        });
        Ok(Self { inner, port, thread: Some(thread) })
    }

    /// Address of the stream for ffmpeg. It says nothing about the real one.
    pub(crate) fn address(&self) -> String {
        let path = self.inner.job.url.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase();
        format!("{HOST}start.{}", if path.ends_with(".mpd") { "mpd" } else { "m3u8" })
    }

    pub(crate) fn set_up(&self, command: &mut std::process::Command) {
        let proxy = format!("http://pim:{}@127.0.0.1:{}", self.inner.password, self.port);
        for name in ["HTTP_PROXY", "https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY", "no_proxy", "NO_PROXY"] {
            command.env_remove(name);
        }
        command.env("http_proxy", proxy);
    }

    /// Why the video cannot be complete, or cannot be downloaded at all.
    pub(crate) fn problem(&self) -> Option<String> {
        self.inner.problem.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub(crate) fn is_live(&self) -> bool {
        self.inner.live.load(Ordering::Relaxed)
    }
}

impl Drop for Gateway {
    fn drop(&mut self) {
        self.inner.closed.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Bytes of the complete pieces in `folder`.
pub(crate) fn kept(folder: &Path) -> u64 {
    fs::read_dir(folder).into_iter().flatten().flatten().filter(|f| f.path().extension().is_none()).filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
}

impl Inner {
    fn stopped(&self) -> bool {
        self.closed.load(Ordering::SeqCst) || self.job.cancel.load(Ordering::SeqCst)
    }

    fn fail(&self, text: String) {
        if !self.stopped() {
            self.problem.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(text);
        }
    }

    fn serve(&self, mut client: TcpStream) -> std::io::Result<()> {
        client.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut lines = BufReader::new(client.try_clone()?.take(64 * 1024)).lines();
        let first = lines.next().unwrap_or_else(|| Ok(String::new()))?;
        let (mut login, mut range) = (String::new(), None);
        for line in lines {
            let line = line?;
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                match name.to_ascii_lowercase().as_str() {
                    "proxy-authorization" => login = value.trim().to_string(),
                    "range" => range = Some(value.trim().to_string()),
                    _ => {}
                }
            }
        }
        let mut words = first.split(' ');
        // ffmpeg also names the port.
        let (method, target) = (words.next().unwrap_or(""), words.next().unwrap_or("").replacen("http://pim.invalid:80/", HOST, 1));
        let target = target.as_str();
        let expected = {
            use base64::Engine as _;
            format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("pim:{}", self.password)))
        };
        if login != expected {
            return client.write_all(b"HTTP/1.1 407 No\r\nProxy-Authenticate: Basic realm=\"pim\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        if method != "GET" {
            return short(&mut client, 405, "");
        }
        if target.strip_prefix(HOST).is_some_and(|t| t.starts_with("start.")) {
            return match inside(&self.job.url) {
                Some(real) => short(&mut client, 302, &format!("Location: {real}\r\n")),
                None => short(&mut client, 404, ""),
            };
        }
        match outside(target) {
            Some(url) => self.fetch(&mut client, &url, range.as_deref()),
            None => short(&mut client, 404, ""),
        }
    }

    fn request(&self, url: &str, range: Option<&str>, if_range: Option<&str>) -> Result<Response, String> {
        // Cookies belong to exactly this website, not to the names next to it.
        let trusted = crate::refresh::same_origin(&self.job.url, url);
        let headers: Vec<_> = self.job.headers.iter().filter(|(n, _)| trusted || !crate::refresh::is_login(n)).cloned().collect();
        let mut request = with_headers(self.client.get(url), &headers);
        for (name, value) in [(header::RANGE, range), (header::IF_RANGE, if_range)] {
            if let Some(value) = value {
                request = request.header(name, value);
            }
        }
        request.send().map_err(|e| e.to_string())
    }

    /// Tries again when the server is not reachable or too busy for a moment.
    fn ask(&self, url: &str, range: Option<&str>) -> Result<Response, String> {
        for attempt in 1.. {
            let answer = self.request(url, range, None);
            let again = answer.as_ref().map_or(true, |r| r.status().is_server_error() || r.status().as_u16() == 429);
            if !again || attempt == TRIES || !self.wait(attempt) {
                return answer;
            }
        }
        unreachable!()
    }

    /// False: stopped meanwhile.
    fn wait(&self, attempt: usize) -> bool {
        for _ in 0..attempt * 5 {
            if self.stopped() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        !self.stopped()
    }

    /// The place of an address in the playlist.
    fn place(&self, url: &str) -> Option<String> {
        let places = self.places.lock().unwrap_or_else(|e| e.into_inner());
        places.get(url).cloned().or_else(|| self.bases.lock().unwrap_or_else(|e| e.into_inner()).place(url))
    }

    /// Is a complete piece on the disk also what is at a new address? Compares the size and the
    /// end with the server, so pieces of two videos are never mixed.
    fn still_the_same(&self, url: &str, piece: &Piece, len: u64, file: &Path) -> bool {
        if len <= COMPARE {
            return false;
        }
        let (from, to) = (piece.from + len - COMPARE, piece.from + len - 1);
        let Ok(answer) = self.request(url, Some(&format!("bytes={from}-{to}")), None) else { return false };
        let whole = piece.range.as_deref().map_or(Some(len), |r| r.rsplit('/').next().and_then(|t| t.trim().parse().ok()));
        if answer.status().as_u16() != 206 || whole.is_none() || content_range(answer.headers()) != Some((from, to, whole)) {
            return false;
        }
        let mut remote = Vec::new();
        let mut local = Vec::new();
        let read = File::open(file).and_then(|mut f| f.seek(SeekFrom::Start(len - COMPARE)).and_then(|_| f.read_to_end(&mut local)));
        read.is_ok() && answer.take(COMPARE + 1).read_to_end(&mut remote).is_ok() && local.len() as u64 == COMPARE && remote == local
    }

    fn fetch(&self, client: &mut TcpStream, url: &str, range: Option<&str>) -> std::io::Result<()> {
        let range_text = range.unwrap_or("");
        let old = digest(&format!("{url}\n{range_text}"));
        let place = self.place(url);
        let key = place.map_or_else(|| old.clone(), |place| digest(&format!("place {place}\n{range_text}")));
        let file = self.folder.join(&key);
        let from_080 = self.folder.join(&old);
        if key != old && !file.exists() && from_080.exists() {
            let _ = fs::rename(from_080.with_extension("json"), file.with_extension("json")).and_then(|_| fs::rename(&from_080, &file));
        }
        // A second request for the same piece at the same time does not touch the file.
        let mine = self.busy.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone());
        let result = self.piece(client, url, range, mine.then_some(file.as_path()));
        if mine {
            self.busy.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
        }
        result
    }

    fn piece(&self, client: &mut TcpStream, url: &str, range: Option<&str>, file: Option<&Path>) -> std::io::Result<()> {
        let info = file.map(|f| f.with_extension("json"));
        if let (Some(file), Some(info)) = (file, &info) {
            let known = fs::read(info).ok().and_then(|t| serde_json::from_slice::<Piece>(&t).ok());
            let have = size_of(file);
            if let Some((mut piece, len)) = known.and_then(|p| p.len.map(|len| (p, len))) {
                let mut same = piece.url.is_empty() || piece.url == digest(url);
                if !same && have == len && self.still_the_same(url, &piece, len, file) {
                    same = true;
                    piece.url = digest(url);
                    let _ = fs::write(info, serde_json::to_vec(&piece)?);
                }
                if same && have == len || (same && have > 0 && have < len && piece.can_continue && piece.validators.if_range().is_some()) {
                    // The first bytes go to ffmpeg right away; the rest is fetched.
                    head(client, &piece)?;
                    std::io::copy(&mut File::open(file)?.take(have), client)?;
                    return if have == len { Ok(()) } else { self.rest(client, url, &piece, len, have, None, Some(file)) };
                }
            }
            let _ = fs::remove_file(info);
            let _ = fs::remove_file(file);
        }
        let mut answer = match self.ask(url, range) {
            Ok(answer) => answer,
            Err(error) => {
                self.fail(format!("request failed: {error}"));
                return short(client, 502, "");
            }
        };
        let status = answer.status();
        if !status.is_success() {
            pimlog::warn(format!("Stream '{}': HTTP {} for {}", self.job.name, status.as_u16(), pimlog::short_url(url)));
            if [401, 403, 410].contains(&status.as_u16()) {
                self.fail(self.job.refuse(status.as_u16()));
            }
            return short(client, status.as_u16(), "");
        }
        let mut start = Vec::new();
        if let Err(error) = (&mut answer).take(1024).read_to_end(&mut start) {
            // Nothing was sent yet: ffmpeg gets an error instead of half a piece.
            self.fail(format!("connection lost: {error}"));
            return short(client, 502, "");
        }
        let seen = String::from_utf8_lossy(&start);
        let is_hls = seen.trim_start_matches('\u{feff}').trim_start().starts_with("#EXTM3U");
        if is_hls || seen.contains("<MPD") {
            return self.playlist(client, url, answer, start, is_hls);
        }
        let headers = answer.headers();
        let text = |name| headers.get(name).and_then(|v: &header::HeaderValue| v.to_str().ok()).map(str::to_string);
        let part = content_range(headers);
        let piece = Piece {
            status: status.as_u16(),
            len: text(header::CONTENT_LENGTH).and_then(|l| l.trim().parse().ok()),
            from: part.map_or(0, |(from, _, _)| from),
            kind: text(header::CONTENT_TYPE).unwrap_or_else(|| "application/octet-stream".into()).replace(['\r', '\n'], ""),
            range: text(header::CONTENT_RANGE),
            can_continue: part.is_some() || text(header::ACCEPT_RANGES).is_some_and(|v| v.contains("bytes")),
            url: digest(url),
            validators: Validators::of(headers),
        };
        head(client, &piece)?;
        // The past of a live stream is of no use later on.
        let file = file.filter(|_| !self.live.load(Ordering::Relaxed));
        if let (Some(info), Some(_), Some(_)) = (&info, file, piece.len) {
            let _ = fs::write(info, serde_json::to_vec(&piece)?);
        }
        match piece.len {
            Some(len) => self.rest(client, url, &piece, len, 0, Some((start, answer)), file),
            None => {
                // The size is only known at the end.
                let done = self.pass(client, &start, answer, file);
                match done {
                    Ok(len) => {
                        if let (Some(info), Some(_)) = (&info, file) {
                            let _ = fs::write(info, serde_json::to_vec(&Piece { len: Some(len), ..piece })?);
                        }
                        Ok(())
                    }
                    Err(Lost::Server(error)) => {
                        self.fail(format!("connection lost: {error}"));
                        Ok(())
                    }
                    Err(Lost::Client) => Ok(()),
                }
            }
        }
    }

    /// Sends bytes `have..len` of a piece, and asks for the rest when the connection is lost.
    fn rest(&self, client: &mut TcpStream, url: &str, piece: &Piece, len: u64, mut have: u64, mut now: Option<(Vec<u8>, Response)>, file: Option<&Path>) -> std::io::Result<()> {
        let mut error = String::new();
        for attempt in 1..=TRIES {
            let (start, answer) = match now.take() {
                Some(now) => now,
                None => {
                    if !piece.can_continue {
                        break;
                    }
                    let (from, to) = (piece.from + have, piece.from + len - 1);
                    match self.request(url, Some(&format!("bytes={from}-{to}")), piece.validators.if_range()) {
                        Ok(r) if r.status().as_u16() == 206 && content_range(r.headers()).is_some_and(|(a, b, _)| (a, b) == (from, to)) && piece.validators.same(&Validators::of(r.headers())) != Some(false) => (Vec::new(), r),
                        Ok(r) => {
                            error = format!("HTTP {} for the rest of a piece", r.status().as_u16());
                            if r.status().is_success() {
                                // It changed: the first half is of no use.
                                if let Some(file) = file {
                                    let _ = fs::remove_file(file.with_extension("json"));
                                }
                                break;
                            }
                            if !self.wait(attempt) {
                                return Ok(());
                            }
                            continue;
                        }
                        Err(e) => {
                            error = e;
                            if !self.wait(attempt) {
                                return Ok(());
                            }
                            continue;
                        }
                    }
                }
            };
            let before = have;
            match self.pass_counted(client, &start, answer, file, &mut have) {
                Ok(()) if have == len => return Ok(()),
                Ok(()) => error = format!("the connection ended after {have} of {len} bytes"),
                Err(Lost::Client) => return Ok(()),
                Err(Lost::Server(e)) => error = e,
            }
            if have > len || (have == before && attempt == TRIES) || !self.wait(attempt) {
                break;
            }
        }
        self.fail(format!("connection lost: {error}"));
        Ok(())
    }

    fn pass(&self, client: &mut TcpStream, start: &[u8], answer: Response, file: Option<&Path>) -> Result<u64, Lost> {
        let mut have = 0;
        self.pass_counted(client, start, answer, file, &mut have)?;
        Ok(have)
    }

    fn pass_counted(&self, client: &mut TcpStream, start: &[u8], mut answer: Response, file: Option<&Path>, have: &mut u64) -> Result<(), Lost> {
        let mut out = file.and_then(|f| OpenOptions::new().create(true).append(true).open(f).ok()).filter(|f| f.metadata().is_ok_and(|m| m.len() == *have));
        let mut buffer = vec![0u8; crate::CHUNK];
        let mut count = start.len();
        buffer[..count].copy_from_slice(start);
        loop {
            if count > 0 {
                // First the disk: what ffmpeg has is then always there after a pause.
                if out.as_mut().is_some_and(|f| f.write_all(&buffer[..count]).is_err()) {
                    // A full disk: go on without keeping it. ffmpeg will say so if it matters.
                    out = None;
                    if let Some(file) = file {
                        let _ = fs::remove_file(file);
                    }
                }
                *have += count as u64;
                client.write_all(&buffer[..count]).map_err(|_| Lost::Client)?;
                if !throttle(count, &|| self.stopped()) {
                    return Err(Lost::Client);
                }
            }
            if self.stopped() {
                return Err(Lost::Client);
            }
            count = match answer.read(&mut buffer[..step()]) {
                Ok(0) => return Ok(()),
                Ok(count) => count,
                Err(error) => return Err(Lost::Server(error.to_string())),
            };
        }
    }

    fn playlist(&self, client: &mut TcpStream, url: &str, mut answer: Response, start: Vec<u8>, is_hls: bool) -> std::io::Result<()> {
        let base = answer.url().clone();
        let mut body = start;
        if (&mut answer).take(LARGEST_PLAYLIST).read_to_end(&mut body).is_err() {
            return short(client, 502, "");
        }
        let text = String::from_utf8_lossy(&body);
        let text = if is_hls {
            if text.contains("#EXTINF") && !text.contains("#EXT-X-ENDLIST") {
                self.live.store(true, Ordering::Relaxed);
            }
            let mut found = Vec::new();
            let new = hls(text.trim_start_matches('\u{feff}'), &base, &mut found);
            let mut places = self.places.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(parent) = places.get(url).cloned() {
                for (address, place) in found {
                    places.entry(address).or_insert_with(|| format!("{parent}/{place}"));
                }
            }
            new
        } else {
            if text.contains("type=\"dynamic\"") || text.contains("type='dynamic'") {
                self.live.store(true, Ordering::Relaxed);
            }
            match dash(text.trim_start_matches('\u{feff}'), &base, &mut self.bases.lock().unwrap_or_else(|e| e.into_inner())) {
                Some(text) => text,
                None => {
                    self.fail("the list of this stream cannot be read".into());
                    return short(client, 502, "");
                }
            }
        };
        let kind = if is_hls { "application/vnd.apple.mpegurl" } else { "application/dash+xml" };
        write!(client, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", text.len())?;
        client.write_all(text.as_bytes())
    }
}

enum Lost {
    /// ffmpeg has enough, or was stopped.
    Client,
    Server(String),
}

fn short(client: &mut TcpStream, status: u16, headers: &str) -> std::io::Result<()> {
    write!(client, "HTTP/1.1 {status} -\r\n{headers}Content-Length: 0\r\nConnection: close\r\n\r\n")
}

fn head(client: &mut TcpStream, piece: &Piece) -> std::io::Result<()> {
    let mut text = format!("HTTP/1.1 {} OK\r\nContent-Type: {}\r\nConnection: close\r\n", piece.status, piece.kind);
    if let Some(len) = piece.len {
        text += &format!("Content-Length: {len}\r\n");
    }
    if let Some(range) = &piece.range {
        text += &format!("Content-Range: {range}\r\n");
    }
    if piece.can_continue {
        text += "Accept-Ranges: bytes\r\n";
    }
    client.write_all(format!("{text}\r\n").as_bytes())
}

#[cfg(test)]
#[path = "gateway_tests.rs"]
mod tests;
