use crate::body::{SlateWords, StoredSlate, newest_accepted, own_reach, slate_key};
use crate::charter::{self, compile};
use crate::delta::{self, Unfit, check, diff, thing_widens};
use crate::draft::{DraftKeys, Rulings, draft};
use crate::forms::{
    ActorKind, CharterRow, DataClass, Description, Mode, Period, RowAsk, SlateRow, SlateState, Subject, Thing,
    Window,
};

use proptest::prelude::*;
#[path = "../tests/gate/examples.rs"]
mod examples;
use examples::*;

fn binding(d: &Description, rows: &[SlateRow]) -> StoredSlate {
    StoredSlate {
        actor: d.actor,
        kind: d.kind,
        drafted_by: id("drafter"),
        proposed: false,
        description_hash: delta::description_hash(d),
        rows_hash: delta::rows_hash(rows),
        modes: rows.iter().map(|row| (row.mode, row.changed_by_owner)).collect(),
        state: SlateState::Accepted,
        revises: None,
        powers_widened: false,
    }
}

fn evidence(item: &Thing, modes: &[Option<Mode>]) -> Rulings {
    let accepted: Vec<_> = modes
        .iter()
        .enumerate()
        .map(|(n, &mode)| {
            let d = described(&format!("actor-{n}"), vec![item.clone()]);
            let mut rows = draft(&d, &Rulings::default(), &DraftKeys::default());
            rows[0].mode = mode;
            (d, rows)
        })
        .collect();
    Rulings::count(accepted.iter().map(|(d, rows)| (d, rows.as_slice())))
}

#[test]
fn a_stricter_answer_on_two_actors_and_over_half_shapes_the_draft() {
    let d = read_send_delete();
    let never = Some(Mode::NeverAllow);
    for (modes, expected) in [
        (&[never][..], None),
        (&[never, never], never),
        (&[never, never, None], never),
        (&[never, never, None, None], None),
    ] {
        let rulings = evidence(&d.things[2], modes);
        assert_eq!(draft(&d, &rulings, &DraftKeys::default())[2].mode, expected);
    }
}

proptest! {
    #[test]
    fn with_the_key_off_no_row_is_always_allow(n in 0u32..6, destroys in any::<bool>(), sends in any::<bool>()) {
        let mut d = described("new", vec![thing("x", destroys, sends)]);
        let rulings = evidence(&d.things[0], &vec![Some(Mode::AlwaysAllow); n as usize]);
        for offer_never_ask in [false, true] {
            let keys = DraftKeys { offer_never_ask, ..DraftKeys::default() };
            let rows = draft(&d, &rulings, &keys);
            prop_assert_eq!(rows[0].mode == Some(Mode::AlwaysAllow), offer_never_ask && n >= 2);
        }
        d.elicitation = true;
        let keys = DraftKeys { default_mode: Mode::AlwaysAllow, ..DraftKeys::default() };
        let rows = draft(&d, &Rulings::default(), &keys);
        prop_assert!(rows.iter().all(|row| row.mode != Some(Mode::AlwaysAllow)));
    }

    #[test]
    fn a_charter_compiles_the_same_twice(n in 1u64..1_000_000) {
        let text = format!("# limits\nnever delete\ncap {n} sends per day on email\nrate {n} per 60s on chat\n");
        let windows = text.replace('\n', "\r\n");
        let compiled = compile(&text).unwrap();
        prop_assert_eq!(&compiled, &compile(&windows).unwrap());
        prop_assert_eq!(compiled.text_hash, charter::text_hash(&text));
        prop_assert!(charter::in_force(Some((compiled.text_hash, compiled.rows_hash)), &windows, &compiled.rows));
    }

    #[test]
    fn a_line_outside_the_grammar_refuses_the_whole_text(line in prop::sample::select(vec![
        "cap 0 sends per day on email", "cap 5 sends per day on *", "rate 3 per 60 on chat", "never key", "never key actor",
        "cap spend 5 USD per year on card", "allow everything", "never send to", "cap spend 5 U$D per day on card",
    ])) {
        let issue = compile(&format!("never delete\n\n{line}\n")).unwrap_err();
        prop_assert_eq!(issue.line, 3);
    }

    #[test]
    fn only_a_widening_asks_again(widen in 0usize..6) {
        let old = read_send_delete();
        let accepted = draft(&old, &Rulings::default(), &DraftKeys::default());
        let mut next = old.clone();
        next.things.remove(2);
        let mut list = next.things[0].clone();
        match widen {
            0 => list.data_class = DataClass::Personal,
            1 => list.header_parameters.push("x-token".into()),
            2 => list.destroys = true,
            3 => list.spends = true,
            4 => list.shape = id("changed"),
            _ => list.read_only = false,
        }
        let widened = widen < 5;
        prop_assert_eq!(thing_widens(&next.things[0], &list), widened);
        next.things[0] = list;
        next.things.push(thing("fourth", false, false));
        let drafted = draft(&next, &Rulings::default(), &DraftKeys::default());
        let d = diff(&old, &accepted, &next, drafted);
        prop_assert_eq!(d.count(RowAsk::AskedAgain), 1 + u32::from(widened));
        prop_assert_eq!(d.dropped.clone(), vec![Subject::Thing("delete".into())]);
        prop_assert_eq!(d.rows[1].ask, RowAsk::Carried);
    }
}

