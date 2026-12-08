//! The admin page (plan 0021 step 4): set up and manage the server in a browser on the
//! server's own computer. Separate from the sync API, on its own listener (default
//! `127.0.0.1:8788`, loopback only).
//!
//! Localhost is no protection by itself (KB `local-web-app-security.md`): any website the
//! admin visits can send requests to it. So:
//! - every request's `Host` must be this listener's loopback address (DNS rebinding), and
//!   requests carrying proxy headers are refused (a local tunnel can rewrite `Host`);
//! - changes need a session cookie (`HttpOnly`, `SameSite=Strict`), an `Origin` of this
//!   page and the `X-Mara-Admin` header (no plain form or cross-site fetch can set it);
//! - the first start prints a one-time setup link; the admin password is stored like an
//!   account's (Argon2id, then SHA-256) and logins are throttled;
//! - the page has a strict CSP (no inline script, no framing); the script only sets
//!   `textContent`; secrets (the mail password) are never sent back.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use mara_sync::keys::{self, AuthKey};
use serde::{Deserialize, Serialize};

use crate::Store;
use crate::config::Signup;
use crate::limits::Throttle;
use crate::store::random;

const PAGE: &str = include_str!("../admin/index.html");
const SCRIPT: &str = include_str!("../admin/admin.js");
const STYLE: &str = include_str!("../admin/admin.css");

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; \
img-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Headers proxies and tunnels add (KB `local-web-app-security.md`).
const PROXY_HEADERS: &[&str] = &[
    "forwarded",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-proto",
    "x-real-ip",
    "cf-connecting-ip",
    "cf-ray",
    "true-client-ip",
];

/// A session ends after this long unused, and after `SESSION_MAX` in all.
const SESSION_IDLE: Duration = Duration::from_secs(30 * 60);
const SESSION_MAX: Duration = Duration::from_secs(12 * 3600);
const COOKIE: &str = "mara_admin";
/// Shortest admin password.
const MIN_PASSWORD: usize = 10;

/// `<data>/admin.json`: the admin password's salt and SHA-256(Argon2id-derived key).
#[derive(Serialize, Deserialize)]
struct AdminFile {
    salt: String,
    hash: String,
}

pub struct Admin {
    store: Arc<Store>,
    /// Hosts this page answers to (`127.0.0.1:PORT`, `localhost:PORT`, `[::1]:PORT`).
    hosts: Vec<String>,
    /// While no admin password is set: the one-time setup token.
    setup: Mutex<Option<String>>,
    sessions: Mutex<HashMap<String, (Instant, Instant)>>,
    throttle: Throttle,
    /// Internet access controls; None when the server runs `--https` from the command line.
    internet: Option<Arc<crate::internet::Internet>>,
    /// The port this page is on (the saved setting may differ until a restart).
    port: u16,
}

impl Admin {
    /// Returns the admin state and, on first start, the setup link to print.
    pub fn new(
        store: Arc<Store>,
        port: u16,
        internet: Option<Arc<crate::internet::Internet>>,
    ) -> (Arc<Self>, Option<String>) {
        let needs_setup = !store.dir().join("admin.json").exists();
        let token = needs_setup.then(|| keys::to_hex(&random::<24>()));
        let link = token
            .as_ref()
            .map(|t| format!("http://127.0.0.1:{port}/#setup={t}"));
        let admin = Arc::new(Self {
            store,
            hosts: vec![
                format!("127.0.0.1:{port}"),
                format!("localhost:{port}"),
                format!("[::1]:{port}"),
            ],
            setup: Mutex::new(token),
            sessions: Mutex::default(),
            // One admin: a global throttle. 5 free tries, then 2 s doubling to 15 min.
            throttle: Throttle::new(5, Duration::from_secs(2), Duration::from_secs(15 * 60)),
            internet,
            port,
        });
        (admin, link)
    }

    fn admin_file(&self) -> Option<AdminFile> {
        serde_json::from_slice(&std::fs::read(self.store.dir().join("admin.json")).ok()?).ok()
    }

