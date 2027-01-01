//! A slate's words live in Memory so erasure takes them. Its row holds modes, hashes and state.
//! Calls see only rows inside their place and cannot distinguish an out-of-scope id from a missing one.
//! Accepting stamps the reviewed charter and the slate. Grants, settings and budgets remain core writes (G6).

use crate::charter;
use crate::declaration::declaration;
use crate::delta::{self, Unfit};
use crate::draft::{self, DraftKeys, Rulings, draft};
use crate::forms::*;
use crate::{keys, kinds, receipts, record, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityId, NewEntity, NewRecord, RecordBody, RecordId, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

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

/// The words of a slate, the text of its record of Memory's (`record.rs`: plain lines): the description, the rows
/// as drafted (their reasons, no mode) and the subjects that dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// On the staged block only: the proposal's text. The entity's document is the text last stamped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The proposal was written by an agent, a machine or a pack: the yes writes its text as generated, not stated.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_agent: bool,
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

    // A missing setting has its declared default. A malformed setting fails closed.
    fn draft_keys(&self, cx: &ActContext) -> DraftKeys {
        let value = |key: &Name| {
            cx.settings.get(key).or_else(|| {
                self.declaration.keys.iter().find(|k| &k.name == key).map(|k| &k.default)
            })
        };
        let name = |key| value(key).and_then(Value::as_name).map(Name::as_str);
        DraftKeys {
            default_mode: name(&keys::DEFAULT_MODE).and_then(mode_named).unwrap_or(DraftKeys::default().default_mode),
            offer_never_ask: value(&keys::OFFER_NEVER_ASK).and_then(Value::as_bool) == Some(true),
            min_actors: value(&keys::RULINGS_MIN_ACTORS)
                .and_then(Value::as_int)
                .and_then(|n| u32::try_from(n.max(1)).ok())
                .unwrap_or(u32::MAX),
            private_ceiling: name(&keys::PRIVATE_CLASS_CEILING).and_then(class_named).unwrap_or(DataClass::Public),
        }
    }

    fn slates(&self, cx: &ActContext, view: &dyn View) -> impl Iterator<Item = (Id, Row, StoredSlate)> {
        view.scan(&kinds::TABLE_SLATE, b"")
            .into_iter()
            .filter(move |(_, row)| row.kind == kinds::SLATE && row.place.is_inside(&cx.place))
            .filter_map(|(key, row)| {
                let id = Id::from_stored(key.strip_suffix(SLATE_PART)?)?;
                let stored = row.read_in_form::<StoredSlate>().ok()?;
                Some((id, row, stored))
            })
    }

    fn slate(&self, cx: &ActContext, view: &dyn View, id: Id) -> Result<(Row, StoredSlate), Refusal> {
        let row = view.get(&slate_key(id)).filter(|row| row.kind == kinds::SLATE && row.place.is_inside(&cx.place)).ok_or_else(no_such_slate)?;
        let stored = row.read_in_form::<StoredSlate>().map_err(|_| no_such_slate())?;
        Ok((row, stored))
    }

    /// The slate in force for each actor inside the call's place: its newest accepted one.
    fn in_force(&self, cx: &ActContext, view: &dyn View) -> BTreeMap<Id, (Id, Row, StoredSlate)> {
        newest_accepted(self.slates(cx, view).map(|(id, row, s)| (id, row.stamp.when.0, row, s)).collect())
    }

    fn discard_drafts(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, mut batch: Batch, actor: Id, which: impl Fn(Id, &StoredSlate) -> bool) -> Result<Batch, Refusal> {
        for (other, row, s) in self.slates(cx, view) {
            if s.actor == actor && s.state == SlateState::Drafted && which(other, &s) {
                batch = batch.and(discarded(cx, view, core, other, &row, s)?.1);
            }
        }
        Ok(batch)
    }

    // Keep one draft per drafter and actor. Another member cannot displace the Owner's draft.
    fn stage(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, words: SlateWords, state: SlateState, revises: Option<Id>, powers_widened: bool) -> Result<(Id, StoredSlate, Batch), Refusal> {
        let stored = StoredSlate {
            actor: words.description.actor,
            kind: words.description.kind,
            drafted_by: cx.actor.id,
            proposed: as_agent(cx),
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
            text: record::write(&words),
            fields: BTreeMap::new(),
            source: Source::ToolOutput,
            level: level::PRIVATE,
            written_from: about_a_person(view, stored.actor),
            origin: cx.act.to_stored().to_vec(),
            occurred: None,
        };
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Outside }, at: cx.at };
        let (RecordId(id), mut batch) = core.memory().put_record(view, self.kind(&kinds::DESCRIPTION), &writer, new)?;
        batch = put_slate(batch, id, cx.place, Expected::Absent, &stored)?;
        batch = self.discard_drafts(cx, view, core, batch, stored.actor, |_, s| s.drafted_by == stored.drafted_by)?;
        Ok((id, stored, batch))
    }

    fn rulings(view: &dyn View, newest: BTreeMap<Id, (Id, Row, StoredSlate)>) -> Rulings {
        let mut rulings = Rulings::default();
        for (id, _, slate) in newest.into_values() {
            // The traits are in the record. A broken or unavailable record gives no evidence.
            if let Words::Read(words) = slate_words(view, id, &slate) {
                rulings.include(&words.description, &words.rows);
            }
        }
        rulings
    }

    fn rulings_beside(&self, cx: &ActContext, view: &dyn View, actor: Id) -> Rulings {
        let mut others = self.in_force(cx, view);
        others.remove(&actor);
        Self::rulings(view, others)
    }

    fn draft_verb(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: DraftArgs) -> Result<Answer, Refusal> {
        fit(&args.description)?;
        let rows = draft(&args.description, &self.rulings_beside(cx, view, args.description.actor), &self.draft_keys(cx));
        let words = SlateWords { description: args.description, rows, dropped: Vec::new() };
        let (id, stored, batch) = self.stage(cx, view, core, words, SlateState::Drafted, None, false)?;
        Ok(answered(id, &stored, batch).ending_in(receipts::DRAFTED))
    }

    fn edit(&self, cx: &ActContext, view: &dyn View, args: EditArgs) -> Result<Answer, Refusal> {
        if args.changes.len() > bounds::CHANGES {
            return Err(Refusal::new(words::TOO_LARGE, format!("an edit holds at most {} changes", bounds::CHANGES)));
        }
        let (row, mut s) = self.slate(cx, view, args.slate)?;
        drafted(&s)?;
        let mut w = slate_words(view, args.slate, &s).needed()?;
        if s.rows_hash != args.rows_hash {
            return Err(hash_differs("the rows"));
        }
        let by_subject: BTreeMap<_, _> = w.rows.iter().enumerate().map(|(i, row)| (&row.subject, i)).collect();
        for (subject, mode) in args.changes {
            let &index = by_subject.get(&subject)
                .ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "the slate has no row for that thing"))?;
            s.modes[index] = (mode, true);
        }
        w.restore_modes(&s);
        s.rows_hash = delta::rows_hash(&w.rows);
        let batch = put_slate(Batch::new(), args.slate, row.place, Expected::Version(row.version()), &s)?;
        Ok(answered(args.slate, &s, batch).ending_in(receipts::EDITED))
    }

    // Declining a charter removes only its staged proposal.
    fn discard(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: SlateRef) -> Result<Answer, Refusal> {
        let Ok((row, s)) = self.slate(cx, view, args.slate) else {
            let key = charter_key(args.slate, STAGED);
            let (row, c) = charter_block(cx, view, &key).ok_or_else(no_such_slate)?;
            let out = SlateAnswer { slate: args.slate, state: SlateState::Discarded, description_hash: c.block.text_hash, rows_hash: c.block.rows_hash, rows: c.block.rows.len() as u32 };
            return Ok(Answer { output: encode(&out), batch: Batch::new().expect(key.clone(), Expected::Version(row.version())).delete(key), ..Answer::default() });
        };
        drafted(&s)?;
        let (s, batch) = discarded(cx, view, core, args.slate, &row, s)?;
        Ok(answered(args.slate, &s, batch))
    }

    // Both hashes bind the Owner's decision (FIX 988, 9304). A charter may be stamped against
    // an already accepted slate if it is still the one in force for that agent.
    fn accept(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: AcceptArgs) -> Result<Answer, Refusal> {
        let (row, mut s) = self.slate(cx, view, args.slate)?;
        let stands = args.charter.is_some() && s.state == SlateState::Accepted && self.in_force(cx, view).get(&s.actor).is_some_and(|(id, ..)| *id == args.slate);
        if !stands {
            drafted(&s)?;
        }
        // The yes is on the words as they read now: both hashes are worked out again from the record. A slate in
        // force whose words are not at hand stands by its row, and a charter's yes may still name it.
        let words = slate_words(view, args.slate, &s);
        if !(stands && matches!(words, Words::NotAtHand)) {
            words.needed()?;
        }
        if s.description_hash != args.description_hash {
            return Err(hash_differs("the description"));
        }
        if s.rows_hash != args.rows_hash {
            return Err(hash_differs("the rows"));
        }
        if own_reach(&s, cx.actor.id) {
            return Err(Refusal::new(words::OWN_REACH, "nobody accepts a slate that widens their own reach, or one they proposed as an agent"));
        }
        let mut batch = match args.charter {
            Some(yes) => self.stamp(cx, view, core, &s, yes)?,
            None => Batch::new(),
        };
        let expected = Expected::Version(row.version());
        if stands {
            batch = batch.expect(slate_key(args.slate), expected);
        } else {
            s.state = SlateState::Accepted;
            batch = put_slate(batch, args.slate, row.place, expected, &s)?;
            batch = self.discard_drafts(cx, view, core, batch, s.actor, |other, _| other != args.slate)?;
        }
        Ok(answered(args.slate, &s, batch).ending_in(receipts::ACCEPTED))
    }

    // One stamp binds the reviewed text and rows together, even across recompiles (FIX 8682, 8753).
    fn stamp(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, s: &StoredSlate, yes: CharterYes) -> Result<Batch, Refusal> {
        let none = || Refusal::new(words::NO_SUCH_SLATE, "no charter of this slate's agent is staged under that id at this place");
        let staged_key = charter_key(yes.charter, STAGED);
        let (row, staged) = charter_block(cx, view, &staged_key).filter(|(_, c)| s.kind == ActorKind::OwnAgent && c.agent == s.actor).ok_or_else(none)?;
        let text = staged.text.ok_or_else(none)?;
        // The hashes he presents must be those of the staged text and of the staged rows, worked out now.
        if !charter::in_force(Some((yes.text_hash, yes.rows_hash)), &text, &staged.block.rows) {
            return Err(hash_differs("the charter's text and rows"));
        }
        let writer = proved_writer(cx, core);
        let (EntityId(entity), batch) = core.memory().put_entity(view, self.kind(&kinds::CHARTER), &writer, charter_entity(view, staged.agent, row.place, Some(text), &writer))?;
        if entity != yes.charter {
            return Err(none());
        }
        let key = charter_key(yes.charter, IN_FORCE);
        let expected = view.get(&key).map_or(Expected::Absent, |r| Expected::Version(r.version()));
        let in_force = charter_draft(key.clone(), row.place, &StoredCharterRows { agent: staged.agent, block: staged.block, text: None, by_agent: false })?;
        Ok(batch.expect(key, expected).put(in_force).expect(staged_key.clone(), Expected::Version(row.version())).delete(staged_key))
    }

    // The caller cannot choose an older, more permissive base (FIX 11677).
    fn diff(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: DiffArgs) -> Result<Answer, Refusal> {
        fit(&args.description)?;
        let mut others = self.in_force(cx, view);
        let (base, _, from) = others
            .remove(&args.description.actor)
            .ok_or_else(|| Refusal::new(words::NOT_ACCEPTED, "a diff is made against the actor's accepted slate, and it has none at this place"))?;
        if base != args.from {
            return Err(Refusal::new(words::NOT_NEWEST, "a diff is made against the newest accepted slate of the actor, and the slate named is not it"));
        }
        let was = slate_words(view, base, &from).needed()?;
        let drafted_rows = draft(&args.description, &Self::rulings(view, others), &self.draft_keys(cx));
        let d = delta::diff(&was.description, &was.rows, &args.description, drafted_rows);
        let (asked_again, carried, dropped) = (d.count(RowAsk::AskedAgain), d.count(RowAsk::Carried), d.dropped.len() as u32);
        let powers_widened = delta::powers_widen(&was.description, &args.description);
        // FIX 8681, FIX 6041: reaching no further, it stands under his yes on the slate it revises. An actor of
        // another kind is another actor to bound (an own agent's slate carries a charter's stamp): asked again.
        let same_kind = was.description.kind == args.description.kind;
        let state = if same_kind && d.reaches_no_further(powers_widened) { SlateState::Accepted } else { SlateState::Drafted };
        let words = SlateWords { description: args.description, rows: d.rows, dropped: d.dropped };
        let (id, stored, batch) = self.stage(cx, view, core, words, state, Some(base), powers_widened)?;
        let out = DiffAnswer { slate: id, state, description_hash: stored.description_hash, rows_hash: stored.rows_hash, asked_again, carried, dropped, powers_widened };
        let word = match (state, dropped) {
            (SlateState::Drafted, _) => receipts::ASKED_AGAIN,
            (_, 0) => receipts::CARRIED,
            _ => receipts::DROPPED,
        };
        Ok(Answer { output: encode(&out), batch, ..Answer::default() }.ending_in(word))
    }

    /// The text into rows by the grammar, staged for the Owner beside the block in force: a proposal changes no
    /// enforcement (the old `lifecycle/charter_ops.rs`). The proposal's text and rows wait in the staged block; the
    /// entity's document is the text last stamped and this verb never writes it.
    // SLATE-CR-6: a body learns its entity's id only from a put, so each compile puts the entity again, unchanged.
    fn charter_compile(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CharterArgs) -> Result<Answer, Refusal> {
        if args.text.len() > bounds::CHARTER_BYTES || args.text.lines().count() > bounds::CHARTER_LINES {
            return Err(Refusal::new(words::TOO_LARGE, format!("a charter has at most {} bytes and {} lines", bounds::CHARTER_BYTES, bounds::CHARTER_LINES)));
        }
        if !core.person_is_live_agent(args.agent) {
            return Err(Refusal::new(
                words::CHARTER_UNREADABLE,
                "a charter must name a live agent of the vault",
            ));
        }
        let compiled = charter::compile(&args.text).map_err(|i| Refusal::new(words::CHARTER_UNREADABLE, format!("line {}: {}", i.line, i.why)))?;
        let by_agent = as_agent(cx) || core.memory().writer().is_some_and(|w| w.class != WriterClass::Human);
        let writer = proved_writer(cx, core);
        let (EntityId(entity), batch) = core.memory().put_entity(view, self.kind(&kinds::CHARTER), &writer, charter_entity(view, args.agent, cx.place, None, &writer))?;
        let key = charter_key(entity, STAGED);
        let expected = view.get(&key).map_or(Expected::Absent, |r| Expected::Version(r.version()));
        let out = CharterAnswer { charter: entity, text_hash: compiled.text_hash, rows_hash: compiled.rows_hash, rows: compiled.rows.len() as u32 };
        let block = CharterBlock { rows: compiled.rows, text_hash: compiled.text_hash, rows_hash: compiled.rows_hash };
        let staged = charter_draft(key.clone(), cx.place, &StoredCharterRows { agent: args.agent, block, text: Some(args.text), by_agent })?;
        Ok(Answer { output: encode(&out), batch: batch.expect(key, expected).put(staged), ..Answer::default() }.ending_in(receipts::COMPILED))
    }

    fn read(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ReadArgs) -> Result<Answer, Refusal> {
        // A row his earlier answers shaped is read with the line that restates them, worked out now and here only.
        let keys = self.draft_keys(cx);
        let seen = |(id, s): (Id, StoredSlate), rulings: &Rulings| {
            // The row is the slate: one whose words are not at hand or broken is shown by its row, with no word.
            let (words, w) = match slate_words(view, id, &s) {
                Words::Read(w) => (WordsState::Read, w),
                // A slate this pack discarded has its record archived by the discard: it is read no more.
                Words::NotAtHand if s.state == SlateState::Discarded => return None,
                Words::NotAtHand => (WordsState::NotAtHand, SlateWords::none(&s)),
                Words::Broken => (WordsState::Broken, SlateWords::none(&s)),
            };
            let mut rows = w.rows;
            for r in rows.iter_mut().filter(|r| r.reason == draft::BY_EARLIER_ANSWERS) {
                if let Some(reason) = draft::why_now(&w.description, &r.subject, rulings, &keys) {
                    r.reason = reason;
                }
            }
            Some(SlateSeen {
                slate: id,
                actor: s.actor,
                kind: s.kind,
                state: s.state,
                description_hash: s.description_hash,
                rows_hash: s.rows_hash,
                rows,
                powers: w.description.powers,
                revises: s.revises,
                dropped: w.dropped,
                powers_widened: s.powers_widened,
                words,
            })
        };
        let answer = match args {
            ReadArgs::Slate { slate } => {
                let one = self.slate(cx, view, slate).ok().and_then(|(_, s)| {
                    let rulings = self.rulings_beside(cx, view, s.actor);
                    seen((slate, s), &rulings)
                });
                ReadAnswer::Slates(one.into_iter().collect())
            }
            ReadArgs::SlatesOf { actor } => {
                let rulings = self.rulings_beside(cx, view, actor);
                ReadAnswer::Slates(self.slates(cx, view).filter(|(_, _, s)| s.actor == actor).filter_map(|(id, _, s)| seen((id, s), &rulings)).collect())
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

/// A slate's words as its record reads now, against the two hashes its row holds. What arrives is data: the
/// record is Memory's, and another hand's verb of Memory's (a redaction, an archive) reaches it.
pub(crate) enum Words {
    /// The record reads and both hashes, worked out again from it, are the row's.
    Read(SlateWords),
    /// The view gives no record of the slate (archived, or not shown).
    NotAtHand,
    /// The record reads as other words than the row's hashes bind.
    Broken,
}

impl Words {
    /// The words a verb needs, or its refusal.
    fn needed(self) -> Result<SlateWords, Refusal> {
        match self {
            Words::Read(w) => Ok(w),
            Words::NotAtHand => Err(Refusal::new(words::WORDS_NOT_AT_HAND, "the record of the slate's words is not at hand (archived, or not shown to the caller)")),
            Words::Broken => Err(Refusal::new(words::HASH_DIFFERS, "the slate's words as they read now are not the ones its hashes bind: the slate is broken")),
        }
    }
}

impl SlateWords {
    fn restore_modes(&mut self, s: &StoredSlate) {
        for (row, &mode) in self.rows.iter_mut().zip(&s.modes) {
            (row.mode, row.changed_by_owner) = mode;
        }
    }

    /// No words: what a read shows of a slate whose record is not at hand or is broken.
    fn none(s: &StoredSlate) -> SlateWords {
        SlateWords { description: Description { actor: s.actor, kind: s.kind, things: Vec::new(), elicitation: false, powers: Vec::new() }, rows: Vec::new(), dropped: Vec::new() }
    }
}

/// The words of a slate, as the view gives its record, checked against the row's hashes.
fn slate_words(view: &dyn View, id: Id, s: &StoredSlate) -> Words {
    let Some(row) = view.get(&record_key(RecordId(id))).filter(|row| row.kind == kinds::DESCRIPTION) else {
        return Words::NotAtHand;
    };
    checked(s, row.read::<RecordBody>().and_then(|body| record::read(&body.text)))
}

// Modes live only in the slate, never in the record visible through Memory.
// All consumers get the same rows whose hash was checked.
pub(crate) fn checked(s: &StoredSlate, read: Option<SlateWords>) -> Words {
    let Some(mut words) = read else { return Words::Broken };
    if words.rows.len() != s.modes.len() || delta::description_hash(&words.description) != s.description_hash {
        return Words::Broken;
    }
    words.restore_modes(s);
    if delta::rows_hash(&words.rows) != s.rows_hash {
        return Words::Broken;
    }
    Words::Read(words)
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

/// A slate discarded: its row says so and the record of its words is archived (no reader meets the outside words
/// of a slate nobody will accept; an erase of the record still takes both).
fn discarded(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, id: Id, row: &Row, mut s: StoredSlate) -> Result<(StoredSlate, Batch), Refusal> {
    s.state = SlateState::Discarded;
    let archived = core.memory().archive(view, &proved_writer(cx, core), &record_key(RecordId(id)))?;
    let batch = put_slate(archived, id, row.place, Expected::Version(row.version()), &s)?;
    Ok((s, batch))
}

/// The proved caller writes as an agent: a pack, a machine, or anyone acting for another person.
fn as_agent(cx: &ActContext) -> bool {
    cx.actor.kind != HolderKind::Person || cx.for_whom != cx.actor
}

/// The proved caller as a writer of Memory's: the Gate's proved writer (a human, an agent, or outside). Where the
/// door gives none (a stand-in), an agent: a body never says `Human` for an act no human made.
fn proved_writer(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Agent }), at: cx.at }
}

/// The row of a person of the vault (a human or an agent) with the id `id`, when the act's view gives it: a
/// charter or a slate about that person names it as its source, so the person's erase takes them (`goes_with`,
/// SLATE-CR-2). An id that is no person's (a tool server, a pack, a foreign agent) names none: it goes with nothing.
fn about_a_person(view: &dyn View, id: Id) -> Vec<RowKey> {
    let key = RowKey::by_id(TABLE_ENTITY, id);
    view.get(&key).filter(|row| row.kind == kinds::PERSON).map(|_| vec![key]).unwrap_or_default()
}

/// One charter for an agent at a place: the entity's origin is a fingerprint of the two. `document`: `None` leaves
/// the text as it stands; the yes hands in the text it stamps, stated by a person or written by an agent.
fn charter_entity(view: &dyn View, agent: Id, place: Place, document: Option<String>, writer: &WriteContext) -> NewEntity {
    let (of, at) = (agent.to_stored(), postcard::to_allocvec(&place).expect("a place encodes: plain data"));
    NewEntity {
        origin: Id::of(CHARTER_OF, &[&of[..], &at[..]]).to_stored().to_vec(),
        place,
        label: "charter".into(),
        fields: Default::default(),
        level: level::PRIVATE,
        document,
        // The label of the writer who writes the text (Memory refuses another): the Owner's yes states the text he
        // reviewed by its hashes, also one an agent drafted (the staged block keeps `by_agent`).
        source: match writer.writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        },
        written_from: about_a_person(view, agent),
    }
}

