//! The sentences of the pack's gate (the brief, section 6), one test per sentence, named as the sentence.

use crate::set_up::{a_note, create, home, vault};
use pack_notes::forms::{BriefView, FindArgs, ListArgs, NoteFound, NoteNamed, NoteSeen, NoteState, Status};
use pack_notes::{verbs, words};
use proofs_host::refused;

fn find(words: &str) -> FindArgs {
    FindArgs { words: words.into(), kind: None, count: None }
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

use crate::set_up::{an_id, done_as, locked, vault_with_the_board};
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::schedule::DAY_MS;
use core_pack_api::decls::setting::Value;
use pack_context_board::forms::{BuildArgs, Frame, Part};
use pack_notes::forms::{Created, DiaryReadArgs, Mark, NoteForReview, Nothing, PadLineArgs, PadMarkArgs, PadOpenArgs, PadRecallArgs, PadRecalled, PadState, ReadMode, ReviewArgs, ReviewNextArgs, Verdict};
use pack_notes::note_kinds::{Level, Retention};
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

fn diary_read(note: core_pack_api::base::fingerprint::Id, reason: &str) -> DiaryReadArgs {
    DiaryReadArgs { note, reason: reason.into() }
}

/// FIX 2419 with a review: a review reads live notes alone and leaves no record, so one made after an archive does not
/// keep the archived note from its proposal (a row the pack cannot read still does; the row an older version left of a
/// review names no note: `src/tests.rs`).
#[test]
fn fix_2419_a_review_with_notes_review_next_after_an_archive_is_no_read_of_the_archived_note_and_it_is_still_proposed() {
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    let reflection = locked(a_note("reflection", "Doubts", "i doubt the orchard plan"));
    let hers: Created = done_as(&mut vault, &bea, verbs::CREATE, &reflection, home());
    let hers = NoteNamed { note: hers.note };
    let _: NoteState = done_as(&mut vault, &bea, verbs::SEAL, &hers, home());
    let forgotten = create(&mut vault, "handoff", "Hose", "the hose leaks at the second joint", home());
    vault.tick_after(61 * DAY_MS);
    vault.ticks(2);
    assert_eq!(crate::set_up::rows_in(&mut vault, &kinds::AGED), 1, "archived by its kind's time");
    let every = ReviewNextArgs::default();
    let owed: Vec<NoteForReview> = vault.owner(verbs::REVIEW_NEXT, &every, home());
    let handed: Vec<_> = owed.iter().map(|review| review.note).collect();
    assert_eq!(handed, [hers.note], "her sealed reflection, and no archived note");
    let rows = crate::set_up::rows_in(&mut vault, &kinds::READ_RECORD);
    assert_eq!(rows, 0, "the review is not recorded");
    vault.tick_after(125 * DAY_MS);
    vault.ticks(2);
    let proposed: Vec<pack_notes::forms::Proposed> = vault.owner(verbs::TOMBSTONE_PROPOSED, &Nothing {}, home());
    assert_eq!(proposed.iter().map(|p| p.note).collect::<Vec<_>>(), vec![forgotten], "the review read no archived note");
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