    fn new_session(&self) -> String {
        let token = keys::to_hex(&random::<32>());
        let now = Instant::now();
        let mut s = self.sessions.lock().unwrap();
        s.retain(|_, (made, used)| now - *used < SESSION_IDLE && now - *made < SESSION_MAX);
        if s.len() >= 32 {
            // Many sessions means logins from many browsers: keep the newest.
            if let Some(oldest) = s
                .iter()
                .min_by_key(|(_, (_, u))| *u)
                .map(|(k, _)| k.clone())
            {
                s.remove(&oldest);
            }
        }
        s.insert(token.clone(), (now, now));
        token
    }

    fn session_ok(&self, headers: &HeaderMap) -> bool {
        let Some(token) = cookie(headers, COOKIE) else {
            return false;
        };
        let now = Instant::now();
        let mut s = self.sessions.lock().unwrap();
        match s.get_mut(&token) {
            Some((made, used)) if now - *used < SESSION_IDLE && now - *made < SESSION_MAX => {
                *used = now;
                true
            }
            Some(_) => {
                s.remove(&token);
                false
            }
            None => false,
        }
    }
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_owned())
}

fn session_cookie(token: &str, max_age: u64) -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={max_age}"
    ))
    .expect("hex token")
}

fn say(code: StatusCode, msg: &str) -> Response {
    (code, Json(serde_json::json!({ "error": msg }))).into_response()
}

/// Host, Origin and header checks for every request, and security headers on every reply.
async fn guard(State(admin): State<Arc<Admin>>, req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if !admin.hosts.iter().any(|h| h == host) {
        return say(
            StatusCode::MISDIRECTED_REQUEST,
            "open this page at http://127.0.0.1",
        );
    }
    // A tunnel or reverse proxy on this computer also arrives from loopback, and can be
    // told to say Host: 127.0.0.1. The page is for this computer (or SSH) only.
    if PROXY_HEADERS.iter().any(|h| req.headers().contains_key(*h)) {
        return say(
            StatusCode::FORBIDDEN,
            "the admin page can't be reached through a proxy or tunnel; use SSH",
        );
    }
    if req.method() != Method::GET && req.method() != Method::HEAD {
        let origin = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|o| o.to_str().ok());
        let same = origin.is_some_and(|o| o == format!("http://{host}"));
        let marked = req.headers().get("x-mara-admin").is_some();
        if !same || !marked {
            return say(StatusCode::FORBIDDEN, "refused: not from the admin page");
        }
    }
    let mut r = next.run(req).await;
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    r
}

/// For `/api/*` except state, setup and login: a valid session.
async fn logged_in(State(admin): State<Arc<Admin>>, req: Request, next: Next) -> Response {
    if !admin.session_ok(req.headers()) {
        return say(StatusCode::UNAUTHORIZED, "log in first");
    }
    next.run(req).await
}

pub fn router(admin: Arc<Admin>) -> Router {
    let private = Router::new()
        .route("/api/overview", get(overview))
        .route("/api/logout", post(logout))
        .route("/api/password", post(change_password))
        .route("/api/signup", post(set_signup))
        .route("/api/limits", post(set_limits))
        .route("/api/ports", post(set_ports))
        .route("/api/data-folder", post(set_data_folder))
        .route("/api/accounts/{user}/approve", post(approve))
        .route("/api/accounts/{user}/remove", post(remove))
        .route("/api/accounts/{user}/password", post(reset_password))
        .route("/api/accounts/{user}/storage", post(set_storage))
        .route("/api/invites", post(new_invite))
        .route("/api/invites/{id}/revoke", post(revoke_invite))
        .route("/api/mail", post(set_mail))
        .route("/api/mail/test", post(test_mail))
        .route("/api/verify-email", post(set_verify_email))
        .route("/api/internet", get(internet_status))
        .route("/api/internet/start", post(internet_start))
        .route("/api/internet/stop", post(internet_stop))
        .route_layer(axum::middleware::from_fn_with_state(
            admin.clone(),
            logged_in,
        ));
    Router::new()
        .route(
            "/",
            get(|| async { ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], PAGE) }),
        )
        .route(
            "/admin.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    SCRIPT,
                )
            }),
        )
        .route(
            "/admin.css",
            get(|| async { ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], STYLE) }),
        )
        .route("/api/state", get(state))
        .route("/api/setup", post(setup))
        .route("/api/login", post(login))
        .merge(private)
        .layer(axum::middleware::from_fn_with_state(admin.clone(), guard))
        .layer(DefaultBodyLimit::max(16 << 10))
        .with_state(admin)
}

