//! The sentences of the pack's gate (the brief, section 6), one test per sentence, named as the sentence.

use crate::set_up::{a_note, create, elsewhere, home, register_brief, vault};
use pack_notes::forms::{BriefView, FindArgs, ListArgs, NoteFound, NoteNamed, NoteSeen, NoteState, Status};
use pack_notes::{verbs, words};
use proofs_host::refused;

fn find(words: &str) -> FindArgs {
    FindArgs { words: words.into(), kind: None, count: None }
}

/// Sentence 1, without "as the first version of its document": a body is given no version today (G37-DOOR).
#[test]
fn notes_create_writes_one_note_with_its_text_and_calls_no_model_and_no_other_pack_and_notes_find_finds_it_by_a_word_of_its_body_and_a_second_and_a_third_note_in_the_same_place_land_too() {
    let mut vault = vault();
    let (output, receipt) = proofs_host::done(vault.owner_answer(verbs::CREATE, &a_note("observation", "Garden", "the heirloom tomatoes ripen in august"), home()), &verbs::CREATE);
    let first = proofs_host::decode::<pack_notes::forms::Created>(&output).note;
    // "No call of a model and of no other pack", on the act's own receipt: no model made its words, it is a step
    // of no other act, and its commit changed the note's rows of Memory's and no row of a pack (another's or this
    // pack's own tables).
    assert!(receipt.made_with.is_none(), "no model answered in the act: {:?}", receipt.made_with);
    assert!(receipt.outer.is_none(), "the create is no step of another act");
    // "No other pack" ALSO rests on the source: a body reaches another pack's verb with `call_verb` or `call_port`
    // and needs no line of its declaration for the first; the pack's source holds one such call, in its reads and of
    // its own `notes.locked_access.record`. This test does not read every receipt of the vault for one that names
    // this call as its `outer`.
    let tables: std::collections::BTreeSet<&str> = receipt.changed.iter().map(|key| key.table.as_str()).collect();
    assert!(tables.iter().all(|table| ["memory.", "gate.", "grant."].iter().any(|core| table.starts_with(core))), "beside the Gate's own rows of every call (its call row, the caller's nonce) the commit holds rows of Memory's and of no pack: {tables:?}");
    let entities: Vec<_> = receipt.changed.iter().filter(|key| key.table == core_pack_api::rows::memory::TABLE_ENTITY).collect();
    assert_eq!(entities, vec![&crate::set_up::note_key(first)], "one note, and no other entity");
    let view: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note: first }, home());
    // NOT PROVED HERE: "as the first version of its document". A body is given no read at a version today
    // (need G37-DOOR), so `view.version` is none and nothing can be said of it.
    assert_eq!((view.text.as_str(), view.note.title.as_str(), view.note.kind.as_str(), view.note.status), ("the heirloom tomatoes ripen in august", "Garden", "observation", Status::Active));
    let found: Vec<NoteFound> = vault.owner(verbs::FIND, &find("heirloom"), home());
    assert_eq!(found.iter().map(|f| f.note.note).collect::<Vec<_>>(), vec![first], "found by a word of its body");
    let second = create(&mut vault, "observation", "Garden", "the beans climb the fence", home());
    let third = create(&mut vault, "research", "Soil", "compost warms the beds", home());
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.iter().map(|n| n.note).collect::<Vec<_>>(), vec![third, second, first], "three notes in one place, the newest first; two carry one title");
    let beans: Vec<NoteFound> = vault.owner(verbs::FIND, &find("beans"), home());
    assert_eq!(beans.iter().map(|f| f.note.note).collect::<Vec<_>>(), vec![second]);
    // A note with no text at all is a note: it reads as an empty text, not as a note that is not there.
    let empty = create(&mut vault, "observation", "Later", "", home());
    let view: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note: empty }, home());
    assert_eq!(view.text, "");
    let unknown = refused(vault.owner_answer(verbs::CREATE, &a_note("brief", "Plan", "a brief before its kind is registered"), home()));
    assert_eq!(unknown.word, words::KIND_UNKNOWN, "{unknown}");
    register_brief(&mut vault, home());
    let brief = create(&mut vault, "brief", "Plan", "a brief of the registered kind", home());
    let briefs: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs { kind: Some("brief".into()), ..ListArgs::default() }, home());
    assert_eq!(briefs.iter().map(|n| n.note).collect::<Vec<_>>(), vec![brief]);
}

/// Sentence 7.
#[test]
fn a_second_reader_who_may_not_see_the_notes_place_gets_nothing_from_notes_list_notes_find_and_notes_brief_view_and_a_note_with_no_usable_placement_matches_no_selection() {
    let mut vault = vault();
    let note = create(&mut vault, "observation", "Garden", "the heirloom tomatoes ripen in august", home());
    // In the same place without the power: refused by the Gate before the body runs.
    let guest = vault.let_in("Gil", None);
    for verb in [verbs::LIST, verbs::FIND, verbs::BRIEF_VIEW] {
        let no_power = refused(vault.call_as(&guest.key, verb.clone(), &NoteNamed { note }, home()));
        assert_eq!(no_power.word.as_str(), "grant.missing_power", "{verb}: {no_power}");
    }
    // In another place with the power: the view gives her no row of the first place.
    let away = vault.let_in("Ada", Some(elsewhere()));
    let listed: Vec<NoteSeen> = proofs_host::decode(&proofs_host::done(vault.call_as(&away.key, verbs::LIST, &ListArgs::default(), elsewhere()), &verbs::LIST).0);
    assert!(listed.is_empty(), "{listed:?}");
    let found: Vec<NoteFound> = proofs_host::decode(&proofs_host::done(vault.call_as(&away.key, verbs::FIND, &find("heirloom"), elsewhere()), &verbs::FIND).0);
    assert!(found.is_empty(), "{found:?}");
    let not_there = refused(vault.call_as(&away.key, verbs::BRIEF_VIEW, &NoteNamed { note }, elsewhere()));
    assert_eq!(not_there.word, words::NO_SUCH_NOTE, "a note out of reach is one that is not there: {not_there}");
    // The Owner himself, asking at a place the note does not sit in: no selection matches it.
    let elsewhere_listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), elsewhere());
    assert!(elsewhere_listed.is_empty(), "{elsewhere_listed:?}");
    let by_owner = refused(vault.owner_answer(verbs::BRIEF_VIEW, &NoteNamed { note }, elsewhere()));
    assert_eq!(by_owner.word, words::NO_SUCH_NOTE, "{by_owner}");
    // And she sees it where she is a member with the power.
    let here = vault.let_in("Bea", Some(home()));
    let seen: Vec<NoteSeen> = proofs_host::decode(&proofs_host::done(vault.call_as(&here.key, verbs::LIST, &ListArgs::default(), home()), &verbs::LIST).0);
    assert_eq!(seen.iter().map(|n| n.note).collect::<Vec<_>>(), vec![note], "the check can see the note: a member of its place is given it");
}

#[test]
fn an_archived_note_is_out_of_the_lists_and_the_search_and_back_after_notes_restore_and_a_seal_is_set_once() {
    let mut vault = vault();
    let note = create(&mut vault, "handoff", "Shift", "water the seedlings before noon", home());
    let sealed: NoteState = vault.owner(verbs::SEAL, &NoteNamed { note }, home());
    assert_eq!(sealed.status, Status::Sealed);
    let again: NoteState = vault.owner(verbs::SEAL, &NoteNamed { note }, home());
    assert_eq!(again.status, Status::Sealed, "sealing a sealed note keeps the first seal");
    let archived: NoteState = vault.owner(verbs::ARCHIVE, &NoteNamed { note }, home());
    assert_eq!(archived.status, Status::Archived);
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    let found: Vec<NoteFound> = vault.owner(verbs::FIND, &find("seedlings"), home());
    assert!(listed.is_empty() && found.is_empty(), "an archived note is in no list and no search: {listed:?} {found:?}");
    let not_served = refused(vault.owner_answer(verbs::BRIEF_VIEW, &NoteNamed { note }, home()));
    assert_eq!(not_served.word, words::ARCHIVED, "{not_served}");
    assert!(not_served.why.contains(verbs::ARCHIVED_VIEW.as_str()), "the refusal names the read that serves it: {not_served}");
    let view: BriefView = vault.owner(verbs::ARCHIVED_VIEW, &NoteNamed { note }, home());
    assert_eq!((view.note.status, view.text.as_str()), (Status::Archived, "water the seedlings before noon"), "it is still read by its id");
    let restored: NoteState = vault.owner(verbs::RESTORE, &NoteNamed { note }, home());
    assert_eq!(restored.status, Status::Sealed, "the seal stands through the archive");
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.iter().map(|n| (n.note, n.status)).collect::<Vec<_>>(), vec![(note, Status::Sealed)]);
}

// ---------------------------------------------------------------------------------------------------------------
// Sentence 3 (without the seal in the commit that ends the try: need G89), the kinds, the diary, the aging.
// ---------------------------------------------------------------------------------------------------------------

use crate::set_up::{an_id, done_as, locked, log_the_vault, vault_with_the_board};
use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::schedule::DAY_MS;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{BuildArgs, Frame, Part};
use pack_notes::forms::{Created, DiaryRead, DiaryReadArgs, KindArgs, KindNamed, KindSeen, Mark, NoteForReview, Nothing, PadLineArgs, PadMarkArgs, PadOpenArgs, PadRecallArgs, PadRecalled, PadState, ReadMode, ReadRecord, ReviewArgs, ReviewNextArgs, Verdict};
use pack_notes::note_kinds::{Extraction, Level, Retention};
use pack_notes::{jobs, keys, kinds};
use proofs_host::done;

