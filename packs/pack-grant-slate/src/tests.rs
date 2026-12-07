//! The pure parts and the declaration: the drafter, the grammar, the delta. Each test proves a rule of an old file.

use crate::body::{SlateWords, StoredSlate, Words, checked, newest_accepted, own_reach};
use crate::charter::{self, compile, in_force};
use crate::declaration;
use crate::delta::{self, Unfit, check, diff, powers_widen, thing_widens};
use crate::draft::{DraftKeys, Rulings, draft};
use crate::forms::{ActorKind, CharterRow, DataClass, Description, Mode, Period, RowAsk, SlateRow, SlateState, Subject, Thing, Window};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::SetBy;
use proptest::prelude::*;

const TEST_SHAPE: Purpose = Purpose::new("slate.test.shape");

fn thing(name: &str, destroys: bool, sends: bool) -> Thing {
    Thing {
        name: name.into(),
        data_class: DataClass::Public,
        header_parameters: Vec::new(),
        read_only: !destroys && !sends,
        destroys,
        spends: false,
        sends_outward: sends,
        shape: Id::of(TEST_SHAPE, &[name.as_bytes()]),
        admitted_by_hand: false,
    }
}

fn described(actor: &str, things: Vec<Thing>) -> Description {
    Description { actor: Id::of(TEST_SHAPE, &[actor.as_bytes()]), kind: ActorKind::ToolServer, things, elicitation: false, powers: Vec::new() }
}

fn read_send_delete() -> Description {
    described("server-a", vec![thing("list", false, false), thing("send", false, true), thing("delete", true, false)])
}

fn accepted_with(actor: &str, mode: Option<Mode>) -> (Description, Vec<SlateRow>) {
    let d = described(actor, vec![thing("delete", true, false)]);
    let mut rows = draft(&d, &Rulings::default(), &DraftKeys::default());
    rows[0].mode = mode;
    (d, rows)
}

#[test]
fn the_declaration_has_a_stable_pin_and_two_risky_keys() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    let risky: Vec<_> = d.keys.iter().filter(|k| k.set_by == SetBy::Risky).map(|k| k.name.clone()).collect();
    assert_eq!(risky, vec![crate::keys::OFFER_NEVER_ASK, crate::keys::PRIVATE_CLASS_CEILING]);
}

#[test]
fn a_read_asks_when_unsure_and_a_send_and_a_delete_keep_their_class_mode() {
    let rows = draft(&read_send_delete(), &Rulings::default(), &DraftKeys::default());
    let modes: Vec<_> = rows.iter().map(|r| r.mode).collect();
    assert_eq!(modes, vec![Some(Mode::AskWhenUnsure), None, None]);
}

#[test]
fn a_stricter_answer_on_two_actors_and_over_half_shapes_the_draft() {
    let a = accepted_with("a", Some(Mode::NeverAllow));
    let b = accepted_with("b", Some(Mode::NeverAllow));
    let one = Rulings::count([(&a.0, a.1.as_slice())]);
    assert_eq!(draft(&read_send_delete(), &one, &DraftKeys::default())[2].mode, None, "one actor is not enough");
    let two = Rulings::count([(&a.0, a.1.as_slice()), (&b.0, b.1.as_slice())]);
    assert_eq!(draft(&read_send_delete(), &two, &DraftKeys::default())[2].mode, Some(Mode::NeverAllow));
    // Half is not more than half.
    let c = accepted_with("c", None);
    let d = accepted_with("d", None);
    let half = Rulings::count([(&a.0, a.1.as_slice()), (&b.0, b.1.as_slice()), (&c.0, c.1.as_slice()), (&d.0, d.1.as_slice())]);
    assert_eq!(draft(&read_send_delete(), &half, &DraftKeys::default())[2].mode, None);
}

#[test]
fn a_private_class_starts_at_the_public_ceiling() {
    let mut t = thing("profile", false, false);
    t.data_class = DataClass::Secret;
    let rows = draft(&described("a", vec![t]), &Rulings::default(), &DraftKeys::default());
    assert_eq!(rows[0].shown, DataClass::Public);
}

