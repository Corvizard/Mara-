//! Blocking HTTP client for mara-server (plan 0005). Runs on the sync thread.

use serde::{Deserialize, Serialize};

use crate::codec::Codec;
use crate::keys::{self, AuthKey, MasterKey, RecoveryCode};
use crate::proto;

/// Largest response body read (a big image plus framing).
const MAX_BODY: u64 = 80 << 20;

#[derive(Debug)]
pub enum Error {
    /// Wrong username/password, or the session expired and re-login failed.
    Unauthorized,
    /// Server unreachable, timed out, TLS failure, ...
    Network(String),
    /// The server answered something unexpected.
    Protocol(String),
    /// The request makes no sense for this account (message for the user).
    Refused(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unauthorized => f.write_str("wrong username or password"),
            Error::Network(e) => write!(f, "can't reach the server: {e}"),
            Error::Protocol(e) => write!(f, "unexpected server reply: {e}"),
            Error::Refused(e) => f.write_str(e),
        }
    }
}

fn http_err(e: ureq::Error) -> Error {
    match e {
        ureq::Error::StatusCode(401) => Error::Unauthorized,
        // Only a login with the right password to an account that isn't active yet gets
        // these (plan 0021).
        ureq::Error::StatusCode(403) => Error::Refused(PENDING.into()),
        ureq::Error::StatusCode(412) => Error::Refused(UNVERIFIED.into()),
        // Server limits (plan 0021): say what happened instead of a bare status.
        ureq::Error::StatusCode(429) => {
            Error::Refused("too many attempts; wait a minute and try again".into())
        }
        ureq::Error::StatusCode(503) => Error::Network("the server is busy".into()),
        ureq::Error::StatusCode(507) => Error::Refused(
            "the server's storage limit is reached: free up space (delete notes or images) \
             or ask the server's owner"
                .into(),
        ),
        ureq::Error::StatusCode(code) => Error::Protocol(format!("HTTP {code}")),
        other => Error::Network(explain_network(other.to_string())),
    }
}

/// Plain words for network failures whose library text means nothing to a user.
fn explain_network(text: String) -> String {
    // rustls got bytes that aren't TLS: something other than the server answered, typically
    // a router or ISP security filter blocking the name, a proxy or a captive portal.
    if text.contains("InvalidContentType") || text.contains("corrupt message") {
        return "something on your network answered instead of the server (a router or ISP \
                security filter, a proxy or a Wi-Fi login page). Try another network, or \
                allow this address in your router's security settings"
            .into();
    }
    text
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RemoteNote {
    pub id: String,
    pub count: usize,
    /// Number of the oldest record the server still keeps (older ones were compacted).
    #[serde(default)]
    pub first: usize,
    pub deleted: bool,
}

pub use crate::keys::MIN_PASSWORD;

fn check_password(p: &str) -> Result<(), Error> {
    if p.chars().count() < MIN_PASSWORD {
        return Err(Error::Refused(format!(
            "use a password of at least {MIN_PASSWORD} characters"
        )));
    }
    Ok(())
}

/// What an account that isn't active yet sees when it connects (plan 0021).
pub const PENDING: &str = "your account is waiting for the server owner's approval";
pub const UNVERIFIED: &str = "enter the code we emailed you to finish creating your account";

/// How a server takes new accounts (`GET /v1/signup`).
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq, Eq)]
pub struct SignupMode {
    /// "open", "request" or "invite".
    pub mode: String,
    /// Sign-up needs an email address.
    #[serde(default)]
    pub email: bool,
}

/// How a server takes sign-ups; None when it's too old to take them from the app.
pub fn signup_mode(base: &str) -> Result<Option<SignupMode>, Error> {
    match agent()
        .get(format!("{}/v1/signup", base.trim_end_matches('/')))
        .call()
    {
        Ok(r) => Ok(Some(json(r)?)),
        Err(ureq::Error::StatusCode(404 | 405)) => Ok(None),
        Err(e) => Err(http_err(e)),
    }
}

