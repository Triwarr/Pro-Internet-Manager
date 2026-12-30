//! 0.7.0: Options > Phone. A small web page to add, pause and resume downloads from a phone.
//!
//! - Off by default. "Also from outside my home" is a second switch, also off.
//! - Always HTTPS, with a certificate that is made on this computer.
//! - A phone gets its own long key with a code that works once and for 10 minutes. Only a
//!   checksum of the key is saved, and the user can remove a phone at any time.
//! - The page can add links, pause, resume, and see names and progress. Nothing else: no deleting,
//!   no settings, no folders.
//! - Addresses that try wrong keys are locked out. Everything has a limit in size and time.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{pimlog, unix_now};

const PHONES: &str = "phones.json";
const CERTIFICATE: &str = "phone-certificate.pem";
const PRIVATE: &str = "phone-certificate-key.pem";
const CODE_TIME: Duration = Duration::from_secs(600);
const LOCKED_TIME: Duration = Duration::from_secs(15 * 60);
/// Wrong keys or codes from one address before it is locked out.
const WRONG: u32 = 5;
const MAX_CONNECTIONS: usize = 48;
const MAX_PER_ADDRESS: usize = 12;
const REQUEST_TIME: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub on: bool,
    pub outside: bool,
    /// Ask the router to open the port.
    pub router: bool,
    pub port: u16,
    /// Own name or address for outside, for example of a DynDNS service.
    pub address: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { on: false, outside: false, router: true, port: 18543, address: String::new() }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Phone {
    pub name: String,
    /// SHA-256 of its key.
    hash: String,
    pub added: u64,
    #[serde(default)]
    pub seen: u64,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Command {
    Add(String),
    Pause(u64),
    Resume(u64),
}

struct Wrong {
    count: u32,
    last: Instant,
}

#[derive(Default)]
struct Shared {
    phones: Vec<Phone>,
    code: Option<(String, Instant)>,
    wrong: HashMap<IpAddr, Wrong>,
    open: HashMap<IpAddr, usize>,
}

/// What Options shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub running: bool,
    pub error: Option<String>,
    pub router: Option<Result<String, String>>,
}

