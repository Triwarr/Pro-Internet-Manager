//! 0.7.0: Options > Proxy. Downloads, updates, YouTube and streams use it, and torrents when it is
//! SOCKS5. What cannot use the proxy stops with an error; nothing goes around it.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Kind {
    #[default]
    None,
    Http,
    Socks5,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub kind: Kind,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// Only for this session: the settings file never has it. See `password_file`.
    #[serde(skip)]
    pub password: String,
}

static NOW: Mutex<(Kind, Option<String>)> = Mutex::new((Kind::None, None));

fn encoded(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Settings {
    /// None: not used, or not filled in completely.
    fn address(&self) -> Option<String> {
        let host = self.host.trim();
        if self.kind == Kind::None || host.is_empty() || self.port == 0 || host.contains(['/', '@', ' ']) {
            return None;
        }
        // socks5h: the proxy looks up the names too.
        let scheme = if self.kind == Kind::Http { "http" } else { "socks5h" };
        let login = if self.user.is_empty() { String::new() } else { format!("{}:{}@", encoded(&self.user), encoded(&self.password)) };
        let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_string() };
        Some(format!("{scheme}://{login}{host}:{}", self.port))
    }

    /// Switched on but not usable: downloads must not go out without it.
    pub(crate) fn incomplete(&self) -> bool {
        self.kind != Kind::None && self.address().is_none()
    }
}

pub(crate) fn set(settings: &Settings) {
    let new = (settings.kind, settings.address());
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    if *now != new {
        *now = new;
        drop(now);
        crate::torrents::new_engine();
        crate::pimlog::info(format!("Proxy: {:?}", settings.kind));
    }
}

pub(crate) fn url() -> Option<String> {
    let now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    match &*now {
        (Kind::None, _) => None,
        // Not filled in: an address that nobody answers, so nothing goes out directly.
        (kind, None) => Some(format!("{}://127.0.0.1:9", if *kind == Kind::Socks5 { "socks5h" } else { "http" })),
        (_, url) => url.clone(),
    }
}

pub(crate) fn is_socks() -> bool {
    NOW.lock().unwrap_or_else(|e| e.into_inner()).0 == Kind::Socks5
}

/// Every HTTP client of the app starts here. This computer itself is always reached directly.
pub(crate) fn builder() -> Result<reqwest::blocking::ClientBuilder, String> {
    let builder = reqwest::blocking::Client::builder();
    match url() {
        None => Ok(builder),
        Some(url) => {
            let proxy = reqwest::Proxy::all(url).map_err(|_| "the proxy address is not valid")?;
            Ok(builder.proxy(proxy.no_proxy(reqwest::NoProxy::from_string("localhost,127.0.0.1,::1"))))
        }
    }
}

/// yt-dlp and ffmpeg read these variables. Not on the command line: other users could see that.
pub(crate) fn for_child(command: &mut std::process::Command) {
    if let Some(url) = url() {
        for name in ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY"] {
            command.env(name, &url);
        }
        for name in ["no_proxy", "NO_PROXY"] {
            command.env(name, "localhost,127.0.0.1");
        }
    }
}

fn password_file() -> std::path::PathBuf {
    crate::paths::data_file("proxy-login")
}

/// The password has its own file that only this user can read.
pub(crate) fn save_password(password: &str) {
    let file = password_file();
    let result = if password.is_empty() { std::fs::remove_file(&file).or(Ok(())) } else { crate::download::write_atomic(&file, password.as_bytes()) };
    if let Err(error) = result {
        crate::pimlog::error(format!("The proxy login could not be saved: {error}"));
    }
}

pub(crate) fn load_password() -> String {
    std::fs::read_to_string(password_file()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let s = |kind, host: &str, port, user: &str| Settings { kind, host: host.into(), port, user: user.into(), password: "p@ss:w/rd".into() };
        assert_eq!(s(Kind::None, "a", 1, "").address(), None);
        assert_eq!(s(Kind::Http, " proxy.example ", 8080, "").address().unwrap(), "http://proxy.example:8080");
        assert_eq!(s(Kind::Socks5, "::1", 1080, "me").address().unwrap(), "socks5h://me:p%40ss%3Aw%2Frd@[::1]:1080");
        assert!(s(Kind::Socks5, "", 1080, "").incomplete() && s(Kind::Http, "evil@host", 1, "").incomplete());
        assert!(!serde_json::to_string(&s(Kind::Http, "h", 1, "u")).unwrap().contains("p@ss"));
    }
}
