//! The sentences of the gate, through the base host with the set-up of `proofs-host`.

use super::stand_ins::{self, STATE, stated_claim};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value as SettingValue;
use core_gate::core_body::part_a::memory as memory_verbs;
use core_pack_api::rows::memory::{RecordId, TABLE_RECORD, record_key};
use core_pack_api::rows::scope::Place;
use pack_claim_extraction::forms::{HintNamed, HintsAsked, HintsChanged, OwedPage, OwedPageAsked, OwedState, PhraseAsked, PhraseRead, ScreenAsked, Screened, SourceAt, Speaker, SpansChanged, SpansNamed};
use pack_claim_extraction::{declaration, keys, kinds, verbs};
use proofs_test_client::forms::{PutArgs, PutOutput};
use proofs_host::{Build, Vault, done, refused};

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("extract.test"), &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("extract.test"), &[b"elsewhere"]))
}

const WORDS: &str = "Ingrid moved the heron survey to Tuesday because the marsh flooded near Kettleby.";

/// A rooted vault with the notes pack, the claim stand-in and this pack, each installed with the core's verb and one
/// tick.
pub fn vault() -> Vault {
    let notes = proofs_test_client::declaration();
    let (fact, fact_body) = stand_ins::fact();
    let build = Build::default()
        .with_pack(notes.clone(), proofs_test_client::body())
        .with_pack(fact.clone(), fact_body)
        .with_pack(declaration(), pack_claim_extraction::body());
    let mut vault = Vault::open(build);
    vault.install(&notes);
    vault.install(&fact);
    vault.install(&declaration());
    vault
}

/// A note the Owner writes at home, and its key.
fn note(vault: &mut Vault, text: &str) -> core_pack_api::rows::store::RowKey {
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: text.into() }, home());
    record_key(RecordId(put.note))
}

fn page(vault: &mut Vault, place: Place) -> OwedPage {
    vault.owner(verbs::OWED_PAGE, &OwedPageAsked { state: None, after: None, limit: 0 }, place)
}

fn search(vault: &mut Vault, words: &str) -> Vec<memory_verbs::SearchHit> {
    let query = memory_verbs::SearchQuery { words: Some(words.into()), vector: None, tables: vec![TABLE_RECORD], limit: 0 };
    vault.owner(memory_verbs::SEARCH, &query, home())
}

fn switch_off(vault: &mut Vault) {
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_claim_extraction::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
}

fn switch_on(vault: &mut Vault) {
    done(vault.owner_answer(core_pack::verbs::SWITCH_ON, &pack_claim_extraction::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_ON);
}

fn owed_rows(vault: &mut Vault) -> usize {
    let n = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::OWED).count();
    vault.reopen();
    n
}

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = vault();
    let key = note(&mut vault, WORDS);
    vault.ticks(4);
    let listed = page(&mut vault, home());
    assert_eq!(listed.spans.len(), 1, "the note is listed: {listed:?}");
    assert_eq!(listed.spans[0].source.key, key);
}