pub(crate) struct Server {
    settings: Settings,
    stop: Arc<AtomicBool>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
static STATE: Mutex<State> = Mutex::new(State { running: false, error: None, router: None });
static LIST: Mutex<String> = Mutex::new(String::new());
/// When a phone last asked for the list.
static ASKED: AtomicU64 = AtomicU64::new(0);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn with<T>(f: impl FnOnce(&mut Shared) -> T) -> T {
    let mut shared = lock(&SHARED);
    f(shared.get_or_insert_with(|| {
        let phones = std::fs::read_to_string(data_file(PHONES)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Shared { phones, ..Default::default() }
    }))
}

fn save(phones: &[Phone]) {
    if let Ok(text) = serde_json::to_vec_pretty(phones) {
        if let Err(error) = crate::download::write_atomic(&data_file(PHONES), &text) {
            pimlog::error(format!("The list of phones could not be saved: {error}"));
        }
    }
}

#[cfg(not(test))]
use crate::paths::data_file;

/// Tests never touch the files of the user.
#[cfg(test)]
fn data_file(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("pim-phone-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&folder);
    folder.join(name)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn secret(bytes: usize) -> String {
    let mut data = vec![0u8; bytes];
    aws_lc_rs::rand::fill(&mut data).expect("random numbers");
    hex(&data)
}

fn hash(key: &str) -> String {
    hex(&Sha256::digest(key.as_bytes()))
}

fn same(a: &str, b: &str) -> bool {
    aws_lc_rs::constant_time::verify_slices_are_equal(a.as_bytes(), b.as_bytes()).is_ok()
}

// ---------------------------------------------------------------------------------------------
// For the window

pub(crate) fn state() -> State {
    lock(&STATE).clone()
}

pub(crate) fn phones() -> Vec<Phone> {
    with(|s| s.phones.clone())
}

pub(crate) fn remove(index: usize) {
    with(|s| {
        if index < s.phones.len() {
            let phone = s.phones.remove(index);
            pimlog::info(format!("Phone removed: {}", phone.name));
            save(&s.phones);
        }
    });
}

/// A new code for one phone. The one before it stops working.
pub(crate) fn new_code() -> String {
    let code = secret(16);
    with(|s| s.code = Some((code.clone(), Instant::now())));
    code
}

/// Time left of the code that is shown; None when it was used or is too old.
pub(crate) fn code_left() -> Option<Duration> {
    with(|s| s.code.as_ref().and_then(|(_, made)| CODE_TIME.checked_sub(made.elapsed())))
}

pub(crate) fn cancel_code() {
    with(|s| s.code = None);
}

/// Somebody is looking at the page.
pub(crate) fn watched() -> bool {
    unix_now().saturating_sub(ASKED.load(Ordering::Relaxed)) < 15
}

pub(crate) fn set_list(json: String) {
    *lock(&LIST) = json;
}

/// Addresses of this computer that a phone at home (or in the same VPN) can use.
pub(crate) fn home_addresses() -> Vec<(Ipv4Addr, String)> {
    use network_interface::NetworkInterfaceConfig;
    let mut list = Vec::new();
    for card in network_interface::NetworkInterface::show().unwrap_or_default() {
        for address in card.addr {
            if let IpAddr::V4(ip) = address.ip() {
                let virtual_card = ["docker", "br-", "veth", "virbr", "vEthernet", "VirtualBox", "VMware", "podman"].iter().any(|n| card.name.starts_with(n));
                if !ip.is_loopback() && !ip.is_link_local() && at_home(IpAddr::V4(ip)) && !virtual_card && !list.iter().any(|(a, _)| *a == ip) {
                    list.push((ip, card.name.clone()));
                }
            }
        }
    }
    // The connection that goes to the internet first.
    let main = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|_| s.local_addr())).ok().map(|a| a.ip());
    list.sort_by_key(|(ip, _)| Some(IpAddr::V4(*ip)) != main);
    list
}

/// SHA-256 of the certificate, as browsers show it.
pub(crate) fn fingerprint() -> Option<String> {
    let pem = std::fs::read_to_string(data_file(CERTIFICATE)).ok()?;
    let der = rustls_pem(&pem)?;
    Some(Sha256::digest(&der).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":"))
}

// ---------------------------------------------------------------------------------------------
// Certificate

fn rustls_pem(pem: &str) -> Option<Vec<u8>> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    CertificateDer::from_pem_slice(pem.as_bytes()).ok().map(|c| c.to_vec())
}

fn certificate() -> Result<(Vec<u8>, Vec<u8>), String> {
    use rustls::pki_types::{PrivateKeyDer, pem::PemObject};
    let (file, private) = (data_file(CERTIFICATE), data_file(PRIVATE));
    // Made again long before it ends; phones then show the warning once more.
    const DAYS: i64 = 800;
    let fresh = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() < (DAYS as u64 - 60) * 86400);
    let load = || -> Option<(Vec<u8>, Vec<u8>)> {
        let certificate = rustls_pem(&std::fs::read_to_string(&file).ok()?)?;
        let key = PrivateKeyDer::from_pem_slice(std::fs::read_to_string(&private).ok()?.as_bytes()).ok()?;
        Some((certificate, key.secret_der().to_vec()))
    };
    if let Some(pair) = load().filter(|_| fresh) {
        return Ok(pair);
    }
    let mut params = rcgen::CertificateParams::new(vec!["pro-internet-manager.local".to_string()]).map_err(|e| e.to_string())?;
    params.distinguished_name = rcgen::DistinguishedName::new();
    params.distinguished_name.push(rcgen::DnType::CommonName, "Pro Internet Manager");
    let today = chrono::Utc::now().date_naive();
    let date = |days: i64| {
        use chrono::Datelike;
        let day = today + chrono::Duration::days(days);
        rcgen::date_time_ymd(day.year(), day.month() as u8, day.day() as u8)
    };
    params.not_before = date(-1);
    params.not_after = date(DAYS);
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
    let made = params.self_signed(&key).map_err(|e| e.to_string())?;
    let write = |path: &std::path::Path, text: String| crate::download::write_atomic(path, text.as_bytes()).map_err(|e| format!("the certificate could not be saved: {e}"));
    write(&private, key.serialize_pem())?;
    write(&file, made.pem())?;
    pimlog::info("Phone: a new certificate was made");
    load().ok_or_else(|| "the certificate could not be read".into())
}

