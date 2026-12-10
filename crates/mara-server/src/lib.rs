//! Self-hostable Mara sync server (plan 0005). Stores records and blobs it never reads;
//! devices merge them (Yjs). Run with `mara-server serve`; see `docs/SELF_HOSTING.md`.

pub mod store;

pub mod admin;
pub mod config;
pub mod datadir;
pub mod email;
pub mod internet;
pub mod limits;
pub mod tls;
pub mod upnp;

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use mara_sync::{keys, proto};
use serde::{Deserialize, Serialize};
pub use store::Store;
use store::{KeyRefused, PasswordRefused, Proof};

/// Response header on pulls: the number of the first record in the body.
pub const FIRST_HEADER: &str = "x-mara-first";

type Shared = State<Arc<Store>>;

/// Largest request body (a big image plus framing).
const MAX_BODY: usize = 80 << 20;
/// Largest images-in-use report (20 000 IDs as JSON is about 1.4 MB).
const BLOBS_REPORT_BODY: usize = 4 << 20;
/// Largest body of a request made before logging in.
const PUBLIC_BODY: usize = 16 << 10;
/// Pull responses are cut around this size; clients ask again for the rest.
const PULL_BYTES: usize = 8 << 20;

pub fn app(store: Arc<Store>) -> Router {
    let guards = Arc::new(limits::Guards::default());
    // Reachable without logging in: small bodies only.
    let public = Router::new()
        .route(
            "/v1/health",
            get(|| async { concat!("mara-server ", env!("CARGO_PKG_VERSION")) }),
        )
        .route("/v1/salt/{user}", get(salt))
        .route("/v1/login", post(login))
        .route("/v1/signup", get(signup_info).post(signup))
        .route("/v1/signup/verify", post(verify_email))
        .route("/v1/signup/code", post(new_code))
        .route("/v1/password", post(change_password))
        .route("/v1/recovery/key", post(recovery_key))
        .layer(DefaultBodyLimit::max(PUBLIC_BODY));
    // The session is checked before the body is read (see `session`).
    let private = Router::new()
        .route("/v1/notes", get(list_notes))
        .route("/v1/notes/{id}", axum::routing::delete(delete_note))
        .route("/v1/notes/{id}/records", get(pull).post(push))
        .route("/v1/notes/{id}/snapshot", axum::routing::put(snapshot))
        .route("/v1/recovery", axum::routing::put(set_recovery))
        .route(
            "/v1/blobs/{hash}",
            get(get_blob).put(put_blob).head(head_blob),
        )
        .route("/v1/key", get(get_key).put(put_key))
        .route(
            "/v1/blobs-in-use",
            post(blobs_in_use).layer(DefaultBodyLimit::max(BLOBS_REPORT_BODY)),
        )
        .route_layer(axum::middleware::from_fn_with_state(store.clone(), session))
        .layer(DefaultBodyLimit::max(MAX_BODY));
    public
        .merge(private)
        .layer(axum::Extension(guards))
        .with_state(store)
}

/// The logged-in account, set by [`session`].
#[derive(Clone)]
struct User(String);

/// Memory reserved for the request's body, held until the reply is sent.
#[derive(Clone)]
struct Held(#[allow(dead_code)] Arc<limits::Reserved>);

/// For routes that need a login: check the token first, and for requests with a body
/// reserve memory for it (its declared length) before it's read. An unauthenticated or
/// oversized request never gets its body read.
async fn session(
    State(store): Shared,
    axum::Extension(guards): axum::Extension<Arc<limits::Guards>>,
    mut req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let Some(user) = user(&store, req.headers()) else {
        return unauthorized();
    };
    if matches!(
        *req.method(),
        axum::http::Method::POST | axum::http::Method::PUT
    ) {
        let len = req
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<usize>().ok());
        let Some(len) = len else {
            return status(StatusCode::LENGTH_REQUIRED, "send Content-Length");
        };
        if len > MAX_BODY {
            return status(StatusCode::PAYLOAD_TOO_LARGE, "too large");
        }
        match guards.reserve(&user, len).await {
            Ok(r) => {
                req.extensions_mut().insert(Held(Arc::new(r)));
            }
            Err(busy) => return busy_reply(busy),
        }
    }
    req.extensions_mut().insert(User(user));
    next.run(req).await
}