#[test]
fn after_content_lands_and_a_tick_extract_owed_lists_the_span_with_its_score() {
    let mut vault = vault();
    let key = note(&mut vault, WORDS);
    assert!(page(&mut vault, home()).spans.is_empty(), "nothing is listed before the tick");
    vault.ticks(4);
    let listed = page(&mut vault, home());
    let [span] = listed.spans.as_slice() else { panic!("one span: {listed:?}") };
    assert_eq!((&span.source.key, span.state), (&key, OwedState::Owed));
    assert!(span.score > 0, "the span carries the screen's score: {span:?}");
    // The notes pack writes every note as an agent's (its TRIAL[notes-13]): the speaker is the stored writer's class.
    let screened: Screened = vault.owner(verbs::SCREEN, &ScreenAsked { text: WORDS.into(), speaker: Speaker::Agent, known: Vec::new() }, home());
    assert_eq!(screened.score, span.score, "the score is the screen's for the same words");
    // Its features: the screen's five axes, then the sieve's flags, as the ported rules read the same words.
    let segment = pack_claim_extraction::sieve_rules::Rules::default().segment(WORDS, 0, Default::default()).expect("one segment");
    let dates = segment.spans.iter().filter(|s| s.class.is_date()).count() as u16;
    let names = segment.spans.len() as u16 - dates;
    assert!(dates >= 1 && names >= 1, "the words hold a date and a name: {segment:?}");
    let mut want = screened.features.clone();
    want.extend([("rule.dates".to_string(), dates), ("rule.names".to_string(), names)]);
    assert_eq!(span.features, want);
    assert!(!vault.tables_holding(b"heron survey").iter().any(|t| t.starts_with("extract.")), "no row of the pack's holds the words");
    vault.reopen();
    // An archived source is owed nothing: its row leaves the list at the tick that hears the archive.
    let note_id = core_pack_api::base::fingerprint::Id::from_stored(&key.key).expect("a record's key is its id");
    let answer = vault.owner_answer(proofs_test_client::verbs::ARCHIVE, &proofs_test_client::forms::ArchiveArgs { note: note_id }, home());
    vault.done_or_confirmed(answer, &proofs_test_client::verbs::ARCHIVE);
    vault.ticks(4);
    assert!(page(&mut vault, home()).spans.is_empty(), "the archived note's span left the list");
    assert_eq!(owed_rows(&mut vault), 0);
}

#[test]
fn after_a_close_a_reopen_and_a_tick_a_span_scored_twice_has_one_row_and_the_floor_skips_it_and_lowering_it_makes_it_owed_again() {
    let mut vault = vault();
    let key = note(&mut vault, WORDS);
    vault.ticks(4);
    let first_scored = page(&mut vault, home()).spans[0].scored_at;
    vault.reopen();
    vault.machine.later(60_000);
    let heard = vault.ticks(4);
    // EVERY receipt of the sweep counts, not only those that end in `extract.scored`: a stretch played again over
    // unchanged rows ends with no word, and would still leave one (the machine's arming of the job leaves its own).
    let sweeps = |receipts: &[core_gate::types::Receipt]| receipts.iter().filter(|r| r.verb == verbs::SWEEP).count();
    let own_sweeps = |receipts: &[core_gate::types::Receipt]| receipts.iter().filter(|r| r.verb == verbs::SWEEP && r.actor.kind == core_pack_api::decls::grant::HolderKind::Pack).count();
    let scored = |receipts: &[core_gate::types::Receipt]| receipts.iter().filter(|r| r.verb == verbs::SWEEP && r.word == Some(pack_claim_extraction::words::SCORED)).count();
    assert_eq!(sweeps(&heard), 0, "the stretch heard before the close is not played again after the reopen: {heard:?}");
    assert_eq!(owed_rows(&mut vault), 1, "one row for the span");
    // The sweep goes on from its cursor: a later tick, after a close and a reopen, scores no unchanged row again.
    assert_eq!(page(&mut vault, home()).spans[0].scored_at, first_scored, "the unchanged row is not scored again");
    done(vault.set(None, keys::SCREEN_FLOOR, SettingValue::Int(1000)), &core_pack_api::base::register::Name::new("setting.set"));
    let skipped = page(&mut vault, home());
    assert_eq!(skipped.spans.iter().map(|s| (&s.source.key, s.state)).collect::<Vec<_>>(), vec![(&key, OwedState::Skipped)], "skipped and still listed");
    done(vault.set(None, keys::SCREEN_FLOOR, SettingValue::Int(0)), &core_pack_api::base::register::Name::new("setting.set"));
    assert_eq!(page(&mut vault, home()).spans[0].state, OwedState::Owed, "a lower floor makes it owed again");
    let version = page(&mut vault, home()).spans[0].source.version.clone();
    let named = SpansNamed { spans: vec![SourceAt { key: key.clone(), version }] };
    let marked: SpansChanged = vault.owner(verbs::OWED_DONE, &named, home());
    assert_eq!(marked.changed, 1);
    assert_eq!(page(&mut vault, home()).spans[0].state, OwedState::Read);
    vault.reopen();
    vault.ticks(4);
    assert_eq!(page(&mut vault, home()).spans[0].state, OwedState::Read, "the mark stays after a close, a reopen and a tick");
    let reopened: SpansChanged = vault.owner(verbs::OWED_REOPEN, &named, home());
    assert_eq!(reopened.changed, 1);
    assert_eq!(page(&mut vault, home()).spans[0].state, OwedState::Owed);
    assert_eq!(owed_rows(&mut vault), 1, "still one row");
    // A mark at a version the source no longer has changes nothing.
    let moved = SpansNamed { spans: vec![SourceAt { key: key.clone(), version: Id::of(Purpose::new("extract.test"), &[b"old"]) }] };
    assert_eq!(refused(vault.owner_answer(verbs::OWED_DONE, &moved, home())).word, pack_claim_extraction::words::SOURCE_MOVED);
    // The list in pages, best first: one span a page, the next page after the last key given.
    note(&mut vault, "A second note, shorter.");
    let heard = vault.ticks(4);
    assert_eq!((own_sweeps(&heard), scored(&heard)), (1, 1), "the next stretch after the reopen is heard: the new note, once: {heard:?}");
    let first: OwedPage = vault.owner(verbs::OWED_PAGE, &OwedPageAsked { state: None, after: None, limit: 1 }, home());
    let second: OwedPage = vault.owner(verbs::OWED_PAGE, &OwedPageAsked { state: None, after: first.next.clone(), limit: 1 }, home());
    assert_eq!((first.spans.len(), second.spans.len(), second.next.clone()), (1, 1, None));
    assert!(first.spans[0].score >= second.spans[0].score && first.spans[0].row != second.spans[0].row, "best first, each once");
}

