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
        let expected_default = Value::Bool(k.name != KEY_REFUSE_A_SECOND_OPEN);
        assert_eq!(
            (k.set_by, &k.default, &k.strictest),
            (SetBy::Risky, &expected_default, &Value::Bool(true)),
            "{}",
            k.name
        );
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

/// Row plain-reads-leave-no-signed-receipt: the expectations of a change that writes nothing are asked alone, and
/// refused as a change is: for one that does not hold, unless the Gate relaxed that, and by a store that stopped.
/// Nothing is published either way.
#[test]
fn expectations_asked_alone_are_refused_as_a_change_is_and_publish_nothing() {
    for d in disks() {
        let dir = tempfile::tempdir().unwrap();
        let (store, mut w) = d.open(dir.path(), &Arc::new(FileKey::generate()));
        commit(&mut w, put("a", "1"));
        let before = store.now().image();
        let holds = Batch::new().expect(key("a"), Expected::Present).expects;
        w.check_expects(&holds).unwrap();
        assert_eq!(
            w.check_expects(&stale().expects).unwrap_err().word,
            words::STALE,
            "{}",
            d.name
        );
        w.relax(Relaxed {
            stale_change: true,
            ..Relaxed::default()
        });
        w.check_expects(&stale().expects).unwrap();
        assert_eq!(
            store.now().image(),
            before,
            "{}: nothing is published",
            d.name
        );

        assert!(w.stop_after_step(1));
        w.apply(Change::from_batch(put("b", "2"), &stamp()))
            .unwrap_err();
        assert_eq!(
            w.check_expects(&holds).unwrap_err().word,
            words::STOPPED,
            "{}",
            d.name
        );
    }
}
