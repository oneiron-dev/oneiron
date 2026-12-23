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
