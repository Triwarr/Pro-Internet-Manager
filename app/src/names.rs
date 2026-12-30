//! 0.8.0: the real name of a download. The address often has none (`download.php?id=1`), so the
//! name comes from the server (`Content-Disposition`), from the address after a redirect or from the
//! type of the file. YouTube videos get their title, streams the title of the page.

use reqwest::header::{self, HeaderMap};

use crate::download::{filename_from_url, percent_decode, safe_name};

/// What a server says about the name.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Hints {
    disposition: Option<String>,
    mime: String,
    url: String,
}

impl Hints {
    pub(crate) fn of(headers: &HeaderMap, url: &str) -> Self {
        let raw = headers.get(header::CONTENT_DISPOSITION).map(|v| text(v.as_bytes()));
        let mime = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        Self { disposition: raw.as_deref().and_then(disposition), mime, url: url.to_string() }
    }

    pub(crate) fn has_name(&self) -> bool {
        self.disposition.is_some()
    }

    /// The best name for a download from `asked`; None: the name in that address is good.
    pub(crate) fn name(&self, asked: &str) -> Option<String> {
        if let Some(name) = &self.disposition {
            return Some(with_ending(safe_name(name), &self.mime));
        }
        let own = filename_from_url(asked);
        if !weak(&own) {
            return None;
        }
        let moved = filename_from_url(&self.url);
        if !weak(&moved) {
            return Some(moved);
        }
        let name = with_ending(own.clone(), &self.mime);
        (name != own).then_some(name)
    }
}

/// UTF-8 when it is that, otherwise Latin-1: servers send both.
fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| bytes.iter().map(|b| *b as char).collect())
}

/// The file name in `attachment; filename="a.zip"; filename*=UTF-8''a%20b.zip`.
fn disposition(value: &str) -> Option<String> {
    let (mut plain, mut extended) = (None, None);
    let mut rest = value;
    while let Some(at) = rest.find(';') {
        rest = rest[at + 1..].trim_start();
        let Some((key, after)) = rest.split_once('=') else { break };
        let key = key.trim().to_ascii_lowercase();
        let after = after.trim_start();
        let found = if let Some(quoted) = after.strip_prefix('"') {
            let (mut out, mut end, mut escaped) = (String::new(), quoted.len(), false);
            for (i, c) in quoted.char_indices() {
                match c {
                    // `\"` and `\\`; a loose \ is part of a Windows path.
                    '\\' if !escaped && quoted[i + 1..].starts_with(['"', '\\']) => escaped = true,
                    '"' if !escaped => {
                        end = i + 1;
                        break;
                    }
                    c => {
                        out.push(c);
                        escaped = false;
                    }
                }
            }
            rest = &quoted[end..];
            out
        } else {
            let end = after.find(';').unwrap_or(after.len());
            rest = &after[end..];
            after[..end].trim().to_string()
        };
        match key.as_str() {
            "filename" => plain = Some(if found.contains('%') { percent_decode(&found) } else { found }),
            "filename*" => {
                let mut parts = found.splitn(3, '\'');
                if let (Some(set), Some(_), Some(name)) = (parts.next(), parts.next(), parts.next()) {
                    extended = Some(if set.eq_ignore_ascii_case("iso-8859-1") { text(&bytes_of(name)) } else { percent_decode(name) });
                }
            }
            _ => {}
        }
    }
    // Only the last part of a path, and never an empty name.
    let clean = |name: String| name.rsplit(['/', '\\']).next().map(|n| n.trim_matches([' ', '.']).to_string()).filter(|n| !n.is_empty());
    extended.and_then(clean).or(plain.and_then(clean))
}

fn bytes_of(name: &str) -> Vec<u8> {
    let bytes = name.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%').then(|| name.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    out
}

fn ending(name: &str) -> &str {
    name.rsplit_once('.').filter(|(stem, e)| !stem.is_empty() && (1..=12).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric()) && !e.bytes().all(|b| b.is_ascii_digit())).map_or("", |(_, e)| e)
}

/// No ending, or that of a page that sends the file.
pub(crate) fn weak(name: &str) -> bool {
    let e = ending(name).to_ascii_lowercase();
    ["", "php", "php3", "php5", "phtml", "asp", "aspx", "ashx", "jsp", "jspx", "cgi", "pl", "do", "action", "cfm", "dll"].contains(&e.as_str())
}

/// Adds the ending for the type when the name has none (or that of a page).
fn with_ending(name: String, mime: &str) -> String {
    if !weak(&name) {
        return name;
    }
    let Some(e) = by_type(mime) else { return name };
    let old = ending(&name).len();
    let stem = if old > 0 { &name[..name.len() - old - 1] } else { name.as_str() };
    safe_name(&format!("{stem}.{e}"))
}

