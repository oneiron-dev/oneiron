//! The body: ONE coded Dreamer pass (`dreamer.pass`). It reads the rows it is handed through the act's own view (the
//! caller's reader, narrowed by the Gate), asks the Dreamer's model ONCE through model-routing's
//! `model.generate.unkept`, and writes ONE `dreamer.note` whose `written_from` is every row it read: the reader rule
//! and the erase of a source then come from Memory's lineage. A refusal writes nothing and sends nothing. A pass
//! longer than one page (`dreamer.pass.rows_max` rows, `dreamer.pass.bytes_max` bytes of text) is read in pages: each
//! page is an inner pass with its own ask and note, and the pass writes one note from them. No length is refused.
//!
//! The steps (the model-call design, part e): the rows; the reads; the pages; the model's row by the switch and one
//! `model.bind` (every able offer of the switch's model, none paid by use; its moment starts the call's deadline, the
//! same at a run again); the ask, which waits on `Held`; the note.
//! The kept output is ids and a count, no word of the model, so a repeat of the call after `Held` finds it.

use crate::{PACK, keys, kinds, model, model_switch, note_fields};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ClaimBody, EntityBody, EntityId, NewEntity, RecordBody, Source, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use std::collections::BTreeMap;

/// The pack's verbs.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// One pass: read the rows named, ask the model once, write one note.
    pub const PASS: Name = Name::new("dreamer.pass");
}

/// The forms of the pass (postcard: fields in this order).
pub mod forms {
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::memory::EntityId;
    use core_pack_api::rows::store::RowKey;
    use serde::{Deserialize, Serialize};

    pub const PASS_ASKED: Name = Name::new("dreamer.form.pass_asked");
    pub const PASS_DONE: Name = Name::new("dreamer.form.pass_done");

    /// The input of `dreamer.pass`: the rows to read, by their keys.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PassAsked {
        pub rows: Vec<RowKey>,
    }

    /// The kept output: the note written and how many rows it was written from. No word of the model.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PassDone {
        pub note: EntityId,
        pub sources: u32,
    }

    /// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
    /// `core_pack_api::forms`): the pass's `args` inside the core's frame, and its kept output.
    pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
        w.form::<PassAsked>(PASS_ASKED);
        w.form::<PassDone>(PASS_DONE);
    }

    #[cfg(test)]
    mod walked {
        /// The door reads a verb's arguments as text through the form its declaration names: every form the
        /// declaration names is walked, none twice, and nothing is walked that it does not name.
        #[test]
        fn every_form_the_declaration_names_is_walked_once() {
            let mut walked = core_pack_api::FormNames::default();
            crate::forms(&mut walked);
            let count = walked.against(&crate::declaration()).unwrap_or_else(|why| panic!("{why}"));
            println!("forms walked: {count}");
        }
    }
}

/// The effect of the pass: the note it writes.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("dreamer.rows");
}

/// The words the pass answers with.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The pass wrote its note.
    pub const PASSED: Name = Name::new("dreamer.passed");
    pub const RECEIPTS: [Name; 1] = [PASSED];
    /// No row was named (the word's name is older than the pages: a pass of any length is read).
    pub const OVER_BOUND: Name = Name::new("dreamer.over_bound");
    /// A row that is not there or not shown to the caller: one answer for both.
    pub const SOURCE_NOT_SHOWN: Name = Name::new("dreamer.source_not_shown");
    /// Rows of two worlds: no one reads a note written from them.
    pub const TWO_WORLDS: Name = Name::new("dreamer.two_worlds");
    /// The pack's own act with no person behind it.
    pub const NEEDS_A_CALLER: Name = Name::new("dreamer.needs_a_caller");
    /// The role of the switch's position binds no able free offer of the switch's model.
    pub const MODEL_NOT_BOUND: Name = Name::new("dreamer.model_not_bound");
    /// An empty answer, or one over the bound: no second ask.
    pub const ANSWER_UNUSABLE: Name = Name::new("dreamer.answer_unusable");
    /// An input or an answer that does not read as its form.
    pub const UNREADABLE: Name = Name::new("dreamer.unreadable");
    pub const ERRORS: [Name; 7] = [OVER_BOUND, SOURCE_NOT_SHOWN, TWO_WORLDS, NEEDS_A_CALLER, MODEL_NOT_BOUND, ANSWER_UNUSABLE, UNREADABLE];
}

