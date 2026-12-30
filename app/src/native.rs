//! The line between the browser and this app that needs no port ("native messaging"). The app tells
//! every browser that it finds where it is, with a small file (Windows: and registry values). The
//! browser then starts a second copy of this program with a pipe, only for our own extension.
//!
//! That copy gives the extension the secret key for link.rs (0.8.0), and starts the real app when it
//! is not running (0.7.0; a choice in the options of the extension). Then it ends. The download
//! itself goes the normal way afterwards.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

pub(crate) const NAME: &str = "io.github.triwarr.pro_internet_manager";
const FIREFOX_ID: &str = "rust-download-manager@local";
/// The `key` in the manifest of the Chromium extension makes this name the same everywhere.
const CHROMIUM_ID: &str = "hfbkppnbognbngdklnbhebpioecphnll";
/// Up to 0.7.0: extensions that could start the app.
const OLD_LIST: &str = "browser-start.txt";

/// Was this copy started by a browser?
pub(crate) fn from_browser(args: &[String]) -> bool {
    args.first().is_some_and(|a| a.starts_with("chrome-extension://") || a.ends_with(&format!("{NAME}.json")))
}

fn read_message(input: &mut impl Read) -> Option<serde_json::Value> {
    let mut size = [0u8; 4];
    input.read_exact(&mut size).ok()?;
    let size = u32::from_ne_bytes(size) as usize;
    if size > 64 * 1024 {
        return None;
    }
    let mut body = vec![0u8; size];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn write_message(output: &mut impl Write, value: &serde_json::Value) -> std::io::Result<()> {
    let body = value.to_string();
    output.write_all(&(body.len() as u32).to_ne_bytes())?;
    output.write_all(body.as_bytes())?;
    output.flush()
}

fn answers() -> bool {
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], crate::api_port()));
    TcpStream::connect_timeout(&address, Duration::from_millis(500))
        .and_then(|mut stream| {
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            // "/version" and not "/ping": a ping from here would look like the extension.
            write!(stream, "GET /version HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
            let mut text = String::new();
            stream.read_to_string(&mut text)?;
            Ok(text.starts_with("HTTP/1.1 200"))
        })
        .unwrap_or(false)
}

/// The app must not get the pipes of the browser: they would stay open as long as the app runs, and
/// the browser would keep waiting.
#[cfg(windows)]
fn keep_pipes() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    for handle in [std::io::stdin().as_raw_handle(), std::io::stdout().as_raw_handle(), std::io::stderr().as_raw_handle()] {
        if !handle.is_null() {
            // SAFETY: a standard handle of this process; only a flag is changed.
            unsafe { SetHandleInformation(handle as _, HANDLE_FLAG_INHERIT, 0) };
        }
    }
}

fn start_app() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    #[cfg(target_os = "macos")]
    if let Some(app) = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")) {
        return Command::new("/usr/bin/open").arg("-g").arg("-a").arg(app).args(["--args", "--minimized"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|_| ());
    }
    let command = || {
        let mut command = Command::new(&exe);
        command.arg("--minimized").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Outside the job of the browser, which would end the app together with this copy.
        keep_pipes();
        const BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        if command().creation_flags(BREAKAWAY_FROM_JOB).spawn().is_ok() {
            return Ok(());
        }
        command().spawn().map(|_| ())
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let mut command = command();
        // SAFETY: only setsid, which may be called between fork and exec.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
        command.spawn().map(|_| ())
    }
}

