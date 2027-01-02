//! The body: ONE coded Dreamer pass (`dreamer.pass`). It reads the rows it is handed through the act's own view (the
//! caller's reader, narrowed by the Gate), asks the Dreamer's model ONCE through model-routing's
//! `model.generate.unkept`, and writes ONE `dreamer.note` whose `written_from` is every row it read: the reader rule
//! and the erase of a source then come from Memory's lineage. A refusal writes nothing and sends nothing. A pass
//! longer than one page (`dreamer.pass.rows_max` rows, `dreamer.pass.bytes_max` bytes of text) is read in pages: each
//! page is an inner pass with its own ask and note, and the pass writes one note from them. No length is refused.
//! A pass that names an IMPORTED turn is read part by part and also writes findings: [`crate::session`].
//!
//! The steps (the model-call design, part e): the rows; the reads; the pages; the model's row by the switch and one
//! `model.bind` (every able offer of the switch's model, none paid by use; its moment starts the call's deadline, the
//! same at a run again); the ask, which waits on `Held`; the note.
//! The kept output is ids and a count, no word of the model, so a repeat of the call after `Held` finds it.

use crate::{PACK, keys, kinds, model, model_switch, note_fields};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::people::PersonId;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ClaimBody, EntityBody, EntityId, NewEntity, RecordBody, Source, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, level};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, View};
use core_pack_api::{
    ADMIT_AGENT, ActContext, ActInput, AdmitAgentArgs, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome,
    HookPoint, InnerCall, Pin, read_input,
};
use serde::Serialize;
use std::collections::BTreeMap;

/// The pack's verbs.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// One pass: read the rows named, ask the model once, write one note; over imported turns, the findings too.
    pub const PASS: Name = Name::new("dreamer.pass");
    /// Admit the Dreamer the install named, and write the row each recipe is read by ([`super::kinds::RECIPE`]).
    pub const ADMIT: Name = Name::new("dreamer.admit");
}

/// The forms of the pass (postcard: fields in this order).
pub mod forms {
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::people::PersonId;
    use core_pack_api::rows::memory::EntityId;
    use core_pack_api::rows::store::RowKey;
    use serde::{Deserialize, Deserializer, Serialize};

    pub const PASS_ASKED: Name = Name::new("dreamer.form.pass_asked");
    pub const PASS_DONE: Name = Name::new("dreamer.form.pass_done");
    pub const ADMIT_ASKED: Name = Name::new("dreamer.form.admit_asked");
    pub const ADMITTED: Name = Name::new("dreamer.form.admitted");

    /// The input of `dreamer.admit`: nothing. Which agent, with which definition and Grant, is the declaration's.
    pub type AdmitAsked = ();

    /// The agent the pack brings, as the person it is in this vault.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Admitted {
        pub agent: PersonId,
    }

    /// The input of `dreamer.pass`: the rows to read, by their keys. An imported turn (`memory.turn`, or a message of
    /// it) is read part by part and may give findings; the entities named beside it are what a finding can be about,
    /// and any other row named is read with it.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PassAsked {
        pub rows: Vec<RowKey>,
    }

    /// The kept output: the note written, how many rows it was written from, and the claims (`dreamer.finding`) of what
    /// a pass over imported turns found: those it wrote, and those that already stood for the same finding from the
    /// same evidence. No word of the model.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct PassDone {
        pub note: EntityId,
        pub sources: u32,
        /// At the end of the form and left out of the bytes when there is none: an ordinary pass answers the bytes it
        /// answered before the field was there, and an answer kept from then still reads.
        #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "tail")]
        pub findings: Vec<RowKey>,
    }

    /// A field at the end of a form: postcard bytes that end before it read as its default.
    fn tail<'de, D, T>(from: D) -> Result<T, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de> + Default,
    {
        let text = from.is_human_readable();
        let read = T::deserialize(from);
        if text { read } else { Ok(read.unwrap_or_default()) }
    }

    /// Walks every form the declaration names, once each, with the Rust type its bytes are (the FormWalker seam,
    /// `core_pack_api::forms`): the pass's `args` inside the core's frame, and its kept output.
    pub fn walk<W: core_pack_api::FormWalker>(w: &mut W) {
        w.form::<PassAsked>(PASS_ASKED);
        w.form::<PassDone>(PASS_DONE);
        w.form::<AdmitAsked>(ADMIT_ASKED);
        w.form::<Admitted>(ADMITTED);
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

/// The effect of the pass: the note and the findings it writes.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("dreamer.rows");
    /// The Dreamer's admission and the rows of its recipes.
    pub const AGENT: Name = Name::new("dreamer.agent");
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
    /// An empty answer or, over an import, one that is not the object asked for: no second ask.
    pub const ANSWER_UNUSABLE: Name = Name::new("dreamer.answer_unusable");
    /// An input or an answer that does not read as its form.
    pub const UNREADABLE: Name = Name::new("dreamer.unreadable");
    /// What was read is not public and no route is proved to stay on this machine: nothing was sent.
    pub const ROUTE_NOT_PROVED: Name = Name::new("dreamer.route_not_proved");
    /// A place the Owner keeps the Dreamer out of (`dreamer.refused_places`): nothing was sent.
    pub const PLACE_REFUSED: Name = Name::new("dreamer.place_refused");
    pub const ERRORS: [Name; 9] = [OVER_BOUND, SOURCE_NOT_SHOWN, TWO_WORLDS, NEEDS_A_CALLER, MODEL_NOT_BOUND, ANSWER_UNUSABLE, UNREADABLE, ROUTE_NOT_PROVED, PLACE_REFUSED];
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
    // NAMES[core-pack]: the core's answer to a second admission of one definition.
    pub const ADMITTED_ALREADY: Name = Name::new("pack.agent_admitted_already");
    /// The Grant the pack asks for its model call: these four (no `memory.write`, no paid attempt).
    pub const POWERS: [Name; 4] = [MODEL_OFFERS, MODEL_GENERATE_UNKEPT, MODEL_BIND, MODEL_ATTEMPT_FREE_UNKEPT];
}