/// Where a new account stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signed {
    /// It works: connect.
    Active,
    /// It waits for the server owner's approval.
    Pending,
    /// A code was emailed: [`verify_email`] next.
    Verify,
}

#[derive(Deserialize)]
struct SignupReply {
    active: bool,
    #[serde(default)]
    verify: bool,
}

impl SignupReply {
    fn signed(&self) -> Signed {
        match (self.verify, self.active) {
            (true, _) => Signed::Verify,
            (false, true) => Signed::Active,
            (false, false) => Signed::Pending,
        }
    }
}

/// POST `body` to `path`; on refusal, the server's explanation (it writes them for people).
fn post_explained(
    base: &str,
    path: &str,
    body: &serde_json::Value,
) -> Result<Option<Vec<u8>>, Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut resp = agent
        .post(format!("{}{path}", base.trim_end_matches('/')))
        .header("Content-Type", "application/json")
        .send(body.to_string())
        .map_err(|e| Error::Network(e.to_string()))?;
    let code = resp.status().as_u16();
    let text = resp
        .body_mut()
        .with_config()
        .limit(64 << 10)
        .read_to_vec()
        .unwrap_or_default();
    match code {
        200 => Ok(Some(text)),
        204 => Ok(None),
        401 => Err(Error::Unauthorized),
        404 | 405 => Err(Error::Refused(
            "this server can't create accounts from the app".into(),
        )),
        400 | 403 | 409 | 410 | 429 | 502 | 503 if !text.is_empty() => Err(Error::Refused(
            // Shown to the user: keep it short and plain.
            String::from_utf8_lossy(&text).chars().take(300).collect(),
        )),
        _ => Err(Error::Protocol(format!("HTTP {code}"))),
    }
}

/// Create an account on the server (plan 0021): only a fresh salt and the login key
/// derived from the password are sent, never the password. Connect once it's
/// [`Signed::Active`]; connecting also settles whether the account is encrypted.
pub fn sign_up(
    base: &str,
    user: &str,
    password: &str,
    invite: Option<&str>,
    email: Option<&str>,
) -> Result<Signed, Error> {
    sign_up_keeping_keys(base, user, password, invite, email).map(|(signed, _)| signed)
}

/// [`sign_up`], also returning the keys derived from the password, so a device can finish
/// connecting later ([`connect_with`]) without keeping the password (plan 0024).
pub fn sign_up_keeping_keys(
    base: &str,
    user: &str,
    password: &str,
    invite: Option<&str>,
    email: Option<&str>,
) -> Result<(Signed, keys::Derived), Error> {
    check_password(password)?;
    let salt = keys::new_salt().map_err(Error::Protocol)?;
    let derived = keys::derive(password, &salt).map_err(Error::Protocol)?;
    let body = serde_json::json!({
        "user": user,
        "salt": keys::to_hex(&salt),
        "auth": keys::to_hex(&derived.auth.0),
        "invite": invite,
        "email": email,
    });
    let reply = post_explained(base, "/v1/signup", &body)?.unwrap_or_default();
    let r: SignupReply =
        serde_json::from_slice(&reply).map_err(|e| Error::Protocol(e.to_string()))?;
    Ok((r.signed(), derived))
}

/// Finish a sign-up with the emailed code. Returns [`Signed::Active`] or, on servers that
/// approve accounts, [`Signed::Pending`].
pub fn verify_email(base: &str, user: &str, password: &str, code: &str) -> Result<Signed, Error> {
    let auth = derive_keys(base, user, password)?.auth;
    let body = serde_json::json!({ "user": user, "auth": keys::to_hex(&auth.0), "code": code });
    let reply = post_explained(base, "/v1/signup/verify", &body)?.unwrap_or_default();
    let r: SignupReply =
        serde_json::from_slice(&reply).map_err(|e| Error::Protocol(e.to_string()))?;
    Ok(r.signed())
}

