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
/// proposal changes between his review and his yes, and the yes is refused.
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
    // The proposal is compiled again after his review (the one hand that changes a proposal).
    compile(&mut vault, agent, "never delete\nnever send\n");
    let word = refused(vault.owner_answer(verbs::ACCEPT, &yes(&slate, reviewed(&reviewed_one)), home())).word;
    assert_eq!(word, pack_grant_slate::words::HASH_DIFFERS, "the charter is not the one he read");
    assert_eq!(charter_of(&mut vault, reviewed_one.charter).in_force, None, "nothing was stamped");
    let [waiting] = slates(&mut vault, ReadArgs::Slate { slate: slate.slate }).try_into().expect("one slate");
    assert_eq!(waiting.state, SlateState::Drafted, "the refused yes accepted nothing");
    // A yes that names no charter stamps none.
    accept(&mut vault, &slate);
    assert_eq!(charter_of(&mut vault, reviewed_one.charter).in_force, None);
}

/// A proposal waits BESIDE the text in force and a compile never writes the document: a stamp another hand broke
/// stays broken under a new compile, also of the very text that was stamped, until a yes. The charter's yes is a
/// door of its own (the old `lifecycle/charter_ops.rs`): on the agent's slate in force it stamps the charter and
/// leaves that slate and its rows as they stand.
#[test]
fn a_broken_stamp_is_not_in_force_under_a_new_compile_until_a_yes_which_leaves_the_slate_in_force_as_it_stands() {
    let mut vault = with_slate();
    let agent = Id::of(TEST, &[b"own agent"]);
    let first = compile(&mut vault, agent, "never delete\n");
    let slate = draft_of(&mut vault, Description { actor: agent, kind: ActorKind::OwnAgent, things: vec![thing("send_message", false, true)], elicitation: false, powers: Vec::new() });
    owner_write::<_, SlateAnswer>(&mut vault, verbs::ACCEPT, &yes(&slate, reviewed(&first)));
    let in_force = slates(&mut vault, ReadArgs::SlatesOf { actor: agent });
    assert_eq!(in_force.iter().map(|s| (s.state, s.rows.len())).collect::<Vec<_>>(), vec![(SlateState::Accepted, 1)]);
    edit_by_another_hand(&mut vault, first.charter);
    let second = compile(&mut vault, agent, "never delete\n");
    let waiting = charter_of(&mut vault, first.charter);
    assert_eq!(waiting.in_force, None, "a compile puts no broken stamp back in force");
    assert_eq!((waiting.staged.map(|b| b.rows_hash), waiting.staged_text.as_deref()), (Some(second.rows_hash), Some("never delete\n")));
    let kept: SlateAnswer = owner_write(&mut vault, verbs::ACCEPT, &yes(&slate, reviewed(&second)));
    assert_eq!(kept.state, SlateState::Accepted);
    let stamped = charter_of(&mut vault, first.charter);
    assert_eq!((stamped.in_force.map(|b| b.rows_hash), stamped.staged), (Some(second.rows_hash), None), "the yes stamps the text he reviewed over the other hand's");
    assert_eq!(slates(&mut vault, ReadArgs::SlatesOf { actor: agent }), in_force, "no fresh draft and no empty slate: the slate in force stands");
}

/// The old `discard_connector_charter`: the Owner declines a proposal; the rows in force and the document stand.
#[test]
fn the_owner_declines_a_staged_charter_and_the_rows_in_force_stand() {
    let mut vault = with_slate();
    let agent = Id::of(TEST, &[b"own agent"]);
    let first = compile(&mut vault, agent, "never delete\n");
    let slate = agent_slate(&mut vault, agent);
    owner_write::<_, SlateAnswer>(&mut vault, verbs::ACCEPT, &yes(&slate, reviewed(&first)));
    let second = compile(&mut vault, agent, "never delete\nnever send\n");
    let declined: SlateAnswer = owner_write(&mut vault, verbs::DISCARD, &SlateRef { slate: second.charter });
    assert_eq!((declined.state, declined.rows_hash, declined.rows), (SlateState::Discarded, second.rows_hash, 2));
    let after = charter_of(&mut vault, first.charter);
    assert_eq!((after.in_force.map(|b| b.rows_hash), after.staged, after.staged_text), (Some(first.rows_hash), None, None));
    assert_eq!(refused(vault.owner_answer(verbs::DISCARD, &SlateRef { slate: second.charter }, home())).word, pack_grant_slate::words::NO_SUCH_SLATE, "nothing waits any more");
}

