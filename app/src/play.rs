//! 0.7.0: "Play while downloading". A small server on this computer only (127.0.0.1, with a random
//! address that nobody else knows) gives a media player the file while it is still being
//! downloaded. What is not there yet is waited for, and is fetched first.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::*;

/// Type for the player, or None for something that is not video or music.
pub(crate) fn kind(name: &str) -> Option<&'static str> {
    Some(match Path::new(name).extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "ts" => "video/mp2t",
        "mpg" | "mpeg" => "video/mpeg",
        "flv" => "video/x-flv",
        "wmv" => "video/x-ms-wmv",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        _ => return None,
    })
}

struct Item {
    job: Job,
    /// File of a torrent.
    index: Option<usize>,
    name: String,
    size: u64,
}

static ITEMS: Mutex<Vec<(String, std::sync::Arc<Item>)>> = Mutex::new(Vec::new());
static PORT: OnceLock<Option<u16>> = OnceLock::new();

/// The file that would be played: the download itself, or the largest video of a torrent.
fn item(job: &Job) -> Option<Item> {
    let Some(torrent) = &job.torrent else {
        let size = job.total.load(Ordering::Relaxed);
        return (!job.stream && size > 0 && kind(&job.name).is_some()).then(|| Item { job: job.clone(), index: None, name: job.name.clone(), size });
    };
    let index = torrent.chosen.iter().copied().filter(|i| kind(&torrent.files[*i].path).is_some()).max_by_key(|i| torrent.files[*i].len)?;
    let file = &torrent.files[index];
    Some(Item { job: job.clone(), index: Some(index), name: file.path.rsplit('/').next().unwrap_or("video").to_string(), size: file.len })
}

/// Downloads that were removed from the list: their players stop.
pub(crate) fn forget(ids: &[u64]) {
    ITEMS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, i)| !ids.contains(&i.job.id));
}

fn forgotten(job: u64) -> bool {
    !ITEMS.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(_, i)| i.job.id == job)
}

pub(crate) fn possible(job: &Job) -> bool {
    matches!(job.status(), Status::Downloading | Status::Paused | Status::Queued) && item(job).is_some()
}

/// Address for the player.
pub(crate) fn address(job: &Job) -> Result<String, String> {
    let item = item(job).ok_or("this download cannot be played yet")?;
    let port = PORT.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| pimlog::error(format!("Player address: {e}"))).ok()?;
        let port = listener.local_addr().ok()?.port();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                thread::spawn(move || {
                    let _ = answer(stream);
                });
            }
        });
        Some(port)
    });
    let port = port.ok_or("no address for the player")?;
    let mut items = ITEMS.lock().unwrap_or_else(|e| e.into_inner());
    let ending = Path::new(&item.name).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let key = match items.iter().find(|(_, i)| i.job.id == job.id && i.index == item.index) {
        Some((key, _)) => key.clone(),
        None => {
            let key = format!("{}{}", download::new_uuid(), download::new_uuid()).replace('-', "");
            items.push((key.clone(), std::sync::Arc::new(item)));
            key
        }
    };
    Ok(format!("http://127.0.0.1:{port}/{key}.{ending}"))
}

