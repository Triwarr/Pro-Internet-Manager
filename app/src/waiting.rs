//! 0.7.0: torrents that a feed or a phone asked for. They are added without a window, but first the
//! list of files has to arrive, which can take long or fail. Until the torrent is in the list the
//! link is kept here (also after a restart), is shown, and is tried again.

use std::time::{Duration, Instant};

use super::*;

const FILE: &str = "waiting.json";
/// Looked for at the same time; the others wait their turn.
const AT_ONCE: usize = 8;
/// So links cannot pile up without end.
const MOST: usize = 500;

#[derive(Default)]
pub(crate) struct Entry {
    pub link: String,
    /// What the user sees.
    pub name: String,
    /// Set while it is looked for; setting it to true stops the search.
    pub busy: Option<Arc<AtomicBool>>,
    pub error: Option<String>,
    tries: u32,
    next: Option<Instant>,
}

impl Entry {
    fn new(link: &str) -> Self {
        Self { link: link.into(), name: name_of(link), ..Default::default() }
    }

    /// The text behind the name.
    pub(crate) fn state(&self) -> String {
        match (&self.error, &self.busy, self.next) {
            (_, Some(_), _) => "Looking for the torrent\u{2026}".into(),
            (Some(error), None, Some(next)) => {
                let minutes = next.saturating_duration_since(Instant::now()).as_secs().div_ceil(60).max(1);
                format!("Not added yet: {}. Next try in {minutes} min.", error.trim_end_matches('.'))
            }
            _ => "Waiting its turn".into(),
        }
    }

    fn failed(&mut self, error: String) {
        self.busy = None;
        self.error = Some(error);
        self.tries += 1;
        self.next = Some(Instant::now() + pause(self.tries));
    }
}

/// 1, 5, 15 and then every 60 minutes.
fn pause(tries: u32) -> Duration {
    Duration::from_secs(60 * match tries {
        0 | 1 => 1,
        2 => 5,
        3 => 15,
        _ => 60,
    })
}

/// The name in a magnet link, or else the last part of the address. Never the query: it can hold a
/// personal key.
fn name_of(link: &str) -> String {
    let url = reqwest::Url::parse(link).ok();
    let name = url.as_ref().and_then(|u| {
        if u.scheme() == "magnet" {
            let part = |key: &str| u.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned());
            part("dn").or_else(|| part("xt").map(|x| format!("magnet {}", x.rsplit(':').next().unwrap_or("").chars().take(12).collect::<String>())))
        } else {
            u.path_segments().and_then(|mut p| p.next_back()).filter(|p| p.to_ascii_lowercase().ends_with(".torrent")).map(str::to_string).or_else(|| u.host_str().map(|h| format!("torrent from {h}")))
        }
    });
    name.unwrap_or_else(|| "torrent".into()).chars().take(120).collect()
}

type Answer = (String, Result<torrents::Found, String>);

pub(crate) struct Waiting {
    pub list: Vec<Entry>,
    pub saving: queue::Saving,
    changes: u64,
    answers: (Sender<Answer>, Receiver<Answer>),
}

impl Default for Waiting {
    fn default() -> Self {
        Self { list: Vec::new(), saving: Default::default(), changes: 0, answers: mpsc::channel() }
    }
}

impl App {
    pub(crate) fn load_waiting(&mut self) {
        if let Ok(text) = fs::read_to_string(paths::data_file(FILE)) {
            match serde_json::from_str::<Vec<String>>(&text) {
                Ok(links) => self.waiting.list = links.iter().map(|l| Entry::new(l)).collect(),
                Err(error) => pimlog::error(format!("The list of waiting torrents could not be read: {error}")),
            }
        }
    }

    fn save_waiting(&mut self) {
        self.waiting.changes += 1;
        self.save_lists(false);
    }

    /// 0.8.1: the waiting torrents and the feeds, when they changed. Called often, so a list that
    /// could not be saved is tried again.
    pub(crate) fn save_lists(&mut self, last: bool) {
        if autostart::is_demo() {
            return;
        }
        let Waiting { list, saving, changes, .. } = &mut self.waiting;
        saving.step(*changes, last, "The list of waiting torrents", || {
            let links: Vec<&str> = list.iter().map(|e| e.link.as_str()).collect();
            download::write_atomic(&paths::data_file(FILE), &serde_json::to_vec_pretty(&links)?)
        });
        self.feeds.save(last);
    }