/// The copy that the browser started. Returns the exit code.
pub(crate) fn run() -> i32 {
    let (mut input, mut output) = (std::io::stdin(), std::io::stdout());
    let Some(message) = read_message(&mut input) else { return 1 };
    let mut ok = answers();
    if !ok && message.get("start").and_then(|v| v.as_bool()) == Some(true) {
        match start_app() {
            Ok(()) => {
                crate::pimlog::info("Started by the browser extension");
                for _ in 0..100 {
                    std::thread::sleep(Duration::from_millis(200));
                    ok = answers();
                    if ok {
                        break;
                    }
                }
            }
            Err(error) => crate::pimlog::error(format!("The browser could not start the app: {error}")),
        }
    }
    let mut answer = serde_json::json!({ "ok": ok, "version": env!("CARGO_PKG_VERSION") });
    if message.get("key").is_some() {
        match crate::link::key() {
            Ok(key) => answer["key"] = crate::link::hex(&key).into(),
            Err(error) => crate::pimlog::error(error),
        }
    }
    write_message(&mut output, &answer).is_err() as i32
}

struct Place {
    folder: PathBuf,
    firefox: bool,
    /// Windows: where the browser looks for the file.
    #[cfg(windows)]
    keys: &'static [&'static str],
}

/// Folders where the browsers look for these files.
fn places() -> Vec<Place> {
    #[cfg(windows)]
    {
        let base = crate::paths::data_file("browser");
        vec![
            Place { folder: base.join("firefox"), firefox: true, keys: &[r"HKCU\Software\Mozilla\NativeMessagingHosts"] },
            Place {
                folder: base.join("chromium"),
                firefox: false,
                keys: &[r"HKCU\Software\Google\Chrome\NativeMessagingHosts", r"HKCU\Software\Chromium\NativeMessagingHosts", r"HKCU\Software\Microsoft\Edge\NativeMessagingHosts", r"HKCU\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts"],
            },
        ]
    }
    #[cfg(not(windows))]
    {
        let home = crate::platform::home();
        #[cfg(target_os = "macos")]
        let (base, firefox, chromium) = (
            home.join("Library/Application Support"),
            vec!["Mozilla", "librewolf", "zen", "Floorp", "Waterfox"],
            vec!["Google/Chrome", "Chromium", "Microsoft Edge", "BraveSoftware/Brave-Browser", "Vivaldi", "com.operasoftware.Opera"],
        );
        #[cfg(not(target_os = "macos"))]
        let (base, firefox, chromium) = (
            std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".config")),
            vec!["mozilla", "zen", "librewolf"],
            vec!["google-chrome", "google-chrome-beta", "chromium", "microsoft-edge", "BraveSoftware/Brave-Browser", "vivaldi", "opera"],
        );
        // Only for browsers that are there; the Firefox family looks in the folder of Mozilla too.
        let mut list = Vec::new();
        #[cfg(not(target_os = "macos"))]
        {
            list.push(Place { folder: home.join(".mozilla/native-messaging-hosts"), firefox: true });
            for name in [".librewolf", ".zen", ".floorp", ".waterfox"] {
                if home.join(name).is_dir() {
                    list.push(Place { folder: home.join(name).join("native-messaging-hosts"), firefox: true });
                }
            }
        }
        for name in firefox {
            if base.join(name).is_dir() || name == "Mozilla" {
                list.push(Place { folder: base.join(name).join(if cfg!(target_os = "macos") { "NativeMessagingHosts" } else { "native-messaging-hosts" }), firefox: true });
            }
        }
        for name in chromium {
            if base.join(name).is_dir() {
                list.push(Place { folder: base.join(name).join("NativeMessagingHosts"), firefox: false });
            }
        }
        list
    }
}

fn manifest(firefox: bool, exe: &str) -> String {
    let mut value = serde_json::json!({ "name": NAME, "description": "Connects the browser to Pro Internet Manager", "path": exe, "type": "stdio" });
    if firefox {
        value["allowed_extensions"] = serde_json::json!([FIREFOX_ID]);
    } else {
        value["allowed_origins"] = serde_json::json!([format!("chrome-extension://{CHROMIUM_ID}/")]);
    }
    serde_json::to_string_pretty(&value).unwrap_or_default()
}

