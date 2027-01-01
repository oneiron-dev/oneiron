//! Extraction through installed verbs, including the index and pending work.

use super::memory;
use super::stand_ins;
use core_gate::core_body::part_a::memory as memory_verbs;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::memory::{RecordId, Source, TABLE_RECORD, record_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::RowKey;
use pack_claim_extraction::forms::{
    CandidatesAsked, CandidatesFound, HintNamed, HintsAsked, HintsChanged, OwedPage, OwedPageAsked, OwedSeen,
    OwedState, PhraseAsked, PhraseRead, SourceAt, SpansChanged, SpansNamed, Unread, UnreadWhy,
};
use pack_claim_extraction::{declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, done, refused};
use proofs_test_client::forms::{PutArgs, PutOutput};

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("extract.test"), &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("extract.test"), &[b"elsewhere"]))
}

const WORDS: &str = "Ingrid moved the heron survey to Tuesday because the marsh flooded near Kettleby.";

pub fn vault() -> Vault {
    let build = Build::default()
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(declaration(), pack_claim_extraction::body());
    super::support::installed(build)
}

pub(super) fn fact(v: &mut Vault, label: &str, value: &str, place: Place) -> (RowKey, RowKey) {
    let contact = memory::entity(core_pack_api::base::register::Name::new("memory.contact"), "", label);
    let entity: RowKey = v.owner_at(memory_verbs::PUT_ENTITY, &contact, place);
    let id = Id::from_stored(&entity.key).unwrap();
    let claim = memory::claim_input(id, "fact.says", value, "");
    (entity, v.owner_at(memory_verbs::STATE_CLAIM, &claim, place))
}

pub(super) fn note(vault: &mut Vault, text: &str) -> RowKey {
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: text.into() }, home());
    record_key(RecordId(put.note))
}

pub(super) fn span(v: &mut Vault, key: &RowKey) -> OwedSeen {
    page(v, home()).spans.into_iter().find(|s| s.source.key == *key).unwrap()
}

