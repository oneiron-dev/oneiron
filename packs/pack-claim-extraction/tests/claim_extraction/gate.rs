//! The sentences of the gate, through the base host with the set-up of `proofs-host`.

use super::stand_ins::{self, STATE};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value as SettingValue;
use core_gate::core_body::part_a::memory as memory_verbs;
use core_pack_api::rows::memory::{RecordId, TABLE_RECORD, record_key};
use core_pack_api::rows::scope::Place;
use pack_claim_extraction::forms::{HintNamed, HintsAsked, HintsChanged, OwedPage, OwedPageAsked, OwedState, PhraseAsked, PhraseRead, SourceAt, SpansChanged, SpansNamed};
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
    let query = memory_verbs::SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: vec![TABLE_RECORD],
        limit: 0,
        inside: Vec::new(),
    };
    vault.owner(memory_verbs::SEARCH, &query, home())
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

#[test]
fn hint_put_enforces_distinct_hint_ceiling_across_repeated_puts() {
    use core_pack_api::rows::memory::{ClaimId, EntityId, claim_key};
    use pack_claim_extraction::hint_text::HINTS_PER_CLAIM_MAX;

    let mut vault = vault();
    let (topic, id): (Id, Id) = vault.owner(STATE, &("tally", "moved to Wednesday"), home());
    let mut asked = HintsAsked {
        claim: claim_key(EntityId(topic), ClaimId(id)),
        hints: (0..HINTS_PER_CLAIM_MAX - 1)
            .map(|n| format!("hint {n}"))
            .collect(),
    };
    let first: HintsChanged = vault.owner(verbs::HINT_PUT, &asked, home());
    assert_eq!(first.made.len(), HINTS_PER_CLAIM_MAX - 1);

    asked.hints = vec![" hint 0 ".into(), "last".into(), " last ".into()];
    let full: HintsChanged = vault.owner(verbs::HINT_PUT, &asked, home());
    assert_eq!((full.changed, full.unchanged), (1, 1));
    let again: HintsChanged = vault.owner(verbs::HINT_PUT, &asked, home());
    assert_eq!((again.changed, again.unchanged), (0, 2));

    asked.hints.push("one more".into());
    let over = refused(vault.owner_answer(verbs::HINT_PUT, &asked, home()));
    assert_eq!(over.word, pack_claim_extraction::words::OVER_CEILING);
    assert_eq!(over.why, "too many hints for one claim");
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
        let args = PutRecordInput {
            kind: core_pack_api::base::register::Name::new("notes.note"),
            text: WORDS.into(),
            fields: Default::default(),
            source: core_pack_api::rows::memory::Source::UserStated,
            level: core_pack_api::rows::scope::level::SEALED,
            written_from: vec![],
            origin: b"extract-test-sealed".to_vec(),
            occurred: None,
        };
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

/// `60 years ago` read in 2024 lies wholly before 1970: refused, and the sentence says why. The reader before this one
/// answered the one second 0 to 0, as if it were a range.
#[test]
fn a_phrase_wholly_before_1970_is_refused_and_not_answered_as_the_epoch() {
    let mut vault = vault();
    // 2024-03-15T12:00:00Z.
    let asked = PhraseAsked {
        phrase: "60 years ago".into(),
        now: Some(1_710_504_000),
        utc_offset_secs: 0,
        week_start: 0,
    };
    let refusal = refused(vault.owner_answer(verbs::PHRASE_READ, &asked, home()));
    assert_eq!(
        refusal.word,
        pack_claim_extraction::words::REFERENCE_OUT_OF_RANGE
    );
    assert!(refusal.why.contains("1970"), "{refusal:?}");
}

// Loss: tool output stored as a note is read as the owner's own words, and candidates are attributed to the owner.
#[test]
fn a_note_the_owner_writes_as_a_tools_output_is_not_his_own_words() {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_pack_api::rows::memory::Source;
    let mut vault = vault();
    let args = PutRecordInput { kind: core_pack_api::base::register::Name::new("notes.note"), text: WORDS.into(), fields: Default::default(), source: Source::ToolOutput, level: core_pack_api::rows::scope::level::PRIVATE, written_from: vec![], origin: format!("extract-test-note-{}", WORDS.len()).into_bytes(), occurred: None };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&args).expect("plain"), ..core_pack_api::ActInput::default() };
    let tool: core_pack_api::rows::store::RowKey = postcard::from_bytes(&done(vault.owner_frame(PUT_RECORD, frame, home()), &PUT_RECORD).0).expect("the record's key");
    let rows = vault.stored_rows();
    vault.reopen();
    let version = rows.iter().find(|(key, _)| key == &tool).map(|(_, row)| row.version()).expect("stored");
    // Only the owner's own words are admitted as his: a tool's output counted as his would be read.
    done(vault.set(None, keys::SPEAKERS, SettingValue::List(vec![SettingValue::Text("person".into())])), &core_pack_api::base::register::Name::new("setting.set"));
    let asked = pack_claim_extraction::forms::CandidatesAsked { sources: vec![SourceAt { key: tool, version }] };
    let found: pack_claim_extraction::forms::CandidatesFound = vault.owner(verbs::CANDIDATES, &asked, home());
    assert!(found.candidates.is_empty(), "{found:?}");
    let why = pack_claim_extraction::forms::UnreadWhy::SpeakerNotAdmitted;
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![why], "{found:?}");
}

