use super::*;
use std::sync::mpsc;

fn agent() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder().no_proxy().tls_danger_accept_invalid_certs(true).timeout(Duration::from_secs(20)).build().unwrap()
}

/// One after the other: they share the list of phones.
static TURN: Mutex<()> = Mutex::new(());

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn started(outside: bool) -> (Option<Server>, String, mpsc::Receiver<Command>) {
    let (send, receive) = mpsc::channel();
    let settings = Settings { on: true, outside, router: false, port: free_port(), address: String::new() };
    let mut server = None;
    with(|s| *s = Shared::default());
    Server::update(&mut server, &settings, &send);
    for _ in 0..100 {
        if state().running {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(state().running, "{:?}", state());
    (server, format!("https://127.0.0.1:{}", settings.port), receive)
}

#[test]
fn a_phone_from_start_to_end() {
    let _turn = lock(&TURN);
    let (server, base, commands) = started(false);
    let http = agent();
    let page = http.get(&base).send().unwrap();
    assert!(page.headers()["content-security-policy"].to_str().unwrap().contains("default-src 'none'"));
    assert!(page.text().unwrap().contains("app.js"));
    assert_eq!(http.get(format!("{base}/api/list")).send().unwrap().status(), 401);

    // The code works once.
    let code = new_code();
    let pair = |code: &str| http.post(format!("{base}/api/pair")).header("User-Agent", "Mozilla/5.0 (iPhone; x)").body(serde_json::json!({ "code": code }).to_string()).send().unwrap();
    let answer = pair(&code);
    assert_eq!(answer.status(), 200);
    let key = serde_json::from_str::<serde_json::Value>(&answer.text().unwrap()).unwrap()["key"].as_str().unwrap().to_string();
    assert_eq!(key.len(), 64);
    assert_eq!(pair(&code).status(), 401);
    assert!(code_left().is_none());
    assert_eq!(phones()[0].name, "iPhone");
    assert!(!std::fs::read_to_string(data_file(PHONES)).unwrap().contains(&key), "only a checksum is saved");

    set_list("{\"jobs\":[{\"id\":7}]}".into());
    let list = http.get(format!("{base}/api/list")).bearer_auth(&key).send().unwrap();
    assert_eq!(list.text().unwrap(), "{\"jobs\":[{\"id\":7}]}");
    let post = |path: &str, body: serde_json::Value| http.post(format!("{base}/api/{path}")).bearer_auth(&key).body(body.to_string()).send().unwrap().status().as_u16();
    assert_eq!(post("add", serde_json::json!({ "url": "https://a.example/x.zip" })), 200);
    assert_eq!(post("add", serde_json::json!({ "url": "magnet:?xt=urn:btih:00" })), 200);
    assert_eq!(post("pause", serde_json::json!({ "id": 7 })), 200);
    assert_eq!(post("resume", serde_json::json!({ "id": 7 })), 200);
    // Nothing on this computer, and nothing that the page does not offer.
    for bad in ["file:///etc/passwd", "/home/x/a.torrent", "C:\\x.torrent", "ftp://a.example/x", "https://a.example/x y", "javascript:1", ""] {
        assert_eq!(post("add", serde_json::json!({ "url": bad })), 400, "{bad}");
    }
    for path in ["remove", "delete", "settings", "folder", "../pause"] {
        assert_eq!(post(path, serde_json::json!({ "id": 7 })), 404, "{path}");
    }
    let got: Vec<_> = commands.try_iter().collect();
    assert_eq!(got, [Command::Add("https://a.example/x.zip".into()), Command::Add("magnet:?xt=urn:btih:00".into()), Command::Pause(7), Command::Resume(7)]);

    // Removed: at once.
    remove(0);
    assert_eq!(post("pause", serde_json::json!({ "id": 7 })), 401);
    drop(server);
    std::thread::sleep(Duration::from_millis(400));
    assert!(http.get(&base).send().is_err(), "switched off");
}

#[test]
fn wrong_keys_are_locked_out() {
    let _turn = lock(&TURN);
    let (_server, base, _commands) = started(false);
    let http = agent();
    let try_key = |key: &str| http.get(format!("{base}/api/list")).bearer_auth(key).send().unwrap().status().as_u16();
    for _ in 0..WRONG {
        assert_eq!(try_key("wrong"), 401);
    }
    assert_eq!(try_key("wrong"), 429);
    // Also with a good code.
    let code = new_code();
    let answer = http.post(format!("{base}/api/pair")).body(serde_json::json!({ "code": code }).to_string()).send().unwrap();
    assert_eq!(answer.status(), 429);
    assert!(code_left().is_some(), "the code was not used");
    // Another address is not locked out, and a code that is too old does not work.
    let other: IpAddr = "203.0.113.5".parse().unwrap();
    assert!(!locked(other));
    with(|s| s.code = Some((code.clone(), Instant::now().checked_sub(CODE_TIME).unwrap())));
    let request = Request { method: "POST".into(), path: "/api/pair".into(), key: None, agent: String::new(), body: serde_json::json!({ "code": code }).to_string().into_bytes() };
    assert_eq!(handle(&request, other, &mpsc::channel().0).status, 401);
}

#[test]
fn strange_visitors() {
    let _turn = lock(&TURN);
    let (_server, base, _commands) = started(false);
    let address = base.trim_start_matches("https://").to_string();
    // http instead of https gets a hint.
    let mut plain = TcpStream::connect(&address).unwrap();
    plain.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    let mut text = String::new();
    plain.read_to_string(&mut text).unwrap();
    assert!(text.contains("https://"), "{text}");
    // Too much, and too many at once.
    let http = agent();
    assert!(http.post(format!("{base}/api/pair")).body(vec![b'x'; 40_000]).send().is_err());
    assert!(http.get(&base).header("X-Long", "x".repeat(20_000)).send().is_err());
    let open: Vec<_> = (0..40).map(|_| TcpStream::connect(&address).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(600));
    assert!(with(|s| s.open.values().sum::<usize>()) <= MAX_PER_ADDRESS);
    drop(open);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(http.get(&base).send().unwrap().status(), 200);
}

#[test]
fn addresses() {
    let home = |a: &str| at_home(a.parse::<IpAddr>().unwrap().to_canonical());
    for a in ["127.0.0.1", "192.168.1.9", "10.8.0.2", "172.16.0.1", "169.254.3.3", "100.64.0.1", "100.127.255.1", "::1", "fd00::1", "fe80::1", "::ffff:192.168.1.9"] {
        assert!(home(a), "{a}");
    }
    for a in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "100.63.0.1", "192.169.0.1", "2001:db8::1", "::ffff:8.8.8.8"] {
        assert!(!home(a), "{a}");
    }
    let ok = |a: &str| reachable(a.parse().unwrap());
    assert_eq!(ok("203.0.113.9").unwrap(), "203.0.113.9");
    assert!(ok("100.70.1.1").unwrap_err().contains("CGNAT") && ok("192.168.0.2").unwrap_err().contains("second router"));
}
