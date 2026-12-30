//! 0.7.0: RSS and Atom feeds with torrents. The app looks at every feed once in a while. What is
//! new and fits the words of the user can be added by itself; what was already in the feed when it
//! was added never is.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::*;

const FILE: &str = "feeds.json";
const EVERY: Duration = Duration::from_secs(30 * 60);
const MAX_SIZE: u64 = 10 * 1024 * 1024;
/// So a feed that goes wrong cannot fill the disk.
const MOST_AT_ONCE: usize = 25;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Item {
    pub title: String,
    pub link: String,
    id: u64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Feed {
    pub name: String,
    pub url: String,
    /// Every word must be in the title; `|` between words means "or".
    pub include: String,
    /// None of these words may be in the title.
    pub exclude: String,
    pub auto: bool,
    /// Items that were there before.
    seen: Vec<u64>,
    started: bool,
    #[serde(skip)]
    pub items: Vec<Item>,
    #[serde(skip)]
    pub error: Option<String>,
    #[serde(skip)]
    pub checked: Option<Instant>,
    #[serde(skip)]
    pub busy: bool,
}

type Answer = (String, Result<(String, Vec<Item>), String>);

pub(crate) struct Feeds {
    pub list: Vec<Feed>,
    pub open: bool,
    pub url: String,
    pub selected: usize,
    answers: (Sender<Answer>, Receiver<Answer>),
    /// Torrents that are added without a window.
    added: (Sender<Result<torrents::Found, String>>, Receiver<Result<torrents::Found, String>>),
}

impl Default for Feeds {
    fn default() -> Self {
        Self { list: Vec::new(), open: false, url: String::new(), selected: 0, answers: mpsc::channel(), added: mpsc::channel() }
    }
}

fn number(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Does a title fit the words of the user?
pub(crate) fn fits(title: &str, include: &str, exclude: &str) -> bool {
    let title = title.to_lowercase();
    let has = |word: &str| word.split('|').any(|w| !w.is_empty() && title.contains(w));
    // "a | b" is the same as "a|b".
    let tidy = |text: &str| text.to_lowercase().split('|').map(str::trim).collect::<Vec<_>>().join("|");
    tidy(include).split_whitespace().all(has) && !tidy(exclude).split_whitespace().any(has)
}

/// Name of the feed and its torrents.
pub(crate) fn parse(text: &str) -> Result<(String, Vec<Item>), String> {
    // Entities cannot be used to make a small feed huge: the reader stops at a limit.
    let options = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: 300_000, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(text.trim_start_matches('\u{feff}').trim_start(), options).map_err(|e| format!("this is not a feed ({e})"))?;
    let is = |node: &roxmltree::Node, name: &str| node.is_element() && node.tag_name().name().eq_ignore_ascii_case(name);
    let root = doc.root_element();
    if !["rss", "rdf", "feed"].iter().any(|n| is(&root, n)) {
        return Err("this is not a feed".into());
    }
    let text_of = |node: roxmltree::Node, name: &str| node.children().find(|c| is(c, name)).and_then(|c| c.text()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let channel = root.children().find(|c| is(c, "channel")).unwrap_or(root);
    let name = text_of(channel, "title").unwrap_or_default();
    let mut items = Vec::new();
    for node in doc.descendants().filter(|n| is(n, "item") || is(n, "entry")) {
        // The magnet link, a file that is attached, or the link of the item.
        let magnet = node.descendants().filter(|n| n.is_element()).flat_map(|n| n.text().into_iter().chain(n.attributes().filter(|a| matches!(a.name(), "url" | "href" | "value")).map(|a| a.value()))).map(str::trim).find(|t| t.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("magnet:?")));
        let attached = || {
            let mut files = node.children().filter(|c| is(c, "enclosure") || (is(c, "link") && c.attribute("rel") == Some("enclosure"))).filter_map(|c| {
                let link = c.attribute("url").or_else(|| c.attribute("href"))?.trim();
                let torrent = c.attribute("type").is_some_and(|t| t.contains("bittorrent")) || is_torrent_link(link);
                torrent.then_some(link)
            });
            files.next()
        };
        let link = || {
            let mut links = node.children().filter(|c| is(c, "link")).filter_map(|c| c.attribute("href").or_else(|| c.text())).map(str::trim);
            links.find(|l| is_torrent_link(l))
        };
        let Some(link) = magnet.or_else(attached).or_else(link).filter(|l| l.len() < 8000 && !l.contains(char::is_whitespace)) else { continue };
        if !(link.starts_with("http://") || link.starts_with("https://") || link.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("magnet:?"))) {
            continue;
        }
        let title = text_of(node, "title").unwrap_or_else(|| "(no title)".into());
        let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
        let id = number(&text_of(node, "guid").or_else(|| text_of(node, "id")).unwrap_or_else(|| link.to_string()));
        if !items.iter().any(|i: &Item| i.id == id) {
            items.push(Item { title, link: link.to_string(), id });
        }
    }
    Ok((name, items))
}

fn is_torrent_link(link: &str) -> bool {
    let lower = link.to_ascii_lowercase();
    lower.starts_with("magnet:?") || lower.split(['?', '#']).next().is_some_and(|p| p.ends_with(".torrent"))
}

fn fetch(url: &str) -> Result<(String, Vec<Item>), String> {
    let response = client()?.get(url).timeout(Duration::from_secs(60)).header("Accept", "application/rss+xml, application/atom+xml, application/xml, text/xml, */*").send().map_err(|e| e.without_url().to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let mut body = Vec::new();
    response.take(MAX_SIZE + 1).read_to_end(&mut body).map_err(|e| e.to_string())?;
    if body.len() as u64 > MAX_SIZE {
        return Err("the feed is too large".into());
    }
    parse(&String::from_utf8_lossy(&body))
}

impl Feed {
    /// The items that must be added now; remembers what was seen.
    fn take_new(&mut self, items: Vec<Item>) -> Vec<Item> {
        let first = !std::mem::replace(&mut self.started, true);
        let mut new = Vec::new();
        for item in &items {
            if !self.seen.contains(&item.id) {
                self.seen.push(item.id);
                if !first && self.auto && fits(&item.title, &self.include, &self.exclude) {
                    new.push(item.clone());
                }
            }
        }
        // Everything that is still in the feed stays known.
        let extra = self.seen.len().saturating_sub(5000.max(items.len() * 2));
        self.seen.drain(..extra);
        self.items = items;
        new.truncate(MOST_AT_ONCE);
        new
    }
}

impl Feeds {
    /// Preview.
    pub(crate) fn demo(&mut self) {
        let item = |n: u64, title: &str| Item { title: title.into(), link: format!("magnet:?xt=urn:btih:{n}"), id: n };
        self.open = true;
        self.list = vec![
            Feed {
                name: "Linux releases".into(),
                url: "https://example.org/linux.xml".into(),
                include: "amd64|x86_64".into(),
                exclude: "beta".into(),
                auto: true,
                items: vec![item(1, "ubuntu-26.10-desktop-amd64.iso"), item(2, "debian-13.3.0-amd64-netinst.iso"), item(3, "debian-13.3.0-arm64-netinst.iso"), item(4, "archlinux-2026.12.01-x86_64.iso"), item(5, "fedora-44-beta-x86_64.iso")],
                checked: Some(Instant::now()),
                ..Default::default()
            },
            Feed { name: "Free films".into(), url: "https://example.org/films.xml".into(), ..Default::default() },
        ];
    }
}

impl App {
    pub(crate) fn load_feeds(&mut self) {
        if let Ok(text) = fs::read_to_string(paths::data_file(FILE)) {
            match serde_json::from_str(&text) {
                Ok(list) => self.feeds.list = list,
                Err(error) => pimlog::error(format!("The list of feeds could not be read: {error}")),
            }
        }
    }

    pub(crate) fn save_feeds(&self) {
        if autostart::is_demo() {
            return;
        }
        // Addresses of feeds can hold a personal key: only this user can read the file.
        if let Ok(text) = serde_json::to_vec_pretty(&self.feeds.list) {
            if let Err(error) = download::write_atomic(&paths::data_file(FILE), &text) {
                pimlog::error(format!("The list of feeds could not be saved: {error}"));
            }
        }
    }

    pub(crate) fn add_feed(&mut self, url: &str) -> bool {
        let url = url.trim();
        if !(url.starts_with("http://") || url.starts_with("https://")) || self.feeds.list.iter().any(|f| f.url == url) {
            return false;
        }
        self.feeds.list.push(Feed { name: reqwest::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default(), url: url.into(), ..Default::default() });
        self.feeds.selected = self.feeds.list.len() - 1;
        self.save_feeds();
        true
    }

    /// Called often: looks at the feeds when it is time, and handles the answers.
    pub(crate) fn feeds_step(&mut self) {
        if autostart::is_demo() {
            return;
        }
        for feed in &mut self.feeds.list {
            if !feed.busy && feed.checked.is_none_or(|t| t.elapsed() > EVERY) {
                feed.busy = true;
                let (url, answers) = (feed.url.clone(), self.feeds.answers.0.clone());
                thread::spawn(move || {
                    let result = fetch(&url);
                    let _ = answers.send((url, result));
                });
            }
        }
        while let Ok((url, result)) = self.feeds.answers.1.try_recv() {
            let Some(feed) = self.feeds.list.iter_mut().find(|f| f.url == url) else { continue };
            feed.busy = false;
            feed.checked = Some(Instant::now());
            match result {
                Ok((name, items)) => {
                    feed.error = None;
                    if !name.is_empty() {
                        feed.name = name.chars().take(80).collect();
                    }
                    let new = feed.take_new(items);
                    if !new.is_empty() {
                        pimlog::info(format!("Feed {}: {} new torrent(s)", feed.name, new.len()));
                    }
                    self.save_feeds();
                    for item in new {
                        self.add_torrent_quietly(&item.link);
                    }
                }
                Err(error) => {
                    pimlog::warn(format!("Feed {}: {error}", feed.name));
                    feed.error = Some(error);
                }
            }
        }
        while let Ok(result) = self.feeds.added.1.try_recv() {
            match result {
                Ok(found) => self.add_found(&found),
                Err(error) => self.status = format!("A torrent could not be added: {}", short_reason(&error)),
            }
        }
    }

    /// With all files and in the normal folder, without a window. For feeds and the phone.
    pub(crate) fn add_torrent_quietly(&mut self, link: &str) {
        // Many links in feeds do not end with ".torrent".
        let source = torrents::Source::of(link, Vec::new()).unwrap_or_else(|| torrents::Source::Link(link.into(), Vec::new()));
        let done = self.feeds.added.0.clone();
        thread::spawn(move || {
            let give_up = Arc::new(AtomicBool::new(false));
            let result = torrents::inspect_for(&source, &give_up, Duration::from_secs(3600));
            if let Err(error) = &result {
                pimlog::warn(format!("Torrent not added: {}: {error}", source.label()));
            }
            let _ = done.send(result);
        });
    }

    fn add_found(&mut self, found: &torrents::Found) {
        if self.jobs.iter().any(|j| j.torrent.as_ref().is_some_and(|t| t.hash == found.hash)) {
            return;
        }
        let folder = self.more.folder_for_torrent(found, &self.folder);
        let _ = if self.folder.is_dir() { fs::create_dir_all(&folder) } else { Ok(()) };
        let all = (0..found.files.len()).filter(|i| !found.files[*i].padding).collect();
        match torrents::new_job(found, all, &folder) {
            Ok(job) => {
                pimlog::info(format!("Torrent added by itself: '{}' in {}", job.name, folder.display()));
                self.status = format!("Torrent added: {}", job.name);
                self.jobs.push(job);
            }
            Err(error) => {
                self.status = format!("The folder cannot be used: {}", short_reason(&error.to_string()));
                pimlog::error(format!("Torrent not added, {}: {error}", folder.display()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert!(fits("Some.Linux.ISO.x64", "linux x64", "") && fits("Some Linux", "", "arm"));
        assert!(fits("Fedora 41", "debian | fedora", "") && fits("Debian 13", "debian|fedora 13", ""));
        assert!(!fits("Debian 12", "debian|fedora 13", "") && !fits("Linux ARM", "linux", "beta arm"));
    }

    #[test]
    fn feeds() {
        let rss = r#"<?xml version="1.0"?><rss version="2.0" xmlns:torrent="http://xmlns.ezrss.it/0.1/"><channel><title>My feed</title><link>https://a.example/</link>
          <item><title>One &amp; only</title><guid>1</guid><link>https://a.example/page/1</link><enclosure url="https://a.example/dl?id=1" type="application/x-bittorrent" length="5"/></item>
          <item><title>Two</title><guid>2</guid><link>https://a.example/2.torrent</link></item>
          <item><title>Three</title><link>https://a.example/3</link><torrent:magnetURI><![CDATA[magnet:?xt=urn:btih:33&dn=x]]></torrent:magnetURI></item>
          <item><title>Only a page</title><link>https://a.example/4</link></item>
          <item><title>Bad</title><enclosure url="file:///etc/passwd" type="application/x-bittorrent"/></item>
          <item><title>Same</title><guid>2</guid><link>https://a.example/2.torrent</link></item></channel></rss>"#;
        let (name, items) = parse(rss).unwrap();
        assert_eq!(name, "My feed");
        let short: Vec<_> = items.iter().map(|i| (i.title.as_str(), i.link.as_str())).collect();
        assert_eq!(short, [("One & only", "https://a.example/dl?id=1"), ("Two", "https://a.example/2.torrent"), ("Three", "magnet:?xt=urn:btih:33&dn=x")]);
        let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Atom</title><entry><title>A</title><id>x</id><link href="https://a.example/p"/><link rel="enclosure" type="application/x-bittorrent" href="https://a.example/t"/></entry></feed>"#;
        assert_eq!(parse(atom).unwrap().1[0].link, "https://a.example/t");
        assert!(parse("<html><body/></html>").is_err() && parse("no").is_err());
        let bomb = format!("<!DOCTYPE r [<!ENTITY a \"{}\">{}]><rss><channel><title>&z9;</title></channel></rss>", "x".repeat(50), (0..10).map(|i| format!("<!ENTITY z{i} \"{}\">", if i == 0 { "&a;".repeat(10) } else { format!("&z{};", i - 1).repeat(10) })).collect::<String>());
        assert!(parse(&bomb).is_err());
    }

    #[test]
    fn only_new_items() {
        let item = |n: u64, title: &str| Item { title: title.into(), link: format!("magnet:?{n}"), id: n };
        let mut feed = Feed { auto: true, include: "linux".into(), ..Default::default() };
        assert!(feed.take_new(vec![item(1, "linux 1")]).is_empty());
        assert_eq!(feed.take_new(vec![item(3, "other"), item(2, "Linux 2"), item(1, "linux 1")]), [item(2, "Linux 2")]);
        // Also after a restart, and nothing twice.
        let mut feed: Feed = serde_json::from_str(&serde_json::to_string(&feed).unwrap()).unwrap();
        assert!(feed.take_new(vec![item(2, "Linux 2"), item(1, "linux 1")]).is_empty());
        feed.auto = false;
        assert!(feed.take_new(vec![item(9, "linux 9")]).is_empty());
        feed.auto = true;
        assert!(feed.take_new(vec![item(9, "linux 9")]).is_empty(), "switching it on adds nothing old");
        assert_eq!(feed.take_new((100..200).map(|n| item(n, "linux")).collect()).len(), MOST_AT_ONCE);
    }
}
