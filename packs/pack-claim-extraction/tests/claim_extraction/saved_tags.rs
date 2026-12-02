//! Sentences 1 and 2: candidates from saved tags, through the landed pack `tagging` (its `tag.read`; the
//! observation lands as held tags, with no tagger call) and the stand-in `talk`.

use super::gate::home;
use super::stand_ins::talk;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_claim_extraction::forms::{CandidatesAsked, CandidatesFound, LeftOutWhy, MadeFrom, SourceAt, Speaker, Subject, UnreadWhy};
use pack_claim_extraction::{declaration, keys, verbs, words};
use pack_tagging::forms::{HeldTags, Outcome, TurnArgs, TurnOutput};
use proofs_host::{Build, Vault, refused};

const WORDS: &str = "Marguerite met Jonas in Lisbon";
const TWICE: &str = "Marguerite met Jonas. Marguerite met Jonas.";
/// The tag slot's answer over either text: two people and one relation between them (tagging's own test answer).
const SPANS: &str = r#"{"spans":[{"message":0,"start":0,"end":10,"label":"person","confidence":0.9},{"message":0,"start":15,"end":20,"label":"person","confidence":0.8}],"links":[],"vad":{"valence":0.2,"arousal":0.3,"dominance":0.4},"relations":[{"head":0,"tail":1,"label":"met","confidence":0.6}],"stack_sha16":"0123456789abcdef"}"#;

fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
}

fn map(pairs: &[(&str, &str)]) -> Value {
    Value::Map(pairs.iter().map(|(k, v)| (k.to_string(), Value::Text(v.to_string()))).collect())
}

/// A vault with talk, the serving pack, tagging and this pack; tagging's label and relation maps name `person`
/// and `met`.
fn vault() -> Vault {
    let (talk, talk_body) = talk::talk();
    let build = Build::default()
        .with_pack(talk.clone(), talk_body)
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(pack_tagging::declaration(), pack_tagging::body())
        .with_pack(declaration(), pack_claim_extraction::body());
    let mut vault = Vault::open(build);
    for d in [talk, pack_model_routing::declaration(), pack_tagging::declaration(), declaration()] {
        vault.install(&d);
    }
    set(&mut vault, Name::new("tag.labels"), map(&[("person", "person")]));
    set(&mut vault, Name::new("tag.relations"), map(&[("met", "met")]));
    vault
}

/// A turn with one message on `side`, its tags landed as an import's held tags: the turn's key and version.
fn tagged_turn(vault: &mut Vault, origin: &str, side: &str, text: &str) -> SourceAt {
    let turn: RowKey = vault.owner(talk::POST, &talk::Post { origin: origin.into(), side: side.into(), text: text.into() }, home());
    // Owed and still queued: tagging's entry that hears armed the turn, and no reading has run.
    vault.tick_after(1_000);
    let held = TurnArgs { turn: turn.clone(), held: Some(HeldTags { model: "import-tagger-v0".into(), answer: SPANS.into(), sent: None }) };
    let landed: TurnOutput = vault.owner(Name::new("tag.turn"), &held, home());
    assert_eq!(landed.outcome, Outcome::Saved, "the held tags landed");
    let version = vault.stored_rows().into_iter().find(|(key, _)| key == &turn).map(|(_, row)| row.version()).expect("the turn is stored");
    vault.reopen();
    SourceAt { key: turn, version }
}

fn candidates(vault: &mut Vault, sources: Vec<SourceAt>) -> CandidatesFound {
    vault.owner(verbs::CANDIDATES, &CandidatesAsked { sources }, home())
}

