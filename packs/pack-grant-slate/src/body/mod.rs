//! The compiled body. Every verb acts at the call's place: it writes there and reads only rows inside it; a slate
//! out of reach answers as one that is not there. A write answers ids, counts and states, never the rows' words.
//! The words of a slate are a record of Memory's and its row holds ids, hashes, modes and states: an erase of the
//! record leaves nothing. The one yes writes the slate's own state and stamps a staged charter he names: the core's
//! writes it stands for (a Grant, mode rows, Setting values, a line) wait for need G6.

use crate::charter;
use crate::declaration::declaration;
use crate::delta::{self, Unfit};
use crate::draft::{DraftKeys, Rulings, draft};
use crate::forms::*;
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, NewEntity, NewRecord, RecordBody, RecordId, Source, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What makes a charter one of its own: the agent and the place, so one agent has one charter at one place.
const CHARTER_OF: Purpose = Purpose::new("slate.charter.of");
/// The parts of a key under its source's stored id.
const SLATE_PART: &[u8] = b"/slate";
const IN_FORCE: &[u8] = b"/rows";
const STAGED: &[u8] = b"/staged";

/// A slate as stored in `slate.slate`, by name (`Draft::in_form`): ids, hashes, modes and states, no word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredSlate {
    pub actor: Id,
    pub kind: ActorKind,
    /// The proved caller of the draft or the diff. `proposed`: it was a pack, a machine or an agent acting for a
    /// person, which does not accept what it proposed (SLATE-I8).
    pub drafted_by: Id,
    pub proposed: bool,
    pub description_hash: Id,
    pub rows_hash: Id,
    /// The mode of each row as it stands and whether the Owner changed it, in the rows' order.
    pub modes: Vec<(Option<Mode>, bool)>,
    pub state: SlateState,
    pub revises: Option<Id>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub powers_widened: bool,
}

/// The words of a slate, the text of its record of Memory's: the description, the rows as drafted (their reasons)
/// and the subjects that dropped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlateWords {
    pub description: Description,
    pub rows: Vec<SlateRow>,
    pub dropped: Vec<Subject>,
}

/// One block of a charter, keyed `<the charter entity's id>/rows` (stamped by the yes: in force) or `/staged` (a
/// proposal beside it), erased with the charter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCharterRows {
    pub agent: Id,
    pub block: CharterBlock,
}

#[derive(Clone, Debug)]
pub struct SlateBody {
    declaration: Declaration,
    pin: Pin,
}

impl SlateBody {
    pub fn new() -> SlateBody {
        let declaration = declaration();
        let pin = declaration.pin();
        SlateBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("every kind the body writes is declared")
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its form")))
    }

    /// The drafter's keys from the values in force; a value that does not read takes the key's strictest.
    fn draft_keys(&self, cx: &ActContext) -> DraftKeys {
        let value = |key: &Name| {
            let decl = self.declaration.keys.iter().find(|k| &k.name == key);
            cx.settings.get(key).cloned().or_else(|| decl.map(|k| k.default.clone()))
        };
        let strict = DraftKeys::default();
        DraftKeys {
            default_mode: match value(&keys::DEFAULT_MODE) {
                Some(Value::Name(n)) => mode_named(n.as_str()).unwrap_or(strict.default_mode),
                _ => strict.default_mode,
            },
            offer_never_ask: matches!(value(&keys::OFFER_NEVER_ASK), Some(Value::Bool(true))),
            min_actors: match value(&keys::RULINGS_MIN_ACTORS) {
                Some(Value::Int(n)) => u32::try_from(n.max(1)).unwrap_or(u32::MAX),
                _ => u32::MAX,
            },
            private_ceiling: match value(&keys::PRIVATE_CLASS_CEILING) {
                Some(Value::Name(n)) => class_named(n.as_str()).unwrap_or(DataClass::Public),
                _ => DataClass::Public,
            },
        }
    }

