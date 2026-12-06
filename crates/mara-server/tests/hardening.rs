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