#[test]
fn a_charter_line_compiles_to_its_row() {
    let c = compile("cap spend 20 EUR per month on card\ncap 10 sends per 3600s on email\nnever send on chat")
        .unwrap();
    assert_eq!(
        c.rows,
        vec![
            CharterRow::Never { channel: "chat".into(), verb: "send".into() },
            CharterRow::CapSends { count: 10, window: Window::Rolling { seconds: 3600 }, channel: "email".into() },
            CharterRow::CapSpend { amount: 20, unit: "EUR".into(), period: Period::Month, channel: "card".into() },
        ]
    );
}

#[test]
fn neither_the_actor_a_slate_bounds_nor_the_agent_or_pack_that_proposed_it_accepts_it() {
    let mut slate = binding(&read_send_delete(), &[]);
    slate.state = SlateState::Drafted;
    for proposed in [false, true] {
        slate.proposed = proposed;
        assert!(own_reach(&slate, slate.actor));
        assert_eq!(own_reach(&slate, slate.drafted_by), proposed);
        assert!(!own_reach(&slate, id("owner")));
    }
}

#[test]
fn a_description_past_a_ceiling_or_with_a_repeated_name_is_refused() {
    let mut d = read_send_delete();
    assert_eq!(check(&d), Ok(()));
    d.things.push(d.things[0].clone());
    assert_eq!(check(&d), Err(Unfit::DuplicateThing));
    d.things.pop();
    d.things[0].name = "n".repeat(crate::forms::bounds::NAME_BYTES + 1);
    assert_eq!(check(&d), Err(Unfit::TooLarge));
}

#[test]
fn of_two_accepted_slates_with_one_stamp_the_one_that_revises_the_other_is_in_force() {
    let d = read_send_delete();
    let mut ids = [id("one"), id("two")];
    ids.sort();
    let [low, high] = ids;
    let old = binding(&d, &[]);
    let new = StoredSlate { revises: Some(high), ..old.clone() };
    let mut slates = vec![(high, 7, (), old.clone()), (low, 7, (), new)];
    assert_eq!(newest_accepted(slates.clone())[&d.actor].0, low);
    slates.reverse();
    slates.push((id("three"), 6, (), old));
    assert_eq!(newest_accepted(slates)[&d.actor].0, low);
}

#[test]
fn a_row_shaped_by_earlier_answers_stores_no_line_that_restates_them() {
    use crate::draft::{BY_EARLIER_ANSWERS, why_now};
    let listing = thing("list", false, false);

    let d = described("new", vec![listing]);
    let rulings = evidence(&d.things[0], &[Some(Mode::AlwaysAsk); 2]);
    let row = draft(&d, &rulings, &DraftKeys::default()).remove(0);
    assert_eq!((row.mode, row.reason.as_str()), (Some(Mode::AlwaysAsk), BY_EARLIER_ANSWERS));
    let why = why_now(&d, &row.subject, &rulings, &DraftKeys::default()).expect("the answers still shape it");
    assert!(why.starts_with("you chose always ask") && why.ends_with("on 2 of 2 actors"), "{why}");
    assert_eq!(why_now(&d, &row.subject, &Rulings::default(), &DraftKeys::default()), None);
}

