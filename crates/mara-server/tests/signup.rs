//! Accounts made from the app (plan 0021 step 3): the three sign-up modes, approval,
//! invites, limits, and removal ending sessions at once. Real server, real client.

use std::sync::Arc;

use mara_server::Store;
use mara_server::config::Signup;
use mara_server::email::Outbox;
use mara_sync::client::{self, Error, Signed};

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
        client::signup_mode(&base)
            .unwrap()
            .map(|m| m.mode)
            .as_deref(),
        Some("request")
    );
    assert_eq!(
        client::sign_up(&base, "ann", PASSWORD, None, None).unwrap(),
        Signed::Pending
    );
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

/// A device that signed up keeps only the keys, not the password, and finishes later
/// (plan 0024): refused while waiting, connected once approved, and told when declined.
#[test]
fn a_waiting_sign_up_finishes_from_kept_keys() {
    let (store, base) = server("kept", Signup::Request);
    let (signed, keys) = client::sign_up_keeping_keys(&base, "ann", PASSWORD, None, None).unwrap();
    assert_eq!(signed, Signed::Pending);
    let again = || mara_sync::keys::Derived {
        auth: keys.auth.clone(),
        kek: keys.kek,
    };
    assert_eq!(
        refused(client::connect_with(&base, "ann", again(), true)),
        client::PENDING
    );
    assert!(store.approve("ann").unwrap());
    let first = client::connect_with(&base, "ann", again(), true).unwrap();
    let master = first.master.expect("the first device chose encryption");
    // Another device with the password opens the same key.
    let second = client::connect(&base, "ann", PASSWORD, true).unwrap();
    assert!(second.master.unwrap() == master);

    // A declined request (the owner removes it): the kept keys no longer log in.
    let (_, bob) = client::sign_up_keeping_keys(&base, "bob", PASSWORD, None, None).unwrap();
    let bob_again = mara_sync::keys::Derived {
        auth: bob.auth.clone(),
        kek: bob.kek,
    };
    assert_eq!(
        refused(client::connect_with(&base, "bob", bob_again, true)),
        client::PENDING,
        "bob's keys log in while the request waits"
    );
    assert!(store.remove_user("bob").unwrap());
    assert!(matches!(
        client::connect_with(&base, "bob", bob, true),
        Err(Error::Unauthorized)
    ));
}

#[test]
fn open_mode_works_at_once_and_names_are_unique() {
    let (_store, base) = server("open", Signup::Open);
    assert_eq!(
        client::sign_up(&base, "bob", PASSWORD, None, None).unwrap(),
        Signed::Active
    );
    client::connect(&base, "bob", PASSWORD, false).unwrap();
    assert!(refused(client::sign_up(&base, "bob", PASSWORD, None, None)).contains("taken"));
}

#[test]
fn account_codes_create_the_named_account_once() {
    let (store, base) = server("invite", Signup::Invite);
    assert!(refused(client::sign_up(&base, "cat", PASSWORD, None, None)).contains("code"));
    assert!(
        refused(client::sign_up(
            &base,
            "cat",
            PASSWORD,
            Some("AAAA-AAAA-AAAA"),
            None
        ))
        .contains("code")
    );
    let code = store.new_account_code("cat").unwrap();
    // The code is for "cat" only: another name can't use it, and nobody can take the name
    // without it.
    assert!(refused(client::sign_up(&base, "dan", PASSWORD, Some(&code), None)).contains("code"));
    assert_eq!(
        client::sign_up(&base, "cat", PASSWORD, Some(&code), None).unwrap(),
        Signed::Active
    );
    client::connect(&base, "cat", PASSWORD, true).unwrap();
    assert!(refused(client::sign_up(&base, "cat", PASSWORD, Some(&code), None)).contains("taken"));
    assert!(
        store.new_account_code("cat").is_err(),
        "no code for an existing account"
    );
}

#[test]
fn codes_work_in_every_mode_and_reserve_their_name() {
    // Request mode: a code skips approval.
    let (store, base) = server("code-request", Signup::Request);
    let code = store.new_account_code("eve").unwrap();
    assert!(refused(client::sign_up(&base, "eve", PASSWORD, None, None)).contains("taken"));
    assert_eq!(
        client::sign_up(&base, "eve", PASSWORD, Some(&code), None).unwrap(),
        Signed::Active
    );
    // Email verification on: a code skips it (the host vouches for its owner).
    store
        .settings
        .update(|c| c.email_verification = true)
        .unwrap();
    let code = store.new_account_code("fay").unwrap();
    assert_eq!(
        client::sign_up(&base, "fay", PASSWORD, Some(&code), None).unwrap(),
        Signed::Active
    );
}

#[test]
fn signups_are_limited_per_address_and_by_account_count() {
    let (store, base) = server("limits", Signup::Open);
    for n in ["u1", "u2", "u3"] {
        client::sign_up(&base, n, PASSWORD, None, None).unwrap();
    }
    assert!(refused(client::sign_up(&base, "u4", PASSWORD, None, None)).contains("too many"));
    // A full server refuses too (checked before the per-address limit runs out here).
    let (store2, base2) = server("full", Signup::Open);
    store2.settings.update(|c| c.max_accounts = 1).unwrap();
    client::sign_up(&base2, "only", PASSWORD, None, None).unwrap();
    assert!(
        refused(client::sign_up(&base2, "more", PASSWORD, None, None)).contains("isn't taking")
    );
    // A code isn't used up by a sign-up the full server refuses: it works once there's room.
    let code = store2.new_account_code("later").unwrap();
    assert!(
        refused(client::sign_up(
            &base2,
            "later",
            PASSWORD,
            Some(&code),
            None
        ))
        .contains("isn't taking")
    );
    store2.settings.update(|c| c.max_accounts = 2).unwrap();
    assert_eq!(
        client::sign_up(&base2, "later", PASSWORD, Some(&code), None).unwrap(),
        Signed::Active
    );
    drop(store);
}