/// A storage error as a reply: limits are 507 (the client says the account or server is
/// full), bad input 400, anything else 500 without details (they could name server paths).
fn io_reply(e: &std::io::Error) -> Response {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::QuotaExceeded | ErrorKind::StorageFull => {
            status(StatusCode::INSUFFICIENT_STORAGE, &e.to_string())
        }
        ErrorKind::InvalidInput | ErrorKind::InvalidData => {
            status(StatusCode::BAD_REQUEST, &e.to_string())
        }
        _ => {
            eprintln!("mara-server: storage error: {e}");
            status(StatusCode::INTERNAL_SERVER_ERROR, "storage error")
        }
    }
}

fn busy_reply(busy: limits::Busy) -> Response {
    let (code, msg) = match busy {
        limits::Busy::User => (
            StatusCode::TOO_MANY_REQUESTS,
            "too much in flight for this account",
        ),
        limits::Busy::Server => (StatusCode::SERVICE_UNAVAILABLE, "server busy, try again"),
    };
    let mut r = status(code, msg);
    r.headers_mut()
        .insert(header::RETRY_AFTER, header::HeaderValue::from_static("5"));
    r
}

/// Login-like requests from this address for this account are on hold.
fn slow_down(wait: std::time::Duration) -> Response {
    let mut r = status(
        StatusCode::TOO_MANY_REQUESTS,
        "too many wrong attempts; wait and try again",
    );
    if let Ok(v) = header::HeaderValue::from_str(&wait.as_secs().max(1).to_string()) {
        r.headers_mut().insert(header::RETRY_AFTER, v);
    }
    r
}

/// The client's address key for limits (see [`limits::client_key`]: the visitor's own
/// address behind a local tunnel or proxy); "unknown" when served without connection info.
struct ClientIp(String);

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _: &S,
    ) -> Result<Self, Self::Rejection> {
        let addr = parts
            .extensions
            .get::<axum::extract::ConnectInfo<limits::PeerAddr>>();
        Ok(Self(addr.map_or_else(
            || "unknown".to_owned(),
            |a| limits::client_key(a.0.0.ip(), &parts.headers),
        )))
    }
}

fn status(code: StatusCode, msg: &str) -> Response {
    (code, msg.to_owned()).into_response()
}

/// The user behind `Authorization: Bearer <token>`.
fn user(store: &Store, headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .and_then(|t| store.user_for(t))
}

fn unauthorized() -> Response {
    status(StatusCode::UNAUTHORIZED, "log in first")
}

#[derive(Serialize)]
struct SaltReply {
    salt: String,
}

async fn salt(State(store): Shared, Path(user): Path<String>) -> Json<SaltReply> {
    Json(SaltReply {
        salt: keys::to_hex(&store.salt(&user)),
    })
}

#[derive(Deserialize)]
struct LoginRequest {
    user: String,
    auth: String,
    /// The device secret from an earlier login, if any (plan 0027).
    #[serde(default)]
    device: Option<String>,
}

#[derive(Serialize)]
struct LoginReply {
    token: String,
    /// The device secret to send with the next login (plan 0027).
    #[serde(skip_serializing_if = "Option::is_none")]
    device: Option<String>,
}

async fn login(
    State(store): Shared,
    Extension(guards): Extension<Arc<limits::Guards>>,
    ClientIp(ip): ClientIp,
    Json(req): Json<LoginRequest>,
) -> Response {
    // A device that signed in before skips the account's wait (plan 0027), so someone
    // guessing at this account can't keep its owner's own devices out.
    let device = req.device.as_deref().and_then(keys::from_hex);
    let known = device
        .as_deref()
        .is_some_and(|d| store.known_device(&req.user, d));
    let blocked = match known {
        true => guards.device_login_blocked(&ip),
        false => guards.login_blocked(&ip, &req.user),
    };
    if let Some(wait) = blocked {
        return slow_down(wait);
    }
    let auth = keys::from_hex(&req.auth).unwrap_or_default();
    let token = store.login(&req.user, &auth);
    let ok = token != Err(store::LoginRefused::Wrong);
    match known {
        true => guards.device_login_result(&ip, ok),
        false => guards.login_result(&ip, &req.user, ok),
    }
    match token {
        Ok(token) => {
            // Without a remembered device the login still works, as before.
            let device = store
                .remember_device(&req.user, device.as_deref())
                .inspect_err(|e| eprintln!("mara-server: couldn't remember a device: {e}"))
                .ok();
            Json(LoginReply { token, device }).into_response()
        }
        Err(store::LoginRefused::Wrong) => {
            status(StatusCode::UNAUTHORIZED, "wrong username or password")
        }
        Err(store::LoginRefused::Pending) => status(StatusCode::FORBIDDEN, PENDING),
        Err(store::LoginRefused::Unverified) => status(StatusCode::PRECONDITION_FAILED, UNVERIFIED),
    }
}