/// A draft discards only its own drafter's earlier drafts: a member who drafts for the same actor does not take
/// away the slate the Owner reviews, and his yes on one ends the others.
#[test]
fn a_member_drafts_while_the_owners_draft_waits_and_the_owners_yes_still_passes() {
    let mut vault = with_slate();
    let mine = draft_of(&mut vault, read_send_delete());
    let member = vault.let_in("member", Some(home()));
    let theirs: SlateAnswer = decode(&done(vault.call_as(&member.key, verbs::DRAFT, &DraftArgs { description: read_send_delete() }, home()), &verbs::DRAFT).0);
    assert_eq!(accept(&mut vault, &mine).state, SlateState::Accepted, "the member's draft did not discard the Owner's");
    // The yes on one slate ends the actor's other drafts: the member's is discarded, its record archived.
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &yes(&theirs, None), home())).word, pack_grant_slate::words::NOT_DRAFTED);
    let read: Vec<_> = slates(&mut vault, ReadArgs::SlatesOf { actor: read_send_delete().actor }).into_iter().map(|s| (s.slate, s.state)).collect();
    assert_eq!(read, vec![(mine.slate, SlateState::Accepted)], "a discarded slate is read no more");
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
    vault.always_ask_for_reversible_work_of(agent.person);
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
    vault.give(Holder::person(reader.person), None, &[Name::new("memory.read")], proofs_reach(home()));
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

/// Sentence 7, its second half (SLATE-CR-2): a charter and a slate are rows about an AGENT of the vault. With this
/// pack's body switched off, the Owner's erase of the agent takes its charter (the entity with its document, the
/// stamped rows, the staged block) and its accepted slate (the record of its words and the slate's row: the only
/// source of the Owner's earlier answers about it). A tool server is no person: its slate goes with nothing and
/// stands. Proved by a scan of every stored row, after asserting where the words sit.
#[test]
fn with_the_pack_switched_off_an_erase_of_an_agent_takes_its_charter_and_its_slate_and_a_tool_servers_slate_stands() {
    let mut vault = with_slate();
    let agent = Holder::person(vault.let_in_agent("Scout", Some(home())).person).id;
    let stamped = compile(&mut vault, agent, "never quillagent_send\n");
    let described = Description { actor: agent, kind: ActorKind::OwnAgent, things: vec![thing("quillagent_tool", false, true)], elicitation: false, powers: Vec::new() };
    let slate = draft_of(&mut vault, described);
    owner_write::<_, SlateAnswer>(&mut vault, verbs::ACCEPT, &yes(&slate, reviewed(&stamped)));
    let staged = compile(&mut vault, agent, "never quillagent_pay\n");
    assert_eq!(staged.charter, stamped.charter, "one charter for the agent at the place: a stamped block and a staged one");
    draft_of(&mut vault, server(vec![thing("quillserver_tool", false, false)]));
    let held = vault.tables_holding(b"quillagent");
    vault.reopen();
    for (table, what) in [("slate.charter_rows", "the stamped and the staged block"), ("slate.description", "the record of the slate's words"), ("memory.document", "the charter's document")] {
        assert!(held.iter().any(|t| t.contains(table)), "{what} holds the agent's words before the erase: {held:?}");
    }
    let slates_of = |vault: &mut Vault| vault.stored_rows().into_iter().filter(|(k, _)| k.table == pack_grant_slate::kinds::TABLE_SLATE).count();
    assert_eq!(slates_of(&mut vault), 2);
    vault.reopen();
    switch_off(&mut vault);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, agent), vault_place());
    let holding = vault.tables_holding(b"quillagent");
    assert!(holding.is_empty(), "rows that still hold the erased agent's charter or slate: {holding:?}");
    vault.reopen();
    assert!(!vault.tables_holding(b"quillserver").is_empty(), "the tool server's slate, about no person, stands");
    vault.reopen();
    assert_eq!(slates_of(&mut vault), 1, "the agent's slate row went with its record; the tool server's stands");
}

