//! 0.5.0: "Refresh download address". A signed link can expire while a download is paused or
//! has failed (HTTP 401, 403 or 410). The app opens the page the download came from, waits for
//! the new link from the browser extension (or a pasted one), checks that it is the same file
//! and continues with the part that is already on disk.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use egui::{RichText, vec2};

use super::*;
use crate::download::Link;
use crate::theme::*;

/// True while a new link is awaited. /ping reports it, so the extension hands over the next
/// browser download even when "take over downloads" is off.
pub(crate) static WAITING: AtomicBool = AtomicBool::new(false);

pub(crate) struct Refresh {
    id: u64,
    page: Option<String>,
    paste: String,
    note: Option<(bool, String)>,
    checking: usize,
}

struct Checked {
    id: u64,
    request: Incoming,
    pasted: bool,
    outcome: Link,
}

pub(crate) struct Results {
    tx: Sender<Checked>,
    rx: Receiver<Checked>,
}

impl Default for Results {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx }
    }
}

/// The same website: scheme, host and port. A cookie of a secure page must not go out over http.
pub(crate) fn same_origin(a: &str, b: &str) -> bool {
    let origin = |url: &str| reqwest::Url::parse(url).ok().filter(|u| u.host_str().is_some()).map(|u| u.origin());
    origin(a).is_some_and(|a| origin(b) == Some(a))
}

pub(crate) fn is_login(header: &str) -> bool {
    ["cookie", "authorization", "proxy-authorization"].iter().any(|n| header.eq_ignore_ascii_case(n))
}

/// The page a download was started from (the Referer that the extension sends).
fn source_page(job: &Job) -> Option<String> {
    let (_, page) = job.headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("referer"))?;
    ((page.starts_with("http://") || page.starts_with("https://")) && *page != job.url).then(|| page.clone())
}

impl App {
    /// Starts waiting for a new link and opens the page the download came from.
    pub(crate) fn begin_refresh(&mut self, id: u64) {
        let Some(job) = self.jobs.iter().find(|j| j.id == id) else { return };
        if !job.can_refresh() {
            return;
        }
        if job.status() == Status::Queued {
            job.set_status(Status::Paused);
        }
        let page = source_page(job);
        pimlog::info(format!("Refresh address: waiting for a new link for '{}' (source page {})", job.name, if page.is_some() { "known" } else { "unknown" }));
        if let Some(page) = &page {
            platform::open_url(page);
        }
        self.refresh = Some(Refresh { id, page, paste: String::new(), note: None, checking: 0 });
        WAITING.store(true, Ordering::Relaxed);
        crate::tray::show_main();
    }

    /// Preview (`--demo-refresh`): the window with a sample download.
    pub(crate) fn demo_refresh(&mut self) {
        if let Some(job) = self.jobs.iter().find(|j| j.status() == Status::Paused) {
            self.refresh = Some(Refresh { id: job.id, page: Some("https://example.org/downloads".into()), paste: String::new(), note: None, checking: 0 });
        }
    }

    fn end_refresh(&mut self) {
        self.refresh = None;
        WAITING.store(false, Ordering::Relaxed);
    }

    /// Downloads from the browser: added to the list, or used as the new link that is awaited.
    pub(crate) fn receive(&mut self, ctx: &egui::Context) {
        self.take_new_names();
        while let Ok(request) = self.api_rx.try_recv() {
            if !request.trusted {
                self.ask_first(request);
            } else if self.refresh.is_some() && !is_ytdlp_url(&request.url) {
                self.check_link(request, false, ctx);
            } else {
                self.accept(request);
            }
        }
        while let Ok(done) = self.refresh_results.rx.try_recv() {
            self.link_checked(done);
        }
        // The download was removed, or continued in another way.
        if let Some(refresh) = &self.refresh {
            if !self.jobs.iter().any(|j| j.id == refresh.id && matches!(j.status(), Status::Paused | Status::Error)) {
                self.end_refresh();
            }
        }
    }

    fn check_link(&mut self, request: Incoming, pasted: bool, ctx: &egui::Context) {
        let found = self.refresh.as_mut().and_then(|r| self.jobs.iter().find(|j| j.id == r.id).cloned().map(|j| (r, j)));
        let Some((refresh, job)) = found else {
            // The download was just removed: then this is a normal one.
            if !pasted {
                self.accept(request);
            }
            return;
        };
        refresh.checking += 1;
        refresh.note = None;
        let (tx, ctx, id) = (self.refresh_results.tx.clone(), ctx.clone(), refresh.id);
        thread::spawn(move || {
            let outcome = download::check_link(&job, &request.url, &request.headers);
            let _ = tx.send(Checked { id, request, pasted, outcome });
            ctx.request_repaint();
        });
    }

