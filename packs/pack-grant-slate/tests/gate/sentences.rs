//! The sentences of the gate (the brief's section 6) that pass on the core as it is, and the four every pack owes.
//! Sentence 2 and sentence 8 are NOT PASSED (G6; see NOTES.md): no test stands in for them.

use super::*;
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, TABLE_ENTITY, record_key};
use core_pack_api::rows::store::RowKey;
use pack_grant_slate::keys;
use proofs_host::refused;
use std::collections::BTreeSet;

/// The keys of the stored rows of the core's tables of Grants, mode rows, Settings and lines.
fn bounding_rows(vault: &mut Vault) -> BTreeSet<(String, Vec<u8>)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows
        .into_iter()
        // `grant.nonce` is the replay guard of a call's proof, written by every call: no Grant.
        .filter(|(k, _)| ["grant.", "checkin.", "setting.", "line."].iter().any(|p| k.table.as_str().starts_with(p)) && k.table.as_str() != "grant.nonce")
        .map(|(k, _)| (k.table.as_str().to_string(), k.key))
        .collect()
}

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
fn a_description_with_a_read_a_send_and_a_delete_is_drafted_and_nothing_is_granted() {
    let mut vault = with_slate();
    // A close and a reopen write rows of their own: the count starts after one.
    bounding_rows(&mut vault);
    let before = bounding_rows(&mut vault);
    let drafted = draft_of(&mut vault, read_send_delete());
    assert_eq!((drafted.state, drafted.rows), (SlateState::Drafted, 3));
    let [seen] = slates(&mut vault, ReadArgs::Slate { slate: drafted.slate }).try_into().expect("one slate");
    let modes: Vec<_> = seen.rows.iter().map(|r| r.mode).collect();
    assert_eq!(modes, vec![Some(Mode::AskWhenUnsure), None, None], "the read asks when unsure; the send and the delete keep their class");
    assert_eq!((seen.description_hash, seen.rows_hash), (drafted.description_hash, drafted.rows_hash));
    assert_eq!(bounding_rows(&mut vault), before, "no Grant, mode row, Setting value or line was written by the draft");
}

#[test]
fn a_fourth_thing_asks_alone_a_removed_one_drops_and_an_accept_of_the_old_hash_is_refused() {
    let mut vault = with_slate();
    let first = draft_of(&mut vault, read_send_delete());
    accept(&mut vault, &first);
    let mut next = read_send_delete();
    next.things.remove(2);
    next.things[1].sends_outward = false; // narrower: the send now only reads
    next.things[1].read_only = true;
    next.things.push(thing("rename_file", false, false));
    let diffed: DiffAnswer = owner_write(&mut vault, verbs::DIFF, &DiffArgs { from: first.slate, description: next });
    assert_eq!((diffed.asked_again, diffed.carried, diffed.dropped), (1, 2, 1));
    let [seen] = slates(&mut vault, ReadArgs::Slate { slate: diffed.slate }).try_into().expect("one slate");
    let asked: Vec<_> = seen.rows.iter().filter(|r| r.ask == RowAsk::AskedAgain).map(|r| r.subject.clone()).collect();
    assert_eq!(asked, vec![Subject::Thing("rename_file".into())], "only the fourth thing is asked");
    // FIX 11677: while the wider slate waits for the yes, the accepted one stands.
    let [kept] = slates(&mut vault, ReadArgs::Slate { slate: first.slate }).try_into().expect("one slate");
    assert_eq!(kept.state, SlateState::Accepted);
    let stale = AcceptArgs { slate: diffed.slate, description_hash: first.description_hash, rows_hash: diffed.rows_hash, charter: None };
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &stale, home())).word, pack_grant_slate::words::HASH_DIFFERS);
}

/// One staged slate (the old `lifecycle/staged_slate.rs`; FIX 988, FIX 9304): the description drifts again while a
/// draft waits, and a late yes on the earlier draft, with that draft's own true hashes, is refused.
#[test]
fn a_newer_draft_or_diff_makes_the_older_draft_of_that_actor_unacceptable() {
    let mut vault = with_slate();
    let early = draft_of(&mut vault, read_send_delete());
    let mut drifted = read_send_delete();
    drifted.things.push(thing("rename_file", false, false));
    let late = draft_of(&mut vault, drifted.clone());
    let word = |vault: &mut Vault, s: &SlateAnswer| refused(vault.owner_answer(verbs::ACCEPT, &yes(s, None), home())).word;
    assert_eq!(word(&mut vault, &early), pack_grant_slate::words::NOT_DRAFTED, "the earlier draft is no longer staged");
    accept(&mut vault, &late);
    drifted.things.push(thing("move_file", true, false));
    let wider: DiffAnswer = owner_write(&mut vault, verbs::DIFF, &DiffArgs { from: late.slate, description: drifted.clone() });
    drifted.things.push(thing("share_file", false, true));
    let widest: DiffAnswer = owner_write(&mut vault, verbs::DIFF, &DiffArgs { from: late.slate, description: drifted });
    assert_eq!((wider.state, widest.state), (SlateState::Drafted, SlateState::Drafted));
    let earlier = SlateAnswer { slate: wider.slate, state: wider.state, description_hash: wider.description_hash, rows_hash: wider.rows_hash, rows: 5 };
    assert_eq!(word(&mut vault, &earlier), pack_grant_slate::words::NOT_DRAFTED, "the earlier diff is no longer staged");
    let states: Vec<_> = slates(&mut vault, ReadArgs::SlatesOf { actor: read_send_delete().actor }).into_iter().filter(|s| s.state == SlateState::Drafted).map(|s| s.slate).collect();
    assert_eq!(states, vec![widest.slate], "one staged slate for the actor");
}