/// model-routing's names the pass calls, spelt as its names file writes them.
pub mod outside {
    use core_pack_api::base::register::Name;
    // NAMES[model-routing]
    pub const MODEL_OFFERS: Name = Name::new("model.offers");
    pub const MODEL_GENERATE_UNKEPT: Name = Name::new("model.generate.unkept");
    /// The two calls the walk of `model.generate.unkept` makes inside the pass's act: every holder on the way
    /// narrows them, so the pack holds their powers too (as agent-loop does).
    pub const MODEL_BIND: Name = Name::new("model.bind");
    pub const MODEL_ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    /// The Grant the pack asks: these four and nothing else (no `memory.write`, no paid attempt).
    pub const POWERS: [Name; 4] = [MODEL_OFFERS, MODEL_GENERATE_UNKEPT, MODEL_BIND, MODEL_ATTEMPT_FREE_UNKEPT];
}

/// model-routing's forms the pass reads and writes (NAMES[model-routing], `forms.rs`): fields and variants in its order.
pub mod routing {
    use core_pack_api::rows::scope::Moment;
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Bind {
        Role(String),
        Purpose(String),
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum CallKind {
        Generate,
        Embed,
        Rerank,
        Tag,
        Score,
        Transcribe,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OffersAsked {
        pub bind: Bind,
        pub kind: CallKind,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Locality {
        OnDevice,
        OwnServer,
        ThirdParty,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum PaidBy {
        Use,
        Plan,
        Free,
    }
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct OfferAble {
        pub offer: String,
        pub model: String,
        pub provider: String,
        pub locality: Locality,
        pub paid: PaidBy,
    }
    /// The head of `model.bind`'s answer: the moment of the bind, then what `model.offers` shows, the role and the
    /// able offers (what follows is not read). The Gate keeps the answer with the act that bound: a run again of
    /// that act is handed the SAME moment.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct BoundHead {
        pub at: Moment,
        pub role: String,
        pub able: Vec<OfferAble>,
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
    /// The head of the answer of a model call: the parts, the finish, then what this pass does not read.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct CallAnsweredHead {
        pub parts: Vec<Part>,
        pub finish: Finish,
        pub usage: Option<[u64; 6]>,
        pub served_offer: String,
        pub served_model: String,
    }
}

/// The instruction the model is asked with, the pinned file [`crate::files::PASS`].
pub const PASS_TEXT: &str = include_str!("../programs/pass.md");

/// Today's size of ONE PAGE of a pass: a longer pass is read page by page, never refused.
pub const ROWS_MAX: i64 = 64;
pub const BYTES_MAX: i64 = 65_536;

/// The body of the pack: the one entry `dreamer.pass`.
pub struct Dreamer {
    declaration: Declaration,
}

pub fn body() -> Dreamer {
    Dreamer::of(crate::declaration())
}

impl Dreamer {
    /// The body that answers for `declaration` (a test's other version of the pack's declaration).
    pub fn of(declaration: Declaration) -> Dreamer {
        Dreamer { declaration }
    }
}

impl CompiledBody for Dreamer {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(words::UNREADABLE, format!("{name} is no verb of this pack")))?;
        if name != &verbs::PASS {
            return Err(Refusal::new(words::UNREADABLE, format!("{name} has no entry in this body")));
        }
        let args = read_input(verb, &cx.place, input)?.args;
        let asked: forms::PassAsked = postcard::from_bytes(&args).map_err(|_| Refusal::new(words::UNREADABLE, "the input of dreamer.pass does not read as its form"))?;
        let kind = self.declaration.kinds.iter().find(|kind| kind.name == kinds::NOTE).expect("the pack declares its note");
        pass(cx, view, core, kind, &asked)
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}

fn int_key(cx: &ActContext, key: &Name, default: i64) -> i64 {
    match cx.settings.get(key) {
        Some(Value::Int(n)) => *n,
        _ => default,
    }
}

/// One row as the pass reads it: its text and its band.
struct Read {
    text: String,
    level: u8,
}

/// The text and band of a row the view shows; None where it shows no such row or no text of it.
fn read_one(view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Option<Read> {
    let row = view.get(key)?;
    if key.table == TABLE_ENTITY {
        let entity = row.read::<EntityBody>()?;
        let document = core.memory().read_document(view, EntityId(Id::from_stored(&key.key)?)).unwrap_or_default();
        let text = if document.trim().is_empty() { entity.label.clone() } else { format!("{}\n{}", entity.label, document) };
        Some(Read { text, level: entity.level })
    } else if key.table == TABLE_CLAIM {
        let claim = row.read::<ClaimBody>()?;
        Some(Read { text: format!("{}: {}", claim.predicate, claim.value), level: claim.level })
    } else if key.table == TABLE_RECORD {
        let record = row.read::<RecordBody>()?;
        Some(Read { text: record.text, level: record.level })
    } else {
        None
    }
}

/// A row's key as the model reads it: its table and its key in hex.
fn key_text(key: &RowKey) -> String {
    let hex: String = key.key.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}/{}", key.table, hex)
}

fn pass(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, kind: &core_pack_api::rows::store::KindDecl, asked: &forms::PassAsked) -> Result<Answer, Refusal> {
    // A pass is a person's call: the pack's own act has nobody whose reader narrows what it reads.
    if cx.is_own_act_of(&PACK) {
        return Err(Refusal::new(words::NEEDS_A_CALLER, "a pass is called by a person; the pack's own act has no caller"));
    }
    // 1. THE ROWS, each once. A pass of any length is read: a long one in pages (step 2b), never refused.
    let mut rows: Vec<RowKey> = Vec::new();
    for key in &asked.rows {
        if !rows.contains(key) {
            rows.push(key.clone());
        }
    }
    if rows.is_empty() {
        return Err(Refusal::new(words::OVER_BOUND, "a pass reads at least one row; none was named"));
    }
    // 2. READ each row through the act's own view.
    let mut read = Vec::with_capacity(rows.len());
    let mut world = None;
    for key in &rows {
        let Some(one) = read_one(view, core, key) else {
            return Err(Refusal::new(words::SOURCE_NOT_SHOWN, "a row named is not there or not shown to the caller"));
        };
        let at = view.get(key).map(|row| row.place.world);
        if world.is_some() && at.is_some() && world != at {
            return Err(Refusal::new(words::TWO_WORLDS, "the rows are of two worlds: no one would read the note"));
        }
        world = world.or(at);
        read.push(one);
    }
    // 2b. PAGES: more rows or more text than one page holds is read page by page. Each page is a pass of its own (an
    // inner act of this same verb, with its own ask and its own note); its answer is kept, so a pass that waited on a
    // later page and runs again finds the earlier pages done. Then this pass writes ONE note from all of them.
    let pages = pages_of(&read, int_key(cx, &keys::PASS_ROWS_MAX, ROWS_MAX), int_key(cx, &keys::PASS_BYTES_MAX, BYTES_MAX));
    if pages.len() > 1 {
        let mut lines = Vec::with_capacity(pages.len());
        for page in &pages {
            let page_asked = forms::PassAsked { rows: page.clone().map(|i| rows[i].clone()).collect() };
            let page_done = match core.call_verb(&verbs::PASS, &framed(&page_asked)) {
                InnerCall::Done(bytes) => postcard::from_bytes::<forms::PassDone>(&bytes).map_err(|_| Refusal::new(words::UNREADABLE, "a page's answer does not read as its form"))?,
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(words::SOURCE_NOT_SHOWN, "a page of this pass was read before and its rows are not shown now")),
                InnerCall::Refused(refusal) => return Err(refusal),
            };
            let text = core.memory().read_document(view, page_done.note).unwrap_or_default();
            lines.push(text.trim().to_string());
        }
        return write_note(cx, view, core, kind, &rows, &read, lines.join("\n\n"));
    }
    // 3. THE MODEL: the switch's position, its row, and the role named as the position.
    let position = cx.settings.get(&model_switch::KEY).cloned().unwrap_or(Value::Name(model_switch::FIRST));
    let row = model::row_in_force(&position);
    let role = row.position.as_str().to_string();
    let offers_asked = routing::OffersAsked { bind: routing::Bind::Role(role.clone()), kind: routing::CallKind::Generate };
    // The bind is an act of its own that the Gate keeps with this one: the pass that waited and runs again is handed
    // the binding of its first run, with that run's moment.
    let bound = match core.call_verb(&outside::MODEL_BIND, &framed(&offers_asked)) {
        InnerCall::Done(bytes) => postcard::take_from_bytes::<routing::BoundHead>(&bytes).map(|(head, _)| head).ok(),
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(Name::new("model.not_confirmed"), "this pass was bound before and its binding is not at hand: nothing is asked again")),
        InnerCall::Refused(_) => None,
    };
    let of_the_switch = |able: &routing::OfferAble| able.model == row.model || able.model.ends_with(&format!("/{}", row.model));
    let Some(bound) = bound.filter(|head| !head.able.is_empty() && head.able.iter().all(|able| able.paid != routing::PaidBy::Use && of_the_switch(able))) else {
        return Err(Refusal::new(words::MODEL_NOT_BOUND, format!("the role {role} binds no able free offer of the switch's model")));
    };
    // 4. ASK ONCE.
    let lines: String = rows.iter().zip(&read).map(|(key, one)| format!("[{}]\n{}\n\n", key_text(key), one.text)).collect();
    let wrap_ms = u64::try_from(int_key(cx, &keys::WAKE_WRAP_AFTER_MS, 180_000)).unwrap_or(0);
    let mut params = BTreeMap::new();
    params.insert("temperature".to_string(), thousandths(row.sampler.temperature));
    params.insert("top_p".to_string(), thousandths(row.sampler.top_p));
    params.insert("max_output_tokens".to_string(), (row.thought_budget_tokens + row.answer_tokens).to_string());
    let call = routing::CallAsked {
        bind: routing::Bind::Role(role),
        messages: vec![
            routing::Message { role: routing::Role::System, parts: vec![routing::Part::Text { text: PASS_TEXT.to_string(), signature: None }] },
            routing::Message { role: routing::Role::User, parts: vec![routing::Part::Text { text: lines, signature: None }] },
        ],
        tools: Vec::new(),
        params,
        schema: None,
        // The one deadline of the call, counted from the moment of the bind: the same at the first run and at the run
        // again, so the pass that runs again asks with the request it waited on.
        deadline: Some(Moment(bound.at.0.saturating_add(wrap_ms))),
        nobody_waits: false,
        voice: None,
    };
    let answered = match core.call_verb(&outside::MODEL_GENERATE_UNKEPT, &framed(&call)) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(Name::new("model.not_confirmed"), "the model call ran before and its answer is not at hand")),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let Ok((head, _)) = postcard::take_from_bytes::<routing::CallAnsweredHead>(&answered) else {
        return Err(Refusal::new(words::ANSWER_UNUSABLE, "the model's answer does not read as its form"));
    };
    let text: String = head.parts.iter().filter_map(|part| if let routing::Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("");
    if text.trim().is_empty() {
        return Err(Refusal::new(words::ANSWER_UNUSABLE, "the model's answer is empty; it is not asked again"));
    }
    write_note(cx, view, core, kind, &rows, &read, text.trim().to_string())
}

