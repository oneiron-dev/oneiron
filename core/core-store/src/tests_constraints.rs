//! The constraints of the store (`crate::constraints`): each refusal names the risky Setting that
//! lets the write through, and a constraint the Gate hands in as relaxed lets it through.

use crate::tests::*;
use crate::*;
use core_decls::setting::{SetBy, Value};
use core_secret::FileKey;
use std::sync::Arc;

fn stale() -> Change {
    Change::from_batch(put("b", "2").expect(key("a"), Expected::Absent), &stamp())
}

fn clear(token: core_base::fingerprint::Id) -> Vec<Op> {
    vec![Op::Clear { work: WORK, key: b"a".to_vec(), token }]
}

/// The owner's ruling on the constraints of the store: the three checks that reject a write (a
/// second writer, a stale change, a marker's token used twice) are risky Settings, on by default,
/// and each refusal names its key.
#[test]
fn each_refusal_of_a_constraint_names_the_risky_setting_that_lets_it_through() {
    let keys = setting_keys();
    assert_eq!(keys.len(), 3);
    for k in &keys {
        assert_eq!((k.set_by, &k.default), (SetBy::Risky, &Value::Bool(true)), "{}", k.name);
    }
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let (store, mut w) = Store::open(dir.path(), fk.clone(), BUILD).unwrap();
    assert!(w.relaxed().is_none() && w.relaxed().keys().is_empty());

    let second = Store::open(dir.path(), fk, BUILD).map(|_| ()).unwrap_err();
    assert_eq!(second.word, words::WRITER_LOCKED);
    assert!(second.to_string().contains(KEY_REFUSE_A_SECOND_OPEN.as_str()), "{second}");

    commit(&mut w, put("a", "1").owe(WORK, &b"a"[..]));
    let refused = w.apply(stale()).unwrap_err();
    assert_eq!(refused.word, words::STALE);
    assert!(refused.to_string().contains(KEY_REFUSE_A_STALE_CHANGE.as_str()), "{refused}");

    let taken = store.markers(&WORK).pop().unwrap();
    ops(&mut w, clear(taken.token)).unwrap();
    let twice = ops(&mut w, clear(taken.token)).unwrap_err();
    assert_eq!(twice.word, words::MARKER_NOT_YOURS);
    assert!(twice.to_string().contains(KEY_REFUSE_A_TOKEN_USED_TWICE.as_str()), "{twice}");
}

/// A constraint the Gate hands in as relaxed lets the write through, on every engine: the stale
/// change lands (a lost update, the Owner's risk), the token used twice takes the newer marker,
/// and the store opens again to the same moment (the record says its clears took any token).
/// Handed back as not relaxed, the same writes are refused again.
#[test]
fn a_relaxed_constraint_lets_the_write_through_and_the_store_opens_again_to_the_same_moment() {
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = d.open(dir.path(), &fk);
        commit(&mut w, put("a", "1").owe(WORK, &b"a"[..]));
        let taken = store.markers(&WORK).pop().unwrap();
        commit(&mut w, put("a", "2").owe(WORK, &b"a"[..]));

        let relaxed = Relaxed { stale_change: true, token_used_twice: true, ..Relaxed::default() };
        w.relax(relaxed);
        assert_eq!(w.relaxed().keys(), vec![KEY_REFUSE_A_STALE_CHANGE, KEY_REFUSE_A_TOKEN_USED_TWICE]);
        w.apply(stale()).unwrap();
        assert_eq!(value(&store.snapshot(), "b").as_deref(), Some("2"), "{}", d.name);
        ops(&mut w, clear(taken.token)).unwrap();
        assert!(store.markers(&WORK).is_empty(), "{}: the old token took the newer marker", d.name);

        w.relax(Relaxed::default());
        assert_eq!(w.apply(stale()).unwrap_err().word, words::STALE, "{}", d.name);
        assert_eq!(ops(&mut w, clear(taken.token)).unwrap_err().word, words::MARKER_NOT_YOURS, "{}", d.name);

        let before = store.image_of_state();
        drop((store, w));
        let (store, _w) = d.open(dir.path(), &fk);
        assert_eq!(store.image_of_state(), before, "{}: the journal applies again as it did", d.name);
    }
}

/// The second open, relaxed (the journal engine; the second reader's HIGH of run 2): the Gate
/// hands `second_reader` in at open, and the store opens as a READER beside the writer that holds
/// the lock. Both handles write: the writer's commits land, the reader's are refused before they
/// touch a file, so no two records share a number and the store opens again with every commit.
/// `relax` does not turn the reader into a writer. Not relaxed, the same open is refused.
#[test]
fn a_second_open_beside_the_writer_reads_and_every_write_through_it_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let fk = Arc::new(FileKey::generate());
    let files = || Arc::new(FolderFiles::new(dir.path()));
    let (first, mut w) = Store::open_on(files(), fk.clone(), BUILD).unwrap();
    commit(&mut w, put("a", "1"));
    let refused = Store::open_on_relaxed(files(), fk.clone(), BUILD, Relaxed::default()).map(|_| ()).unwrap_err();
    assert_eq!(refused.word, words::WRITER_LOCKED);
    let beside = Relaxed { second_reader: true, ..Relaxed::default() };
    let (second, mut w2) = Store::open_on_relaxed(files(), fk.clone(), BUILD, beside).unwrap();
    assert_eq!(value(&second.snapshot(), "a").as_deref(), Some("1"));
    assert_eq!(w2.relaxed().keys(), vec![KEY_REFUSE_A_SECOND_OPEN]);

    commit(&mut w, put("b", "2"));
    w2.relax(Relaxed::default());
    assert_eq!(w2.relaxed().keys(), vec![KEY_REFUSE_A_SECOND_OPEN], "relax keeps the policy of the open");
    for refused in [
        w2.apply(Change::from_batch(put("c", "3"), &stamp())).map(|_| ()).unwrap_err(),
        w2.compact().map(|_| ()).unwrap_err(),
        w2.stage_blob(b"large").map(|_| ()).unwrap_err(),
    ] {
        assert_eq!(refused.word, words::WRITER_LOCKED, "{refused}");
    }
    commit(&mut w, put("d", "4"));
    assert_eq!(value(&first.snapshot(), "d").as_deref(), Some("4"));
    drop((second, w2, first, w));

    let (again, _w) = Store::open(dir.path(), fk, BUILD).unwrap();
    let now = again.snapshot();
    let seen: Vec<_> = ["a", "b", "c", "d"].iter().map(|k| value(&now, k)).collect();
    assert_eq!(seen, vec![Some("1".into()), Some("2".into()), None, Some("4".into())]);
}