const KEEP: &str = "remember the frost date in april";
const SCRATCH: &str = "maybe ask about mulch";
const PLAIN: &str = "the beans need a taller fence";

/// Sentence 3, as far as the core carries it: the pad is sealed here by its writer's own `notes.seal`; the seal in
/// the commit that ends the try is need G89.
#[test]
fn a_pad_takes_a_keep_a_scratch_and_an_unmarked_line_and_the_filler_of_board_section_answers_the_newest_lines_whole_and_after_its_seal_notes_review_next_gives_the_keep_line_and_the_unmarked_line_and_not_the_scratch_line() {
    let mut vault = vault_with_the_board();
    let run = an_id("run one");
    let pad: PadState = vault.owner(verbs::PAD_OPEN, &PadOpenArgs { run }, home());
    let again: PadState = vault.owner(verbs::PAD_OPEN, &PadOpenArgs { run }, home());
    assert_eq!((pad.pad, pad.lines), (again.pad, 0), "one pad for each run");
    let line = |text: &str, mark| PadLineArgs { pad: pad.pad, text: text.into(), mark, pin: false };
    let _: PadState = vault.owner(verbs::PAD_LINE, &line(KEEP, Some(Mark::Keep)), home());
    let _: PadState = vault.owner(verbs::PAD_LINE, &line(SCRATCH, None), home());
    let third: PadState = vault.owner(verbs::PAD_LINE, &line(PLAIN, None), home());
    assert_eq!(third.lines, 3);
    // The mark of a line is changed in place: the second line becomes scratch.
    let marked: PadState = vault.owner(verbs::PAD_MARK, &PadMarkArgs { pad: pad.pad, line: 1, mark: Some(Mark::Scratch), pin: false }, home());
    assert_eq!(marked.lines, 3);
    let recalled: PadRecalled = vault.owner(verbs::PAD_RECALL, &PadRecallArgs { pad: pad.pad, query: "fence beans".into() }, home());
    assert_eq!(recalled.lines, vec![(2, PLAIN.to_string())]);

    // The board's frame, built by the board's own verb, asks this pack's entry through the port. With three lines
    // and the newest TWO whole, the oldest line comes as a title of its first three words and not whole.
    let set = core_pack_api::base::register::Name::new("setting.set");
    done(vault.set(None, keys::PAD_NEWEST_WHOLE, Value::Int(2)), &set);
    done(vault.set(None, keys::PAD_FOLD_WORDS, Value::Int(3)), &set);
    let build = BuildArgs { run, step: an_id("step one"), turn: None, part: Part::State, message: None, budget_tokens: None, base: None, filler: Some(pack_notes::PACK) };
    let frame: Frame = vault.owner(pack_context_board::verbs::FRAME_PEEK, &build, home());
    let section = frame.sections.iter().find(|section| section.key == "notes").unwrap_or_else(|| panic!("the frame holds the pad's section: {frame:?}"));
    let shown: Vec<&str> = section.lines.iter().map(|line| line.text.as_str()).collect();
    for whole in [SCRATCH, PLAIN] {
        assert!(shown.iter().any(|line| line.contains(whole)), "the newest lines are shown whole: {whole:?} in {shown:?}");
    }
    assert!(shown.iter().all(|line| !line.contains(KEEP)), "an older line is not shown whole: {shown:?}");
    let title = shown.iter().position(|line| line.contains("remember the frost…")).unwrap_or_else(|| panic!("the older line comes as its title: {shown:?}"));
    assert!(title < shown.iter().position(|line| line.contains(SCRATCH)).expect("shown above"), "the title stands before the whole lines, oldest first: {shown:?}");
    assert_eq!(section.total, 3);

    // Row read-held-through-port: a member's LOCKED pad is a held row (F02). A pad ships open and is opened with no
    // override, so the vault's level of a kind locks hers here, for as long as it takes to open it. Through the
    // board's port the WRITER is given her own pad: the board's act and the notes filler's act keep her name, and the
    // holders term is judged against her. A second member at the place, peeking the same run, is given no line of it.
    let (bea, cal) = (vault.let_in("Bea", Some(home())), vault.let_in("Cal", Some(home())));
    done(vault.set(None, keys::KIND_LEVEL, Value::Text("writer_only".into())), &set);
    let her_run = an_id("her run");
    let her_pad: PadState = done_as(&mut vault, &bea, verbs::PAD_OPEN, &PadOpenArgs { run: her_run }, home());
    const HERS: &str = "her own line about the seedlings";
    let _: PadState = done_as(&mut vault, &bea, verbs::PAD_LINE, &PadLineArgs { pad: her_pad.pad, text: HERS.into(), mark: None, pin: false }, home());
    done(vault.set(None, keys::KIND_LEVEL, Value::Text("kind".into())), &set);
    let her_build = BuildArgs { run: her_run, step: an_id("step one"), turn: None, part: Part::State, message: None, budget_tokens: None, base: None, filler: Some(pack_notes::PACK) };
    let pad_lines = |frame: &Frame| -> Vec<String> { frame.sections.iter().filter(|section| section.key == "notes").flat_map(|section| section.lines.iter().map(|line| line.text.clone())).collect() };
    let hers: Frame = done_as(&mut vault, &bea, pack_context_board::verbs::FRAME_PEEK, &her_build, home());
    assert!(pad_lines(&hers).iter().any(|line| line.contains(HERS)), "the writer reads her own pad through the board's port: {hers:?}");
    let his: Frame = done_as(&mut vault, &cal, pack_context_board::verbs::FRAME_PEEK, &her_build, home());
    assert!(pad_lines(&his).iter().all(|line| !line.contains(HERS)), "a second member at the place is given no line of her pad: {his:?}");

    // No other person's call reaches her locked pad, the Owner's included: it is its writer's alone.
    let of_hers = PadRecallArgs { pad: her_pad.pad, query: "seedlings".into() };
    let not_his = refused(vault.call_as(&cal.key, verbs::PAD_RECALL, &of_hers, home()));
    let not_the_owners = refused(vault.owner_answer(verbs::PAD_RECALL, &of_hers, home()));
    assert_eq!((not_his.word, not_the_owners.word), (words::NO_SUCH_NOTE, words::NO_SUCH_NOTE));
    // The Owner's pad is not locked: whoever reads its place recalls its lines, and nobody but its writer writes one.
    let of_his = PadRecallArgs { pad: pad.pad, query: "fence".into() };
    let read_by_her: PadRecalled = done_as(&mut vault, &bea, verbs::PAD_RECALL, &of_his, home());
    assert_eq!(read_by_her.lines, vec![(2, PLAIN.to_string())]);
    let of_anothers = line("a line of another's", None);
    let not_hers = refused(vault.call_as(&bea.key, verbs::PAD_LINE, &of_anothers, home()));
    assert_eq!(not_hers.word, words::NO_SUCH_NOTE, "{not_hers}");

    let before_the_seal: Vec<NoteForReview> = vault.owner(verbs::REVIEW_NEXT, &ReviewNextArgs::default(), home());
    assert!(before_the_seal.is_empty(), "a pad is read for a review only after its seal: {before_the_seal:?}");
    // And it takes no review while its extraction keeps the Dreamer out, from a holder of the power either.
    let kept_out = refused(vault.owner_answer(verbs::REVIEW_RECORD, &ReviewArgs { note: pad.pad, text_read: an_id("a text nobody was given"), verdict: Verdict::Extract, importance: 3, topic: None }, home()));
    assert_eq!(kept_out.word, words::REFUSED_BY_RULE, "{kept_out}");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::REVIEW), 0, "the refused review left no row");
    let _: NoteState = vault.owner(verbs::SEAL, &NoteNamed { note: pad.pad }, home());
    let sealed = refused(vault.owner_answer(verbs::PAD_LINE, &line("one more", None), home()));
    assert_eq!(sealed.word, words::SEALED, "{sealed}");
    let next: Vec<NoteForReview> = vault.owner(verbs::REVIEW_NEXT, &ReviewNextArgs::default(), home());
    let [review] = next.as_slice() else { panic!("the sealed pad is the one note for a review: {next:?}") };
    let text = review.parts.concat();
    assert_eq!((review.note, review.mode), (pad.pad, ReadMode::SealedPad));
    assert!(text.contains(KEEP) && text.contains(PLAIN) && !text.contains(SCRATCH), "the keep line and the unmarked line, not the scratch line: {text:?}");
    let kept: Vec<&str> = review.keep.iter().map(|(from, to)| &text[*from as usize..*to as usize]).collect();
    assert_eq!(kept, vec![KEEP], "the keep line is named");
    // The verdict is recorded at that text: the pad is not given a second time.
    let _: NoteNamed = vault.owner(verbs::REVIEW_RECORD, &ReviewArgs { note: pad.pad, text_read: review.text_read, verdict: Verdict::Extract, importance: 3, topic: Some("garden".into()) }, home());
    let after: Vec<NoteForReview> = vault.owner(verbs::REVIEW_NEXT, &ReviewNextArgs::default(), home());
    assert!(after.is_empty(), "{after:?}");
    // A review bound to another text than `notes.review.next` gives for the pad as it stands (an older text, a
    // text nobody was given) is refused: the body computes the text read again and compares.
    let another_text = refused(vault.owner_answer(verbs::REVIEW_RECORD, &ReviewArgs { note: pad.pad, text_read: an_id("an older text"), verdict: Verdict::Skip, importance: 0, topic: None }, home()));
    assert_eq!(another_text.word, words::REFUSED_BY_RULE, "{another_text}");
    // A newer review of the same text replaces the one before it (the verb's declared undo): one review row stands.
    let _: NoteNamed = vault.owner(verbs::REVIEW_RECORD, &ReviewArgs { note: pad.pad, text_read: review.text_read, verdict: Verdict::Skip, importance: 0, topic: None }, home());
    let still_reviewed: Vec<NoteForReview> = vault.owner(verbs::REVIEW_NEXT, &ReviewNextArgs::default(), home());
    assert!(still_reviewed.is_empty(), "{still_reviewed:?}");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::REVIEW), 1, "one review of one note");
}