/// The writer's rule (core page 09, item 5): an AGENT of the vault compiles its own charter (written as an agent's,
/// the door's proved class) and the Owner's yes stamps it: the stamp is done, its text written under the label of
/// the writer who stamps (Memory refuses `Generated` from a human), with the Owner's id.
#[test]
fn an_agents_own_charter_is_stamped_by_the_owners_yes_under_the_label_of_the_writer_who_stamps() {
    use core_pack_api::rows::memory::{EntityId, Source, Writer};
    let mut vault = with_slate();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let agent = Holder::person(scout.person).id;
    vault.give(Holder::person(scout.person), None, &[verbs::CHARTER_COMPILE], proofs_reach(home()));
    let text = "never quillagent_send\n";
    vault.call_as(&scout.key, verbs::CHARTER_COMPILE, &CharterArgs { agent, text: text.into() }, home());
    vault.confirm_every_open_ask();
    let staged: Vec<RowKey> = vault.stored_rows().into_iter().map(|(k, _)| k).filter(|k| k.table == pack_grant_slate::kinds::TABLE_CHARTER_ROWS).collect();
    vault.reopen();
    let [key] = staged.as_slice() else { panic!("the agent's compile staged one block: {staged:?}") };
    let charter = Id::from_stored(key.key.strip_suffix(b"/staged").expect("a staged block")).expect("keyed under the charter's id");
    let compiled = pack_grant_slate::charter::compile(text).expect("in the grammar");
    let reviewed = CharterYes { charter, text_hash: compiled.text_hash, rows_hash: compiled.rows_hash };
    let slate = agent_slate(&mut vault, agent);
    owner_write::<_, SlateAnswer>(&mut vault, verbs::ACCEPT, &yes(&slate, Some(reviewed)));
    let edits: Vec<(EntityId, usize, usize, String, Writer, Source)> = vault.rows_of(&Name::new("memory.document"));
    vault.reopen();
    let stamped: Vec<(Id, Source)> = edits.into_iter().filter(|e| e.3.contains("quillagent")).map(|e| (e.4.id, e.5)).collect();
    let owner = Holder::person(vault.owner_person()).id;
    assert_eq!(stamped, vec![(owner, Source::UserStated)], "the Owner's yes writes the text he reviewed, as his");
    assert!(charter_of(&mut vault, charter).in_force.is_some(), "the agent's charter is in force after the yes");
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
    // An earlier draft, discarded by the next one: its record is archived, and an erase still takes all of it.
    let early = draft_of(&mut vault, described.clone());
    described.things.push(thing("quillfeather_first", false, false));
    let first = draft_of(&mut vault, described.clone());
    let edited: SlateAnswer = owner_write(&mut vault, verbs::EDIT, &EditArgs { slate: first.slate, rows_hash: first.rows_hash, changes: vec![(Subject::Thing("quillfeather_tool".into()), Some(Mode::AlwaysAsk))] });
    accept(&mut vault, &edited);
    described.things.push(thing("quillfeather_second", true, false));
    let revision: DiffAnswer = owner_write(&mut vault, verbs::DIFF, &DiffArgs { from: first.slate, description: described });
    let rows_of_slates = |vault: &mut Vault| vault.stored_rows().into_iter().filter(|(k, _)| k.table == pack_grant_slate::kinds::TABLE_SLATE).count();
    assert_eq!(rows_of_slates(&mut vault), 3);
    assert!(!vault.tables_holding(b"quillfeather").is_empty(), "the words are stored before the erase");
    vault.reopen();
    switch_off(&mut vault);
    for slate in [early.slate, first.slate, revision.slate] {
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

/// A slate is of (actor, place): a draft for the same actor at another place leaves this place's draft staged, and
/// the yes at one place ends no draft at the other.
#[test]
fn a_draft_and_a_yes_at_another_place_leave_this_places_draft_of_the_actor_staged() {
    let mut vault = with_slate();
    let here = draft_of(&mut vault, read_send_delete());
    let there: SlateAnswer = decode(&done(vault.owner_answer(verbs::DRAFT, &DraftArgs { description: read_send_delete() }, elsewhere()), &verbs::DRAFT).0);
    assert_ne!(here.slate, there.slate);
    let accepted_there: SlateAnswer = decode(&done(vault.owner_answer(verbs::ACCEPT, &yes(&there, None), elsewhere()), &verbs::ACCEPT).0);
    assert_eq!(accepted_there.state, SlateState::Accepted);
    assert_eq!(accept(&mut vault, &here).state, SlateState::Accepted, "the draft here stayed staged through the draft and the yes there");
}

fn ended<A: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, verb: Name, args: &A) -> (O, Option<Name>) {
    let (output, receipt) = done(vault.owner_answer(verb.clone(), args, home()), &verb);
    (decode(&output), receipt.word)
}

/// The brief's receipt words: each done write ends its receipt in the word of what it did.
#[test]
fn each_done_write_ends_its_receipt_in_the_word_of_what_it_did() {
    use pack_grant_slate::receipts;
    let mut vault = with_slate();
    let (drafted, word): (SlateAnswer, _) = ended(&mut vault, verbs::DRAFT, &DraftArgs { description: read_send_delete() });
    assert_eq!(word, Some(receipts::DRAFTED));
    let change = EditArgs { slate: drafted.slate, rows_hash: drafted.rows_hash, changes: vec![(Subject::Thing("list_files".into()), Some(Mode::AlwaysAsk))] };
    let (edited, word): (SlateAnswer, _) = ended(&mut vault, verbs::EDIT, &change);
    assert_eq!(word, Some(receipts::EDITED));
    let (_, word): (SlateAnswer, _) = ended(&mut vault, verbs::ACCEPT, &yes(&edited, None));
    assert_eq!(word, Some(receipts::ACCEPTED));
    let (same, word): (DiffAnswer, _) = ended(&mut vault, verbs::DIFF, &DiffArgs { from: edited.slate, description: read_send_delete() });
    assert_eq!(word, Some(receipts::CARRIED));
    let mut next = read_send_delete();
    next.things.remove(2);
    let (narrowed, word): (DiffAnswer, _) = ended(&mut vault, verbs::DIFF, &DiffArgs { from: same.slate, description: next.clone() });
    assert_eq!(word, Some(receipts::DROPPED));
    next.things.push(thing("rename_file", false, false));
    let (wider, word): (DiffAnswer, _) = ended(&mut vault, verbs::DIFF, &DiffArgs { from: narrowed.slate, description: next });
    assert_eq!(word, Some(receipts::ASKED_AGAIN));
    let (_, word): (CharterAnswer, _) = ended(&mut vault, verbs::CHARTER_COMPILE, &CharterArgs { agent: Id::of(TEST, &[b"own agent"]), text: "never delete\n".into() });
    assert_eq!(word, Some(receipts::COMPILED));
    let (_, word): (SlateAnswer, _) = ended(&mut vault, verbs::DISCARD, &SlateRef { slate: wider.slate });
    assert_eq!(word, None, "the brief names no word for a discard");
}

/// The frame of a call of one of Memory's own verbs at the test's place.
fn memorys_frame<A: serde::Serialize>(args: &A) -> core_pack_api::ActInput {
    core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(args).expect("plain data"), ..core_pack_api::ActInput::default() }
}