/// Ask for a new emailed code.
pub fn new_code(base: &str, user: &str, password: &str) -> Result<(), Error> {
    let auth = derive_keys(base, user, password)?.auth;
    let body = serde_json::json!({ "user": user, "auth": keys::to_hex(&auth.0) });
    post_explained(base, "/v1/signup/code", &body)?;
    Ok(())
}

/// Send a new password's salt, login key and (encrypted accounts) the master key wrapped
/// for it, with `proof` (`old_auth` or `recovery_auth`). Returns the new login key.
fn set_password(
    base: &str,
    user: &str,
    proof: (&str, &AuthKey),
    new_password: &str,
    master: Option<&MasterKey>,
) -> Result<AuthKey, Error> {
    check_password(new_password)?;
    let salt = keys::new_salt().map_err(Error::Protocol)?;
    let new = keys::derive(new_password, &salt).map_err(Error::Protocol)?;
    let key = master
        .map(|m| m.wrap(&new.kek).map(|w| keys::to_hex(&w)))
        .transpose()
        .map_err(Error::Protocol)?;
    let mut body = serde_json::json!({
        "user": user,
        "salt": keys::to_hex(&salt),
        "auth": keys::to_hex(&new.auth.0),
        "key": key,
    });
    body[proof.0] = keys::to_hex(&proof.1.0).into();
    match agent()
        .post(format!("{}/v1/password", base.trim_end_matches('/')))
        .header("Content-Type", "application/json")
        .send(body.to_string())
    {
        Ok(_) => Ok(new.auth),
        Err(ureq::Error::StatusCode(409)) => Err(Error::Refused(
            "this device and the server disagree on whether the account is encrypted; \
             connect again"
                .into(),
        )),
        Err(e) => Err(http_err(e)),
    }
}

/// Change the account's password (plan 0008). Encrypted accounts re-wrap their master key
/// for the new password; no note is re-encrypted. Other devices must then log in again.
/// Returns the new login key, for this device to save.
pub fn change_password(
    base: &str,
    user: &str,
    old_password: &str,
    new_password: &str,
    master: Option<&MasterKey>,
) -> Result<AuthKey, Error> {
    check_password(new_password)?;
    let old = derive_keys(base, user, old_password)?;
    set_password(base, user, ("old_auth", &old.auth), new_password, master)
}

/// Forgot the password: use the recovery code to set a new one, then log in with it.
pub fn recover(
    base: &str,
    user: &str,
    code: &RecoveryCode,
    new_password: &str,
) -> Result<Session, Error> {
    check_password(new_password)?;
    let rk = keys::recovery_keys(code);
    let body = serde_json::json!({ "user": user, "auth": keys::to_hex(&rk.auth.0) });
    let wrapped = bytes(
        agent()
            .post(format!("{}/v1/recovery/key", base.trim_end_matches('/')))
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(|e| match http_err(e) {
                Error::Unauthorized => Error::Refused("wrong username or recovery code".into()),
                e => e,
            })?,
    )?;
    let master = MasterKey::unwrap(&rk.kek, &wrapped).map_err(Error::Refused)?;
    set_password(
        base,
        user,
        ("recovery_auth", &rk.auth),
        new_password,
        Some(&master),
    )?;
    connect(base, user, new_password, true)
}

/// One server account. Holds the derived login key (never the password) so it can log
/// in again when a session ends (for example, after a server restart).
pub struct Client {
    agent: ureq::Agent,
    base: String,
    user: String,
    auth: AuthKey,
    token: Option<String>,
    /// The secret the server gave this device at its last login (plan 0027): sent with the
    /// next one, so someone guessing at the account can't hold this device up.
    device: Option<String>,
}

/// Just the login key.
pub fn derive_login(base: &str, user: &str, password: &str) -> Result<AuthKey, Error> {
    Ok(derive_keys(base, user, password)?.auth)
}

/// A logged-in account and how its notes look on the server.
pub struct Session {
    pub client: Client,
    /// Present for encrypted accounts.
    pub master: Option<MasterKey>,
}

