//! 0.8.0: the private line between the browser extension and the app.
//!
//! Both know a secret key. The app keeps it in `browser-key`, a file that only this user can read.
//! The extension gets it from the browser itself ("native messaging", see native.rs): the browser
//! only passes it on to our extension, and only asks the program that this app registered. A browser
//! without that (Flatpak, Snap) gets the key by copy and paste.
//!
//! Every request and every answer is encrypted and signed with that key (AES-256-GCM). So a program
//! without the key cannot add a download, and a program that took over port 18500 cannot read a
//! cookie or pretend that a download was added.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use serde_json::{Value, json};

const FILE: &str = "browser-key";
/// A request is only accepted this long, and only once.
const FRESH: u64 = 120;

pub(crate) type Key = [u8; 32];

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    aws_lc_rs::rand::fill(&mut bytes).map_err(|_| "no random numbers".to_string())?;
    Ok(bytes)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u8>> = text.bytes().map(|b| (b as char).to_digit(16).map(|d| d as u8)).collect();
    digits.filter(|d| d.len() % 2 == 0).map(|d| d.chunks(2).map(|p| p[0] << 4 | p[1]).collect())
}

/// A word that cannot be guessed.
pub(crate) fn random_word() -> Result<String, String> {
    random::<16>().map(|b| hex(&b))
}

/// Reads the key, or makes one. The browser can ask while the app makes it, so only one of them can.
fn key_in(path: &Path) -> Result<Key, String> {
    for attempt in 0..20 {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                if let Some(key) = unhex(text.trim()).and_then(|k| Key::try_from(k).ok()) {
                    return Ok(key);
                }
                // Another copy may be writing it right now; after a second it is just damaged.
                if attempt > 10 {
                    let _ = std::fs::remove_file(path);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(_) => {
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                if let Some(folder) = path.parent() {
                    let _ = std::fs::create_dir_all(folder);
                }
                match options.open(path) {
                    Ok(mut file) => file.write_all(hex(&random::<32>()?).as_bytes()).and_then(|_| file.sync_all()).map_err(|e| e.to_string())?,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(format!("the key for the browser could not be saved: {e}")),
                }
            }
        }
    }
    Err("the key for the browser cannot be read".into())
}

pub(crate) fn key() -> Result<Key, String> {
    static KEY: OnceLock<Key> = OnceLock::new();
    if let Some(key) = KEY.get() {
        return Ok(*key);
    }
    let key = key_in(&crate::paths::data_file(FILE))?;
    Ok(*KEY.get_or_init(|| key))
}

fn cipher(key: &Key) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).expect("the key has 32 bytes"))
}

/// `purpose` is signed too, so an answer can never be used as a request or for another request.
fn seal(key: &Key, purpose: &str, value: &Value) -> Result<Value, String> {
    let iv = random::<12>()?;
    let mut data = value.to_string().into_bytes();
    cipher(key).seal_in_place_append_tag(Nonce::assume_unique_for_key(iv), Aad::from(purpose), &mut data).map_err(|_| "could not encrypt".to_string())?;
    Ok(json!({ "iv": hex(&iv), "data": hex(&data) }))
}

fn open(key: &Key, purpose: &str, sealed: &Value) -> Option<(String, Value)> {
    let iv_text = sealed.get("iv")?.as_str()?;
    let iv: [u8; 12] = unhex(iv_text)?.try_into().ok()?;
    let mut data = unhex(sealed.get("data")?.as_str()?)?;
    let plain = cipher(key).open_in_place(Nonce::assume_unique_for_key(iv), Aad::from(purpose), &mut data).ok()?;
    Some((iv_text.to_string(), serde_json::from_slice(plain).ok()?))
}

const REQUEST: &str = "pim-request";

fn answer_to(iv: &str) -> String {
    format!("pim-answer:{iv}")
}

pub(crate) struct Request {
    iv: String,
    pub value: Value,
}

/// Opens a request. None: made with another key, changed, too old, or sent for the second time.
fn open_request(key: &Key, sealed: &Value, now: u64) -> Option<Request> {
    static SEEN: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
    let (iv, value) = open(key, REQUEST, sealed)?;
    let time = value.get("time")?.as_u64()?;
    if time.abs_diff(now) > FRESH {
        return None;
    }
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_default();
    seen.retain(|_, time| time.abs_diff(now) <= 2 * FRESH);
    seen.insert(iv.to_ascii_lowercase(), time).is_none().then_some(Request { iv, value })
}

pub(crate) fn receive(body: &[u8]) -> Option<Request> {
    open_request(&key().ok()?, &serde_json::from_slice(body).ok()?, crate::unix_now())
}

impl Request {
    pub(crate) fn answer(&self, value: &Value) -> Result<String, String> {
        seal(&key()?, &answer_to(&self.iv), value).map(|v| v.to_string())
    }
}

/// A request to the running copy of the app, from a second copy. Gives the body and a way to read
/// the answer.
pub(crate) fn request(mut value: Value) -> Result<(String, impl Fn(&str) -> Option<Value>), String> {
    let key = key()?;
    value["time"] = crate::unix_now().into();
    let sealed = seal(&key, REQUEST, &value)?;
    let iv = sealed["iv"].as_str().unwrap_or_default().to_string();
    Ok((sealed.to_string(), move |text: &str| open(&key, &answer_to(&iv), &serde_json::from_str(text).ok()?).map(|(_, v)| v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_with_the_key_and_only_once() {
        let (key, other) = ([7u8; 32], [8u8; 32]);
        let sealed = seal(&key, REQUEST, &json!({ "url": "https://example.org/", "time": 1000, "headers": { "Cookie": "sid=secret" } })).unwrap();
        assert!(!sealed.to_string().contains("secret") && !sealed.to_string().contains(&hex(b"secret")));
        assert!(open_request(&other, &sealed, 1000).is_none(), "another key");
        assert!(open_request(&key, &sealed, 1000 + FRESH + 1).is_none(), "too old");
        let mut changed = sealed.clone();
        let data = changed["data"].as_str().unwrap().to_string();
        changed["data"] = (if data.starts_with('0') { format!("1{}", &data[1..]) } else { format!("0{}", &data[1..]) }).into();
        assert!(open_request(&key, &changed, 1000).is_none(), "changed");
        let request = open_request(&key, &sealed, 1010).unwrap();
        assert_eq!(request.value["url"], "https://example.org/");
        assert!(open_request(&key, &sealed, 1010).is_none(), "the second time");
        // An answer only fits its own request.
        let answer = seal(&key, &answer_to(&request.iv), &json!({ "ok": true })).unwrap();
        assert!(open(&key, &answer_to(&request.iv), &answer).is_some() && open(&key, &answer_to("00"), &answer).is_none() && open(&key, REQUEST, &answer).is_none());
        for bad in [json!({}), json!({ "iv": "zz", "data": "00" }), json!({ "iv": "00", "data": "00" }), json!({ "iv": hex(&[0; 12]), "data": "é" })] {
            assert!(open_request(&key, &bad, 1000).is_none());
        }
    }

    #[test]
    fn key_file() {
        let dir = std::env::temp_dir().join(format!("pim-key-{}", crate::download::new_uuid()));
        let path = dir.join(FILE);
        // Several at once end up with the same key.
        let keys: Vec<Key> = std::thread::scope(|s| (0..8).map(|_| s.spawn(|| key_in(&path).unwrap())).collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap()).collect());
        assert!(keys.iter().all(|k| *k == keys[0] && *k != [0; 32]));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::write(&path, "damaged").unwrap();
        assert_ne!(key_in(&path).unwrap(), keys[0]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