/// Serve the admin page until the process ends.
pub async fn serve(admin: Arc<Admin>, listener: tokio::net::TcpListener) -> std::io::Result<()> {
    axum::serve(crate::limits::PlainListener::new(listener), router(admin)).await
}

type St = State<Arc<Admin>>;

#[derive(Serialize)]
struct StateReply {
    setup_needed: bool,
    logged_in: bool,
}

async fn state(State(a): St, headers: HeaderMap) -> Json<StateReply> {
    Json(StateReply {
        setup_needed: a.setup.lock().unwrap().is_some(),
        logged_in: a.session_ok(&headers),
    })
}

#[derive(Deserialize)]
struct SetupReq {
    token: String,
    password: String,
}

fn check_admin_password(p: &str) -> Result<(), Box<Response>> {
    if p.chars().count() < MIN_PASSWORD {
        return Err(Box::new(say(
            StatusCode::BAD_REQUEST,
            &format!("use an admin password of at least {MIN_PASSWORD} characters"),
        )));
    }
    Ok(())
}

/// Argon2id like account passwords; slow on purpose, so off the async threads.
async fn derive(password: String, salt: Vec<u8>) -> Result<AuthKey, Box<Response>> {
    tokio::task::spawn_blocking(move || keys::derive_auth(&password, &salt))
        .await
        .map_err(|_| Box::new(say(StatusCode::INTERNAL_SERVER_ERROR, "failed")))?
        .map_err(|e| Box::new(say(StatusCode::INTERNAL_SERVER_ERROR, &e)))
}

async fn save_password(a: &Admin, password: String) -> Result<(), Box<Response>> {
    let salt =
        keys::new_salt().map_err(|e| Box::new(say(StatusCode::INTERNAL_SERVER_ERROR, &e)))?;
    let auth = derive(password, salt.to_vec()).await?;
    let file = AdminFile {
        salt: keys::to_hex(&salt),
        hash: keys::to_hex(&keys::auth_hash(&auth)),
    };
    crate::config::save(&a.store.dir().join("admin.json"), &file)
        .map_err(|e| Box::new(say(StatusCode::INTERNAL_SERVER_ERROR, &e)))
}

fn logged_in_reply(a: &Admin) -> Response {
    let token = a.new_session();
    let mut r = Json(serde_json::json!({ "ok": true })).into_response();
    r.headers_mut().insert(
        header::SET_COOKIE,
        session_cookie(&token, SESSION_MAX.as_secs()),
    );
    r
}

async fn setup(State(a): St, Json(req): Json<SetupReq>) -> Response {
    if let Some(wait) = a.throttle.blocked("setup") {
        return say(
            StatusCode::TOO_MANY_REQUESTS,
            &format!("wait {} s", wait.as_secs() + 1),
        );
    }
    let expected = a.setup.lock().unwrap().clone();
    let Some(expected) = expected else {
        return say(StatusCode::CONFLICT, "the admin password is already set");
    };
    if !crate::store::same(expected.as_bytes(), req.token.as_bytes()) {
        a.throttle.failed("setup");
        return say(
            StatusCode::FORBIDDEN,
            "this setup link isn't valid; use the one the server printed",
        );
    }
    if let Err(r) = check_admin_password(&req.password) {
        return *r;
    }
    if let Err(r) = save_password(&a, req.password).await {
        return *r;
    }
    *a.setup.lock().unwrap() = None;
    logged_in_reply(&a)
}

