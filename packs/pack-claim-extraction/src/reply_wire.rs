// PORTED FROM crates/oneiron/src/dreamer_consolidation/executor/extraction/wire.rs @ fc850abbb26
//! The extraction reply's wire (FIX 7506): its contract's shape, and how a reply's call-local labels and quotes
//! bind to keys and byte ranges through its call's own map and the text the call showed (lines 31 to 195, 216 to
//! 288, 319 to 362, 463 to 541 of the old file). A shape fault refuses a reply; a well-formed label or quote that
//! binds nothing is a named result. No model-chosen id reaches a candidate. The old file's second shapes, for a
//! reply authored before its call (a fallback, FIX 7577) or from saved tags, are not carried: saved tags file
//! candidates directly (`relation_candidates`), and a fallback reply is the model verb's.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::call_labels::{CallLabel, CallLabelMap, LabelKind, SubjectLabel, new_person};
use crate::declared_people::{BoundPerson, DeclaredPerson, PersonBindings};
use crate::hint_text::normalize_hints;
use crate::quote_binding::{QuoteBinding, bind_quote};

/// Why an extraction reply is refused when its text is no JSON, even after [`reply_json`]'s one mend.
pub const NOT_JSON: &str = "extraction response must be JSON";
/// Why a reply whose JSON is not in its contract's shape is refused.
pub const BREAKS_CONTRACT: &str = "extraction response breaks its contract";
/// The longest reply text read: a ceiling on what the outside writes, far above a reply's size.
pub const REPLY_MAX_BYTES: usize = 1 << 24;

/// How the model's reply ended, as the model verb tells it.
// NAMES[model-routing]: the finish of `model.generate`'s answer; built against its brief until its names land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyFinish {
    Stop,
    Length,
    ContentFiltered,
    Cancelled,
    ToolCalls,
    Incomplete,
    /// A provider that reports no finish.
    Other,
}

/// Whether `finish` lets an extraction reply's JSON stand (FIX 7807). A finish that says the reply is cut,
/// filtered, cancelled, partial or a tool turn refuses it; `Stop` and a provider that reports none keep it.
#[must_use]
pub const fn finish_is_whole(finish: ReplyFinish) -> bool {
    !matches!(
        finish,
        ReplyFinish::Length
            | ReplyFinish::ContentFiltered
            | ReplyFinish::Cancelled
            | ReplyFinish::ToolCalls
            | ReplyFinish::Incomplete
    )
}

/// An extraction reply in its contract's shape: candidates that are objects, and the people it declares.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtractionReply {
    pub candidates: Vec<Map<String, Value>>,
    pub persons: Vec<DeclaredPerson>,
}

#[derive(serde::Deserialize)]
struct WireReply {
    #[serde(default)]
    candidates: Vec<Map<String, Value>>,
    #[serde(default)]
    persons: Vec<WirePerson>,
}

#[derive(serde::Deserialize)]
struct WirePerson {
    id: String,
    name: String,
    evidence_turn_refs: Vec<String>,
}

/// The reply's text as JSON. One narrow repair runs: a reply that stopped one `}` short (it parses to the end,
/// ended on `Stop`, and ends on the candidates' `]`) gets exactly one `}` appended, and the result must still
/// parse. No other text is mended.
///
/// # Errors
///
/// [`NOT_JSON`].
pub fn reply_json(text: &str, finish: ReplyFinish) -> Result<Value, &'static str> {
    if text.len() > REPLY_MAX_BYTES {
        return Err(NOT_JSON);
    }
    let text = text.trim();
    match serde_json::from_str::<Value>(text) {
        Ok(reply) => Ok(reply),
        Err(error)
            if error.is_eof()
                && finish == ReplyFinish::Stop
                && text.starts_with('{')
                && text.ends_with(']') =>
        {
            serde_json::from_str(&format!("{text}}}")).map_err(|_| NOT_JSON)
        }
        Err(_) => Err(NOT_JSON),
    }
}