/// How a call ends that may be held first: an agent's write waits for the Owner's yes before the body runs, so
/// the body's refusal comes with the tick after his confirm. `None`: it was applied.
fn ends_refused(vault: &mut proofs_host::Vault, answer: core_gate::types::CallAnswer) -> Option<core_pack_api::base::register::Refusal> {
    match answer {
        core_gate::types::CallAnswer::Done { .. } => None,
        core_gate::types::CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.into_iter().next(),
        refused @ core_gate::types::CallAnswer::Refused { .. } => Some(proofs_host::refused(refused)),
    }
}

fn diary_read(note: core_pack_api::base::fingerprint::Id, reason: &str) -> DiaryReadArgs {
    DiaryReadArgs { note, reason: reason.into() }
}

/// Sentence 4, without its last clause (the author asked first: needs NOTE-N4), of a diary its writer LOCKED.
#[test]
fn a_locked_diary_is_given_to_nobody_but_its_writer_and_the_owner_reads_it_with_notes_diary_read_and_no_reason_and_the_author_reads_a_record_of_it_where_notes_locked_access_log_is_on() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let bea = vault.let_in("Bea", Some(home()));
    let cal = vault.let_in("Cal", Some(home()));
    let diary = locked(a_note("diary", "Tuesday", "i doubt the frost forecast"));
    let created: Created = done_as(&mut vault, &bea, verbs::CREATE, &diary, home());
    let hers: Vec<NoteSeen> = done_as(&mut vault, &bea, verbs::LIST, &ListArgs::default(), home());
    assert_eq!(hers.iter().map(|n| n.note).collect::<Vec<_>>(), vec![created.note], "the writer lists her own diary");

    // The vault's Owner, and a member of the same place: the lists, the search and the view give them nothing.
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs { kind: Some("diary".into()), ..ListArgs::default() }, home());
    let found: Vec<NoteFound> = vault.owner(verbs::FIND, &find("frost"), home());
    assert!(listed.is_empty() && found.is_empty(), "owning the vault is no way round: {listed:?} {found:?}");
    let by_owner = refused(vault.owner_answer(verbs::BRIEF_VIEW, &NoteNamed { note: created.note }, home()));
    assert_eq!(by_owner.word, words::NO_SUCH_NOTE, "{by_owner}");
    let cals: Vec<NoteFound> = done_as(&mut vault, &cal, verbs::FIND, &find("frost"), home());
    assert!(cals.is_empty(), "{cals:?}");

    // Another writer's locked note is no source of a note of his (FIX 9953).
    let from_her_diary = pack_notes::forms::CreateArgs { written_from: vec![crate::set_up::note_key(created.note)], ..a_note("observation", "Copied", "what she wrote, as i guess it") };
    // Her diary is a held row (F02): Cal's view does not hold it, so Memory refuses it as a source he is not shown.
    let no_source = refused(vault.call_as(&cal.key, verbs::CREATE, &from_her_diary, home()));
    assert_eq!(no_source.word.as_str(), "memory.source_not_shown", "{no_source}");
    // The read is in no role preset: without the Grant that names it the Gate refuses a member.
    let no_grant = refused(vault.call_as(&cal.key, verbs::DIARY_READ, &diary_read(created.note, "checking on her mood"), home()));
    assert_eq!(no_grant.word.as_str(), "grant.missing_power", "{no_grant}");
    vault.give(Holder::person(cal.person), None, &[verbs::DIARY_READ], Reach::At(home()));
    log_the_vault(&mut vault, true);
    // With the Grant he is still not the writer: a locked note is given to nobody but its writer and the Owner, in
    // every pack (F02; q39's default), so the read is refused as a note he is not shown, whatever reason he states.
    for reason in ["  \t ", "one\ntwo", " checking on her mood "] {
        let asked = diary_read(created.note, reason);
        let not_shown = refused(vault.call_as(&cal.key, verbs::DIARY_READ, &asked, home()));
        assert_eq!(not_shown.word, words::NO_SUCH_NOTE, "{reason:?}: {not_shown}");
    }

    // The refused reads left no record, with the log on.
    let records: Vec<ReadRecord> = done_as(&mut vault, &bea, verbs::DIARY_READS, &NoteNamed { note: created.note }, home());
    assert!(records.is_empty(), "{records:?}");
    log_the_vault(&mut vault, false);
    // Nobody else is given the records of her note.
    let not_his = refused(vault.call_as(&cal.key, verbs::DIARY_READS, &NoteNamed { note: created.note }, home()));
    assert_eq!(not_his.word, words::NO_SUCH_NOTE, "{not_his}");

    // The Owner holds every power by his role: his read lands without a Grant that names the verb and with no reason,
    // and leaves no record while the log is off. Where it is on, his read is recorded like every other.
    let opened: DiaryRead = vault.owner(verbs::DIARY_READ, &diary_read(created.note, ""), home());
    assert_eq!(opened.text, "i doubt the frost forecast");
    let hers = NoteNamed { note: created.note };
    let records: Vec<ReadRecord> =
        done_as(&mut vault, &bea, verbs::DIARY_READS, &hers, home());
    assert!(records.is_empty(), "the log is off: {records:?}");
    log_the_vault(&mut vault, true);
    let _: DiaryRead = vault.owner(verbs::DIARY_READ, &diary_read(created.note, "the owner looks"), home());
    let owner = vault.owner_person();
    let records: Vec<ReadRecord> = done_as(&mut vault, &bea, verbs::DIARY_READS, &NoteNamed { note: created.note }, home());
    assert_eq!(records.iter().map(|r| (r.note, r.reader, r.reason.as_str())).collect::<Vec<_>>(), vec![(created.note, owner.0, "the owner looks")], "the author reads the Owner's read: who, and the reason");

    // Past this pack (F02): Memory's own read, the core's verb, with the power `memory.read` at the place, gives her
    // diary to its writer and to no other member: the stored row is held for its writer.
    use core_gate::core_body::part_a::memory::{READ_ROW, SeenRow};
    for member in [&bea, &cal] {
        vault.give(Holder::person(member.person), None, &[core_pack_api::decls::grant::powers::READ], Reach::At(home()));
    }
    let key = crate::set_up::note_key(created.note);
    let hers: Option<SeenRow> = proofs_host::decode(&done(vault.call_as(&bea.key, READ_ROW, &key, home()), &READ_ROW).0);
    let his: Option<SeenRow> = proofs_host::decode(&done(vault.call_as(&cal.key, READ_ROW, &key, home()), &READ_ROW).0);
    assert!(hers.is_some() && his.is_none(), "Memory's own read gives the diary to its writer alone: {} {his:?}", hers.is_some());
}

/// The lead's ruling on the third reading's MED: the Owner is not the Dreamer, and no body can tell whether a Grant
/// names `notes.review.next` (NOTE-N6). So a LOCKED note is handed by the review to nobody but its writer before its
/// seal ("after seal"), and handed out after it that is an open of a locked note: its writer finds it in her reads
/// where `notes.locked_access_log` is on, and no record of it is left while the log is off.
#[test]
fn notes_review_next_hands_another_members_unsealed_locked_reflection_not_even_to_the_owner_and_after_its_seal_the_owners_review_leaves_a_record_she_reads_with_notes_diary_reads_only_with_the_log_on_and_her_sealed_diary_shows_none() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let bea = vault.let_in("Bea", Some(home()));
    log_the_vault(&mut vault, true);
    let reflection = locked(a_note("reflection", "Doubts", "i doubt the orchard plan"));
    let diary = locked(a_note("diary", "Tuesday", "a quiet tuesday"));
    let created: Created = done_as(&mut vault, &bea, verbs::CREATE, &reflection, home());
    let diary: Created = done_as(&mut vault, &bea, verbs::CREATE, &diary, home());
    let _: NoteState = done_as(&mut vault, &bea, verbs::SEAL, &NoteNamed { note: diary.note }, home());
    let owed: Vec<NoteForReview> = vault.owner(verbs::REVIEW_NEXT, &ReviewNextArgs::default(), home());
    assert!(owed.iter().all(|review| review.note != created.note), "her unsealed reflection is handed to nobody but her");
    vault.tick_after(1_000);
    let _: NoteState = done_as(&mut vault, &bea, verbs::SEAL, &NoteNamed { note: created.note }, home());
    let records: Vec<ReadRecord> = done_as(&mut vault, &bea, verbs::DIARY_READS, &NoteNamed { note: created.note }, home());
    assert!(records.is_empty(), "the reviews before the seal handed nothing and count as no read of it: {records:?}");
    // With the log off the review hands it out and leaves no record; it is owed until a verdict, so it is handed again.
    log_the_vault(&mut vault, false);
    let every = ReviewNextArgs::default();
    let unrecorded: Vec<NoteForReview> = vault.owner(verbs::REVIEW_NEXT, &every, home());
    assert!(unrecorded.iter().any(|review| review.note == created.note), "{unrecorded:?}");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::READ_RECORD), 0, "the log is off");
    log_the_vault(&mut vault, true);
    let owed: Vec<NoteForReview> = vault.owner(verbs::REVIEW_NEXT, &ReviewNextArgs::default(), home());
    assert_eq!(owed.iter().find(|review| review.note == created.note).map(|review| review.parts.concat()), Some("i doubt the orchard plan".to_string()));
    let owner = vault.owner_person();
    let records: Vec<ReadRecord> = done_as(&mut vault, &bea, verbs::DIARY_READS, &NoteNamed { note: created.note }, home());
    assert_eq!(records.iter().map(|r| (r.note, r.reader, r.reason.as_str())).collect::<Vec<_>>(), vec![(created.note, owner.0, verbs::REVIEW_NEXT.as_str())], "the Owner's review is a recorded read of her note");
    // Her sealed diary is kept from every review: no review is a read of it.
    assert!(owed.iter().all(|review| review.note != diary.note));
    let of_the_diary: Vec<ReadRecord> = done_as(&mut vault, &bea, verbs::DIARY_READS, &NoteNamed { note: diary.note }, home());
    assert!(of_the_diary.is_empty(), "{of_the_diary:?}");
    let rows = crate::set_up::rows_in(&mut vault, &kinds::READ_RECORD);
    assert_eq!(rows, 1, "one record of the one note handed out");
}

