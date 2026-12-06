//! Nearby sync (plan 0020 step 2): devices exchange notes directly, no server involved.
//! Lives beside `two_devices.rs` because this crate's tests already have `yrs` and both
//! sync crates; the exchange itself is `mara_sync::peer`.
//!
//! Devices meet over a real TCP connection on 127.0.0.1 (plain: pairing and TLS come in
//! step 3, around the same exchange).

use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use mara_core::{Note, NoteId, NoteStore};
use mara_sync::engine::{DirLocal, Local, Report};
use mara_sync::peer;
use yrs::{GetString, Map, MapPrelim, ReadTxn, StateVector, Text, TextPrelim, Transact};

const IMAGE: &[u8] = b"\x89PNG\r\n\x1a\n nearby-image-bytes";

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mara-nearby-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Dev {
    name: &'static str,
    dir: PathBuf,
    local: DirLocal,
}

fn dev(root: &Path, name: &'static str) -> Dev {
    let dir = root.join(name);
    let store = NoteStore::open(dir.join("notes")).unwrap();
    Dev {
        name,
        dir,
        local: DirLocal { store },
    }
}

impl Dev {
    fn peer_state(&self, other: &Dev) -> PathBuf {
        self.dir.join("peers").join(format!("{}.json", other.name))
    }

    fn create(&self, title: &str) -> String {
        self.local
            .store
            .create(title)
            .unwrap()
            .0
            .as_str()
            .to_owned()
    }

    fn ids(&self) -> Vec<String> {
        let mut ids = self.local.ids().unwrap();
        ids.sort();
        ids
    }

    fn load(&self, id: &str) -> Note {
        self.local.store.load(&NoteId::parse(id).unwrap()).unwrap()
    }

    /// An edit the way the app makes one: an incremental update appended to the file.
    /// `f` gets the `items` map, fetched before the write transaction (yrs deadlocks
    /// otherwise).
    fn edit(&self, id: &str, f: impl FnOnce(&yrs::MapRef, &mut yrs::TransactionMut<'_>)) {
        let (note, mut file) = self
            .local
            .store
            .open_file(&NoteId::parse(id).unwrap())
            .unwrap();
        let sv: StateVector = note.doc().transact().state_vector();
        let items = note.doc().get_or_insert_map("items");
        {
            let mut txn = note.doc().transact_mut();
            f(&items, &mut txn);
        }
        file.push_update(note.doc().transact().encode_state_as_update_v1(&sv));
        file.flush().unwrap();
    }

    fn add_text(&self, id: &str, key: &str, text: &str) {
        self.edit(id, |items, t| {
            let m = items.insert(t, key, MapPrelim::default());
            m.insert(t, "kind", "text");
            m.insert(t, "text", TextPrelim::new(text));
        });
    }

    fn text(&self, id: &str, key: &str) -> String {
        let note = self.load(id);
        let items = note.doc().get_or_insert_map("items");
        let txn = note.doc().transact();
        let item = items.get(&txn, key).unwrap().cast::<yrs::MapRef>().unwrap();
        let text = item
            .get(&txn, "text")
            .unwrap()
            .cast::<yrs::TextRef>()
            .unwrap();
        text.get_string(&txn)
    }

    fn keys(&self, id: &str) -> Vec<String> {
        let note = self.load(id);
        let items = note.doc().get_or_insert_map("items");
        let txn = note.doc().transact();
        let mut k: Vec<String> = items.keys(&txn).map(str::to_owned).collect();
        k.sort();
        k
    }
}

/// `a` drives an exchange with `b`. Returns both reports.
fn meet(a: &Dev, b: &Dev) -> (Report, Report) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::scope(|s| {
        let served = s.spawn(|| {
            let (mut conn, _) = listener.accept().unwrap();
            peer::serve(&b.local, &mut conn, &b.peer_state(a)).unwrap()
        });
        let mut conn = TcpStream::connect(addr).unwrap();
        let driven = peer::sync_with(&a.local, &mut conn, &a.peer_state(b)).unwrap();
        (driven, served.join().unwrap())
    })
}

fn quiet(r: &Report) -> bool {
    r.created.is_empty()
        && r.changed.is_empty()
        && r.deleted.is_empty()
        && r.records_pulled == 0
        && r.records_pushed == 0
}