    /// Every slate inside the call's place, as the view gives them: the rows, without their words.
    fn slates(&self, cx: &ActContext, view: &dyn View) -> Vec<(Id, Row, StoredSlate)> {
        view.scan(&kinds::TABLE_SLATE, b"")
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::SLATE && row.place.is_inside(&cx.place))
            .filter_map(|(key, row)| Some((Id::from_stored(key.strip_suffix(SLATE_PART)?)?, row.clone(), row.read_in_form::<StoredSlate>().ok()?)))
            .collect()
    }

    fn slate(&self, cx: &ActContext, view: &dyn View, id: Id) -> Result<(Row, StoredSlate), Refusal> {
        let row = view.get(&slate_key(id)).filter(|row| row.kind == kinds::SLATE && row.place.is_inside(&cx.place)).ok_or_else(no_such_slate)?;
        let stored = row.read_in_form::<StoredSlate>().map_err(|_| no_such_slate())?;
        Ok((row, stored))
    }

    /// The slate in force for each actor inside the call's place: its newest accepted one.
    fn in_force(&self, cx: &ActContext, view: &dyn View) -> BTreeMap<Id, (Id, Row, StoredSlate)> {
        let mut newest: BTreeMap<Id, (Id, Row, StoredSlate)> = BTreeMap::new();
        for (id, row, s) in self.slates(cx, view) {
            let later = |(held, r, _): &(Id, Row, StoredSlate)| (row.stamp.when.0, id) > (r.stamp.when.0, *held);
            if s.state == SlateState::Accepted && newest.get(&s.actor).is_none_or(later) {
                newest.insert(s.actor, (id, row, s));
            }
        }
        newest
    }

    /// A new slate: its words as a record of Memory's, its row keyed under that record, and every other drafted
    /// slate of the actor discarded (one staged slate, the old `lifecycle/staged_slate.rs`: a yes given late to an
    /// older draft meets a slate that is not drafted).
    fn stage(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, words: SlateWords, state: SlateState, revises: Option<Id>, powers_widened: bool) -> Result<(Id, StoredSlate, Batch), Refusal> {
        let stored = StoredSlate {
            actor: words.description.actor,
            kind: words.description.kind,
            drafted_by: cx.actor.id,
            proposed: cx.actor.kind != HolderKind::Person || cx.for_whom != cx.actor,
            description_hash: delta::description_hash(&words.description),
            rows_hash: delta::rows_hash(&words.rows),
            modes: words.rows.iter().map(|r| (r.mode, r.changed_by_owner)).collect(),
            state,
            revises,
            powers_widened,
        };
        // The words came from the actor's own description: outside text, whoever carried it in.
        let new = NewRecord {
            place: cx.place,
            text: postcard::to_allocvec(&words).expect("a slate's words encode: plain data").into_iter().map(char::from).collect(),
            fields: BTreeMap::new(),
            source: Source::ToolOutput,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: cx.act.to_stored().to_vec(),
        };
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Outside }, at: cx.at };
        let (RecordId(id), mut batch) = core.memory().put_record(view, self.kind(&kinds::DESCRIPTION), &writer, new)?;
        batch = put_slate(batch, id, cx.place, Expected::Absent, &stored)?;
        for (other, row, mut s) in self.slates(cx, view) {
            if s.actor == stored.actor && s.state == SlateState::Drafted {
                s.state = SlateState::Discarded;
                batch = put_slate(batch, other, row.place, Expected::Version(row.version()), &s)?;
            }
        }
        Ok((id, stored, batch))
    }

    /// The Owner's earlier answers, counted from the slates in force that `newest` holds.
    fn rulings(view: &dyn View, newest: BTreeMap<Id, (Id, Row, StoredSlate)>) -> Rulings {
        let held: Vec<(Description, Vec<SlateRow>)> = newest
            .into_values()
            .filter_map(|(id, _, s)| slate_words(view, id).map(|w| (rows_now(&s, &w), w.description)))
            .map(|(rows, description)| (description, rows))
            .collect();
        Rulings::count(held.iter().map(|(d, rows)| (d, rows.as_slice())))
    }

    fn draft_verb(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: DraftArgs) -> Result<Answer, Refusal> {
        fit(&args.description)?;
        let mut others = self.in_force(cx, view);
        others.remove(&args.description.actor);
        let rows = draft(&args.description, &Self::rulings(view, others), &self.draft_keys(cx));
        let words = SlateWords { description: args.description, rows, dropped: Vec::new() };
        let (id, stored, batch) = self.stage(cx, view, core, words, SlateState::Drafted, None, false)?;
        answered(id, &stored, batch)
    }

    fn edit(&self, cx: &ActContext, view: &dyn View, args: EditArgs) -> Result<Answer, Refusal> {
        if args.changes.len() > bounds::CHANGES {
            return Err(Refusal::new(words::TOO_LARGE, format!("an edit holds at most {} changes", bounds::CHANGES)));
        }
        let (row, mut s) = self.slate(cx, view, args.slate)?;
        let w = slate_words(view, args.slate).ok_or_else(no_such_slate)?;
        drafted(&s)?;
        if s.rows_hash != args.rows_hash {
            return Err(hash_differs("the rows"));
        }
        let at: BTreeMap<&Subject, usize> = w.rows.iter().enumerate().map(|(i, r)| (&r.subject, i)).collect();
        for (subject, mode) in &args.changes {
            let held = at.get(subject).and_then(|i| s.modes.get_mut(*i)).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "the slate has no row for that thing"))?;
            *held = (*mode, true);
        }
        s.rows_hash = delta::rows_hash(&rows_now(&s, &w));
        let batch = put_slate(Batch::new(), args.slate, row.place, Expected::Version(row.version()), &s)?;
        answered(args.slate, &s, batch)
    }

    fn discard(&self, cx: &ActContext, view: &dyn View, args: SlateRef) -> Result<Answer, Refusal> {
        let (row, mut s) = self.slate(cx, view, args.slate)?;
        drafted(&s)?;
        s.state = SlateState::Discarded;
        let batch = put_slate(Batch::new(), args.slate, row.place, Expected::Version(row.version()), &s)?;
        answered(args.slate, &s, batch)
    }

    /// The one yes. FIX 988, FIX 9304: it names both hashes; a description that drifted since the draft, or rows
    /// edited since, are refused. SLATE-I8: neither the actor the slate bounds nor the agent or pack that proposed
    /// it accepts it.
    // G6: the core's writes the yes names (the give of a Grant, a mode row for each thing, Setting values, a maximum
    // on a line) are not reachable from a body as one list under one ask; this verb writes the slate's state only.
    fn accept(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: AcceptArgs) -> Result<Answer, Refusal> {
        let (row, mut s) = self.slate(cx, view, args.slate)?;
        drafted(&s)?;
        if s.description_hash != args.description_hash {
            return Err(hash_differs("the description"));
        }
        if s.rows_hash != args.rows_hash {
            return Err(hash_differs("the rows"));
        }
        if own_reach(&s, cx.actor.id) {
            return Err(Refusal::new(words::OWN_REACH, "nobody accepts a slate that widens their own reach, or one they proposed as an agent"));
        }
        s.state = SlateState::Accepted;
        let batch = match args.charter {
            Some(yes) => stamp(cx, view, core, &s, yes)?,
            None => Batch::new(),
        };
        answered(args.slate, &s, put_slate(batch, args.slate, row.place, Expected::Version(row.version()), &s)?)
    }

    /// FIX 11677: the base is the slate in force for the actor, found here and never taken on the caller's word
    /// (the old `lifecycle/staged_slate.rs`); it stands until the Owner's yes on the new one.
    fn diff(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: DiffArgs) -> Result<Answer, Refusal> {
        fit(&args.description)?;
        let mut others = self.in_force(cx, view);
        let (base, _, from) = others
            .remove(&args.description.actor)
            .ok_or_else(|| Refusal::new(words::NOT_ACCEPTED, "a diff is made against the actor's accepted slate, and it has none at this place"))?;
        if base != args.from {
            return Err(Refusal::new(words::NOT_NEWEST, "a diff is made against the newest accepted slate of the actor, and the slate named is not it"));
        }
        let was = slate_words(view, base).ok_or_else(no_such_slate)?;
        let drafted_rows = draft(&args.description, &Self::rulings(view, others), &self.draft_keys(cx));
        let d = delta::diff(&was.description, &rows_now(&from, &was), &args.description, drafted_rows);
        let (asked_again, carried, dropped) = (d.count(RowAsk::AskedAgain), d.count(RowAsk::Carried), d.dropped.len() as u32);
        let powers_widened = delta::powers_widen(&was.description, &args.description);
        // FIX 8681, FIX 6041: reaching no further, it stands under his yes on the slate it revises.
        let state = if d.reaches_no_further(powers_widened) { SlateState::Accepted } else { SlateState::Drafted };
        let words = SlateWords { description: args.description, rows: d.rows, dropped: d.dropped };
        let (id, stored, batch) = self.stage(cx, view, core, words, state, Some(base), powers_widened)?;
        let out = DiffAnswer { slate: id, state, description_hash: stored.description_hash, rows_hash: stored.rows_hash, asked_again, carried, dropped, powers_widened };
        Ok(Answer { output: encode(&out), batch, ..Answer::default() })
    }

    /// The text into rows by the grammar, staged for the Owner beside the block in force: a proposal changes no
    /// enforcement (the old `lifecycle/charter_ops.rs`). The text is the charter entity's document: while a
    /// proposal waits the document reads the proposal, and the block in force stands by its rows.
    // SLATE-CR-5: a body cannot ask whether `agent` is an agent the act's view gives; the proposal is a row at the
    // caller's own place and nothing reads it before the yes.
    fn charter_compile(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CharterArgs) -> Result<Answer, Refusal> {
        if args.text.len() > bounds::CHARTER_BYTES || args.text.lines().count() > bounds::CHARTER_LINES {
            return Err(Refusal::new(words::TOO_LARGE, format!("a charter has at most {} bytes and {} lines", bounds::CHARTER_BYTES, bounds::CHARTER_LINES)));
        }
        let compiled = charter::compile(&args.text).map_err(|i| Refusal::new(words::CHARTER_UNREADABLE, format!("line {}: {}", i.line, i.why)))?;
        // The text is stated by the person who calls, or written by an agent. One charter for an agent at a place:
        // the entity's origin is a fingerprint of the two.
        let (class, source) = if cx.actor.kind == HolderKind::Person { (WriterClass::Human, Source::UserStated) } else { (WriterClass::Agent, Source::Generated) };
        let (agent, place) = (args.agent.to_stored(), postcard::to_allocvec(&cx.place).expect("a place encodes: plain data"));
        let new = NewEntity {
            origin: Id::of(CHARTER_OF, &[&agent[..], &place[..]]).to_stored().to_vec(),
            place: cx.place,
            label: "charter".into(),
            fields: Default::default(),
            level: level::PRIVATE,
            document: Some(args.text),
            source,
            written_from: Vec::new(),
        };
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class }, at: cx.at };
        let (EntityId(entity), batch) = core.memory().put_entity(view, self.kind(&kinds::CHARTER), &writer, new)?;
        let key = charter_key(entity, STAGED);
        let expected = view.get(&key).map_or(Expected::Absent, |r| Expected::Version(r.version()));
        let out = CharterAnswer { charter: entity, text_hash: compiled.text_hash, rows_hash: compiled.rows_hash, rows: compiled.rows.len() as u32 };
        let block = CharterBlock { rows: compiled.rows, text_hash: compiled.text_hash, rows_hash: compiled.rows_hash };
        let staged = charter_draft(key.clone(), cx.place, &StoredCharterRows { agent: args.agent, block })?;
        Ok(Answer { output: encode(&out), batch: batch.expect(key, expected).put(staged), ..Answer::default() })
    }

    fn read(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ReadArgs) -> Result<Answer, Refusal> {
        let seen = |(id, s): (Id, StoredSlate)| {
            let w = slate_words(view, id)?;
            Some(SlateSeen {
                slate: id,
                actor: s.actor,
                kind: s.kind,
                state: s.state,
                description_hash: s.description_hash,
                rows_hash: s.rows_hash,
                rows: rows_now(&s, &w),
                powers: w.description.powers,
                revises: s.revises,
                dropped: w.dropped,
                powers_widened: s.powers_widened,
            })
        };
        let answer = match args {
            ReadArgs::Slate { slate } => ReadAnswer::Slates(self.slate(cx, view, slate).ok().and_then(|(_, s)| seen((slate, s))).into_iter().collect()),
            ReadArgs::SlatesOf { actor } => {
                ReadAnswer::Slates(self.slates(cx, view).into_iter().filter(|(_, _, s)| s.actor == actor).filter_map(|(id, _, s)| seen((id, s))).collect())
            }
            ReadArgs::Charter { charter } => ReadAnswer::Charter(charter_seen(cx, view, core, charter)),
            ReadArgs::Rulings => ReadAnswer::Rulings(
                Self::rulings(view, self.in_force(cx, view))
                    .by_trait
                    .into_iter()
                    .flat_map(|(t, counts)| counts.into_iter().filter_map(move |(mode, n)| mode.map(|m| RulingSeen { trait_of_row: t, chose: m, actors: n })))
                    .collect(),
            ),
        };
        Ok(Answer { output: encode(&answer), batch: Batch::new(), ..Answer::default() })
    }
}

