//! Blocking HTTP client for mara-server (plan 0005). Runs on the sync thread.

use serde::Deserialize;

use crate::codec::Codec;
use crate::keys::{self, AuthKey, MasterKey};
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
        ureq::Error::StatusCode(code) => Error::Protocol(format!("HTTP {code}")),
        other => Error::Network(other.to_string()),
    }
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct RemoteNote {
    pub id: String,
    pub count: usize,
    pub deleted: bool,
}

/// One server account. Holds the derived login key (never the password) so it can log
/// in again when a session ends (for example, after a server restart).
pub struct Client {
    agent: ureq::Agent,
    base: String,
    user: String,
    auth: AuthKey,
    token: Option<String>,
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
    let derived = derive_keys(base, user, password)?;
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
        }
    }

    /// The login key this client uses (to save it, so the device can log in again).
    pub fn auth_key(&self) -> &AuthKey {
        &self.auth
    }

    pub fn login(&mut self) -> Result<(), Error> {
        #[derive(Deserialize)]
        struct Token {
            token: String,
        }
        let body = serde_json::json!({ "user": self.user, "auth": keys::to_hex(&self.auth.0) });
        let resp = self
            .agent
            .post(format!("{}/v1/login", self.base))
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(http_err)?;
        let t: Token = json(resp)?;
        self.token = Some(t.token);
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

    /// Records after index `after` (the server may return fewer than exist; ask again).
    pub fn pull(&mut self, note: &str, after: usize) -> Result<Vec<Vec<u8>>, Error> {
        let resp = self.authed(|a, base, auth| {
            a.get(format!("{base}/v1/notes/{note}/records?after={after}"))
                .header("Authorization", auth)
                .call()
        })?;
        proto::decode_frames(&bytes(resp)?).map_err(Error::Protocol)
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
