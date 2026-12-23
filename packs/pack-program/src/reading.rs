//! THE SECOND READING (M3 piece 7, row m3-second-reading-dispatched): a handed-in row read again on another model's
//! route. A seat asks with the row's work id, its branch and its piece; the route is the one it names, else the
//! Setting [`crate::keys::READING_ROUTE`]; none is refused [`crate::words::NO_SECOND_ROUTE`], and the route the builder
//! handed in with is refused [`crate::words::SAME_ROUTE`]. The reading is dispatched as one model call on that route
//! (`model.generate.unkept` with the route as its role, inside the asker's act, as the Dreamer asks: the call is held
//! and the same act told again ends it). The reader's answer is read line by line: each `finding: <text>` is a finding
//! row on the task's row (its work id), signed as the reader's (the model that served and its offer) and naming the
//! route; a `verdict: <text>` line is the verdict. The hand-in's reading row keeps how many findings it left.

use crate::forms::{FindingRow, LandingSeen, Reading, ReadingArgs, ReadingRow, ReadingSeen};
use crate::{FINDING_ROW, READING_ROW, keys, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use std::collections::BTreeMap;

/// The brief the reader is asked with (the shape of a batch read: a brief, findings, a verdict), as the pack ships it. A
/// request carries the words in force (`CoreCalls::text_in_force`).
pub const BRIEF: &str = include_str!("../BRIEF.md");
/// The path it is declared under.
pub const BRIEF_FILE: &str = "BRIEF.md";

/// model-routing's names the reading calls (NAMES[model-routing]), as the Dreamer spells them.
pub mod outside {
    use core_pack_api::base::register::Name;
    pub const MODEL_OFFERS: Name = Name::new("model.offers");
    pub const MODEL_GENERATE_UNKEPT: Name = Name::new("model.generate.unkept");
    pub const MODEL_BIND: Name = Name::new("model.bind");
    pub const MODEL_ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    /// The Grant the pack asks for the reading: these four (the Dreamer's), no paid attempt.
    pub const POWERS: [Name; 4] = [MODEL_OFFERS, MODEL_GENERATE_UNKEPT, MODEL_BIND, MODEL_ATTEMPT_FREE_UNKEPT];
}

/// model-routing's forms the reading writes and reads (`forms.rs` there), fields and variants in its order: the
/// Dreamer's copy.
pub mod routing {
    use core_pack_api::rows::scope::Moment;
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Bind {
        Role(String),
        Purpose(String),
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub enum ReasoningKind {
        #[default]
        Full,
        Summary,
        Encrypted,
        Count,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum ImageContent {
        Base64 { data: String },
        Url { url: String },
    }
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub enum Part {
        Text { text: String, signature: Option<String> },
        Reasoning { text: String, signature: Option<String>, kind: ReasoningKind, data: Option<String> },
        ToolCall { call_id: String, name: String, input: String, signature: Option<String> },
        ToolResult { call_id: String, output: String, is_error: bool },
        Image { media_type: String, image: ImageContent },
        Audio { media_type: String, data: String },
        Vector { values: Vec<f32> },
        Score { index: u32, score: f32 },
        ImageMask { media_type: String, image: ImageContent },
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Role {
        System,
        User,
        Assistant,
        Tool,
    }
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Message {
        pub role: Role,
        pub parts: Vec<Part>,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ToolSpec {
        pub name: String,
        pub description: String,
        pub input_schema: String,
    }
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CallAsked {
        pub bind: Bind,
        pub messages: Vec<Message>,
        pub tools: Vec<ToolSpec>,
        pub params: BTreeMap<String, String>,
        pub schema: Option<String>,
        pub deadline: Option<Moment>,
        pub nobody_waits: bool,
        pub voice: Option<String>,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Finish {
        Stop,
        Length,
        ToolCalls,
        ContentFiltered,
        Cancelled,
        Other { name: String },
        Incomplete,
    }
    /// The head of the answer of a model call: the parts, the finish, then what the reading does not read.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CallAnsweredHead {
        pub parts: Vec<Part>,
        pub finish: Finish,
        pub usage: Option<[u64; 6]>,
        pub served_offer: String,
        pub served_model: String,
    }
}

pub fn reading_key(work: &str) -> RowKey {
    RowKey::new(READING_ROW, work.as_bytes().to_vec())
}

/// A finding's key: its work id, a zero byte, its number (four bytes, big end first).
fn finding_key(work: &str, number: u32) -> RowKey {
    let mut key = work.as_bytes().to_vec();
    key.push(0);
    key.extend_from_slice(&number.to_be_bytes());
    RowKey::new(FINDING_ROW, key)
}

/// The reading row the hand-in puts: the builder's route, no reading yet.
pub fn handed_in(work: &str, route: Option<String>) -> ReadingRow {
    ReadingRow { work: work.to_string(), builder_route: route.map(|r| r.trim().to_string()).filter(|r| !r.is_empty()), reading: None }
}

/// The findings and the verdict of a reader's answer: each line `finding: <text>` (a leading `- ` or `* ` and the
/// case of the word aside) and the last `verdict: <text>`. None: neither is in it.
pub fn findings_of(answer: &str) -> Option<(Vec<String>, Option<String>)> {
    let mut findings = Vec::new();
    let mut verdict = None;
    for line in answer.lines() {
        let line = line.trim().trim_start_matches(['-', '*']).trim();
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("finding:") {
            let text = line["finding:".len()..].trim();
            if !text.is_empty() {
                findings.push(text.to_string());
            }
        } else if lower.starts_with("verdict:") {
            verdict = Some(line["verdict:".len()..].trim().to_string());
        }
    }
    (!findings.is_empty() || verdict.is_some()).then_some((findings, verdict))
}

/// The route the reading goes on: the one asked, else the Setting; empty is none.
pub fn route_of(cx: &ActContext, asked: Option<&str>) -> Option<String> {
    let set = match cx.settings.get(&keys::READING_ROUTE) {
        Some(Value::Text(route)) => route.trim().to_string(),
        _ => String::new(),
    };
    asked.map(str::trim).filter(|r| !r.is_empty()).map(str::to_string).or((!set.is_empty()).then_some(set))
}

fn seen(view: &dyn View, work: &str, row: Option<ReadingRow>) -> ReadingSeen {
    let row = row.unwrap_or_else(|| handed_in(work, None));
    let act = row.reading.as_ref().map(|r| r.act.clone());
    let mut prefix = work.as_bytes().to_vec();
    prefix.push(0);
    let rows: Vec<FindingRow> = match &act {
        Some(act) => view.scan(&FINDING_ROW, &prefix).into_iter().filter_map(|(_, r)| r.read::<FindingRow>()).filter(|f| &f.reading == act).collect(),
        None => Vec::new(),
    };
    ReadingSeen { work: work.to_string(), builder_route: row.builder_route, findings: row.reading.as_ref().map_or(0, |r| r.findings), reading: row.reading, rows }
}

/// `program.reading`: the reading kept under a hand-in's work id.
pub fn read(view: &dyn View, work: String, handed: Option<LandingSeen>) -> Result<Answer, Refusal> {
    if handed.is_none() {
        return Err(Refusal::new(words::NOT_HANDED_IN, format!("nothing is handed in under the work id {work}")));
    }
    let row = view.get(&reading_key(&work)).and_then(|r| r.read::<ReadingRow>());
    Ok(Answer { output: crate::body::out(&seen(view, &work, row)), ..Answer::default() })
}


/// `program.second_reading`.
pub fn second_reading(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: ReadingArgs, handed: Option<LandingSeen>) -> Result<Answer, Refusal> {
    let Some(landing) = handed else {
        return Err(Refusal::new(words::NOT_HANDED_IN, format!("nothing is handed in under the work id {}: there is no row to read again", asked.work)));
    };
    let kept = view.get(&reading_key(&asked.work)).and_then(|r| r.read::<ReadingRow>()).unwrap_or_else(|| handed_in(&asked.work, None));
    let Some(route) = route_of(cx, asked.route.as_deref()) else {
        return Err(Refusal::new(
            words::NO_SECOND_ROUTE,
            format!("no second route is set: the reading names none and the Setting {} is empty; nothing was dispatched", keys::READING_ROUTE.as_str()),
        ));
    };
    if kept.builder_route.as_deref() == Some(route.as_str()) {
        return Err(Refusal::new(
            words::SAME_ROUTE,
            format!("the route {route} is the route of the builder who handed in {}: a second reading goes to another route; nothing was dispatched", asked.work),
        ));
    }
    // The brief as it is in force now; where it is not to be had nothing is dispatched.
    let brief = core.text_in_force(BRIEF_FILE, BRIEF)?;
    let text = format!("piece: {}\nbranch: {}\nhanded-in branch: {}\nhead: {}\nwork: {}\n", asked.piece.trim(), asked.branch.trim(), landing.branch, landing.head, asked.work);
    let call = routing::CallAsked {
        bind: routing::Bind::Role(route.clone()),
        messages: vec![
            routing::Message { role: routing::Role::System, parts: vec![routing::Part::Text { text: brief.text, signature: None }] },
            routing::Message { role: routing::Role::User, parts: vec![routing::Part::Text { text, signature: None }] },
        ],
        tools: Vec::new(),
        params: BTreeMap::new(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    };
    // The call names the rows the brief was read from: an erase of them ends a call that waits for a yes.
    let asked_with = ActInput {
        args: postcard::to_allocvec(&call).expect("plain data encodes"),
        binds: brief.read_from,
        ..ActInput::default()
    };
    let answered = match core.call_verb(&outside::MODEL_GENERATE_UNKEPT, &asked_with.encode()) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(Name::new("model.not_confirmed"), "the reading's model call ran before and its answer is not at hand")),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let Ok((head, _)) = postcard::take_from_bytes::<routing::CallAnsweredHead>(&answered) else {
        return Err(Refusal::new(words::READING_UNUSABLE, "the reader's answer does not read as model-routing's form"));
    };
    let answer: String = head.parts.iter().filter_map(|part| if let routing::Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("");
    let Some((found, verdict)) = findings_of(&answer) else {
        return Err(Refusal::new(words::READING_UNUSABLE, format!("the reader's answer on the route {route} has no 'finding:' line and no 'verdict:' line; nothing was kept")));
    };
    let act = cx.act.to_hex();
    let reading = Reading {
        act: act.clone(),
        asked_by: cx.actor.id,
        branch: asked.branch.trim().to_string(),
        piece: asked.piece.trim().to_string(),
        head: landing.head.clone(),
        route: route.clone(),
        reader: head.served_model.clone(),
        offer: head.served_offer.clone(),
        verdict,
        findings: u32::try_from(found.len()).unwrap_or(u32::MAX),
    };
    let rows: Vec<FindingRow> = found
        .into_iter()
        .enumerate()
        .map(|(i, text)| FindingRow {
            work: asked.work.clone(),
            number: u32::try_from(i + 1).unwrap_or(u32::MAX),
            text,
            reader: head.served_model.clone(),
            offer: head.served_offer.clone(),
            route: route.clone(),
            asked_by: cx.actor.id,
            reading: act.clone(),
        })
        .collect();
    let row = ReadingRow { work: asked.work.clone(), builder_route: kept.builder_route.clone(), reading: Some(reading.clone()) };
    let mut batch = Batch::new().put(Draft::of(reading_key(&asked.work), READING_ROW, cx.place, &row));
    for finding in &rows {
        batch = batch.put(Draft::of(finding_key(&asked.work, finding.number), FINDING_ROW, cx.place, finding));
    }
    let done = ReadingSeen { work: asked.work, builder_route: kept.builder_route, findings: reading.findings, reading: Some(reading), rows };
    Ok(Answer { batch, output: crate::body::out(&done), ..Answer::default() })
}

#[cfg(test)]
mod tests {
    use super::findings_of;

    #[test]
    fn a_readers_answer_reads_as_findings_and_a_verdict() {
        let (found, verdict) = findings_of("Some words first.\n- finding: the check never stops its server\nFinding: no test of the refusal\n\nverdict: hold, two findings").expect("it reads");
        assert_eq!(found, vec!["the check never stops its server".to_string(), "no test of the refusal".to_string()]);
        assert_eq!(verdict.as_deref(), Some("hold, two findings"));
        assert_eq!(findings_of("verdict: land"), Some((Vec::new(), Some("land".to_string()))), "no finding: the verdict alone");
        assert_eq!(findings_of("It looks fine to me."), None, "an answer with neither line is not a reading");
    }
}