/// A call by another hand than this pack's: done at once, or held for the Owner's ask, confirmed and run.
fn done_or_confirmed(vault: &mut Vault, answer: CallAnswer) {
    match answer {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => {
            vault.answer_the_one_open_ask();
            let (_, refusals) = vault.ticks_and_refusals(8);
            assert!(refusals.is_empty(), "the act ran after the ask: {refusals:?}");
        }
        other => panic!("the call is done or held: {other:?}"),
    }
}

/// The text of a slate's record, as the Owner reads it at Memory's door.
fn record_text(vault: &mut Vault, slate: Id) -> String {
    use core_gate::core_body::part_a::memory::{KindSelection, READ_BY_KIND, SeenRow};
    use core_pack_api::rows::memory::RecordBody;
    let kind = KindSelection { kind: pack_grant_slate::kinds::DESCRIPTION, limit: 0 };
    let rows: Vec<SeenRow> = vault.owner(READ_BY_KIND, &kind, home());
    let row = rows.into_iter().find(|s| s.key == record_key(RecordId(slate))).expect("the slate's record");
    row.row.read::<RecordBody>().expect("a record").text
}

/// The yes binds two hashes, and the words under them are a record of Memory's that Memory's own verbs reach. A
/// redaction puts another text of the record's form (another thing) in place: the hashes are worked out again at
/// every read, the slate reads broken, nothing of it is in force, no diff is based on it and no yes passes on it.
#[test]
fn a_record_redacted_by_another_hand_under_the_yes_reads_as_a_broken_slate_that_gives_nothing() {
    use core_gate::core_body::part_a::memory::{REDACT, Redaction};
    let mut vault = with_slate();
    let first = draft_of(&mut vault, read_send_delete());
    accept(&mut vault, &first);
    let waiting = draft_of(&mut vault, Description { actor: Id::of(TEST, &[b"two"]), ..read_send_delete() });
    for slate in [first.slate, waiting.slate] {
        let text = record_text(&mut vault, slate).replace("list_files", "wipe_every_file");
        assert!(text.contains("wipe_every_file"));
        let answer = vault.owner_frame(REDACT, memorys_frame(&Redaction { key: record_key(RecordId(slate)), text }), home());
        done_or_confirmed(&mut vault, answer);
    }
    let [seen] = slates(&mut vault, ReadArgs::Slate { slate: first.slate }).try_into().expect("one slate");
    assert_eq!((seen.words, seen.rows.len(), seen.rows_hash), (WordsState::Broken, 0, first.rows_hash), "the slate reads broken and gives no row");
    let word = refused(vault.owner_answer(verbs::DIFF, &DiffArgs { from: first.slate, description: read_send_delete() }, home())).word;
    assert_eq!(word, pack_grant_slate::words::HASH_DIFFERS, "no diff is based on a broken slate");
    assert_eq!(vault.owner::<_, ReadAnswer>(verbs::READ, &ReadArgs::Rulings, home()), ReadAnswer::Rulings(Vec::new()), "none of its answers count");
    // The yes on the drafted slate names the hashes he read; the words under them are others now.
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &yes(&waiting, None), home())).word, pack_grant_slate::words::HASH_DIFFERS);
}