fn tls() -> Result<Arc<rustls::ServerConfig>, String> {
    let (certificate, key) = certificate()?;
    let key = rustls::pki_types::PrivateKeyDer::try_from(key).map_err(|e| e.to_string())?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(vec![certificate.into()], key)
        .map_err(|e| e.to_string())?;
    Ok(Arc::new(config))
}

// ---------------------------------------------------------------------------------------------
// The server

/// An address in the home network, on this computer, or in a VPN like Tailscale (100.64.0.0/10).
pub(crate) fn at_home(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local() || shared_address(ip),
        IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(ip) => at_home(IpAddr::V4(ip)),
            None => ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00 || (ip.segments()[0] & 0xffc0) == 0xfe80,
        },
    }
}

/// 100.64.0.0/10: used by Tailscale, and by providers that share one address between customers.
fn shared_address(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}

impl Server {
    /// Starts, stops or changes the server so that it fits the settings.
    pub(crate) fn update(slot: &mut Option<Server>, settings: &Settings, commands: &Sender<Command>) {
        if slot.as_ref().is_some_and(|s| s.settings == Settings { address: s.settings.address.clone(), ..settings.clone() }) || (slot.is_none() && !settings.on) {
            return;
        }
        *slot = None;
        *lock(&STATE) = State::default();
        if settings.on {
            *slot = Some(Self::start(settings.clone(), commands.clone()));
        } else {
            cancel_code();
        }
    }

    fn start(settings: Settings, commands: Sender<Command>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let server = Self { settings: settings.clone(), stop: stop.clone() };
        std::thread::spawn(move || {
            let begin = || -> Result<(TcpListener, Arc<rustls::ServerConfig>), String> {
                let tls = tls()?;
                // The one before may still be closing.
                let mut tries = 0;
                loop {
                    match TcpListener::bind(("0.0.0.0", settings.port)) {
                        Ok(listener) => return Ok((listener, tls)),
                        Err(_) if tries < 20 && !stop.load(Ordering::SeqCst) => {
                            tries += 1;
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        Err(error) => return Err(format!("port {}: {error}", settings.port)),
                    }
                }
            };
            let (listener, tls) = match begin() {
                Ok(ready) => ready,
                Err(error) => {
                    pimlog::error(format!("Phone: {error}"));
                    if !stop.load(Ordering::SeqCst) {
                        lock(&STATE).error = Some(error);
                    }
                    return;
                }
            };
            if stop.load(Ordering::SeqCst) {
                return;
            }
            pimlog::info(format!("Phone: listening on port {}, outside {}", settings.port, if settings.outside { "on" } else { "off" }));
            lock(&STATE).running = true;
            if settings.outside && settings.router {
                let (port, stop) = (settings.port, stop.clone());
                std::thread::spawn(move || open_router(port, &stop));
            }
            let _ = listener.set_nonblocking(true);
            while !stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, from)) => accept(stream, from, settings.outside, &tls, &commands, &stop),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                    Err(_) => std::thread::sleep(Duration::from_millis(200)),
                }
            }
        });
        server
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

static CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