#[derive(Deserialize)]
struct PasswordReq {
    password: String,
}

#[derive(Deserialize)]
struct StorageReq {
    /// None: back to the server's limit.
    bytes: Option<u64>,
}

async fn login(State(a): St, Json(req): Json<PasswordReq>) -> Response {
    if let Some(wait) = a.throttle.blocked("login") {
        return say(
            StatusCode::TOO_MANY_REQUESTS,
            &format!("too many wrong passwords; wait {} s", wait.as_secs() + 1),
        );
    }
    let Some(file) = a.admin_file() else {
        return say(
            StatusCode::CONFLICT,
            "set the admin password first (see the server's console)",
        );
    };
    let salt = keys::from_hex(&file.salt).unwrap_or_default();
    let auth = match derive(req.password, salt).await {
        Ok(k) => k,
        Err(r) => return *r,
    };
    let stored = keys::from_hex(&file.hash).unwrap_or_default();
    if !crate::store::same(&stored, &keys::auth_hash(&auth)) {
        a.throttle.failed("login");
        return say(StatusCode::UNAUTHORIZED, "wrong password");
    }
    a.throttle.succeeded("login");
    logged_in_reply(&a)
}

async fn logout(State(a): St, headers: HeaderMap) -> Response {
    if let Some(t) = cookie(&headers, COOKIE) {
        a.sessions.lock().unwrap().remove(&t);
    }
    let mut r = Json(serde_json::json!({ "ok": true })).into_response();
    r.headers_mut()
        .insert(header::SET_COOKIE, session_cookie("", 0));
    r
}

#[derive(Deserialize)]
struct ChangeReq {
    old: String,
    new: String,
}

async fn change_password(State(a): St, Json(req): Json<ChangeReq>) -> Response {
    if let Some(wait) = a.throttle.blocked("login") {
        return say(
            StatusCode::TOO_MANY_REQUESTS,
            &format!("too many wrong passwords; wait {} s", wait.as_secs() + 1),
        );
    }
    let Some(file) = a.admin_file() else {
        return say(StatusCode::CONFLICT, "no admin password set");
    };
    let auth = match derive(req.old, keys::from_hex(&file.salt).unwrap_or_default()).await {
        Ok(k) => k,
        Err(r) => return *r,
    };
    if !crate::store::same(
        &keys::from_hex(&file.hash).unwrap_or_default(),
        &keys::auth_hash(&auth),
    ) {
        a.throttle.failed("login");
        return say(StatusCode::FORBIDDEN, "the current password is wrong");
    }
    if let Err(r) = check_admin_password(&req.new) {
        return *r;
    }
    if let Err(r) = save_password(&a, req.new).await {
        return *r;
    }
    // Other browsers must log in again.
    a.sessions.lock().unwrap().clear();
    logged_in_reply(&a)
}

#[derive(Serialize)]
struct AccountView {
    user: String,
    pending: bool,
    unverified: bool,
    encrypted: bool,
    email: Option<String>,
    created: u64,
    bytes: u64,
    notes: usize,
    images: usize,
    /// How much it may store, and whether that's its own limit rather than the server's.
    storage: u64,
    own_storage: bool,
}

#[derive(Serialize)]
struct MailView {
    host: String,
    port: u16,
    user: String,
    from: String,
}

#[derive(Serialize)]
struct Overview {
    version: &'static str,
    signup: Signup,
    max_accounts: usize,
    max_pending: usize,
    quota_bytes: u64,
    quota_notes: usize,
    quota_images: usize,
    total_bytes: Option<u64>,
    email_verification: bool,
    /// The mail account without its password.
    mail: Option<MailView>,
    mail_presets: Vec<(&'static str, &'static str, u16)>,
    accounts: Vec<AccountView>,
    /// Open account codes: (id, expiry, username).
    invites: Vec<(String, u64, Option<String>)>,
    /// Saved ports, and the ones in use now (they differ until a restart; None: unknown).
    ports: crate::config::Ports,
    ports_now: PortsNow,
    data_folder: DataFolderView,
}

