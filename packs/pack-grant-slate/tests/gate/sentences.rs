//! The sentences of the gate (the brief's section 6) that pass on the core as it is, and the four every pack owes.
//! Sentence 2 and sentence 8 are NOT PASSED (G6; see NOTES.md): no test stands in for them.

use super::*;
use core_pack_api::decls::grant::Holder;

fn draft_of(vault: &mut Vault, d: Description) -> SlateAnswer {
    owner_write(vault, verbs::DRAFT, &DraftArgs { description: d })
}

fn accept(vault: &mut Vault, s: &SlateAnswer) -> SlateAnswer {
    owner_write(vault, verbs::ACCEPT, &yes(s, None))
}

fn yes(s: &SlateAnswer, charter: Option<CharterYes>) -> AcceptArgs {
    AcceptArgs { slate: s.slate, description_hash: s.description_hash, rows_hash: s.rows_hash, charter }
}

fn charter_of(vault: &mut Vault, charter: Id) -> CharterSeen {
    match vault.owner::<_, ReadAnswer>(verbs::READ, &ReadArgs::Charter { charter }, home()) {
        ReadAnswer::Charter(Some(c)) => c,
        other => panic!("the charter reads: {other:?}"),
    }
}

fn compile(vault: &mut Vault, agent: Id, text: &str) -> CharterAnswer {
    owner_write(vault, verbs::CHARTER_COMPILE, &CharterArgs { agent, text: text.into() })
}

fn agent_slate(vault: &mut Vault, agent: Id) -> SlateAnswer {
    draft_of(vault, Description { actor: agent, kind: ActorKind::OwnAgent, things: Vec::new(), elicitation: false, powers: Vec::new() })
}

fn reviewed(c: &CharterAnswer) -> Option<CharterYes> {
    Some(CharterYes { charter: c.charter, text_hash: c.text_hash, rows_hash: c.rows_hash })
}

#[test]
fn an_agent_proposes_a_wider_row_for_itself_and_its_own_accept_is_refused() {
    let mut vault = with_slate();
    let agent = vault.let_in("agent", Some(home()));
    // The agent holds the accept, so its refusal is for its own reach and not for a missing power.
    vault.give(Holder::person(agent.person), None, &[verbs::ACCEPT], core_grant::Reach::At(home()));
    let mine = Description { actor: Holder::person(agent.person).id, kind: ActorKind::OwnAgent, things: vec![thing("send_message", false, true)], elicitation: false, powers: Vec::new() };
    let proposed: SlateAnswer = decode(&done(vault.call_as(&agent.key, verbs::DRAFT, &DraftArgs { description: mine }, home()), &verbs::DRAFT).0);
    assert_eq!(proposed.rows, 1);
    let own = yes(&proposed, None);
    // By the Owner's row this write asks him; once he confirms, the act runs and the body refuses it.
    vault.always_ask_for_reversible_work_of(agent.person);
    vault.call_as(&agent.key, verbs::ACCEPT, &own, home());
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.iter().any(|r| r.word == pack_grant_slate::words::OWN_REACH), "the agent's own accept is refused for its own reach: {refusals:?}");
    let [seen] = slates(&mut vault, ReadArgs::Slate { slate: proposed.slate }).try_into().expect("one slate");
    assert_eq!(seen.state, SlateState::Drafted, "the agent's accept changed nothing");
    assert_eq!(accept(&mut vault, &proposed).state, SlateState::Accepted, "the Owner accepts it");
}

/// Another hand than this pack's changes the charter's document: the core's own verb, called by the Owner.
fn edit_by_another_hand(vault: &mut Vault, charter: Id) {
    use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput};
    use core_pack_api::rows::memory::{EntityId, Source};
    let edit = EditDocumentInput { entity: EntityId(charter), offset: 0, remove: 0, insert: "never send\n".into(), source: Source::UserStated, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("plain data"), ..core_pack_api::ActInput::default() };
    done(vault.owner_frame(EDIT_DOCUMENT, frame, home()), &EDIT_DOCUMENT);
}

#[test]
fn slate_charter_compile_rejects_non_agent_and_accepts_live_agent() {
    let mut vault = with_slate();
    let text = "never delete\n";
    let human = vault.let_in("Human", Some(home())).person.0;
    for agent in [human, Id::of(TEST, &[b"unknown"])] {
        let args = CharterArgs {
            agent,
            text: text.into(),
        };
        let answer = vault.owner_answer(verbs::CHARTER_COMPILE, &args, home());
        assert_eq!(
            proofs_host::refused(answer).word,
            pack_grant_slate::words::CHARTER_UNREADABLE,
        );
    }

    let agent = vault.let_in_agent("Agent", Some(home())).person.0;
    let compiled = compile(&mut vault, agent, text);
    let seen = charter_of(&mut vault, compiled.charter);
    assert_eq!(seen.agent, agent);
    assert_eq!(seen.staged_text.as_deref(), Some(text));
}

