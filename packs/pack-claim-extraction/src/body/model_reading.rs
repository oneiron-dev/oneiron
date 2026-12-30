//! The reading by a model, for a row with no saved tags (PORT of the old `executor/extraction.rs` request and of
//! `executor/extraction/wire.rs` binding, through the ported `call_labels`, `reply_wire`, `quote_binding` and
//! `declared_people`). The model is shown call-local labels only, never an id of the vault; the reply's quotes and
//! people are bound by code to the texts the call showed. The call is `model.generate.unkept`: the answer carries the
//! passage's words and is kept nowhere. A held call is awaited through the Gate. The call names in `binds` every row
//! whose words go into its request (the source, each text row, listed entities and claims, and the vault's fork of
//! the instruction where it keeps one), so that a yes is judged on them, and the hub's
//! fill turn at the call's place (its page, section 0a, "A CALLER HELD FIRST"), so that one yes carries the walk.
//! The parts of an imported turn go out each with its kind and its place in the turn (`imported`); a quote is bound to
//! the one part it names, never to the turn.
//! NEED-NOW CE3-N1: an edit appended to a message's document is no row version the core checks at the yes.

use super::imported;
use super::reads::{per_mille, role_of};
use crate::call_labels::{CallLabelMap, LabelKind};
use crate::declared_people::{ServedTurn, bind_people, person_is_evidenced};
use crate::forms::{ByteSpan, Candidate, Cited, LeftOut, LeftOutWhy, MadeFrom, SourceAt, Speaker, Subject};
use crate::model_forms::{Bind, CallAnswered, CallAsked, Finish, Message, Part, Role};
use crate::quote_binding::QuoteBinding;
use crate::reply_wire::{CandidateSubject, Evidence, ReplyFinish, check_extraction_reply, decode_ref, prospective_queries, resolve_subject};
use crate::screen_score::NOVELTY_WINDOW_TURNS;
use crate::talk::TextSeen;
use crate::theirs;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{
    ApprovalState, BeliefState, ClaimBody, EntityBody, Filter, TABLE_CLAIM, TABLE_ENTITY,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActInput, CoreCalls, HeldAct, InnerCall};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The extractor's instruction as the pack ships it: the system part of every reading, whose words are those in force
/// (`CoreCalls::text_in_force`). The core stores and hashes it.
pub const EXTRACTOR_TEXT: &str = include_str!("../../EXTRACTOR.md");
/// The path it is declared under.
pub const EXTRACTOR_FILE: &str = "EXTRACTOR.md";

/// What one reading gave.
pub(super) enum Reading {
    Read {
        candidates: Vec<Candidate>,
        left: Vec<LeftOut>,
        resumed: bool,
    },
    /// The model's call is held: wait on that inner act so the Gate resumes this act when it settles.
    Held(HeldAct),
    /// No reading was served (no offer, a refusal, an instruction that is not to be had, a reply that breaks its
    /// contract).
    NotRead,
}

fn finish(finish: &Finish) -> ReplyFinish {
    match finish {
        Finish::Stop => ReplyFinish::Stop,
        Finish::Length => ReplyFinish::Length,
        Finish::ToolCalls => ReplyFinish::ToolCalls,
        Finish::ContentFiltered => ReplyFinish::ContentFiltered,
        Finish::Cancelled => ReplyFinish::Cancelled,
        Finish::Incomplete => ReplyFinish::Incomplete,
        Finish::Other { .. } => ReplyFinish::Other,
    }
}

/// Whether the purpose `extraction` is served on this machine only, as the serving pack's `model.offers` answers in
/// this act (G109, good defaults B11): every offer that can serve a reading runs here. A refused or unreadable answer
/// proves nothing.
pub(super) fn served_at_home(core: &dyn CoreCalls) -> bool {
    let asked = forms_model_call::OffersAsked { bind: Bind::Purpose("extraction".into()), kind: forms_model_call::CallKind::Generate };
    let Ok(args) = postcard::to_allocvec(&asked) else { return false };
    match core.call_verb(&theirs::MODEL_OFFERS, &ActInput { args, ..ActInput::default() }.encode()) {
        // The answer's first part is `OffersShown`: a reader of it alone reads the same.
        InnerCall::Done(bytes) => postcard::from_bytes::<forms_model_call::OffersShown>(&bytes)
            .is_ok_and(|shown| forms_model_call::served_on_this_machine_only(&shown)),
        _ => false,
    }
}