/// Counts the connections of an address while it lives.
struct Slot(IpAddr);

impl Slot {
    fn take(ip: IpAddr) -> Option<Self> {
        if CONNECTIONS.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            CONNECTIONS.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        let free = with(|s| {
            let count = s.open.entry(ip).or_default();
            *count += 1;
            *count <= MAX_PER_ADDRESS
        });
        let slot = Self(ip);
        free.then_some(slot)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        CONNECTIONS.fetch_sub(1, Ordering::SeqCst);
        with(|s| {
            if let Some(count) = s.open.get_mut(&self.0) {
                *count -= 1;
                if *count == 0 {
                    s.open.remove(&self.0);
                }
            }
        });
    }
}

/// Did the connection arrive on a VPN? Providers use 100.64.0.0/10 too, and their other customers
/// are not "at home".
fn over_vpn(local: IpAddr) -> bool {
    use network_interface::NetworkInterfaceConfig;
    let local = local.to_canonical();
    network_interface::NetworkInterface::show().unwrap_or_default().iter().any(|card| {
        let name = card.name.to_ascii_lowercase();
        ["tailscale", "wg", "utun", "zt", "nordlynx"].iter().any(|n| name.starts_with(n)) && card.addr.iter().any(|a| a.ip() == local)
    })
}

fn accept(stream: TcpStream, from: SocketAddr, outside: bool, tls: &Arc<rustls::ServerConfig>, commands: &Sender<Command>, stop: &Arc<AtomicBool>) {
    let ip = from.ip().to_canonical();
    let provider = matches!(ip, IpAddr::V4(v4) if shared_address(v4));
    if !outside && (!at_home(ip) || (provider && !stream.local_addr().is_ok_and(|a| over_vpn(a.ip())))) {
        pimlog::warn(format!("Phone: refused a connection from outside ({ip})"));
        return;
    }
    let Some(slot) = Slot::take(ip) else { return };
    let (tls, commands, stop) = (tls.clone(), commands.clone(), stop.clone());
    let _ = std::thread::Builder::new().name("pim-phone".into()).spawn(move || {
        let _slot = slot;
        let _ = serve(stream, ip, tls, &commands, &stop);
    });
}

/// Reading ends at a fixed time, also when the other side sends one byte now and then.
struct Timed {
    stream: TcpStream,
    until: Instant,
}

impl Timed {
    fn left(&self) -> std::io::Result<Duration> {
        self.until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()).ok_or_else(|| std::io::ErrorKind::TimedOut.into())
    }
}

impl Read for Timed {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.stream.set_read_timeout(Some(self.left()?))?;
        self.stream.read(buffer)
    }
}

impl Write for Timed {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(Some(self.left()?))?;
        self.stream.write(buffer)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

struct Request {
    method: String,
    path: String,
    key: Option<String>,
    agent: String,
    body: Vec<u8>,
}

fn read_request(reader: &mut BufReader<rustls::StreamOwned<rustls::ServerConnection, Timed>>) -> std::io::Result<Option<Request>> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let mut left = 16 * 1024u64;
    let mut line = |reader: &mut BufReader<_>| -> std::io::Result<String> {
        let mut text = Vec::new();
        let count = Read::take(&mut *reader, left).read_until(b'\n', &mut text)? as u64;
        left -= count;
        if left == 0 || (count > 0 && !text.ends_with(b"\n")) {
            return Err(bad());
        }
        String::from_utf8(text).map_err(|_| bad())
    };
    let first = line(reader)?;
    let mut words = first.split_whitespace();
    let (Some(method), Some(path)) = (words.next(), words.next()) else { return Ok(None) };
    let mut request = Request { method: method.into(), path: path.split('?').next().unwrap_or("").into(), key: None, agent: String::new(), body: Vec::new() };
    let mut length = 0usize;
    loop {
        let text = line(reader)?;
        if text.trim_end().is_empty() {
            break;
        }
        let (name, value) = text.split_once(':').ok_or_else(bad)?;
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "authorization" => request.key = value.strip_prefix("Bearer ").map(|k| k.trim().to_string()),
            "user-agent" => request.agent = value.to_string(),
            "content-length" => length = value.parse().map_err(|_| bad())?,
            "transfer-encoding" => return Err(bad()),
            _ => {}
        }
    }
    if length > 32 * 1024 {
        return Err(bad());
    }
    request.body = vec![0u8; length];
    reader.read_exact(&mut request.body)?;
    Ok(Some(request))
}