#[test]
fn an_agent_proposes_a_wider_row_for_itself_and_its_own_accept_is_refused() {
    let mut vault = with_slate();
    let agent = vault.let_in("agent", Some(home()));
    // The agent holds the accept, so its refusal is for its own reach and not for a missing power.
    vault.give(Holder::person(agent.person), None, &[verbs::ACCEPT], proofs_reach(home()));
    let mine = Description { actor: Holder::person(agent.person).id, kind: ActorKind::OwnAgent, things: vec![thing("send_message", false, true)], elicitation: false, powers: Vec::new() };
    let proposed: SlateAnswer = decode(&done(vault.call_as(&agent.key, verbs::DRAFT, &DraftArgs { description: mine }, home()), &verbs::DRAFT).0);
    assert_eq!(proposed.rows, 1);
    let own = yes(&proposed, None);
    // A member's write asks the Owner; once he confirms, the act runs and the body refuses it.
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

/// Sentence 5: a compile stages a proposal and nothing is in force; the yes that names the charter and both
/// reviewed hashes stamps it; a change of the charter's document by another hand breaks the stamp (FIX 8753: the
/// stamp binds the document as it reads now).
#[test]
fn a_charter_is_staged_the_yes_stamps_it_and_a_change_of_its_document_by_another_hand_breaks_the_stamp() {
    let mut vault = with_slate();
    let agent = Id::of(TEST, &[b"own agent"]);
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

/// The old `lifecycle/charter_ops.rs`: a proposal never changes enforcement. A compile over a stamped charter
/// waits beside the rows in force, and they stand.
// NOT PASSED on the core as merged (SLATE-CR-7): the Gate refuses a body's second put of an entity that names no
// source (`gate.not_your_table`, for Memory's own expectation of the entity's lineage row), so no charter is
// compiled twice. It passed before that merge.
#[test]
fn a_new_compile_waits_beside_the_stamped_rows_and_changes_none_in_force() {
    let mut vault = with_slate();
    let agent = Id::of(TEST, &[b"own agent"]);
    let first = compile(&mut vault, agent, "never delete\ncap 10 sends per day on email\n");
    let slate = agent_slate(&mut vault, agent);
    owner_write::<_, SlateAnswer>(&mut vault, verbs::ACCEPT, &yes(&slate, reviewed(&first)));
    let stamped = charter_of(&mut vault, first.charter);
    let second = compile(&mut vault, agent, "never delete\ncap 20 sends per day on email\n");
    assert_eq!(second.charter, first.charter, "one charter for the agent at the place");
    let after = charter_of(&mut vault, first.charter);
    assert_eq!(after.in_force, stamped.in_force, "the stamped rows stand under a new proposal");
    assert_eq!(after.staged.map(|b| (b.text_hash, b.rows_hash)), Some((second.text_hash, second.rows_hash)));
    // The yes on the hashes he reviewed first is refused: the staged charter is another now (FIX 8682).
    let again = agent_slate(&mut vault, agent);
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &yes(&again, reviewed(&first)), home())).word, pack_grant_slate::words::HASH_DIFFERS);
}