/// FIX 2419 with the review recorded: a review reads live notes alone and its record names the locked note it handed
/// out, so a review made after an archive does not keep the archived note from its proposal (a row the pack cannot
/// read still does; an older row, of a review itself, names no note: `src/tests.rs`).
#[test]
fn fix_2419_a_review_with_notes_review_next_after_an_archive_is_no_read_of_the_archived_note_and_it_is_still_proposed() {
    let mut vault = vault();
    log_the_vault(&mut vault, true);
    let bea = vault.let_in("Bea", Some(home()));
    let reflection = locked(a_note("reflection", "Doubts", "i doubt the orchard plan"));
    let hers: Created = done_as(&mut vault, &bea, verbs::CREATE, &reflection, home());
    let hers = NoteNamed { note: hers.note };
    let _: NoteState = done_as(&mut vault, &bea, verbs::SEAL, &hers, home());
    let forgotten = create(&mut vault, "handoff", "Hose", "the hose leaks at the second joint", home());
    vault.tick_after(61 * DAY_MS);
    vault.ticks(2);
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::AGED), 1, "archived by its kind's time");
    let _: Vec<NoteForReview> = vault.owner(verbs::REVIEW_NEXT, &ReviewNextArgs::default(), home());
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::READ_RECORD), 1, "the review is recorded");
    vault.tick_after(125 * DAY_MS);
    vault.ticks(2);
    let proposed: Vec<pack_notes::forms::Proposed> = vault.owner(verbs::TOMBSTONE_PROPOSED, &Nothing {}, home());
    assert_eq!(proposed.iter().map(|p| p.note).collect::<Vec<_>>(), vec![forgotten], "the review read no archived note");
}

/// The kinds registry: `notes.kind.register`, `.archive`, and the three keys by kind at the kind's row.
#[test]
fn a_person_registers_a_kind_once_and_its_three_keys_are_set_at_its_row_and_an_agent_registers_none_and_an_archived_kind_takes_no_new_note() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    register_brief(&mut vault, home());
    register_brief(&mut vault, home());
    let other = KindArgs { kind: "brief".into(), name: "Brief".into(), extraction: Extraction::Allowed, level: Level::Vault, retention: Retention::Durable, archive_after_days: None };
    let changed = refused(vault.owner_answer(verbs::KIND_REGISTER, &other, home()));
    assert_eq!(changed.word, words::REFUSED_BY_RULE, "the first registration stands: {changed}");
    let shipped_changed = refused(vault.owner_answer(verbs::KIND_REGISTER, &KindArgs { kind: "diary".into(), ..other.clone() }, home()));
    assert_eq!(shipped_changed.word, words::REFUSED_BY_RULE, "a shipped kind is registered only as it ships: {shipped_changed}");
    let days_without_the_retention = refused(vault.owner_answer(verbs::KIND_REGISTER, &KindArgs { kind: "memo".into(), archive_after_days: Some(9), ..other.clone() }, home()));
    assert_eq!(days_without_the_retention.word, words::REFUSED_BY_RULE, "{days_without_the_retention}");

    let brief = |vault: &mut proofs_host::Vault| -> KindSeen {
        let kinds: Vec<KindSeen> = vault.owner(verbs::KIND_LIST, &Nothing {}, home());
        assert_eq!(kinds.iter().filter(|kind| kind.shipped).count(), 6, "six kinds ship: {kinds:?}");
        kinds.into_iter().find(|kind| kind.kind == "brief").expect("the registered kind is listed")
    };
    let as_registered = brief(&mut vault);
    assert_eq!((as_registered.extraction, as_registered.level, as_registered.retention, as_registered.archive_after_days), (Extraction::AfterSeal, Level::Vault, Retention::Durable, None));
    let at_the_row = |key| RowSlot { key, kind: kinds::KIND, row: RowKey::new(kinds::KIND, b"brief".to_vec()), person: None };
    for (key, value) in [(keys::KIND_EXTRACTION, Value::Text("allowed".into())), (keys::KIND_LEVEL, Value::Text("relationship".into())), (keys::KIND_ARCHIVE_AFTER, Value::Int(30))] {
        done(vault.owner_answer(SET_AT_ROW, &RowSlotValue { at: at_the_row(key), value }, home()), &SET_AT_ROW);
    }
    let as_set = brief(&mut vault);
    assert_eq!((as_set.extraction, as_set.level, as_set.retention, as_set.archive_after_days), (Extraction::Allowed, Level::Relationship, Retention::ArchiveAfterDays, Some(30)), "each key at the kind's row replaces the kind's default");

    // An agent blesses no kind, with the power or without.
    let scout = vault.let_in_agent("Scout", Some(home()));
    vault.give(Holder::person(scout.person), None, &[verbs::KIND_REGISTER], Reach::At(home()));
    let memo = KindArgs { kind: "memo".into(), name: "Memo".into(), extraction: Extraction::Disabled, level: Level::Relationship, retention: Retention::Durable, archive_after_days: None };
    let asked = vault.call_as(&scout.key, verbs::KIND_REGISTER, &memo, home());
    let by_agent = ends_refused(&mut vault, asked).expect("an agent's registration is refused by the body");
    assert_eq!(by_agent.word, words::REFUSED_BY_RULE, "{by_agent}");
    let kinds_after: Vec<KindSeen> = vault.owner(verbs::KIND_LIST, &Nothing {}, home());
    assert!(kinds_after.iter().all(|kind| kind.kind != "memo"), "no kind was registered: {kinds_after:?}");

    // An archived kind takes no new note, its notes stay, and registering it again takes it back in.
    let plan = create(&mut vault, "brief", "Plan", "a brief of the registered kind", home());
    let _: KindNamed = vault.owner(verbs::KIND_ARCHIVE, &KindNamed { kind: "brief".into() }, home());
    let unknown = refused(vault.owner_answer(verbs::CREATE, &a_note("brief", "Plan two", "a brief of an archived kind"), home()));
    assert_eq!(unknown.word, words::KIND_UNKNOWN, "{unknown}");
    let stays: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note: plan }, home());
    assert_eq!(stays.text, "a brief of the registered kind");
    register_brief(&mut vault, home());
    create(&mut vault, "brief", "Plan two", "a brief after the kind came back", home());
}

/// The cheap write gate (NOTE-I1): only an agent's own note has a shortest length, and only at its birth.
#[test]
fn an_agents_own_note_under_notes_auto_min_chars_is_refused_at_its_birth_and_a_persons_note_and_an_agents_diary_are_not() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let scout = vault.let_in_agent("Scout", Some(home()));
    // What an agent writes is a model's output: Memory refuses it under a person's label.
    let a_note = |kind: &str, title: &str, text: &str| pack_notes::forms::CreateArgs { source: core_pack_api::rows::memory::Source::Generated, ..a_note(kind, title, text) };
    let asked = vault.call_as(&scout.key, verbs::CREATE, &a_note("observation", "Seen", "too short"), home());
    let short = ends_refused(&mut vault, asked).expect("an agent's short note is refused by the body");
    assert_eq!(short.word, words::TOO_SHORT, "{short}");
    assert!(short.why.contains(keys::AUTO_MIN_CHARS.as_str()), "the refusal names the key that would let it through: {short}");
    let asked = vault.call_as(&scout.key, verbs::CREATE, &a_note("observation", "Seen", "the owner waters the beds at dawn"), home());
    assert_eq!(ends_refused(&mut vault, asked), None, "an agent's note at the floor or over it lands");
    let asked = vault.call_as(&scout.key, verbs::CREATE, &a_note("diary", "Me", "tired"), home());
    assert_eq!(ends_refused(&mut vault, asked), None, "a kind that never feeds extraction sets no floor");
    let by_the_agent: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs { kind: Some("observation".into()), ..ListArgs::default() }, home());
    assert_eq!(by_the_agent.iter().map(|n| n.writer).collect::<Vec<_>>(), vec![scout.person.0], "one observation stands, the agent's");
    create(&mut vault, "research", "Seen", "ok", home());
    // The cap on a note's length is unset: no text is too long until somebody sets one.
    create(&mut vault, "research", "Long", &"compost ".repeat(20_000), home());
    done(vault.set(None, keys::NOTE_MAX_BYTES, Value::Int(64)), &core_pack_api::base::register::Name::new("setting.set"));
    let long = refused(vault.owner_answer(verbs::CREATE, &a_note("research", "Long", &"compost ".repeat(20)), home()));
    assert_eq!(long.word, words::TOO_LONG, "{long}");
}

