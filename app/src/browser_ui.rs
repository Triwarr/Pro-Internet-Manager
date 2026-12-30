//! 0.8.0: Options > Browser extension > Connection, and the question for downloads that came
//! without the secret key (link.rs): from an older browser extension or from another program.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use egui::RichText;

use super::*;
use crate::theme::*;

/// Last request with the right key (unix seconds).
pub(crate) static SAFE: AtomicU64 = AtomicU64::new(0);
/// How long the question stays. After that the browser downloads by itself.
pub(crate) const ASK_SECS: u64 = 60;
const MOST: usize = 20;

#[derive(Default)]
pub(crate) struct Asks {
    list: Vec<(Incoming, Instant)>,
    copied: Option<Instant>,
}

impl App {
    /// Adds a download from the browser and tells the browser.
    pub(crate) fn accept(&mut self, request: Incoming) {
        if request.reply.as_ref().is_some_and(|r| !r.take()) {
            pimlog::warn("The browser did not wait any longer, so it keeps its own download");
            return;
        }
        let before = self.jobs.len();
        let added = self.add_titled(request.url, request.headers, request.quality, request.title);
        if let Some(reply) = request.reply {
            reply.send(if added { Ok(self.jobs.get(before).map(|j| j.name.clone()).unwrap_or_default()) } else { Err(self.status.clone()) });
        }
    }

    pub(crate) fn ask_first(&mut self, request: Incoming) {
        if self.asks.list.len() >= MOST {
            if let Some(reply) = request.reply {
                reply.send(Err("too many questions are open".into()));
            }
            return;
        }
        self.asks.list.push((request, Instant::now()));
        crate::tray::show_main();
    }

    /// Preview (`--demo-ask`).
    pub(crate) fn demo_ask(&mut self) {
        self.asks.list.push((Incoming { url: "https://example.org/files/holiday-photos.zip".into(), headers: vec![("Cookie".into(), String::new())], quality: None, title: None, trusted: false, reply: None }, Instant::now()));
    }

    pub(crate) fn ask_window(&mut self, ctx: &egui::Context) {
        self.asks.list.retain(|(_, since)| since.elapsed() < Duration::from_secs(ASK_SECS));
        let more = self.asks.list.len().saturating_sub(1);
        let Some((request, since)) = self.asks.list.first() else { return };
        let left = ASK_SECS.saturating_sub(since.elapsed().as_secs());
        let (mut yes, mut no) = (false, false);
        egui::Window::new(RichText::new("Add this download?").family(semibold()).size(15.0).color(TEXT()))
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .frame(Self::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(500.0);
                let (link, _) = middle_ellipsis(ui, &request.url, 13.0, TEXT(), 490.0, true);
                ui.label(link);
                ui.add_space(6.0);
                ui.add(egui::Label::new(RichText::new("An older browser extension or another program on this computer sent this. Did you just start this download yourself? Then it is fine.").color(TEXT())).wrap());
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new("With browser extension 0.5.0 or newer you do not see this question. See Options > Browser extension.").size(11.5).color(DIM())).wrap());
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    // No button has the focus, so a key that is just being typed does not answer.
                    yes = action_button(ui, "Add", true).clicked();
                    no = action_button(ui, "Don't add", false).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let others = if more > 0 { format!("{more} more \u{00b7} ") } else { String::new() };
                        ui.label(RichText::new(format!("{others}closes in {left} s")).size(11.5).color(DIM()));
                    });
                });
            });
        if yes || no {
            let (request, _) = self.asks.list.remove(0);
            if yes {
                self.accept(request);
            } else if let Some(reply) = request.reply {
                reply.send(Err("you chose not to add it".into()));
            }
        }
    }

    pub(crate) fn connection_key(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Connection key").family(semibold()).size(14.0).color(TEXT()));
        ui.add(egui::Label::new(RichText::new("The extension and the app share a secret key, so no other program can add downloads or read your logins. Your browser passes the key on by itself. Only a browser from Flatpak or Snap needs your help: copy the key and paste it in the settings of the extension.").size(11.5).color(DIM())).wrap());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if action_button(ui, "Copy the key", false).clicked() {
                match link::key() {
                    Ok(key) => {
                        ui.ctx().copy_text(link::hex(&key));
                        self.asks.copied = Some(Instant::now());
                    }
                    Err(error) => self.status = error,
                }
            }
            if self.asks.copied.is_some_and(|t| t.elapsed() < Duration::from_secs(4)) {
                ui.label(RichText::new("Copied. Don't share it with anybody.").size(12.0).color(OK()));
            }
        });
    }
}

/// None: no extension, true: the connection is safe, false: it is too old or does not have the key.
pub(crate) fn safe() -> Option<bool> {
    // The pings do not have the key; the greeting comes when the browser or the app starts.
    bridge_status().map(|_| SAFE.load(Ordering::Relaxed) > 0)
}