fn serve(stream: TcpStream, ip: IpAddr, tls: Arc<rustls::ServerConfig>, commands: &Sender<Command>, stop: &AtomicBool) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    let _ = stream.set_nodelay(true);
    let mut stream = Timed { stream, until: Instant::now() + REQUEST_TIME };
    // Somebody typed http://.
    let mut first = [0u8; 1];
    stream.stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    if stream.stream.peek(&mut first)? == 1 && first[0] != 0x16 {
        let text = "This page needs https:// in front of the address.";
        write!(stream, "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len())?;
        let _ = stream.stream.shutdown(std::net::Shutdown::Write);
        let _ = stream.read(&mut [0u8; 4096]);
        return Ok(());
    }
    let connection = rustls::ServerConnection::new(tls).map_err(std::io::Error::other)?;
    let mut reader = BufReader::new(rustls::StreamOwned::new(connection, stream));
    // Several requests over one connection, so the phone does not start again every two seconds.
    for _ in 0..500 {
        let Some(request) = read_request(&mut reader)? else { break };
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let answer = handle(&request, ip, commands);
        let reason = match answer.status {
            200 => "OK",
            401 => "Unauthorized",
            404 => "Not Found",
            429 => "Too Many Requests",
            _ => "Bad Request",
        };
        // Without a good key there is nothing to keep the connection open for.
        let close = matches!(answer.status, 401 | 429);
        let connection = if close { "Connection: close\r\n" } else { "" };
        let head = format!(
            "HTTP/1.1 {} {reason}\r\nContent-Type: {}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n{connection}\r\n",
            answer.status,
            answer.kind,
            answer.body.len()
        );
        let output = reader.get_mut();
        output.sock.until = Instant::now() + REQUEST_TIME;
        output.write_all(head.as_bytes())?;
        output.write_all(answer.body.as_bytes())?;
        output.flush()?;
        reader.get_mut().sock.until = Instant::now() + REQUEST_TIME;
        if close {
            break;
        }
    }
    let output = reader.get_mut();
    output.conn.send_close_notify();
    let _ = output.flush();
    Ok(())
}

struct Answer {
    status: u16,
    kind: &'static str,
    body: String,
}

fn json(status: u16, value: serde_json::Value) -> Answer {
    Answer { status, kind: "application/json", body: value.to_string() }
}

fn refused(status: u16, text: &str) -> Answer {
    json(status, serde_json::json!({ "error": text }))
}

fn locked(ip: IpAddr) -> bool {
    with(|s| {
        s.wrong.retain(|_, w| w.last.elapsed() < LOCKED_TIME);
        s.wrong.get(&ip).is_some_and(|w| w.count >= WRONG)
    })
}

fn wrong(ip: IpAddr) {
    with(|s| {
        // So many addresses cannot fill the memory.
        if s.wrong.len() > 10_000 {
            s.wrong.clear();
        }
        let entry = s.wrong.entry(ip).or_insert(Wrong { count: 0, last: Instant::now() });
        entry.count += 1;
        entry.last = Instant::now();
        if entry.count == WRONG {
            pimlog::warn(format!("Phone: {ip} used {WRONG} wrong keys and is locked out for 15 minutes"));
        }
    });
}