#[test]
fn notes_and_edits_go_both_ways_then_go_quiet() {
    let root = temp("both-ways");
    let (a, b) = (dev(&root, "a"), dev(&root, "b"));
    let na = a.create("From A");
    a.add_text(&na, "t1", "hello from A");
    let nb = b.create("From B");

    let (ra, rb) = meet(&a, &b);
    assert_eq!(ra.created, vec![nb.clone()]);
    assert_eq!(rb.created, vec![na.clone()]);
    assert_eq!(a.ids(), b.ids());
    assert_eq!(b.text(&na, "t1"), "hello from A");
    assert_eq!(a.load(&nb).title(), "From B");

    // Nothing changed: nothing is exchanged, either way round.
    let (ra, rb) = meet(&a, &b);
    assert!(quiet(&ra) && quiet(&rb), "{ra:?} {rb:?}");
    let (rb, ra) = meet(&b, &a);
    assert!(quiet(&ra) && quiet(&rb), "{ra:?} {rb:?}");

    // Offline edits on both sides to the same note merge.
    a.add_text(&na, "a2", "A offline");
    b.add_text(&na, "b2", "B offline");
    meet(&b, &a); // the other device drives this time
    assert_eq!(a.keys(&na), vec!["a2", "b2", "t1"]);
    assert_eq!(a.keys(&na), b.keys(&na));
    let (ra, rb) = meet(&a, &b);
    assert!(quiet(&ra) && quiet(&rb), "after merging: {ra:?} {rb:?}");
}

#[test]
fn deletions_stay_quiet_once_exchanged() {
    // A deletion leaves the state vector alone but is carried in every diff: without the
    // "is it news" check, the two devices would append it to each other forever.
    let root = temp("deletions");
    let (a, b) = (dev(&root, "a"), dev(&root, "b"));
    let id = a.create("Note");
    a.add_text(&id, "t1", "hello world");
    meet(&a, &b);
    a.edit(&id, |items, t| {
        let item = items.get(t, "t1").unwrap().cast::<yrs::MapRef>().unwrap();
        let text = item.get(t, "text").unwrap().cast::<yrs::TextRef>().unwrap();
        text.remove_range(t, 5, 6);
    });
    let (ra, rb) = meet(&a, &b);
    assert_eq!(rb.changed, vec![id.clone()]);
    assert!(ra.changed.is_empty());
    assert_eq!(b.text(&id, "t1"), "hello");
    for _ in 0..2 {
        let (ra, rb) = meet(&a, &b);
        assert!(quiet(&ra) && quiet(&rb), "{ra:?} {rb:?}");
        let (rb, ra) = meet(&b, &a);
        assert!(quiet(&ra) && quiet(&rb), "{ra:?} {rb:?}");
    }
}

#[test]
fn the_same_box_edited_on_both_ends_the_same() {
    let root = temp("same-box");
    let (a, b) = (dev(&root, "a"), dev(&root, "b"));
    let id = a.create("Shared");
    a.add_text(&id, "t1", "base");
    meet(&a, &b);
    let append = |d: &Dev, s: &'static str| {
        d.edit(&id, |items, t| {
            let item = items.get(t, "t1").unwrap().cast::<yrs::MapRef>().unwrap();
            let text = item.get(t, "text").unwrap().cast::<yrs::TextRef>().unwrap();
            let end = text.len(t);
            text.insert(t, end, s);
        })
    };
    append(&a, " +A");
    append(&b, " +B");
    meet(&a, &b);
    let (ta, tb) = (a.text(&id, "t1"), b.text(&id, "t1"));
    assert_eq!(ta, tb);
    assert!(ta.contains("+A") && ta.contains("+B"), "{ta}");
}

#[test]
fn deletes_carry_over_and_an_edit_beats_a_delete() {
    let root = temp("deletes");
    let (a, b) = (dev(&root, "a"), dev(&root, "b"));
    let gone = a.create("Delete me");
    let kept = a.create("Edit me");
    meet(&a, &b);

    // Deleted on A, untouched on B: deleted on B, whoever drives.
    a.local.delete(&gone).unwrap();
    let (rb, _) = meet(&b, &a); // b drives: its report comes first
    assert_eq!(rb.deleted, vec![gone.clone()]);
    assert!(!b.ids().contains(&gone));

    // Deleted on A while B edited it: it comes back on A with B's edit.
    a.local.delete(&kept).unwrap();
    b.add_text(&kept, "t1", "edited after the delete");
    let (ra, _) = meet(&a, &b);
    assert_eq!(ra.created, vec![kept.clone()]);
    assert_eq!(a.text(&kept, "t1"), "edited after the delete");
    assert_eq!(a.ids(), b.ids());
}

