//! An internet-facing server under abuse (plan 0021, Security 1, 2, 5, 6): unauthenticated
//! bodies are never read, public routes take only small bodies, wrong passwords are
//! throttled, and bodies need a declared length. Raw sockets, so each request is exactly
//! what an attacker would send.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mara_server::Store;
use mara_sync::keys;

const PASSWORD: &str = "correct horse battery";

fn server(name: &str) -> String {
    let dir = std::env::temp_dir().join(format!("mara-hard-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Arc::new(Store::open(&dir).unwrap());
    store.set_user("alice", PASSWORD).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || mara_server::serve_blocking(store, listener));
    addr
}

/// Send `head` (and `body`); returns the status code, the reply's body and how long the
/// reply took. One request per connection (`Connection: close` is added).
fn exchange(addr: &str, head: &str, body: &[u8]) -> (u16, String, Duration) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let start = Instant::now();
    let head = head.replacen("\r\n", "\r\nConnection: close\r\n", 1);
    s.write_all(head.as_bytes()).unwrap();
    let _ = s.write_all(body);
    let mut reply = Vec::new();
    let _ = s.read_to_end(&mut reply);
    let took = start.elapsed();
    let text = String::from_utf8_lossy(&reply).into_owned();
    let code = text
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_owned())
        .unwrap_or_default();
    (code, body, took)
}

fn send(addr: &str, head: &str, body: &[u8]) -> (u16, Duration) {
    let (code, _, took) = exchange(addr, head, body);
    (code, took)
}

fn post_json(addr: &str, path: &str, body: &str) -> (u16, String) {
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let (code, reply, _) = exchange(addr, &head, body.as_bytes());
    (code, reply)
}

