//! A pack's role preset on the second machine of a vault, after the receive that brought the pack in (the
//! fan-out's need SKILL-N3), through two base hosts: the `library` pack gives a member its writes and reads.

use super::home;
use super::library::{self, PageArgs, verbs};
use core_pack_api::base::fingerprint::Id;
use proofs_host::{Build, Vault, done};

/// The door: a member's call on a paired second machine, judged by the role table in force there. The promise: a
/// pack installed on the first machine after the pairing gives its role preset on the second from the receive
/// that brought it in, as on the first, with no open of the second machine between.
#[test]
fn a_member_holds_a_packs_role_preset_on_the_second_machine_from_the_receive_that_brought_the_pack_in() {
    let mut first = Vault::open(Build::default().with_pack(library::declaration(), library::body()));
    let mut second = first.pair_a_second_machine();
    first.install(&library::declaration());
    let mia = first.let_in("Mia", Some(home()));
    let on_first = first.call_signed(&mia.key, verbs::ADD_PAGE, &PageArgs { text: "a page written on the first machine".into() }, home());
    let _: (Vec<u8>, _) = done(on_first, &verbs::ADD_PAGE);
    first.exchange_with(&mut second);
    let on_second = second.call_signed(&mia.key, verbs::ADD_PAGE, &PageArgs { text: "a page written on the second machine".into() }, home());
    let (output, _) = done(on_second, &verbs::ADD_PAGE);
    let _: Id = proofs_host::decode(&output);
}