#[test]
fn images_arrive_with_their_bytes() {
    let root = temp("images");
    let (a, b) = (dev(&root, "a"), dev(&root, "b"));
    let id = a.create("With picture");
    // Store the image and add its item in one open session (see NoteFile::compact).
    let (note, mut file) = a
        .local
        .store
        .open_file(&NoteId::parse(&id).unwrap())
        .unwrap();
    let blob = file.put_blob(IMAGE).unwrap();
    let sv = note.doc().transact().state_vector();
    let items = note.doc().get_or_insert_map("items");
    items.insert(
        &mut note.doc().transact_mut(),
        "i1",
        MapPrelim::from([("kind", "image".to_string()), ("blob", blob.to_hex())]),
    );
    file.push_update(note.doc().transact().encode_state_as_update_v1(&sv));
    file.flush().unwrap();
    drop(file);

    meet(&b, &a);
    assert_eq!(b.local.blob(&id, &blob).unwrap(), IMAGE);
    assert!(b.local.missing_blobs(&id).unwrap().is_empty());
    let (ra, rb) = meet(&a, &b);
    assert!(quiet(&ra) && quiet(&rb), "{ra:?} {rb:?}");
}

#[test]
fn changes_travel_along_a_chain_of_devices() {
    // A and C never meet; B carries changes between them (e.g. phone, PC, laptop).
    let root = temp("chain");
    let (a, b, c) = (dev(&root, "a"), dev(&root, "b"), dev(&root, "c"));
    let id = a.create("Travels");
    a.add_text(&id, "t1", "from A");
    meet(&a, &b);
    meet(&b, &c);
    assert_eq!(c.text(&id, "t1"), "from A");

    c.add_text(&id, "t2", "from C");
    meet(&c, &b);
    meet(&a, &b);
    assert_eq!(a.text(&id, "t2"), "from C");

    // A delete on C reaches A through B.
    c.local.delete(&id).unwrap();
    meet(&b, &c);
    meet(&b, &a);
    assert!(a.ids().is_empty() && b.ids().is_empty() && c.ids().is_empty());
}

#[test]
fn a_peer_on_another_version_is_refused() {
    let root = temp("version");
    let b = dev(&root, "b");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::scope(|s| {
        let served = s.spawn(|| {
            let (mut conn, _) = listener.accept().unwrap();
            peer::serve(&b.local, &mut conn, &root.join("state.json"))
        });
        // HELLO with version 99 and no notes: length, tag 1, version, count.
        let mut conn = TcpStream::connect(addr).unwrap();
        let mut msg = 9u32.to_le_bytes().to_vec();
        msg.push(1);
        msg.extend(99u32.to_le_bytes());
        msg.extend(0u32.to_le_bytes());
        std::io::Write::write_all(&mut conn, &msg).unwrap();
        let err = served.join().unwrap().unwrap_err();
        assert!(err.contains("another version"), "{err}");
    });
}

/* ------------------------------------------- pairing and TLS (step 3) --- */

use mara_sync::peer::{Answered, Nearby};

struct Node {
    dev: Dev,
    nearby: Nearby,
}

fn node(root: &Path, name: &'static str) -> Node {
    let dev = dev(root, name);
    let nearby = Nearby::open(&dev.dir.join("nearby"), name).unwrap();
    Node { dev, nearby }
}

/// `b` answers one connection from `f`, run on `a`'s side with a fresh TCP stream.
fn answer_once<T: Send>(
    b: &Node,
    f: impl FnOnce(TcpStream) -> T + Send,
) -> (T, Result<Answered, String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::scope(|s| {
        let answered = s.spawn(|| {
            let (tcp, _) = listener.accept().unwrap();
            b.nearby.answer(&b.dev.local, || Some(()), tcp)
        });
        let out = f(TcpStream::connect(addr).unwrap());
        (out, answered.join().unwrap())
    })
}

fn pair(host: &Node, joiner: &Node) {
    let code = host.nearby.start_pairing().unwrap();
    let (joined, answered) = answer_once(host, |tcp| joiner.nearby.join(tcp, &code));
    assert_eq!(joined.unwrap().1, host.dev.name);
    match answered.unwrap() {
        Answered::Paired { name, .. } => assert_eq!(name, joiner.dev.name),
        other => panic!("{other:?}"),
    }
}

fn sync(a: &Node, b: &Node) -> Result<Report, String> {
    let (driven, _) = answer_once(b, |tcp| a.nearby.sync(&a.dev.local, None, || Some(()), tcp));
    driven.map(|(_, r)| r)
}