/// The slate in force for each actor: its newest accepted one. A slate that another accepted slate of the actor
/// revises is superseded whatever the stamps say (two written in one millisecond are ordered by `revises`).
pub fn newest_accepted<W: Ord + Copy, T>(slates: Vec<(Id, W, T, StoredSlate)>) -> BTreeMap<Id, (Id, T, StoredSlate)> {
    let accepted: Vec<_> = slates.into_iter().filter(|(.., s)| s.state == SlateState::Accepted).collect();
    let revised: BTreeSet<(Id, Id)> = accepted.iter().filter_map(|(.., s)| Some((s.actor, s.revises?))).collect();
    let mut newest: BTreeMap<Id, (W, Id, T, StoredSlate)> = BTreeMap::new();
    for (id, when, row, s) in accepted {
        if !revised.contains(&(s.actor, id)) && newest.get(&s.actor).is_none_or(|(w, held, ..)| (when, id) > (*w, *held)) {
            newest.insert(s.actor, (when, id, row, s));
        }
    }
    newest.into_iter().map(|(actor, (_, id, row, s))| (actor, (id, row, s))).collect()
}

/// FIX 8753: the rows are in force only while the stamp binds the document as it reads now and the rows kept with
/// it. A proposal waits beside them and is never compared: any text but the stamped one breaks the stamp, until a
/// yes stamps again.
fn charter_seen(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, charter: Id) -> Option<CharterSeen> {
    let block = |part| charter_block(cx, view, &charter_key(charter, part)).map(|(_, c)| c);
    let (stamped, staged) = (block(IN_FORCE), block(STAGED));
    let agent = stamped.as_ref().or(staged.as_ref())?.agent;
    // The blocks are the charter. A document that is not at hand (its entity archived by a hand of Memory's) takes
    // no stamped row out of force: the rows bound an agent, and an archive must not lift them.
    let text = core.memory().read_document(view, EntityId(charter));
    let document = if text.is_some() { WordsState::Read } else { WordsState::NotAtHand };
    let in_force = stamped.map(|c| c.block).filter(|b| text.as_ref().is_none_or(|text| charter::in_force(Some((b.text_hash, b.rows_hash)), text, &b.rows)));
    let (staged, staged_text) = match staged {
        Some(c) => (Some(c.block), c.text),
        None => (None, None),
    };
    Some(CharterSeen { charter, agent, in_force, staged, staged_text, document })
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
            n if n == &verbs::DISCARD => self.discard(cx, view, core, self.args(n, cx, input)?),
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

fn answered(id: Id, s: &StoredSlate, batch: Batch) -> Answer {
    let out = SlateAnswer { slate: id, state: s.state, description_hash: s.description_hash, rows_hash: s.rows_hash, rows: s.modes.len() as u32 };
    Answer { output: encode(&out), batch, ..Answer::default() }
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