/// model-routing's forms the pass reads and writes, from the crate of the forms that pack publishes. Of `model.bind`'s
/// answer the pass reads the first form: the Gate keeps the answer with the act that bound, so that a run again is
/// handed the SAME moment, and one kept from before the form grew ends there.
pub mod routing {
    pub use forms_model_call::{
        Bind, BoundFirst, CallAnswered, CallAsked, CallKind, Finish, ImageContent, Locality,
        Message, OfferAble, OffersAsked, OffersShown, PaidBy, Part, ReasoningKind, Role, ToolSpec,
    };
}

/// The instructions the model is asked with as the pack ships them, the pinned file [`crate::files::PASS`]: the ordinary
/// pass's, then, from its own heading on, the one of a pass over an import ([`instruction`]). A request carries the words
/// in force (`CoreCalls::text_in_force`): the vault's own where it forked the file.
pub const PASS_TEXT: &str = include_str!("../programs/pass.md");
/// The heading of the second, after the empty line that ends the first.
const OVER_AN_IMPORT: &str = "\n# One pass over an imported conversation\n";

/// The one of the two instructions of `plan` a pass is asked with. `plan` is the text in force: where a vault took the
/// second one's heading out of its own, every pass is asked with the whole.
pub(crate) fn instruction(plan: &str, over_an_import: bool) -> &str {
    let Some(second) = plan.find(OVER_AN_IMPORT) else {
        return plan;
    };
    let (ordinary, imported) = plan.split_at(second);
    if over_an_import { imported.trim_start() } else { ordinary }
}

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
        let kind = |name: Name| {
            let mut kinds = self.declaration.kinds.iter();
            kinds.find(|kind| kind.name == name).expect("the pack declares its kinds")
        };
        if name == &verbs::ADMIT {
            return admit(cx, view, core, kind(kinds::RECIPE), &self.declaration);
        }
        if name != &verbs::PASS {
            return Err(Refusal::new(words::UNREADABLE, format!("{name} has no entry in this body")));
        }
        let args = read_input(verb, &cx.place, input)?.args;
        let asked: forms::PassAsked = postcard::from_bytes(&args).map_err(|_| Refusal::new(words::UNREADABLE, "the input of dreamer.pass does not read as its form"))?;
        pass(cx, view, core, Kinds { note: kind(kinds::NOTE), finding: kind(kinds::FINDING) }, &asked)
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }

    fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
        vec![(crate::files::PASS, PASS_TEXT.as_bytes())]
    }
}