/// Sentence 5: a compile stages a proposal and nothing is in force; the yes that names the charter and both
/// reviewed hashes stamps it; a change of the charter's document by another hand breaks the stamp (FIX 8753: the
/// stamp binds the document as it reads now).
#[test]
fn a_charter_is_staged_the_yes_stamps_it_and_a_change_of_its_document_by_another_hand_breaks_the_stamp() {
    let mut vault = with_slate();
    let agent = vault.let_in_agent("Agent", Some(home())).person.0;
    let first = compile(&mut vault, agent, "never delete\ncap 10 sends per day on email\n");
    assert_eq!(first.rows, 2);
    let seen = charter_of(&mut vault, first.charter);
    assert_eq!((seen.in_force, seen.staged.map(|b| b.rows_hash)), (None, Some(first.rows_hash)), "staged: nothing in force before the yes");
    let slate = agent_slate(&mut vault, agent);
    owner_write::<_, SlateAnswer>(&mut vault, verbs::ACCEPT, &yes(&slate, reviewed(&first)));
    let stamped = charter_of(&mut vault, first.charter);
    assert_eq!((stamped.in_force.as_ref().map(|b| b.rows.len()), &stamped.staged), (Some(2), &None), "after the yes the compiled rows are in force");
    edit_by_another_hand(&mut vault, first.charter);
    let after = charter_of(&mut vault, first.charter);
    assert_eq!((after.in_force, after.staged), (None, None), "the document is no longer the one the stamp bound");
}

/// Sentence 7 at Memory's own door. A slate's words are a record of Memory's, and a holder of Memory's read at
/// the place reads it with no `slate.read`: what an actor said of itself, in plain lines. What the Owner answered
/// before is not in it: no mode, and no line that restates his answers; `slate.read` works that line out.
#[test]
fn a_holder_of_memorys_read_with_no_slate_read_reads_none_of_the_owners_earlier_answers() {
    use core_gate::core_body::part_a::memory::{KindSelection, READ_BY_KIND, SeenRow};
    use core_pack_api::rows::memory::RecordBody;
    let mut vault = with_slate();
    let listing = |actor: &[u8]| Description { actor: Id::of(TEST, &[actor]), ..server(vec![thing("list_files", false, false)]) };
    for actor in [b"one".as_slice(), b"two"] {
        let s = draft_of(&mut vault, listing(actor));
        let edited: SlateAnswer = owner_write(&mut vault, verbs::EDIT, &EditArgs { slate: s.slate, rows_hash: s.rows_hash, changes: vec![(Subject::Thing("list_files".into()), Some(Mode::AlwaysAsk))] });
        accept(&mut vault, &edited);
    }
    // An earlier draft of the third actor, discarded by the next one: its record is archived.
    draft_of(&mut vault, listing(b"three"));
    let third = draft_of(&mut vault, listing(b"three"));
    let [seen] = slates(&mut vault, ReadArgs::Slate { slate: third.slate }).try_into().expect("one slate");
    assert_eq!(seen.rows[0].mode, Some(Mode::AlwaysAsk), "his earlier answers shaped the draft");
    assert!(seen.rows[0].reason.starts_with("you chose always ask") && seen.rows[0].reason.ends_with("on 2 of 2 actors"), "slate.read says why: {}", seen.rows[0].reason);
    let reader = vault.let_in("reader", None);
    vault.give(
        Holder::person(reader.person),
        None,
        &[Name::new("memory.read")],
        core_grant::Reach::At(home()),
    );
    let kind = KindSelection { kind: pack_grant_slate::kinds::DESCRIPTION, limit: 0 };
    let by_reader: Vec<SeenRow> = decode(&done(vault.call_as(&reader.key, READ_BY_KIND, &kind, home()), &READ_BY_KIND).0);
    let texts: Vec<String> = by_reader.iter().map(|s| s.row.read::<RecordBody>().expect("a record").text).collect();
    assert_eq!(texts.len(), 3, "Memory's reader reads the records of the three slates that stand, not the archived one");
    assert!(texts.iter().all(|t| t.lines().any(|line| line.starts_with("thing\tlist_files\tpublic\tread only\t"))), "plain lines, one thing a line: {texts:?}");
    assert!(texts.iter().all(|t| !t.contains("you chose") && !t.contains("always ask") && !t.contains("actors")), "none of his earlier answers: {texts:?}");
    // Nor does Memory's door give him the slates' own rows, where the modes are.
    use core_gate::core_body::part_a::memory::{READ_BY_PLACE, TableSelection};
    let table = TableSelection { table: pack_grant_slate::kinds::TABLE_SLATE, limit: 0 };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&table).expect("plain data"), ..core_pack_api::ActInput::default() };
    let answer = vault.call(Some(reader.key.clone()), READ_BY_PLACE, frame, home());
    let rows: Vec<SeenRow> = decode(&done(answer, &READ_BY_PLACE).0);
    assert!(rows.is_empty(), "Memory's read gives {} rows of the slate table", rows.len());
}