/// "iPhone", "Android phone": only a hint for the list, the browser can say anything.
fn device_name(agent: &str) -> &'static str {
    [("iPhone", "iPhone"), ("iPad", "iPad"), ("Android", "Android phone"), ("Windows", "Windows computer"), ("Macintosh", "Mac or iPad"), ("Linux", "Linux computer")]
        .iter()
        .find(|(part, _)| agent.contains(part))
        .map_or("Phone", |(_, name)| name)
}

fn handle(request: &Request, ip: IpAddr, commands: &Sender<Command>) -> Answer {
    let page = |kind, body: &str| Answer { status: 200, kind, body: body.to_string() };
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => return page("text/html", include_str!("phone/index.html")),
        ("GET", "/app.js") => return page("text/javascript", include_str!("phone/app.js")),
        ("GET", "/style.css") => return page("text/css", include_str!("phone/style.css")),
        (_, path) if !path.starts_with("/api/") => return refused(404, "not found"),
        _ => {}
    }
    if locked(ip) {
        return refused(429, "Too many wrong tries. Wait 15 minutes.");
    }
    let body: serde_json::Value = if request.body.is_empty() { serde_json::Value::Null } else { serde_json::from_slice(&request.body).unwrap_or_default() };
    if (request.method.as_str(), request.path.as_str()) == ("POST", "/api/pair") {
        let given = body.get("code").and_then(|v| v.as_str()).unwrap_or("");
        let old = request.key.as_deref().map(hash);
        let key = with(|s| {
            let fits = s.code.as_ref().is_some_and(|(code, made)| made.elapsed() < CODE_TIME && same(code, given));
            fits.then(|| {
                s.code = None;
                // The same phone again: a new key in the place of the old one.
                if let Some(old) = &old {
                    s.phones.retain(|p| !same(&p.hash, old));
                }
                let key = secret(32);
                let base = device_name(&request.agent);
                let name = (1..).map(|n| if n == 1 { base.to_string() } else { format!("{base} {n}") }).find(|n| !s.phones.iter().any(|p| p.name == *n)).unwrap_or_default();
                pimlog::info(format!("Phone connected: {name}"));
                s.phones.push(Phone { name, hash: hash(&key), added: unix_now(), seen: unix_now() });
                save(&s.phones);
                key
            })
        });
        return match key {
            Some(key) => json(200, serde_json::json!({ "key": key })),
            None => {
                wrong(ip);
                refused(401, "This code was used already or is too old. Make a new one on the computer.")
            }
        };
    }
    let Some(key) = &request.key else { return refused(401, "This phone is not connected.") };
    let given = hash(key);
    let known = with(|s| {
        let phone = s.phones.iter_mut().find(|p| same(&p.hash, &given))?;
        let before = std::mem::replace(&mut phone.seen, unix_now());
        // Not on every request.
        if unix_now().saturating_sub(before) > 3600 {
            save(&s.phones);
        }
        s.wrong.remove(&ip);
        Some(())
    });
    if known.is_none() {
        wrong(ip);
        return refused(401, "This phone was removed on the computer.");
    }
    let id = || body.get("id").and_then(|v| v.as_u64());
    let command = match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/api/list") => {
            ASKED.store(unix_now(), Ordering::Relaxed);
            let list = lock(&LIST).clone();
            return Answer { status: 200, kind: "application/json", body: if list.is_empty() { "{\"jobs\":[]}".into() } else { list } };
        }
        ("POST", "/api/add") => match body.get("url").and_then(|v| v.as_str()).and_then(link) {
            Some(link) => Command::Add(link),
            None => return refused(400, "This is not a link."),
        },
        ("POST", "/api/pause") if id().is_some() => Command::Pause(id().unwrap_or_default()),
        ("POST", "/api/resume") if id().is_some() => Command::Resume(id().unwrap_or_default()),
        _ => return refused(404, "not found"),
    };
    if commands.send(command).is_err() {
        return refused(400, "The app is closing.");
    }
    json(200, serde_json::json!({ "ok": true }))
}