/// Sentence 6, on ONE machine (Memory's archive mark stays on the machine that set it), and the second half of
/// sentence 9: no job deletes.
#[test]
fn after_a_close_a_reopen_and_a_tick_notes_age_archives_a_handoff_past_60_days_once_and_it_is_out_of_notes_find_and_back_in_the_lists_after_notes_restore_and_notes_tombstone_review_marks_its_proposal_once_and_deletes_nothing() {
    let mut vault = vault();
    let handoff = create(&mut vault, "handoff", "Shift", "water the seedlings before noon", home());
    let lasting = create(&mut vault, "observation", "Garden", "the seedlings like the east window", home());
    let found = |vault: &mut proofs_host::Vault| -> Vec<core_pack_api::base::fingerprint::Id> {
        let found: Vec<NoteFound> = vault.owner(verbs::FIND, &find("seedlings"), home());
        let mut ids: Vec<_> = found.into_iter().map(|f| f.note.note).collect();
        ids.sort();
        ids
    };
    let mut both = vec![handoff, lasting];
    both.sort();
    vault.tick_after(59 * DAY_MS);
    vault.ticks(2);
    assert_eq!(found(&mut vault), both, "the job ran, and before its 60 days the handoff stands");
    vault.reopen();
    // The job's cadence is a week: its next run is the first tick a week after the last.
    vault.tick_after(8 * DAY_MS);
    vault.ticks(2);
    assert_eq!(found(&mut vault), vec![lasting], "past its kind's time the handoff is archived; a durable note stays");
    vault.tick_after(8 * DAY_MS);
    vault.ticks(2);
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::AGED), 1, "archived once: one aged row after a second run of the job");
    // Archived: the plain view no longer serves it (and leaves no record of a read).
    let archived = refused(vault.owner_answer(verbs::BRIEF_VIEW, &NoteNamed { note: handoff }, home()));
    assert_eq!(archived.word, words::ARCHIVED, "{archived}");

    // Long archived (more than twice its kind's time), linked from nothing, read by nobody: proposed once, and it stands.
    vault.tick_after(125 * DAY_MS);
    vault.ticks(2);
    let by_hand: u64 = vault.owner(jobs::TOMBSTONE_REVIEW, &Nothing {}, home());
    assert_eq!(by_hand, 0, "the job's own run proposed it already: a second review of the same archive proposes nothing");
    let proposed: Vec<pack_notes::forms::Proposed> = vault.owner(verbs::TOMBSTONE_PROPOSED, &Nothing {}, home());
    assert_eq!(proposed.iter().map(|p| (p.note, p.title.as_deref(), p.days)).collect::<Vec<_>>(), vec![(handoff, Some("Shift"), 60)], "the Owner reads the one proposal, with the days of its kind");
    assert!(vault.open_asks().is_empty(), "the proposal is a row the Owner reads, not an ask of Check-in (need NOTE-N7)");
    let view: BriefView = vault.owner(verbs::ARCHIVED_VIEW, &NoteNamed { note: handoff }, home());
    assert_eq!((view.text.as_str(), view.note.status), ("water the seedlings before noon", Status::Archived), "no job deletes: the note stands, archived");

    // Back after `notes.restore`: in the lists and the view. (Back in `notes.find` is NOT proved: Memory's restore
    // owes the index entries, the core's needs ENTRES-N5 and LENS-N5.)
    let listed = |vault: &mut proofs_host::Vault| -> Vec<core_pack_api::base::fingerprint::Id> {
        let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
        let mut ids: Vec<_> = listed.into_iter().map(|n| n.note).collect();
        ids.sort();
        ids
    };
    assert_eq!(listed(&mut vault), vec![lasting], "while archived it is in no list");
    let restored: NoteState = vault.owner(verbs::RESTORE, &NoteNamed { note: handoff }, home());
    assert_eq!(restored.status, Status::Active);
    assert_eq!(listed(&mut vault), both, "back after notes.restore");
    let proposed: Vec<pack_notes::forms::Proposed> = vault.owner(verbs::TOMBSTONE_PROPOSED, &Nothing {}, home());
    assert!(proposed.is_empty(), "a note taken back is proposed no more: {proposed:?}");
    vault.tick_after(8 * DAY_MS);
    vault.ticks(2);
    assert_eq!(listed(&mut vault), both, "its time counts from the restore: the next run does not archive it again");
}

/// FIX 2419 (old `note/archive_read.rs`): every door that serves an archived note's words leaves a record, and the
/// monthly review proposes no note that was read since its archive. Of two handoffs archived by their time, the
/// one read from the archive is not proposed; the other is. A read of a LIVE note leaves no record.
#[test]
fn fix_2419_a_note_read_from_the_archive_with_notes_archived_view_is_recorded_and_is_not_proposed_for_deletion_and_a_read_of_a_live_note_is_not_recorded() {
    let mut vault = vault();
    let read_again = create(&mut vault, "handoff", "Keys", "the shed key hangs behind the door", home());
    let forgotten = create(&mut vault, "handoff", "Hose", "the hose leaks at the second joint", home());
    // Live: the plain view serves it and nothing is recorded; the archive's read refuses a live note.
    let live: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note: read_again }, home());
    assert_eq!(live.note.status, Status::Active);
    let not_archived = refused(vault.owner_answer(verbs::ARCHIVED_VIEW, &NoteNamed { note: read_again }, home()));
    assert_eq!(not_archived.word, words::REFUSED_BY_RULE, "{not_archived}");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::READ_RECORD), 0, "no read of a live note is recorded");
    vault.tick_after(61 * DAY_MS);
    vault.ticks(2);
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::AGED), 2, "both are archived by their kind's time");
    // The plain view refuses and records nothing; the archive's read serves the words and leaves ONE row.
    let refused_view = refused(vault.owner_answer(verbs::BRIEF_VIEW, &NoteNamed { note: read_again }, home()));
    assert_eq!(refused_view.word, words::ARCHIVED, "{refused_view}");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::READ_RECORD), 0, "a refused read leaves no record");
    let served: BriefView = vault.owner(verbs::ARCHIVED_VIEW, &NoteNamed { note: read_again }, home());
    assert_eq!((served.text.as_str(), served.note.status), ("the shed key hangs behind the door", Status::Archived));
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::READ_RECORD), 1, "one recorded read for the one served view");
    // Long archived: only the note nobody read is proposed.
    vault.tick_after(125 * DAY_MS);
    vault.ticks(2);
    let proposed: Vec<pack_notes::forms::Proposed> = vault.owner(verbs::TOMBSTONE_PROPOSED, &Nothing {}, home());
    assert_eq!(proposed.iter().map(|p| p.note).collect::<Vec<_>>(), vec![forgotten], "the note read from the archive is not proposed");
    // Another member of the place without the power is refused by the Gate, and that leaves no record either.
    let guest = vault.let_in("Gil", None);
    let no_power = refused(vault.call_as(&guest.key, verbs::ARCHIVED_VIEW, &NoteNamed { note: forgotten }, home()));
    assert_eq!(no_power.word.as_str(), "grant.missing_power", "{no_power}");
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::READ_RECORD), 1);
}

/// The filler of `artifacts.kind` for the kind `notes.note`, asked by the artifacts pack's own verbs through the
/// port: the forms this pack spells again are the offerer's, byte for byte, or the answers would not read.
#[test]
fn the_artifacts_pack_reads_a_note_as_an_artifact_through_this_packs_entries_its_one_version_and_its_lines_as_units() {
    use pack_artifacts::forms::{ArtifactAsked, Unit, VersionAsked, VersionSeen};
    use std::collections::BTreeMap;
    let mut vault = proofs_host::Vault::open(proofs_host::Build::default().with_pack(pack_notes::declaration(), pack_notes::body()).with_pack(pack_artifacts::declaration(), pack_artifacts::body()));
    vault.install(&pack_notes::declaration());
    vault.install(&pack_artifacts::declaration());
    // The Owner names this pack as the filler of its kind: the artifacts pack's own risky key.
    let fillers = Value::Map(BTreeMap::from([(pack_artifacts::kinds::FILE.as_str().to_owned(), Value::Name(pack_artifacts::PACK)), (kinds::NOTE.as_str().to_owned(), Value::Name(pack_notes::PACK))]));
    done(vault.set(None, pack_artifacts::keys::KIND_FILLERS, fillers), &core_pack_api::base::register::Name::new("setting.set"));
    let text = "compost warms the beds\nmulch keeps them damp";
    let note = create(&mut vault, "research", "Soil", text, home());
    let artifact = crate::set_up::note_key(note);
    let versions: Vec<VersionSeen> = vault.owner(pack_artifacts::verbs::VERSIONS, &ArtifactAsked { artifact: artifact.clone() }, home());
    let [version] = versions.as_slice() else { panic!("a note has one version here: {versions:?}") };
    assert_eq!((version.number, version.bytes, version.name.as_str(), version.media_type.as_str(), version.hash), (1, text.len() as u64, "Soil.md", "text/markdown", core_pack_api::rows::store::BlobHash::of(text.as_bytes())));
    let units: Vec<Unit> = vault.owner(pack_artifacts::verbs::UNITS, &VersionAsked { artifact, version: 1 }, home());
    assert_eq!(units.iter().map(|unit| unit.text.as_deref()).collect::<Vec<_>>(), vec![Some("compost warms the beds"), Some("mulch keeps them damp")], "its lines are its units");
}

