//! Card T27, the witness at the door: `open` hands the Store's one writer the keystore's witness key.

use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::{Ports, Times};
use crate::Gate;
use core_base::fingerprint::Id;
use core_rows::scope::Moment;

/// After `open` the writer witnesses its commits for the keystore, and the keystore gives its key to
/// nobody else: no second writer can make a proof Secret takes.
#[test]
fn t27_open_hands_the_stores_writer_the_keystores_one_witness_key() {
    let times = Times { recording: Moment(1_000), authority: Moment(1_000) };
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: core_secret::Keystore::in_memory(),
        compiled: Vec::new(),
        bodies: Vec::new(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "owner".into(),
        times,
    })
    .expect("a vault of start A");
    let store = gate.writer.handle.witnessed_store().expect("the writer holds the witness key");
    let again = gate.keystore.commit_witness_key(store).expect_err("the keystore gives its witness key once");
    assert_eq!(again.word, core_secret::words::WITNESS_ALREADY_GIVEN);
    assert_ne!(store, Id::of(crate::open::PURPOSE_FRESH, &[]), "the name is drawn for this open");
}
