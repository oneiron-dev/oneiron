//! The sentences of the gate (the brief's section 6) that pass on the core as it is, and the four every pack owes.
//! Sentence 2 and sentence 8 are NOT PASSED (G6; see NOTES.md): no test stands in for them.

use super::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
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
    owner_write(vault, verbs::ACCEPT, &AcceptArgs { slate: s.slate, description_hash: s.description_hash, rows_hash: s.rows_hash })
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
    let stale = AcceptArgs { slate: diffed.slate, description_hash: first.description_hash, rows_hash: diffed.rows_hash };
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &stale, home())).word, pack_grant_slate::words::HASH_DIFFERS);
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
    let own = AcceptArgs { slate: proposed.slate, description_hash: proposed.description_hash, rows_hash: proposed.rows_hash };
    // A member's write asks the Owner; once he confirms, the act runs and the body refuses it.
    vault.call_as(&agent.key, verbs::ACCEPT, &own, home());
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.iter().any(|r| r.word == pack_grant_slate::words::OWN_REACH), "the agent's own accept is refused for its own reach: {refusals:?}");
    let [seen] = slates(&mut vault, ReadArgs::Slate { slate: proposed.slate }).try_into().expect("one slate");
    assert_eq!(seen.state, SlateState::Drafted, "the agent's accept changed nothing");
    assert_eq!(accept(&mut vault, &proposed).state, SlateState::Accepted, "the Owner accepts it");
}

#[test]
fn a_charter_is_compiled_and_staged_and_a_change_after_the_yes_breaks_its_stamp() {
    let mut vault = with_slate();
    let agent = Id::of(TEST, &[b"own agent"]);
    let text = "never delete\ncap 10 sends per day on email\n";
    let compiled: CharterAnswer = owner_write(&mut vault, verbs::CHARTER_COMPILE, &CharterArgs { agent, text: text.into() });
    assert_eq!(compiled.rows, 2);
    let charter = |vault: &mut Vault| match vault.owner::<_, ReadAnswer>(verbs::READ, &ReadArgs::Charter { agent }, home()) {
        ReadAnswer::Charter(Some(c)) => c,
        other => panic!("the charter reads: {other:?}"),
    };
    assert!(!charter(&mut vault).in_force, "staged: not in force before the yes");
    let slate = draft_of(&mut vault, Description { actor: agent, kind: ActorKind::OwnAgent, things: Vec::new(), elicitation: false, powers: Vec::new() });
    accept(&mut vault, &slate);
    assert!(charter(&mut vault).in_force, "after the yes the compiled rows are in force");
    owner_write::<_, CharterAnswer>(&mut vault, verbs::CHARTER_COMPILE, &CharterArgs { agent, text: "never delete\ncap 20 sends per day on email\n".into() });
    assert!(!charter(&mut vault).in_force, "a changed text and rows break the stamp");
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
    assert!(!format!("{normal:?}").starts_with("Refused"), "the same agent may change a normal key (its change asks): {normal:?}");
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
    let compiled: CharterAnswer = owner_write(&mut vault, verbs::CHARTER_COMPILE, &CharterArgs { agent, text: "never quillfeather_send\n".into() });
    assert!(!vault.tables_holding(b"quillfeather").is_empty(), "the words are stored before the erase");
    vault.reopen();
    let off: Name = core_pack::verbs::SWITCH_OFF;
    done(vault.owner_answer(off.clone(), &pack_grant_slate::PACK, vault_place()), &off);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, compiled.charter), home());
    let holding = vault.tables_holding(b"quillfeather");
    assert!(holding.is_empty(), "rows that still hold the charter's words: {holding:?}");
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
    let mut wider = read_send_delete();
    wider.powers.push("files.read".into());
    let diffed: DiffAnswer = owner_write(&mut vault, verbs::DIFF, &DiffArgs { from: first.slate, description: wider });
    assert_eq!((diffed.state, diffed.powers_widened), (SlateState::Drafted, true));
}