/// What a pending account is told when it logs in (the client shows it as is).
pub const PENDING: &str = "your account is waiting for the server owner's approval";

/// What an account whose email isn't verified yet is told when it logs in.
pub const UNVERIFIED: &str = "enter the code we emailed you to finish creating your account";

#[derive(Deserialize)]
struct VerifyRequest {
    user: String,
    auth: String,
    #[serde(default)]
    code: String,
}

fn verify_refused(e: store::VerifyRefused) -> Response {
    use store::VerifyRefused as V;
    match e {
        V::Unauthorized => status(StatusCode::UNAUTHORIZED, "wrong username or password"),
        V::NotWaiting => status(StatusCode::CONFLICT, "this account has no code to enter"),
        V::WrongCode => status(StatusCode::FORBIDDEN, "wrong code"),
        V::NewCodeNeeded => status(
            StatusCode::GONE,
            "that code no longer works; ask for a new one",
        ),
        V::TooSoon => status(
            StatusCode::TOO_MANY_REQUESTS,
            "wait a minute before asking for another code",
        ),
        V::Io(e) => io_reply(&std::io::Error::other(e)),
    }
}

/// Finish a sign-up with the emailed code (plan 0021 step 3b).
async fn verify_email(
    State(store): Shared,
    Extension(guards): Extension<Arc<limits::Guards>>,
    ClientIp(ip): ClientIp,
    Json(req): Json<VerifyRequest>,
) -> Response {
    if let Some(wait) = guards.login_blocked(&ip, &req.user) {
        return slow_down(wait);
    }
    let auth = keys::from_hex(&req.auth).unwrap_or_default();
    let r = store.verify_email(&req.user, &auth, &req.code);
    if matches!(r, Err(store::VerifyRefused::Unauthorized)) {
        guards.login_result(&ip, &req.user, false);
    }
    match r {
        Ok(pending) => Json(SignupReply {
            active: !pending,
            verify: false,
        })
        .into_response(),
        Err(e) => verify_refused(e),
    }
}

/// Mail a new code (the last one expired, or never arrived).
async fn new_code(
    State(store): Shared,
    Extension(guards): Extension<Arc<limits::Guards>>,
    ClientIp(ip): ClientIp,
    Json(req): Json<VerifyRequest>,
) -> Response {
    if let Some(wait) = guards.login_blocked(&ip, &req.user) {
        return slow_down(wait);
    }
    let Some(mailer) = store.mail() else {
        return status(
            StatusCode::SERVICE_UNAVAILABLE,
            "this server can't send email right now",
        );
    };
    let auth = keys::from_hex(&req.auth).unwrap_or_default();
    match store.new_code(&req.user, &auth) {
        Ok((code, to)) => {
            let (subject, body) = email::code_mail(&req.user, &code);
            match mailer.send(&to, &subject, body).await {
                Ok(()) => StatusCode::NO_CONTENT.into_response(),
                Err(e) => {
                    eprintln!("mara-server: couldn't send a sign-up code: {e}");
                    status(
                        StatusCode::BAD_GATEWAY,
                        "couldn't send the email; try again later",
                    )
                }
            }
        }
        Err(store::VerifyRefused::Unauthorized) => {
            guards.login_result(&ip, &req.user, false);
            verify_refused(store::VerifyRefused::Unauthorized)
        }
        Err(e) => verify_refused(e),
    }
}

#[derive(Serialize)]
struct SignupInfo {
    /// "open", "request" or "invite".
    mode: config::Signup,
    /// Sign-up needs an email address (a code is mailed to it).
    email: bool,
}