impl Session {
    pub fn codec(&self) -> Codec {
        self.master.as_ref().map_or(Codec::Plain, Codec::encrypted)
    }
}

/// Log in and settle the account's mode (plan 0006). The account decides: one that's
/// already encrypted is used encrypted whatever `want_encryption` says. Only the first
/// device on an empty account chooses. Asking for encryption on an account that already
/// holds unencrypted notes is refused, never silently ignored (ADR 0006).
pub fn connect(
    base: &str,
    user: &str,
    password: &str,
    want_encryption: bool,
) -> Result<Session, Error> {
    connect_with(
        base,
        user,
        derive_keys(base, user, password)?,
        want_encryption,
    )
}

/// [`connect`] with keys already derived from the password (a sign-up waiting for
/// approval keeps them, plan 0024).
pub fn connect_with(
    base: &str,
    user: &str,
    derived: keys::Derived,
    want_encryption: bool,
) -> Result<Session, Error> {
    let mut client = Client::new(base, user, derived.auth);
    client.login()?;
    let unwrap = |w: &[u8]| MasterKey::unwrap(&derived.kek, w).map_err(Error::Refused);
    let master = match client.get_key()? {
        Some(wrapped) => Some(unwrap(&wrapped)?),
        None if want_encryption => {
            if !client.list()?.is_empty() {
                return Err(Error::Refused(
                    "This account already holds unencrypted notes, so it can't be encrypted. \
                     Turn off \"Encrypt\" to use it as it is, or use a new account."
                        .into(),
                ));
            }
            let mk = MasterKey::generate().map_err(Error::Protocol)?;
            match client.put_key(&mk.wrap(&derived.kek).map_err(Error::Protocol)?) {
                Ok(()) => Some(mk),
                // Another device encrypted it a moment ago, or notes just arrived.
                Err(Error::Protocol(e)) if e == "HTTP 409" => match client.get_key()? {
                    Some(w) => Some(unwrap(&w)?),
                    None => {
                        return Err(Error::Refused(
                            "This account just received unencrypted notes.".into(),
                        ));
                    }
                },
                Err(e) => return Err(e),
            }
        }
        None => None,
    };
    Ok(Session { client, master })
}

/// Fetch the user's salt and derive both password keys. Slow on purpose (Argon2id).
pub fn derive_keys(base: &str, user: &str, password: &str) -> Result<keys::Derived, Error> {
    #[derive(Deserialize)]
    struct Salt {
        salt: String,
    }
    let agent = agent();
    let salt: Salt = json(
        agent
            .get(format!("{}/v1/salt/{user}", base.trim_end_matches('/')))
            .call()
            .map_err(http_err)?,
    )?;
    let salt = keys::from_hex(&salt.salt).ok_or_else(|| Error::Protocol("bad salt".into()))?;
    keys::derive(password, &salt).map_err(Error::Protocol)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .build()
        .into()
}

fn json<T: for<'de> Deserialize<'de>>(
    mut resp: ureq::http::Response<ureq::Body>,
) -> Result<T, Error> {
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|e| Error::Network(e.to_string()))?;
    serde_json::from_slice(&bytes).map_err(|e| Error::Protocol(e.to_string()))
}

fn bytes(mut resp: ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, Error> {
    resp.body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|e| Error::Network(e.to_string()))
}

impl Client {
    pub fn new(base: &str, user: &str, auth: AuthKey) -> Self {
        Self {
            agent: agent(),
            base: base.trim_end_matches('/').to_owned(),
            user: user.to_owned(),
            auth,
            token: None,
            device: None,
        }
    }

    /// Use a device secret saved from an earlier login.
    pub fn with_device(mut self, device: Option<String>) -> Self {
        self.device = device;
        self
    }

    /// The device secret to save for the next login (changes only when the server gives a
    /// new one).
    pub fn device(&self) -> Option<&str> {
        self.device.as_deref()
    }