#[test]
fn removing_an_account_ends_its_sessions_and_deletes_its_data() {
    let (store, base) = server("remove", Signup::Open);
    client::sign_up(&base, "gus", PASSWORD, None, None).unwrap();
    let mut session = client::connect(&base, "gus", PASSWORD, false).unwrap();
    session.client.push("n1", &[b"hello".to_vec()]).unwrap();
    assert!(store.remove_user("gus").unwrap());
    // The device's token stops working; logging in again fails too.
    assert!(matches!(session.client.list(), Err(Error::Unauthorized)));
    assert!(store.accounts().is_empty());
    assert!(store.list("gus").unwrap().is_empty());
}

/// A server that verifies email addresses, sending into a test outbox.
fn email_server(name: &str, mode: Signup) -> (Arc<Store>, String, Arc<Outbox>) {
    let (store, base) = server(name, mode);
    store
        .settings
        .update(|c| c.email_verification = true)
        .unwrap();
    let outbox = Arc::new(Outbox::default());
    *store.mailer.lock().unwrap() = Some(outbox.clone());
    (store, base, outbox)
}

/// The 6-digit code in the last mail to `to`.
fn last_code(outbox: &Outbox, to: &str) -> String {
    let mails = outbox.0.lock().unwrap();
    let (_, body) = mails.iter().rev().find(|(t, _)| t == to).expect("a mail");
    body.split_whitespace()
        .find(|w| w.len() == 6 && w.bytes().all(|b| b.is_ascii_digit()))
        .unwrap()
        .to_owned()
}

#[test]
fn email_verification_gates_the_account_until_the_code_is_entered() {
    let (store, base, outbox) = email_server("email", Signup::Open);
    let mode = client::signup_mode(&base).unwrap().unwrap();
    assert!(mode.email);
    assert!(refused(client::sign_up(&base, "hal", PASSWORD, None, None)).contains("email"));
    assert!(refused(client::sign_up(&base, "hal", PASSWORD, None, Some("nope"))).contains("email"));
    assert_eq!(
        client::sign_up(&base, "hal", PASSWORD, None, Some("Hal@Example.com")).unwrap(),
        Signed::Verify
    );
    let code = last_code(&outbox, "hal@example.com");
    // The code isn't readable from the account file.
    let file = std::fs::read_to_string(
        std::env::temp_dir()
            .join(format!("mara-signup-email-{}", std::process::id()))
            .join("users/hal.json"),
    )
    .unwrap();
    assert!(!file.contains(&code));
    assert_eq!(
        refused(client::connect(&base, "hal", PASSWORD, false)),
        client::UNVERIFIED
    );
    // The code alone isn't enough: the password proves it's the owner.
    assert!(matches!(
        client::verify_email(&base, "hal", "wrong password!", &code),
        Err(Error::Unauthorized)
    ));
    let wrong = if code == "000000" { "111111" } else { "000000" };
    assert!(refused(client::verify_email(&base, "hal", PASSWORD, wrong)).contains("wrong code"));
    assert_eq!(
        client::verify_email(&base, "hal", PASSWORD, &code).unwrap(),
        Signed::Active
    );
    client::connect(&base, "hal", PASSWORD, false).unwrap();
    assert_eq!(
        store.accounts()[0].email.as_deref(),
        Some("hal@example.com")
    );
    // One account per address.
    assert!(
        refused(client::sign_up(
            &base,
            "ian",
            PASSWORD,
            None,
            Some("HAL@example.com")
        ))
        .contains("email")
    );
}

#[test]
fn verified_requests_still_wait_for_approval() {
    let (store, base, outbox) = email_server("email-request", Signup::Request);
    client::sign_up(&base, "jo", PASSWORD, None, Some("jo@example.com")).unwrap();
    let code = last_code(&outbox, "jo@example.com");
    assert_eq!(
        client::verify_email(&base, "jo", PASSWORD, &code).unwrap(),
        Signed::Pending
    );
    assert_eq!(
        refused(client::connect(&base, "jo", PASSWORD, false)),
        client::PENDING
    );
    store.approve("jo").unwrap();
    client::connect(&base, "jo", PASSWORD, false).unwrap();
}

#[test]
fn codes_wear_out_and_new_ones_are_rate_limited() {
    let (_store, base, outbox) = email_server("email-tries", Signup::Open);
    client::sign_up(&base, "kim", PASSWORD, None, Some("kim@example.com")).unwrap();
    let code = last_code(&outbox, "kim@example.com");
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for _ in 0..4 {
        assert!(refused(client::verify_email(&base, "kim", PASSWORD, wrong)).contains("wrong"));
    }
    // The fifth wrong try uses the code up: even the right one fails now.
    assert!(refused(client::verify_email(&base, "kim", PASSWORD, wrong)).contains("new one"));
    assert!(refused(client::verify_email(&base, "kim", PASSWORD, &code)).contains("new one"));
    // A new code right away is refused (one per minute).
    assert!(refused(client::new_code(&base, "kim", PASSWORD)).contains("wait"));
}

#[test]
fn without_a_mail_account_email_signups_are_refused() {
    let (store, base) = server("no-mail", Signup::Open);
    store
        .settings
        .update(|c| c.email_verification = true)
        .unwrap();
    assert!(
        refused(client::sign_up(
            &base,
            "lee",
            PASSWORD,
            None,
            Some("lee@example.com")
        ))
        .contains("can't send email")
    );
    assert!(store.accounts().is_empty());
}
