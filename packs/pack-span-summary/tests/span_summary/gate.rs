//! The sentences of the gate, through the base host with the set-up of `proofs-host`.

use super::stand_ins::{self, NOTE_PUT, NotePut, TURN_POST, TurnPosted, note_key, turn_key};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Place, level};
use pack_span_summary::forms::{CoversShown, RequestAsked, Requested, Span, State, SummaryNamed, SummaryRead};
use pack_span_summary::{declaration, kinds, verbs};
use core_pack_api::rows::memory::{TABLE_ENTITY};
use proofs_host::{Build, Vault, refused};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("summary.test"), &[b"home"]))
}

fn session(name: &str) -> Id {
    Id::of(Purpose::new("summary.test"), &[name.as_bytes()])
}

/// A rooted vault with the summary pack, the test packs in the place of talk and notes, the REAL `model-routing`
/// and the stand-in outside writer behind it (with no catalogue, so no offer, unless `with_writer`); each installed
/// with the core's verb and one tick.
pub fn vault(with_writer: bool) -> (Vault, Arc<AtomicUsize>) {
    vault_whose_writer(with_writer, false)
}

/// The same vault; with `asks` the writer's call is held for an ask before it is made.
fn vault_whose_writer(offers: bool, asks: bool) -> (Vault, Arc<AtomicUsize>) {
    let (talk, talk_body) = stand_ins::talk();
    let (notes, notes_body) = stand_ins::notes();
    let (writer, calls) = stand_ins::writer::body(asks);
    let hub = pack_model_routing::declaration();
    let build = Build::default().with_pack(talk.clone(), talk_body).with_pack(notes.clone(), notes_body).with_pack(hub.clone(), pack_model_routing::body()).with_pack(stand_ins::writer::declaration(asks), writer).with_pack(declaration(), pack_span_summary::body());
    let mut vault = Vault::open(build);
    for pack in [talk, notes, hub, stand_ins::writer::declaration(asks), declaration()] {
        vault.install(&pack);
    }
    // As pack-tagging's tests do: the catalogue in both places of the tests and at the vault's level, where the
    // hub's report of what the filler serves runs.
    for place in [home(), elsewhere(), core_vault::log::log_place()].into_iter().filter(|_| offers) {
        stand_ins::writer::catalogue_at(&mut vault, place);
    }
    // A day on: the hub's job `model.here.report` asks the filler what it serves (its answer is not kept), and
    // only then does `model.generate.unkept` walk to its offer, as the hub's own tests of that verb do.
    if offers {
        let ticked = vault.tick_after(24 * 3_600_000);
        assert!(ticked.refused.is_empty(), "the hub's report ran: {:?}", ticked.refused);
    }
    (vault, calls)
}

pub fn post(vault: &mut Vault, session: Id, text: &str) -> Id {
    vault.owner(TURN_POST, &TurnPosted { session, text: text.into(), summary_reply: false, level: level::PRIVATE }, home())
}

fn request(span: Span) -> RequestAsked {
    RequestAsked { span, purpose: "recap".into() }
}

/// The ids of every summary stored, read from the stored rows.
fn summaries(vault: &mut Vault) -> Vec<Id> {
    let found = vault.stored_rows().into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == kinds::SPAN).filter_map(|(key, _)| Id::from_stored(&key.key)).collect();
    vault.reopen();
    found
}

/// The Owner's request, held at the writer's call (money leaving asks first) and confirmed by him: the summary.
fn landed(vault: &mut Vault, asked: &RequestAsked) -> Id {
    let answer = vault.owner_answer(verbs::REQUEST, asked, home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let found = summaries(vault);
    let [summary] = found.as_slice() else { panic!("one summary stands: {found:?}") };
    *summary
}

fn read(vault: &mut Vault, summary: Id) -> SummaryRead {
    vault.owner(verbs::READ, &SummaryNamed { summary }, home())
}

#[test]
fn a_cover_edited_after_the_landing_marks_the_summary_stale() {
    let (mut vault, _) = vault(true);
    let note: Id = vault.owner(NOTE_PUT, &NotePut { name: "garden".into(), text: "The roses need water.".into() }, home());
    let summary = landed(&mut vault, &request(Span::Notes { notes: vec![note] }));
    assert!(!read(&mut vault, summary).stale);
    let _: Id = vault.owner(NOTE_PUT, &NotePut { name: "garden".into(), text: "The roses had rain.".into() }, home());
    assert!(read(&mut vault, summary).stale, "the summary reads stale after a cover was edited");
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary }, home());
    assert_eq!(covers.covers.len(), 1);
    assert_eq!(covers.covers[0].key, note_key(note));
    assert!(!covers.covers[0].stands);
}