fn by_type(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "application/zip" | "application/x-zip-compressed" => "zip",
        "application/x-7z-compressed" => "7z",
        "application/vnd.rar" | "application/x-rar-compressed" | "application/x-rar" => "rar",
        "application/gzip" | "application/x-gzip" => "gz",
        "application/x-tar" => "tar",
        "application/x-xz" => "xz",
        "application/x-bzip2" => "bz2",
        "application/zstd" => "zst",
        "application/x-iso9660-image" => "iso",
        "application/pdf" => "pdf",
        "application/epub+zip" => "epub",
        "application/msword" => "doc",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/vnd.ms-excel" => "xls",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => "pptx",
        "application/vnd.oasis.opendocument.text" => "odt",
        "application/vnd.oasis.opendocument.spreadsheet" => "ods",
        "application/vnd.android.package-archive" => "apk",
        "application/x-msdownload" | "application/vnd.microsoft.portable-executable" => "exe",
        "application/x-msi" => "msi",
        "application/x-apple-diskimage" => "dmg",
        "application/vnd.debian.binary-package" => "deb",
        "application/x-rpm" => "rpm",
        "application/x-bittorrent" => "torrent",
        "application/json" => "json",
        "text/csv" => "csv",
        "text/html" => "html",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "video/quicktime" => "mov",
        "video/x-msvideo" => "avi",
        "audio/mpeg" => "mp3",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/ogg" => "ogg",
        "audio/wav" | "audio/x-wav" => "wav",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/svg+xml" => "svg",
        _ => return None,
    })
}

/// Name for a video with this title.
pub(crate) fn video(title: &str) -> Option<String> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty() && title != "NA").then(|| safe_name(&format!("{title}.mp4")))
}

/// Does the address of a stream say nothing, such as `index.m3u8`?
pub(crate) fn weak_stream(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").to_ascii_lowercase();
    let word = stem.trim_end_matches(|c: char| c.is_ascii_digit() || "-_".contains(c));
    ["", "index", "master", "playlist", "manifest", "main", "video", "stream", "chunklist", "prog_index", "hls", "dash", "media", "live", "output", "out", "default", "download"].contains(&word)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hints(disposition: Option<&[u8]>, mime: &str, url: &str) -> Hints {
        let mut headers = HeaderMap::new();
        if let Some(value) = disposition {
            headers.insert(header::CONTENT_DISPOSITION, header::HeaderValue::from_bytes(value).unwrap());
        }
        headers.insert(header::CONTENT_TYPE, mime.parse().unwrap());
        Hints::of(&headers, url)
    }

    #[test]
    fn from_the_server() {
        let asked = "https://example.org/download.php?id=1";
        for (value, name) in [
            (&b"attachment; filename=\"Report 2026.pdf\""[..], "Report 2026.pdf"),
            (b"attachment; filename=report.pdf", "report.pdf"),
            (b"attachment;filename=report.pdf;size=12", "report.pdf"),
            (b"attachment; filename=\"plain.pdf\"; filename*=UTF-8''caf%C3%A9%20%E2%82%AC.pdf", "caf\u{e9} \u{20ac}.pdf"),
            (b"attachment; filename*=iso-8859-1'nl'caf%E9.pdf", "caf\u{e9}.pdf"),
            (b"attachment; filename=\"caf\xe9.pdf\"", "caf\u{e9}.pdf"),
            (b"attachment; filename=\"caf\xc3\xa9.pdf\"", "caf\u{e9}.pdf"),
            (b"attachment; filename=\"a; b \\\"c\\\".pdf\"", "a; b _c_.pdf"),
            (b"ATTACHMENT; FILENAME=\"my%20file.pdf\"", "my file.pdf"),
            (b"attachment; filename=\"../../.bashrc.pdf\"", "bashrc.pdf"),
            (b"attachment; filename=\"C:\\temp\\x.pdf\"", "x.pdf"),
            (b"attachment; filename=\"con.pdf\"", "_con.pdf"),
            (b"attachment; filename=\"never closed.pdf", "never closed.pdf"),
        ] {
            assert_eq!(hints(Some(value), "application/pdf", asked).name(asked).as_deref(), Some(name));
        }
        for nothing in [&b"attachment"[..], b"inline", b"attachment; filename=\"\"", b"attachment; filename=\"..\"", b"attachment; filename*=x", b";;;=", b"attachment; filename"] {
            assert_eq!(hints(Some(nothing), "x/y", asked).name(asked), None, "{nothing:?}");
        }
    }

    #[test]
    fn without_a_name() {
        let php = "https://example.org/download.php?id=1";
        assert_eq!(hints(None, "application/zip", php).name(php).unwrap(), "download.zip");
        assert_eq!(hints(None, "application/zip; x=1", "https://cdn.example.org/files/tool-1.2.tar.gz?sig=1").name(php).unwrap(), "tool-1.2.tar.gz");
        assert_eq!(hints(None, "application/octet-stream", php).name(php), None);
        let get = "https://example.org/get/v1.2";
        assert_eq!(hints(None, "video/mp4", get).name(get).unwrap(), "v1.2.mp4");
        assert_eq!(hints(Some(b"attachment; filename=\"data\""), "text/csv", get).name(get).unwrap(), "data.csv");
        // A good name in the address stays, whatever the type says.
        let good = "https://example.org/setup.exe";
        assert_eq!(hints(None, "text/html", good).name(good), None);
    }

    #[test]
    fn titles() {
        assert_eq!(video(" What?  A \"day\": part 1/2\n").unwrap(), "What_ A _day__ part 1_2.mp4");
        assert_eq!(video("Vol. 2").unwrap(), "Vol. 2.mp4");
        assert!(video("NA").is_none() && video(" ").is_none());
        assert!(video(&"\u{65e5}".repeat(300)).unwrap().len() <= 255);
        assert!(weak_stream("index.m3u8") && weak_stream("chunklist_12.m3u8") && weak_stream("master.mp4") && !weak_stream("trailer.m3u8"));
    }
}