/// A drop by the Owner, done at once or, held for his confirm, on its run again after his yes: its receipt's word.
fn drop_hint(vault: &mut Vault, named: &HintNamed) -> Option<core_pack_api::base::register::Name> {
    match vault.owner_answer(verbs::HINT_DROP, named, home()) {
        core_gate::types::CallAnswer::Done { output, receipt } => {
            let changed: HintsChanged = postcard::from_bytes(&output).expect("the count");
            assert_eq!((changed.changed, changed.unchanged), (1, 0));
            receipt.word
        }
        core_gate::types::CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            let receipts = vault.ticks(8);
            let applied = receipts.iter().find(|r| r.verb == verbs::HINT_DROP && r.end == core_gate::types::ReceiptEnd::Applied).expect("applied after the yes");
            applied.word.clone()
        }
        other => panic!("the drop is done or held: {other:?}"),
    }
}

/// A hint hangs on an active claim when it is PUT (the old indexer's rule); a drop takes a hint of any claim the
/// caller is shown. After the claim is withdrawn, no hint is put on it, and its hint is dropped out of the index.
#[test]
fn a_hint_of_a_withdrawn_claim_is_dropped_out_of_the_word_index_and_none_is_put_on_it() {
    use core_pack_api::rows::memory::{EntityId, Source, Stake};
    let mut vault = vault();
    // A claim of the core's own kind (a pack's claim kind is withdrawn only by that pack's verbs), about a topic.
    let (topic, _): (Id, Id) = vault.owner(STATE, &("tally".to_string(), "moved to Wednesday".to_string()), home());
    let new = memory_verbs::StateClaimInput {
        kind: core_pack_api::base::register::Name::new("memory.claim"),
        subject: EntityId(topic),
        predicate: core_pack_api::base::register::Name::new("fact.says"),
        value: "the tally moved to Wednesday".into(),
        holds: core_pack_api::rows::scope::Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: core_pack_api::rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: b"tally/claim".to_vec(),
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&new).expect("plain data"), ..core_pack_api::ActInput::default() };
    let claim: core_pack_api::rows::store::RowKey = postcard::from_bytes(&done(vault.owner_frame(memory_verbs::STATE_CLAIM, frame, home()), &memory_verbs::STATE_CLAIM).0).expect("the claim's key");
    let made: HintsChanged = vault.owner(verbs::HINT_PUT, &HintsAsked { claim: claim.clone(), hints: vec!["when is the sandpiper tally".into()] }, home());
    assert_eq!(search(&mut vault, "sandpiper").len(), 1);
    let (subject, id) = core_pack_api::rows::memory::claim_of_key(&claim).expect("a claim's key");
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&memory_verbs::ClaimRef { subject, id }).expect("plain data"), ..core_pack_api::ActInput::default() };
    done(vault.owner_frame(memory_verbs::WITHDRAW_CLAIM, frame, home()), &memory_verbs::WITHDRAW_CLAIM);
    let put = refused(vault.owner_answer(verbs::HINT_PUT, &HintsAsked { claim: claim.clone(), hints: vec!["who counts the sandpipers".into()] }, home()));
    assert_eq!(put.word, pack_claim_extraction::words::NOT_ELIGIBLE, "{put:?}");
    assert_eq!(drop_hint(&mut vault, &HintNamed { claim, hint: made.made[0].clone() }), Some(pack_claim_extraction::words::HINT_DROPPED));
    assert!(search(&mut vault, "sandpiper").is_empty(), "the withdrawn claim's hint is out of the word index");
}