#[test]
fn a_slate_accepted_reads_the_same_once_after_a_close_a_reopen_and_a_tick() {
    let mut vault = with_slate();
    let s = draft_of(&mut vault, read_send_delete());
    accept(&mut vault, &s);
    let before = slates(&mut vault, ReadArgs::SlatesOf { actor: read_send_delete().actor });
    vault.close();
    vault.reopen();
    vault.ticks(1);
    let after = slates(&mut vault, ReadArgs::SlatesOf { actor: read_send_delete().actor });
    assert_eq!(after, before);
    assert_eq!(after.iter().filter(|s| s.state == SlateState::Accepted).count(), 1);
}

// Loss guarded: rows edited after review go live under the acceptor's old yes.
#[test]
fn an_accept_with_the_rows_hash_from_before_an_edit_is_refused() {
    use proofs_host::refused;
    let mut vault = with_slate();
    let drafted = draft_of(&mut vault, read_send_delete());
    let reviewed_rows = drafted.rows_hash;
    let edited: SlateAnswer = owner_write(&mut vault, verbs::EDIT, &EditArgs { slate: drafted.slate, rows_hash: reviewed_rows, changes: vec![(Subject::Thing("send_message".into()), Some(Mode::AlwaysAsk))] });
    assert_ne!(edited.rows_hash, reviewed_rows, "the edit changed the rows");
    let stale = AcceptArgs { slate: drafted.slate, description_hash: edited.description_hash, rows_hash: reviewed_rows, charter: None };
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &stale, home())).word, pack_grant_slate::words::HASH_DIFFERS, "the yes names rows the acceptor did not see");
    assert_eq!(accept(&mut vault, &edited).state, SlateState::Accepted, "a yes naming the rows as they stand still passes");
}

// Guards: a charter recompiled wider after review is not stamped in force on the old yes.
#[test]
fn a_charter_changed_between_the_review_and_the_yes_is_not_stamped() {
    let mut vault = with_slate();
    let agent = vault.let_in_agent("Agent", Some(home())).person.0;
    let reviewed_one = compile(&mut vault, agent, "never delete\n");
    let slate = agent_slate(&mut vault, agent);
    compile(&mut vault, agent, "never delete\nnever send\n");
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::ACCEPT, &yes(&slate, reviewed(&reviewed_one)), home())).word, pack_grant_slate::words::HASH_DIFFERS);
    assert_eq!(charter_of(&mut vault, reviewed_one.charter).in_force, None, "nothing was stamped");
}

#[test]
fn charter_compile_and_stamp_hash_agree_on_cr_before_crlf() {
    let text = "never delete\r\r\ncap 10 sends per day on email\r\r\n";
    let compiled = pack_grant_slate::charter::compile(text).expect("charter compiles");
    assert_eq!(compiled.text_hash, pack_grant_slate::charter::text_hash(text));
    assert!(pack_grant_slate::charter::in_force(
        Some((compiled.text_hash, compiled.rows_hash)),
        text,
        &compiled.rows,
    ));

    let mut vault = with_slate();
    let agent = vault.let_in_agent("Agent", Some(home())).person.0;
    let staged = compile(&mut vault, agent, text);
    assert_eq!(staged.text_hash, compiled.text_hash);
    let slate = agent_slate(&mut vault, agent);
    owner_write::<_, SlateAnswer>(&mut vault, verbs::ACCEPT, &yes(&slate, reviewed(&staged)));
    let stamped = charter_of(&mut vault, staged.charter);
    assert_eq!(
        (stamped.in_force.as_ref().map(|b| b.rows.len()), &stamped.staged),
        (Some(2), &None),
    );
}
