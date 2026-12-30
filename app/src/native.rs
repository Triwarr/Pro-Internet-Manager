//! 0.7.0: the browser starts this app when it is not running ("native messaging"). The user
//! switches it on in the options of the browser extension; only then the small files (Windows: and
//! registry values) that tell the browser where the app is are written.
//!
//! The browser starts a second copy of this program with a pipe. That copy starts the real app,
//! waits until it answers, and ends. The download itself goes the normal way afterwards.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

pub(crate) const NAME: &str = "io.github.triwarr.pro_internet_manager";
const FIREFOX_ID: &str = "rust-download-manager@local";
/// Origins of the Chromium extensions that may start the app, one per line.
const LIST: &str = "browser-start.txt";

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
    write_message(&mut output, &serde_json::json!({ "ok": ok })).is_err() as i32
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

fn manifest(firefox: bool, exe: &str, origins: &[String]) -> String {
    let mut value = serde_json::json!({ "name": NAME, "description": "Starts Pro Internet Manager", "path": exe, "type": "stdio" });
    if firefox {
        value["allowed_extensions"] = serde_json::json!([FIREFOX_ID]);
    } else {
        value["allowed_origins"] = serde_json::json!(origins);
    }
    serde_json::to_string_pretty(&value).unwrap_or_default()
}

#[cfg(windows)]
fn registry(key: &str, file: Option<&std::path::Path>) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let key = format!(r"{key}\{NAME}");
    let mut reg = Command::new("reg");
    reg.creation_flags(0x08000000);
    match file {
        Some(file) => reg.args(["add", &key, "/ve", "/t", "REG_SZ", "/d", &file.display().to_string(), "/f"]),
        None => reg.args(["delete", &key, "/f"]),
    };
    let out = reg.output()?;
    if out.status.success() || file.is_none() { Ok(()) } else { Err(std::io::Error::other(String::from_utf8_lossy(&out.stderr).trim().to_string())) }
}

fn list_file() -> PathBuf {
    crate::paths::data_file(LIST)
}

fn known() -> Option<Vec<String>> {
    std::fs::read_to_string(list_file()).ok().map(|t| t.lines().map(str::to_string).filter(|l| !l.is_empty()).collect())
}

/// Origin of an extension as the browser sends it: `chrome-extension://<32 letters>`.
fn valid_origin(origin: &str) -> Option<String> {
    let id = origin.strip_prefix("chrome-extension://")?.trim_end_matches('/');
    (id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))).then(|| format!("chrome-extension://{id}/"))
}

/// In the list for the Firefox kind, which has a fixed name instead of an origin.
const FIREFOX: &str = "firefox";

fn write_all(origins: &[String]) -> std::io::Result<()> {
    let exe = std::env::current_exe()?.display().to_string();
    let chromium: Vec<String> = origins.iter().filter(|o| *o != FIREFOX).cloned().collect();
    for place in places() {
        if !(if place.firefox { chromium.len() < origins.len() } else { !chromium.is_empty() }) {
            remove(&place);
            continue;
        }
        std::fs::create_dir_all(&place.folder)?;
        let file = place.folder.join(format!("{NAME}.json"));
        crate::download::write_atomic(&file, manifest(place.firefox, &exe, &chromium).as_bytes())?;
        #[cfg(windows)]
        for key in place.keys {
            registry(key, Some(&file))?;
        }
    }
    Ok(())
}

/// The user switched it on or off in the options of the extension with this origin. Each browser
/// kind is switched by itself.
pub(crate) fn set(origin: &str, on: bool) -> Result<(), String> {
    let entry = if origin.starts_with("moz-extension://") { Some(FIREFOX.to_string()) } else { valid_origin(origin) };
    let Some(entry) = entry else { return Err("unknown extension".into()) };
    let mut origins = known().unwrap_or_default();
    origins.retain(|o| *o != entry);
    if on {
        origins.push(entry);
    }
    let saved = if origins.is_empty() {
        places().iter().for_each(remove);
        std::fs::remove_file(list_file()).or(Ok(()))
    } else {
        crate::download::write_atomic(&list_file(), origins.join("\n").as_bytes()).and_then(|_| write_all(&origins))
    };
    saved.map_err(|e| e.to_string())?;
    crate::pimlog::info(format!("The browser may start this app: {}", if on { "on" } else { "off" }));
    Ok(())
}

fn remove(place: &Place) {
    let _ = std::fs::remove_file(place.folder.join(format!("{NAME}.json")));
    #[cfg(windows)]
    for key in place.keys {
        let _ = registry(key, None);
    }
}

/// At every start: the app may have moved, or a browser was installed.
pub(crate) fn refresh() {
    std::thread::spawn(|| {
        if let Some(origins) = known() {
            if let Err(error) = write_all(&origins) {
                crate::pimlog::warn(format!("Start from the browser: {error}"));
            }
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
        let id = "abcdefghijklmnopabcdefghijklmnop";
        assert_eq!(valid_origin(&format!("chrome-extension://{id}")).unwrap(), format!("chrome-extension://{id}/"));
        assert!(valid_origin("moz-extension://x").is_none() && valid_origin("chrome-extension://*").is_none());
        assert!(manifest(true, "/x", &[]).contains(FIREFOX_ID) && !manifest(false, "/x", &["o".into()]).contains(FIREFOX_ID));
        assert!(from_browser(&["chrome-extension://abc/".into()]) && from_browser(&[format!("/h/{NAME}.json"), "x".into()]) && !from_browser(&["--minimized".into()]));
    }
}