/// Where the data lives, and a move waiting for the next start (plan 0023).
#[derive(Serialize)]
struct DataFolderView {
    path: String,
    /// Notes and images of all accounts, in bytes.
    stored: u64,
    move_to: Option<String>,
    move_error: Option<String>,
}

#[derive(Deserialize)]
struct MoveReq {
    /// None: cancel a waiting move.
    path: Option<String>,
}

#[derive(Serialize)]
struct PortsNow {
    devices: Option<u16>,
    admin: u16,
    https: Option<u16>,
}

async fn overview(State(a): St) -> Json<Overview> {
    let c = a.store.settings.get();
    let accounts = a
        .store
        .accounts()
        .into_iter()
        .map(|acc| {
            let u = a.store.usage(&acc.user);
            AccountView {
                pending: acc.pending,
                unverified: acc.unverified,
                encrypted: acc.encrypted,
                email: acc.email,
                created: acc.created,
                bytes: u.bytes,
                notes: u.notes,
                images: u.blobs,
                storage: c.storage_for(&acc.user),
                own_storage: c.account_storage.contains_key(&acc.user),
                user: acc.user,
            }
        })
        .collect();
    Json(Overview {
        version: env!("CARGO_PKG_VERSION"),
        signup: c.signup,
        max_accounts: c.max_accounts,
        max_pending: c.max_pending,
        quota_bytes: c.quota_bytes,
        quota_notes: c.quota_notes,
        quota_images: c.quota_images,
        total_bytes: c.total_bytes,
        email_verification: c.email_verification,
        mail: c.smtp.map(|s| MailView {
            host: s.host,
            port: s.port,
            user: s.user,
            from: s.from,
        }),
        mail_presets: crate::email::PRESETS.to_vec(),
        accounts,
        invites: a.store.settings.invites(),
        ports: c.ports,
        ports_now: PortsNow {
            devices: a.internet.as_ref().map(|i| i.plain_port()),
            admin: a.port,
            https: a.internet.as_ref().map(|i| i.port()),
        },
        data_folder: DataFolderView {
            path: a
                .store
                .dir()
                .canonicalize()
                .unwrap_or_else(|_| a.store.dir().to_path_buf())
                .to_string_lossy()
                .into_owned(),
            stored: a.store.total_usage(),
            move_to: c.move_to.clone(),
            move_error: c.move_error.clone(),
        },
    })
}

/// Ask for the data folder to move at the next start, after checking the target can take
/// it (plan 0023); `path: null` cancels.
async fn set_data_folder(State(a): St, Json(r): Json<MoveReq>) -> Response {
    let to = match r.path {
        None => None,
        Some(p) => match crate::datadir::check_target(a.store.dir(), &p) {
            Ok(to) => Some(to.to_string_lossy().into_owned()),
            Err(e) => return say(StatusCode::BAD_REQUEST, &e),
        },
    };
    saved(a.store.settings.update(|c| {
        c.move_to = to;
        c.move_error = None;
    }))
}

/// Save the ports for the next start (a running listener can't move).
async fn set_ports(State(a): St, Json(p): Json<crate::config::Ports>) -> Response {
    if let Err(e) = p.check() {
        return say(StatusCode::BAD_REQUEST, &e);
    }
    saved(a.store.settings.update(|c| c.ports = p))
}

fn saved(r: Result<impl Sized, String>) -> Response {
    match r {
        Ok(_) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => say(StatusCode::BAD_REQUEST, &e),
    }
}

#[derive(Deserialize)]
struct SignupReq {
    mode: Signup,
}

async fn set_signup(State(a): St, Json(req): Json<SignupReq>) -> Response {
    if req.mode == crate::config::Signup::Open && a.store.settings.get().total_bytes.is_none() {
        return say(StatusCode::BAD_REQUEST, crate::config::OPEN_NEEDS_TOTAL);
    }
    saved(a.store.settings.update(|c| c.signup = req.mode))
}