/// SLATE-I8: the caller is the actor the slate bounds (an id the drafter wrote: data), or the proved caller of the
/// draft when that was a pack, a machine or an agent acting for a person.
pub fn own_reach(s: &StoredSlate, caller: Id) -> bool {
    caller == s.actor || (s.proposed && caller == s.drafted_by)
}

/// The words of a slate, as the view gives its record.
fn slate_words(view: &dyn View, id: Id) -> Option<SlateWords> {
    let row = view.get(&record_key(RecordId(id))).filter(|row| row.kind == kinds::DESCRIPTION)?;
    let bytes: Vec<u8> = row.read::<RecordBody>()?.text.chars().map(u8::try_from).collect::<Result<_, _>>().ok()?;
    postcard::from_bytes(&bytes).ok()
}

/// The rows as they stand: the drafted rows with the modes of the slate's row.
fn rows_now(s: &StoredSlate, w: &SlateWords) -> Vec<SlateRow> {
    w.rows.iter().zip(&s.modes).map(|(r, &(mode, changed_by_owner))| SlateRow { mode, changed_by_owner, ..r.clone() }).collect()
}

fn put_slate(batch: Batch, id: Id, place: Place, expected: Expected, stored: &StoredSlate) -> Result<Batch, Refusal> {
    let key = slate_key(id);
    let draft = Draft::in_form(key.clone(), kinds::SLATE, place, stored)
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the slate does not encode in its stored form"))?;
    Ok(batch.expect(key, expected).put(draft))
}