/// `reply` as an extraction reply, refused unless it has the contract's shape: an object, each person an object
/// whose id is a `new:P<n>` declaration, its name not empty, and one or more well-formed source labels. Other keys
/// are outside the contract.
///
/// # Errors
///
/// [`BREAKS_CONTRACT`].
pub fn contract_reply(reply: Value) -> Result<ExtractionReply, &'static str> {
    // A derived struct also reads a JSON array positionally; the contract names objects only.
    let objects = reply.is_object()
        && reply
            .get("persons")
            .and_then(Value::as_array)
            .is_none_or(|people| people.iter().all(Value::is_object));
    if !objects {
        return Err(BREAKS_CONTRACT);
    }
    let reply: WireReply = serde_json::from_value(reply).map_err(|_| BREAKS_CONTRACT)?;
    let well_formed = reply.persons.iter().all(|person| {
        new_person(&person.id).is_some()
            && !person.name.is_empty()
            && !person.evidence_turn_refs.is_empty()
            && person
                .evidence_turn_refs
                .iter()
                .all(|source| CallLabel::parse(source).is_some())
    });
    if !well_formed {
        return Err(BREAKS_CONTRACT);
    }
    Ok(ExtractionReply {
        candidates: reply.candidates,
        persons: reply
            .persons
            .into_iter()
            .map(|p| DeclaredPerson {
                id: p.id,
                name: p.name,
                evidence_labels: p.evidence_turn_refs,
            })
            .collect(),
    })
}

/// The extraction step's check: the reply finished whole and meets the contract, each of its candidates included,
/// or it is refused. A candidate names a `subject` label (a listed `P<n>` or a declared `new:P<n>`), a string
/// `predicate`, a `value` that is not null, a `confidence` from 0 to 1, one or more evidence refs of the shape
/// [`decode_ref`] reads, and hints that are strings within their rule. A candidate that meets them but breaks a
/// rule (a label its call did not show) is the decode's to skip, never a refusal here.
///
/// # Errors
///
/// The reason, naming the first candidate and field at fault.
pub fn check_extraction_reply(text: &str, finish: ReplyFinish) -> Result<ExtractionReply, String> {
    if !finish_is_whole(finish) {
        return Err(format!(
            "extraction reply did not finish whole ({finish:?})"
        ));
    }
    let reply = reply_json(text, finish)
        .and_then(contract_reply)
        .map_err(str::to_owned)?;
    for (index, candidate) in reply.candidates.iter().enumerate() {
        if let Some(field) = contract_fault(candidate) {
            return Err(format!(
                "extraction candidate {index} breaks its contract at {field}"
            ));
        }
    }
    Ok(reply)
}

/// The first contract field `candidate` gets wrong, if any, in the old order.
fn contract_fault(candidate: &Map<String, Value>) -> Option<&'static str> {
    let confidence = candidate.get("confidence").and_then(Value::as_f64);
    let refs = candidate.get("evidence_refs").and_then(Value::as_array);
    [
        (
            "subject",
            candidate
                .get("subject")
                .and_then(Value::as_str)
                .is_some_and(|s| SubjectLabel::parse(s).is_some()),
        ),
        (
            "predicate",
            candidate.get("predicate").is_some_and(Value::is_string),
        ),
        (
            "value",
            candidate.get("value").is_some_and(|value| !value.is_null()),
        ),
        (
            "confidence",
            confidence.is_some_and(|confidence| (0.0..=1.0).contains(&confidence)),
        ),
        (
            "evidence_refs",
            refs.is_some_and(|refs| {
                !refs.is_empty() && refs.iter().all(|cited| wire_ref(cited).is_ok())
            }),
        ),
        (
            "prospective_queries",
            prospective_queries(candidate).is_ok(),
        ),
    ]
    .into_iter()
    .find_map(|(field, met)| (!met).then_some(field))
}

/// A candidate's optional hints, read and normalized (`hint_text`).
///
/// # Errors
///
/// The reason the hints are refused.
pub fn prospective_queries(candidate: &Map<String, Value>) -> Result<Vec<String>, &'static str> {
    let Some(queries) = candidate.get("prospective_queries") else {
        return Ok(Vec::new());
    };
    let queries = queries
        .as_array()
        .ok_or("prospective_queries must be strings")?;
    let hints = queries
        .iter()
        .map(|q| q.as_str().ok_or("prospective_queries must be strings"))
        .collect::<Result<Vec<_>, _>>()?;
    normalize_hints(&hints).map_err(|_| "prospective_queries break the hint rule")
}