/// Only web and magnet links; never a file on this computer.
fn link(text: &str) -> Option<String> {
    let text = text.trim();
    let url = reqwest::Url::parse(text).ok()?;
    let good = match url.scheme() {
        "http" | "https" => url.host_str().is_some(),
        "magnet" => text.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("magnet:?")),
        _ => false,
    };
    (good && text.len() <= 8000 && !text.chars().any(|c| c.is_whitespace() || c.is_control())).then(|| text.to_string())
}

// ---------------------------------------------------------------------------------------------
// The router (UPnP)

/// Opens the port and keeps it open until `stop`.
fn open_router(port: u16, stop: &AtomicBool) {
    OPEN_PORTS.fetch_add(1, Ordering::SeqCst);
    keep_open(port, stop);
    OPEN_PORTS.fetch_sub(1, Ordering::SeqCst);
}

static OPEN_PORTS: AtomicUsize = AtomicUsize::new(0);

/// At the end of the app: a moment for closing the port of the router. It closes by itself after an hour.
pub(crate) fn wait_for_router() {
    let begin = Instant::now();
    while OPEN_PORTS.load(Ordering::SeqCst) > 0 && begin.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn keep_open(port: u16, stop: &AtomicBool) {
    let mut gateway = None;
    let mut last = None;
    loop {
        let result = open_port(port, &mut gateway);
        if last.as_ref() != Some(&result) {
            match &result {
                Ok(address) => pimlog::info(format!("Phone: the router opened port {port} (address {address})")),
                Err(error) => pimlog::warn(format!("Phone: {error}")),
            }
            last = Some(result.clone());
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let good = result.is_ok();
        lock(&STATE).router = Some(result);
        let next = Instant::now() + Duration::from_secs(if good { 20 * 60 } else { 5 * 60 });
        while Instant::now() < next && !stop.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(300));
        }
        if stop.load(Ordering::SeqCst) {
            break;
        }
    }
    if let Some(gateway) = gateway {
        let gateway: igd_next::Gateway = gateway;
        let _ = gateway.remove_port(igd_next::PortMappingProtocol::TCP, port);
        pimlog::info(format!("Phone: port {port} of the router is closed again"));
    }
}

fn open_port(port: u16, slot: &mut Option<igd_next::Gateway>) -> Result<String, String> {
    if slot.is_none() {
        let mut options = igd_next::SearchOptions::default();
        options.timeout = Some(Duration::from_secs(6));
        *slot = Some(igd_next::search_gateway(options).map_err(|_| "the router does not open ports for apps (UPnP is off)".to_string())?);
    }
    let Some(gateway) = slot.as_ref() else { return Err("no router".into()) };
    // The address of this computer as the router sees it.
    let local = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect(gateway.addr).and_then(|_| s.local_addr())).map_err(|e| e.to_string())?.ip();
    let added = gateway.add_port(igd_next::PortMappingProtocol::TCP, port, SocketAddr::new(local, port), 3600, "Pro Internet Manager");
    let outside = gateway.get_external_ip();
    if let Err(error) = added {
        *slot = None;
        return Err(format!("the router did not open the port ({error})"));
    }
    reachable(outside.map_err(|_| "the router does not say its address".to_string())?)
}

/// The address of the router must be one that others can reach.
fn reachable(ip: IpAddr) -> Result<String, String> {
    let shared = matches!(ip, IpAddr::V4(ip) if shared_address(ip));
    if shared {
        Err("your provider shares one address between several customers (CGNAT), so your home cannot be reached from outside. Tailscale or another VPN works.".into())
    } else if at_home(ip) || ip.is_unspecified() {
        Err("there is a second router in front of yours, so the port must be opened there too".into())
    } else {
        Ok(ip.to_string())
    }
}

#[cfg(test)]
#[path = "remote_tests.rs"]
mod tests;