pub(super) fn page(vault: &mut Vault, place: Place) -> OwedPage {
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

pub(super) fn pin(vault: &mut Vault, key: RowKey) -> SourceAt {
    let (_, row) = vault.rows_and_reopen().into_iter().find(|(k, _)| *k == key).unwrap();
    SourceAt { key, version: row.version() }
}

pub(super) fn owed_rows(vault: &mut Vault) -> usize {
    vault.rows_and_reopen().into_iter().filter(|(key, _)| key.table == kinds::OWED).count()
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
    let first_scored = span(&mut vault, &key).scored_at;
    vault.reopen();
    vault.machine.later(60_000);
    let heard = vault.ticks(4);
    assert!(heard.iter().all(|r| r.verb != verbs::SWEEP), "replayed after reopen: {heard:?}");
    assert_eq!(owed_rows(&mut vault), 1, "one row for the span");
    // The sweep goes on from its cursor: a later tick, after a close and a reopen, scores no unchanged row again.
    assert_eq!(page(&mut vault, home()).spans[0].scored_at, first_scored, "the unchanged row is not scored again");
    vault.put_setting(keys::SCREEN_FLOOR, SettingValue::Int(1000));
    let skipped = page(&mut vault, home());
    assert_eq!(skipped.spans.iter().map(|s| (&s.source.key, s.state)).collect::<Vec<_>>(), vec![(&key, OwedState::Skipped)], "skipped and still listed");
    vault.put_setting(keys::SCREEN_FLOOR, SettingValue::Int(0));
    assert_eq!(page(&mut vault, home()).spans[0].state, OwedState::Owed, "a lower floor makes it owed again");
    let version = page(&mut vault, home()).spans[0].source.version;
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
    let sweeps = || heard.iter().filter(|r| r.verb == verbs::SWEEP);
    let own = sweeps().filter(|r| r.actor.kind == core_pack_api::decls::grant::HolderKind::Pack);
    assert_eq!(own.count(), 1, "{heard:?}");
    assert_eq!(sweeps().filter(|r| r.word == Some(words::SCORED)).count(), 1, "{heard:?}");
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
    use core_pack_api::rows::memory::RecordBody;
    use pack_claim_extraction::hint_text::HINTS_PER_CLAIM_MAX;

    let mut vault = vault();
    let (_, claim) = fact(&mut vault, "tally", "moved to Wednesday", home());
    let mut asked = HintsAsked {
        claim,
        hints: (0..HINTS_PER_CLAIM_MAX - 1)
            .map(|n| format!("hint {n}"))
            .collect(),
    };
    asked.hints[0] = " hint 0 ".into();
    asked.hints.extend(["hint 0", "", "   "].map(str::to_owned));
    let first: HintsChanged = vault.owner(verbs::HINT_PUT, &asked, home());
    assert_eq!(first.made.len(), HINTS_PER_CLAIM_MAX - 1);
    let rows: std::collections::BTreeMap<_, _> = vault.rows_and_reopen().into_iter().collect();
    for (n, key) in first.made.iter().enumerate() {
        assert_eq!(rows[key].read::<RecordBody>().unwrap().text, format!("hint {n}"));
    }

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
    let mut vault = vault();
    let (_, claim) = fact(&mut vault, "tally", "the tally moved to Wednesday", home());
    let made: HintsChanged = vault.owner(verbs::HINT_PUT, &HintsAsked { claim: claim.clone(), hints: vec!["when is the sandpiper tally".into()] }, home());
    assert_eq!(search(&mut vault, "sandpiper").len(), 1);
    let (subject, id) = core_pack_api::rows::memory::claim_of_key(&claim).expect("a claim's key");
    let withdrawn = vault.call_at(None, memory_verbs::WITHDRAW_CLAIM, &memory_verbs::ClaimRef { subject, id }, home());
    done(withdrawn, &memory_verbs::WITHDRAW_CLAIM);
    let put = refused(vault.owner_answer(verbs::HINT_PUT, &HintsAsked { claim: claim.clone(), hints: vec!["who counts the sandpipers".into()] }, home()));
    assert_eq!(put.word, pack_claim_extraction::words::NOT_ELIGIBLE, "{put:?}");
    assert_eq!(drop_hint(&mut vault, &HintNamed { claim, hint: made.made[0].clone() }), Some(pack_claim_extraction::words::HINT_DROPPED));
    assert!(search(&mut vault, "sandpiper").is_empty(), "the withdrawn claim's hint is out of the word index");
}

#[test]
fn a_reader_who_may_not_read_a_passage_gets_no_candidate_from_it() {
    let mut v = vault();
    let private = note(&mut v, WORDS);
    v.ticks(4);
    let private = span(&mut v, &private).source;
    let sealed = super::model::note_at(&mut v, home(), WORDS, level::SEALED);
    v.ticks(4);
    let all = OwedPageAsked { state: None, after: None, limit: 0 };
    for (name, place, source) in [("Bea", elsewhere(), private), ("Dee", home(), sealed)] {
        let who = Some(v.let_in(name, Some(place)).key);
        let seen: OwedPage = v.done_by(who, verbs::OWED_PAGE, &all, place);
        assert!(seen.spans.iter().all(|s| s.source.key != source.key), "{seen:?}");
        if place == elsewhere() {
            assert!(seen.spans.is_empty());
        }
        let asked = CandidatesAsked { sources: vec![source.clone()] };
        let found: CandidatesFound = v.done_by(who, verbs::CANDIDATES, &asked, place);
        assert!(found.candidates.is_empty());
        assert_eq!(found.unread, [Unread { source, why: UnreadWhy::NotShown }]);
    }
    let cal = v.let_in("Cal", None);
    let missing = refused(v.call_as(&cal.key, verbs::OWED_PAGE, &all, home()));
    assert_eq!(missing.word.as_str(), "grant.missing_power");
}

#[test]
fn phrase_ranges_honor_the_reference_and_refuse_out_of_range_times() {
    let mut v = vault();
    let now = 1_796_256_000;
    let ask = |phrase: &str, at, offset| PhraseAsked {
        phrase: phrase.into(), now: Some(at), utc_offset_secs: offset, week_start: 0,
    };
    let read: PhraseRead = v.owner(verbs::PHRASE_READ, &ask("yesterday", now, 0), home());
    assert_eq!(read, PhraseRead::Range { start: now - 86_400, end: now - 1 });
    let none: PhraseRead = v.owner(verbs::PHRASE_READ, &ask("when the heron returns", now, 0), home());
    assert!(matches!(none, PhraseRead::Unsupported { .. }));
    for bad in [ask("yesterday", now, 19 * 3600), ask("60 years ago", 1_710_504_000, 0)] {
        let refusal = refused(v.owner_answer(verbs::PHRASE_READ, &bad, home()));
        assert_eq!(refusal.word, words::REFERENCE_OUT_OF_RANGE);
        if bad.utc_offset_secs == 0 {
            assert!(refusal.why.contains("1970"), "{refusal:?}");
        }
    }
}

#[test]
fn a_note_the_owner_writes_as_a_tools_output_is_not_his_own_words() {
    let mut v = vault();
    let args = memory_verbs::PutRecordInput {
        kind: proofs_test_client::kinds::NOTE,
        source: Source::ToolOutput,
        ..memory::record_input("", WORDS)
    };
    let key = v.owner_at(memory_verbs::PUT_RECORD, &args, home());
    let source = pin(&mut v, key);
    v.put_setting(keys::SPEAKERS, SettingValue::List(vec![SettingValue::Text("person".into())]));
    let found = super::model::candidates(&mut v, vec![source.clone()]);
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.unread, [Unread { source, why: UnreadWhy::SpeakerNotAdmitted }]);
}