fn charter_key(charter: Id, part: &[u8]) -> RowKey {
    let mut key = charter.to_stored().to_vec();
    key.extend_from_slice(part);
    RowKey::new(kinds::TABLE_CHARTER_ROWS, key)
}

fn charter_draft(key: RowKey, place: Place, stored: &StoredCharterRows) -> Result<Draft, Refusal> {
    Draft::in_form(key, kinds::CHARTER_ROWS, place, stored).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the charter rows do not encode"))
}

/// One block of a charter inside the call's place.
fn charter_block(cx: &ActContext, view: &dyn View, key: &RowKey) -> Option<(Row, StoredCharterRows)> {
    let row = view.get(key).filter(|row| row.kind == kinds::CHARTER_ROWS && row.place.is_inside(&cx.place))?;
    let stored = row.read_in_form::<StoredCharterRows>().ok()?;
    Some((row, stored))
}

/// The yes stamps the charter he names, and only as he reviewed it (the old `lifecycle/charter_ops.rs`, FIX 8682):
/// the staged block of the slate's own agent, with both hashes he presents again and with the document still
/// reading the text those rows were compiled from, becomes the block in force (FIX 8753: one stamp for the whole
/// charter). A charter compiled again since his review, or a document changed by another hand, is refused.
fn stamp(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, s: &StoredSlate, yes: CharterYes) -> Result<Batch, Refusal> {
    let none = || Refusal::new(words::NO_SUCH_SLATE, "no charter of this slate's agent is staged under that id at this place");
    let staged_key = charter_key(yes.charter, STAGED);
    let (row, staged) = charter_block(cx, view, &staged_key).filter(|(_, c)| s.kind == ActorKind::OwnAgent && c.agent == s.actor).ok_or_else(none)?;
    let text = core.memory().read_document(view, EntityId(yes.charter)).ok_or_else(none)?;
    // The hashes he presents must be those of the document as it reads now and of the staged rows.
    if !charter::in_force(Some((yes.text_hash, yes.rows_hash)), &text, &staged.block.rows) {
        return Err(hash_differs("the charter's text and rows"));
    }
    let key = charter_key(yes.charter, IN_FORCE);
    let expected = view.get(&key).map_or(Expected::Absent, |r| Expected::Version(r.version()));
    let in_force = charter_draft(key.clone(), row.place, &staged)?;
    Ok(Batch::new().expect(key, expected).put(in_force).expect(staged_key.clone(), Expected::Version(row.version())).delete(staged_key))
}