#[test]
fn an_erase_of_the_claim_takes_its_hints_out_of_the_word_index_in_the_same_commit_and_an_erase_of_the_content_removes_its_owed_row() {
    let mut vault = vault();
    let stated: (Id, Id) = vault.owner(STATE, &("survey".to_string(), "moved to Tuesday".to_string()), home());
    let claim = stated_claim(stated);
    let asked = HintsAsked { claim: claim.clone(), hints: vec!["when is the quillwort census".into(), "  when is the quillwort census ".into()] };
    let put: HintsChanged = vault.owner(verbs::HINT_PUT, &asked, home());
    assert_eq!((put.changed, put.unchanged, put.made.len()), (1, 0, 1), "a hint asked twice in one call is one row");
    let again: HintsChanged = vault.owner(verbs::HINT_PUT, &asked, home());
    assert_eq!((again.changed, again.unchanged, again.made), (0, 1, Vec::new()), "a hint put twice is one row; the repeat made none");
    assert_eq!(search(&mut vault, "quillwort").len(), 1, "the core's search finds the hint by its words first");
    let second = HintsAsked { claim: claim.clone(), hints: vec!["who moved the kingfisher count".into()] };
    let made: HintsChanged = vault.owner(verbs::HINT_PUT, &second, home());
    // A drop names ONE hint by its key; the claim itself is no hint of its own.
    let not_a_hint = refused(vault.owner_answer(verbs::HINT_DROP, &HintNamed { claim: claim.clone(), hint: claim.clone() }, home()));
    assert_eq!(not_a_hint.word, pack_claim_extraction::words::NOT_ELIGIBLE, "{not_a_hint:?}");
    // The act that deletes counts the hint it dropped (its receipt ends in `extract.hint_dropped`), done at once or,
    // held for the Owner's confirm, on its run again after his yes.
    assert_eq!(drop_hint(&mut vault, &HintNamed { claim: claim.clone(), hint: made.made[0].clone() }), Some(pack_claim_extraction::words::HINT_DROPPED));
    assert!(search(&mut vault, "kingfisher").is_empty(), "the dropped hint is out of the search");
    let claims = memory_verbs::SearchQuery { words: Some("Tuesday".into()), vector: None, tables: vec![core_pack_api::rows::memory::TABLE_CLAIM], limit: 0 };
    let found: Vec<memory_verbs::SearchHit> = vault.owner(memory_verbs::SEARCH, &claims, home());
    assert_eq!(found.len(), 1, "data with no copy: the pack deleted the hint row only, the claim stands");
    assert_eq!(search(&mut vault, "quillwort").len(), 1);
    switch_off(&mut vault);
    vault.erase(&claim, home());
    assert!(search(&mut vault, "quillwort").is_empty(), "the search finds nothing after the claim's erase");
    assert_eq!(vault.tables_holding(b"quillwort"), Vec::<String>::new(), "no row holds the hint after the claim's erase, the body off");
    vault.reopen();
    switch_on(&mut vault);

    let key = note(&mut vault, WORDS);
    vault.ticks(4);
    assert_eq!(owed_rows(&mut vault), 1);
    switch_off(&mut vault);
    vault.erase(&key, home());
    assert_eq!(owed_rows(&mut vault), 0, "the owed row went with its content, the body off");
    assert_eq!(vault.tables_holding(b"heron survey"), Vec::<String>::new(), "no row holds the note's words");
}