/// An evidence ref's shape: `{"source": label, "quote": words}` with words that are not empty, or
/// `{"claim": label}`; never both, never neither, each label well formed.
enum WireRef<'v> {
    Quote { source: &'v str, quote: &'v str },
    Claim(&'v str),
}

fn wire_ref(value: &Value) -> Result<WireRef<'_>, &'static str> {
    let object = value.as_object().ok_or("evidence ref must be an object")?;
    let quote = object
        .get("quote")
        .map(|quote| quote.as_str().ok_or("evidence quote must be a string"))
        .transpose()?;
    match (
        label_field(object, "source")?,
        quote,
        label_field(object, "claim")?,
    ) {
        (Some(_), Some(""), None) => Err(QuoteBinding::EmptyQuote.name()),
        (Some(source), Some(quote), None) => Ok(WireRef::Quote { source, quote }),
        (None, None, Some(claim)) => Ok(WireRef::Claim(claim)),
        _ => Err("evidence must cite a quote or a claim"),
    }
}

fn label_field<'v>(
    object: &'v Map<String, Value>,
    key: &str,
) -> Result<Option<&'v str>, &'static str> {
    object
        .get(key)
        .map(|value| {
            value
                .as_str()
                .filter(|text| CallLabel::parse(text).is_some())
                .ok_or("invalid evidence label")
        })
        .transpose()
}

/// Where one evidence ref binds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Evidence<Id> {
    /// A listed claim.
    Claim(Id),
    /// The one byte range of a source's shown text the quote names; `whitespace_folded` marks the weaker path.
    Range {
        source: Id,
        start: usize,
        end: usize,
        whitespace_folded: bool,
    },
}

/// One evidence ref as the code binds it: the source its label names, when its call showed one, and where it
/// binds, or the named result it binds none with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundRef<Id> {
    pub source: Option<Id>,
    pub evidence: Result<Evidence<Id>, QuoteBinding>,
}

/// `value` as an evidence ref bound through the call's `labels` and the text it showed of each source (`shown`):
/// a quote to the one byte range of its source's shown text it names, a claim label to its listed claim.
///
/// # Errors
///
/// A shape fault; a ref that binds nothing is `Ok` and carries its named result.
pub fn decode_ref<Id: Ord + Clone>(
    value: &Value,
    labels: &CallLabelMap<Id>,
    shown: &BTreeMap<Id, String>,
) -> Result<BoundRef<Id>, &'static str> {
    match wire_ref(value)? {
        WireRef::Claim(label) => {
            let claim = labels.resolve_as(LabelKind::Claim, label).cloned();
            let evidence = claim
                .clone()
                .map(Evidence::Claim)
                .ok_or(QuoteBinding::UnknownSourceLabel);
            Ok(BoundRef {
                source: claim,
                evidence,
            })
        }
        WireRef::Quote { source, quote } => {
            let named = labels
                .named_source(source)
                .and_then(|id| Some((id.clone(), shown.get(id)?)));
            let source = named.as_ref().map(|(id, _)| id.clone());
            let evidence = match (
                bind_quote(named.as_ref().map(|(_, text)| text.as_str()), quote),
                &source,
            ) {
                (
                    QuoteBinding::Bound {
                        start,
                        end,
                        whitespace_folded,
                    },
                    Some(id),
                ) => Ok(Evidence::Range {
                    source: id.clone(),
                    start,
                    end,
                    whitespace_folded,
                }),
                (QuoteBinding::Bound { .. }, None) => Err(QuoteBinding::UnknownSourceLabel),
                (fault, _) => Err(fault),
            };
            Ok(BoundRef { source, evidence })
        }
    }
}