proptest! {
    /// SLATE-I5 and `slate.offer_never_ask`: with the key off, no draft proposes "always allow", whatever he answered.
    #[test]
    fn with_the_key_off_no_row_is_always_allow(n in 0u32..6, destroys in any::<bool>(), sends in any::<bool>()) {
        let accepted: Vec<_> = (0..n).map(|i| {
            let d = described(&format!("actor-{i}"), vec![thing("x", destroys, sends)]);
            let mut rows = draft(&d, &Rulings::default(), &DraftKeys::default());
            rows[0].mode = Some(Mode::AlwaysAllow);
            (d, rows)
        }).collect();
        let rulings = Rulings::count(accepted.iter().map(|(d, r)| (d, r.as_slice())));
        let rows = draft(&described("new", vec![thing("x", destroys, sends)]), &rulings, &DraftKeys::default());
        prop_assert!(rows.iter().all(|r| r.mode != Some(Mode::AlwaysAllow)));
        // Nor through the normal key of the default mode.
        let by_default = DraftKeys { default_mode: Mode::AlwaysAllow, ..DraftKeys::default() };
        let mut d = described("new", vec![thing("x", destroys, sends)]);
        d.elicitation = true;
        prop_assert!(draft(&d, &Rulings::default(), &by_default).iter().all(|r| r.mode != Some(Mode::AlwaysAllow)));
        let on = DraftKeys { offer_never_ask: true, ..DraftKeys::default() };
        let rows = draft(&described("new", vec![thing("x", destroys, sends)]), &rulings, &on);
        prop_assert_eq!(rows[0].mode == Some(Mode::AlwaysAllow), n >= 2);
    }

    /// The same text gives the same rows and hashes; CRLF reads as LF (the old compile's normalization).
    #[test]
    fn a_charter_compiles_the_same_twice(n in 1u64..1_000_000, crlf in any::<bool>()) {
        let text = format!("# limits\nnever delete\ncap {n} sends per day on email\nrate {n} per 60s on chat\n");
        let text = if crlf { text.replace('\n', "\r\n") } else { text };
        let a = compile(&text).unwrap();
        prop_assert_eq!(&a, &compile(&text).unwrap());
        prop_assert_eq!(a.text_hash, charter::text_hash(&text.replace("\r\n", "\n")));
    }

    /// A zero, a wildcard cap channel or an unknown word refuses the whole text with its line.
    #[test]
    fn a_line_outside_the_grammar_refuses_the_whole_text(line in prop::sample::select(vec![
        "cap 0 sends per day on email", "cap 5 sends per day on *", "rate 3 per 60 on chat", "never key",
        "cap spend 5 USD per year on card", "allow everything", "never send to", "cap spend 5 U$D per day on card",
    ])) {
        let issue = compile(&format!("never delete\n\n{line}\n")).unwrap_err();
        prop_assert_eq!(issue.line, 3);
    }

    /// SLATE-I3: the same or narrower carries, a wider thing asks again, a removed thing drops.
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
            4 => list.shape = Id::of(TEST_SHAPE, &[b"changed"]),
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
    let c = compile("cap spend 20 EUR per month on card\ncap 10 sends per 3600s on email\nnever send on chat").unwrap();
    assert_eq!(
        c.rows,
        vec![
            CharterRow::Never { channel: "chat".into(), verb: "send".into() },
            CharterRow::CapSends { count: 10, window: Window::Rolling { seconds: 3600 }, channel: "email".into() },
            CharterRow::CapSpend { amount: 20, unit: "EUR".into(), period: Period::Month, channel: "card".into() },
        ]
    );
}

/// FIX 8753: the rows are in force only while the stamp binds both hashes as they are now.
#[test]
fn a_changed_text_or_changed_rows_break_the_stamp() {
    let text = "never delete\n";
    let c = compile(text).unwrap();
    let stamp = Some((c.text_hash, c.rows_hash));
    assert!(in_force(stamp, text, &c.rows));
    assert!(!in_force(stamp, "never delete\nnever send\n", &c.rows));
    assert!(!in_force(stamp, text, &[CharterRow::Never { channel: "*".into(), verb: "send".into() }]));
    assert!(!in_force(None, text, &c.rows));
}