/// `notes.tombstone.proposed` serves a word of an archived note with no record (a record would end the proposal):
/// so it names the title only where a list would name the note to this reader.
#[test]
fn notes_tombstone_proposed_gives_the_id_and_no_title_of_another_members_locked_diary_and_of_an_explicit_only_note_and_gives_a_writer_the_title_of_their_own_diary() {
    use pack_notes::forms::{CreateArgs, Overrides, Proposed};
    use std::collections::BTreeMap;
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    vault.give(Holder::person(bea.person), None, &[verbs::TOMBSTONE_PROPOSED], Reach::At(home()));
    let aging = |level| Overrides { level, retention: Some(Retention::ArchiveAfterDays), archive_after_days: Some(60), ..Overrides::default() };
    let diary = CreateArgs {
        overrides: aging(Some(Level::WriterOnly)),
        ..a_note("diary", "Tuesday", "i doubt the frost forecast")
    };
    let diary: Created = done_as(&mut vault, &bea, verbs::CREATE, &diary, home());
    let by_name: Created = vault.owner(verbs::CREATE, &CreateArgs { overrides: aging(Some(Level::ExplicitOnly)), ..a_note("observation", "Only by name", "the cellar key is under the third pot") }, home());
    let handoff = create(&mut vault, "handoff", "Shift", "water the seedlings before noon", home());
    for days in [68, 8, 130] {
        vault.tick_after(days * DAY_MS);
        vault.ticks(2);
    }
    let _: u64 = vault.owner(jobs::TOMBSTONE_REVIEW, &Nothing {}, home());
    let titles = |proposed: Vec<Proposed>| -> BTreeMap<_, Option<String>> { proposed.into_iter().map(|p| (p.note, p.title)).collect() };
    let the_owners = titles(vault.owner(verbs::TOMBSTONE_PROPOSED, &Nothing {}, home()));
    let by_their_ids = BTreeMap::from([
        (diary.note, None),
        (by_name.note, None),
        (handoff, Some("Shift".to_owned())),
    ]);
    assert_eq!(the_owners, by_their_ids, "another's locked diary, and one read only by name");
    let her_own = titles(done_as(&mut vault, &bea, verbs::TOMBSTONE_PROPOSED, &Nothing {}, home()));
    assert_eq!(her_own, BTreeMap::from([(diary.note, Some("Tuesday".to_owned())), (by_name.note, None), (handoff, Some("Shift".to_owned()))]), "the writer is named her own diary");
}

/// The entries that fill `artifacts.kind` cut a locked note by the person the answer is for, as the board's
/// filler cuts a pad. By hand that person is the caller: the writer reads her diary as an artifact, and another
/// member and the Owner are given no such note. (An act FOR another person than its actor cannot be started
/// through this test's host: that half is read in the code, `Act::answer_is_for`.)
#[test]
fn through_the_port_artifacts_kind_a_writer_reads_her_own_locked_diary_as_an_artifact_and_another_member_and_the_owner_are_given_no_such_note() {
    use pack_artifacts::forms::{ArtifactAsked, VersionSeen};
    use std::collections::BTreeMap;
    let mut vault = proofs_host::Vault::open(proofs_host::Build::default().with_pack(pack_notes::declaration(), pack_notes::body()).with_pack(pack_artifacts::declaration(), pack_artifacts::body()));
    vault.install(&pack_notes::declaration());
    vault.install(&pack_artifacts::declaration());
    let fillers = Value::Map(BTreeMap::from([(pack_artifacts::kinds::FILE.as_str().to_owned(), Value::Name(pack_artifacts::PACK)), (kinds::NOTE.as_str().to_owned(), Value::Name(pack_notes::PACK)), (kinds::PRIVATE_NOTE.as_str().to_owned(), Value::Name(pack_notes::PACK))]));
    done(vault.set(None, pack_artifacts::keys::KIND_FILLERS, fillers), &core_pack_api::base::register::Name::new("setting.set"));
    let (bea, cal) = (vault.let_in("Bea", Some(home())), vault.let_in("Cal", Some(home())));
    let diary = locked(a_note("diary", "Tuesday", "i doubt the frost forecast"));
    let diary: Created = done_as(&mut vault, &bea, verbs::CREATE, &diary, home());
    let asked = ArtifactAsked { artifact: crate::set_up::note_key(diary.note) };
    let hers: Vec<VersionSeen> = done_as(&mut vault, &bea, pack_artifacts::verbs::VERSIONS, &asked, home());
    assert_eq!(hers.iter().map(|version| version.name.as_str()).collect::<Vec<_>>(), vec!["Tuesday.md"], "the writer reads her own diary through the port");
    // Row read-held-through-port: the artifacts act and the notes filler's act keep the writer's name, and the
    // holders term of her diary (a held row, F02) is judged against her, so she is given it above. A second member
    // at the place is not: his view does not hold her diary at all, so the artifacts pack is shown no such artifact
    // before any filler is asked. The Owner's view holds it (his access), and the notes filler cuts it.
    let cals = refused(vault.call_as(&cal.key, pack_artifacts::verbs::VERSIONS, &asked, home()));
    assert_eq!(cals.word.as_str(), "artifacts.no_such_artifact", "{cals}");
    let no_note = refused(vault.owner_answer(pack_artifacts::verbs::VERSIONS, &asked, home()));
    assert!(no_note.word == words::NO_SUCH_NOTE || no_note.why.contains(words::NO_SUCH_NOTE.as_str()), "{no_note}");
}

/// A new text does not land under an archived note: the same origin again, and the pad of the same run again,
/// are refused with `notes.archived` before any put, and the archived words stand.
#[test]
fn notes_create_at_the_origin_of_an_archived_note_and_notes_pad_open_of_an_archived_pad_are_refused_with_notes_archived_and_the_archived_text_stands() {
    use pack_notes::forms::CreateArgs;
    let mut vault = vault();
    let landing = CreateArgs { origin: Some("import/42".into()), ..a_note("observation", "Landed", "the east bed drains well") };
    let first: Created = vault.owner(verbs::CREATE, &landing, home());
    let _: NoteState = vault.owner(verbs::ARCHIVE, &NoteNamed { note: first.note }, home());
    let again = refused(vault.owner_answer(verbs::CREATE, &CreateArgs { text: "another text under the same origin".into(), ..landing }, home()));
    assert_eq!(again.word, words::ARCHIVED, "{again}");
    let run = an_id("a run");
    let pad: PadState = vault.owner(verbs::PAD_OPEN, &PadOpenArgs { run }, home());
    let _: NoteState = vault.owner(verbs::ARCHIVE, &NoteNamed { note: pad.pad }, home());
    let opened_again = refused(vault.owner_answer(verbs::PAD_OPEN, &PadOpenArgs { run }, home()));
    assert_eq!(opened_again.word, words::ARCHIVED, "{opened_again}");
    assert!(opened_again.why.contains(&pad.pad.to_hex()) && opened_again.why.contains(verbs::RESTORE.as_str()), "the refusal names the pad and the verb that takes it back: {opened_again}");
    let view: BriefView = vault.owner(verbs::ARCHIVED_VIEW, &NoteNamed { note: first.note }, home());
    assert_eq!(view.text, "the east bed drains well", "the archived note holds its own words");
}

/// The third reading's LOW 2: a named origin is the caller's, and a note is placed. The same origin landed at
/// ANOTHER place is another note there: nothing lands on the first place's note, live or archived, and its text stands.
#[test]
fn notes_create_under_the_same_named_origin_at_another_place_writes_another_note_there_and_the_first_places_live_and_archived_notes_keep_their_text() {
    let mut vault = vault();
    // At home a handoff (archived after 60 days), elsewhere an observation (kept).
    let landing = |kind: &str, text: &str| pack_notes::forms::CreateArgs { origin: Some(b"transcript-0002".to_vec()), ..a_note(kind, "Call", text) };
    let at_home: Created = vault.owner(verbs::CREATE, &landing("handoff", "minutes at home"), home());
    let away: Created = vault.owner(verbs::CREATE, &landing("observation", "minutes elsewhere"), elsewhere());
    assert_ne!(at_home.note, away.note, "the same origin at another place is another note");
    let home_view: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note: at_home.note }, home());
    assert_eq!(home_view.text, "minutes at home", "the first place's text stands");
    // Archived at home, the origin lands again elsewhere: the archived text is not written over.
    vault.tick_after(61 * DAY_MS);
    vault.ticks(2);
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::AGED), 1, "the handoff at home is archived");
    let again: Created = vault.owner(verbs::CREATE, &landing("observation", "minutes elsewhere again"), elsewhere());
    assert_eq!(again.note, away.note, "at its own place the same origin is the same note");
    let archived: BriefView = vault.owner(verbs::ARCHIVED_VIEW, &NoteNamed { note: at_home.note }, home());
    assert_eq!(archived.text, "minutes at home", "the archived text is not written over");
}

