//! Self-hostable Mara sync server (plan 0005). Stores records and blobs it never reads;
//! devices merge them (Yjs). Run with `mara-server serve`; see `docs/SELF_HOSTING.md`.

pub mod store;

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use mara_sync::{keys, proto};
use serde::{Deserialize, Serialize};
pub use store::Store;

type Shared = State<Arc<Store>>;

/// Largest request body (a big image plus framing).
const MAX_BODY: usize = 80 << 20;
/// Pull responses are cut around this size; clients ask again for the rest.
const PULL_BYTES: usize = 8 << 20;

pub fn app(store: Arc<Store>) -> Router {
    Router::new()
        .route(
            "/v1/health",
            get(|| async { concat!("mara-server ", env!("CARGO_PKG_VERSION")) }),
        )
        .route("/v1/salt/{user}", get(salt))
        .route("/v1/login", post(login))
        .route("/v1/notes", get(list_notes))
        .route("/v1/notes/{id}", axum::routing::delete(delete_note))
        .route("/v1/notes/{id}/records", get(pull).post(push))
        .route(
            "/v1/blobs/{hash}",
            get(get_blob).put(put_blob).head(head_blob),
        )
        .route("/v1/key", get(get_key).put(put_key))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(store)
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
}

#[derive(Serialize)]
struct LoginReply {
    token: String,
}

async fn login(State(store): Shared, Json(req): Json<LoginRequest>) -> Response {
    let auth = keys::from_hex(&req.auth).unwrap_or_default();
    match store.login(&req.user, &auth) {
        Some(token) => Json(LoginReply { token }).into_response(),
        None => status(StatusCode::UNAUTHORIZED, "wrong username or password"),
    }
}

#[derive(Serialize)]
struct NoteEntry {
    id: String,
    count: usize,
    deleted: bool,
}

async fn list_notes(State(store): Shared, headers: HeaderMap) -> Response {
    let Some(user) = user(&store, &headers) else {
        return unauthorized();
    };
    match store.list(&user) {
        Ok(notes) => Json(
            notes
                .into_iter()
                .map(|n| NoteEntry {
                    id: n.id,
                    count: n.count,
                    deleted: n.deleted,
                })
                .collect::<Vec<_>>(),
        )
        .into_response(),
        Err(e) => status(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

#[derive(Deserialize)]
struct After {
    #[serde(default)]
    after: usize,
}

async fn pull(
    State(store): Shared,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<After>,
) -> Response {
    let Some(user) = user(&store, &headers) else {
        return unauthorized();
    };
    match store.pull(&user, &id, q.after, PULL_BYTES) {
        Ok(records) => {
            let body = proto::encode_frames(records.iter().map(Vec::as_slice));
            ([(header::CONTENT_TYPE, "application/octet-stream")], body).into_response()
        }
        Err(e) => status(StatusCode::BAD_REQUEST, &e.to_string()),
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
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let Some(user) = user(&store, &headers) else {
        return unauthorized();
    };
    let records = match proto::decode_frames(&body) {
        Ok(r) => r,
        Err(e) => return status(StatusCode::BAD_REQUEST, &e),
    };
    match store.push(&user, &id, &records) {
        Ok((count, accepted)) => Json(PushReply { count, accepted }).into_response(),
        Err(e) => status(StatusCode::BAD_REQUEST, &e.to_string()),
    }
}

async fn delete_note(State(store): Shared, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let Some(user) = user(&store, &headers) else {
        return unauthorized();
    };
    match store.delete(&user, &id) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => status(StatusCode::BAD_REQUEST, &e.to_string()),
    }
}

async fn head_blob(State(store): Shared, headers: HeaderMap, Path(hash): Path<String>) -> Response {
    match user(&store, &headers) {
        Some(u) if store.has_blob(&u, &hash) => StatusCode::OK.into_response(),
        Some(_) => StatusCode::NOT_FOUND.into_response(),
        None => unauthorized(),
    }
}

async fn get_blob(State(store): Shared, headers: HeaderMap, Path(hash): Path<String>) -> Response {
    let Some(user) = user(&store, &headers) else {
        return unauthorized();
    };
    match store.get_blob(&user, &hash) {
        Some(data) => ([(header::CONTENT_TYPE, "application/octet-stream")], data).into_response(),
        None => status(StatusCode::NOT_FOUND, "no such blob"),
    }
}

async fn put_blob(
    State(store): Shared,
    headers: HeaderMap,
    Path(hash): Path<String>,
    body: Bytes,
) -> Response {
    let Some(user) = user(&store, &headers) else {
        return unauthorized();
    };
    match store.put_blob(&user, &hash, &body) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => status(StatusCode::BAD_REQUEST, &e),
    }
}

async fn get_key(State(store): Shared, headers: HeaderMap) -> Response {
    let Some(user) = user(&store, &headers) else {
        return unauthorized();
    };
    match store.get_key(&user) {
        Some(k) => ([(header::CONTENT_TYPE, "application/octet-stream")], k).into_response(),
        None => status(StatusCode::NOT_FOUND, "account is not encrypted"),
    }
}

async fn put_key(State(store): Shared, headers: HeaderMap, body: Bytes) -> Response {
    let Some(user) = user(&store, &headers) else {
        return unauthorized();
    };
    match store.set_key(&user, &body) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(store::KeyRefused::AlreadySet) => {
            status(StatusCode::CONFLICT, "account is already encrypted")
        }
        Err(store::KeyRefused::HasNotes) => status(
            StatusCode::CONFLICT,
            "account already has unencrypted notes",
        ),
        Err(store::KeyRefused::Io(e)) => status(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

/// Serve on an already-bound listener until the process ends (used by `main` and tests).
pub fn serve_blocking(store: Arc<Store>, listener: std::net::TcpListener) -> std::io::Result<()> {
    listener.set_nonblocking(true)?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_io()
        .build()?;
    rt.block_on(async move {
        let listener = tokio::net::TcpListener::from_std(listener)?;
        axum::serve(listener, app(store)).await
    })
}