/// Admits the Dreamer the declaration in force brings, under the install act that named it, and writes a row for each
/// recipe a job of the declaration hands on. A definition admitted before stays the person it is, so a call after an
/// upgrade writes the rows of the recipes that changed and lets nobody in twice.
fn admit(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, kind: &KindDecl, declaration: &Declaration) -> Result<Answer, Refusal> {
    if cx.is_own_act_of(&PACK) {
        return Err(Refusal::new(words::NEEDS_A_CALLER, "the Dreamer is admitted by a person's call"));
    }
    let brought = declaration.agents.iter().find(|agent| agent.name == crate::agent::DREAMER);
    let brought = brought.ok_or_else(|| Refusal::new(words::UNREADABLE, "the declaration brings no Dreamer"))?;
    let digest = brought.digest();
    let args = AdmitAgentArgs { agent: brought.name.clone(), digest };
    let agent = match core.call_verb(&ADMIT_AGENT, &framed(&args)) {
        InnerCall::Done(bytes) => postcard::from_bytes::<PersonId>(&bytes).map_err(|_| Refusal::new(words::UNREADABLE, "the admission's answer does not read as its form"))?,
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => PersonId::of(&[PACK.as_str().as_bytes(), brought.name.as_str().as_bytes(), &digest.0]),
        InnerCall::Refused(refusal) if refusal.word == outside::ADMITTED_ALREADY => PersonId::of(&[PACK.as_str().as_bytes(), brought.name.as_str().as_bytes(), &digest.0]),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let mut batch = Batch::new();
    for path in crate::jobs::RECIPES.map(|(_, path)| path) {
        if view.get(&crate::recipe_row(path)).is_some() {
            continue;
        }
        let new = NewEntity {
            origin: crate::recipe_origin(path),
            place: cx.place,
            label: format!("A recipe of the Dreamer: {path}"),
            fields: [(crate::RECIPE_PATH.to_string(), path.to_string())].into(),
            level: level::PUBLIC,
            document: None,
            source: Source::Inferred,
            written_from: Vec::new(),
        };
        batch = batch.and(core.memory().put_entity(view, kind, &written_by(cx, core), new)?.1);
    }
    let output = postcard::to_allocvec(&forms::Admitted { agent }).expect("plain data encodes");
    Ok(Answer { batch, output, ..Answer::default() })
}

/// The declared kinds a pass writes.
#[derive(Clone, Copy)]
pub(crate) struct Kinds<'a> {
    pub note: &'a KindDecl,
    pub finding: &'a KindDecl,
}

/// How long after its bind a pass's model call may take; no end while `dreamer.wake.wrap_after_ms` is not set.
fn wrap_ms(cx: &ActContext) -> Option<u64> {
    match cx.settings.get(&keys::WAKE_WRAP_AFTER_MS) {
        None | Some(Value::Absent) => None,
        Some(wrap) => Some(
            wrap.as_int()
                .and_then(|ms| u64::try_from(ms).ok())
                .unwrap_or(0),
        ),
    }
}

fn int_key(cx: &ActContext, key: &Name, default: i64) -> i64 {
    match cx.settings.get(key) {
        Some(Value::Int(n)) => *n,
        _ => default,
    }
}

/// One row as the pass reads it: its text and its band.
pub(crate) struct Read {
    pub text: String,
    pub level: u8,
}