/// Bound both Memory reads, and leave out overlong fields rather than cut a name or fact in two.
const CONTEXT_ROWS: usize = 32;
const CONTEXT_FIELD_BYTES: usize = 512;

fn prompt_field(text: &str) -> bool {
    // Even a display label or a claim value can itself contain a stored id (33 bytes in hex).
    text.len() <= CONTEXT_FIELD_BYTES
        && !text.trim().is_empty()
        && !text.split(|c: char| !c.is_ascii_hexdigit()).any(|s| s.len() >= 66)
}

/// Show only words allowed on the same route as the sources. Keep the entity versions on
/// this side of the call: a reply may name only the very row that supplied its label.
fn show_known(
    core: &dyn CoreCalls,
    view: &dyn View,
    place: Place,
    at_home: &mut Option<bool>,
    labels: &mut CallLabelMap<RowKey>,
    request: &mut Value,
) -> BTreeMap<RowKey, Id> {
    let filter = Filter { inside: Some(place), ..Filter::default() };
    let mut allowed = |band| {
        band == level::PUBLIC || (forms_model_call::may_hand_to_model(band, true)
            && *at_home.get_or_insert_with(|| served_at_home(core)))
    };
    let mut versions = BTreeMap::new();
    let mut known_entities = Vec::new();
    for seen in core.memory().read_rows(view, &TABLE_ENTITY, &filter, CONTEXT_ROWS) {
        if seen.row.place != place || seen.row.kind == theirs::NOTES_PRIVATE_NOTE
            || Id::from_stored(&seen.key.key).is_none()
        {
            continue;
        }
        let Some(entity) = seen.row.read::<EntityBody>() else { continue };
        if !prompt_field(&entity.label) || !allowed(entity.level) {
            continue;
        }
        let label = labels.assign(LabelKind::Entity, seen.key.clone());
        known_entities.push(json!({ "ref": label.to_string(), "label": entity.label }));
        versions.insert(seen.key, seen.row.version());
    }
    if versions.is_empty() {
        return versions;
    }

    // Unlike the screen's shingle sets, the model needs the actual facts in its novelty window.
    let mut novelty_window = Vec::new();
    for seen in core.memory().read_rows(view, &TABLE_CLAIM, &filter, CONTEXT_ROWS) {
        let Some(claim) = seen.row.read::<ClaimBody>() else { continue };
        let key = RowKey::by_id(TABLE_ENTITY, claim.subject.0);
        let Some(subject) = labels.label(LabelKind::Entity, &key) else { continue };
        if seen.row.place != place
            || claim.approval != ApprovalState::Approved
            || claim.belief != BeliefState::Believed
            || !prompt_field(claim.predicate.as_str())
            || !prompt_field(&claim.value)
            || !allowed(claim.level)
        {
            continue;
        }
        let label = labels.assign(LabelKind::Claim, seen.key);
        novelty_window.push(json!({
            "ref": label.to_string(), "subject": subject.to_string(),
            "predicate": claim.predicate.as_str(), "value": claim.value,
        }));
        if novelty_window.len() == NOVELTY_WINDOW_TURNS {
            break;
        }
    }
    request["known_entities"] = Value::Array(known_entities);
    request["novelty_window"] = Value::Array(novelty_window);
    request["subjects"] = "For a known subject use its known_entities ref instead of declaring it. \
        Do not repeat facts in novelty_window. Only sources are evidence.".into();
    versions
}

