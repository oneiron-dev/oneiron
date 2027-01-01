use super::examples::*;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::scope::Place;
use pack_grant_slate::forms::*;
use pack_grant_slate::{body, charter, declaration, kinds, verbs, words};
use proofs_host::openings::at;
use proofs_host::{Build, Vault, decode, done, refused};

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn with_slate() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn draft(vault: &mut Vault, description: Description) -> SlateAnswer {
    vault.owner(verbs::DRAFT, &DraftArgs { description }, home())
}

fn edit(vault: &mut Vault, s: &SlateAnswer, thing: &str) -> SlateAnswer {
    let changes = vec![(Subject::Thing(thing.into()), Some(Mode::AlwaysAsk))];
    let args = EditArgs { slate: s.slate, rows_hash: s.rows_hash, changes };
    vault.owner(verbs::EDIT, &args, home())
}

fn yes(s: &SlateAnswer) -> AcceptArgs {
    AcceptArgs { slate: s.slate, description_hash: s.description_hash, rows_hash: s.rows_hash, charter: None }
}

fn accept(vault: &mut Vault, args: &AcceptArgs) {
    let accepted: SlateAnswer = vault.owner(verbs::ACCEPT, args, home());
    assert_eq!(accepted.state, SlateState::Accepted);
}

fn slates(vault: &mut Vault, args: ReadArgs) -> Vec<SlateSeen> {
    let ReadAnswer::Slates(seen) = vault.owner(verbs::READ, &args, home()) else { panic!("expected slates") };
    seen
}

fn seen(vault: &mut Vault, slate: Id) -> SlateSeen {
    let [one] = slates(vault, ReadArgs::Slate { slate }).try_into().expect("one slate");
    one
}

fn charter_of(vault: &mut Vault, charter: Id) -> CharterSeen {
    let args = ReadArgs::Charter { charter };
    let ReadAnswer::Charter(Some(seen)) = vault.owner(verbs::READ, &args, home()) else { panic!("expected charter") };
    seen
}

fn compile(vault: &mut Vault, agent: Id, text: &str) -> CharterAnswer {
    vault.owner(verbs::CHARTER_COMPILE, &CharterArgs { agent, text: text.into() }, home())
}

fn review(vault: &mut Vault, text: &str) -> (Id, CharterAnswer, AcceptArgs) {
    let actor = vault.let_in_agent("Agent", Some(home())).person.0;
    let compiled = compile(vault, actor, text);
    let slate = draft(vault, Description { actor, kind: ActorKind::OwnAgent, ..described("agent", vec![]) });
    let charter =
        CharterYes { charter: compiled.charter, text_hash: compiled.text_hash, rows_hash: compiled.rows_hash };
    (actor, compiled, AcceptArgs { charter: Some(charter), ..yes(&slate) })
}

#[test]
fn an_agent_proposes_a_wider_row_for_itself_and_its_own_accept_is_refused() {
    let mut vault = with_slate();
    let agent = vault.let_in("agent", Some(home()));

    // The refusal must follow the owner's confirmation of a caller who holds ACCEPT.
    vault.give(Holder::person(agent.person), None, &[verbs::ACCEPT], Reach::At(home()));
    let description = Description {
        actor: agent.person.0,
        kind: ActorKind::OwnAgent,
        ..described("agent", vec![thing("send_message", false, true)])
    };
    let proposed: SlateAnswer = vault.done_by(Some(agent.key), verbs::DRAFT, &DraftArgs { description }, home());
    assert_eq!(proposed.rows, 1);
    let own = yes(&proposed);
    vault.always_ask_for_reversible_work_of(agent.person);
    vault.call_as(&agent.key, verbs::ACCEPT, &own, home());
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.iter().any(|r| r.word == words::OWN_REACH), "{refusals:?}");
    assert_eq!(seen(&mut vault, proposed.slate).state, SlateState::Drafted);
    accept(&mut vault, &own);
}

#[test]
fn slate_charter_compile_rejects_non_agent_and_accepts_live_agent() {
    let mut vault = with_slate();
    let text = "never delete\n";
    let human = vault.let_in("Human", Some(home())).person.0;

    for agent in [human, id("unknown")] {
        let args = CharterArgs { agent, text: text.into() };
        let answer = vault.owner_answer(verbs::CHARTER_COMPILE, &args, home());
        assert_eq!(refused(answer).word, words::CHARTER_UNREADABLE);
    }

    let agent = vault.let_in_agent("Agent", Some(home())).person.0;
    let compiled = compile(&mut vault, agent, text);
    let seen = charter_of(&mut vault, compiled.charter);
    assert_eq!(seen.agent, agent);
    assert_eq!(seen.staged_text.as_deref(), Some(text));
}