#[test]
fn unscored_over_budget_span_is_not_treated_as_zero_below_floor() {
    use pack_claim_extraction::forms::{ScreenAsked, Screened, Speaker};
    let mut v = vault();
    v.put_setting(keys::SCREEN_FLOOR, SettingValue::Int(500));
    let cases = [("x".repeat(4097), Speaker::Person, OwedState::Owed, 0),
                 ("ok".to_owned(), Speaker::Tool, OwedState::Skipped, 5)];
    let cases = cases.map(|(text, speaker, state, features)| {
        let asked = ScreenAsked { text, speaker, known: vec![] };
        let screen: Screened = v.owner(verbs::SCREEN, &asked, home());
        assert_eq!(screen.clears_floor, state == OwedState::Owed);
        assert_eq!(screen.features.len(), features);
        (note(&mut v, &asked.text), state)
    });
    v.ticks(4);
    for floor in [500, 1000] {
        v.put_setting(keys::SCREEN_FLOOR, SettingValue::Int(floor));
        let listed = page(&mut v, home());
        for (key, state) in &cases {
            let seen = listed.spans.iter().find(|s| s.source.key == *key).unwrap();
            assert_eq!(seen.state, *state, "floor {floor}");
            let ask = OwedPageAsked { state: Some(*state), after: None, limit: 0 };
            let filtered: OwedPage = v.owner(verbs::OWED_PAGE, &ask, home());
            assert_eq!(filtered.spans, [seen.clone()]);
        }
    }
    let key = &cases[0].0;
    let named = SpansNamed { spans: vec![span(&mut v, key).source] };
    for (verb, state) in [(verbs::OWED_DONE, OwedState::Read), (verbs::OWED_REOPEN, OwedState::Owed)] {
        let changes: SpansChanged = v.owner(verb, &named, home());
        assert_eq!(changes.changed, 1);
        assert_eq!(span(&mut v, key).state, state);
    }
}

#[test]
fn settle_hooks_enqueue_hints_and_mark_settled_owed_spans_while_keeping_held_owed() {
    use core_gate::ReceiptEnd;
    use core_pack_api::rows::memory::RecordBody;
    use pack_claim_extraction::forms::{ByteSpan, SettleAsked, Settled, Subject};
    use pack_claim_extraction::theirs;

    let mut vault = vault();
    let (_, claim) = fact(&mut vault, "survey", WORDS, home());
    stand_ins::install_settler(&mut vault, claim.clone());
    vault.put_setting(keys::HINTS_ASK, SettingValue::Int(1));
    let first = note(&mut vault, WORDS);
    let second = note(&mut vault, "The survey team is still counting birds.");
    vault.ticks(4);
    let first_source = span(&mut vault, &first).source;
    let second_source = span(&mut vault, &second).source;
    let candidate = |source: SourceAt, value: &str| {
        let quote = ByteSpan {
            start: 0,
            end: value.len() as u32,
        };
        let subject = Subject::Named {
            kind: "person".into(),
            name: "Ingrid".into(),
        };
        super::test_notes::from_saved_tags(home(), source, quote, subject, "fact.says", value)
    };
    let asked = SettleAsked {
        candidates: vec![
            candidate(first_source, WORDS),
            candidate(second_source.clone(), "The survey team"),
            candidate(
                second_source,
                "The survey team is still counting birds.",
            ),
        ],
    };
    let _: Settled = vault.owner(theirs::CONSOLIDATE_SETTLE, &asked, home());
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
    assert_eq!(span(&mut vault, &first).state, OwedState::Read);
    assert_eq!(span(&mut vault, &second).state, OwedState::Owed);
}