/// The same fault's twin in the pad: the pad of one run is the writer's at one place. Opened for the same run at
/// another place it is another pad, and a line there lands on it, not on the first place's pad.
#[test]
fn notes_pad_open_for_the_same_run_at_another_place_opens_another_pad_and_its_line_lands_there() {
    let mut vault = vault();
    let run = an_id("one run at two places");
    let at_home: PadState = vault.owner(verbs::PAD_OPEN, &PadOpenArgs { run }, home());
    let away: PadState = vault.owner(verbs::PAD_OPEN, &PadOpenArgs { run }, elsewhere());
    assert_ne!(at_home.pad, away.pad, "the same run at another place is another pad");
    let line: PadState = vault.owner(verbs::PAD_LINE, &PadLineArgs { pad: away.pad, text: "seen elsewhere".into(), mark: Some(Mark::Keep), pin: false }, elsewhere());
    assert_eq!((line.pad, line.lines), (away.pad, 1));
    let home_again: PadState = vault.owner(verbs::PAD_OPEN, &PadOpenArgs { run }, home());
    assert_eq!((home_again.pad, home_again.lines), (at_home.pad, 0), "the first place's pad holds no line of the other's");
}

/// Row hole-list-by-edit (ja-ocr's lead, its line of 11:04: a living plan, written first and edited in place since,
/// fell off the top of `notes.list`): each note listed says when it was first written, when its newest version was
/// written, its version and its pin; `order: edited` puts the note edited last first, and the order by first version
/// (none named) is as it was.
#[test]
fn a_note_edited_in_place_is_listed_first_by_its_newest_version_and_every_note_says_when_it_was_written_and_edited() {
    use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput};
    use core_pack_api::rows::memory::{EntityId, Source};
    use pack_notes::forms::ListOrder;
    let mut vault = vault();
    let plan = create(&mut vault, "observation", "The plan", "read the order, then scan", home());
    vault.machine.later(1_000);
    let second = create(&mut vault, "observation", "Scan one", "the first page", home());
    vault.machine.later(1_000);
    let third = create(&mut vault, "research", "Scan two", "the second page", home());
    vault.machine.later(5_000);
    let edit = EditDocumentInput { entity: EntityId(plan), offset: 0, remove: 0, insert: "Rev 2: ".to_owned(), source: Source::UserStated, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("plain data"), ..core_pack_api::ActInput::default() };
    proofs_host::done(vault.owner_frame(EDIT_DOCUMENT, frame, home()), &EDIT_DOCUMENT);
    let by = |vault: &mut proofs_host::Vault, order: Option<ListOrder>, count: Option<u32>| -> Vec<NoteSeen> { vault.owner(verbs::LIST, &ListArgs { order, count, ..ListArgs::default() }, home()) };
    let ids = |listed: &[NoteSeen]| listed.iter().map(|n| n.note).collect::<Vec<_>>();
    let written = by(&mut vault, None, None);
    assert_eq!(ids(&written), vec![third, second, plan], "with no order named, the newest first by first version");
    assert_eq!(ids(&by(&mut vault, Some(ListOrder::Written), None)), ids(&written));
    let edited = by(&mut vault, Some(ListOrder::Edited), None);
    assert_eq!(ids(&edited), vec![plan, third, second], "by newest version, the note edited in place first");
    assert_eq!(ids(&by(&mut vault, Some(ListOrder::Edited), Some(1))), vec![plan], "the cut comes after the order");
    let listed = &edited[0];
    assert!(listed.edited > listed.written && listed.edited.0 >= listed.written.0 + 7_000, "{listed:?}");
    assert!(edited[1..].iter().all(|n| n.edited == n.written), "a note never edited was edited when it was written: {edited:?}");
    assert!(edited.iter().all(|n| n.pin.is_some() && n.version.as_ref().and_then(|v| v.pin()) == n.pin), "{edited:?}");
    let view: BriefView = vault.owner(verbs::BRIEF_VIEW, &NoteNamed { note: plan }, home());
    assert_eq!(view.text, "Rev 2: read the order, then scan");
    assert_eq!((view.note.edited, view.note.pin, view.note.version.as_ref()), (listed.edited, listed.pin, view.version.as_ref()), "the view says what the list says");
    let plans: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs { kind: Some("observation".into()), order: Some(ListOrder::Edited), ..ListArgs::default() }, home());
    assert_eq!(ids(&plans), vec![plan, second], "the kind filter keeps its shape");
    let found: Vec<NoteFound> = vault.owner(verbs::FIND, &find("rev"), home());
    assert_eq!(found.iter().map(|f| (f.note.note, f.note.edited)).collect::<Vec<_>>(), vec![(plan, listed.edited)], "a search says it too");
}

/// Row t29-turn-end-notes-since-start (TEAM-29 of the batch read of the TEAM: a turn's end asked for every note of
/// the place to name the few written since its start): `since` lists only the notes whose newest version was stamped
/// at or after it: one written since, and one written before and edited in place since; none written before and left
/// as it was. The kind, the order and the cut keep their shape.
#[test]
fn a_list_since_a_moment_gives_the_notes_written_or_edited_since_and_no_older_note() {
    use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput};
    use core_pack_api::rows::memory::{EntityId, Source};
    use core_pack_api::rows::scope::Moment;
    use pack_notes::forms::ListOrder;
    let mut vault = vault();
    let old: Vec<_> = (0..5).map(|i| create(&mut vault, "observation", &format!("Old {i}"), "before the turn", home())).collect();
    let plan = create(&mut vault, "research", "The plan", "read the order", home());
    vault.machine.later(1_000);
    let before: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    let since = Moment(before.iter().map(|n| n.edited.0).max().expect("six notes") + 500);
    vault.machine.later(1_000);
    let new = create(&mut vault, "research", "New", "written in the turn", home());
    vault.machine.later(1_000);
    let edit = EditDocumentInput { entity: EntityId(plan), offset: 0, remove: 0, insert: "Rev 2: ".to_owned(), source: Source::UserStated, written_from: Vec::new() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("plain data"), ..core_pack_api::ActInput::default() };
    proofs_host::done(vault.owner_frame(EDIT_DOCUMENT, frame, home()), &EDIT_DOCUMENT);
    let by = |vault: &mut proofs_host::Vault, args: ListArgs| -> Vec<NoteSeen> { vault.owner(verbs::LIST, &ListArgs { since: Some(since), ..args }, home()) };
    let ids = |listed: &[NoteSeen]| listed.iter().map(|n| n.note).collect::<Vec<_>>();
    let written = by(&mut vault, ListArgs::default());
    assert_eq!(ids(&written), vec![new, plan], "by first version: the note written since, then the one edited since");
    assert!(written.iter().all(|n| n.edited >= since), "{written:?}");
    assert_eq!(ids(&by(&mut vault, ListArgs { order: Some(ListOrder::Edited), ..ListArgs::default() })), vec![plan, new], "by newest version");
    assert_eq!(ids(&by(&mut vault, ListArgs { order: Some(ListOrder::Edited), count: Some(1), ..ListArgs::default() })), vec![plan], "the cut comes after");
    assert_eq!(ids(&by(&mut vault, ListArgs { kind: Some("research".into()), ..ListArgs::default() })), vec![new, plan], "the kind filter keeps its shape");
    assert!(by(&mut vault, ListArgs { kind: Some("observation".into()), ..ListArgs::default() }).is_empty(), "no note of the kind since");
    let all: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(all.len(), 7, "with no since every note, as ever");
    assert!(old.iter().all(|o| all.iter().any(|n| n.note == *o && n.edited < since)), "the older notes are there, before since");
}

/// Row m3-notes-reads-flat-in-old-vault (the charter hook start lists at every turn read every note of the place): a
/// list of one tag cut at a count reads that tag's notes from Memory's order and gives what the read of every note
/// gives: the newest first, of the tag alone, the kind filter kept, a held note of another writer never given and
/// one's own given to its writer.
#[test]
fn a_list_of_one_tag_cut_at_a_count_gives_what_the_read_of_every_note_gives_and_a_held_note_to_its_writer_alone() {
    use pack_notes::forms::{CreateArgs, Created, Overrides};
    use pack_notes::note_kinds::Level;
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    let tagged = |kind: &str, title: &str, tags: &[&str], held: bool| CreateArgs {
        tags: tags.iter().map(|t| t.to_string()).collect(),
        overrides: Overrides { level: held.then_some(Level::WriterOnly), ..Overrides::default() },
        ..a_note(kind, title, "the ledger stands")
    };
    let mut charters = Vec::new();
    for i in 0..6 {
        let made: Created = vault.owner(verbs::CREATE, &tagged(if i % 2 == 0 { "research" } else { "observation" }, &format!("Charter {i}"), &["charter", "ledger"], false), home());
        charters.push(made.note);
        vault.machine.later(1_000);
        create(&mut vault, "research", &format!("Plain {i}"), "no tag", home());
        vault.machine.later(1_000);
    }
    let owners_held: Created = vault.owner(verbs::CREATE, &tagged("research", "Held charter", &["charter"], true), home());
    vault.machine.later(1_000);
    let beas_held: Created = done_as(&mut vault, &bea, verbs::CREATE, &tagged("research", "Bea's charter", &["charter"], true), home());
    vault.machine.later(1_000);
    let ids = |listed: &[NoteSeen]| listed.iter().map(|n| n.note).collect::<Vec<_>>();
    let by = |vault: &mut proofs_host::Vault, kind: Option<&str>, count: Option<u32>| -> Vec<NoteSeen> {
        vault.owner(verbs::LIST, &ListArgs { kind: kind.map(str::to_owned), tag: Some("charter".into()), count, ..ListArgs::default() }, home())
    };
    let every = by(&mut vault, None, None);
    let mut newest: Vec<_> = charters.iter().rev().copied().collect();
    newest.insert(0, owners_held.note);
    assert_eq!(ids(&every), newest, "the read of every note: the Owner's charters and her own held one, newest first");
    for count in [1, 4, 7, 9] {
        assert_eq!(ids(&by(&mut vault, None, Some(count))), ids(&every)[..(count as usize).min(every.len())].to_vec(), "cut at {count}");
    }
    assert_eq!(ids(&by(&mut vault, Some("observation"), Some(2))), vec![charters[5], charters[3]], "the kind filter keeps its shape");
    let beas: Vec<NoteSeen> = done_as(&mut vault, &bea, verbs::LIST, &ListArgs { tag: Some("charter".into()), count: Some(4), ..ListArgs::default() }, home());
    assert_eq!(ids(&beas)[0], beas_held.note, "her own held charter to her: {beas:?}");
    assert!(!ids(&beas).contains(&owners_held.note), "the Owner's held charter never to Bea: {beas:?}");
    let ledger: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs { tag: Some("ledger".into()), count: Some(3), ..ListArgs::default() }, home());
    assert_eq!(ids(&ledger), vec![charters[5], charters[4], charters[3]], "a second tag has its own list");
}

