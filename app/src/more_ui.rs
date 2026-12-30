//! 0.7.0: what the new features show: Options > Folders, Proxy and Phone, slow mode, the window
//! for a copied link, the window with the feeds, and playing during a download.

use std::sync::atomic::AtomicU32;

use egui::{Color32, RichText, Sense, vec2};

use super::*;
use crate::theme::*;

/// How long the window for a copied link stays.
const OFFER: Duration = Duration::from_secs(20);

pub(crate) struct State {
    offer: Option<(String, Instant)>,
    /// What the clock said last; slow mode follows it only when that changes.
    slow_hours: Option<bool>,
    commands: (Sender<remote::Command>, Receiver<remote::Command>),
    server: Option<remote::Server>,
    list_made: Option<Instant>,
    /// Address and code of the QR code that is shown.
    code: Option<String>,
    address: String,
    addresses: Vec<(String, String)>,
    addresses_read: Option<Instant>,
    phones_before: usize,
    fingerprint: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            offer: None,
            slow_hours: None,
            commands: mpsc::channel(),
            server: None,
            list_made: None,
            code: None,
            address: String::new(),
            addresses: Vec::new(),
            addresses_read: None,
            phones_before: 0,
            fingerprint: None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Clipboard

static WATCH: AtomicBool = AtomicBool::new(false);
static WATCHER: AtomicU32 = AtomicU32::new(0);
static COPIED: Mutex<Option<String>> = Mutex::new(None);

/// Starts or stops the thread that looks at the clipboard once per second.
fn watch_clipboard(on: bool) {
    if WATCH.swap(on, Ordering::SeqCst) == on || !on {
        return;
    }
    let me = WATCHER.fetch_add(1, Ordering::SeqCst) + 1;
    thread::spawn(move || {
        // What was copied before is not offered.
        let mut last = platform::read_clipboard_text();
        while WATCH.load(Ordering::SeqCst) && WATCHER.load(Ordering::SeqCst) == me {
            thread::sleep(Duration::from_millis(900));
            let now = platform::read_clipboard_text();
            if now.is_some() && now != last {
                *COPIED.lock().unwrap_or_else(|e| e.into_inner()) = now.clone();
                last = now;
            }
        }
    });
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(11.5).color(DIM())).wrap());
}