/// A world Bob does not reach.
fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("summary.test"), &[b"elsewhere"]))
}

use pack_span_summary::forms::{Status};

#[test]
fn after_a_close_a_reopen_and_a_tick_one_summary_stands_for_the_span() {
    let (mut vault, calls) = vault(true);
    let s = session("reopen");
    post(&mut vault, s, "Before the close.");
    let asked = request(Span::Session { session: s });
    let summary = landed(&mut vault, &asked);
    vault.close();
    vault.reopen();
    vault.ticks_and_refusals(4);
    let again: Requested = vault.owner(verbs::REQUEST, &asked, home());
    assert_eq!(again, Requested::Unchanged { summary });
    assert_eq!(summaries(&mut vault), vec![summary], "one summary stands for the span");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let status: Status = vault.owner(verbs::STATUS, &SummaryNamed { summary }, home());
    assert_eq!(status.state, Some(State::Landed));
}

/// What every pack owes: a reader who holds the power in another place is not given a summary of this one by its id.
#[test]
fn a_member_with_the_power_in_another_place_is_not_given_a_summary_of_this_place_by_its_id() {
    let (mut vault, _) = vault(true);
    let s = session("other place");
    post(&mut vault, s, "A line at home.");
    let summary = landed(&mut vault, &request(Span::Session { session: s }));
    let carol = vault.let_in("Carol", Some(elsewhere()));
    for verb in [verbs::READ, verbs::STATUS, verbs::COVERS] {
        let refusal = refused(vault.call_as(&carol.key, verb.clone(), &SummaryNamed { summary }, elsewhere()));
        assert_eq!(refusal.word, pack_span_summary::words::NO_SUCH_SUMMARY, "{verb} at another place");
    }
    let refusal = refused(vault.call_as(&carol.key, verbs::READ, &SummaryNamed { summary }, home()));
    assert_ne!(refusal.word, pack_span_summary::words::NO_SUCH_SUMMARY, "at this place Carol holds no power: refused before the body runs ({})", refusal.word);
}

/// The one set-up tried for sentence 5 (a reader who may not read one cover): a SEALED turn of the Owner's. No
/// request reads a sealed turn, the Owner's own included, so it is no cover and its words reach no writer; the
/// summary is written from the open turn alone, and a member reads it. Sentence 5 itself stays NOT PROVED: no
/// summary is composed over a row one of its readers may not read.
#[test]
fn a_sealed_turn_of_the_owners_is_no_cover_of_a_summary_and_only_the_open_turn_is_shown_to_the_writer() {
    let (mut vault, calls) = vault(true);
    let bob = vault.let_in("Bob", Some(home()));
    let s = session("sealed");
    let open = post(&mut vault, s, "An open turn about larkspur.");
    let _sealed: Id = vault.owner(TURN_POST, &TurnPosted { session: s, text: "A sealed turn about foxglove.".into(), summary_reply: false, level: level::SEALED }, home());
    let summary = landed(&mut vault, &request(Span::Session { session: s }));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary }, home());
    assert_eq!(covers.covers.iter().map(|c| c.key.clone()).collect::<Vec<_>>(), vec![turn_key(open)], "the Owner's own request covers the open turn alone");
    let bobs: SummaryRead = vault.done_by(Some(bob.key), verbs::READ, &SummaryNamed { summary }, home());
    assert_eq!(bobs.text.map(|text| text.lines().count()), Some(1), "the writer was shown one record, and the member reads its one line");
}