/// Log in as a client does; returns the session token.
fn login(addr: &str) -> String {
    let (_, reply, _) = exchange(addr, "GET /v1/salt/alice HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    let salt: serde_json::Value = serde_json::from_str(&reply).unwrap();
    let salt = keys::from_hex(salt["salt"].as_str().unwrap()).unwrap();
    let auth = keys::derive_auth(PASSWORD, &salt).unwrap();
    let (code, reply) = post_json(
        addr,
        "/v1/login",
        &format!(r#"{{"user":"alice","auth":"{}"}}"#, keys::to_hex(&auth.0)),
    );
    assert_eq!(code, 200, "{reply}");
    let v: serde_json::Value = serde_json::from_str(&reply).unwrap();
    v["token"].as_str().unwrap().to_owned()
}

#[test]
fn unauthenticated_upload_is_refused_before_its_body() {
    let addr = server("noauth");
    // Announces 70 MB, sends none of it: answered at once, nothing is waited for.
    let (code, took) = send(
        &addr,
        "PUT /v1/blobs/00 HTTP/1.1\r\nHost: x\r\nContent-Length: 70000000\r\n\r\n",
        b"",
    );
    assert_eq!(code, 401);
    assert!(took < Duration::from_secs(2), "{took:?}");
}

#[test]
fn public_routes_take_only_small_bodies() {
    let addr = server("public");
    let body = vec![b' '; 64 << 10];
    let head = format!(
        "POST /v1/login HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    assert_eq!(send(&addr, &head, &body).0, 413);
}

#[test]
fn wrong_passwords_are_throttled() {
    let addr = server("throttle");
    let body = format!(r#"{{"user":"alice","auth":"{}"}}"#, "00".repeat(32));
    let codes: Vec<u16> = (0..8)
        .map(|_| post_json(&addr, "/v1/login", &body).0)
        .collect();
    // Five free tries for the account, then it must wait (even with the right password).
    assert_eq!(&codes[..6], &[401; 6]);
    assert_eq!(codes[7], 429, "{codes:?}");
}

#[test]
fn bodies_need_a_declared_length() {
    let addr = server("chunked");
    // A logged-in user's length-less (chunked) upload is refused: its size can't be known
    // before reading it.
    let token = login(&addr);
    let head = format!(
        "PUT /v1/blobs/{} HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {token}\r\nTransfer-Encoding: chunked\r\n\r\n",
        "ab".repeat(32)
    );
    assert_eq!(send(&addr, &head, b"3\r\nabc\r\n0\r\n\r\n").0, 411);
}

#[test]
fn right_password_works_after_wrong_ones_and_clears_the_count() {
    let addr = server("clears");
    let wrong = format!(r#"{{"user":"alice","auth":"{}"}}"#, "00".repeat(32));
    for _ in 0..4 {
        assert_eq!(post_json(&addr, "/v1/login", &wrong).0, 401);
    }
    login(&addr); // the fifth attempt is right: no wait, and the count starts over
    for _ in 0..5 {
        assert_eq!(post_json(&addr, "/v1/login", &wrong).0, 401);
    }
}

/* Plan 0027: a tunnel's visitors are told apart, and known devices skip the account's wait. */

/// `POST` as a tunnel on this machine forwards it: from 127.0.0.1, with the visitor's
/// address in `CF-Connecting-IP`.
fn post_via_tunnel(addr: &str, visitor: &str, path: &str, body: &str) -> (u16, String) {
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: x\r\nCF-Connecting-IP: {visitor}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let (code, reply, _) = exchange(addr, &head, body.as_bytes());
    (code, reply)
}

/// alice's login body with `password` and an optional device secret.
fn login_body(addr: &str, password: &str, device: Option<&str>) -> String {
    let (_, reply, _) = exchange(addr, "GET /v1/salt/alice HTTP/1.1\r\nHost: x\r\n\r\n", b"");
    let salt: serde_json::Value = serde_json::from_str(&reply).unwrap();
    let salt = keys::from_hex(salt["salt"].as_str().unwrap()).unwrap();
    let auth = keys::derive_auth(password, &salt).unwrap();
    serde_json::json!({ "user": "alice", "auth": keys::to_hex(&auth.0), "device": device })
        .to_string()
}

#[test]
fn one_visitors_wrong_passwords_dont_hold_up_the_others_behind_a_tunnel() {
    let addr = server("tunnel");
    // Twelve wrong tries from one visitor, spread over names so no account is the limit.
    let codes: Vec<u16> = (0..12)
        .map(|i| {
            let body = format!(r#"{{"user":"guess{i}","auth":"{}"}}"#, "00".repeat(32));
            post_via_tunnel(&addr, "203.0.113.1", "/v1/login", &body).0
        })
        .collect();
    assert_eq!(codes[11], 429, "that visitor is held up: {codes:?}");
    // Another visitor through the same tunnel signs in at once.
    let body = login_body(&addr, PASSWORD, None);
    let (code, reply) = post_via_tunnel(&addr, "203.0.113.2", "/v1/login", &body);
    assert_eq!(code, 200, "{reply}");
}

#[test]
fn a_known_device_signs_in_while_the_account_is_under_attack() {
    let addr = server("device");
    let (code, reply) = post_via_tunnel(
        &addr,
        "198.51.100.1",
        "/v1/login",
        &login_body(&addr, PASSWORD, None),
    );
    assert_eq!(code, 200, "{reply}");
    let v: serde_json::Value = serde_json::from_str(&reply).unwrap();
    let device = v["device"].as_str().expect("a device secret").to_owned();

    // Someone else guesses at alice from many addresses until the account must wait.
    let wrong = format!(r#"{{"user":"alice","auth":"{}"}}"#, "00".repeat(32));
    for i in 0..7 {
        post_via_tunnel(&addr, &format!("203.0.113.{}", 10 + i), "/v1/login", &wrong);
    }
    let fresh = login_body(&addr, PASSWORD, None);
    assert_eq!(
        post_via_tunnel(&addr, "198.51.100.2", "/v1/login", &fresh).0,
        429,
        "a new device waits"
    );

    // alice's own device still gets in, and keeps its secret.
    let body = login_body(&addr, PASSWORD, Some(&device));
    let (code, reply) = post_via_tunnel(&addr, "198.51.100.1", "/v1/login", &body);
    assert_eq!(code, 200, "{reply}");
    let v: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(v["device"].as_str(), Some(device.as_str()));
    // The password is still required, and a made-up secret is just an unknown device.
    let wrong_with_device =
        serde_json::json!({ "user": "alice", "auth": "00".repeat(32), "device": device })
            .to_string();
    assert_eq!(
        post_via_tunnel(&addr, "198.51.100.1", "/v1/login", &wrong_with_device).0,
        401
    );
    let made_up = login_body(&addr, PASSWORD, Some(&"ab".repeat(32)));
    assert_eq!(
        post_via_tunnel(&addr, "198.51.100.3", "/v1/login", &made_up).0,
        429
    );
}

#[test]
fn a_new_password_forgets_the_devices() {
    let addr = server("forget");
    let (_, reply) = post_json(&addr, "/v1/login", &login_body(&addr, PASSWORD, None));
    let v: serde_json::Value = serde_json::from_str(&reply).unwrap();
    let device = v["device"].as_str().unwrap().to_owned();
    mara_sync::client::change_password(
        &format!("http://{addr}"),
        "alice",
        PASSWORD,
        "a new password",
        None,
    )
    .unwrap();
    let wrong = format!(r#"{{"user":"alice","auth":"{}"}}"#, "00".repeat(32));
    for i in 0..7 {
        post_via_tunnel(&addr, &format!("203.0.113.{}", 10 + i), "/v1/login", &wrong);
    }
    let body = login_body(&addr, "a new password", Some(&device));
    assert_eq!(
        post_via_tunnel(&addr, "198.51.100.1", "/v1/login", &body).0,
        429
    );
}