    fn link_checked(&mut self, done: Checked) {
        let waiting = self.refresh.as_ref().is_some_and(|r| r.id == done.id);
        if let Some(refresh) = self.refresh.as_mut().filter(|_| waiting) {
            refresh.checking = refresh.checking.saturating_sub(1);
        }
        match done.outcome {
            // 0.8.1: the browser gave up waiting and downloads the file itself; not here as well.
            Link::Same if waiting && done.request.reply.as_ref().is_some_and(|r| !r.take()) => {
                pimlog::warn("Refresh address: the browser did not wait for the check, so it keeps its own download");
                if let Some(refresh) = &mut self.refresh {
                    refresh.note = Some((true, "The check took too long, so your browser downloads the file itself. To continue here, cancel it there and start it again, or paste the link below.".into()));
                }
            }
            Link::Same if waiting => {
                self.end_refresh();
                let Some(job) = self.jobs.iter_mut().find(|j| j.id == done.id) else { return };
                pimlog::info(format!("Refresh address: new link accepted for '{}', {} bytes are kept", job.name, job.done.load(Ordering::Relaxed)));
                job.url = done.request.url.clone();
                job.headers = done.request.headers.clone();
                start(job);
                if let Some(reply) = &done.request.reply {
                    reply.send(Ok(job.name.clone()));
                }
                self.status = format!("New link found, continuing {}.", job.name);
            }
            Link::Same => {
                if !done.pasted {
                    self.accept(done.request);
                }
            }
            Link::Other(reason) => {
                pimlog::info(format!("Refresh address: not the same file. {reason}"));
                let mut note = reason;
                if !done.pasted {
                    self.accept(done.request);
                    note.push_str(" It was added as a new download.");
                }
                if let Some(refresh) = self.refresh.as_mut().filter(|_| waiting) {
                    refresh.note = Some((false, note));
                }
            }
            Link::Refused(reason) => {
                pimlog::warn(format!("Refresh address: new link not usable. {reason}"));
                // The browser keeps its own download then.
                if let Some(reply) = &done.request.reply {
                    reply.send(Err(reason.clone()));
                }
                if let Some(refresh) = self.refresh.as_mut().filter(|_| waiting) {
                    refresh.note = Some((true, reason));
                }
            }
        }
    }

    pub(crate) fn refresh_window(&mut self, ctx: &egui::Context) {
        let Some(refresh) = &mut self.refresh else { return };
        let Some(job) = self.jobs.iter().find(|j| j.id == refresh.id) else { return };
        let (mut open, mut cancel, mut paste) = (true, false, false);
        egui::Window::new(RichText::new("Refresh download address").family(semibold()).size(15.0).color(TEXT()))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .frame(Self::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(500.0);
                let (name, _) = middle_ellipsis(ui, &job.name, 14.0, TEXT(), 490.0, true);
                ui.label(name);
                let done = job.done.load(Ordering::Relaxed);
                if done > 0 {
                    ui.label(RichText::new(format!("{} already downloaded. This part is kept.", human(done))).size(12.0).color(DIM()));
                }
                ui.add_space(8.0);
                let first = if refresh.page.is_some() {
                    "Your browser opened the page this download came from. Start the same download there again."
                } else {
                    "Go to the page this download came from in your browser, and start the same download there again."
                };
                ui.add(egui::Label::new(RichText::new(first).color(TEXT())).wrap());
                ui.add_space(3.0);
                ui.add(egui::Label::new(RichText::new("If the browser saves the file itself, right-click the link and choose \"Download with Pro Internet Manager\".").size(12.0).color(DIM())).wrap());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0).color(ACCENT()));
                    let text = if refresh.checking > 0 { "Checking the new link\u{2026}" } else { "Waiting for the new link\u{2026}" };
                    ui.label(RichText::new(text).color(TEXT()));
                });
                if let Some((bad, note)) = &refresh.note {
                    ui.add(egui::Label::new(RichText::new(note).color(if *bad { ERR() } else { WARN() })).wrap());
                }
                ui.add_space(8.0);
                field_label(ui, "Or paste the new link");
                ui.horizontal(|ui| {
                    let edit = ui.add_sized([400.0, 30.0], egui::TextEdit::singleline(&mut refresh.paste).id(egui::Id::unique("pim_refresh_link")).hint_text("https://").margin(vec2(8.0, 6.0)));
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let valid = refresh.paste.trim().starts_with("http://") || refresh.paste.trim().starts_with("https://");
                    paste = valid && (ui.add_enabled_ui(valid && refresh.checking == 0, |ui| action_button(ui, "Use link", false)).inner.clicked() || enter);
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if let Some(page) = &refresh.page {
                        if action_button(ui, "Open the page again", true).clicked() {
                            platform::open_url(page);
                        }
                    }
                    cancel = action_button(ui, "Cancel", false).clicked();
                });
            });
        if paste {
            let url = refresh.paste.trim().to_string();
            // Cookies belong to the old site: only send them again to the same one.
            let same = same_origin(&url, &job.url);
            let headers = job.headers.iter().filter(|(n, _)| same || !is_login(n)).cloned().collect();
            let quality = job.quality;
            self.check_link(Incoming { url, headers, quality, title: None, trusted: true, reply: None }, true, ctx);
        } else if cancel || !open {
            pimlog::info("Refresh address: cancelled");
            self.end_refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookies_stay_with_their_website() {
        let old = "https://example.org/a.zip";
        for good in ["https://example.org/b.zip?x=1", "https://EXAMPLE.org:443/b.zip"] {
            assert!(same_origin(good, old), "{good}");
        }
        for other in ["http://example.org/a.zip", "https://example.org:8443/a.zip", "https://www.example.org/a.zip", "https://example.org.evil.test/a.zip", "https://example.org@evil.test/a.zip", "nonsense", ""] {
            assert!(!same_origin(other, old), "{other}");
        }
        assert!(!same_origin("", "") && is_login("COOKIE") && is_login("authorization") && !is_login("Referer"));
    }
}
