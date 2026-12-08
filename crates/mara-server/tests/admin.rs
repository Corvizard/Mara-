//! The admin page (plan 0021 step 4) against what a hostile website in the admin's own
//! browser could send: other Host names (DNS rebinding), cross-site posts, no session.
//! Raw sockets, so each request is exactly what is written here.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use mara_server::Store;
use mara_server::admin::{self, Admin};

const ADMIN_PASSWORD: &str = "a long admin password";

struct Page {
    addr: String,
    store: Arc<Store>,
    token: String,
}

fn page(name: &str) -> Page {
    page_with(name, None)
}

/// `https_listen`: give the page internet access controls, listening there.
fn page_with(name: &str, https_listen: Option<String>) -> Page {
    let dir = std::env::temp_dir().join(format!("mara-admin-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Arc::new(Store::open(&dir).unwrap());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let port = listener.local_addr().unwrap().port();
    let store2 = store.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let internet = https_listen.map(|l| {
                let dir = store2.dir().to_owned();
                mara_server::internet::Internet::new(
                    store2.clone(),
                    dir,
                    l,
                    8787,
                    mara_server::app(store2.clone()),
                )
            });
            let (state, link) = Admin::new(store2, port, internet);
            tx.send(link).unwrap();
            let l = tokio::net::TcpListener::from_std(listener).unwrap();
            admin::serve(state, l).await
        })
    });
    let link = rx.recv().unwrap();
    let token = link.unwrap().split_once("#setup=").unwrap().1.to_owned();
    Page { addr, store, token }
}

struct Reply {
    code: u16,
    head: String,
    body: String,
}