impl App {
    /// Called every frame, also while the window is hidden.
    pub(crate) fn more_step(&mut self, ctx: &egui::Context) {
        let demo = autostart::is_demo();
        // Slow mode: the hours switch it at their start and end; in between the user can too.
        let hours = self.more.slow.hours && {
            let now = Local::now();
            more::within(&self.more.slow.start, &self.more.slow.stop, now.hour() * 60 + now.minute())
        };
        if !demo && self.more_ui.slow_hours != Some(hours) {
            if self.more_ui.slow_hours.is_some() || self.more.slow.hours {
                self.set_slow(hours);
            }
            self.more_ui.slow_hours = Some(hours);
        }
        if more::SLOW_CLICKED.swap(false, Ordering::SeqCst) {
            self.set_slow(!self.more.slow.on);
        }
        if more::SLOW_NOW.swap(self.more.slow.on, Ordering::SeqCst) != self.more.slow.on {
            tray::refresh();
        }
        if demo {
            return;
        }
        watch_clipboard(self.more.clipboard);
        let copied = COPIED.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(link) = copied.and_then(|t| self.more.link_on_clipboard(&t)).filter(|_| self.more.clipboard) {
            if !self.jobs.iter().any(|j| j.url == link) {
                pimlog::info(format!("Copied link offered: {}", pimlog::short_url(&link)));
                self.more_ui.offer = Some((link, Instant::now()));
            }
        }
        // A proxy counts when the typing in its fields is done.
        if !ctx.egui_wants_keyboard_input() {
            proxy::set(&self.more.proxy);
        }
        self.feeds_step();
        self.waiting_step();
        // Phone.
        remote::Server::update(&mut self.more_ui.server, &self.more.phone, &self.more_ui.commands.0);
        while let Ok(command) = self.more_ui.commands.1.try_recv() {
            self.phone_command(command);
        }
        if self.more.phone.on && self.more_ui.list_made.is_none_or(|t| t.elapsed() > Duration::from_millis(if remote::watched() { 900 } else { 5000 })) {
            self.more_ui.list_made = Some(Instant::now());
            remote::set_list(self.list_for_phone());
        }
        // A window can stay closed for hours; these things must go on.
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    pub(crate) fn offer_waits(&self) -> bool {
        self.more_ui.offer.is_some()
    }

    pub(crate) fn set_slow(&mut self, on: bool) {
        if self.more.slow.on != on {
            self.more.slow.on = on;
            pimlog::info(format!("Slow mode {}", if on { "on" } else { "off" }));
            self.apply_limits();
            if !autostart::is_demo() {
                self.save_config();
            }
        }
    }

    pub(crate) fn stop_phone(&mut self) {
        self.more_ui.server = None;
    }

    fn phone_command(&mut self, command: remote::Command) {
        match command {
            remote::Command::Add(link) => {
                pimlog::info(format!("Phone: add {}", pimlog::short_url(&link)));
                if self.jobs.iter().any(|j| j.url == link && j.status() != Status::Done) {
                    self.status = "The phone sent a link that is already in the list.".into();
                } else if torrents::Source::of(&link, Vec::new()).is_some() {
                    // With the window here when the user has not read the notice about torrents yet.
                    if torrents::settings().notice_read {
                        if !self.add_torrent_quietly(&link) {
                            self.status = "The torrent from the phone was not added: too many are waiting.".into();
                        }
                    } else {
                        self.add_url(link, Vec::new(), None);
                    }
                } else {
                    self.add_url(link, Vec::new(), None);
                }
            }
            remote::Command::Pause(id) => {
                if let Some(job) = self.jobs.iter().find(|j| j.id == id && matches!(j.status(), Status::Downloading | Status::Queued)) {
                    job.pause();
                }
            }
            remote::Command::Resume(id) => self.resume_many(&[id]),
        }
    }

    fn list_for_phone(&self) -> String {
        let jobs: Vec<_> = self
            .jobs
            .iter()
            .rev()
            .take(300)
            .map(|j| {
                let status = j.status();
                let running = status == Status::Downloading;
                let (state, text) = match status {
                    Status::Queued => ("queued", "Waiting".to_string()),
                    Status::Downloading => ("downloading", "Downloading".into()),
                    Status::Paused => ("paused", "Paused".into()),
                    Status::Done => ("done", "Finished".into()),
                    Status::Error => ("error", j.short_error().unwrap_or_else(|| "Failed".into())),
                };
                serde_json::json!({
                    "id": j.id, "name": j.name, "state": state, "status": text,
                    "progress": if status == Status::Done { 100.0 } else { (j.progress() * 1000.0).round() / 10.0 },
                    "done": j.done.load(Ordering::Relaxed), "total": j.total.load(Ordering::Relaxed),
                    "speed": if running { j.speed() as u64 } else { 0 }, "eta": if running { j.eta() } else { String::new() },
                })
            })
            .collect();
        // Torrents that are not in the list yet come first.
        let jobs: Vec<_> = self
            .waiting
            .list
            .iter()
            .enumerate()
            .map(|(n, e)| {
                serde_json::json!({
                    // Its own numbers, far from the ones of downloads.
                    "id": (1u64 << 50) + n as u64, "name": e.name, "state": "waiting", "status": e.state(),
                    "progress": 0, "done": 0, "total": 0, "speed": 0, "eta": "",
                })
            })
            .chain(jobs)
            .collect();
        serde_json::json!({ "jobs": jobs, "slow": self.more.slow.on }).to_string()
    }

    // -----------------------------------------------------------------------------------------
    // Playing

    pub(crate) fn play(&mut self, job: &Job) {
        if job.status() == Status::Paused {
            start(job);
        }
        match play::address(job).and_then(|address| play::open(&address, &self.more.player)) {
            Ok(()) => {
                pimlog::info(format!("Playing during the download: {}", job.name));
                self.status = format!("Playing {}", job.name);
            }
            Err(error) => self.status = format!("It cannot be played: {error}"),
        }
    }

    /// Options > Connection.
    pub(crate) fn play_options(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        let mut changed = check_box(ui, &mut self.more.in_order, "Download videos and music from front to back").changed();
        note(ui, "So \"Play while downloading\" in the right-click menu can start right away. For new downloads.");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            field_label(ui, "Player");
            let hint = if cfg!(windows) { r"Automatic, or C:\path\player.exe" } else { "Automatic, or for example mpv" };
            changed |= ui.add_sized([300.0, 28.0], egui::TextEdit::singleline(&mut self.more.player).hint_text(hint).margin(vec2(8.0, 5.0))).changed();
        });
        if changed {
            self.save_config();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Slow mode

    /// Options > Connection.
    pub(crate) fn slow_options(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        let before = self.more.slow.clone();
        ui.horizontal(|ui| {
            check_box(ui, &mut self.more.slow.on, "Slow mode");
            ui.label(RichText::new("at most").color(TEXT()));
            ui.add(egui::DragValue::new(&mut self.more.slow.limit).range(10..=1_000_000).speed(8.0).suffix(" KB/s"));
        });
        ui.horizontal(|ui| {
            check_box(ui, &mut self.more.slow.hours, "Every day from");
            let slow = &mut self.more.slow;
            ui.add_enabled_ui(slow.hours, |ui| {
                ui.add_sized([62.0, 28.0], egui::TextEdit::singleline(&mut slow.start).margin(vec2(8.0, 5.0)));
                ui.label(RichText::new("to").color(TEXT()));
                ui.add_sized([62.0, 28.0], egui::TextEdit::singleline(&mut slow.stop).margin(vec2(8.0, 5.0)));
            });
            if slow.hours && (parse_clock(&slow.start).is_none() || parse_clock(&slow.stop).is_none()) {
                ui.label(RichText::new("Use HH:MM").size(12.0).color(ERR()));
            }
        });
        note(ui, "Also for uploading to others. The menu of the tray icon switches it on and off.");
        if self.more.slow != before {
            self.apply_limits();
            self.save_config();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Clipboard

    /// Options > General.
    pub(crate) fn clipboard_option(&mut self, ui: &mut egui::Ui) {
        if check_box(ui, &mut self.more.clipboard, "Offer to download links that I copy").changed() {
            self.save_config();
        }
        note(ui, "For links to files, videos and torrents, from every program. Nothing that you copy is saved or sent.");
    }

    /// The small window for a copied link. Only in a full pass, see `progress_windows`.
    pub(crate) fn offer_window(&mut self, ctx: &egui::Context) {
        let Some((link, since)) = self.more_ui.offer.clone() else { return };
        let left = OFFER.saturating_sub(since.elapsed());
        let viewport = egui::ViewportId::from_hash_of("pim-copied");
        let size = vec2(460.0, 142.0);
        let builder = egui::ViewportBuilder::default()
            .with_title("Link copied")
            .with_app_id("pro-internet-manager")
            .with_inner_size(size)
            .with_resizable(false)
            .with_always_on_top()
            .with_active(false)
            .with_icon(window_icon());
        // The first pass only makes the window: with a hidden main window it cannot be drawn at once.
        if !ctx.embed_viewports() && !ctx.input(|i| i.raw.viewports.contains_key(&viewport)) {
            let bg = BG();
            ctx.show_viewport_deferred(viewport, builder, move |ui, _| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, bg);
            });
            ctx.request_repaint();
            return;
        }
        let (mut add, mut close) = (false, left.is_zero());
        ctx.show_viewport_immediate(viewport, builder, |ui, class| {
            if class != egui::ViewportClass::EmbeddedWindow && ui.ctx().input(|i| i.viewport().close_requested()) {
                close = true;
            }
            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG()).inner_margin(egui::Margin::same(14))).show(ui, |ui| {
                ui.label(RichText::new("Download this link?").family(semibold()).size(15.0).color(TEXT()));
                let name = match torrents::Source::of(&link, Vec::new()) {
                    Some(source) => source.label(),
                    None if is_ytdlp_url(&link) => "YouTube video".into(),
                    None => filename_from_url(&link),
                };
                let width = ui.available_width();
                let text = truncated(ui, &name, 13.0, ACCENT(), width, true);
                ui.add(egui::Label::new(text));
                let text = truncated(ui, &pimlog::short_url(&link), 11.5, DIM(), width, false);
                ui.add(egui::Label::new(text));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    add = action_button(ui, "Download", true).clicked();
                    close |= action_button(ui, "No", false).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("Closes in {} s", left.as_secs() + 1)).size(11.5).color(DIM()));
                    });
                });
            });
        });
        if add {
            self.add_url(link, Vec::new(), None);
        }
        if add || close {
            self.more_ui.offer = None;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    // -----------------------------------------------------------------------------------------
    // Folders

    pub(crate) fn folder_options(&mut self, ui: &mut egui::Ui) {
        section_header(ui, "Folders", "Every type of file in its own folder.");
        let before = (self.more.sort, self.more.rules.clone());
        check_box(ui, &mut self.more.sort, "Put new downloads in these folders");
        note(ui, "Other files go to the normal download folder. A rule for a website goes before a rule for a type.");
        ui.add_space(6.0);
        let mut remove = None;
        ui.add_enabled_ui(self.more.sort, |ui| {
            let widths = [212.0, 140.0, 132.0];
            let edit = |ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32| {
                ui.add_sized([width, 28.0], egui::TextEdit::singleline(text).hint_text(hint).margin(vec2(8.0, 5.0)));
            };
            egui::ScrollArea::vertical().id_salt("pim_rules").max_height(330.0).show(ui, |ui| {
                egui::Grid::new("pim_rules_grid").num_columns(4).spacing([6.0, 6.0]).show(ui, |ui| {
                    for title in ["Types", "Only from these websites", "Folder"] {
                        ui.label(RichText::new(title).size(11.5).family(semibold()).color(DIM()));
                    }
                    ui.end_row();
                    for (index, rule) in self.more.rules.iter_mut().enumerate() {
                        edit(ui, &mut rule.endings, "All types", widths[0]);
                        edit(ui, &mut rule.sites, "All websites", widths[1]);
                        edit(ui, &mut rule.folder, "Folder", widths[2]);
                        let (rect, _) = ui.allocate_exact_size(vec2(26.0, 28.0), Sense::hover());
                        if row_icon_button(ui, rect, egui::Id::unique(("pim_rule", index)), Icon::Close, DIM(), "Remove this rule") {
                            remove = Some(index);
                        }
                        ui.end_row();
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if action_button(ui, "Add a rule", false).clicked() {
                    self.more.rules.push(more::Rule { name: String::new(), endings: String::new(), sites: String::new(), folder: String::new() });
                }
                if action_button(ui, "Standard rules", false).on_hover_text("Replaces the list by the rules that the app came with").clicked() {
                    self.more.rules = more::Settings::default().rules;
                }
            });
            note(ui, "A folder is made inside the download folder when it is needed; a complete path works too. Example: types \"mp3 flac\", website \"example.org\".");
        });
        if let Some(index) = remove {
            self.more.rules.remove(index);
        }
        if (self.more.sort, &self.more.rules) != (before.0, &before.1) {
            self.save_config();
        }
    }

    // -----------------------------------------------------------------------------------------
    // Proxy

    pub(crate) fn proxy_options(&mut self, ui: &mut egui::Ui) {
        use crate::proxy::Kind;
        section_header(ui, "Proxy", "Send the downloads through another computer.");
        let before = self.more.proxy.clone();
        let p = &mut self.more.proxy;
        for (kind, text) in [(Kind::None, "No proxy"), (Kind::Http, "HTTP proxy"), (Kind::Socks5, "SOCKS5 proxy")] {
            ui.radio_value(&mut p.kind, kind, RichText::new(text).color(TEXT()));
        }
        if p.kind != before.kind && [0, 8080, 1080].contains(&p.port) && p.kind != Kind::None {
            p.port = if p.kind == Kind::Http { 8080 } else { 1080 };
        }
        ui.add_space(6.0);
        ui.add_enabled_ui(p.kind != Kind::None, |ui| {
            egui::Grid::new("pim_proxy").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                field_label(ui, "Address");
                ui.horizontal(|ui| {
                    ui.add_sized([260.0, 28.0], egui::TextEdit::singleline(&mut p.host).hint_text("proxy.example.com").margin(vec2(8.0, 5.0)));
                    field_label(ui, "Port");
                    ui.add_sized([70.0, 28.0], egui::DragValue::new(&mut p.port).range(0..=65535).speed(0.0).custom_formatter(|n, _| if n == 0.0 { String::new() } else { format!("{n:.0}") }));
                });
                ui.end_row();
                field_label(ui, "Name");
                ui.add_sized([260.0, 28.0], egui::TextEdit::singleline(&mut p.user).hint_text("Only when it asks for a login").margin(vec2(8.0, 5.0)));
                ui.end_row();
                field_label(ui, "Password");
                ui.add_sized([260.0, 28.0], egui::TextEdit::singleline(&mut p.password).password(true).margin(vec2(8.0, 5.0)));
                ui.end_row();
            });
        });
        ui.add_space(6.0);
        if p.incomplete() {
            chip(ui, WARN(), "Fill in the address: until then nothing is downloaded");
        }
        note(ui, "Used for downloads, YouTube, feeds and updates that start from now on. What cannot use it stops with an error; nothing goes around the proxy.");
        ui.add_space(4.0);
        note(ui, "Torrents need a SOCKS5 proxy, and find fewer people with it.");
        ui.add_space(4.0);
        note(ui, "The password is saved on this computer in a file that only you can read.");
        if *p != before {
            let password = (p.password != before.password).then(|| p.password.clone());
            if !autostart::is_demo() {
                if let Some(password) = password {
                    proxy::save_password(&password);
                }
                self.save_config();
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Phone

    pub(crate) fn phone_options(&mut self, ui: &mut egui::Ui) {
        section_header(ui, "Phone", "Add, pause and follow downloads from your phone, in its browser.");
        let demo = autostart::is_demo();
        let before = self.more.phone.clone();
        let s = &mut self.more.phone;
        check_box(ui, &mut s.on, "Let my phone connect at home");
        ui.add_enabled_ui(s.on, |ui| {
            check_box(ui, &mut s.outside, "Also from outside my home");
        });
        if s.on && s.outside {
            ui.indent("pim_outside", |ui| {
                check_box(ui, &mut s.router, "Let the router open the port by itself (UPnP)");
                ui.horizontal(|ui| {
                    field_label(ui, "My address");
                    ui.add_sized([230.0, 28.0], egui::TextEdit::singleline(&mut s.address).hint_text("From the router, or a DynDNS name").margin(vec2(8.0, 5.0)));
                });
                let state = remote::state();
                match &state.router {
                    _ if !s.router => note(ui, &format!("Forward TCP port {} in your router to this computer, and fill in your address.", s.port)),
                    Some(Ok(address)) => {
                        chip(ui, OK(), &format!("The router opened port {}: {address}", s.port));
                    }
                    Some(Err(error)) => {
                        ui.add(egui::Label::new(RichText::new(format!("Not reachable from outside: {error}")).size(12.0).color(WARN())).wrap());
                    }
                    None if demo => {
                        chip(ui, OK(), &format!("The router opened port {}: 203.0.113.20", s.port));
                    }
                    None => note(ui, "Asking the router\u{2026}"),
                }
            });
        }
        if s.on {
            ui.horizontal(|ui| {
                field_label(ui, "Port");
                ui.add(egui::DragValue::new(&mut s.port).range(1024..=65535).speed(0.0).update_while_editing(false));
                let state = remote::state();
                match &state.error {
                    Some(error) => chip(ui, ERR(), error),
                    None if state.running || demo => chip(ui, OK(), "Ready"),
                    None => chip(ui, WARN(), "Starting\u{2026}"),
                };
            });
        }
        if *s != before {
            self.more_ui.code = None;
            self.more_ui.addresses_read = None;
            remote::cancel_code();
            if !demo {
                self.save_config();
            }
        }
        if !self.more.phone.on {
            ui.add_space(6.0);
            note(ui, "Every phone needs its own code from here. It can add links, pause and resume, and see the list. It cannot delete anything, change options or look through your files. The connection is always encrypted.");
            return;
        }
        ui.add_space(6.0);
        self.pair_ui(ui, demo);
        ui.add_space(8.0);
        field_label(ui, "Connected phones");
        let phones = if demo { vec![("iPhone".to_string(), "just now".to_string()), ("Android phone".into(), "2 days ago".into())] } else { remote::phones().iter().map(|p| (p.name.clone(), ago(p.seen))).collect() };
        if phones.is_empty() {
            note(ui, "None yet.");
        }
        for (index, (name, seen)) in phones.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).color(TEXT()));
                ui.label(RichText::new(format!("last seen {seen}")).size(11.5).color(DIM()));
                if ui.small_button("Remove").clicked() && !demo {
                    remote::remove(index);
                }
            });
        }
        #[cfg(target_os = "linux")]
        note(ui, &format!("With a firewall (CachyOS has ufw): sudo ufw allow {}/tcp", self.more.phone.port));
    }

    fn pair_ui(&mut self, ui: &mut egui::Ui, demo: bool) {
        let port = self.more.phone.port;
        if self.more_ui.addresses_read.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            self.more_ui.addresses_read = Some(Instant::now());
            let mut list: Vec<(String, String)> = if demo { vec![("192.168.1.20".into(), "at home".into())] } else { remote::home_addresses().into_iter().map(|(ip, card)| (ip.to_string(), format!("at home, {card}"))).collect() };
            if self.more.phone.outside {
                let own = self.more.phone.address.trim().trim_start_matches("https://").trim_end_matches('/').to_string();
                match remote::state().router {
                    _ if !own.is_empty() => list.push((own, "outside".into())),
                    Some(Ok(address)) => list.push((address, "outside".into())),
                    _ => {}
                }
            }
            if !list.iter().any(|(a, _)| *a == self.more_ui.address) {
                self.more_ui.address = list.first().map(|(a, _)| a.clone()).unwrap_or_default();
                self.more_ui.code = None;
            }
            self.more_ui.addresses = list;
            self.more_ui.fingerprint = if demo { Some("4F:1A:\u{2026}:9C:02".into()) } else { remote::fingerprint() };
        }
        let phones = remote::phones().len();
        if self.more_ui.code.is_some() && !demo {
            if phones > self.more_ui.phones_before {
                self.more_ui.code = None;
                self.status = "The phone is connected.".into();
            } else if remote::code_left().is_none() {
                self.more_ui.code = None;
            }
        }
        let old = self.more_ui.address.clone();
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("pim_phone_address").width(250.0).selected_text(self.more_ui.addresses.iter().find(|(a, _)| *a == old).map_or("No network".to_string(), |(a, t)| format!("{a} ({t})"))).show_ui(ui, |ui| {
                for (address, text) in self.more_ui.addresses.clone() {
                    ui.selectable_value(&mut self.more_ui.address, address.clone(), format!("{address} ({text})"));
                }
            });
            let ready = !self.more_ui.address.is_empty() && (demo || remote::state().running);
            if ui.add_enabled_ui(ready, |ui| action_button(ui, if self.more_ui.code.is_some() { "New code" } else { "Connect a phone" }, true)).inner.clicked() {
                self.new_phone_code(phones);
            }
        });
        let Some(code) = &self.more_ui.code else {
            note(ui, "A phone is connected to one address. To use it at home and outside, connect it once with each.");
            return;
        };
        let host = if self.more_ui.address.contains(':') { self.more_ui.address.clone() } else { format!("{}:{port}", self.more_ui.address) };
        let address = format!("https://{host}/#connect={code}");
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            qr(ui, &address, 176.0);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                let line = |ui: &mut egui::Ui, text: &str| ui.add(egui::Label::new(RichText::new(text).size(12.5).color(TEXT())).wrap());
                line(ui, "1.  Scan this with the camera of the phone.");
                line(ui, "2.  The browser warns once, because this computer made its own certificate. Choose Advanced (or Details), then continue.");
                line(ui, "3.  Bookmark the page.");
                let left = if demo { 570 } else { remote::code_left().map_or(0, |d| d.as_secs()) };
                note(ui, &format!("Works once, for {}:{:02} more. The code gives access: do not share it.", left / 60, left % 60));
                if ui.link(RichText::new("Copy the link instead").size(12.0)).clicked() {
                    ui.ctx().copy_text(address.clone());
                }
                if let Some(print) = &self.more_ui.fingerprint {
                    ui.add(egui::Label::new(RichText::new("Certificate (SHA-256)").size(11.5).color(DIM()))).on_hover_text(print);
                    if ui.link(RichText::new("Copy it, to compare with the browser").size(11.5)).clicked() {
                        ui.ctx().copy_text(print.clone());
                    }
                }
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }

    fn new_phone_code(&mut self, phones: usize) {
        self.more_ui.phones_before = phones;
        self.more_ui.code = Some(remote::new_code());
    }

    // -----------------------------------------------------------------------------------------
    // Feeds

    pub(crate) fn feeds_window(&mut self, ctx: &egui::Context) {
        if !self.feeds.open {
            return;
        }
        let mut open = true;
        let (mut add, mut save, mut remove, mut read) = (false, false, false, false);
        let mut download = None;
        egui::Window::new(RichText::new("RSS feeds").family(semibold()).size(15.0).color(TEXT()))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .frame(Self::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(760.0);
                note(ui, "The app looks for new torrents every 30 minutes while it runs. What fits your words can be added by itself.");
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let edit = ui.add_sized([620.0, 32.0], egui::TextEdit::singleline(&mut self.feeds.url).hint_text("https://example.org/feed.xml").margin(vec2(10.0, 7.0)));
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    add = ui.add_sized([124.0, 32.0], button_widget("Add feed", true, 13.0)).clicked() || enter;
                });
                if self.feeds.list.is_empty() {
                    ui.add_space(16.0);
                    ui.vertical_centered(|ui| ui.label(RichText::new("No feeds yet. Paste the address of one above.").color(DIM())));
                    ui.add_space(16.0);
                    return;
                }
                self.feeds.selected = self.feeds.selected.min(self.feeds.list.len() - 1);
                ui.add_space(8.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(190.0);
                        egui::ScrollArea::vertical().id_salt("pim_feeds").max_height(400.0).show(ui, |ui| {
                            for index in 0..self.feeds.list.len() {
                                let feed = &self.feeds.list[index];
                                let name = truncated(ui, &feed.name, 13.0, TEXT(), 150.0, false);
                                if nav_row(ui, if feed.error.is_some() { Icon::Alert } else { Icon::Wave }, name.text().trim_end_matches('\n'), self.feeds.selected == index) {
                                    self.feeds.selected = index;
                                }
                            }
                        });
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        let feed = &mut self.feeds.list[self.feeds.selected];
                        ui.label(RichText::new(&feed.name).family(semibold()).size(15.0).color(TEXT()));
                        let url = truncated(ui, &pimlog::short_url(&feed.url), 11.5, DIM(), 540.0, false);
                        ui.add(egui::Label::new(url));
                        ui.add_space(4.0);
                        let notice = torrents::settings().notice_read || autostart::is_demo();
                        if notice {
                            save |= check_box(ui, &mut feed.auto, "Add new torrents from this feed by itself").changed();
                        } else {
                            note(ui, "With a torrent you download from other people, and they can see your IP address. Only share work that you may share.");
                            read = action_button(ui, "I understand, let me switch it on", false).clicked();
                        }
                        egui::Grid::new("pim_feed").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                            field_label(ui, "With these words");
                            save |= ui.add_sized([400.0, 28.0], egui::TextEdit::singleline(&mut feed.include).hint_text("Everything; for example: linux 64|amd64").margin(vec2(8.0, 5.0))).changed();
                            ui.end_row();
                            field_label(ui, "Without");
                            save |= ui.add_sized([400.0, 28.0], egui::TextEdit::singleline(&mut feed.exclude).hint_text("beta arm").margin(vec2(8.0, 5.0))).changed();
                            ui.end_row();
                        });
                        note(ui, "All words must be in the title; a|b means a or b. What is in the feed already is not added by itself.");
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if feed.busy {
                                ui.add(egui::Spinner::new().size(14.0).color(ACCENT()));
                                ui.label(RichText::new("Looking\u{2026}").size(12.0).color(DIM()));
                            } else if action_button(ui, "Look now", false).clicked() {
                                feed.checked = None;
                            }
                            remove = action_button(ui, "Remove feed", false).clicked();
                            if let Some(error) = &feed.error {
                                ui.add(egui::Label::new(RichText::new(short_reason(error)).size(12.0).color(ERR())).wrap());
                            }
                        });
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical().id_salt("pim_feed_items").max_height(230.0).min_scrolled_height(230.0).auto_shrink([false, true]).show(ui, |ui| {
                            for item in feed.items.iter().take(300) {
                                let good = feeds::fits(&item.title, &feed.include, &feed.exclude);
                                ui.horizontal(|ui| {
                                    if ui.small_button("Download").clicked() {
                                        download = Some(item.link.clone());
                                    }
                                    let text = truncated(ui, &item.title, 12.5, if good { TEXT() } else { FAINT() }, 440.0, false);
                                    ui.add(egui::Label::new(text).sense(Sense::hover())).on_hover_text(&item.title);
                                });
                            }
                            if feed.items.is_empty() && !feed.busy && feed.error.is_none() && feed.checked.is_some() {
                                note(ui, "No torrents in this feed.");
                            }
                        });
                    });
                });
            });
        if add {
            let url = self.feeds.url.clone();
            if self.add_feed(&url) {
                self.feeds.url.clear();
            } else if !url.trim().is_empty() {
                self.status = "This is not an address of a feed, or it is in the list already.".into();
            }
        }
        if read {
            let mut settings = torrents::settings();
            settings.notice_read = true;
            torrents::set_settings(settings);
            self.save_config();
        }
        if remove && self.feeds.selected < self.feeds.list.len() {
            self.feeds.list.remove(self.feeds.selected);
            save = true;
        }
        if save {
            self.save_feeds();
        }
        if let Some(link) = download {
            let source = torrents::Source::of(&link, Vec::new()).unwrap_or_else(|| torrents::Source::Link(link, Vec::new()));
            self.add_torrent(source);
            open = false;
        }
        self.feeds.open = open;
    }

    /// Preview: `--demo-feeds`, `--demo-phone`.
    pub(crate) fn demo_more(&mut self, args: &[String]) {
        let has = |name: &str| args.iter().any(|a| a == name);
        if has("--demo-feeds") {
            self.show_tab(Tab::Torrents);
            self.feeds.demo();
        }
        if has("--demo-folders") {
            self.more.sort = true;
            self.more.rules.insert(0, more::Rule { name: String::new(), endings: String::new(), sites: "example.org".into(), folder: "Work".into() });
        }
        if has("--demo-proxy") {
            self.more.proxy = proxy::Settings { kind: proxy::Kind::Socks5, host: "proxy.example.com".into(), port: 1080, ..Default::default() };
        }
        if has("--demo-slow") {
            self.more.slow = more::Slow { on: true, hours: true, ..Default::default() };
        }
        if has("--demo-phone") {
            self.more.phone = remote::Settings { on: true, outside: true, ..Default::default() };
            self.more_ui.address = "192.168.1.20".into();
            // Not a real code.
            self.more_ui.code = Some("0123456789abcdef0123456789abcdef".into());
        }
        if has("--demo-copied") {
            self.more_ui.offer = Some(("https://example.org/files/holiday-video.mp4".into(), Instant::now()));
        }
    }
}

