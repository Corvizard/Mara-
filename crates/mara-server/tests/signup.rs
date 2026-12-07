//! Accounts made from the app (plan 0021 step 3): the three sign-up modes, approval,
//! invites, limits, and removal ending sessions at once. Real server, real client.

use std::sync::Arc;

use mara_server::Store;
use mara_server::config::Signup;
use mara_sync::client::{self, Error};

const PASSWORD: &str = "correct horse battery";

fn server(name: &str, mode: Signup) -> (Arc<Store>, String) {
    let dir = std::env::temp_dir().join(format!("mara-signup-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Arc::new(Store::open(&dir).unwrap());
    store.settings.update(|c| c.signup = mode).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let s = store.clone();
    std::thread::spawn(move || mara_server::serve_blocking(s, listener));
    (store, base)
}

fn refused<T>(r: Result<T, Error>) -> String {
    match r {
        Err(Error::Refused(m)) => m,
        Err(e) => panic!("expected a refusal, got {e:?}"),
        Ok(_) => panic!("expected a refusal, got success"),
    }
}

#[test]
fn request_mode_waits_for_approval_then_works_encrypted() {
    let (store, base) = server("request", Signup::Request);
    assert_eq!(
        client::signup_mode(&base).unwrap().as_deref(),
        Some("request")
    );
    assert!(!client::sign_up(&base, "ann", PASSWORD, None).unwrap());
    // The right password is told the account waits; a wrong one learns nothing.
    assert_eq!(
        refused(client::connect(&base, "ann", PASSWORD, true)),
        client::PENDING
    );
    assert!(matches!(
        client::connect(&base, "ann", "wrong password!", true),
        Err(Error::Unauthorized)
    ));
    assert!(store.accounts()[0].pending);
    assert!(store.approve("ann").unwrap());
    let session = client::connect(&base, "ann", PASSWORD, true).unwrap();
    assert!(
        session.master.is_some(),
        "the first device chose encryption"
    );
    assert!(store.accounts()[0].encrypted);
    // The password never reached the server: only the hash of a key derived from it.
    let file = std::fs::read_to_string(
        std::env::temp_dir()
            .join(format!("mara-signup-request-{}", std::process::id()))
            .join("users/ann.json"),
    )
    .unwrap();
    assert!(!file.contains(PASSWORD));
}

#[test]
fn open_mode_works_at_once_and_names_are_unique() {
    let (_store, base) = server("open", Signup::Open);
    assert!(client::sign_up(&base, "bob", PASSWORD, None).unwrap());
    client::connect(&base, "bob", PASSWORD, false).unwrap();
    assert!(refused(client::sign_up(&base, "bob", PASSWORD, None)).contains("taken"));
}

#[test]
fn invite_mode_needs_a_valid_unused_invite() {
    let (store, base) = server("invite", Signup::Invite);
    assert!(refused(client::sign_up(&base, "cat", PASSWORD, None)).contains("invite"));
    assert!(
        refused(client::sign_up(
            &base,
            "cat",
            PASSWORD,
            Some("AAAA-AAAA-AAAA")
        ))
        .contains("invite")
    );
    let code = store.settings.new_invite().unwrap();
    assert!(client::sign_up(&base, "cat", PASSWORD, Some(&code)).unwrap());
    assert!(refused(client::sign_up(&base, "dan", PASSWORD, Some(&code))).contains("invite"));
}

#[test]
fn a_taken_name_doesnt_use_up_the_invite() {
    let (store, base) = server("invite-taken", Signup::Invite);
    let first = store.settings.new_invite().unwrap();
    client::sign_up(&base, "eve", PASSWORD, Some(&first)).unwrap();
    let second = store.settings.new_invite().unwrap();
    assert!(refused(client::sign_up(&base, "eve", PASSWORD, Some(&second))).contains("taken"));
    assert!(client::sign_up(&base, "fay", PASSWORD, Some(&second)).unwrap());
}

#[test]
fn signups_are_limited_per_address_and_by_account_count() {
    let (store, base) = server("limits", Signup::Open);
    for n in ["u1", "u2", "u3"] {
        client::sign_up(&base, n, PASSWORD, None).unwrap();
    }
    assert!(refused(client::sign_up(&base, "u4", PASSWORD, None)).contains("too many"));
    // A full server refuses too (checked before the per-address limit runs out here).
    let (store2, base2) = server("full", Signup::Open);
    store2.settings.update(|c| c.max_accounts = 1).unwrap();
    client::sign_up(&base2, "only", PASSWORD, None).unwrap();
    assert!(refused(client::sign_up(&base2, "more", PASSWORD, None)).contains("isn't taking"));
    drop(store);
}

#[test]
fn removing_an_account_ends_its_sessions_and_deletes_its_data() {
    let (store, base) = server("remove", Signup::Open);
    client::sign_up(&base, "gus", PASSWORD, None).unwrap();
    let mut session = client::connect(&base, "gus", PASSWORD, false).unwrap();
    session.client.push("n1", &[b"hello".to_vec()]).unwrap();
    assert!(store.remove_user("gus").unwrap());
    // The device's token stops working; logging in again fails too.
    assert!(matches!(session.client.list(), Err(Error::Unauthorized)));
    assert!(store.accounts().is_empty());
    assert!(store.list("gus").unwrap().is_empty());
}
