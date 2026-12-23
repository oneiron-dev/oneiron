//! The law of a finding over an import, held for any parts and any answer: what a claim comes from is said by the
//! pins of the parts it quotes, never by the model, and a quote counts only in the part it names.

use super::turns::{Message, PartPin};
use super::*;
use crate::body::forms::PassDone;
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::memory::{RecordBody, TABLE_RECORD};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::Stamp;
use proptest::prelude::*;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.dreamer.session"), &[name.as_bytes()])
}

fn place() -> Place {
    Place::whole_world(id("world"))
}

fn head(key: RowKey, nth: usize) -> Head {
    Head {
        key,
        place: place(),
        level: 0,
        at: Moment(0),
        session: id("session"),
        helper: false,
        stated: Stated::default(),
        after: None,
        nth,
    }
}

/// A page of one conversation: each turn asked or not, each of its parts (one to a message) by its kind and words.
fn page(turns: &[(bool, Vec<(&str, String)>)]) -> Page {
    let turns = turns.iter().enumerate().map(|(nth, (asked, parts))| {
        let key = RowKey::by_id(TABLE_TURN, id(&format!("turn {nth}")));
        let messages = parts.iter().enumerate().map(|(part, (kind, words))| {
            let of = format!("turn {nth} message {part}");
            let message = RowKey::by_id(TABLE_MESSAGE, id(&of));
            let source = if *kind == "tool_result" {
                Source::ToolOutput
            } else {
                Source::Imported
            };
            let pin = PartPin {
                session: id("session"),
                turn: key.clone(),
                message: message.clone(),
                part: 0,
                kind: kind.to_string(),
                source,
            };
            let part = Part {
                name: String::new(),
                pin,
                record: RowKey::by_id(TABLE_RECORD, id(&of)),
                says: json!({"kind": kind}),
                words: Some(words.clone()),
            };
            Message {
                key: message,
                id: of.into(),
                parts: vec![part],
            }
        });
        let messages = messages.collect();
        Turn {
            head: head(key, nth),
            asked: *asked,
            messages,
            level: 0,
            marks: None,
        }
    });
    let entity = |name: &str, label: &str| Beside {
        name: name.to_string(),
        key: RowKey::by_id(TABLE_ENTITY, id(label)),
        kind: Name::new("people.person"),
        subject: true,
        here: label != "Tomas",
        text: label.to_string(),
        level: 0,
    };
    let beside = vec![entity("S1", "Mira"), entity("S2", "Tomas")];
    Page::of(turns.collect(), BTreeSet::new(), beside, Some(2))
}

/// The claim of the first finding of an answer, when it stands.
fn claim(page: &Page, finding: &Value) -> Option<NewClaim> {
    let evidence = page.evidence();
    Some(Finding::of(finding, page, &evidence)?.claim(page, &place()))
}

fn finding(evidence: Value) -> Value {
    json!({"about": "S1", "word": "dreamer.finding.change", "finding": "Something changed.", "evidence": evidence})
}

const KINDS: [&str; 4] = ["text", "reasoning", "tool_call", "tool_result"];