/// FIX 8753: the rows are in force only while the stamp binds the document as it reads now and the rows kept with
/// it. While a proposal waits, the document reads the proposal (this pack wrote it at the compile) and the block in
/// force stands by its rows; any other text is another hand's change and breaks the stamp.
fn charter_seen(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, charter: Id) -> Option<CharterSeen> {
    let text = core.memory().read_document(view, EntityId(charter))?;
    let block = |part| charter_block(cx, view, &charter_key(charter, part)).map(|(_, c)| c.block);
    let (stamped, staged) = (block(IN_FORCE), block(STAGED));
    let agent = charter_block(cx, view, &charter_key(charter, IN_FORCE)).or_else(|| charter_block(cx, view, &charter_key(charter, STAGED)))?.1.agent;
    let proposal = staged.as_ref().map(|b| b.text_hash).filter(|hash| *hash == charter::text_hash(&text));
    let in_force = stamped.filter(|b| charter::in_force(Some((proposal.unwrap_or(b.text_hash), b.rows_hash)), &text, &b.rows));
    Some(CharterSeen { charter, agent, in_force, staged })
}

impl Default for SlateBody {
    fn default() -> Self {
        SlateBody::new()
    }
}

impl CompiledBody for SlateBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if n == &verbs::DRAFT => self.draft_verb(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::EDIT => self.edit(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::DISCARD => self.discard(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::ACCEPT => self.accept(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::DIFF => self.diff(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::CHARTER_COMPILE => self.charter_compile(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::READ => self.read(cx, view, core, self.args(n, cx, input)?),
            _ => Err(no_such_entry(name)),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

pub fn slate_key(id: Id) -> RowKey {
    let mut key = id.to_stored().to_vec();
    key.extend_from_slice(SLATE_PART);
    RowKey::new(kinds::TABLE_SLATE, key)
}

fn no_such_slate() -> Refusal {
    Refusal::new(words::NO_SUCH_SLATE, "no slate with that id is shown at this place")
}

fn fit(d: &Description) -> Result<(), Refusal> {
    delta::check(d).map_err(|u| match u {
        Unfit::TooLarge => Refusal::new(
            words::TOO_LARGE,
            format!(
                "a description has at most {} things and {} powers, a name 1 to {} bytes, a thing at most {} header parameters",
                bounds::THINGS,
                bounds::POWERS,
                bounds::NAME_BYTES,
                bounds::HEADER_PARAMETERS
            ),
        ),
        Unfit::DuplicateThing => Refusal::new(words::DUPLICATE_THING, "two things of the description share a name"),
        Unfit::NoThing => Refusal::new(words::NO_THING, "a tool server's description names at least one thing"),
    })
}

fn drafted(s: &StoredSlate) -> Result<(), Refusal> {
    if s.state == SlateState::Drafted { Ok(()) } else { Err(Refusal::new(words::NOT_DRAFTED, format!("the slate is {:?}", s.state))) }
}

fn hash_differs(what: &str) -> Refusal {
    Refusal::new(words::HASH_DIFFERS, format!("{what} named are not the slate's as stored"))
}

fn answered(id: Id, s: &StoredSlate, batch: Batch) -> Result<Answer, Refusal> {
    let out = SlateAnswer { slate: id, state: s.state, description_hash: s.description_hash, rows_hash: s.rows_hash, rows: s.modes.len() as u32 };
    Ok(Answer { output: encode(&out), batch, ..Answer::default() })
}

fn mode_named(n: &str) -> Option<Mode> {
    match n {
        "always_allow" => Some(Mode::AlwaysAllow),
        "ask_when_unsure" => Some(Mode::AskWhenUnsure),
        "always_ask" => Some(Mode::AlwaysAsk),
        "never_allow" => Some(Mode::NeverAllow),
        _ => None,
    }
}

fn class_named(n: &str) -> Option<DataClass> {
    match n {
        "public" => Some(DataClass::Public),
        "personal" => Some(DataClass::Personal),
        "secret" => Some(DataClass::Secret),
        _ => None,
    }
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: plain data")
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the slate pack has no verb {name}"))
}