#[cfg(windows)]
fn registry(key: &str, file: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let key = format!(r"{key}\{NAME}");
    let mut reg = Command::new("reg");
    reg.creation_flags(0x08000000);
    reg.args(["add", &key, "/ve", "/t", "REG_SZ", "/d", &file.display().to_string(), "/f"]);
    let out = reg.output()?;
    if out.status.success() { Ok(()) } else { Err(std::io::Error::other(String::from_utf8_lossy(&out.stderr).trim().to_string())) }
}

fn write_all() -> std::io::Result<()> {
    let exe = std::env::current_exe()?.display().to_string();
    let mut result = Ok(());
    for place in places() {
        let file = place.folder.join(format!("{NAME}.json"));
        let text = manifest(place.firefox, &exe);
        // One browser with a problem does not stop the others.
        let written = if std::fs::read_to_string(&file).is_ok_and(|old| old == text) {
            Ok(())
        } else {
            std::fs::create_dir_all(&place.folder).and_then(|_| crate::download::write_atomic(&file, text.as_bytes()))
        };
        #[cfg(windows)]
        let written = written.and_then(|_| place.keys.iter().try_for_each(|key| registry(key, &file)));
        if let Err(error) = written {
            result = Err(std::io::Error::other(format!("{}: {error}", file.display())));
        }
    }
    result
}

/// Extension 0.4.0 asks for this when its option "start the app" changes. The file is always there
/// now; only an old Chromium extension, with another name, cannot use it.
pub(crate) fn set(origin: &str, on: bool) -> Result<(), String> {
    let known = origin.starts_with("moz-extension://") || origin.trim_end_matches('/') == format!("chrome-extension://{CHROMIUM_ID}");
    if on && !known { Err("this browser extension is too old, install the new one (Options > Browser extension)".into()) } else { Ok(()) }
}

/// At every start: the app may have moved, or a browser was installed. A test copy on another port
/// leaves the files of the installed app alone.
pub(crate) fn refresh() {
    if crate::api_port() != crate::API_PORT {
        return;
    }
    std::thread::spawn(|| {
        let _ = std::fs::remove_file(crate::paths::data_file(OLD_LIST));
        if let Err(error) = write_all() {
            crate::pimlog::warn(format!("The browser cannot find this app by itself: {error}"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages() {
        let mut data = Vec::new();
        write_message(&mut data, &serde_json::json!({ "start": true })).unwrap();
        assert_eq!(&data[..4], &14u32.to_ne_bytes());
        assert_eq!(read_message(&mut &data[..]).unwrap()["start"], true);
        assert!(read_message(&mut &[255u8, 255, 255, 255, 0][..]).is_none() && read_message(&mut &data[..6]).is_none());
    }

    #[test]
    fn origins() {
        assert!(CHROMIUM_ID.len() == 32 && CHROMIUM_ID.bytes().all(|b| (b'a'..=b'p').contains(&b)));
        assert!(manifest(true, "/x").contains(FIREFOX_ID) && !manifest(true, "/x").contains("chrome") && manifest(false, "/x").contains(CHROMIUM_ID));
        assert!(set(&format!("chrome-extension://{CHROMIUM_ID}"), true).is_ok() && set("moz-extension://x", true).is_ok() && set("chrome-extension://other", true).is_err());
        // The name follows from the key in the manifest of the extension.
        let extension: serde_json::Value = serde_json::from_str(include_str!("../../extensions/chromium/manifest.json")).unwrap();
        let key = { use base64::Engine as _; base64::engine::general_purpose::STANDARD.decode(extension["key"].as_str().unwrap()).unwrap() };
        let id: String = { use sha2::Digest; crate::link::hex(&sha2::Sha256::digest(key))[..32].bytes().map(|b| (b'a' + (b as char).to_digit(16).unwrap() as u8) as char).collect() };
        assert_eq!(id, CHROMIUM_ID);
        assert!(from_browser(&["chrome-extension://abc/".into()]) && from_browser(&[format!("/h/{NAME}.json"), "x".into()]) && !from_browser(&["--minimized".into()]));
    }
}
