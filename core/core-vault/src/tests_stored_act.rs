//! The act's row and the lead's rule 2 (card T23): the frame gained `actor`; a row written before it could name one
//! reads back, and an act that names no actor is stored byte for byte as it always was.

use crate::log;
use crate::*;
use core_rows::store::{Row, Stamp};

/// The frame and the act as their row held them before the frame could name an actor.
#[derive(Serialize)]
struct BodyBefore {
    vault: Option<VaultId>,
    kind: Name,
    #[serde(with = "core_rows::form::bytes")]
    payload: Vec<u8>,
    signer: PublicKey,
    seq: u64,
    parents: Vec<ActId>,
    at: Moment,
}
#[derive(Serialize)]
struct ActBefore {
    body: BodyBefore,
    signature: Signature,
}

#[test]
fn an_act_stored_before_the_frame_named_an_actor_reads_back_and_is_stored_as_it_was() {
    let mut ks = Keystore::in_memory();
    let h = ks.generate();
    let body = ActBody { vault: None, kind: Name::new("vault.test_kind"), payload: vec![200, 7, 255], signer: ks.public(&h).unwrap(), seq: 1, parents: vec![], at: Moment(3), actor: None };
    let act = SignedAct::sign(body.clone(), &ks, &h).unwrap();
    let b = act.body.clone();
    let before = ActBefore { body: BodyBefore { vault: b.vault, kind: b.kind, payload: b.payload, signer: b.signer, seq: b.seq, parents: b.parents, at: b.at }, signature: act.signature.clone() };
    let stored_before = core_rows::form::encode(&before).unwrap();
    let row = |body: Vec<u8>| Row { kind: log::KIND_SIGNED_ACT, place: log::log_place(), stamp: Stamp { who: act.id().0, when: Moment(1), basis: act.id().0, machine: act.id().0 }, body, readers: None };
    assert_eq!(log::read_act(&row(stored_before.clone())), Some(act.clone()), "the older row reads back");
    assert!(act.verify(), "and its signature is over the bytes it always had");
    assert_eq!(log::act_row_body(&act), stored_before, "an act that names no actor is stored as it was before");
    // An act that names its actor keeps it in the row.
    let actor = Id::of(Purpose::new("vault.test_actor"), &[b"a person"]);
    let made_for = SignedAct::sign(ActBody { actor: Some(actor), ..body }, &ks, &h).unwrap();
    assert_eq!(log::read_act(&row(log::act_row_body(&made_for))), Some(made_for));
}