/// A period does not land over an arc that no longer stands for its sessions: while a session below an arc changed,
/// and while that session's summary was made again and the arc was not, the period is refused; made again in
/// order (session, arc), the period is made again from the new arc.
#[test]
fn a_period_is_refused_while_an_arc_in_it_is_stale_and_is_made_again_once_the_session_and_the_arc_were_made_again() {
    use core_pack_api::rows::scope::Moment;
    let (mut vault, calls) = vault(true);
    let (a, b) = (session("stale a"), session("stale b"));
    post(&mut vault, a, "Friday: the kiln was lit.");
    post(&mut vault, b, "Saturday: the kiln cooled.");
    let (arc, period) = (request(Span::Arc { sessions: vec![a, b] }), request(Span::Period { from: Moment(0), until: Moment(u64::MAX) }));
    for asked in [request(Span::Session { session: a }), request(Span::Session { session: b }), arc.clone(), period.clone()] {
        let answer = vault.owner_answer(verbs::REQUEST, &asked, home());
        vault.done_or_confirmed(answer, &verbs::REQUEST);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 4, "two sessions, the arc and the period were composed");
    // A turn added to a session: the arc above it is owed, and the period is refused before any writer is called.
    post(&mut vault, a, "Friday night: a pot cracked.");
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &period, home()));
    assert_eq!(refusal.word, pack_span_summary::words::SPAN_UNKNOWN, "a session below an arc of the period changed: {}", refusal.why);
    // The session's summary is made again: the arc was written from the summary as it was, so it is stale.
    let answer = vault.owner_answer(verbs::REQUEST, &request(Span::Session { session: a }), home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &period, home()));
    assert_eq!(refusal.word, pack_span_summary::words::SPAN_UNKNOWN, "an arc of the period is stale: {}", refusal.why);
    assert_eq!(calls.load(Ordering::SeqCst), 5, "no writer was called for a refused period");
    let answer = vault.owner_answer(verbs::REQUEST, &arc, home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let again: Requested = vault.owner(verbs::REQUEST, &period, home());
    assert!(matches!(again, Requested::Landed { .. }), "the period is made again from the arc made again: {again:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 7);
}

// Guards against a machine edit replacing a person's standing edit while keeping the person's-edit mark.
#[test]
fn an_edit_by_a_machine_is_refused_with_summary_persons_edit_stands_while_a_persons_edit_stands_and_the_persons_words_stay() {
    use core_grant::Reach;
    use core_pack_api::decls::grant::powers;
    use pack_span_summary::forms::{Changed, EditAsked};

    let (mut vault, _) = vault(true);
    let note: Id = vault.owner(NOTE_PUT, &NotePut { name: "gate".into(), text: "The garden gate squeaks.".into() }, home());
    let summary = landed(&mut vault, &request(Span::Notes { notes: vec![note] }));
    let _: Changed = vault.owner(verbs::EDIT, &EditAsked { summary, text: "My own words on the gate.".into() }, home());
    vault.never_ask_for_reversible_work();
    let mut second = vault.pair_a_second_machine();
    let machine = second.this_machine();
    vault.give(machine, None, &[verbs::EDIT.clone(), verbs::READ.clone(), powers::READ], Reach::Vault);
    vault.give_a_full_copy(&mut second);
    let refusal = refused(second.as_this_machine(verbs::EDIT.clone(), &EditAsked { summary, text: "A machine's words on the gate.".into() }, home()));
    assert_eq!(refusal.word, pack_span_summary::words::PERSONS_EDIT_STANDS, "the machine's edit over a person's edit: {}", refusal.why);
    let (shown, _) = proofs_host::done(second.as_this_machine(verbs::READ.clone(), &SummaryNamed { summary }, home()), &verbs::READ);
    assert_eq!(proofs_host::decode::<SummaryRead>(&shown).text.as_deref(), Some("My own words on the gate."), "the person's words stand");
    assert!(second.tables_holding(b"A machine's words").is_empty(), "and the machine's words are stored nowhere");
}