fn answer(mut stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut lines = BufReader::new(stream.try_clone()?.take(16 * 1024)).lines();
    let first = lines.next().unwrap_or_else(|| Ok(String::new()))?;
    let mut range = None;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("range") {
                range = Some(value.trim().to_string());
            }
        }
    }
    let mut words = first.split_whitespace();
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let key = path.trim_start_matches('/').split('.').next().unwrap_or("");
    let item = ITEMS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, _)| k == key).map(|(_, i)| i.clone());
    let Some(item) = item.filter(|_| matches!(method, "GET" | "HEAD")) else {
        return write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    let Some((from, to)) = wanted(range.as_deref(), item.size) else {
        return write!(stream, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", item.size);
    };
    let head = if range.is_some() { format!("206 Partial Content\r\nContent-Range: bytes {from}-{to}/{}", item.size) } else { "200 OK".into() };
    write!(stream, "HTTP/1.1 {head}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", kind(&item.name).unwrap_or("application/octet-stream"), to + 1 - from)?;
    if method == "HEAD" {
        return Ok(());
    }
    // The player closes the connection when it wants another part; then writing fails and this ends.
    stream.set_write_timeout(Some(Duration::from_secs(3600)))?;
    let mut source = Source::default();
    let (mut at, mut buffer) = (from, vec![0u8; 256 * 1024]);
    while at <= to {
        let want = buffer.len().min((to + 1 - at) as usize);
        let count = source.read(&item, at, &mut buffer[..want], &stream)?;
        stream.write_all(&buffer[..count])?;
        at += count as u64;
    }
    Ok(())
}

/// First and last byte of a Range header (only one range, as players ask it).
fn wanted(range: Option<&str>, size: u64) -> Option<(u64, u64)> {
    let Some(range) = range else { return (size > 0).then(|| (0, size - 1)) };
    let (from, to) = range.strip_prefix("bytes=")?.split(',').next()?.trim().split_once('-')?;
    let (from, to) = if from.is_empty() {
        (size.checked_sub(to.parse::<u64>().ok()?.min(size))?, size.checked_sub(1)?)
    } else {
        (from.parse().ok()?, if to.is_empty() { size.checked_sub(1)? } else { to.parse::<u64>().ok()?.min(size.checked_sub(1)?) })
    };
    (from <= to && from < size).then_some((from, to))
}

#[derive(Default)]
struct Source {
    torrent: Option<(u64, Box<dyn torrents::Reader>)>,
}

impl Source {
    /// Reads what is there at `at`, at least one byte; waits for it when needed.
    fn read(&mut self, item: &Item, at: u64, buffer: &mut [u8], player: &TcpStream) -> std::io::Result<usize> {
        let gone = |text: &str| std::io::Error::other(text.to_string());
        let start = Instant::now();
        loop {
            if item.job.status() == Status::Done {
                let path = item.index.and_then(|i| torrents::place(&item.job, i)).unwrap_or_else(|| { let (folder, name) = item.job.place(); folder.join(name) });
                return read_file(&path, at, buffer);
            }
            let result = match item.index {
                Some(index) => self.read_torrent(item, index, at, buffer),
                None => read_parts(&item.job, at, buffer),
            };
            if let Some(count) = result {
                return Ok(count);
            }
            item.job.play_from.store(at, Ordering::Relaxed);
            // The player stopped, or the download was removed.
            let mut one = [0u8; 1];
            player.set_nonblocking(true)?;
            let closed = matches!(player.peek(&mut one), Ok(0));
            player.set_nonblocking(false)?;
            if closed {
                return Err(gone("the player stopped"));
            }
            if forgotten(item.job.id) || start.elapsed() > Duration::from_secs(3600) || (item.job.epoch.load(Ordering::SeqCst) > 0 && !item.job.place().0.exists()) {
                return Err(gone("the download does not continue"));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn read_torrent(&mut self, item: &Item, index: usize, at: u64, buffer: &mut [u8]) -> Option<usize> {
        if self.torrent.is_none() {
            let reader = torrents::reader(&item.job, index)?;
            self.torrent = Some((0, reader));
        }
        let (position, reader) = self.torrent.as_mut()?;
        let result = torrents::runtime_handle().block_on(async {
            if *position != at {
                reader.seek(SeekFrom::Start(at)).await?;
            }
            // Not forever: the torrent can be finished, paused or removed meanwhile.
            match tokio::time::timeout(Duration::from_secs(2), reader.read(buffer)).await {
                Ok(result) => result.map(Some),
                Err(_) => Ok(None),
            }
        });
        match result {
            Ok(Some(count)) if count > 0 => {
                *position = at + count as u64;
                Some(count)
            }
            Ok(None) => {
                *position = u64::MAX;
                None
            }
            _ => {
                self.torrent = None;
                None
            }
        }
    }
}

fn read_file(path: &PathBuf, at: u64, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(at))?;
    match file.read(buffer)? {
        0 => Err(std::io::ErrorKind::UnexpectedEof.into()),
        count => Ok(count),
    }
}

/// From the parts of an unfinished download.
fn read_parts(job: &Job, at: u64, buffer: &mut [u8]) -> Option<usize> {
    let dir = job.work_dir();
    let manifest = download::Manifest::load(&dir)?;
    let index = manifest.segments.iter().position(|(start, end)| at >= *start && (at < *end || *end == 0))?;
    let offset = at - manifest.segments[index].0;
    let path = download::part_path(&dir, index);
    if download::size_of(&path) <= offset {
        return None;
    }
    read_file(&path, offset, buffer).ok()
}

/// Opens the address in a player: the one from Options, one that is installed, or the default app.
pub(crate) fn open(address: &str, player: &str) -> Result<(), String> {
    let start = |program: &str, args: &[&str]| std::process::Command::new(program).args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().is_ok();
    if !player.trim().is_empty() {
        #[cfg(target_os = "macos")]
        if player.trim().ends_with(".app") {
            return if start("/usr/bin/open", &["-a", player.trim(), address]) { Ok(()) } else { Err("the player did not start".into()) };
        }
        return if start(player.trim(), &[address]) { Ok(()) } else { Err(format!("\"{}\" did not start", player.trim())) };
    }
    #[cfg(windows)]
    for base in ["ProgramFiles", "ProgramFiles(x86)"] {
        for program in [r"VideoLAN\VLC\vlc.exe", r"MPC-HC\mpc-hc64.exe", r"mpv\mpv.exe"] {
            if let Some(path) = std::env::var_os(base).map(|b| PathBuf::from(b).join(program)).filter(|p| p.is_file()) {
                if start(&path.display().to_string(), &[address]) {
                    return Ok(());
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    for app in ["/Applications/IINA.app", "/Applications/VLC.app"] {
        if Path::new(app).exists() && start("/usr/bin/open", &["-a", app, address]) {
            return Ok(());
        }
    }
    #[cfg(target_os = "linux")]
    for program in ["/var/lib/flatpak/exports/bin/org.videolan.VLC", "/var/lib/flatpak/exports/bin/io.mpv.Mpv"] {
        if start(program, &[address]) {
            return Ok(());
        }
    }
    for program in ["mpv", "vlc", "haruna", "celluloid", "smplayer", "totem", "dragon"] {
        if start(program, &[address]) {
            return Ok(());
        }
    }
    // Opening a play list without a player can start any program, for example a text editor.
    if cfg!(all(unix, not(target_os = "macos"))) {
        return Err("no video player found. Install VLC or mpv".into());
    }
    // A play list opens in the default player; a web address would open the browser.
    // In the own folder and only readable by this user: the address in it is secret.
    let list = paths::data_file("play.m3u");
    download::write_atomic(&list, format!("#EXTM3U\n{address}\n").as_bytes()).map_err(|e| e.to_string())?;
    platform::open_path(&list);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(wanted(None, 10), Some((0, 9)));
        assert_eq!(wanted(Some("bytes=3-"), 10), Some((3, 9)));
        assert_eq!(wanted(Some("bytes=3-99"), 10), Some((3, 9)));
        assert_eq!(wanted(Some("bytes=-4"), 10), Some((6, 9)));
        assert_eq!((wanted(Some("bytes=10-"), 10), wanted(Some("bytes=5-2"), 10), wanted(Some("x"), 10), wanted(None, 0)), (None, None, None, None));
    }
}