#[test]
fn a_reader_who_may_not_read_a_passage_gets_no_candidate_from_it() {
    let mut vault = vault();
    let key = note(&mut vault, WORDS);
    vault.ticks(4);
    let version = page(&mut vault, home()).spans[0].source.version.clone();
    // A member elsewhere: the role preset at another place; the Owner's private note is not hers.
    let bea = vault.let_in("Bea", Some(elsewhere()));
    let answer = vault.call_as(&bea.key, verbs::OWED_PAGE, &OwedPageAsked { state: None, after: None, limit: 0 }, elsewhere());
    let seen: OwedPage = postcard::from_bytes(&done(answer, &verbs::OWED_PAGE).0).expect("the page");
    assert!(seen.spans.is_empty(), "she is shown no span: {seen:?}");
    let asked = pack_claim_extraction::forms::CandidatesAsked { sources: vec![SourceAt { key: key.clone(), version }] };
    let answer = vault.call_as(&bea.key, verbs::CANDIDATES, &asked, elsewhere());
    let found: pack_claim_extraction::forms::CandidatesFound = postcard::from_bytes(&done(answer, &verbs::CANDIDATES).0).expect("the answer");
    assert!(found.candidates.is_empty());
    assert_eq!(found.unread[0].why, pack_claim_extraction::forms::UnreadWhy::NotShown, "the note reads as not there");
    // A caller WITH the extraction power at the same place who is not shown the passage: the Owner's sealed note
    // (his own words, put by the core's verb) gives her no candidate and no span, no feature of it.
    let sealed = {
        use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
        let args = PutRecordInput { kind: core_pack_api::base::register::Name::new("notes.note"), text: WORDS.into(), fields: Default::default(), source: core_pack_api::rows::memory::Source::UserStated, level: core_pack_api::rows::scope::level::SEALED, written_from: vec![], origin: b"extract-test-sealed".to_vec() };
        let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&args).expect("plain"), ..core_pack_api::ActInput::default() };
        let key: core_pack_api::rows::store::RowKey = postcard::from_bytes(&done(vault.owner_frame(PUT_RECORD, frame, home()), &PUT_RECORD).0).expect("the key");
        key
    };
    vault.ticks(4);
    let version = vault.stored_rows().into_iter().find(|(k, _)| k == &sealed).map(|(_, row)| row.version()).expect("stored");
    vault.reopen();
    let dee = vault.let_in("Dee", Some(home()));
    let answer = vault.call_as(&dee.key, verbs::CANDIDATES, &pack_claim_extraction::forms::CandidatesAsked { sources: vec![SourceAt { key: sealed.clone(), version }] }, home());
    let found: pack_claim_extraction::forms::CandidatesFound = postcard::from_bytes(&done(answer, &verbs::CANDIDATES).0).expect("the answer");
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![pack_claim_extraction::forms::UnreadWhy::NotShown]);
    let answer = vault.call_as(&dee.key, verbs::OWED_PAGE, &OwedPageAsked { state: None, after: None, limit: 0 }, home());
    let seen: OwedPage = postcard::from_bytes(&done(answer, &verbs::OWED_PAGE).0).expect("the page");
    // The pack's own job is not shown a sealed row either: no owed row is made of it, for anyone.
    assert!(seen.spans.iter().all(|s| s.source.key != sealed), "no span and no feature of the sealed note: {seen:?}");
    // The same place without the power: refused by the Gate.
    let cal = vault.let_in("Cal", None);
    let refusal = refused(vault.call_as(&cal.key, verbs::OWED_PAGE, &OwedPageAsked { state: None, after: None, limit: 0 }, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal:?}");
}