/// The pages of a pass, as ranges of the rows read, in their order: a page holds at most `rows_max` rows and, past its
/// first row, at most `bytes_max` bytes of their text. A row longer than a page is a page alone; nothing is refused.
fn pages_of(read: &[Read], rows_max: i64, bytes_max: i64) -> Vec<std::ops::Range<usize>> {
    let rows_max = usize::try_from(rows_max).unwrap_or(0).max(1);
    let bytes_max = usize::try_from(bytes_max).unwrap_or(0);
    let mut pages = Vec::new();
    let (mut start, mut bytes) = (0, 0usize);
    for (i, one) in read.iter().enumerate() {
        if i > start && (i - start >= rows_max || bytes.saturating_add(one.text.len()) > bytes_max) {
            pages.push(start..i);
            (start, bytes) = (i, 0);
        }
        bytes = bytes.saturating_add(one.text.len());
    }
    pages.push(start..read.len());
    pages
}

/// 5. WRITE ONE NOTE from every row read, at the act's place, at the band of the highest source.
fn write_note(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, kind: &core_pack_api::rows::store::KindDecl, rows: &[RowKey], read: &[Read], text: String) -> Result<Answer, Refusal> {
    let level = read.iter().map(|one| one.level).max().unwrap_or(0);
    let writer = WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at };
    let fields: BTreeMap<String, String> = [(note_fields::JOB.to_string(), verbs::PASS.as_str().to_string())].into();
    let new = NewEntity {
        origin: cx.act.to_stored().to_vec(),
        place: cx.place,
        label: "A pass of the Dreamer".to_string(),
        fields,
        level,
        document: Some(text.trim().to_string()),
        source: Source::Inferred,
        written_from: rows.to_vec(),
    };
    let (note, batch) = core.memory().put_entity(view, kind, &writer, new)?;
    let done = forms::PassDone { note, sources: u32::try_from(rows.len()).unwrap_or(u32::MAX) };
    Ok(Answer { batch, output: postcard::to_allocvec(&done).expect("plain data encodes"), ..Answer::default() }.ending_in(words::PASSED))
}

fn thousandths(value: u32) -> String {
    format!("{}.{:03}", value / 1000, value % 1000)
}

fn framed<T: Serialize>(value: &T) -> Vec<u8> {
    ActInput { args: postcard::to_allocvec(value).expect("plain data encodes"), ..ActInput::default() }.encode()
}