/// One reading of `texts` (the pieces of one row the speakers admit).
#[allow(clippy::too_many_arguments)]
pub(super) fn read_by_model(
    core: &dyn CoreCalls,
    view: &dyn View,
    place: Place,
    source: &SourceAt,
    texts: &[TextSeen],
    hints: i64,
    admitted: &[Speaker],
    home_only: bool,
) -> Reading {
    let mut labels: CallLabelMap<RowKey> = CallLabelMap::default();
    let shown: BTreeMap<RowKey, String> = texts.iter().map(|t| (t.text_row.clone(), t.text.clone())).collect();
    let listed: Vec<serde_json::Value> = texts
        .iter()
        .zip(imported::labels(texts))
        .map(|(t, label)| {
            let source = labels.assign(LabelKind::Source, t.text_row.clone()).to_string();
            let speaker = t.speaker.word();
            let mut shown =
                serde_json::json!({ "ref": source, "speaker": speaker, "text": t.text });
            for (field, value) in label.iter().flat_map(|label| label.as_object()).flatten() {
                shown[field] = value.clone();
            }
            shown
        })
        .collect();
    let mut request = serde_json::json!({ "sources": listed, "questions_at_most": hints.max(0) });
    if texts.iter().any(|t| t.imported.is_some()) {
        request["about"] = imported::ABOUT.into();
    }
    // A public source may gain private context. Prove the route for this call only, and
    // restrict the bind through every attempt, including after a hold.
    let mut at_home = home_only.then_some(true);
    let known_place = texts
        .first()
        .map(|t| t.place)
        .filter(|p| texts.iter().all(|t| t.place == *p));
    let versions = match known_place {
        Some(known_place) => {
            show_known(core, view, known_place, &mut at_home, &mut labels, &mut request)
        }
        None => BTreeMap::new(),
    };
    let home_only = at_home == Some(true);
    let request = request.to_string();
    let Ok(instruction) = core.text_in_force(EXTRACTOR_FILE, EXTRACTOR_TEXT) else {
        return Reading::NotRead;
    };
    let call = CallAsked {
        bind: if home_only {
            Bind::Purpose("extraction".into()).on_device()
        } else {
            Bind::Purpose("extraction".into())
        },
        messages: vec![
            Message { role: Role::System, parts: vec![Part::Text { text: instruction.text, signature: None }] },
            Message { role: Role::User, parts: vec![Part::Text { text: request, signature: None }] },
        ],
        tools: Vec::new(),
        params: BTreeMap::new(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    };
    let Ok(args) = postcard::to_allocvec(&call) else { return Reading::NotRead };
    // NAMES[model-routing] section 0a: the fill turn of the place the hub's walk runs at.
    let fill_turn = RowKey::new(Name::new("model.fill"), postcard::to_allocvec(&place).expect("a place encodes"));
    let binds = [source.key.clone(), fill_turn].into_iter().chain(labels.rows().cloned());
    let binds: BTreeSet<RowKey> = binds.chain(instruction.read_from).collect();
    let input = ActInput { args, binds: binds.into_iter().collect(), ..ActInput::default() }.encode();
    let resumed = match core.inner_outcome(&theirs::MODEL_GENERATE, &input) {
        Some(InnerCall::Refused(refusal))
            if refusal.word == core_pack_api::words::NO_INNER_OUTCOME =>
        {
            false
        }
        outcome => outcome.is_some(),
    };
    let answered = match core.call_verb(&theirs::MODEL_GENERATE, &input) {
        InnerCall::Done(bytes) => postcard::from_bytes::<CallAnswered>(&bytes).ok(),
        InnerCall::Held(held) => return Reading::Held(held),
        _ => None,
    };
    // An answer that carries a failure (`partial`) is not conclusive, whatever its finish says: not read.
    let Some(answered) = answered.filter(|a| a.partial.is_none()) else { return Reading::NotRead };
    let text: String = answered.parts.iter().filter_map(|p| if let Part::Text { text, .. } = p { Some(text.as_str()) } else { None }).collect();
    let Ok(reply) = check_extraction_reply(&text, finish(&answered.finish)) else { return Reading::NotRead };
    let people = bind_people(&reply.persons, &labels, &shown);
    // A declared person stands only on words the reading was served, of a speaker the key admits (#8770).
    let served: BTreeMap<RowKey, ServedTurn<'_>> =
        texts
            .iter()
            .map(|t| (t.text_row.clone(), ServedTurn { served_live_turn: true, role: role_of(t.speaker), text: Some(t.text.as_str()) }))
            .collect();
    let roles: Vec<_> = admitted.iter().map(|s| role_of(*s)).collect();
    let (mut candidates, mut left) = (Vec::new(), Vec::new());
    let leave = |why| LeftOut { source: source.clone(), why };
    for item in &reply.candidates {
        let (subject, sources) = match resolve_subject(item, &labels, &people) {
            Ok(CandidateSubject::Declared(person))
                if person_is_evidenced(person, &served, &roles) =>
            {
                let subject = Subject::Named { kind: "person".into(), name: person.name.clone() };
                (subject, person.sources.as_slice())
            }
            Ok(CandidateSubject::Listed(entity)) => {
                (Subject::Entity { entity: entity.clone() }, &[][..])
            }
            _ => {
                left.push(leave(LeftOutWhy::NoSubject));
                continue;
            }
        };
        // Every citation must bind: one that names no source the call showed, or a quote not found exactly once in
        // its source, leaves the candidate out (old `quote_binding.rs` 74 to 94 and 121 to 126). EVERY one is
        // carried with its row's version, and so is every row that witnesses the person (old
        // `extraction_step/reply.rs` 391 to 416 and 431); all lie at one place, else the candidate is left out.
        let refs = item.get("evidence_refs").and_then(|refs| refs.as_array()).cloned().unwrap_or_default();
        let bound: Vec<Result<Evidence<RowKey>, QuoteBinding>> = refs.iter().map(|r| decode_ref(r, &labels, &shown).map_or(Err(QuoteBinding::QuoteNotFound), |b| b.evidence)).collect();
        if let Some(fault) = bound.iter().find_map(|b| b.as_ref().err()) {
            left.push(leave(if *fault == QuoteBinding::QuoteAmbiguous { LeftOutWhy::QuoteTwice } else { LeftOutWhy::QuoteNotFound }));
            continue;
        }
        let piece = |key: &RowKey| texts.iter().find(|t| &t.text_row == key);
        let cited: Option<Vec<(&TextSeen, Cited)>> = bound
            .into_iter()
            .map(|b| match b {
                Ok(Evidence::Range { source, start, end, whitespace_folded }) => {
                    let p = piece(&source)?;
                    Some((p, Cited { text: SourceAt { key: source, version: p.version }, quote: ByteSpan { start: start as u32, end: end as u32 }, whitespace_folded }))
                }
                _ => None,
            })
            .collect();
        let witnesses: Option<Vec<&TextSeen>> = sources.iter().map(piece).collect();
        let (Some(cited), Some(witnesses)) = (cited, witnesses) else {
            left.push(leave(LeftOutWhy::Unplaced));
            continue;
        };
        let Some((first, quoted)) = cited.first().cloned() else {
            left.push(leave(LeftOutWhy::QuoteNotFound));
            continue;
        };
        if cited.iter().map(|(p, _)| p).chain(witnesses.iter()).any(|p| p.place != first.place) {
            left.push(leave(LeftOutWhy::MixedPlaces));
            continue;
        }
        let witnesses = match &subject {
            Subject::Entity { entity } => {
                let current = core
                    .memory()
                    .read_row(view, entity)
                    .filter(|row| known_place == Some(first.place) && row.place == first.place)
                    .map(|row| row.version())
                    .filter(|version| versions.get(entity) == Some(version));
                let Some(version) = current else {
                    left.push(leave(LeftOutWhy::NoSubject));
                    continue;
                };
                vec![SourceAt { key: entity.clone(), version }]
            }
            Subject::Named { .. } => witnesses
                .into_iter()
                .map(|w| SourceAt { key: w.text_row.clone(), version: w.version })
                .collect(),
        };
        // A predicate is a string that is not empty, and a value is there: else the candidate is left out, said.
        let predicate = item.get("predicate").and_then(|p| p.as_str()).filter(|p| !p.trim().is_empty());
        let value = match item.get("value") {
            Some(serde_json::Value::String(s)) => Some(s.clone()),
            Some(serde_json::Value::Null) | None => None,
            Some(other) => Some(other.to_string()),
        };
        let (Some(predicate), Some(value)) = (predicate, value) else {
            left.push(leave(LeftOutWhy::Unstated));
            continue;
        };
        candidates.push(Candidate {
            source: source.clone(),
            place: first.place,
            text_row: first.text_row.clone(),
            passage: ByteSpan { start: 0, end: first.text.len() as u32 },
            quote: quoted.quote,
            whitespace_folded: quoted.whitespace_folded,
            subject,
            predicate: predicate.to_string(),
            value,
            confidence: per_mille(item.get("confidence").and_then(|c| c.as_f64()).unwrap_or(0.0) as f32),
            speaker: first.speaker,
            imported: first.imported.is_some() || first.speaker == Speaker::Counterparty,
            made_from: MadeFrom::Model,
            hints: prospective_queries(item).unwrap_or_default(),
            evidence: cited.into_iter().map(|(_, c)| c).collect(),
            witnesses,
        });
    }
    Reading::Read {
        candidates,
        left,
        resumed,
    }
}