/// The text and band of a row the view shows; None where it shows no such row or no text of it.
pub(crate) fn read_one(view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Option<Read> {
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
pub(crate) fn key_text(key: &RowKey) -> String {
    format!("{}/{}", key.table, hex(key))
}

pub(crate) fn hex(key: &RowKey) -> String {
    key.key.iter().map(|b| format!("{b:02x}")).collect()
}

fn pass(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, kinds: Kinds<'_>, asked: &forms::PassAsked) -> Result<Answer, Refusal> {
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
    crate::fence::refused_places(cx, view, &rows)?;
    if crate::session::names_an_import(view, &rows) {
        return crate::session::pass(cx, view, core, kinds, &rows);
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
    let level = read.iter().map(|one| one.level).max().unwrap_or(0);
    let band = level.max(crate::fence::floor_of(view, &rows));
    let lengths: Vec<usize> = read.iter().map(|one| one.text.len()).collect();
    let pages = pages_of(&lengths, PageSize::in_force(cx));
    if pages.len() > 1 {
        // The whole pass is judged before its first page: none is sent where a later one would be refused.
        crate::fence::route(core, bind_in_force(cx).1, band)?;
        let pages = pages.into_iter().map(|page| rows[page].to_vec());
        return match read_in_pages(view, core, pages)? {
            Ok(read) => write_note(cx, view, core, kinds.note, &rows, level, read.text, read.found),
            Err(held) => Ok(Answer::waiting_on(held)),
        };
    }
    // 3 and 4. THE MODEL, ASKED ONCE.
    let line = |(key, one): (&RowKey, &Read)| format!("[{}]\n{}\n\n", key_text(key), one.text);
    let lines: String = rows.iter().zip(&read).map(line).collect();
    match ask(cx, core, band, false, lines)? {
        Ok(text) => write_note(cx, view, core, kinds.note, &rows, level, text, Found::default()),
        Err(held) => Ok(Answer::waiting_on(held)),
    }
}

/// What the pages of a long pass came to: the lines of all their notes, their findings, and the notes themselves.
#[derive(Default)]
pub(crate) struct Pages {
    pub text: String,
    pub found: Found,
    pub notes: Vec<RowKey>,
}

/// Reads each page as a pass of its own, an inner act of this same verb. `Err`: a page waits for a person, and so does
/// the pass.
pub(crate) fn read_in_pages(view: &dyn View, core: &dyn CoreCalls, pages: impl Iterator<Item = Vec<RowKey>>) -> Result<Result<Pages, HeldAct>, Refusal> {
    let (mut lines, mut read) = (Vec::new(), Pages::default());
    for rows in pages {
        let page_done = match core.call_verb(&verbs::PASS, &framed(&forms::PassAsked { rows })) {
            InnerCall::Done(bytes) => postcard::from_bytes::<forms::PassDone>(&bytes).map_err(|_| Refusal::new(words::UNREADABLE, "a page's answer does not read as its form"))?,
            InnerCall::Held(held) => return Ok(Err(held)),
            InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(words::SOURCE_NOT_SHOWN, "a page of this pass was read before and its rows are not shown now")),
            InnerCall::Refused(refusal) => return Err(refusal),
        };
        let text = core.memory().read_document(view, page_done.note).unwrap_or_default();
        lines.push(text.trim().to_string());
        read.notes.push(RowKey::by_id(TABLE_ENTITY, page_done.note.0));
        read.found.findings.extend(page_done.findings);
    }
    read.text = lines.join("\n\n");
    Ok(Ok(read))
}

/// The row of the switch's position in force, and the role named as that position.
pub(crate) fn bind_in_force(cx: &ActContext) -> (&'static model::ModelRow, routing::Bind) {
    let position = cx.settings.get(&model_switch::KEY).cloned().unwrap_or(Value::Name(model_switch::FIRST));
    let row = model::row_in_force(&position);
    (row, routing::Bind::Role(row.position.as_str().to_string()))
}

/// Asks the Dreamer's model once and answers its words. `band` is the highest band of what `lines` were read from: the
/// fence judges it before the first call ([`crate::fence::route`]). `Err`: the ask waits for a person, and so does the
/// pass.
pub(crate) fn ask(cx: &ActContext, core: &dyn CoreCalls, band: u8, over_an_import: bool, lines: String) -> Result<Result<String, HeldAct>, Refusal> {
    // 3. THE MODEL: the switch's position, its row, and the role named as the position, on a route the band may take.
    let (row, bind) = bind_in_force(cx);
    let role = row.position.as_str();
    let bind = crate::fence::route(core, bind, band)?;
    let offers_asked = routing::OffersAsked { bind: bind.clone(), kind: routing::CallKind::Generate };
    // The bind is an act of its own that the Gate keeps with this one: the pass that waited and runs again is handed
    // the binding of its first run, with that run's moment.
    let bound = match core.call_verb(&outside::MODEL_BIND, &framed(&offers_asked)) {
        InnerCall::Done(bytes) => postcard::take_from_bytes::<routing::BoundFirst>(&bytes)
            .map(|(bound, _)| bound)
            .ok(),
        InnerCall::Held(held) => return Ok(Err(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(Name::new("model.not_confirmed"), "this pass was bound before and its binding is not at hand: nothing is asked again")),
        InnerCall::Refused(_) => None,
    };
    // Public words take the model the Owner bound to the role, whichever it is; private ones the switch's alone.
    let of_the_switch = |able: &routing::OfferAble| band == level::PUBLIC || able.model == row.model || able.model.ends_with(&format!("/{}", row.model));
    let Some(bound) = bound.filter(|bound| {
        !bound.offers.able.is_empty()
            && bound
                .offers
                .able
                .iter()
                .all(|able| able.paid != routing::PaidBy::Use && of_the_switch(able))
    }) else {
        return Err(Refusal::new(words::MODEL_NOT_BOUND, format!("the role {role} binds no able free offer of the switch's model")));
    };
    // 4. ASK ONCE, with the instruction as it is in force now; where it is not to be had nothing is asked.
    let plan = core.text_in_force(crate::files::PASS, PASS_TEXT)?;
    let system = instruction(&plan.text, over_an_import).to_string();
    let mut params = BTreeMap::new();
    params.insert("temperature".to_string(), thousandths(row.sampler.temperature));
    params.insert("top_p".to_string(), thousandths(row.sampler.top_p));
    params.insert("max_output_tokens".to_string(), (row.thought_budget_tokens + row.answer_tokens).to_string());
    let call = routing::CallAsked {
        bind,
        messages: vec![
            routing::Message { role: routing::Role::System, parts: vec![routing::Part::Text { text: system, signature: None }] },
            routing::Message { role: routing::Role::User, parts: vec![routing::Part::Text { text: lines, signature: None }] },
        ],
        tools: Vec::new(),
        params,
        schema: None,
        // The one deadline of the call, where one is set, counted from the moment of the bind: the same at the first
        // run and at the run again, so the pass that runs again asks with the request it waited on.
        deadline: wrap_ms(cx).map(|ms| Moment(bound.at.0.saturating_add(ms))),
        nobody_waits: false,
        voice: None,
    };
    // The call names the rows its instruction was read from: an erase of them ends a call that waits for a yes.
    let asked_with = ActInput {
        args: postcard::to_allocvec(&call).expect("plain data encodes"),
        binds: plan.read_from,
        ..ActInput::default()
    };
    let answered = match core.call_verb(&outside::MODEL_GENERATE_UNKEPT, &asked_with.encode()) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Held(held) => return Ok(Err(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(Name::new("model.not_confirmed"), "the model call ran before and its answer is not at hand")),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let Ok((answer, _)) = postcard::take_from_bytes::<routing::CallAnswered>(&answered) else {
        return Err(Refusal::new(words::ANSWER_UNUSABLE, "the model's answer does not read as its form"));
    };
    let text: String = answer
        .parts
        .iter()
        .filter_map(|part| {
            if let routing::Part::Text { text, .. } = part {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join("");
    if text.trim().is_empty() {
        return Err(Refusal::new(words::ANSWER_UNUSABLE, "the model's answer is empty; it is not asked again"));
    }
    Ok(Ok(text.trim().to_string()))
}

/// The size of one page of a pass, from its two keys.
#[derive(Clone, Copy)]
pub(crate) struct PageSize {
    pub rows: usize,
    pub bytes: usize,
}

impl PageSize {
    pub(crate) fn in_force(cx: &ActContext) -> PageSize {
        let size = |key: &Name, default: i64| {
            usize::try_from(int_key(cx, key, default)).unwrap_or(0)
        };
        PageSize { rows: size(&keys::PASS_ROWS_MAX, ROWS_MAX).max(1), bytes: size(&keys::PASS_BYTES_MAX, BYTES_MAX) }
    }
}

/// The pages of a pass, as ranges of the rows read, in their order, from the bytes of text of each: a page holds at most
/// `rows` rows and, past its first row, at most `bytes` bytes of their text. A row longer than a page is a page alone;
/// nothing is refused.
pub(crate) fn pages_of(lengths: &[usize], most: PageSize) -> Vec<std::ops::Range<usize>> {
    let mut pages = Vec::new();
    let (mut start, mut bytes) = (0, 0usize);
    for (i, length) in lengths.iter().enumerate() {
        if i > start && (i - start >= most.rows || bytes.saturating_add(*length) > most.bytes) {
            pages.push(start..i);
            (start, bytes) = (i, 0);
        }
        bytes = bytes.saturating_add(*length);
    }
    pages.push(start..lengths.len());
    pages
}

/// What a pass found beside its note: the claims, by their keys, and the batch that writes those not there yet.
#[derive(Default)]
pub(crate) struct Found {
    pub findings: Vec<RowKey>,
    pub batch: Batch,
}

/// The proved writer of the act and its moment.
pub(crate) fn written_by(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at }
}

/// 5. WRITE ONE NOTE from every row read, at the act's place, at the band of the highest source, with what was found.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_note(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, kind: &KindDecl, rows: &[RowKey], level: u8, text: String, found: Found) -> Result<Answer, Refusal> {
    let writer = written_by(cx, core);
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
    let sources = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    let done = forms::PassDone { note, sources, findings: found.findings };
    Ok(Answer { batch: batch.and(found.batch), output: postcard::to_allocvec(&done).expect("plain data encodes"), ..Answer::default() }.ending_in(words::PASSED))
}

fn thousandths(value: u32) -> String {
    format!("{}.{:03}", value / 1000, value % 1000)
}

fn framed<T: Serialize>(value: &T) -> Vec<u8> {
    ActInput { args: postcard::to_allocvec(value).expect("plain data encodes"), ..ActInput::default() }.encode()
}