#[test]
fn a_charter_is_staged_the_yes_stamps_it_and_a_change_of_its_document_by_another_hand_breaks_the_stamp() {
    use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput};
    use core_pack_api::rows::memory::{EntityId, Source};
    for text in
        ["never delete\ncap 10 sends per day on email\n", "never delete\r\r\ncap 10 sends per day on email\r\r\n"]
    {
        let compiled = charter::compile(text).unwrap();
        assert_eq!(compiled.text_hash, charter::text_hash(text));
        assert!(charter::in_force(Some((compiled.text_hash, compiled.rows_hash)), text, &compiled.rows));
        let mut vault = with_slate();
        let (_, first, args) = review(&mut vault, text);
        assert_eq!((first.rows, first.text_hash), (2, compiled.text_hash));
        let seen = charter_of(&mut vault, first.charter);
        assert_eq!((seen.in_force, seen.staged.map(|b| b.rows_hash)), (None, Some(first.rows_hash)));
        accept(&mut vault, &args);
        let stamped = charter_of(&mut vault, first.charter);
        assert_eq!(stamped.in_force.unwrap().rows, compiled.rows);
        assert_eq!(stamped.staged, None);
        let edit = EditDocumentInput {
            entity: EntityId(first.charter),
            offset: 0,
            remove: 0,
            insert: "never send\n".into(),
            source: Source::UserStated,
            written_from: vec![],
        };
        done(vault.owner_frame(EDIT_DOCUMENT, at(home(), &edit), home()), &EDIT_DOCUMENT);
        let after = charter_of(&mut vault, first.charter);
        assert_eq!((after.in_force, after.staged), (None, None));
    }
}

#[test]
fn a_holder_of_memorys_read_with_no_slate_read_reads_none_of_the_owners_earlier_answers() {
    use core_gate::core_body::part_a::memory::{KindSelection, READ_BY_KIND, READ_BY_PLACE, SeenRow, TableSelection};
    use core_pack_api::rows::memory::RecordBody;
    let mut vault = with_slate();
    let listing = |actor| described(actor, vec![thing("list_files", false, false)]);
    for actor in ["one", "two"] {
        let s = draft(&mut vault, listing(actor));
        let edited = edit(&mut vault, &s, "list_files");
        accept(&mut vault, &yes(&edited));
    }
    draft(&mut vault, listing("three"));
    let third = draft(&mut vault, listing("three"));
    let row = &seen(&mut vault, third.slate).rows[0];
    assert_eq!(row.mode, Some(Mode::AlwaysAsk));
    assert!(row.reason.starts_with("you chose always ask") && row.reason.ends_with("on 2 of 2 actors"));

    let reader = vault.let_in("reader", None);
    vault.give(Holder::person(reader.person), None, &[Name::new("memory.read")], Reach::At(home()));
    let kind = KindSelection { kind: kinds::DESCRIPTION, limit: 0 };
    let records: Vec<SeenRow> = vault.done_by(Some(reader.key), READ_BY_KIND, &kind, home());
    assert_eq!(records.len(), 3, "the superseded draft was archived");
    for record in records {
        let text = record.row.read::<RecordBody>().unwrap().text;
        assert!(text.lines().any(|line| line.starts_with("thing\tlist_files\tpublic\tread only\t")));
        for private in ["you chose", "always ask", "actors"] {
            assert!(!text.contains(private), "{text}");
        }
    }
    let table = TableSelection { table: kinds::TABLE_SLATE, limit: 0 };
    let answer = vault.call(Some(reader.key), READ_BY_PLACE, at(home(), &table), home());
    let rows: Vec<SeenRow> = decode(&done(answer, &READ_BY_PLACE).0);
    assert!(rows.is_empty());
}

#[test]
fn a_slate_accepted_reads_the_same_once_after_a_close_a_reopen_and_a_tick() {
    let mut vault = with_slate();
    let d = read_send_delete();
    let query = ReadArgs::SlatesOf { actor: d.actor };
    let slate = draft(&mut vault, d);
    accept(&mut vault, &yes(&slate));
    let before = slates(&mut vault, query.clone());
    vault.reopen();
    vault.ticks(1);
    let after = slates(&mut vault, query);
    assert_eq!(after, before);
    assert_eq!(after.iter().filter(|s| s.state == SlateState::Accepted).count(), 1);
}

#[test]
fn an_accept_with_the_rows_hash_from_before_an_edit_is_refused() {
    let mut vault = with_slate();
    let drafted = draft(&mut vault, read_send_delete());
    let edited = edit(&mut vault, &drafted, "send_message");
    assert_ne!(edited.rows_hash, drafted.rows_hash);
    let stale = AcceptArgs { rows_hash: drafted.rows_hash, ..yes(&edited) };
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &stale, home())).word, words::HASH_DIFFERS);
    assert_eq!(seen(&mut vault, drafted.slate).state, SlateState::Drafted);
    accept(&mut vault, &yes(&edited));
}

#[test]
fn a_charter_changed_between_the_review_and_the_yes_is_not_stamped() {
    let mut vault = with_slate();
    let (agent, reviewed, stale) = review(&mut vault, "never delete\n");
    let newer = compile(&mut vault, agent, "never delete\nnever send\n");
    assert_ne!(reviewed.rows_hash, newer.rows_hash);
    assert_eq!(refused(vault.owner_answer(verbs::ACCEPT, &stale, home())).word, words::HASH_DIFFERS);
    assert_eq!(charter_of(&mut vault, reviewed.charter).in_force, None);
}
