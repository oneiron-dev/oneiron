//! The doors of `consolidate.settle`'s intake (line 17 of the second reading): one place, a pinned text row, cited
//! spans and witnesses, each refused by name through the real reader.

use super::*;

/// Line 17 of the reading: a round is at ONE place, the call's. A candidate whose text row stands at another place
/// (here a project narrower than the place the candidate names), or that names a place narrower than the call's, is
/// refused by name (`NotOnePlace`) and changes nothing for the other candidate, which is planned.
#[test]
fn a_candidate_whose_text_row_or_place_is_not_the_rounds_one_place_is_refused_by_name_and_the_other_is_planned() {
    let mut vault = vault();
    let project = vault.start_project("garden", world());
    let ana = entity(&mut vault, "ana", home());
    let put = |vault: &mut Vault, origin: &str, text: &str, place: Place| -> (RowKey, SourceAt) {
        let new = PutRecordInput { kind: Name::new("memory.record"), text: text.into(), fields: Default::default(), source: Source::UserStated, level: level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() };
        let key: RowKey = core_verb(vault, PUT_RECORD, &new, place);
        let version = vault.stored_rows().into_iter().find(|(k, _)| k == &key).map(|(_, row)| row.version()).expect("stored");
        vault.reopen();
        (key.clone(), SourceAt { key, version })
    };
    let (said, said_at) = put(&mut vault, "said", "Ana ordered tea.", home());
    let (inner, inner_at) = put(&mut vault, "inner", "Ana ordered mate.", project);
    let candidate = |text: &RowKey, at: &SourceAt, value: &str, place: Place| Candidate {
        source: at.clone(),
        place,
        text_row: text.clone(),
        passage: ByteSpan { start: 0, end: 16 },
        quote: ByteSpan { start: 4, end: 15 },
        whitespace_folded: false,
        subject: Subject::Entity { entity: RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec()) },
        predicate: "fact.drinks".into(),
        value: value.into(),
        confidence: 900,
        speaker: Speaker::Person,
        imported: false,
        made_from: MadeFrom::SavedTags,
        hints: Vec::new(),
        evidence: vec![Cited { text: at.clone(), quote: ByteSpan { start: 4, end: 15 }, whitespace_folded: false }],
        witnesses: vec![at.clone()],
    };
    let round = |vault: &mut Vault, candidates: Vec<Candidate>| refused(vault.owner_answer(verbs::SETTLE, &SettleAsked { candidates }, home()));
    let alone = round(&mut vault, vec![candidate(&said, &said_at, "tea", home())]);
    assert!(alone.why.contains("1 items for 1 candidates"), "{}", alone.why);
    // A text row at the project, the candidate naming the world: refused by name, the other planned as alone.
    let wider = round(&mut vault, vec![candidate(&said, &said_at, "tea", home()), candidate(&inner, &inner_at, "mate", home())]);
    assert!(wider.why.contains("1 items for 2 candidates") && wider.why.contains("NotOnePlace"), "{}", wider.why);
    // A candidate naming the project, a place narrower than the call's: refused by name the same way.
    let narrower = round(&mut vault, vec![candidate(&said, &said_at, "tea", home()), candidate(&inner, &inner_at, "mate", project)]);
    assert!(narrower.why.contains("1 items for 2 candidates") && narrower.why.contains("NotOnePlace"), "{}", narrower.why);
}

/// The rest of line 17 of the reading: the primary text row is a row the candidate pins (the source or a cited row,
/// whose version is checked); every cited quote lies inside its row's text; every witness is shown at the version
/// named. A candidate that fails one is refused by name, alone; the other is planned.
#[test]
fn a_candidate_whose_text_row_is_unpinned_or_whose_cited_span_or_witness_does_not_hold_is_refused_by_name_alone() {
    let mut vault = vault();
    let project = vault.start_project("garden", world());
    let ana = entity(&mut vault, "ana", home());
    let put = |vault: &mut Vault, origin: &str, text: &str, place: Place| -> (RowKey, SourceAt) {
        let new = PutRecordInput { kind: Name::new("memory.record"), text: text.into(), fields: Default::default(), source: Source::UserStated, level: level::PRIVATE, written_from: Vec::new(), origin: origin.as_bytes().to_vec() };
        let key: RowKey = core_verb(vault, PUT_RECORD, &new, place);
        let version = vault.stored_rows().into_iter().find(|(k, _)| k == &key).map(|(_, row)| row.version()).expect("stored");
        vault.reopen();
        (key.clone(), SourceAt { key, version })
    };
    let (said, said_at) = put(&mut vault, "said", "Ana ordered tea.", home());
    let (inner, inner_at) = put(&mut vault, "inner", "Ana ordered mate.", project);
    let candidate = |text: &RowKey, at: &SourceAt, value: &str, place: Place| Candidate {
        source: at.clone(),
        place,
        text_row: text.clone(),
        passage: ByteSpan { start: 0, end: 16 },
        quote: ByteSpan { start: 4, end: 15 },
        whitespace_folded: false,
        subject: Subject::Entity { entity: RowKey::new(core_pack_api::rows::memory::TABLE_ENTITY, ana.0.to_stored().to_vec()) },
        predicate: "fact.drinks".into(),
        value: value.into(),
        confidence: 900,
        speaker: Speaker::Person,
        imported: false,
        made_from: MadeFrom::SavedTags,
        hints: Vec::new(),
        evidence: vec![Cited { text: at.clone(), quote: ByteSpan { start: 4, end: 15 }, whitespace_folded: false }],
        witnesses: vec![at.clone()],
    };
    let round = |vault: &mut Vault, candidates: Vec<Candidate>| refused(vault.owner_answer(verbs::SETTLE, &SettleAsked { candidates }, home()));
    let good = candidate(&said, &said_at, "tea", home());
    let (other, other_at) = put(&mut vault, "other", "Ana ordered tea, then mate.", home());
    let unpinned = Candidate { text_row: other.clone(), ..candidate(&said, &said_at, "mate", home()) };
    let outside = Candidate { evidence: vec![Cited { text: said_at.clone(), quote: ByteSpan { start: 4, end: 400 }, whitespace_folded: false }], ..candidate(&said, &said_at, "mate", home()) };
    let witness = Candidate { witnesses: vec![SourceAt { key: other, version: said_at.version }], ..candidate(&said, &said_at, "mate", home()) };
    let _ = (other_at, inner, inner_at);
    for (bad, word) in [(unpinned, "SourceMoved"), (outside, "QuoteNotFound"), (witness, "SourceMoved")] {
        let answer = round(&mut vault, vec![good.clone(), bad]);
        assert!(answer.why.contains("1 items for 2 candidates") && answer.why.contains(word), "{word}: {}", answer.why);
    }
}