fn ago(time: u64) -> String {
    let seconds = unix_now().saturating_sub(time);
    let (n, unit) = match seconds {
        0..=119 => return "just now".into(),
        120..=7199 => (seconds / 60, "minutes"),
        7200..=172_799 => (seconds / 3600, "hours"),
        _ => (seconds / 86400, "days"),
    };
    format!("{n} {unit} ago")
}

/// Always black on white, with the empty edge that cameras need.
fn qr(ui: &mut egui::Ui, text: &str, size: f32) {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "QR code for the phone"));
    ui.painter().rect_filled(rect, 6.0, Color32::WHITE);
    let Ok(code) = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Low) else { return };
    let modules = code.size();
    // Whole pixels, so the squares have no lines between them.
    let scale = ui.ctx().pixels_per_point();
    let step = (size * scale / (modules + 8) as f32).floor().max(1.0) / scale;
    let start = rect.center() - vec2(1.0, 1.0) * (step * modules as f32 / 2.0);
    let start = egui::pos2((start.x * scale).round() / scale, (start.y * scale).round() / scale);
    let mut mesh = egui::Mesh::default();
    for y in 0..modules {
        for x in 0..modules {
            if code.get_module(x, y) {
                mesh.add_colored_rect(egui::Rect::from_min_size(start + vec2(x as f32 * step, y as f32 * step), vec2(step, step)), Color32::BLACK);
            }
        }
    }
    ui.painter().add(mesh);
}