/// How this server takes sign-ups, so the app can show the right form.
async fn signup_info(State(store): Shared) -> Json<SignupInfo> {
    let c = store.settings.get();
    Json(SignupInfo {
        mode: c.signup,
        email: c.email_verification,
    })
}

#[derive(Deserialize)]
struct SignupRequest {
    user: String,
    salt: String,
    auth: String,
    #[serde(default)]
    invite: Option<String>,
    #[serde(default)]
    email: Option<String>,
}

#[derive(Serialize)]
struct SignupReply {
    /// False: the account waits for the emailed code or the admin's approval.
    active: bool,
    /// A code was mailed: send it to /v1/signup/verify.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    verify: bool,
}

/// Create an account from the app (plan 0021 step 3). The device sends a salt it chose and
/// the login key derived from the password; the password never leaves it.
async fn signup(
    State(store): Shared,
    Extension(guards): Extension<Arc<limits::Guards>>,
    ClientIp(ip): ClientIp,
    Json(req): Json<SignupRequest>,
) -> Response {
    let config = store.settings.get();
    let mode = config.signup;
    if let Some(wait) = guards.login_ip.blocked(&ip) {
        return slow_down(wait);
    }
    // Email verification: an address is needed, and a way to send mail.
    // A code from the host (plan 0021): the host named this account and vouches for its
    // owner, so it works in every mode, needs no approval or email, and skips the hourly
    // sign-up limit (wrong codes still count as failed logins).
    let coded = req.invite.as_deref().is_some_and(|c| !c.trim().is_empty());
    let (email, mailer) = if config.email_verification && !coded {
        let Some(email) = req.email.as_deref().and_then(email::normalize_address) else {
            return status(
                StatusCode::BAD_REQUEST,
                "this server needs a valid email address",
            );
        };
        let Some(mailer) = store.mail() else {
            return status(
                StatusCode::SERVICE_UNAVAILABLE,
                "this server can't send email right now",
            );
        };
        (Some(email), Some(mailer))
    } else {
        (None, None)
    };
    if !coded && mode == config::Signup::Invite {
        return status(
            StatusCode::FORBIDDEN,
            "this server takes new accounts only with a code from its owner",
        );
    }
    if !proto::valid_user(&req.user) {
        return status(
            StatusCode::BAD_REQUEST,
            "usernames are 1-32 of a-z, 0-9, _ and -",
        );
    }
    if !coded && (!guards.signup_ip.take(&ip) || !guards.signup_all.take("all")) {
        let mut r = status(
            StatusCode::TOO_MANY_REQUESTS,
            "too many new accounts; try again later",
        );
        r.headers_mut().insert(
            header::RETRY_AFTER,
            header::HeaderValue::from_static("3600"),
        );
        return r;
    }
    let salt = keys::from_hex(&req.salt).unwrap_or_default();
    let auth = keys::from_hex(&req.auth).unwrap_or_default();
    if !coded && store.settings.reserved(&req.user) {
        // The host made a code for this name: only its owner can take it.
        return status(StatusCode::CONFLICT, "that username is taken");
    }
    if coded {
        // Checked last, so a code is used up only by a sign-up that otherwise works.
        if salt.len() != keys::SALT_LEN || auth.len() != 32 {
            return status(StatusCode::BAD_REQUEST, "bad salt or login key");
        }
        let accounts = store.accounts();
        if accounts.iter().any(|a| a.user == req.user) {
            return status(StatusCode::CONFLICT, "that username is taken");
        }
        // A full server would refuse after the code is spent: keep it for later.
        if accounts.len() >= config.max_accounts {
            return status(
                StatusCode::SERVICE_UNAVAILABLE,
                "this server isn't taking new accounts right now",
            );
        }
        match store
            .settings
            .take_invite(req.invite.as_deref().unwrap_or_default(), &req.user)
        {
            Ok(true) => {}
            Ok(false) => {
                guards.login_ip.failed(&ip);
                return status(
                    StatusCode::FORBIDDEN,
                    "that code isn't valid for this username (or was already used)",
                );
            }
            Err(e) => return io_reply(&std::io::Error::other(e)),
        }
    }
    let pending = !coded && mode == config::Signup::Request;
    match store.sign_up(&req.user, &salt, &auth, pending, email.as_deref()) {
        Ok(Some(code)) => {
            let (subject, body) = email::code_mail(&req.user, &code);
            let to = email.unwrap_or_default();
            if let Err(e) = mailer
                .expect("set with email")
                .send(&to, &subject, body)
                .await
            {
                // No mail, no way to finish: undo, so the name is free again.
                let _ = store.remove_user(&req.user);
                eprintln!("mara-server: couldn't send a sign-up code: {e}");
                return status(
                    StatusCode::BAD_GATEWAY,
                    "couldn't send the email; try again later",
                );
            }
            Json(SignupReply {
                active: false,
                verify: true,
            })
            .into_response()
        }
        Ok(None) => Json(SignupReply {
            active: !pending,
            verify: false,
        })
        .into_response(),
        Err(store::SignupRefused::Invalid(e)) => status(StatusCode::BAD_REQUEST, e),
        Err(store::SignupRefused::Taken) => status(StatusCode::CONFLICT, "that username is taken"),
        Err(store::SignupRefused::EmailTaken) => status(
            StatusCode::CONFLICT,
            "another account uses that email address",
        ),
        Err(store::SignupRefused::Full) => status(
            StatusCode::SERVICE_UNAVAILABLE,
            "this server isn't taking new accounts right now",
        ),
        Err(store::SignupRefused::Io(e)) => io_reply(&std::io::Error::other(e)),
    }
}