#[test]
fn words_read_whole_only_when_both_hashes_worked_out_again_are_the_rows() {
    use crate::record::{read, write};
    let mut d = read_send_delete();
    d.kind = ActorKind::Pack;
    d.elicitation = true;
    d.powers = vec!["files.read".into(), "a\tpower\nwith\\marks\r".into()];
    d.things[0].name = "list\tfiles\n\\n".into();
    d.things[1].header_parameters = vec!["x-key".into(), "tab\there".into()];
    d.things[2].admitted_by_hand = true;
    d.things[2].data_class = DataClass::Secret;
    let mut rows = draft(&d, &Rulings::default(), &DraftKeys::default());
    rows[1].ask = RowAsk::Carried;
    (rows[1].mode, rows[1].changed_by_owner) = (Some(Mode::AlwaysAsk), true);
    let stored = binding(&d, &rows);
    let dropped = vec![Subject::Thing("gone\nthing".into()), Subject::Elicitation];
    let words = SlateWords { description: d, rows, dropped };
    let text = write(&words);
    assert_eq!(text.lines().count(), 2 + 1 + 2 + 3 + words.rows.len() + 2);
    assert!(text.chars().all(|c| c == '\n' || c == '\t' || !c.is_control()));
    let raw = read(&text).unwrap();
    assert!(raw.rows.iter().all(|r| r.mode.is_none() && !r.changed_by_owner));
    assert_eq!(raw.description, words.description);
    let seen = read_stored(&stored, text.clone());
    assert_eq!(seen.words, crate::forms::WordsState::Read);
    assert_eq!(seen.rows, words.rows);
    assert_eq!(seen.powers, words.description.powers);
    assert_eq!(seen.dropped, words.dropped);
    assert_eq!(read("actor\tzz"), None);
    assert_eq!(read(&format!("{text}\nmode\talways allow")), None);

    let mut changed = words.clone();
    changed.description.things[0].name = "wipe".into();
    let mut hidden = words.clone();
    hidden.rows[0].shown = DataClass::Secret;
    let mut short = words;
    short.rows.pop();
    for text in [write(&changed), write(&hidden), write(&short), "actor\tzz".into()] {
        let seen = read_stored(&stored, text);
        assert_eq!(seen.words, crate::forms::WordsState::Broken);
        assert!(seen.rows.is_empty() && seen.dropped.is_empty() && seen.powers.is_empty());
    }
}

// Keep the signed row fixed while presenting a different version of its Memory record.
fn read_stored(stored: &StoredSlate, text: String) -> crate::forms::SlateSeen {
    use crate::{
        forms::{ReadAnswer, ReadArgs},
        kinds, verbs,
    };
    use core_pack_api::rows::{
        memory::{RecordBody, RecordId, Source, Writer, WriterClass, record_key},
        scope::{Place, level},
        store::Draft,
    };
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, stamp};

    let place = Place::whole_world(id("world"));
    let slate = id("slate");
    let stamp = stamp("signed");
    let record = RecordBody {
        text,
        fields: Default::default(),
        writer: Writer { id: stamp.who, class: WriterClass::Outside },
        source: Source::ToolOutput,
        level: level::PRIVATE,
        occurred: None,
    };
    let signed = Draft::in_form(slate_key(slate), kinds::SLATE, place, stored).unwrap();
    let words = Draft::new(record_key(RecordId(slate)), kinds::DESCRIPTION, place, encode(&record));
    let rows = Rows([signed.stamped(&stamp), words.stamped(&stamp)].into());
    let body = crate::body();
    let door = BodyAlone::new(&body, call_of_a_person(place, 1, Default::default()), rows, []);
    let output = door.call(&verbs::READ, encode(&ReadArgs::Slate { slate })).unwrap().output;
    let ReadAnswer::Slates(seen) = proofs_host::decode(&output) else { panic!("slates") };
    let [one] = seen.try_into().expect("one slate");
    one
}

#[test]
fn grant_slate_form_walker_covers_every_declared_verb() {
    let mut probe = core_pack_api::FormNames::default();
    crate::forms(&mut probe);
    probe.against(&crate::declaration()).unwrap();
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.4.0 9c4bb76ed968672f30ef728a94bff43e3a111d70655379c3614c004e0927ff6f");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
