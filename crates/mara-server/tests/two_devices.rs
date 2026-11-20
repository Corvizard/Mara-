//! Two devices sync through a real server (in-process, real HTTP): plan 0005 step 3, and
//! plan 0006 (every scenario runs on a plain and on an encrypted account).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mara_core::{Note, NoteId, NoteStore};
use mara_server::Store;
use mara_sync::client::{self, Client};
use mara_sync::codec::Codec;
use mara_sync::engine::{DirLocal, Engine};
use yrs::{Map, MapPrelim, ReadTxn, StateVector, Transact};

const PASSWORD: &str = "correct horse battery";

// Distinctive plaintext that must never appear on an encrypted server.
const TITLE: &str = "Quarterly secret plan";
const TEXT: &str = "marker-text-from-device-A";
const IMAGE: &[u8] = b"\x89PNG\r\n\x1a\n marker-image-bytes";

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mara-2dev-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Start a server on a free port with user "alice"; returns its base URL.
fn server(dir: &Path) -> String {
    let store = Arc::new(Store::open(dir.join("server")).unwrap());
    store.set_user("alice", PASSWORD).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || mara_server::serve_blocking(store, listener));
    base
}

/// A device, connected the way the app does it (the account decides the mode).
fn device(dir: &Path, name: &str, base: &str, want_encryption: bool) -> Engine<DirLocal> {
    let session = client::connect(base, "alice", PASSWORD, want_encryption).unwrap();
    let codec = session.codec();
    let store = NoteStore::open(dir.join(name).join("notes")).unwrap();
    Engine::new(
        session.client,
        DirLocal { store },
        dir.join(name).join("sync.json"),
        codec,
    )
}

