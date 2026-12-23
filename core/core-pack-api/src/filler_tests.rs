//! Need G1, the contract's side: how a call names its one filler, how a verb says what it fills, and the fourth
//! answer of a port call.

use crate::{Callers, Declaration, HeldAct, PortAnswer, PortCall, VerbDecl, Version};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;

const PLATFORM: Name = Name::new("channels.platform");
const ENCODE: Name = Name::new("channels.platform.encode");

fn pack(verb: VerbDecl) -> Declaration {
    let mut decl = Declaration::new(Name::new("postbox"), Version::new(1, 0, 0));
    decl.verbs = vec![verb];
    decl
}

/// The contract's promise: a call names ONE filler and a declared line names none; a verb that fills an operation
/// is an entry only the core calls, and its line is carried by the declaration's bytes. A declaration that names
/// no filler and fills nothing keeps the bytes, and so the pin, it had before the two items existed.
#[test]
fn g1_a_call_names_one_filler_and_a_verb_says_which_operation_it_fills() {
    let line = PortCall::new(PLATFORM, ENCODE);
    let call = line.clone().filled_by(Name::new("postbox"));
    assert_eq!(
        (call.filler.as_ref().map(Name::as_str), call.line()),
        (Some("postbox"), line.clone())
    );
    assert_ne!(
        call, line,
        "a call that names a filler is not the declared line"
    );

    let plain = VerbDecl::read(
        Name::new("postbox.encode"),
        Name::new("form.in"),
        Name::new("form.out"),
    );
    let entry = plain.clone().filling(PLATFORM, ENCODE);
    assert_eq!(
        (entry.fills.clone(), entry.callers),
        (Some(line), Callers::CoreOnly)
    );
    let filled = pack(entry.clone());
    assert_eq!(
        Declaration::decode(&filled.encode())
            .expect("it reads back")
            .verbs,
        vec![entry]
    );
    assert_eq!(
        filled
            .names_used()
            .iter()
            .filter(|used| used.name == PLATFORM)
            .count(),
        1,
        "the port it fills is a name it uses"
    );

    let before = pack(plain.calling(PLATFORM, ENCODE)).encode();
    let has = |bytes: &[u8], word: &[u8]| bytes.windows(word.len()).any(|w| w == word);
    assert!(
        !has(&before, b"filler") && !has(&before, b"fills"),
        "an item that says nothing new is left out of the bytes"
    );
    assert!(has(&filled.encode(), b"fills"));
}

/// The contract's promise for a filler that is held: it is an answer of its own, never read as bytes or as a
/// journalled request.
#[test]
fn g1_a_held_filler_is_neither_an_answer_nor_a_journalled_request() {
    let held = PortAnswer::Held(HeldAct(Id::of(
        Purpose::new("test.pack_api"),
        &[b"a held act"],
    )));
    assert_eq!(
        held.clone().answered().map_err(|r| r.word),
        Err(crate::words::PORT_ANSWERED_OTHERWISE)
    );
    assert_eq!(
        held.journalled().map_err(|r| r.word),
        Err(crate::words::PORT_ANSWERED_OTHERWISE)
    );
}