    /// The login key this client uses (to save it, so the device can log in again).
    pub fn auth_key(&self) -> &AuthKey {
        &self.auth
    }

    pub fn login(&mut self) -> Result<(), Error> {
        #[derive(Deserialize)]
        struct Token {
            token: String,
            /// Servers before plan 0027 don't send one.
            #[serde(default)]
            device: Option<String>,
        }
        let body = serde_json::json!({
            "user": self.user,
            "auth": keys::to_hex(&self.auth.0),
            "device": self.device,
        });
        let resp = self
            .agent
            .post(format!("{}/v1/login", self.base))
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(http_err)?;
        let t: Token = json(resp)?;
        self.token = Some(t.token);
        if t.device.is_some() {
            self.device = t.device;
        }
        Ok(())
    }

    /// Run a request with the session token, logging in (again) once if needed.
    fn authed<T>(
        &mut self,
        f: impl Fn(&ureq::Agent, &str, &str) -> Result<T, ureq::Error>,
    ) -> Result<T, Error> {
        if self.token.is_none() {
            self.login()?;
        }
        let auth = format!("Bearer {}", self.token.as_deref().unwrap_or_default());
        match f(&self.agent, &self.base, &auth) {
            Err(ureq::Error::StatusCode(401)) => {
                self.login()?;
                let auth = format!("Bearer {}", self.token.as_deref().unwrap_or_default());
                f(&self.agent, &self.base, &auth).map_err(http_err)
            }
            other => other.map_err(http_err),
        }
    }

    pub fn list(&mut self) -> Result<Vec<RemoteNote>, Error> {
        let resp = self.authed(|a, base, auth| {
            a.get(format!("{base}/v1/notes"))
                .header("Authorization", auth)
                .call()
        })?;
        json(resp)
    }

    /// Records numbered `after` and up (the server may return fewer than exist; ask
    /// again), with the number of the first one returned: past `after` when the server
    /// compacted those records into a snapshot.
    pub fn pull(&mut self, note: &str, after: usize) -> Result<(usize, Vec<Vec<u8>>), Error> {
        let resp = self.authed(|a, base, auth| {
            a.get(format!("{base}/v1/notes/{note}/records?after={after}"))
                .header("Authorization", auth)
                .call()
        })?;
        let first = resp
            .headers()
            .get("x-mara-first")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .unwrap_or(after);
        if first < after {
            return Err(Error::Protocol(
                "records came back from before the ones asked for".into(),
            ));
        }
        Ok((
            first,
            proto::decode_frames(&bytes(resp)?).map_err(Error::Protocol)?,
        ))
    }