#[test]
fn paired_devices_sync_over_tls() {
    let root = temp("tls-pair");
    let (a, b) = (node(&root, "laptop"), node(&root, "phone"));
    let id = a.dev.create("Hello");
    a.dev.add_text(&id, "t1", "over TLS");
    pair(&a, &b);
    assert_eq!(
        a.nearby.others(),
        vec![(
            mara_sync::keys::to_hex(&b.nearby.key()),
            "phone".to_string()
        )]
    );
    assert_eq!(b.nearby.others().len(), 1);
    // Either side may drive.
    let r = sync(&b, &a).unwrap();
    assert_eq!(r.created, vec![id.clone()]);
    assert_eq!(b.dev.text(&id, "t1"), "over TLS");
    b.dev.add_text(&id, "t2", "back");
    sync(&a, &b).unwrap();
    assert_eq!(a.dev.text(&id, "t2"), "back");
}

#[test]
fn a_wrong_code_fails_and_three_end_pairing() {
    let root = temp("tls-wrong");
    let (a, b) = (node(&root, "a"), node(&root, "b"));
    let code = a.nearby.start_pairing().unwrap();
    let wrong = if code == "0000" { "1111" } else { "0000" };
    for i in 0..3 {
        let (joined, answered) = answer_once(&a, |tcp| b.nearby.join(tcp, wrong));
        assert_eq!(joined.unwrap_err(), "wrong code", "try {i}");
        assert!(answered.is_err());
    }
    // Pairing has ended: even the right code no longer works.
    assert_eq!(a.nearby.pairing_code(), None);
    let (joined, _) = answer_once(&a, |tcp| b.nearby.join(tcp, &code));
    assert!(joined.unwrap_err().contains("isn't showing a pairing code"));
    assert!(b.nearby.others().is_empty() && a.nearby.others().is_empty());
    // A code works once.
    pair(&a, &b);
    let c = node(&root, "c");
    let (joined, _) = answer_once(&a, |tcp| c.nearby.join(tcp, &code));
    assert!(joined.is_err());
}

#[test]
fn unpaired_devices_are_refused_both_ways() {
    let root = temp("tls-outsider");
    let (a, b, x) = (node(&root, "a"), node(&root, "b"), node(&root, "x"));
    pair(&a, &b);
    a.dev.create("Private");
    // x connects to a: refused before any notes move.
    let err = sync(&x, &a).unwrap_err();
    assert!(err.contains("isn't paired"), "{err}");
    let (driven, answered) = answer_once(&x, |tcp| {
        a.nearby.sync(&a.dev.local, None, || Some(()), tcp)
    });
    assert!(driven.unwrap_err().contains("isn't paired"));
    assert!(answered.is_err());
    assert!(x.dev.ids().is_empty());

    // A stranger never gets the notes lock taken on its behalf (plan 0021 review R2).
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let locked = std::cell::Cell::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            let _ = x.nearby.sync(
                &x.dev.local,
                None,
                || Some(()),
                TcpStream::connect(addr).unwrap(),
            );
        });
        let (tcp, _) = listener.accept().unwrap();
        let r = a.nearby.answer(
            &a.dev.local,
            || {
                locked.set(true);
                Some(())
            },
            tcp,
        );
        assert!(r.is_err());
    });
    assert!(!locked.get(), "the lock was taken for a stranger");

    // Syncing with a known address where another device answers is refused.
    let (driven, _) = answer_once(&b, |tcp| {
        a.nearby
            .sync(&a.dev.local, Some(&x.nearby.key()), || Some(()), tcp)
    });
    assert!(driven.unwrap_err().contains("different device"));
}

#[test]
fn the_group_spreads_and_so_does_a_removal() {
    let root = temp("tls-group");
    let (pc, phone, laptop) = (
        node(&root, "pc"),
        node(&root, "phone"),
        node(&root, "laptop"),
    );
    pair(&pc, &phone);
    pair(&pc, &laptop);
    // The phone learns of the laptop from the PC, then syncs with it directly.
    sync(&phone, &pc).unwrap();
    assert_eq!(phone.nearby.others().len(), 2);
    let id = laptop.dev.create("From the laptop");
    let r = sync(&phone, &laptop).unwrap();
    assert_eq!(r.created, vec![id]);

    // The PC removes the laptop; the phone hears of it and refuses the laptop too.
    let laptop_key = mara_sync::keys::to_hex(&laptop.nearby.key());
    pc.nearby.remove(&laptop_key).unwrap();
    sync(&phone, &pc).unwrap();
    assert_eq!(phone.nearby.others().len(), 1);
    assert!(sync(&laptop, &phone).is_err());
    // Every member now refuses the laptop. Leaving gives it a new key, and pairing again
    // works with that.
    laptop.nearby.leave().unwrap();
    assert_ne!(mara_sync::keys::to_hex(&laptop.nearby.key()), laptop_key);
    pair(&phone, &laptop);
    sync(&laptop, &phone).unwrap();
}