/// The old `lifecycle/charter_ops.rs`, FIX 8682: the yes names both hashes he reviewed and stamps nothing else. The
/// charter's text changes between his review and his yes, and the yes is refused.
#[test]
fn a_charter_changed_between_the_review_and_the_yes_is_not_stamped() {
    let mut vault = with_slate();
    let agent = Id::of(TEST, &[b"own agent"]);
    let reviewed_one = compile(&mut vault, agent, "never delete\n");
    let slate = agent_slate(&mut vault, agent);
    // A yes on another agent's slate stamps no charter of this one, and a yes that names other hashes none.
    let other = agent_slate(&mut vault, Id::of(TEST, &[b"another agent"]));
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &yes(&other, reviewed(&reviewed_one)), home())).word, pack_grant_slate::words::NO_SUCH_SLATE);
    let other_hashes = Some(CharterYes { charter: reviewed_one.charter, text_hash: reviewed_one.rows_hash, rows_hash: reviewed_one.rows_hash });
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &yes(&slate, other_hashes), home())).word, pack_grant_slate::words::HASH_DIFFERS);
    edit_by_another_hand(&mut vault, reviewed_one.charter);
    let word = refused(vault.owner_answer(verbs::ACCEPT, &yes(&slate, reviewed(&reviewed_one)), home())).word;
    assert_eq!(word, pack_grant_slate::words::HASH_DIFFERS, "the charter is not the one he read");
    assert_eq!(charter_of(&mut vault, reviewed_one.charter).in_force, None, "nothing was stamped");
    let [waiting] = slates(&mut vault, ReadArgs::Slate { slate: slate.slate }).try_into().expect("one slate");
    assert_eq!(waiting.state, SlateState::Drafted, "the refused yes accepted nothing");
    // A yes that names no charter stamps none.
    accept(&mut vault, &slate);
    assert_eq!(charter_of(&mut vault, reviewed_one.charter).in_force, None);
}

#[test]
fn with_the_key_at_its_default_no_draft_proposes_never_ask_and_an_agent_cannot_switch_it() {
    let mut vault = with_slate();
    // Whatever he answered before: two actors accepted at "always allow".
    for actor in [b"one".as_slice(), b"two"] {
        let d = Description { actor: Id::of(TEST, &[actor]), ..server(vec![thing("list_files", false, false)]) };
        let s = draft_of(&mut vault, d);
        let edited: SlateAnswer = owner_write(&mut vault, verbs::EDIT, &EditArgs { slate: s.slate, rows_hash: s.rows_hash, changes: vec![(Subject::Thing("list_files".into()), Some(Mode::AlwaysAllow))] });
        accept(&mut vault, &edited);
    }
    let mut private = thing("read_profile", false, false);
    private.data_class = DataClass::Secret;
    let s = draft_of(&mut vault, server(vec![thing("list_files", false, false), private]));
    let [seen] = slates(&mut vault, ReadArgs::Slate { slate: s.slate }).try_into().expect("one slate");
    assert!(seen.rows.iter().all(|r| r.mode != Some(Mode::AlwaysAllow)), "no row proposes never ask: {:?}", seen.rows);
    assert_eq!(seen.rows[1].shown, DataClass::Public, "a private class starts at the public ceiling");
    // The agent holds the power to set Settings, so its refusal is for the key's mark and not for a missing power.
    let agent = vault.let_in("agent", Some(home()));
    vault.give(Holder::person(agent.person), None, &[core_gate::core_body::part_a::setting::SET], proofs_reach(vault_place()));
    let normal = vault.set(Some(agent.key), keys::RULINGS_MIN_ACTORS, Value::Int(3));
    assert!(matches!(normal, CallAnswer::Held { .. }), "the same agent may change a normal key, and its change asks: {normal:?}");
    let word = refused(vault.set(Some(agent.key), keys::OFFER_NEVER_ASK, Value::Bool(true))).word;
    assert_eq!(word.as_str(), "setting.risky_needs_owner", "refused for the key's mark, not for a missing power");
}