    /// With all files and in the normal folder, without a window. For feeds and the phone.
    /// False: too many are waiting.
    pub(crate) fn add_torrent_quietly(&mut self, link: &str) -> bool {
        if self.waiting.list.iter().any(|e| e.link == link) {
            return true;
        }
        if self.waiting.list.len() >= MOST {
            pimlog::warn("Torrent not added: too many are waiting already");
            return false;
        }
        self.waiting.list.push(Entry::new(link));
        self.save_waiting();
        self.waiting_step();
        true
    }

    /// How many more can wait.
    pub(crate) fn waiting_room(&self) -> usize {
        MOST.saturating_sub(self.waiting.list.len())
    }

    pub(crate) fn forget_waiting(&mut self, index: usize) {
        if index < self.waiting.list.len() {
            if let Some(stop) = self.waiting.list.remove(index).busy {
                stop.store(true, Ordering::SeqCst);
            }
            self.save_waiting();
        }
    }

    pub(crate) fn try_waiting_now(&mut self, index: usize) {
        if let Some(entry) = self.waiting.list.get_mut(index) {
            entry.next = None;
            entry.error = None;
        }
        self.waiting_step();
    }

    /// Called often: starts what is due and takes the answers.
    pub(crate) fn waiting_step(&mut self) {
        if autostart::is_demo() {
            return;
        }
        let mut changed = false;
        while let Ok((link, result)) = self.waiting.answers.1.try_recv() {
            // Removed by the user in the meantime.
            let Some(index) = self.waiting.list.iter().position(|e| e.link == link) else { continue };
            let result = result.and_then(|found| self.add_found(&found));
            match result {
                Ok(()) => {
                    self.waiting.list.remove(index);
                    changed = true;
                }
                Err(error) => {
                    let entry = &mut self.waiting.list[index];
                    pimlog::warn(format!("Torrent not added yet: {}: {error}", entry.name));
                    entry.failed(short_reason(&error));
                }
            }
        }
        let mut busy = self.waiting.list.iter().filter(|e| e.busy.is_some()).count();
        for entry in &mut self.waiting.list {
            if busy >= AT_ONCE {
                break;
            }
            if entry.busy.is_some() || entry.next.is_some_and(|t| t > Instant::now()) {
                continue;
            }
            busy += 1;
            let stop = Arc::new(AtomicBool::new(false));
            entry.busy = Some(stop.clone());
            // Many links in feeds do not end with ".torrent".
            let source = torrents::Source::of(&entry.link, Vec::new()).unwrap_or_else(|| torrents::Source::Link(entry.link.clone(), Vec::new()));
            let (link, done) = (entry.link.clone(), self.waiting.answers.0.clone());
            thread::spawn(move || {
                let result = torrents::inspect_for(&source, &stop, Duration::from_secs(3600));
                let _ = done.send((link, result));
            });
        }
        if changed {
            self.save_waiting();
        }
    }

    fn add_found(&mut self, found: &torrents::Found) -> Result<(), String> {
        if self.jobs.iter().any(|j| j.torrent.as_ref().is_some_and(|t| t.hash == found.hash)) {
            return Ok(());
        }
        let folder = self.more.folder_for_torrent(found, &self.folder);
        let _ = if self.folder.is_dir() { fs::create_dir_all(&folder) } else { Ok(()) };
        let all = (0..found.files.len()).filter(|i| !found.files[*i].padding).collect();
        let job = torrents::new_job(found, all, &folder).map_err(|e| format!("the folder cannot be used: {e}"))?;
        pimlog::info(format!("Torrent added by itself: '{}' in {}", job.name, folder.display()));
        self.status = format!("Torrent added: {}", job.name);
        self.jobs.push(job);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_pauses() {
        assert_eq!(name_of("magnet:?xt=urn:btih:1111111111111111&dn=Some+Linux"), "Some Linux");
        assert_eq!(name_of("magnet:?xt=urn:btih:abcdefabcdefabcdef"), "magnet abcdefabcdef");
        assert_eq!(name_of("https://a.example/x/one.torrent?passkey=secret"), "one.torrent");
        assert_eq!(name_of("https://a.example/dl?id=1&key=secret"), "torrent from a.example");
        assert_eq!((pause(1), pause(2), pause(9)), (Duration::from_secs(60), Duration::from_secs(300), Duration::from_secs(3600)));
        let mut entry = Entry::new("magnet:?xt=urn:btih:1");
        entry.failed("nobody answered.".into());
        assert_eq!(entry.state(), "Not added yet: nobody answered. Next try in 1 min.");
    }
}