/// The subject a candidate names: a listed entity's key, or a person the reply declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateSubject<'a, Id> {
    Listed(&'a Id),
    Declared(&'a BoundPerson<Id>),
}

/// The subject `item` names. A well-formed label the call did not list is not admitted, as a person whose
/// declaration bound nothing is not (`PersonBindingUnavailable`).
///
/// # Errors
///
/// The reason, as the old file named it.
pub fn resolve_subject<'a, Id: Ord + Clone>(
    item: &Map<String, Value>,
    labels: &'a CallLabelMap<Id>,
    people: &'a PersonBindings<Id>,
) -> Result<CandidateSubject<'a, Id>, &'static str> {
    let subject = item
        .get("subject")
        .and_then(Value::as_str)
        .and_then(SubjectLabel::parse)
        .ok_or("extracted candidate names no subject")?;
    match subject {
        SubjectLabel::Listed(label) if label.kind() == LabelKind::Entity => labels
            .resolve(label)
            .map(CandidateSubject::Listed)
            .ok_or("extracted candidate names an unlisted subject"),
        SubjectLabel::Listed(_) => Err("extracted candidate names an unlisted subject"),
        SubjectLabel::NewPerson(number) => people
            .subject(number)
            .map(CandidateSubject::Declared)
            .ok_or("extracted candidate's declared person bound no id (PersonBindingUnavailable)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declared_people::bind_people;
    use serde_json::json;

    /// FIX 7807 and the one mend: a cut reply is refused; one missing `}` after the candidates is mended once.
    #[test]
    fn a_reply_cut_short_is_refused_and_only_one_missing_brace_is_mended() {
        assert!(check_extraction_reply(r#"{"candidates":[]}"#, ReplyFinish::Length).is_err());
        assert!(check_extraction_reply(r#"{"candidates":[]}"#, ReplyFinish::Other).is_ok());
        assert!(reply_json(r#"{"candidates":[]"#, ReplyFinish::Stop).is_ok());
        assert_eq!(
            reply_json(r#"{"candidates":[]"#, ReplyFinish::Other),
            Err(NOT_JSON)
        );
        assert_eq!(
            reply_json(r#"{"a":{"candidates":[]"#, ReplyFinish::Stop),
            Err(NOT_JSON)
        );
        assert_eq!(reply_json("not json", ReplyFinish::Stop), Err(NOT_JSON));
    }

    #[test]
    fn the_contract_names_objects_and_well_formed_declarations_only() {
        assert_eq!(contract_reply(json!([])), Err(BREAKS_CONTRACT));
        assert_eq!(
            contract_reply(json!({"candidates": [1]})),
            Err(BREAKS_CONTRACT)
        );
        assert_eq!(
            contract_reply(json!({"persons": [["new:P1", "Ann", ["T1"]]]})),
            Err(BREAKS_CONTRACT)
        );
        for person in [
            json!({"id": "P1", "name": "Ann", "evidence_turn_refs": ["T1"]}),
            json!({"id": "new:P1", "name": "", "evidence_turn_refs": ["T1"]}),
            json!({"id": "new:P1", "name": "Ann", "evidence_turn_refs": []}),
            json!({"id": "new:P1", "name": "Ann", "evidence_turn_refs": ["0123abcd"]}),
        ] {
            assert_eq!(
                contract_reply(json!({"persons": [person]})),
                Err(BREAKS_CONTRACT)
            );
        }
        let reply = contract_reply(json!({"persons": [{"id": "new:P1", "name": "Ann", "evidence_turn_refs": ["T1"]}], "other": 1}))
            .expect("in contract");
        assert_eq!(reply.persons[0].evidence_labels, vec!["T1".to_owned()]);
    }

    /// #8567's malformed operand, as the extraction step refuses it: a confidence outside 0 to 1; first field first.
    #[test]
    fn a_candidate_is_refused_at_its_first_faulty_field_in_order() {
        let good = json!({"subject": "P1", "predicate": "lives_in", "value": "Lakeport", "confidence": 0.7,
            "evidence_refs": [{"source": "T1", "quote": "Lakeport"}], "prospective_queries": ["where does Kai live"]});
        let text = |candidate: &Value| json!({"candidates": [candidate]}).to_string();
        assert!(check_extraction_reply(&text(&good), ReplyFinish::Stop).is_ok());
        let fault = |patch: Value| {
            let mut candidate = good.as_object().unwrap().clone();
            for (key, value) in patch.as_object().unwrap() {
                candidate.insert(key.clone(), value.clone());
            }
            check_extraction_reply(&text(&Value::Object(candidate)), ReplyFinish::Stop).unwrap_err()
        };
        assert!(
            fault(json!({"subject": "0123abcd0123abcd0123abcd0123abcd"})).ends_with("at subject")
        );
        assert!(fault(json!({"value": null})).ends_with("at value"));
        assert!(fault(json!({"confidence": 1.01})).ends_with("at confidence"));
        assert!(fault(json!({"confidence": -0.1, "value": null})).ends_with("at value"));
        assert!(fault(json!({"evidence_refs": []})).ends_with("at evidence_refs"));
        assert!(
            fault(json!({"evidence_refs": [{"source": "T1", "quote": ""}]}))
                .ends_with("at evidence_refs")
        );
        assert!(
            fault(json!({"evidence_refs": [{"source": "T1", "quote": "x", "claim": "C1"}]}))
                .ends_with("at evidence_refs")
        );
        assert!(fault(json!({"prospective_queries": [1]})).ends_with("at prospective_queries"));
    }

    /// FIX 7506: a quote binds through the call's own labels and shown text; what binds nothing is named.
    #[test]
    fn evidence_binds_through_the_calls_labels_and_what_binds_nothing_is_named() {
        let mut labels = CallLabelMap::default();
        labels.assign(LabelKind::Turn, "turn-1");
        labels.assign(LabelKind::Claim, "claim-1");
        labels.assign(LabelKind::Entity, "entity-1");
        let shown = BTreeMap::from([("turn-1", "Kai moved to  Lakeport.".to_owned())]);
        let bound = decode_ref(
            &json!({"source": "T1", "quote": "to Lakeport"}),
            &labels,
            &shown,
        )
        .unwrap();
        assert_eq!(
            bound.evidence,
            Ok(Evidence::Range {
                source: "turn-1",
                start: 10,
                end: 22,
                whitespace_folded: true
            })
        );
        let claim = decode_ref(&json!({"claim": "C1"}), &labels, &shown).unwrap();
        assert_eq!(claim.evidence, Ok(Evidence::Claim("claim-1")));
        let unshown = decode_ref(&json!({"source": "T2", "quote": "x"}), &labels, &shown).unwrap();
        assert_eq!(
            (unshown.source, unshown.evidence),
            (None, Err(QuoteBinding::UnknownSourceLabel))
        );
        let entity = decode_ref(&json!({"source": "P1", "quote": "Kai"}), &labels, &shown).unwrap();
        assert_eq!(
            entity.evidence,
            Err(QuoteBinding::UnknownSourceLabel),
            "an entity is no source"
        );
        assert_eq!(
            decode_ref(&json!({"source": "turn-1", "quote": "x"}), &labels, &shown).unwrap_err(),
            "invalid evidence label"
        );

        let people = bind_people(
            &[DeclaredPerson {
                id: "new:P1".into(),
                name: "Kai".into(),
                evidence_labels: vec!["T1".into()],
            }],
            &labels,
            &shown,
        );
        let item = |subject: &str| json!({"subject": subject}).as_object().unwrap().clone();
        assert_eq!(
            resolve_subject(&item("P1"), &labels, &people),
            Ok(CandidateSubject::Listed(&"entity-1"))
        );
        assert!(matches!(
            resolve_subject(&item("new:P1"), &labels, &people),
            Ok(CandidateSubject::Declared(_))
        ));
        assert!(
            resolve_subject(&item("new:P2"), &labels, &people)
                .unwrap_err()
                .contains("PersonBindingUnavailable")
        );
        assert_eq!(
            resolve_subject(&item("C1"), &labels, &people),
            Err("extracted candidate names an unlisted subject")
        );
        assert_eq!(
            resolve_subject(&item("P9"), &labels, &people),
            Err("extracted candidate names an unlisted subject")
        );
    }
}