/// BUG-027: an over-budget text passed unscored must clear positive floors in `extract.screen`
/// and stay `Owed` in `extract.owed.page`, while normal scored-below-floor spans stay `Skipped`.
#[test]
fn unscored_over_budget_span_is_not_treated_as_zero_below_floor() {
    use pack_claim_extraction::forms::{ScreenAsked, Screened, Speaker};

    let mut vault = vault();
    let set_floor = |vault: &mut Vault, floor: i64| {
        done(
            vault.set(None, keys::SCREEN_FLOOR, SettingValue::Int(floor)),
            &core_pack_api::base::register::Name::new("setting.set"),
        );
    };
    set_floor(&mut vault, 500);

    // Exceeds PREFILTER_SCRATCH_MAX_TOKEN_BYTES (4096) so prefilter_turn returns an unscored pass.
    let over_budget = "x".repeat(4097);
    let unscored_screen: Screened = vault.owner(
        verbs::SCREEN,
        &ScreenAsked {
            text: over_budget.clone(),
            speaker: Speaker::Person,
            known: Vec::new(),
        },
        home(),
    );
    assert!(
        unscored_screen.clears_floor,
        "unscored over-budget text must clear a positive floor: {unscored_screen:?}"
    );
    assert!(
        unscored_screen.features.is_empty(),
        "unscored pass keeps empty screen features: {unscored_screen:?}"
    );

    let low_screen: Screened = vault.owner(
        verbs::SCREEN,
        &ScreenAsked {
            text: "ok".into(),
            speaker: Speaker::Tool,
            known: Vec::new(),
        },
        home(),
    );
    assert!(!low_screen.clears_floor, "normal low-scoring text stays below floor: {low_screen:?}");
    assert_eq!(low_screen.features.len(), 5);

    let over_key = note(&mut vault, &over_budget);
    let low_key = note(&mut vault, "ok");
    vault.ticks(4);

    for floor in [500, 1000] {
        set_floor(&mut vault, floor);
        let listed = page(&mut vault, home());
        let over_span = listed
            .spans
            .iter()
            .find(|s| s.source.key == over_key)
            .expect("over-budget note is listed");
        let low_span = listed
            .spans
            .iter()
            .find(|s| s.source.key == low_key)
            .expect("low-scoring note is listed");
        assert_eq!(
            over_span.state,
            OwedState::Owed,
            "unscored over-budget span must stay Owed at floor {floor}: {over_span:?}"
        );
        assert_eq!(
            low_span.state,
            OwedState::Skipped,
            "normal low-scoring span must stay Skipped at floor {floor}: {low_span:?}"
        );

        let owed_only: OwedPage = vault.owner(
            verbs::OWED_PAGE,
            &OwedPageAsked { state: Some(OwedState::Owed), after: None, limit: 0 },
            home(),
        );
        assert!(owed_only.spans.iter().any(|s| s.source.key == over_key));
        assert!(owed_only.spans.iter().all(|s| s.source.key != low_key));

        let skipped_only: OwedPage = vault.owner(
            verbs::OWED_PAGE,
            &OwedPageAsked { state: Some(OwedState::Skipped), after: None, limit: 0 },
            home(),
        );
        assert!(skipped_only.spans.iter().any(|s| s.source.key == low_key));
        assert!(skipped_only.spans.iter().all(|s| s.source.key != over_key));
    }

    // Marking the unscored span read transitions it to Read, and reopening returns it to Owed.
    let over_version = page(&mut vault, home())
        .spans
        .into_iter()
        .find(|s| s.source.key == over_key)
        .expect("over-budget note is listed")
        .source
        .version;
    let named = SpansNamed {
        spans: vec![SourceAt { key: over_key.clone(), version: over_version }],
    };
    let marked: SpansChanged = vault.owner(verbs::OWED_DONE, &named, home());
    assert_eq!(marked.changed, 1);
    let after_done = page(&mut vault, home())
        .spans
        .into_iter()
        .find(|s| s.source.key == over_key)
        .expect("over-budget note is listed");
    assert_eq!(after_done.state, OwedState::Read);

    let reopened: SpansChanged = vault.owner(verbs::OWED_REOPEN, &named, home());
    assert_eq!(reopened.changed, 1);
    let after_reopen = page(&mut vault, home())
        .spans
        .into_iter()
        .find(|s| s.source.key == over_key)
        .expect("over-budget note is listed");
    assert_eq!(after_reopen.state, OwedState::Owed);
}