#[test]
fn extract_candidates_over_a_turn_with_saved_tags_and_no_model_returns_candidates_each_with_its_passage_and_a_quote_found_exactly_once() {
    let mut vault = vault();
    let turn = tagged_turn(&mut vault, "t1", "A", WORDS);
    let found = candidates(&mut vault, vec![turn.clone()]);
    let [one] = found.candidates.as_slice() else { panic!("one candidate: {found:?}") };
    assert_eq!(one.subject, Subject::Named { kind: "person".into(), name: "Marguerite".into() });
    assert_eq!((one.predicate.as_str(), one.value.as_str(), one.confidence), ("met", "Jonas", 600));
    assert_eq!(&WORDS[one.quote.start as usize..one.quote.end as usize], "Marguerite met Jonas", "the quote's offsets are bound by code");
    assert_eq!((one.passage.start, one.passage.end), (0, WORDS.len() as u32), "the passage is the message's text");
    assert_eq!((one.source.clone(), one.made_from, one.speaker, one.imported), (turn.clone(), MadeFrom::SavedTags, Speaker::Person, false));
    assert_eq!(one.place, home(), "the candidate names the turn's own place and no wider one");

    // A quote that occurs twice in its passage is refused.
    let twice = tagged_turn(&mut vault, "t2", "A", TWICE);
    let found = candidates(&mut vault, vec![twice]);
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.left_out.iter().map(|l| l.why).collect::<Vec<_>>(), vec![LeftOutWhy::QuoteTwice]);

    // Text with no source is refused: the input carries rows only, and bytes past the form are refused.
    let with_text = postcard::to_allocvec(&(CandidatesAsked { sources: vec![turn.clone()] }, "Jonas met Marguerite")).expect("plain");
    let input = core_pack_api::ActInput { args: with_text, ..core_pack_api::ActInput::default() };
    let refusal = refused(vault.owner_frame(verbs::CANDIDATES, input, home()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);

    // A source moved since the version named reads nothing.
    let moved = SourceAt { key: turn.key.clone(), version: core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("extract.test"), &[b"old"]) };
    assert_eq!(candidates(&mut vault, vec![moved]).unread[0].why, UnreadWhy::SourceMoved);
}

#[test]
fn words_of_the_system_a_tool_or_injected_text_give_no_candidate_a_counterpartys_words_give_one_marked_imported_and_extract_speakers_is_changed_by_the_owner_only() {
    let mut vault = vault();
    let system = tagged_turn(&mut vault, "s1", "system", WORDS);
    let tool = tagged_turn(&mut vault, "s2", "tool", WORDS);
    let injected = tagged_turn(&mut vault, "s3", "injected", WORDS);
    let found = candidates(&mut vault, vec![system, tool, injected]);
    assert!(found.candidates.is_empty(), "{found:?}");
    assert_eq!(found.unread.iter().map(|u| u.why).collect::<Vec<_>>(), vec![UnreadWhy::SpeakerNotAdmitted; 3]);

    let theirs = tagged_turn(&mut vault, "c1", "counterparty", WORDS);
    let found = candidates(&mut vault, vec![theirs.clone()]);
    let [one] = found.candidates.as_slice() else { panic!("one candidate: {found:?}") };
    assert_eq!((one.speaker, one.imported), (Speaker::Counterparty, true), "a counterparty's words are imported");

    // A member who is no Owner does not change the risky key; the Owner does, and his change is in force.
    let bea = vault.let_in("Bea", Some(home()));
    let only_people = Value::List(vec![Value::Text("person".into())]);
    let answer = vault.set_signed(Some(bea.key.clone()), keys::SPEAKERS, only_people.clone());
    let refusal = refused(answer);
    assert!(refusal.word.as_str().starts_with("setting.") || refusal.word.as_str().starts_with("grant."), "{refusal:?}");
    assert_eq!(candidates(&mut vault, vec![theirs.clone()]).candidates.len(), 1, "unchanged by her");
    let answer = vault.set_signed(None, keys::SPEAKERS, only_people);
    vault.done_or_confirmed(answer, &Name::new("setting.set"));
    assert_eq!(candidates(&mut vault, vec![theirs]).unread[0].why, UnreadWhy::SpeakerNotAdmitted, "the Owner's change is in force");
}
