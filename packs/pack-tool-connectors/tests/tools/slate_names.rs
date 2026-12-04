//! The forms of the slate pack that this pack spells again (`src/slate_forms.rs`), compared with the real pack's,
//! byte for byte: a request as this pack encodes it reads as the slate's own form and encodes to the same bytes,
//! and an answer as the slate encodes it reads as this pack's form.

use core_pack_api::base::fingerprint::{Id, Purpose};
use pack_grant_slate::forms as theirs;
use pack_tool_connectors::forms::DataClass;
use pack_tool_connectors::slate_forms as ours;

fn id(of: &str) -> Id {
    Id::of(Purpose::new("tools.gate_test"), &[of.as_bytes()])
}

fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

#[test]
fn the_slates_forms_spelled_in_this_pack_are_the_slate_packs_own_byte_for_byte() {
    assert_eq!((ours::DRAFT, ours::DIFF, ours::READ), (pack_grant_slate::verbs::DRAFT, pack_grant_slate::verbs::DIFF, pack_grant_slate::verbs::READ));
    let thing = |name: &str, class: DataClass, by_hand: bool| ours::Thing { name: name.into(), data_class: class, header_parameters: vec!["x-team".into()], read_only: !by_hand, destroys: by_hand, spends: by_hand, sends_outward: false, shape: id(name), admitted_by_hand: by_hand };
    let description = ours::Description { actor: id("server"), kind: ours::ActorKind::ToolServer, things: vec![thing("read", DataClass::Public, false), thing("wipe", DataClass::Header, true)], elicitation: false, powers: Vec::new() };
    let draft = bytes(&ours::DraftArgs { description: description.clone() });
    let read: theirs::DraftArgs = postcard::from_bytes(&draft).expect("the slate reads this pack's draft");
    assert_eq!(bytes(&read), draft);
    assert_eq!((read.description.things[1].name.as_str(), read.description.things[1].admitted_by_hand, read.description.things[1].shape), ("wipe", true, id("wipe")));
    let diff = bytes(&ours::DiffArgs { from: id("slate"), description });
    assert_eq!(bytes(&postcard::from_bytes::<theirs::DiffArgs>(&diff).expect("the slate reads this pack's diff")), diff);
    assert_eq!(bytes(&ours::ReadArgs::Slate { slate: id("slate") }), bytes(&theirs::ReadArgs::Slate { slate: id("slate") }));
    // The answers, as the slate encodes them.
    let answered = theirs::SlateAnswer { slate: id("slate"), state: theirs::SlateState::Drafted, description_hash: id("d"), rows_hash: id("r"), rows: 2 };
    let ours_read: ours::SlateAnswer = postcard::from_bytes(&bytes(&answered)).expect("this pack reads the slate's answer");
    assert_eq!((ours_read.slate, ours_read.state, ours_read.rows), (id("slate"), ours::SlateState::Drafted, 2));
    let diffed = theirs::DiffAnswer { slate: id("slate"), state: theirs::SlateState::Accepted, description_hash: id("d"), rows_hash: id("r"), asked_again: 1, carried: 2, dropped: 3, powers_widened: false };
    let ours_read: ours::DiffAnswer = postcard::from_bytes(&bytes(&diffed)).expect("this pack reads the slate's diff answer");
    assert_eq!((ours_read.state, ours_read.asked_again, ours_read.carried, ours_read.dropped), (ours::SlateState::Accepted, 1, 2, 3));
}