/// SLATE-I8: the actor a slate bounds does not accept it, nor does the agent or pack that proposed it under
/// another actor's id; a person who drafted in their own name for another actor may.
#[test]
fn neither_the_actor_a_slate_bounds_nor_the_agent_or_pack_that_proposed_it_accepts_it() {
    let id = |name: &str| Id::of(TEST_SHAPE, &[name.as_bytes()]);
    let d = read_send_delete();
    let slate = |proposed| StoredSlate {
        actor: d.actor,
        kind: d.kind,
        drafted_by: id("drafter"),
        proposed,
        description_hash: delta::description_hash(&d),
        rows_hash: delta::rows_hash(&[]),
        modes: Vec::new(),
        state: SlateState::Drafted,
        revises: None,
        powers_widened: false,
    };
    assert!(own_reach(&slate(false), d.actor));
    assert!(own_reach(&slate(true), id("drafter")));
    assert!(!own_reach(&slate(true), id("owner")));
    assert!(!own_reach(&slate(false), id("drafter")));
}

#[test]
fn a_description_past_a_ceiling_or_with_a_repeated_name_is_refused() {
    let mut d = read_send_delete();
    assert_eq!(check(&d), Ok(()));
    d.things.push(thing("list", false, false));
    assert_eq!(check(&d), Err(Unfit::DuplicateThing));
    d.things.pop();
    d.things[0].name = "n".repeat(crate::forms::bounds::NAME_BYTES + 1);
    assert_eq!(check(&d), Err(Unfit::TooLarge));
}

#[test]
fn the_hashes_follow_the_description_and_the_rows() {
    let d = read_send_delete();
    let mut e = d.clone();
    e.things[0].read_only = false;
    assert_ne!(delta::description_hash(&d), delta::description_hash(&e));
    let mut rows = draft(&d, &Rulings::default(), &DraftKeys::default());
    let before = delta::rows_hash(&rows);
    rows[0].mode = Some(Mode::AlwaysAsk);
    assert_ne!(before, delta::rows_hash(&rows));
}

/// The old `facets_widen`: a power the accepted description did not ask is a widening; fewer powers are not.
#[test]
fn a_new_power_widens_and_a_removed_one_does_not() {
    let mut old = read_send_delete();
    old.kind = ActorKind::Pack;
    old.powers = vec!["files.read".into(), "files.write".into()];
    let mut fewer = old.clone();
    fewer.powers.pop();
    assert!(!powers_widen(&old, &fewer));
    let mut more = old.clone();
    more.powers.push("files.delete".into());
    assert!(powers_widen(&old, &more));
}

/// Two accepted slates of one actor written in one millisecond: the one that revises the other is in force,
/// whichever id sorts later.
#[test]
fn of_two_accepted_slates_with_one_stamp_the_one_that_revises_the_other_is_in_force() {
    let id = |name: &str| Id::of(TEST_SHAPE, &[name.as_bytes()]);
    let d = read_send_delete();
    let slate = |revises| StoredSlate {
        actor: d.actor,
        kind: d.kind,
        drafted_by: id("drafter"),
        proposed: false,
        description_hash: delta::description_hash(&d),
        rows_hash: delta::rows_hash(&[]),
        modes: Vec::new(),
        state: SlateState::Accepted,
        revises,
        powers_widened: false,
    };
    let (low, high) = if id("one") < id("two") { (id("one"), id("two")) } else { (id("two"), id("one")) };
    // The later slate has the id that sorts first: the stamp and the id alone would keep the superseded one.
    let newest = newest_accepted(vec![(high, 7u64, (), slate(None)), (low, 7u64, (), slate(Some(high)))]);
    assert_eq!(newest.get(&d.actor).map(|(held, ..)| *held), Some(low));
    let newest = newest_accepted(vec![(low, 7u64, (), slate(Some(high))), (high, 7u64, (), slate(None)), (id("three"), 6u64, (), slate(None))]);
    assert_eq!(newest.get(&d.actor).map(|(held, ..)| *held), Some(low));
}

/// An erase of a charter takes its compiled rows, its lineage and an archive mark on it.
#[test]
fn a_charter_is_erased_with_its_rows_its_lineage_and_its_archive_mark() {
    use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE};
    let d = declaration();
    let charter = d.kinds.iter().find(|k| k.name == crate::kinds::CHARTER).expect("the charter is declared");
    assert_eq!(charter.erased_with, vec![crate::kinds::CHARTER_ROWS, KIND_LINEAGE, KIND_ARCHIVE_MARK]);
}

