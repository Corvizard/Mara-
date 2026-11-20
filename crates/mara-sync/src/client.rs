//! Blocking HTTP client for mara-server (plan 0005). Runs on the sync thread.

use serde::Deserialize;

use crate::keys::{self, AuthKey};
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
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unauthorized => f.write_str("wrong username or password"),
            Error::Network(e) => write!(f, "can't reach the server: {e}"),
            Error::Protocol(e) => write!(f, "unexpected server reply: {e}"),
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

/// Fetch the user's salt and derive the login key. Slow on purpose (Argon2id).
pub fn derive_login(base: &str, user: &str, password: &str) -> Result<AuthKey, Error> {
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
    keys::derive_auth(password, &salt).map_err(Error::Protocol)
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

    pub fn get_blob(&mut self, hash: &str) -> Result<Vec<u8>, Error> {
        let resp = self.authed(|a, base, auth| {
            a.get(format!("{base}/v1/blobs/{hash}"))
                .header("Authorization", auth)
                .call()
        })?;
        bytes(resp)
    }
}