#[test]
fn settle_hooks_enqueue_hints_and_mark_settled_owed_spans_while_keeping_held_owed() {
    use core_gate::ReceiptEnd;
    use core_pack_api::rows::memory::RecordBody;
    use pack_claim_extraction::forms::{
        ByteSpan, Candidate, Cited, ItemOutcome, MadeFrom, SettleAsked, Settled, Speaker, Subject,
    };
    use pack_claim_extraction::theirs;

    let mut vault = vault();
    stand_ins::install_settler(&mut vault);
    vault.put_setting(keys::HINTS_ASK, SettingValue::Int(1));
    let first = note(&mut vault, WORDS);
    let second = note(&mut vault, "The survey team is still counting birds.");
    vault.ticks(4);
    let listed = page(&mut vault, home());
    let span = |key| {
        listed
            .spans
            .iter()
            .find(|s| s.source.key == key)
            .unwrap()
            .source
            .clone()
    };
    let candidate = |source: SourceAt, value: &str| {
        let quote = ByteSpan {
            start: 0,
            end: value.len() as u32,
        };
        Candidate {
            source: source.clone(),
            place: home(),
            text_row: source.key.clone(),
            passage: quote,
            quote,
            whitespace_folded: false,
            subject: Subject::Named {
                kind: "person".into(),
                name: "Ingrid".into(),
            },
            predicate: "fact.says".into(),
            value: value.into(),
            confidence: 900,
            speaker: Speaker::Person,
            imported: false,
            made_from: MadeFrom::SavedTags,
            hints: vec![],
            evidence: vec![Cited {
                text: source,
                quote,
                whitespace_folded: false,
            }],
            witnesses: vec![],
        }
    };
    let asked = SettleAsked {
        candidates: vec![
            candidate(span(first.clone()), WORDS),
            candidate(span(second.clone()), "The survey team"),
            candidate(
                span(second.clone()),
                "The survey team is still counting birds.",
            ),
        ],
    };
    let settled: Settled = vault.owner(theirs::CONSOLIDATE_SETTLE, &asked, home());
    let claim = settled
        .items
        .iter()
        .find_map(|item| match &item.outcome {
            ItemOutcome::NewClaim { claim } => Some(claim),
            _ => None,
        })
        .unwrap();
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    for work in [verbs::SETTLE_HINTS_WORK, verbs::SETTLE_READ_WORK] {
        assert!(
            receipts
                .iter()
                .any(|r| r.verb == work && r.end == ReceiptEnd::Applied),
            "{work}: {refusals:?} {receipts:?}"
        );
    }
    let hints: Vec<_> = vault
        .rows_and_reopen()
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::HINT)
        .map(|(_, row)| row.read::<RecordBody>().unwrap())
        .collect();
    assert_eq!(hints.len(), 1, "{hints:?}");
    assert_eq!(
        hints[0].fields["claim"],
        core_pack_api::base::hex::encode(&claim.key)
    );
    assert!(hints[0].text.contains("survey"));
    let listed = page(&mut vault, home());
    let state = |key| {
        listed
            .spans
            .iter()
            .find(|s| s.source.key == key)
            .unwrap()
            .state
    };
    assert_eq!(state(first), OwedState::Read);
    assert_eq!(state(second), OwedState::Owed);
}