/// A slate's words are written as plain lines and read back whole, whatever bytes a caller put in a name; the
/// modes are not among them (the slate's row holds them).
#[test]
fn a_slates_words_are_plain_lines_that_read_back_whole() {
    use crate::body::SlateWords;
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
    let words = SlateWords { description: d, rows: rows.clone(), dropped: vec![Subject::Thing("gone\nthing".into()), Subject::Elicitation] };
    let text = crate::record::write(&words);
    assert_eq!(text.lines().count(), 2 + 1 + 2 + 3 + rows.len() + 2, "one thing a line: {text}");
    assert!(text.chars().all(|c| c == '\n' || c == '\t' || !c.is_control()), "plain text");
    let without_modes: Vec<SlateRow> = rows.into_iter().map(|r| SlateRow { mode: None, ..r }).collect();
    assert_eq!(crate::record::read(&text), Some(SlateWords { rows: without_modes, ..words }));
    assert_eq!(crate::record::read("actor\tzz"), None);
    assert_eq!(crate::record::read(&format!("{text}\nmode\talways allow")), None, "a line outside the form reads as no words");
}

/// A row his earlier answers shaped stores a reason that restates none of them; the line with the mode and the
/// count is worked out apart, for a read under `slate.read`.
#[test]
fn a_row_shaped_by_earlier_answers_stores_no_line_that_restates_them() {
    use crate::draft::{BY_EARLIER_ANSWERS, why_now};
    let listing = thing("list", false, false);
    let d = Description { actor: Id::of(TEST_SHAPE, &[b"actor"]), kind: ActorKind::ToolServer, things: vec![listing], elicitation: false, powers: Vec::new() };
    let asked = vec![SlateRow { mode: Some(Mode::AlwaysAsk), ..draft(&d, &Rulings::default(), &DraftKeys::default()).remove(0) }];
    let rulings = Rulings::count([(&d, asked.as_slice()), (&d, asked.as_slice())]);
    let row = draft(&d, &rulings, &DraftKeys::default()).remove(0);
    assert_eq!((row.mode, row.reason.as_str()), (Some(Mode::AlwaysAsk), BY_EARLIER_ANSWERS));
    let why = why_now(&d, &row.subject, &rulings, &DraftKeys::default()).expect("the answers still shape it");
    assert!(why.starts_with("you chose always ask") && why.ends_with("on 2 of 2 actors"), "{why}");
    assert_eq!(why_now(&d, &row.subject, &Rulings::default(), &DraftKeys::default()), None);
}

/// What arrives is data: both hashes are worked out again from the words read, the rows' with the modes of the
/// slate's row, and words that are not the ones the row binds read as broken.
#[test]
fn words_read_whole_only_when_both_hashes_worked_out_again_are_the_rows() {
    let d = read_send_delete();
    let mut rows = draft(&d, &Rulings::default(), &DraftKeys::default());
    // The Owner's edit: the mode is in the row of the slate, not in the words.
    (rows[1].mode, rows[1].changed_by_owner) = (Some(Mode::AlwaysAsk), true);
    let stored = StoredSlate {
        actor: d.actor,
        kind: d.kind,
        drafted_by: d.actor,
        proposed: false,
        description_hash: delta::description_hash(&d),
        rows_hash: delta::rows_hash(&rows),
        modes: rows.iter().map(|r| (r.mode, r.changed_by_owner)).collect(),
        state: SlateState::Accepted,
        revises: None,
        powers_widened: false,
    };
    let words = SlateWords { description: d, rows, dropped: Vec::new() };
    let through_the_record = crate::record::read(&crate::record::write(&words));
    assert!(matches!(checked(&stored, through_the_record), Words::Read(w) if w.description == words.description), "the words as written read whole");
    let mut another_thing = words.clone();
    another_thing.description.things[0].name = "wipe".into();
    let mut another_class = words.clone();
    another_class.rows[0].shown = DataClass::Secret;
    let mut a_row_fewer = words.clone();
    a_row_fewer.rows.pop();
    for other in [Some(another_thing), Some(another_class), Some(a_row_fewer), None] {
        assert!(matches!(checked(&stored, other.clone()), Words::Broken), "broken: {other:?}");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 0bac05d600052eac3096ac08032d0a104b8ed3e23e3f4d703aa4e6fbc69a3cc1");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