/// The ROW is the slate. A member archives the record of a slate in force through Memory's own verb: the slate is
/// still read, by its row, and says that its words are not at hand; it stays in force; a diff from it, and a yes
/// on a drafted slate whose words he can no longer read, are refused with the declared word.
#[test]
fn a_member_archives_the_record_of_a_slate_in_force_and_the_slate_still_reads_by_its_row() {
    use core_gate::core_body::part_a::memory::ARCHIVE;
    let mut vault = with_slate();
    let first = draft_of(&mut vault, read_send_delete());
    accept(&mut vault, &first);
    let waiting = draft_of(&mut vault, Description { actor: Id::of(TEST, &[b"two"]), ..read_send_delete() });
    let member = vault.let_in("member", Some(home()));
    for slate in [first.slate, waiting.slate] {
        let answer = vault.call(Some(member.key.clone()), ARCHIVE, memorys_frame(&record_key(RecordId(slate))), home());
        done_or_confirmed(&mut vault, answer);
    }
    let of_actor = slates(&mut vault, ReadArgs::SlatesOf { actor: read_send_delete().actor });
    let shown: Vec<_> = of_actor.iter().map(|s| (s.slate, s.state, s.words, s.description_hash, s.rows_hash, s.rows.len())).collect();
    assert_eq!(shown, vec![(first.slate, SlateState::Accepted, WordsState::NotAtHand, first.description_hash, first.rows_hash, 0)], "shown by its row, in force");
    assert_eq!(slates(&mut vault, ReadArgs::Slate { slate: first.slate }), of_actor);
    let word = refused(vault.owner_answer(verbs::DIFF, &DiffArgs { from: first.slate, description: read_send_delete() }, home())).word;
    assert_eq!(word, pack_grant_slate::words::WORDS_NOT_AT_HAND, "the slate is the base still (not `not_accepted`), and no diff is made from words not read");
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &yes(&waiting, None), home())).word, pack_grant_slate::words::WORDS_NOT_AT_HAND);
}