proptest! {
    /// Any parts, any of them quoted, whatever source, kind and speaker the answer claims for them.
    #[test]
    fn a_claim_comes_from_the_pins_of_the_parts_it_quotes(
        parts in prop::collection::vec((0..KINDS.len(), "[a-c ]{0,6}"), 1..6),
        picks in prop::collection::vec(any::<prop::sample::Index>(), 1..4),
        lie in "user_stated|text|tool_result|Observed",
    ) {
        // Each part says a word of its own, among words the others may say too.
        let parts: Vec<(&str, String)> =
            parts
                .iter()
                .enumerate()
                .map(|(nth, (kind, more))| (KINDS[*kind], format!("{more}own{nth}.")))
                .collect();
        let page = page(&[(true, parts.clone())]);
        let picked: BTreeSet<usize> = picks.iter().map(|pick| pick.index(parts.len())).collect();
        let quoted = |nth: &usize| {
            json!({"from": format!("E{}", nth + 1), "quote": format!("own{nth}."), "source": lie, "kind": lie})
        };
        let mut stating = finding(picked.iter().map(quoted).collect());
        for field in ["source", "kind", "speaker", "written_from", "approval"] {
            stating[field] = lie.clone().into();
        }
        let new = claim(&page, &stating).expect("every quote is in its part");
        let tool = picked.iter().any(|nth| parts[*nth].0 == "tool_result");
        prop_assert_eq!(new.source, if tool { Source::ToolOutput } else { Source::Imported });
        let all: Vec<&Part> = page.parts().map(|(_, part)| part).collect();
        let cited = picked.iter().map(|nth| all[*nth]);
        let cited = cited.flat_map(|part| [&part.pin.turn, &part.pin.message, &part.record]);
        let expected: BTreeSet<RowKey> = cited.cloned().collect();
        prop_assert_eq!(new.written_from.into_iter().collect::<BTreeSet<_>>(), expected);
    }

    /// The same words in two parts are two pieces of evidence, and a quote of one part under another's name is none.
    #[test]
    fn a_quote_counts_only_in_the_part_it_names(shared in "[a-z]{3,8}", from in 0..2usize, of in 0..2usize) {
        let said = |nth: usize| format!("{shared} said{nth}");
        let parts = vec![("text", said(0)), ("reasoning", said(1))];
        let page = page(&[(true, parts)]);
        let name = format!("E{}", from + 1);
        let own = finding(json!([{"from": name, "quote": format!("{shared} said{of}")}]));
        prop_assert_eq!(claim(&page, &own).is_some(), from == of);
        let both = finding(json!([{"from": name, "quote": shared}]));
        let other = finding(json!([{"from": format!("E{}", 2 - from), "quote": shared}]));
        let (one, two) = (claim(&page, &both).unwrap(), claim(&page, &other).unwrap());
        prop_assert_ne!(key_of(&one), key_of(&two));
        prop_assert_eq!(key_of(&one), key_of(&claim(&page, &both).unwrap()));
    }
}

/// What does not stand is no claim: no evidence, a subject or a word that was not offered, one good quote beside a
/// bad one, evidence of a turn that only stands near. Such a turn may support a finding of an asked one.
#[test]
fn a_finding_that_rests_on_nothing_asked_is_no_claim() {
    let near = vec![("text", "Tomas said so before.".to_string())];
    let page = page(&[
        (true, vec![("text", "Mira moved.".to_string())]),
        (false, near),
    ]);
    let good = json!({"from": "E1", "quote": "Mira moved."});
    let beside = json!({"from": "E2", "quote": "said so before"});
    assert!(claim(&page, &finding(json!([good]))).is_some());
    for evidence in [
        json!([]),
        json!([beside]),
        json!([good, {"from": "E1", "quote": "Mira left."}]),
        json!([{"from": "E9", "quote": "Mira"}]),
    ] {
        assert!(
            claim(&page, &finding(evidence.clone())).is_none(),
            "{evidence}"
        );
    }
    for (field, wrong) in [
        ("about", "S9"),
        ("about", "E1"),
        ("word", "memory.likes"),
        ("finding", " \n"),
    ] {
        let mut stating = finding(json!([good]));
        stating[field] = wrong.into();
        assert!(claim(&page, &stating).is_none(), "{field}: {wrong}");
    }
    let supported =
        claim(&page, &finding(json!([good, beside]))).expect("the asked turn's part is quoted");
    assert_eq!(
        supported
            .written_from
            .iter()
            .filter(|row| row.table == TABLE_TURN)
            .count(),
        2
    );
    // What it is about is no source of it, unless its own words are cited; a subject of another world has none here.
    let entities = |new: &NewClaim| {
        let entity = |row: &&RowKey| row.table == TABLE_ENTITY;
        new.written_from.iter().filter(entity).count()
    };
    assert_eq!(entities(&supported), 0);
    let own = claim(
        &page,
        &finding(json!([good, {"from": "S1", "quote": "Mira"}])),
    );
    assert_eq!(
        entities(&own.expect("the subject's words are its own row's")),
        1
    );
    assert!(
        claim(
            &page,
            &finding(json!([good, {"from": "S2", "quote": "Tomas"}]))
        )
        .is_none()
    );
}