#[derive(Deserialize)]
struct LimitsReq {
    max_accounts: usize,
    max_pending: usize,
    quota_bytes: u64,
    quota_notes: usize,
    quota_images: usize,
    total_bytes: Option<u64>,
}

async fn set_limits(State(a): St, Json(r): Json<LimitsReq>) -> Response {
    if r.max_accounts == 0 || r.quota_notes == 0 || r.quota_bytes < (1 << 20) {
        return say(
            StatusCode::BAD_REQUEST,
            "those limits leave no room for anyone",
        );
    }
    if r.total_bytes.is_none() && a.store.settings.get().signup == crate::config::Signup::Open {
        return say(StatusCode::BAD_REQUEST, crate::config::OPEN_NEEDS_TOTAL);
    }
    saved(a.store.settings.update(|c| {
        c.max_accounts = r.max_accounts;
        c.max_pending = r.max_pending;
        c.quota_bytes = r.quota_bytes;
        c.quota_notes = r.quota_notes;
        c.quota_images = r.quota_images;
        c.total_bytes = r.total_bytes;
    }))
}

async fn approve(State(a): St, Path(user): Path<String>) -> Response {
    match a.store.approve(&user) {
        Ok(true) => saved(Ok(())),
        Ok(false) => say(StatusCode::NOT_FOUND, "no such request"),
        Err(e) => say(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

async fn remove(State(a): St, Path(user): Path<String>) -> Response {
    match a.store.remove_user(&user) {
        Ok(true) => saved(Ok(())),
        Ok(false) => say(StatusCode::NOT_FOUND, "no such account"),
        Err(e) => say(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

/// Give one account its own storage limit, or (null) the server's again.
async fn set_storage(
    State(a): St,
    Path(user): Path<String>,
    Json(req): Json<StorageReq>,
) -> Response {
    if req.bytes.is_some_and(|b| b < (1 << 20)) {
        return say(StatusCode::BAD_REQUEST, "use at least 1 MB");
    }
    if !a.store.accounts().iter().any(|acc| acc.user == user) {
        return say(StatusCode::NOT_FOUND, "no such account");
    }
    saved(
        a.store
            .settings
            .update(|c| match req.bytes {
                Some(b) => {
                    c.account_storage.insert(user, b);
                }
                None => {
                    c.account_storage.remove(&user);
                }
            })
            .map(|_| ()),
    )
}

/// Reset an unencrypted account's password (encrypted ones are refused by the store: a
/// password set here couldn't open their notes).
async fn reset_password(
    State(a): St,
    Path(user): Path<String>,
    Json(req): Json<PasswordReq>,
) -> Response {
    if req.password.chars().count() < keys::MIN_PASSWORD {
        return say(
            StatusCode::BAD_REQUEST,
            "use a password of at least 8 characters",
        );
    }
    if !a.store.accounts().iter().any(|x| x.user == user) {
        return say(StatusCode::NOT_FOUND, "no such account");
    }
    let store = a.store.clone();
    let r = tokio::task::spawn_blocking(move || store.set_user(&user, &req.password)).await;
    saved(r.map_err(|e| e.to_string()).and_then(|r| r))
}

#[derive(Deserialize)]
struct CodeReq {
    user: String,
}

/// A code that creates the account `user` (plan 0021): the host names the account, its
/// owner enters name and code in Mara Sync and chooses the password there.
async fn new_invite(State(a): St, Json(r): Json<CodeReq>) -> Response {
    match a.store.new_account_code(r.user.trim()) {
        Ok(code) => Json(serde_json::json!({ "code": code })).into_response(),
        Err(e) => say(StatusCode::BAD_REQUEST, &e),
    }
}

async fn revoke_invite(State(a): St, Path(id): Path<String>) -> Response {
    saved(a.store.settings.revoke_invite(&id))
}

#[derive(Deserialize)]
struct MailReq {
    host: String,
    port: u16,
    user: String,
    /// Empty: keep the saved password.
    #[serde(default)]
    password: String,
    from: String,
}

async fn set_mail(State(a): St, Json(r): Json<MailReq>) -> Response {
    let host = r.host.trim().to_owned();
    let ok_host = !host.is_empty()
        && host.len() <= 253
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if !ok_host || r.port == 0 {
        return say(
            StatusCode::BAD_REQUEST,
            "enter the mail server's name and port",
        );
    }
    if r.from.parse::<lettre::message::Mailbox>().is_err() {
        return say(StatusCode::BAD_REQUEST, "the sender isn't a valid address");
    }
    saved(a.store.settings.update(|c| {
        let password = if r.password.is_empty() {
            c.smtp
                .as_ref()
                .map(|s| s.password.clone())
                .unwrap_or_default()
        } else {
            r.password
        };
        c.smtp = Some(crate::email::Smtp {
            host,
            port: r.port,
            user: r.user,
            password,
            from: r.from,
        });
    }))
}

#[derive(Deserialize)]
struct TestReq {
    to: String,
}

async fn test_mail(State(a): St, Json(r): Json<TestReq>) -> Response {
    let Some(to) = crate::email::normalize_address(&r.to) else {
        return say(StatusCode::BAD_REQUEST, "not a valid email address");
    };
    let Some(mailer) = a.store.mail() else {
        return say(StatusCode::CONFLICT, "save a mail account first");
    };
    match mailer
        .send(
            &to,
            "Mara test mail",
            "Your Mara server can send email.".into(),
        )
        .await
    {
        Ok(()) => saved(Ok(())),
        Err(e) => say(StatusCode::BAD_GATEWAY, &e),
    }
}

#[derive(Deserialize)]
struct OnReq {
    on: bool,
}

async fn set_verify_email(State(a): St, Json(r): Json<OnReq>) -> Response {
    if r.on && a.store.mail().is_none() {
        return say(StatusCode::CONFLICT, "save a mail account first");
    }
    saved(a.store.settings.update(|c| c.email_verification = r.on))
}

#[derive(Serialize)]
struct InternetView {
    /// None: managed from the command line (`serve --https`).
    status: Option<crate::internet::Status>,
    /// The port to forward 443 to, when forwarding by hand.
    port: Option<u16>,
    /// The plain home-network port: what an existing tunnel or web server forwards to.
    plain_port: Option<u16>,
    /// What devices at home connect to, e.g. `http://192.168.1.10:8787`.
    home_url: Option<String>,
    address: Option<String>,
}

async fn internet_status(State(a): St) -> Json<InternetView> {
    Json(InternetView {
        status: a.internet.as_ref().map(|i| i.status()),
        port: a.internet.as_ref().map(|i| i.port()),
        plain_port: a.internet.as_ref().map(|i| i.plain_port()),
        home_url: a.internet.as_ref().and_then(|i| i.home_url()),
        address: a.store.settings.get().address,
    })
}

#[derive(Deserialize)]
struct StartReq {
    /// Forwarded by hand to this address; None asks the router.
    #[serde(default)]
    address: Option<String>,
}

async fn internet_start(State(a): St, Json(r): Json<StartReq>) -> Response {
    let Some(internet) = &a.internet else {
        return say(
            StatusCode::CONFLICT,
            "this server was started with --https; manage it there",
        );
    };
    let address = match r
        .address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None => None,
        Some(s) => match crate::internet::check_address(s) {
            Some(ok) => Some(ok),
            None => {
                return say(
                    StatusCode::BAD_REQUEST,
                    "enter your public IP address or a domain name (like home.example.com)",
                );
            }
        },
    };
    match internet.start(address) {
        Ok(()) => saved(Ok(())),
        Err(e) => say(StatusCode::CONFLICT, &e),
    }
}

async fn internet_stop(State(a): St) -> Response {
    match &a.internet {
        Some(i) => saved(i.stop()),
        None => say(
            StatusCode::CONFLICT,
            "this server was started with --https; manage it there",
        ),
    }
}