impl Page {
    /// One request with the given extra header lines (each ending in \r\n).
    fn raw(&self, method: &str, path: &str, headers: &str, body: &str) -> Reply {
        let mut s = TcpStream::connect(&self.addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let req = format!(
            "{method} {path} HTTP/1.1\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        );
        s.write_all(req.as_bytes()).unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let text = String::from_utf8_lossy(&out).into_owned();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        Reply {
            code: head
                .split(' ')
                .nth(1)
                .and_then(|c| c.parse().ok())
                .unwrap_or(0),
            head: head.to_ascii_lowercase(),
            body: body.to_owned(),
        }
    }

    fn host(&self) -> String {
        format!("Host: {}\r\n", self.addr)
    }

    /// What the page's own script sends.
    fn post(&self, path: &str, cookie: Option<&str>, body: &str) -> Reply {
        let cookie = cookie
            .map(|c| format!("Cookie: mara_admin={c}\r\n"))
            .unwrap_or_default();
        let h = format!(
            "{}Origin: http://{}\r\nX-Mara-Admin: 1\r\nContent-Type: application/json\r\n{cookie}",
            self.host(),
            self.addr
        );
        self.raw("POST", path, &h, body)
    }

    fn get(&self, path: &str, cookie: Option<&str>) -> Reply {
        let cookie = cookie
            .map(|c| format!("Cookie: mara_admin={c}\r\n"))
            .unwrap_or_default();
        self.raw("GET", path, &format!("{}{cookie}", self.host()), "")
    }

    fn set_up(&self) -> String {
        let r = self.post(
            "/api/setup",
            None,
            &format!(
                r#"{{"token":"{}","password":"{ADMIN_PASSWORD}"}}"#,
                self.token
            ),
        );
        assert_eq!(r.code, 200, "{}", r.body);
        session_of(&r)
    }
}

fn session_of(r: &Reply) -> String {
    let line = r
        .head
        .lines()
        .find(|l| l.starts_with("set-cookie: mara_admin="))
        .unwrap();
    assert!(
        line.contains("httponly") && line.contains("samesite=strict"),
        "{line}"
    );
    line["set-cookie: mara_admin=".len()..]
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

#[test]
fn other_host_names_are_refused() {
    let p = page("host");
    // A DNS-rebinding page reaches this port under its own name.
    let r = p.raw("GET", "/api/state", "Host: evil.example:8788\r\n", "");
    assert_eq!(r.code, 421);
    let r = p.raw("GET", "/", "", "");
    assert_eq!(r.code, 421, "no Host at all");
    // A local tunnel that rewrites Host still shows itself in its headers.
    for proxy in [
        "X-Forwarded-For: 203.0.113.9",
        "CF-Connecting-IP: 203.0.113.9",
        "Forwarded: for=203.0.113.9",
    ] {
        let r = p.raw("GET", "/api/state", &format!("{}{proxy}\r\n", p.host()), "");
        assert_eq!(r.code, 403, "{proxy}");
    }
    let r = p.get("/", None);
    assert_eq!(r.code, 200);
    assert!(
        r.head
            .contains("content-security-policy: default-src 'none'")
    );
    assert!(r.head.contains("x-frame-options: deny"));
}

#[test]
fn changes_need_this_pages_origin_and_header() {
    let p = page("origin");
    let body = format!(r#"{{"token":"{}","password":"{ADMIN_PASSWORD}"}}"#, p.token);
    let json = "Content-Type: application/json\r\n";
    // A cross-site form or fetch: wrong Origin, or none, or no custom header.
    for extra in [
        format!("Origin: http://evil.example\r\nX-Mara-Admin: 1\r\n{json}"),
        format!("X-Mara-Admin: 1\r\n{json}"),
        format!("Origin: http://{}\r\n{json}", p.addr),
        format!("Origin: null\r\nX-Mara-Admin: 1\r\n{json}"),
    ] {
        let r = p.raw("POST", "/api/setup", &format!("{}{extra}", p.host()), &body);
        assert_eq!(r.code, 403, "{extra}");
    }
    // Still not set up.
    assert!(
        p.get("/api/state", None)
            .body
            .contains(r#""setup_needed":true"#)
    );
}

#[test]
fn setup_works_once_with_the_printed_token() {
    let p = page("setup");
    let wrong = p.post(
        "/api/setup",
        None,
        &format!(
            r#"{{"token":"{}","password":"{ADMIN_PASSWORD}"}}"#,
            "0".repeat(48)
        ),
    );
    assert_eq!(wrong.code, 403);
    let short = p.post(
        "/api/setup",
        None,
        &format!(r#"{{"token":"{}","password":"short"}}"#, p.token),
    );
    assert_eq!(short.code, 400);
    let session = p.set_up();
    let again = p.post(
        "/api/setup",
        None,
        &format!(r#"{{"token":"{}","password":"another password"}}"#, p.token),
    );
    assert_eq!(again.code, 409);
    assert_eq!(p.get("/api/overview", Some(&session)).code, 200);
    // The password file is owner-only and holds no password.
    let file = p.store.dir().join("admin.json");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains(ADMIN_PASSWORD));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn sessions_gate_everything_and_end_on_logout() {
    let p = page("session");
    let first = p.set_up();
    assert_eq!(p.get("/api/overview", None).code, 401);
    assert_eq!(p.get("/api/overview", Some("00ff")).code, 401);
    assert_eq!(p.post("/api/signup", None, r#"{"mode":"open"}"#).code, 401);
    // Log in again from "another browser".
    assert_eq!(
        p.post("/api/login", None, r#"{"password":"wrong password!"}"#)
            .code,
        401
    );
    let r = p.post(
        "/api/login",
        None,
        &format!(r#"{{"password":"{ADMIN_PASSWORD}"}}"#),
    );
    assert_eq!(r.code, 200);
    let second = session_of(&r);
    assert_ne!(first, second);
    assert_eq!(p.post("/api/logout", Some(&first), "{}").code, 200);
    assert_eq!(p.get("/api/overview", Some(&first)).code, 401);
    assert_eq!(p.get("/api/overview", Some(&second)).code, 200);
}

#[test]
fn manages_accounts_and_settings_without_leaking_secrets() {
    let p = page("manage");
    let s = p.set_up();
    let ok = |r: Reply| assert_eq!(r.code, 200, "{}", r.body);
    ok(p.post("/api/signup", Some(&s), r#"{"mode":"invite"}"#));
    // Open sign-up only with a total storage limit, which then can't be dropped.
    assert_eq!(
        p.post("/api/signup", Some(&s), r#"{"mode":"open"}"#).code,
        400
    );
    let limits = |total: &str| {
        format!(
            r#"{{"max_accounts":100,"max_pending":20,"quota_bytes":2147483648,"quota_notes":10000,"quota_images":20000,"total_bytes":{total}}}"#
        )
    };
    ok(p.post("/api/limits", Some(&s), &limits("21474836480")));
    ok(p.post("/api/signup", Some(&s), r#"{"mode":"open"}"#));
    assert_eq!(p.post("/api/limits", Some(&s), &limits("null")).code, 400);
    ok(p.post("/api/signup", Some(&s), r#"{"mode":"invite"}"#));
    assert_eq!(
        p.store.settings.get().signup,
        mara_server::config::Signup::Invite
    );
    // Ports are saved for the next start; they must differ.
    ok(p.post(
        "/api/ports",
        Some(&s),
        r#"{"devices":9000,"admin":9001,"https":9002}"#,
    ));
    assert_eq!(p.store.settings.get().ports.devices, 9000);
    assert_eq!(
        p.post(
            "/api/ports",
            Some(&s),
            r#"{"devices":9000,"admin":9000,"https":9002}"#
        )
        .code,
        400
    );
    assert!(
        p.get("/api/overview", Some(&s))
            .body
            .contains(r#""ports_now""#)
    );
    // Accounts are added by code: the host names them, the owner sets the password.
    let r = p.post("/api/invites", Some(&s), r#"{"user":"gil"}"#);
    assert!(r.body.contains(r#""code":""#), "{}", r.body);
    assert!(p.get("/api/overview", Some(&s)).body.contains(r#""gil"]"#));
    assert_eq!(
        p.post("/api/invites", Some(&s), r#"{"user":"../x"}"#).code,
        400
    );
    assert_eq!(
        p.post(
            "/api/accounts",
            Some(&s),
            r#"{"user":"bob","password":"bob-password"}"#
        )
        .code,
        404,
        "the page doesn't set people's passwords"
    );
    ok(p.post(
        "/api/mail",
        Some(&s),
        r#"{"host":"smtp.example.com","port":465,"user":"me","password":"mail-secret-123","from":"Mara <me@example.com>"}"#,
    ));
    // Saving without a password keeps the old one.
    ok(p.post(
        "/api/mail",
        Some(&s),
        r#"{"host":"smtp.example.com","port":587,"user":"me","from":"me@example.com"}"#,
    ));
    let smtp = p.store.settings.get().smtp.unwrap();
    assert_eq!(
        (smtp.port, smtp.password.as_str()),
        (587, "mail-secret-123")
    );
    // A host that could smuggle anything else is refused.
    assert_eq!(
        p.post(
            "/api/mail",
            Some(&s),
            r#"{"host":"x\r\nRCPT TO:<a@b>","port":25,"user":"","from":"me@example.com"}"#,
        )
        .code,
        400
    );
    ok(p.post("/api/verify-email", Some(&s), r#"{"on":true}"#));
    // A pending account, approved from the page.
    p.store
        .sign_up("ann", &[7; 16], &[9; 32], true, None)
        .unwrap();
    let o = p.get("/api/overview", Some(&s)).body;
    assert!(o.contains(r#""user":"ann""#) && o.contains(r#""pending":true"#));
    assert!(
        !o.contains("mail-secret-123"),
        "the mail password never leaves the server"
    );
    ok(p.post("/api/accounts/ann/approve", Some(&s), "{}"));
    assert!(!p.store.accounts()[0].pending);
    // Storage per account: its own limit, shown in the overview; null goes back to the
    // server's; nonsense and unknown accounts are refused.
    ok(p.post(
        "/api/accounts/ann/storage",
        Some(&s),
        r#"{"bytes":5368709120}"#,
    ));
    let o = p.get("/api/overview", Some(&s)).body;
    assert!(
        o.contains(r#""storage":5368709120"#) && o.contains(r#""own_storage":true"#),
        "{o}"
    );
    assert_eq!(
        p.post("/api/accounts/ann/storage", Some(&s), r#"{"bytes":10}"#)
            .code,
        400
    );
    assert_eq!(
        p.post(
            "/api/accounts/nobody/storage",
            Some(&s),
            r#"{"bytes":5368709120}"#
        )
        .code,
        404
    );
    ok(p.post("/api/accounts/ann/storage", Some(&s), r#"{"bytes":null}"#));
    assert!(
        p.get("/api/overview", Some(&s))
            .body
            .contains(r#""own_storage":false"#)
    );
    ok(p.post(
        "/api/accounts/ann/storage",
        Some(&s),
        r#"{"bytes":5368709120}"#,
    ));
    // Names that aren't accounts, including path tricks, find nothing.
    assert_eq!(
        p.post("/api/accounts/..%2Fconfig/remove", Some(&s), "{}")
            .code,
        404
    );
    ok(p.post("/api/accounts/ann/remove", Some(&s), "{}"));
    assert!(p.store.accounts().is_empty());
    assert!(
        p.store.settings.get().account_storage.is_empty(),
        "a removed account's own limit goes with it"
    );
    // Limits that would lock everyone out are refused.
    let none = r#"{"max_accounts":0,"max_pending":0,"quota_bytes":0,"quota_notes":0,"quota_images":0,"total_bytes":null}"#;
    assert_eq!(p.post("/api/limits", Some(&s), none).code, 400);
}

#[test]
fn internet_access_reports_failures_and_turns_off() {
    // A taken port: setting up fails at once, before asking the router or Let's Encrypt.
    let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let p = page_with("internet", Some(busy.local_addr().unwrap().to_string()));
    let s = p.set_up();
    assert!(
        p.get("/api/internet", Some(&s))
            .body
            .contains(r#""state":"off""#)
    );
    for bad in ["192.168.1.2", "localhost", "evil.com:443", "a b.com"] {
        let r = p.post(
            "/api/internet/start",
            Some(&s),
            &format!(r#"{{"address":"{bad}"}}"#),
        );
        assert_eq!(r.code, 400, "{bad}");
    }
    let r = p.post(
        "/api/internet/start",
        Some(&s),
        r#"{"address":"203.0.113.7"}"#,
    );
    assert_eq!(r.code, 200, "{}", r.body);
    let mut status = String::new();
    for _ in 0..50 {
        status = p.get("/api/internet", Some(&s)).body;
        if status.contains("failed") {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(status.contains("can't listen"), "{status}");
    // Nothing was saved, and it can be turned off (and started again later).
    assert_eq!(p.store.settings.get().address, None);
    assert_eq!(p.post("/api/internet/stop", Some(&s), "{}").code, 200);
    assert!(
        p.get("/api/internet", Some(&s))
            .body
            .contains(r#""state":"off""#)
    );
    drop(busy);
}

#[test]
fn internet_controls_are_absent_for_command_line_https() {
    let p = page("internet-cli");
    let s = p.set_up();
    assert!(
        p.get("/api/internet", Some(&s))
            .body
            .contains(r#""status":null"#)
    );
    assert_eq!(p.post("/api/internet/start", Some(&s), "{}").code, 409);
}

#[test]
fn data_folder_moves_are_checked_saved_and_cancelled() {
    let p = page("move");
    let s = p.set_up();
    let body = |path: &str| serde_json::json!({ "path": path }).to_string();
    let o = p.get("/api/overview", Some(&s)).body;
    assert!(o.contains(r#""data_folder":{"path":"#), "{o}");
    // Not relative, not inside the current folder, not a folder with things in it.
    assert_eq!(
        p.post("/api/data-folder", Some(&s), &body("relative")).code,
        400
    );
    let inside = p.store.dir().join("sub");
    assert_eq!(
        p.post(
            "/api/data-folder",
            Some(&s),
            &body(&inside.to_string_lossy())
        )
        .code,
        400
    );
    let target = std::env::temp_dir().join(format!("mara-admin-move-to-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&target);
    let r = p.post(
        "/api/data-folder",
        Some(&s),
        &body(&target.to_string_lossy()),
    );
    assert_eq!(r.code, 200, "{}", r.body);
    assert!(
        p.store.settings.get().move_to.is_some(),
        "saved for the next start"
    );
    assert!(target.is_dir(), "checked by creating it");
    let r = p.post("/api/data-folder", Some(&s), r#"{"path":null}"#);
    assert_eq!(r.code, 200, "{}", r.body);
    assert!(p.store.settings.get().move_to.is_none(), "cancelled");
    let _ = std::fs::remove_dir_all(&target);
}