/// One row in memory, as a view gives it.
struct One(RowKey, Row);

impl View for One {
    fn get(&self, key: &RowKey) -> Option<Row> {
        (*key == self.0).then(|| self.1.clone())
    }

    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }

    fn seq(&self) -> u64 {
        0
    }
}

/// The marks are found by the number the tagger gave its observation. The longer page of an owner whose turns are
/// read again very often reaches further, and a shorter one no less far.
#[test]
fn the_marks_are_found_by_the_taggers_number_as_far_as_the_owner_sets() {
    let turn = RowKey::by_id(TABLE_TURN, id("turn"));
    let observed = RecordBody {
        text: r#"{"mentions": [], "relations": null, "messages": []}"#.into(),
        fields: BTreeMap::new(),
        writer: Writer {
            id: id("tagger"),
            class: WriterClass::Outside,
        },
        source: Source::Inferred,
        level: 0,
        occurred: None,
    };
    let stamp = Stamp {
        who: id("tagger"),
        when: Moment(0),
        basis: id("act"),
        machine: id("machine"),
    };
    let body = postcard::to_allocvec(&observed).expect("plain data");
    let row = Row::new(pack_tagging::kinds::OBSERVATION, place(), stamp, body);
    let found = |made: u64, page: usize| {
        let view = One(
            pack_tagging::forms::observation_key(&turn, made),
            row.clone(),
        );
        let read = Turn::read(&view, head(turn.clone(), 0), true, page);
        read.marks.is_some()
    };
    assert!(found(0, 64) && found(255, 64) && found(255, 1));
    assert!(!found(300, 64) && found(300, 301));
}

/// The pass's own answer grew at its end: one that found nothing is byte for byte the one from before, which reads.
#[test]
fn an_answer_kept_from_before_the_findings_still_reads() {
    let note = EntityId(id("note"));
    let before = postcard::to_allocvec(&(note, 3u32)).expect("plain data");
    let mut done: PassDone = postcard::from_bytes(&before).expect("it ends before the findings");
    assert_eq!((done.note, done.sources, done.findings.len()), (note, 3, 0));
    assert_eq!(postcard::to_allocvec(&done).expect("plain data"), before);
    done.findings.push(RowKey::by_id(TABLE_ENTITY, id("found")));
    let bytes = postcard::to_allocvec(&done).expect("plain data");
    let read: PassDone = postcard::from_bytes(&bytes).expect("it reads back");
    assert_eq!(read, done);
    let text = serde_json::to_string(&done).expect("plain data");
    let read: PassDone = serde_json::from_str(&text).expect("it reads back as text");
    assert_eq!(read, done);
}

/// A model may set its object in a fence or in words; an answer without the object, or without a note, is none.
#[test]
fn an_answer_reads_only_as_the_object_asked_for() {
    let object = r#"{"note": "One line.", "findings": []}"#;
    for text in [
        object.to_string(),
        format!("```json\n{object}\n```"),
        format!("Here: {object}"),
    ] {
        assert!(Answered::read(&text).is_some(), "{text}");
    }
    for text in [
        "",
        "One line.",
        "}{",
        r#"{"note": " "}"#,
        r#"{"findings": []}"#,
        r#"{"note": "cut"#,
    ] {
        assert!(Answered::read(text).is_none(), "{text}");
    }
}
