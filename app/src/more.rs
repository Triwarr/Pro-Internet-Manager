//! 0.7.0: settings and rules that are new in this version: folders per type of file or site, slow
//! mode, links on the clipboard, and getting videos in order.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64};

use chrono::{Local, Timelike};
use serde::{Deserialize, Serialize};

use super::*;

/// Bytes per second for uploading while slow mode is on; 0 = off.
pub(crate) static SLOW_UPLOAD: AtomicU64 = AtomicU64::new(0);
/// Slow mode as shown in the tray menu, and a click on it there.
pub(crate) static SLOW_NOW: AtomicBool = AtomicBool::new(false);
pub(crate) static SLOW_CLICKED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Rule {
    pub name: String,
    /// "mp4 mkv": endings of the file name. Empty = every file (of the sites).
    pub endings: String,
    /// "example.org music.example": only from these sites. Empty = all sites.
    pub sites: String,
    /// Inside the download folder, or a complete path.
    pub folder: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Slow {
    /// Switched on by hand (tray or Options).
    pub on: bool,
    /// KB per second.
    pub limit: u64,
    pub hours: bool,
    pub start: String,
    pub stop: String,
}

impl Default for Slow {
    fn default() -> Self {
        Self { on: false, limit: 500, hours: false, start: "09:00".into(), stop: "18:00".into() }
    }
}

/// `minute` of the day is between start and stop; the time can go past midnight.
pub(crate) fn within(start: &str, stop: &str, minute: u32) -> bool {
    match (parse_clock(start), parse_clock(stop)) {
        (Some(a), Some(b)) if a <= b => minute >= a && minute < b,
        (Some(a), Some(b)) => minute >= a || minute < b,
        _ => false,
    }
}

impl Slow {
    pub(crate) fn active(&self) -> bool {
        let now = Local::now();
        self.on || (self.hours && within(&self.start, &self.stop, now.hour() * 60 + now.minute()))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    /// Put files in folders by type.
    pub sort: bool,
    pub rules: Vec<Rule>,
    pub slow: Slow,
    pub clipboard: bool,
    /// Videos and music from front to back, so they can be played during the download.
    pub in_order: bool,
    /// Program that plays them; empty = find one.
    pub player: String,
    pub proxy: proxy::Settings,
}

impl Default for Settings {
    fn default() -> Self {
        let rule = |name: &str, endings: &str| Rule { name: name.into(), endings: endings.into(), sites: String::new(), folder: name.into() };
        Self {
            sort: false,
            rules: vec![
                rule("Videos", "mp4 mkv webm avi mov m4v ts flv wmv mpg"),
                rule("Music", "mp3 flac wav m4a ogg aac opus wma"),
                rule("Pictures", "jpg jpeg png gif webp bmp svg tif heic"),
                rule("Documents", "pdf doc docx odt txt rtf xls xlsx ods ppt pptx odp epub csv"),
                rule("Archives", "zip 7z rar gz tar xz bz2 zst tgz"),
                rule("Programs", "exe msi msix dmg pkg deb rpm appimage iso img apk jar"),
            ],
            slow: Slow::default(),
            clipboard: false,
            in_order: true,
            player: String::new(),
            proxy: proxy::Settings::default(),
        }
    }
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split([' ', ',', ';']).map(|w| w.trim().trim_start_matches(['.', '*']).to_lowercase()).filter(|w| !w.is_empty())
}

impl Settings {
    fn rule_for(&self, name: &str, url: &str) -> Option<&Rule> {
        let ending = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let host = reqwest::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_lowercase)).unwrap_or_default();
        let fits = |rule: &&Rule| {
            let site = |s: String| host == s || host.ends_with(&format!(".{s}"));
            (words(&rule.sites).next().is_none() || words(&rule.sites).any(site))
                && (words(&rule.endings).next().is_none() || words(&rule.endings).any(|e| e == ending))
                && !(rule.sites.trim().is_empty() && rule.endings.trim().is_empty())
                && !rule.folder.trim().is_empty()
        };
        // A rule for a site is more precise than one for a type.
        self.rules.iter().filter(fits).max_by_key(|r| (!r.sites.trim().is_empty(), !r.endings.trim().is_empty())).and_then(|best| {
            let rank = |r: &Rule| (!r.sites.trim().is_empty(), !r.endings.trim().is_empty());
            self.rules.iter().filter(fits).find(|r| rank(r) == rank(best))
        })
    }

    /// Where a new download goes.
    pub(crate) fn folder_for(&self, name: &str, url: &str, normal: &Path) -> PathBuf {
        match self.rule_for(name, url).filter(|_| self.sort) {
            Some(rule) => {
                let folder = Path::new(rule.folder.trim());
                // A complete path replaces the download folder; ".." never goes out of it.
                if folder.is_absolute() { folder.to_path_buf() } else { folder.components().filter(|c| matches!(c, std::path::Component::Normal(_))).fold(normal.to_path_buf(), |p, c| p.join(c)) }
            }
            None => normal.to_path_buf(),
        }
    }

    /// The largest file decides for a torrent.
    pub(crate) fn folder_for_torrent(&self, found: &torrents::Found, normal: &Path) -> PathBuf {
        let name = found.files.iter().max_by_key(|f| f.len).map_or(found.name.as_str(), |f| f.path.as_str());
        self.folder_for(name, "", normal)
    }

    /// Is a copied text a link to something to download?
    pub(crate) fn link_on_clipboard(&self, text: &str) -> Option<String> {
        let text = text.trim();
        if text.len() > 8000 || text.contains(char::is_whitespace) {
            return None;
        }
        if torrents::Source::of(text, Vec::new()).is_some_and(|s| !matches!(s, torrents::Source::File(_))) || is_ytdlp_url(text) || is_stream_url(text) && text.starts_with("http") {
            return Some(text.to_string());
        }
        let url = reqwest::Url::parse(text).ok().filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())?;
        let name = url.path().rsplit('/').next().unwrap_or_default().to_lowercase();
        let ending = Path::new(&name).extension()?.to_string_lossy().into_owned();
        let known = Settings::default();
        known.rules.iter().chain(&self.rules).any(|r| words(&r.endings).any(|e| e == ending)).then(|| text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders() {
        let mut s = Settings { sort: true, ..Default::default() };
        let base = Path::new("/dl");
        let to = |s: &Settings, name: &str, url: &str| s.folder_for(name, url, base);
        assert_eq!(to(&s, "a.MKV", "https://x.example/a.MKV"), base.join("Videos"));
        assert_eq!(to(&s, "a.unknown", "https://x.example/a"), base);
        s.rules.push(Rule { name: "Site".into(), endings: "".into(), sites: "example.org, other.net".into(), folder: "Work/Site".into() });
        s.rules.push(Rule { name: "Site music".into(), endings: ".mp3".into(), sites: "example.org".into(), folder: "/abs/music".into() });
        assert_eq!(to(&s, "a.mkv", "https://cdn.example.org/a.mkv"), base.join("Work/Site"));
        assert_eq!(to(&s, "a.mkv", "https://notexample.org/a.mkv"), base.join("Videos"));
        #[cfg(unix)]
        assert_eq!(to(&s, "a.mp3", "https://example.org/a.mp3"), Path::new("/abs/music"));
        s.rules.insert(0, Rule { name: "Out".into(), endings: "xyz".into(), sites: "".into(), folder: "../../etc".into() });
        assert_eq!(to(&s, "a.xyz", "https://x.example/"), base.join("etc"));
        s.sort = false;
        assert_eq!(to(&s, "a.mkv", "https://x.example/a.mkv"), base);
    }

    #[test]
    fn hours() {
        assert!(within("09:00", "18:00", 9 * 60) && !within("09:00", "18:00", 18 * 60));
        assert!(within("22:00", "06:00", 23 * 60) && within("22:00", "06:00", 60) && !within("22:00", "06:00", 12 * 60));
        assert!(!within("x", "18:00", 700));
    }

    #[test]
    fn clipboard() {
        let s = Settings::default();
        let link = |t: &str| s.link_on_clipboard(t).is_some();
        assert!(link(" https://a.example/x/file.zip?token=1\n") && link("magnet:?xt=urn:btih:00") && link("https://youtu.be/abc") && link("https://a.example/live.m3u8"));
        assert!(!link("https://a.example/page.html") && !link("https://a.example/") && !link("see https://a.example/x.zip now") && !link("x.zip") && !link("file:///x.zip"));
    }
}