/// An actor of another kind is another actor to bound: a diff that changes a tool server into an own agent, its
/// things unchanged, is asked again and never written accepted; the slate in force stands until the yes.
#[test]
fn a_diff_whose_kind_differs_from_its_bases_is_asked_again() {
    let mut vault = with_slate();
    let first = draft_of(&mut vault, read_send_delete());
    accept(&mut vault, &first);
    let as_agent = Description { kind: ActorKind::OwnAgent, ..read_send_delete() };
    let diffed: DiffAnswer = owner_write(&mut vault, verbs::DIFF, &DiffArgs { from: first.slate, description: as_agent });
    assert_eq!((diffed.state, diffed.asked_again, diffed.dropped, diffed.powers_widened), (SlateState::Drafted, 0, 0, false), "nothing widened but the kind");
    let [kept] = slates(&mut vault, ReadArgs::Slate { slate: first.slate }).try_into().expect("one slate");
    assert_eq!((kept.state, kept.kind), (SlateState::Accepted, ActorKind::ToolServer));
}

/// A decline of a proposal and a compile delete the only copy of a proposal's text: both verbs say so.
#[test]
fn the_decline_and_the_compile_declare_that_they_lose_a_proposals_text_for_good() {
    use core_pack_api::decls::setting::Loss;
    use core_pack_api::{Access, Undo};
    let declared = declaration();
    for verb in [verbs::DISCARD, verbs::CHARTER_COMPILE] {
        let decl = declared.verbs.iter().find(|v| v.name == verb).expect("declared");
        assert!(matches!(&decl.access, Access::Write { undo: Undo::OneWay, .. }), "{verb} says it is one-way: {:?}", decl.access);
        assert_eq!(decl.losses, vec![Loss::DataWithNoCopy], "{verb} names the loss");
    }
}

/// The twin of the archived slate: a member archives a stamped charter's entity through Memory's own verb. The
/// blocks are the charter: it is still read, its stamped rows stay in force, and the read says that its document
/// is not at hand.
#[test]
fn a_member_archives_a_stamped_charters_entity_and_its_rows_stay_in_force() {
    use core_gate::core_body::part_a::memory::ARCHIVE;
    let mut vault = with_slate();
    let agent = Id::of(TEST, &[b"own agent"]);
    let first = compile(&mut vault, agent, "never delete\n");
    let slate = agent_slate(&mut vault, agent);
    owner_write::<_, SlateAnswer>(&mut vault, verbs::ACCEPT, &yes(&slate, reviewed(&first)));
    let member = vault.let_in("member", Some(home()));
    let answer = vault.call(Some(member.key.clone()), ARCHIVE, memorys_frame(&RowKey::by_id(TABLE_ENTITY, first.charter)), home());
    done_or_confirmed(&mut vault, answer);
    let seen = charter_of(&mut vault, first.charter);
    assert_eq!((seen.in_force.map(|b| b.rows_hash), seen.document), (Some(first.rows_hash), WordsState::NotAtHand));
}