    /// Replace the note's records before `upto` with `record` (a full-state snapshot).
    /// False when another device changed the log first; nothing is lost then.
    pub fn snapshot(&mut self, note: &str, upto: usize, record: &[u8]) -> Result<bool, Error> {
        match self.authed(|a, base, auth| {
            a.put(format!("{base}/v1/notes/{note}/snapshot?upto={upto}"))
                .header("Authorization", auth)
                .header("Content-Type", "application/octet-stream")
                .send(record)
        }) {
            Ok(_) => Ok(true),
            Err(Error::Protocol(e)) if e == "HTTP 409" => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Make a new recovery code for this encrypted account (replacing any earlier one).
    /// Show it to the user once; the server keeps only what can't reveal it.
    pub fn new_recovery_code(&mut self, master: &MasterKey) -> Result<RecoveryCode, Error> {
        let code = RecoveryCode::generate().map_err(Error::Protocol)?;
        let rk = keys::recovery_keys(&code);
        let body = serde_json::json!({
            "auth": keys::to_hex(&rk.auth.0),
            "key": keys::to_hex(&master.wrap(&rk.kek).map_err(Error::Protocol)?),
        })
        .to_string();
        self.authed(|a, base, auth| {
            a.put(format!("{base}/v1/recovery"))
                .header("Authorization", auth)
                .header("Content-Type", "application/json")
                .send(&body)
        })?;
        Ok(code)
    }

    /// Send records; returns (the note's record count afterwards, how many were new).
    pub fn push(&mut self, note: &str, records: &[Vec<u8>]) -> Result<(usize, usize), Error> {
        #[derive(Deserialize)]
        struct Count {
            count: usize,
            accepted: usize,
        }
        let body = proto::encode_frames(records.iter().map(Vec::as_slice));
        let resp = self.authed(|a, base, auth| {
            a.post(format!("{base}/v1/notes/{note}/records"))
                .header("Authorization", auth)
                .header("Content-Type", "application/octet-stream")
                .send(&body[..])
        })?;
        let c: Count = json(resp)?;
        Ok((c.count, c.accepted))
    }

    pub fn delete(&mut self, note: &str) -> Result<(), Error> {
        self.authed(|a, base, auth| {
            a.delete(format!("{base}/v1/notes/{note}"))
                .header("Authorization", auth)
                .call()
        })?;
        Ok(())
    }

    /// Tell the server which images this account's notes use (plan 0021): it deletes
    /// images no device has named for 30 days. Returns the named images it lacks, or None
    /// when the server is too old to collect images.
    pub fn blobs_in_use(&mut self, hashes: &[String]) -> Result<Option<Vec<String>>, Error> {
        #[derive(Deserialize)]
        struct Reply {
            missing: Vec<String>,
        }
        let body = serde_json::json!({ "blobs": hashes }).to_string();
        match self.authed(|a, base, auth| {
            a.post(format!("{base}/v1/blobs-in-use"))
                .header("Authorization", auth)
                .header("Content-Type", "application/json")
                .send(&body)
        }) {
            Ok(resp) => Ok(Some(json::<Reply>(resp)?.missing)),
            Err(Error::Protocol(e)) if e == "HTTP 404" => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn has_blob(&mut self, hash: &str) -> Result<bool, Error> {
        match self.authed(|a, base, auth| {
            a.head(format!("{base}/v1/blobs/{hash}"))
                .header("Authorization", auth)
                .call()
        }) {
            Ok(_) => Ok(true),
            Err(Error::Protocol(e)) if e == "HTTP 404" => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub fn put_blob(&mut self, hash: &str, data: &[u8]) -> Result<(), Error> {
        self.authed(|a, base, auth| {
            a.put(format!("{base}/v1/blobs/{hash}"))
                .header("Authorization", auth)
                .header("Content-Type", "application/octet-stream")
                .send(data)
        })?;
        Ok(())
    }

    /// The account's wrapped master key, if it's encrypted.
    pub fn get_key(&mut self) -> Result<Option<Vec<u8>>, Error> {
        match self.authed(|a, base, auth| {
            a.get(format!("{base}/v1/key"))
                .header("Authorization", auth)
                .call()
        }) {
            Ok(resp) => Ok(Some(bytes(resp)?)),
            Err(Error::Protocol(e)) if e == "HTTP 404" => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn put_key(&mut self, wrapped: &[u8]) -> Result<(), Error> {
        self.authed(|a, base, auth| {
            a.put(format!("{base}/v1/key"))
                .header("Authorization", auth)
                .header("Content-Type", "application/octet-stream")
                .send(wrapped)
        })?;
        Ok(())
    }

    pub fn get_blob(&mut self, hash: &str) -> Result<Vec<u8>, Error> {
        let resp = self.authed(|a, base, auth| {
            a.get(format!("{base}/v1/blobs/{hash}"))
                .header("Authorization", auth)
                .call()
        })?;
        bytes(resp)
    }
}

#[cfg(test)]
mod tests {
    use super::explain_network;

    #[test]
    fn a_filtered_network_is_explained_in_plain_words() {
        let tls = "io: received corrupt message of type InvalidContentType".to_string();
        assert!(explain_network(tls).contains("router or ISP security filter"));
        let other = "Connection refused".to_string();
        assert_eq!(explain_network(other.clone()), other);
    }
}