/// The real order index reads its hits through the caller's view. Catch both a table scan
/// and a walk of the whole place followed by filtering the rows down to one tag.
#[test]
fn an_unbounded_charter_list_reads_only_charter_rows() {
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::rows::memory::{EntityBody, TABLE_ENTITY};
    use core_pack_api::rows::store::{Row, View};
    use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

    struct Charters<'a>(&'a dyn View);

    impl View for Charters<'_> {
        fn get(&self, key: &RowKey) -> Option<Row> {
            let row = self.0.get(key)?;
            if key.table == TABLE_ENTITY {
                let body = row.read::<EntityBody>().expect("note entity");
                assert_eq!(body.fields.get("tags").map(String::as_str), Some("charter"));
            }
            Some(row)
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            assert_ne!(table, &TABLE_ENTITY, "scanned the place instead of the tag");
            self.0.scan(table, prefix)
        }

        fn seq(&self) -> u64 {
            self.0.seq()
        }
    }

    struct Checked(pack_notes::NotesBody);

    impl CompiledBody for Checked {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name == &verbs::LIST {
                self.0.call(name, cx, &Charters(view), input, core)
            } else {
                self.0.call(name, cx, view, input, core)
            }
        }

        fn hook(
            &self,
            hook: &Name,
            cx: &ActContext,
            view: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            self.0.hook(hook, cx, view, point)
        }
    }

    let build = proofs_host::Build::default()
        .with_pack(pack_notes::declaration(), Checked(pack_notes::body()));
    let mut vault = proofs_host::Vault::open(build);
    vault.install(&pack_notes::declaration());
    let mut charter = a_note("research", "Charter", "the ledger stands");
    charter.tags.push("charter".into());
    let made: Created = vault.owner(verbs::CREATE, &charter, home());
    for i in 0..200 {
        create(
            &mut vault,
            "research",
            &format!("Plain {i}"),
            "no tag",
            home(),
        );
    }
    let args = ListArgs {
        tag: Some("charter".into()),
        ..ListArgs::default()
    };
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &args, home());
    assert_eq!(
        listed.iter().map(|n| n.note).collect::<Vec<_>>(),
        [made.note]
    );
}

#[test]
fn an_unbounded_charter_list_keeps_the_writers_held_note_beyond_the_first_page() {
    use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput};
    use core_pack_api::rows::memory::{EntityId, Source};
    use pack_notes::forms::ListOrder;

    let mut vault = vault();
    let writer = vault.let_in("Bea", Some(home()));
    let charter = |kind: &str, title: &str, held: bool| {
        let mut note = a_note(kind, title, "the ledger stands");
        note.tags.push("charter".into());
        note.overrides.level = held.then_some(Level::WriterOnly);
        note
    };
    let own = charter("research", "My charter", true);
    let mine: Created = done_as(&mut vault, &writer, verbs::CREATE, &own, home());
    let mut visible = vec![mine.note];
    for i in 1..70 {
        vault.machine.later(1_000);
        let kind = if i == 1 { "research" } else { "observation" };
        let shared = charter(kind, &format!("Charter {i}"), false);
        let made: Created = vault.owner(verbs::CREATE, &shared, home());
        visible.push(made.note);
    }
    let _: Created = vault.owner(verbs::CREATE, &charter("research", "Held", true), home());
    let old: Created = vault.owner(verbs::CREATE, &charter("research", "Old", false), home());
    let _: NoteState = vault.owner(verbs::ARCHIVE, &NoteNamed { note: old.note }, home());
    create(&mut vault, "research", "Plain", "no tag", home());

    // Move the oldest shared charter to the front only in edited order.
    vault.machine.later(1_000);
    let edit = EditDocumentInput {
        entity: EntityId(visible[1]),
        offset: 0,
        remove: 0,
        insert: "Revised: ".into(),
        source: Source::UserStated,
        written_from: Vec::new(),
    };
    let frame = core_pack_api::ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&edit).expect("edit"),
        ..Default::default()
    };
    done(
        vault.owner_frame(EDIT_DOCUMENT, frame, home()),
        &EDIT_DOCUMENT,
    );

    let mut list = |order, kind: Option<&str>, count| -> Vec<NoteSeen> {
        let args = ListArgs {
            tag: Some("charter".into()),
            kind: kind.map(str::to_owned),
            order: Some(order),
            count,
            ..ListArgs::default()
        };
        done_as(&mut vault, &writer, verbs::LIST, &args, home())
    };
    let ids = |notes: &[NoteSeen]| notes.iter().map(|n| n.note).collect::<Vec<_>>();
    let mut written = list(ListOrder::Written, None, None);
    assert_eq!(
        ids(&written),
        visible.iter().rev().copied().collect::<Vec<_>>()
    );
    assert_eq!(list(ListOrder::Written, None, Some(4)), written[..4]);
    assert!(
        written
            .iter()
            .all(|n| n.pin.is_some() && n.version.as_ref().and_then(|v| v.pin()) == n.pin)
    );
    for order in [ListOrder::Written, ListOrder::Edited] {
        assert_eq!(
            ids(&list(order, Some("research"), None)),
            [visible[1], mine.note]
        );
    }
    let revised = written.remove(written.len() - 2);
    assert!(revised.edited > revised.written);
    written.insert(0, revised);
    assert_eq!(list(ListOrder::Edited, None, None), written);
}

/// Row m3-notes-find-flat-in-old-vault: a find reads a writer's own held notes from Memory's order by that writer
/// alone, and answers as the read of every held note did: each writer is given its own held note that has the words,
/// with the shared notes that have them, best first; never another writer's held note, at any count.
#[test]
fn a_find_gives_each_writer_its_own_held_notes_and_never_another_writers() {
    use pack_notes::forms::{CreateArgs, Created, Overrides};
    use pack_notes::note_kinds::Level;
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    let held = |title: &str, text: &str| CreateArgs { overrides: Overrides { level: Some(Level::WriterOnly), ..Overrides::default() }, ..a_note("research", title, text) };
    let mut shared = Vec::new();
    for i in 0..5 {
        let made: Created = vault.owner(verbs::CREATE, &a_note("research", &format!("Shared {i}"), "the alder ledger stands"), home());
        shared.push(made.note);
        vault.machine.later(1_000);
    }
    let mut owners = Vec::new();
    for i in 0..3 {
        let made: Created = vault.owner(verbs::CREATE, &held(&format!("Owner held {i}"), "the alder ledger, quillon of the Owner"), home());
        owners.push(made.note);
        vault.machine.later(1_000);
    }
    let beas: Created = done_as(&mut vault, &bea, verbs::CREATE, &held("Bea held", "the alder ledger, quillon of Bea"), home());
    vault.machine.later(1_000);
    let ids = |found: &[NoteFound]| found.iter().map(|f| f.note.note).collect::<Vec<_>>();
    let by_owner = |vault: &mut proofs_host::Vault, words: &str, count: Option<u32>| -> Vec<NoteFound> { vault.owner(verbs::FIND, &FindArgs { words: words.into(), kind: None, count }, home()) };
    let by_bea = |vault: &mut proofs_host::Vault, words: &str, count: Option<u32>| -> Vec<NoteFound> { done_as(vault, &bea, verbs::FIND, &FindArgs { words: words.into(), kind: None, count }, home()) };
    let own = by_owner(&mut vault, "quillon", None);
    assert_eq!(ids(&own), owners.iter().rev().copied().collect::<Vec<_>>(), "the Owner's own held notes, newest first, never Bea's");
    let hers = by_bea(&mut vault, "quillon", None);
    assert_eq!(ids(&hers), vec![beas.note], "Bea's own held note alone");
    for count in [None, Some(1), Some(4), Some(20)] {
        let hers = by_bea(&mut vault, "alder ledger", count);
        assert!(ids(&hers).iter().all(|id| !owners.contains(id)), "never the Owner's held notes to Bea at {count:?}: {hers:?}");
        let every = by_bea(&mut vault, "alder ledger", None);
        assert_eq!(ids(&hers), ids(&every)[..count.map_or(every.len(), |c| (c as usize).min(every.len()))].to_vec(), "cut at {count:?}");
        assert!(ids(&every).contains(&beas.note) && shared.iter().all(|id| ids(&every).contains(id)), "hers and the shared ones: {every:?}");
        let his = by_owner(&mut vault, "alder ledger", count);
        assert!(!ids(&his).contains(&beas.note), "never Bea's held note to the Owner's find at {count:?}");
    }
}
