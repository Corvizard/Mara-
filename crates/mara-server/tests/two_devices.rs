//! Plan 0005 step 3: two devices sync through a real server (in-process, real HTTP).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mara_core::{Note, NoteId, NoteStore};
use mara_server::Store;
use mara_sync::client::{self, Client};
use mara_sync::engine::{DirLocal, Engine};
use yrs::{Map, MapPrelim, ReadTxn, StateVector, Transact};

const PASSWORD: &str = "correct horse battery";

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

fn device(dir: &Path, name: &str, base: &str) -> Engine<DirLocal> {
    let auth = client::derive_login(base, "alice", PASSWORD).unwrap();
    let store = NoteStore::open(dir.join(name).join("notes")).unwrap();
    Engine::new(
        Client::new(base, "alice", auth),
        DirLocal { store },
        dir.join(name).join("sync.json"),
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

#[test]
fn two_devices_stay_in_step() {
    let dir = temp("main");
    let base = server(&dir);
    let mut a = device(&dir, "a", &base);
    let mut b = device(&dir, "b", &base);

    // A note made on A reaches B.
    let (id, _) = a.local.store.create("Plan").unwrap();
    let id = id.as_str().to_owned();
    edit(&a, &id, |items, t| {
        add_item(items, t, "t1", "text", ("note", "from A".into()))
    });
    let ra = a.sync_once().unwrap();
    assert!(ra.records_pushed >= 2, "{ra:?}");
    let rb = b.sync_once().unwrap();
    assert_eq!(rb.created, vec![id.clone()]);
    assert_eq!(
        rb.records_pushed, 0,
        "a note that just arrived has nothing to send back"
    );
    assert_eq!(load(&b, &id).title(), "Plan");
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

    // An image added on A arrives on B, bytes included.
    // Store the image and add its item in one file session, as the app does (reopening in
    // between would let compaction drop the not-yet-referenced image).
    let png = b"\x89PNG\r\n\x1a\n fake image".to_vec();
    let blob = {
        let (note, mut file) = a
            .local
            .store
            .open_file(&NoteId::parse(&id).unwrap())
            .unwrap();
        let blob = file.put_blob(&png).unwrap();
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
    assert_eq!(bfile.blob(&blob).unwrap(), png);

    // Deleting on B deletes on A.
    b.local.store.delete(&NoteId::parse(&id).unwrap()).unwrap();
    b.sync_once().unwrap();
    let ra = a.sync_once().unwrap();
    assert_eq!(ra.deleted, vec![id.clone()]);
    assert!(!a.local.store.exists(&NoteId::parse(&id).unwrap()));
}

#[test]
fn edit_after_delete_brings_the_note_back() {
    let dir = temp("resurrect");
    let base = server(&dir);
    let mut a = device(&dir, "a", &base);
    let mut b = device(&dir, "b", &base);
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
fn wrong_password_is_refused() {
    let dir = temp("auth");
    let base = server(&dir);
    let auth = client::derive_login(&base, "alice", "not the password").unwrap();
    let mut c = Client::new(&base, "alice", auth);
    assert!(matches!(c.login(), Err(client::Error::Unauthorized)));
    let store = NoteStore::open(dir.join("x")).unwrap();
    let mut e = Engine::new(c, DirLocal { store }, dir.join("x.json"));
    assert!(e.sync_once().is_err());
}