/// Group A of the second mend: a note is a person's own words only when its proved writer is admitted AND its
/// recorded provenance is that person's own statement. The Owner's notes put as a tool's output and as an import,
/// by the core's `memory.put_record`, are not his words: not admitted, no reading starts.
#[test]
fn a_note_the_owner_writes_as_a_tools_output_or_as_an_import_is_not_his_own_words() {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_pack_api::rows::memory::Source;
    let mut vault = vault();
    let mut put = |text: &str, source: Source| -> core_pack_api::rows::store::RowKey {
        let args = PutRecordInput { kind: core_pack_api::base::register::Name::new("notes.note"), text: text.into(), fields: Default::default(), source, level: core_pack_api::rows::scope::level::PRIVATE, written_from: vec![], origin: format!("extract-test-note-{}", text.len()).into_bytes() };
        let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&args).expect("plain"), ..core_pack_api::ActInput::default() };
        postcard::from_bytes(&done(vault.owner_frame(PUT_RECORD, frame, home()), &PUT_RECORD).0).expect("the record's key")
    };
    let tool = put(WORDS, Source::ToolOutput);
    let imported = put("Ingrid said the survey moved.", Source::Imported);
    let rows = vault.stored_rows();
    vault.reopen();
    let at = |key: &core_pack_api::rows::store::RowKey| SourceAt { key: key.clone(), version: rows.iter().find(|(k, _)| k == key).map(|(_, row)| row.version()).expect("stored") };
    let asked = pack_claim_extraction::forms::CandidatesAsked { sources: vec![at(&tool), at(&imported)] };
    let found: pack_claim_extraction::forms::CandidatesFound = vault.owner(verbs::CANDIDATES, &asked, home());
    assert!(found.candidates.is_empty(), "{found:?}");
    let why = pack_claim_extraction::forms::UnreadWhy::SpeakerNotAdmitted;
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![why, why], "{found:?}");
}

#[test]
fn extract_phrase_read_answers_a_phrases_range_against_the_reference_handed_in() {
    let mut vault = vault();
    // 2026-12-03T00:00:00Z, a Thursday.
    let now = 1_796_256_000;
    let read: PhraseRead = vault.owner(verbs::PHRASE_READ, &PhraseAsked { phrase: "yesterday".into(), now: Some(now), utc_offset_secs: 0, week_start: 0 }, home());
    assert_eq!(read, PhraseRead::Range { start: now - 86_400, end: now - 1 });
    let none: PhraseRead = vault.owner(verbs::PHRASE_READ, &PhraseAsked { phrase: "when the heron returns".into(), now: Some(now), utc_offset_secs: 0, week_start: 0 }, home());
    assert!(matches!(none, PhraseRead::Unsupported { .. }));
    let refusal = refused(vault.owner_answer(verbs::PHRASE_READ, &PhraseAsked { phrase: "yesterday".into(), now: Some(now), utc_offset_secs: 19 * 3600, week_start: 0 }, home()));
    assert_eq!(refusal.word, pack_claim_extraction::words::REFERENCE_OUT_OF_RANGE);
}

#[test]
fn a_turn_that_arrives_late_from_another_machine_with_an_older_time_is_listed() {
    let mut vault = vault();
    // The second machine's own put would ask the Owner, who answers on the first: his row "reversible work never
    // asks" is written once with the core's verb before the pairing.
    vault.never_ask_for_reversible_work();
    let mut second = vault.pair_a_second_machine();
    let machine = second.this_machine();
    vault.give(machine, None, &[proofs_test_client::verbs::PUT], core_grant::Reach::At(home()));
    vault.exchange_with(&mut second);
    // Written first, on the second machine: its stamp is the older one.
    let answer = second.as_this_machine(proofs_test_client::verbs::PUT, &PutArgs { text: "An older note about the quillwort census.".into() }, home());
    done(answer, &proofs_test_client::verbs::PUT);
    vault.machine.later(3_600_000);
    let newer = note(&mut vault, WORDS);
    vault.ticks(4);
    assert_eq!(page(&mut vault, home()).spans.iter().map(|s| s.source.key.clone()).collect::<Vec<_>>(), vec![newer.clone()], "the newer note is listed first");
    vault.exchange_with(&mut second);
    vault.ticks(4);
    let listed = page(&mut vault, home()).spans;
    assert_eq!(listed.len(), 2, "the older note that arrived late is listed too: {listed:?}");
    let late = listed.iter().find(|s| s.source.key != newer).expect("the late note");
    assert!(late.scored_at > listed.iter().find(|s| s.source.key == newer).expect("the newer").scored_at, "scored when it arrived, after the newer one");
}