#[test]
fn a_member_who_holds_no_slate_read_at_the_place_reads_no_slate() {
    let mut vault = with_slate();
    draft_of(&mut vault, read_send_delete());
    assert_eq!(slates(&mut vault, ReadArgs::SlatesOf { actor: read_send_delete().actor }).len(), 1, "the Owner sees the slate");
    let outsider = vault.let_in("outsider", None);
    let word = refused(vault.call_as(&outsider.key, verbs::READ, &ReadArgs::SlatesOf { actor: read_send_delete().actor }, home())).word;
    assert_eq!(word.as_str(), "grant.missing_power", "refused by the Gate for slate.read, not by the body");
    // A member who holds slate.read at another place sees nothing of this one.
    let other = vault.let_in("other", Some(elsewhere()));
    let answer = decode::<ReadAnswer>(&done(vault.call_as(&other.key, verbs::READ, &ReadArgs::SlatesOf { actor: read_send_delete().actor }, elsewhere()), &verbs::READ).0);
    assert_eq!(answer, ReadAnswer::Slates(Vec::new()));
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

#[test]
fn with_the_pack_switched_off_an_erase_of_a_charter_leaves_none_of_its_words() {
    let mut vault = with_slate();
    let agent = Id::of(TEST, &[b"own agent"]);
    let compiled = compile(&mut vault, agent, "never quillfeather_send\n");
    let slate = agent_slate(&mut vault, agent);
    owner_write::<_, SlateAnswer>(&mut vault, verbs::ACCEPT, &yes(&slate, reviewed(&compiled)));
    let staged = compile(&mut vault, Id::of(TEST, &[b"another agent"]), "never quillfeather_pay\n");
    assert!(!vault.tables_holding(b"quillfeather").is_empty(), "the words are stored before the erase");
    vault.reopen();
    switch_off(&mut vault);
    for charter in [compiled.charter, staged.charter] {
        vault.erase(&RowKey::by_id(TABLE_ENTITY, charter), home());
    }
    let holding = vault.tables_holding(b"quillfeather");
    assert!(holding.is_empty(), "rows that still hold the charter's words, in force or staged: {holding:?}");
}

fn switch_off(vault: &mut Vault) {
    let off = core_pack::verbs::SWITCH_OFF;
    done(vault.owner_answer(off.clone(), &pack_grant_slate::PACK, vault_place()), &off);
}

/// An erase leaves nothing of a slate: its words are a record of Memory's and its row goes with that record, with
/// this pack's body switched off. Proved by a scan of every stored row.
#[test]
fn with_the_pack_switched_off_an_erase_of_a_slate_leaves_no_word_and_no_row_of_it() {
    let mut vault = with_slate();
    let mut described = server(vec![thing("quillfeather_tool", false, true)]);
    described.kind = ActorKind::Pack;
    described.powers = vec!["quillfeather.power".into()];
    let first = draft_of(&mut vault, described.clone());
    let edited: SlateAnswer = owner_write(&mut vault, verbs::EDIT, &EditArgs { slate: first.slate, rows_hash: first.rows_hash, changes: vec![(Subject::Thing("quillfeather_tool".into()), Some(Mode::AlwaysAsk))] });
    accept(&mut vault, &edited);
    described.things.push(thing("quillfeather_second", true, false));
    let revision: DiffAnswer = owner_write(&mut vault, verbs::DIFF, &DiffArgs { from: first.slate, description: described });
    let rows_of_slates = |vault: &mut Vault| vault.stored_rows().into_iter().filter(|(k, _)| k.table == pack_grant_slate::kinds::TABLE_SLATE).count();
    assert_eq!(rows_of_slates(&mut vault), 2);
    assert!(!vault.tables_holding(b"quillfeather").is_empty(), "the words are stored before the erase");
    vault.reopen();
    switch_off(&mut vault);
    for slate in [first.slate, revision.slate] {
        vault.erase(&record_key(RecordId(slate)), home());
    }
    let holding = vault.tables_holding(b"quillfeather");
    assert!(holding.is_empty(), "rows that still hold the slates' words: {holding:?}");
    assert_eq!(rows_of_slates(&mut vault), 0, "no row of a slate stays");
}

fn proofs_reach(place: Place) -> core_grant::Reach {
    core_grant::Reach::At(place)
}

/// FIX 8681, FIX 6041: a drift that only narrows (a removed thing, a send that now only reads) stands under the yes
/// already given; a drift that widens waits for a new one.
#[test]
fn a_drift_that_reaches_no_further_stands_under_the_yes_already_given() {
    let mut vault = with_slate();
    let first = draft_of(&mut vault, read_send_delete());
    accept(&mut vault, &first);
    let mut narrower = read_send_delete();
    narrower.things.remove(2);
    let diffed: DiffAnswer = owner_write(&mut vault, verbs::DIFF, &DiffArgs { from: first.slate, description: narrower });
    assert_eq!((diffed.state, diffed.asked_again, diffed.dropped), (SlateState::Accepted, 0, 1));
    // The base of a diff is the slate in force, found by the body: the old wide slate is superseded, and a diff
    // from it would bring its rows back on the caller's word.
    let mut wider = read_send_delete();
    wider.powers.push("files.read".into());
    let from_old = DiffArgs { from: first.slate, description: wider.clone() };
    assert_eq!(refused(vault.owner_answer(verbs::DIFF, &from_old, home())).word, pack_grant_slate::words::NOT_NEWEST);
    let widened: DiffAnswer = owner_write(&mut vault, verbs::DIFF, &DiffArgs { from: diffed.slate, description: wider });
    assert_eq!((widened.state, widened.powers_widened, widened.asked_again), (SlateState::Drafted, true, 1), "the delete he dropped is asked again");
    // An actor with no accepted slate has no base.
    let stranger = Description { actor: Id::of(TEST, &[b"a stranger"]), ..read_send_delete() };
    assert_eq!(refused(vault.owner_answer(verbs::DIFF, &DiffArgs { from: first.slate, description: stranger }, home())).word, pack_grant_slate::words::NOT_ACCEPTED);
}