#[derive(Serialize)]
struct NoteEntry {
    id: String,
    count: usize,
    first: usize,
    deleted: bool,
}

async fn list_notes(State(store): Shared, Extension(User(user)): Extension<User>) -> Response {
    match store.list(&user) {
        Ok(notes) => Json(
            notes
                .into_iter()
                .map(|n| NoteEntry {
                    id: n.id,
                    count: n.count,
                    first: n.first,
                    deleted: n.deleted,
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => io_reply(&e),
    }
}

#[derive(Deserialize)]
struct After {
    #[serde(default)]
    after: usize,
}

async fn pull(
    State(store): Shared,
    Extension(User(user)): Extension<User>,
    Path(id): Path<String>,
    Query(q): Query<After>,
) -> Response {
    match store.pull(&user, &id, q.after, PULL_BYTES) {
        Ok((first, records)) => {
            let body = proto::encode_frames(records.iter().map(Vec::as_slice));
            (
                [
                    (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
                    (
                        header::HeaderName::from_static(FIRST_HEADER),
                        first.to_string(),
                    ),
                ],
                body,
            )
                .into_response()
        }
        Err(e) => io_reply(&e),
    }
}

#[derive(Serialize)]
struct PushReply {
    /// Records the note has now.
    count: usize,
    /// How many of the pushed records were new (others were already there).
    accepted: usize,
}

async fn push(
    State(store): Shared,
    Extension(User(user)): Extension<User>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let records = match proto::decode_frames(&body) {
        Ok(r) => r,
        Err(e) => return status(StatusCode::BAD_REQUEST, &e),
    };
    match store.push(&user, &id, &records) {
        Ok((count, accepted)) => Json(PushReply { count, accepted }).into_response(),
        Err(e) => io_reply(&e),
    }
}

#[derive(Deserialize)]
struct Upto {
    upto: usize,
}

/// Replace a note's records before `upto` with the snapshot in the body (plan 0008).
async fn snapshot(
    State(store): Shared,
    Extension(User(user)): Extension<User>,
    Path(id): Path<String>,
    Query(q): Query<Upto>,
    body: Bytes,
) -> Response {
    match store.snapshot(&user, &id, q.upto, &body) {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => status(
            StatusCode::CONFLICT,
            "the note changed; snapshot not applied",
        ),
        Err(e) => io_reply(&e),
    }
}

#[derive(Deserialize)]
struct PasswordRequest {
    user: String,
    /// One of these proves the change is allowed.
    #[serde(default)]
    old_auth: Option<String>,
    #[serde(default)]
    recovery_auth: Option<String>,
    salt: String,
    auth: String,
    /// Encrypted accounts: the master key wrapped for the new password.
    #[serde(default)]
    key: Option<String>,
}

/// Change the password. Proven in the body rather than by a session token, so a stolen
/// token can't take over the account.
async fn change_password(
    State(store): Shared,
    Extension(guards): Extension<Arc<limits::Guards>>,
    ClientIp(ip): ClientIp,
    Json(req): Json<PasswordRequest>,
) -> Response {
    if let Some(wait) = guards.login_blocked(&ip, &req.user) {
        return slow_down(wait);
    }
    let hex = |s: &Option<String>| s.as_deref().map(|h| keys::from_hex(h).unwrap_or_default());
    let (old, rec) = (hex(&req.old_auth), hex(&req.recovery_auth));
    let proof = match (&old, &rec) {
        (Some(a), None) => Proof::Password(a),
        (None, Some(a)) => Proof::Recovery(a),
        _ => return status(StatusCode::BAD_REQUEST, "send old_auth or recovery_auth"),
    };
    let salt = keys::from_hex(&req.salt).unwrap_or_default();
    let auth = keys::from_hex(&req.auth).unwrap_or_default();
    let key = hex(&req.key);
    let result = store.change_password(&req.user, proof, &salt, &auth, key.as_deref());
    if matches!(result, Ok(()) | Err(PasswordRefused::Unauthorized)) {
        guards.login_result(&ip, &req.user, result.is_ok());
    }
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(PasswordRefused::Unauthorized) => status(
            StatusCode::UNAUTHORIZED,
            "wrong username, password or recovery code",
        ),
        Err(PasswordRefused::WrongMode) => status(
            StatusCode::CONFLICT,
            "encrypted accounts need their key re-wrapped; plain accounts have none",
        ),
        Err(PasswordRefused::Invalid(e)) => status(StatusCode::BAD_REQUEST, e),
        Err(PasswordRefused::Io(e)) => status(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

#[derive(Deserialize)]
struct RecoveryRequest {
    auth: String,
    key: String,
}

async fn set_recovery(
    State(store): Shared,
    Extension(User(user)): Extension<User>,
    Json(req): Json<RecoveryRequest>,
) -> Response {
    let auth = keys::from_hex(&req.auth).unwrap_or_default();
    let key = keys::from_hex(&req.key).unwrap_or_default();
    match store.set_recovery(&user, &auth, &key) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(KeyRefused::NotEncrypted) => status(
            StatusCode::CONFLICT,
            "only encrypted accounts have recovery codes",
        ),
        Err(KeyRefused::Io(e)) => status(StatusCode::BAD_REQUEST, &e),
        Err(_) => status(StatusCode::INTERNAL_SERVER_ERROR, "unexpected"),
    }
}

#[derive(Deserialize)]
struct RecoveryKeyRequest {
    user: String,
    auth: String,
}

/// The master key wrapped with the recovery code's key (useless without the code).
async fn recovery_key(
    State(store): Shared,
    Extension(guards): Extension<Arc<limits::Guards>>,
    ClientIp(ip): ClientIp,
    Json(req): Json<RecoveryKeyRequest>,
) -> Response {
    if let Some(wait) = guards.login_blocked(&ip, &req.user) {
        return slow_down(wait);
    }
    let auth = keys::from_hex(&req.auth).unwrap_or_default();
    let key = store.recovery_key(&req.user, &auth);
    guards.login_result(&ip, &req.user, key.is_some());
    match key {
        Some(k) => ([(header::CONTENT_TYPE, "application/octet-stream")], k).into_response(),
        None => status(StatusCode::UNAUTHORIZED, "wrong username or recovery code"),
    }
}

async fn delete_note(
    State(store): Shared,
    Extension(User(user)): Extension<User>,
    Path(id): Path<String>,
) -> Response {
    match store.delete(&user, &id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => io_reply(&e),
    }
}

async fn head_blob(
    State(store): Shared,
    Extension(User(user)): Extension<User>,
    Path(hash): Path<String>,
) -> Response {
    if store.has_blob(&user, &hash) {
        StatusCode::OK.into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

async fn get_blob(
    State(store): Shared,
    Extension(User(user)): Extension<User>,
    Extension(guards): Extension<Arc<limits::Guards>>,
    Path(hash): Path<String>,
) -> Response {
    let Some(size) = store.blob_size(&user, &hash) else {
        return status(StatusCode::NOT_FOUND, "no such blob");
    };
    let _held = match guards.reserve(&user, size).await {
        Ok(r) => r,
        Err(busy) => return busy_reply(busy),
    };
    match store.get_blob(&user, &hash) {
        Some(data) => ([(header::CONTENT_TYPE, "application/octet-stream")], data).into_response(),
        None => status(StatusCode::NOT_FOUND, "no such blob"),
    }
}

async fn put_blob(
    State(store): Shared,
    Extension(User(user)): Extension<User>,
    Path(hash): Path<String>,
    body: Bytes,
) -> Response {
    match store.put_blob(&user, &hash, &body) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => io_reply(&e),
    }
}

#[derive(Deserialize)]
struct BlobsInUse {
    blobs: Vec<String>,
}

#[derive(Serialize)]
struct BlobsMissing {
    missing: Vec<String>,
}

/// A device reports the images its notes use; unused ones are collected (plan 0021 step
/// 3c). The reply names used images the server lacks, for the device to send.
async fn blobs_in_use(
    State(store): Shared,
    Extension(User(user)): Extension<User>,
    Json(req): Json<BlobsInUse>,
) -> Response {
    let store = store.clone();
    let r = tokio::task::spawn_blocking(move || store.blobs_in_use(&user, &req.blobs)).await;
    match r {
        Ok(Ok(missing)) => Json(BlobsMissing { missing }).into_response(),
        Ok(Err(e)) => io_reply(&e),
        Err(_) => status(StatusCode::INTERNAL_SERVER_ERROR, "storage error"),
    }
}

async fn get_key(State(store): Shared, Extension(User(user)): Extension<User>) -> Response {
    match store.get_key(&user) {
        Some(k) => ([(header::CONTENT_TYPE, "application/octet-stream")], k).into_response(),
        None => status(StatusCode::NOT_FOUND, "account is not encrypted"),
    }
}

async fn put_key(
    State(store): Shared,
    Extension(User(user)): Extension<User>,
    body: Bytes,
) -> Response {
    match store.set_key(&user, &body) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(KeyRefused::AlreadySet) => status(StatusCode::CONFLICT, "account is already encrypted"),
        Err(KeyRefused::HasNotes) => status(
            StatusCode::CONFLICT,
            "account already has unencrypted notes",
        ),
        Err(KeyRefused::NotEncrypted) => status(StatusCode::INTERNAL_SERVER_ERROR, "unexpected"),
        Err(KeyRefused::Io(e)) => status(StatusCode::BAD_REQUEST, &e),
    }
}

/// What to say when the router can't set things up and no address was given.
pub(crate) const BY_HAND: &str = "Set it up by hand instead: on your router, forward port 443 to this \
computer, then start the server with your public address: mara-server serve --https ADDRESS \
(your router's status page shows the address). See SELF_HOSTING.md.";

/// Serve over HTTPS on an already-bound listener, with a Let's Encrypt certificate kept
/// renewed (plan 0021). `address` is the public IP address or domain; without it, the
/// router is asked (UPnP) for the address, and in any case to forward port 443 here.
/// `ready` gets the address devices connect to, once a certificate is served.
pub fn serve_https_blocking(
    store: Arc<Store>,
    listener: std::net::TcpListener,
    data: &std::path::Path,
    address: Option<String>,
    staging: bool,
    admin: Option<AdminPage>,
    ready: impl FnOnce(String) + Send + 'static,
) -> Result<(), String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async move {
        if let Some(admin) = admin {
            start_admin(&store, admin, None).map_err(|e| e.to_string())?;
        }
        let router = internet::ask_router(port, address.as_deref()).await?;
        let address = match (address, &router) {
            (Some(a), _) => a,
            (None, Some((_, public))) => public.to_string(),
            (None, None) => unreachable!("returned above"),
        };
        let url = internet::url_for(&address);
        let https = Arc::new(tls::Https::new(data, &address, staging).map_err(|e| e.to_string())?);
        let tcp = tokio::net::TcpListener::from_std(listener).map_err(|e| e.to_string())?;
        let tls = tls::TlsListener::new(tcp, tls::server_config(https.certs.clone())).map_err(|e| e.to_string())?;
        eprintln!("mara-server: getting a certificate for {address}…");
        // The listener runs first: Let's Encrypt checks the address through it.
        let first = https.clone();
        tokio::spawn(async move {
            // Without one, the renewal loop keeps trying (and says why it fails).
            match first.load_stored()
                || first
                    .obtain()
                    .await
                    .map_err(|e| eprintln!("mara-server: no certificate yet: {e}"))
                    .is_ok()
            {
                true => ready(url),
                false => eprintln!("mara-server: devices can't connect until a certificate is obtained"),
            }
            first.keep_renewed().await;
        });
        let mut router = router.map(|(r, _)| r);
        let served = {
            let keep = async {
                match router.as_mut() {
                    Some(r) => r.keep().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                r = axum::serve(tls, app(store).into_make_service_with_connect_info::<limits::PeerAddr>()).into_future() => r.map_err(|e| e.to_string()),
                () = keep => Ok(()),
                () = stop_signal() => Ok(()),
            }
        };
        if let Some(r) = &router {
            r.close().await;
            eprintln!("mara-server: removed the router's port forwarding");
        }
        served
    })
}

/// Ctrl+C, or a service manager's stop (SIGTERM).
async fn stop_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("signal handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

/// Serve on an already-bound listener until the process ends (used by `main` and tests).
pub fn serve_blocking(store: Arc<Store>, listener: std::net::TcpListener) -> std::io::Result<()> {
    serve_with_admin_blocking(store, listener, None, None)
}

/// Start the admin page on `admin` (plan 0021 step 4), printing the first-start setup link.
/// The admin page's listener, and whether to open it in the browser at start (the
/// double-click launcher does; plan 0021).
pub struct AdminPage {
    pub listener: std::net::TcpListener,
    pub open: bool,
}

/// Open `url` in the default browser; on failure, say so (the link is printed anyway).
fn open_browser(url: &str) {
    #[cfg(windows)]
    let r = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = r {
        eprintln!("mara-server: couldn't open a browser ({e}); open the link above yourself");
    }
}

fn start_admin(
    store: &Arc<Store>,
    admin: AdminPage,
    internet: Option<Arc<internet::Internet>>,
) -> std::io::Result<()> {
    let AdminPage {
        listener: admin,
        open,
    } = admin;
    admin.set_nonblocking(true)?;
    let port = admin.local_addr()?.port();
    let (state, link) = admin::Admin::new(store.clone(), port, internet);
    let url = match link {
        Some(link) => {
            eprintln!(
                "mara-server: set the admin password (once) at {link}\n             (open it on this computer; the link works until the password is set)"
            );
            link
        }
        None => {
            let url = format!("http://127.0.0.1:{port}");
            eprintln!("mara-server: admin page at {url}");
            url
        }
    };
    if open {
        open_browser(&url);
    }
    let listener = tokio::net::TcpListener::from_std(admin)?;
    tokio::spawn(async move {
        if let Err(e) = admin::serve(state, listener).await {
            eprintln!("mara-server: admin page stopped: {e}");
        }
    });
    Ok(())
}

/// Like [`serve_blocking`], with the admin page on `admin` if given. With `https_listen`,
/// internet access (HTTPS on that address) can be switched on from the page, and comes
/// back on by itself if it was on before (plan 0021 step 5).
pub fn serve_with_admin_blocking(
    store: Arc<Store>,
    listener: std::net::TcpListener,
    admin: Option<AdminPage>,
    https_listen: Option<String>,
) -> std::io::Result<()> {
    listener.set_nonblocking(true)?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_io()
        .enable_time()
        .build()?;
    rt.block_on(async move {
        // One router for both listeners: the abuse limits count across them.
        let app = app(store.clone());
        let plain_port = listener.local_addr()?.port();
        let internet = https_listen.map(|listen| {
            internet::Internet::new(
                store.clone(),
                store.dir().to_owned(),
                listen,
                plain_port,
                app.clone(),
            )
        });
        if let Some(i) = &internet
            && let Some(address) = store.settings.get().address
        {
            eprintln!("mara-server: turning internet access back on for {address}");
            let _ = i.start(Some(address));
        }
        if let Some(admin) = admin {
            start_admin(&store, admin, internet.clone())?;
        }
        let listener = limits::PlainListener::new(tokio::net::TcpListener::from_std(listener)?);
        let served = tokio::select! {
            r = axum::serve(listener, app.into_make_service_with_connect_info::<limits::PeerAddr>()).into_future() => r,
            () = stop_signal() => Ok(()),
        };
        // Take the router's forwarding away, but keep the address for the next start.
        if let Some(i) = internet {
            i.shut_down().await;
        }
        served
    })
}