/// Make an edit to a note the way the app does: an incremental update appended to the file.
/// `f` receives the `items` map, fetched *before* the write transaction: fetching a root type
/// inside one deadlocks in yrs.
fn edit(
    dev: &Engine<DirLocal>,
    id: &str,
    f: impl FnOnce(&yrs::MapRef, &mut yrs::TransactionMut<'_>),
) {
    let id = NoteId::parse(id).unwrap();
    let (note, mut file) = dev.local.store.open_file(&id).unwrap();
    let sv: StateVector = note.doc().transact().state_vector();
    let items = note.doc().get_or_insert_map("items");
    {
        let mut txn = note.doc().transact_mut();
        f(&items, &mut txn);
    }
    file.push_update(note.doc().transact().encode_state_as_update_v1(&sv));
    file.flush().unwrap();
}

fn add_item(
    items: &yrs::MapRef,
    txn: &mut yrs::TransactionMut<'_>,
    key: &str,
    kind: &str,
    extra: (&str, String),
) {
    items.insert(
        txn,
        key,
        MapPrelim::from([("kind", kind.to_string()), (extra.0, extra.1)]),
    );
}

fn load(dev: &Engine<DirLocal>, id: &str) -> Note {
    dev.local.store.load(&NoteId::parse(id).unwrap()).unwrap()
}

fn item_keys(note: &Note) -> Vec<String> {
    let items = note.doc().get_or_insert_map("items");
    let txn = note.doc().transact();
    let mut keys: Vec<String> = items.keys(&txn).map(str::to_owned).collect();
    keys.sort();
    keys
}

/// Every file and folder *name* plus every file's contents under `dir` (for plaintext
/// scans: note IDs show up as folder names on a plain server).
fn all_bytes(dir: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let p = entry.unwrap().path();
        out.extend(p.file_name().unwrap().as_encoded_bytes());
        out.push(b'\n');
        if p.is_dir() {
            out.extend(all_bytes(&p));
        } else {
            out.extend(std::fs::read(&p).unwrap());
        }
    }
    out
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// The full phase-1 scenario. Returns the test dir and the note's local ID.
fn stay_in_step(name: &str, encrypted: bool) -> (PathBuf, String) {
    let dir = temp(name);
    let base = server(&dir);
    let mut a = device(&dir, "a", &base, encrypted);
    let mut b = device(&dir, "b", &base, encrypted);
    assert_eq!(a.is_encrypted(), encrypted);
    assert_eq!(b.is_encrypted(), encrypted);

    // A note made on A reaches B.
    let (id, _) = a.local.store.create(TITLE).unwrap();
    let id = id.as_str().to_owned();
    edit(&a, &id, |items, t| {
        add_item(items, t, "t1", "text", ("note", TEXT.into()))
    });
    let ra = a.sync_once().unwrap();
    assert!(ra.records_pushed >= 2, "{ra:?}");
    let rb = b.sync_once().unwrap();
    assert_eq!(rb.created, vec![id.clone()]);
    assert_eq!(
        rb.records_pushed, 0,
        "a note that just arrived has nothing to send back"
    );
    assert_eq!(load(&b, &id).title(), TITLE);
    assert_eq!(item_keys(&load(&b, &id)), vec!["t1"]);

    // Offline edits on both devices merge (Yjs), whatever order they sync in.
    edit(&a, &id, |items, t| {
        add_item(items, t, "a2", "text", ("note", "A offline".into()))
    });
    edit(&b, &id, |items, t| {
        add_item(items, t, "b2", "text", ("note", "B offline".into()))
    });
    b.sync_once().unwrap();
    a.sync_once().unwrap();
    b.sync_once().unwrap();
    assert_eq!(item_keys(&load(&a, &id)), vec!["a2", "b2", "t1"]);
    assert_eq!(item_keys(&load(&b, &id)), vec!["a2", "b2", "t1"]);

    // Nothing new: another pass moves nothing (our own records aren't pulled back).
    let again_a = a.sync_once().unwrap();
    let again_b = b.sync_once().unwrap();
    assert_eq!(
        (again_a.records_pushed, again_a.records_pulled),
        (0, 0),
        "{again_a:?}"
    );
    assert_eq!(
        (again_b.records_pushed, again_b.records_pulled),
        (0, 0),
        "{again_b:?}"
    );

    // An image added on A arrives on B, bytes included. Store the image and add its item
    // in one file session, as the app does (reopening in between would let compaction drop
    // the not-yet-referenced image).
    let blob = {
        let (note, mut file) = a
            .local
            .store
            .open_file(&NoteId::parse(&id).unwrap())
            .unwrap();
        let blob = file.put_blob(IMAGE).unwrap();
        let sv = note.doc().transact().state_vector();
        let items = note.doc().get_or_insert_map("items");
        add_item(
            &items,
            &mut note.doc().transact_mut(),
            "img",
            "image",
            ("blob", blob.to_hex()),
        );
        file.push_update(note.doc().transact().encode_state_as_update_v1(&sv));
        file.flush().unwrap();
        blob
    };
    a.sync_once().unwrap();
    b.sync_once().unwrap();
    let (_, bfile) = b
        .local
        .store
        .open_file(&NoteId::parse(&id).unwrap())
        .unwrap();
    assert_eq!(bfile.blob(&blob).unwrap(), IMAGE);

    // Deleting on B deletes on A.
    let (id2, _) = a.local.store.create("Temporary").unwrap();
    let id2 = id2.as_str().to_owned();
    a.sync_once().unwrap();
    b.sync_once().unwrap();
    b.local.store.delete(&NoteId::parse(&id2).unwrap()).unwrap();
    b.sync_once().unwrap();
    let ra = a.sync_once().unwrap();
    assert_eq!(ra.deleted, vec![id2.clone()]);
    assert!(!a.local.store.exists(&NoteId::parse(&id2).unwrap()));
    (dir, id)
}

#[test]
fn plain_two_devices_stay_in_step() {
    stay_in_step("plain", false);
}

#[test]
fn encrypted_two_devices_stay_in_step() {
    stay_in_step("encrypted", true);
}

#[test]
fn encrypted_server_holds_no_plaintext() {
    // The same scan must find everything on a plain server, or it proves nothing.
    let (plain_dir, plain_id) = stay_in_step("scan-plain", false);
    let plain = all_bytes(&plain_dir.join("server"));
    for needle in [
        TITLE.as_bytes(),
        TEXT.as_bytes(),
        IMAGE,
        plain_id.as_bytes(),
    ] {
        assert!(
            contains(&plain, needle),
            "scan sanity: {:?} should be visible on a plain server",
            String::from_utf8_lossy(needle)
        );
    }
    let (dir, id) = stay_in_step("scan-encrypted", true);
    let server = all_bytes(&dir.join("server"));
    for needle in [
        TITLE.as_bytes(),
        TEXT.as_bytes(),
        b"marker-image-bytes".as_slice(),
        id.as_bytes(),
    ] {
        assert!(
            !contains(&server, needle),
            "{:?} is readable on the encrypted server",
            String::from_utf8_lossy(needle)
        );
    }
}

fn edit_beats_delete(name: &str, encrypted: bool) {
    let dir = temp(name);
    let base = server(&dir);
    let mut a = device(&dir, "a", &base, encrypted);
    let mut b = device(&dir, "b", &base, encrypted);
    let (id, _) = a.local.store.create("Keep me").unwrap();
    let id = id.as_str().to_owned();
    a.sync_once().unwrap();
    b.sync_once().unwrap();
    // B deletes; meanwhile A edits before hearing about it.
    b.local.store.delete(&NoteId::parse(&id).unwrap()).unwrap();
    b.sync_once().unwrap();
    edit(&a, &id, |items, t| {
        add_item(items, t, "late", "text", ("note", "edited after".into()))
    });
    let ra = a.sync_once().unwrap();
    assert!(ra.deleted.is_empty(), "A's unsent edit must win: {ra:?}");
    let rb = b.sync_once().unwrap();
    assert_eq!(rb.created, vec![id.clone()]);
    assert_eq!(item_keys(&load(&b, &id)), vec!["late"]);
}

#[test]
fn plain_edit_after_delete_brings_the_note_back() {
    edit_beats_delete("resurrect-plain", false);
}

#[test]
fn encrypted_edit_after_delete_brings_the_note_back() {
    edit_beats_delete("resurrect-encrypted", true);
}

#[test]
fn second_device_follows_the_accounts_mode() {
    let dir = temp("mode");
    let base = server(&dir);
    let mut a = device(&dir, "a", &base, true);
    let (id, _) = a.local.store.create(TITLE).unwrap();
    a.sync_once().unwrap();
    // B has "Encrypt" off, but the account is encrypted: B must use encryption anyway.
    let mut b = device(&dir, "b", &base, false);
    assert!(b.is_encrypted());
    b.sync_once().unwrap();
    assert_eq!(load(&b, id.as_str()).title(), TITLE);
}

#[test]
fn encrypting_an_account_with_plain_notes_is_refused() {
    let dir = temp("refuse");
    let base = server(&dir);
    let mut a = device(&dir, "a", &base, false);
    a.local.store.create("plain note").unwrap();
    a.sync_once().unwrap();
    match client::connect(&base, "alice", PASSWORD, true) {
        Err(client::Error::Refused(msg)) => assert!(msg.contains("unencrypted"), "{msg}"),
        Err(e) => panic!("expected a refusal, got {e}"),
        Ok(_) => panic!("must not silently stay plain or mix modes"),
    }
}

#[test]
fn wrong_password_is_refused() {
    let dir = temp("auth");
    let base = server(&dir);
    assert!(matches!(
        client::connect(&base, "alice", "not the password", true),
        Err(client::Error::Unauthorized)
    ));
    let auth = client::derive_login(&base, "alice", "not the password").unwrap();
    let store = NoteStore::open(dir.join("x")).unwrap();
    let mut e = Engine::new(
        Client::new(&base, "alice", auth),
        DirLocal { store },
        dir.join("x.json"),
        Codec::Plain,
    );
    assert!(e.sync_once().is_err());
}
