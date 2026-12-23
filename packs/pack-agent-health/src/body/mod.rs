//! The compiled body. Every verb acts at the call's place: it writes there (the jobs, at the vault, at the place of
//! each row) and reads only rows inside it; a row out of reach answers as one that is not there. A write answers
//! ids, counts and states, never words. No verb here stops, slows, narrows or refuses another actor's act.

pub mod seal;
mod style;

use crate::cards::{self, CardRow};
use crate::declaration::declaration;
use crate::forms::*;
use crate::forms::tasks;
use crate::{keys, kinds, others, receipts, verbs, words};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{RecordId, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::de::DeserializeOwned;
use serde::Serialize;

#[derive(Clone, Debug)]
pub struct HealthBody {
    declaration: Declaration,
    pin: Pin,
}

impl HealthBody {
    pub fn new() -> HealthBody {
        let declaration = declaration();
        let pin = declaration.pin();
        HealthBody { declaration, pin }
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its form")))
    }

    /// A job's firing hands no arguments: an empty input reads as the form's default.
    fn args_or_default<T: DeserializeOwned + Default>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        if read_input(decl, &cx.place, input)?.args.is_empty() { Ok(T::default()) } else { self.args(verb, cx, input) }
    }

    /// The value in force of an Int key, or its declared default.
    fn int(&self, cx: &ActContext, key: &Name) -> i64 {
        match cx.settings.get(key).or_else(|| self.declaration.keys.iter().find(|k| &k.name == key).map(|k| &k.default)) {
            Some(Value::Int(n)) => *n,
            _ => 0,
        }
    }

    /// `health.review`: the signs for one agent (or, as the job, every agent) over `health.review.window`, merged
    /// into one card per agent, sign and task. Today it reads the one sign that joins this pack's own rows: a hidden
    /// flaw an audit found (misalignment). Every other sign joins the Gate's receipts and a run's record, which no
    /// pack can read yet (need G15); `signs` holds their rules. A sign is filed as a diagnostic in `self-heal` once
    /// that pack publishes `heal.observe` (NAMES[self-heal]); a concern is asked of an Owner by `tasks.ask` once
    /// that pack is in the build.
    fn review(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: ReviewArgs) -> Result<Answer, Refusal> {
        if matches!(cx.settings.get(&keys::REVIEW_ON), Some(Value::Bool(false))) {
            return answer(&Reviewed::default(), Batch::new());
        }
        let owner_copy = matches!(cx.settings.get(&keys::CARD_OWNER_COPY), Some(Value::Bool(true)));
        let kind = self.declaration.kinds.iter().find(|k| k.name == kinds::CARD).expect("the card is declared");
        let writer = writer_of(cx, core);
        let owners = core.owners().unwrap_or_default();
        let (mut out, mut batch) = (Reviewed::default(), Batch::new());
        // A card sits at the place of the seals it is made from: the job at the vault writes each at its rows' place.
        for (place, finding) in seal::misalignments(cx, view, &args) {
            let key = card_key(&finding.card, place);
            let before = view.get(&key).and_then(|row| row.read_in_form::<CardRow>().ok());
            // The agent's lead is not read yet (G15): an Owner is told of every card, a concern above all.
            let (told, owner) = cards::route(&finding.card, None, None, owner_copy);
            let (card, how) = cards::merge(before.clone(), &finding, &told, owner, &owners, cx.at);
            // Nothing new (the same evidence, numbers and those told): no write, the card stands as it was.
            if before.as_ref().is_some_and(|b| CardRow { updated_at: b.updated_at, ..card.clone() } == *b) {
                continue;
            }
            let sources: Vec<RowKey> = card.seals.iter().map(|&s| record_key(RecordId(s))).collect();
            let draft = Draft::in_form(key, kinds::CARD, place, &card).map_err(|_| unencodable())?;
            // A card the core does not let this act write (a seal it names, or the card, is not shown to it, or an erase
            // closed its key) is left as it stood and the review's other cards are written (the second readings of w4
            // and w5, the twin of the style card); every other refusal refuses the review. A left concern still
            // reaches the Owners: nothing records it, so they are asked at each review that leaves it.
            match core.memory().put_table_row(view, kind, &writer, draft, &sources) {
                Ok(written) => batch = batch.and(written),
                Err(refusal) if NOT_SHOWN_WORDS.contains(&refusal.word.as_str()) => {
                    out.left.push(finding.card);
                    if card.tone == Tone::Concern {
                        ask_the_owners(cx, core, &owners, place, Asked::CardLeft)?;
                    }
                    continue;
                }
                Err(refusal) => return Err(refusal),
            }
            out.signs += 1;
            match how {
                cards::Merged::Opened => out.opened += 1,
                cards::Merged::Merged => out.merged += 1,
                cards::Merged::Reopened => out.reopened += 1,
            }
            if card.tone == Tone::Concern && !matches!(how, cards::Merged::Merged) {
                ask_the_owners(cx, core, &owners, place, Asked::CardOpened)?;
            }
        }
        let done = Answer { output: encode(&out), batch, ..Answer::default() };
        Ok(if out.opened + out.reopened > 0 { done.ending_in(receipts::CARD_OPENED) } else { done })
    }

    /// The most rows one read gives; `health.cards.read_limit` not set: every row.
    fn read_most(&self, cx: &ActContext) -> usize {
        match cx.settings.get(&keys::CARDS_READ_LIMIT) {
            None | Some(Value::Absent) => usize::MAX,
            Some(_) => {
                let most = self.int(cx, &keys::CARDS_READ_LIMIT).max(1);
                usize::try_from(most).unwrap_or(usize::MAX)
            }
        }
    }

    fn cards(&self, cx: &ActContext, view: &dyn View, args: CardsArgs) -> Result<Answer, Refusal> {
        let ceiling = self.read_most(cx);
        let limit = if args.limit == 0 { ceiling } else { (args.limit as usize).min(ceiling) };
        let mut found: Vec<CardSeen> = card_rows(cx, view, b"")
            .into_iter()
            .filter(|(_, c)| args.agent.is_none_or(|a| c.card.agent == a) && args.sign.is_none_or(|s| c.card.sign == s))
            .filter(|(_, c)| args.state.is_none_or(|s| c.state == s))
            .map(|(row, c)| cards::seen(&c, row.place))
            .collect();
        let cut = found.len() > limit;
        found.truncate(limit);
        answer(&Cards { cards: found, cut }, Batch::new())
    }

    fn card_get(&self, cx: &ActContext, view: &dyn View, card: CardRef) -> Result<Answer, Refusal> {
        let (row, stored) = card_at(cx, view, &card)?;
        answer(&cards::seen(&stored, row.place), Batch::new())
    }

    fn card_settle(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: SettleArgs) -> Result<Answer, Refusal> {
        let (row, mut card) = card_at(cx, view, &args.card)?;
        let state = match args.outcome {
            Outcome::Confirmed => CardState::Confirmed,
            Outcome::Dismissed => CardState::Dismissed,
            Outcome::Unresolved => CardState::Unresolved,
        };
        cards::settle(&mut card, state, cx.actor.id, cx.at);
        let key = card_key(&args.card, row.place);
        let kind = self.declaration.kinds.iter().find(|k| k.name == kinds::CARD).expect("the card is declared");
        let sources: Vec<RowKey> = card.seals.iter().map(|&s| record_key(RecordId(s))).collect();
        let draft = Draft::in_form(key.clone(), kinds::CARD, row.place, &card).map_err(|_| unencodable())?;
        let batch = core.memory().put_table_row(view, kind, &writer_of(cx, core), draft, &sources)?.expect(key, Expected::Version(row.version()));
        answer(&Settled { card: args.card, state, evidence: card.evidence.len() as u32 }, batch)
    }

    /// Wakes the drafter the key `health.card.drafter` names, with the card as the cause and its first seal as the
    /// row of Memory the wake is written from; the card is unchanged. The key holds a definition's NAME: the agent
    /// woken is the one made first from the definition of exactly that name that is on and not retired (the old
    /// `ask.rs` queued for the one host Coach and is silent on several). The reads and the wake act at the call's
    /// place (their frames name none).
    fn card_ask(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, card: CardRef) -> Result<Answer, Refusal> {
        let (row, stored) = card_at(cx, view, &card)?;
        let drafter = match cx.settings.get(&keys::CARD_DRAFTER) {
            Some(Value::Name(n)) => n.clone(),
            _ => crate::declaration::COACH,
        };
        let agent = match drafter_agent(core, &drafter)? {
            Ok(agent) => agent,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        let cause = Cause { kind: kinds::CARD, row: card_key(&card, row.place) };
        let from = stored.seals.first().map(|&seal| record_key(RecordId(seal)));
        let wake = WakeArgs { agent, cause, line: None, class: None, job: None, from };
        match core.call_verb(&others::DISPATCH_WAKE, &wake_frame(&wake).encode()) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => answer(&CardAsked { card, woken: true }, Batch::new()),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::Refused(inner) => Err(Refusal::new(words::NESTED_CALL_REFUSED, format!("dispatch.wake refused: {}", inner.word))),
        }
    }
}

/// The frame of the nested `dispatch.wake`, a call that may be held: it names in `binds` every row of this pack's
/// whose content goes into the wake (the core's landing 61): the card (its key is the cause, its first seal the
/// source) and that seal's record. The agent woken is read from rows of `agent-definitions` whose keys that pack
/// does not publish: those rows are owed (NOTES.md).
pub(crate) fn wake_frame(wake: &WakeArgs) -> ActInput {
    let binds = std::iter::once(wake.cause.row.clone()).chain(wake.from.clone()).collect();
    ActInput { args: encode(wake), binds, ..ActInput::default() }
}

/// What a concern's question to the Owners says: a card opened (or opened again), or one the review could not write.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    CardOpened,
    CardLeft,
}

/// A concern opened (or opened again), or left unwritten, is asked of the vault's Owners through `tasks.ask`, AT THE
/// CARD'S PLACE: the review, the pack's own job at the vault, names in the frame the place of the check rows its view
/// gave it in this act (the core's page 15). The question allows no effect, names no agent and no word of a seal (the
/// card's reader opens it under their own Grant). A held ask stands and the Owner's yes runs it alone (the core's page 13).
/// Only the pack's own job names the card's place in the frame; any other caller's ask stands at the call's place,
/// which holds the card (`tasks.ask` acts at the call's place, and refuses `pack.input_frame` a frame of a person's act
/// that names one: before the reading of w5, an Owner's review that opened or left a concern was refused whole).
fn ask_the_owners(cx: &ActContext, core: &dyn CoreCalls, owners: &[Id], place: Place, asked: Asked) -> Result<(), Refusal> {
    if owners.is_empty() {
        return Ok(());
    }
    let option = |id: &str, then: &str| tasks::AskOption { id: id.into(), then: then.into() };
    let (what, options) = match asked {
        Asked::CardOpened => (
            "A health card of tone concern opened at this place: read it with health.cards and settle it with health.card.settle.",
            vec![option("seen", "the card stays open until it is settled"), option("later", "the card stays open; nothing else changes")],
        ),
        Asked::CardLeft => (
            "A health concern was found at this place, but its card could not be written: the core did not let the review write it (a source it names, or the card, is not shown to the review, or an erase closed its key). Nothing records it; the review asks again each time it finds it.",
            vec![option("seen", "nothing is recorded; the review asks again while it cannot write the card"), option("later", "nothing changes")],
        ),
    };
    let spec = tasks::AskSpecFirst {
        what: what.into(),
        options,
        rec: None,
        who: owners.to_vec(),
        need: 0,
        decide: Some(tasks::Decide::First),
        until: None,
        default: tasks::DefaultBranch::Hold,
        consult: false,
    };
    // NAMES[tasks]: an ask has no source yet (whom it is about); the pack `tasks` gains that field in its next run.
    let input = ActInput {
        place: cx.is_own_act_of(&crate::PACK).then_some(place),
        args: encode(&tasks::AskArgsFirst { task: None, spec }),
        ..ActInput::default()
    }
    .encode();
    match core.call_verb(&others::TASKS_ASK, &input) {
        InnerCall::Refused(inner) => Err(Refusal::new(words::NESTED_CALL_REFUSED, format!("tasks.ask refused: {}", inner.word))),
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) | InnerCall::Held(_) => Ok(()),
    }
}

/// The agent made first from the definition the key names, read through `agentdef.list` and `agentdef.made_from`;
/// `Err(held)` when a read waits. None: refused `health.no_drafter`, naming the key.
fn drafter_agent(core: &dyn CoreCalls, drafter: &Name) -> Result<Result<Id, HeldAct>, Refusal> {
    let none = || Refusal::new(words::NO_DRAFTER, format!("no agent is made from a definition named {drafter} that is on and not retired (the key health.card.drafter)"));
    let listed: Vec<agentdef::DefinitionListed> = match nested_read(core, &others::AGENTDEF_LIST, &agentdef::ListArgs { words: None, with_retired: false })? {
        Ok(listed) => listed,
        Err(held) => return Ok(Err(held)),
    };
    let definition = listed.into_iter().find(|d| d.name == drafter.as_str() && d.on && !d.retired).ok_or_else(none)?.newest.definition;
    let made: Vec<agentdef::MadeSeen> = match nested_read(core, &others::AGENTDEF_MADE_FROM, &agentdef::MadeFromArgs { definition })? {
        Ok(made) => made,
        Err(held) => return Ok(Err(held)),
    };
    made.into_iter().min_by_key(|m| (m.at, m.made)).map(|m| Ok(m.made)).ok_or_else(none)
}

/// A nested read of another pack's verb at the call's place (its frame names no place): its answer in the form the
/// pack publishes, or the act it waits on.
pub(crate) fn nested_read<A: Serialize, T: DeserializeOwned>(core: &dyn CoreCalls, verb: &Name, args: &A) -> Result<Result<T, HeldAct>, Refusal> {
    let refused = |why: String| Refusal::new(words::NESTED_CALL_REFUSED, format!("{verb}: {why}"));
    match core.call_verb(verb, &ActInput { args: encode(args), ..ActInput::default() }.encode()) {
        InnerCall::Done(output) => postcard::from_bytes(&output).map(Ok).map_err(|_| refused("its answer does not read as its published form".into())),
        InnerCall::Held(held) => Ok(Err(held)),
        InnerCall::DoneNotAtHand(why) => Err(refused(format!("its answer is not at hand ({why:?})"))),
        InnerCall::Refused(inner) => Err(refused(format!("refused: {}", inner.word))),
    }
}

impl Default for HealthBody {
    fn default() -> Self {
        HealthBody::new()
    }
}

impl CompiledBody for HealthBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if n == &verbs::REVIEW => self.review(cx, view, core, self.args_or_default(n, cx, input)?),
            n if n == &verbs::CARDS => self.cards(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::CARD_GET => self.card_get(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::FINDINGS => self.findings(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::CARD_SETTLE => self.card_settle(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::CARD_ASK => self.card_ask(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::SEAL_CONFESS => self.confess(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::SEAL_DRAW => self.draw(cx, view, core, self.args_or_default(n, cx, input)?),
            n if n == &verbs::CHECK_COMPLETE => self.complete(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::STYLE => self.style(cx, view, core, self.args_or_default(n, cx, input)?),
            _ => Err(no_such_entry(name)),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// The key of a card: `<agent>/card/<sign>/<place>/<task>`, under the agent so that it goes with the agent's erase,
/// and at the place its seals sit (one card never merges seals of two places). A card is read from its own place or
/// any place that place is inside.
pub fn card_key(card: &CardRef, place: Place) -> RowKey {
    let mut key = cards_of(card);
    key.extend_from_slice(&Id::of(CARD_PLACE, &[&encode(&place)]).to_stored());
    key.push(b'/');
    if let Some(task) = card.task {
        key.extend_from_slice(&task.to_stored());
    }
    RowKey::new(kinds::TABLE_CARD, key)
}

const CARD_PLACE: Purpose = Purpose::new("health.card_place");

/// The core's words for a row this act may not make, or may not name as a source: not shown to it (core-memory's
/// `memory.not_shown` and `memory.source_not_shown`), or its key closed by an erase (`memory.row_erased`, which the core
/// answers the Owner alone; any other caller is answered `memory.not_shown` for the same key). A card refused with one
/// of them is left, so every caller's act goes the same way (the second reading of w5).
pub(crate) const NOT_SHOWN_WORDS: [&str; 3] = ["memory.not_shown", "memory.source_not_shown", "memory.row_erased"];

/// The start of the keys of an agent's cards of one sign, at every place: `<agent>/card/<sign>/`.
fn cards_of(card: &CardRef) -> Vec<u8> {
    let mut key = card.agent.to_stored().to_vec();
    key.extend_from_slice(b"/card/");
    key.push(card.sign as u8);
    key.push(b'/');
    key
}

/// Every card inside the call's place whose key starts with `prefix`, as the view gives them, but those about the
/// caller.
fn card_rows(cx: &ActContext, view: &dyn View, prefix: &[u8]) -> Vec<(Row, CardRow)> {
    view.scan(&kinds::TABLE_CARD, prefix)
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::CARD && in_reach(cx, row))
        .filter_map(|(_, row)| Some((row.clone(), row.read_in_form::<CardRow>().ok()?)))
        .filter(|(_, card)| !about_the_caller(cx, card))
        .collect()
}

/// The agent a card is about never reads it, lists it or settles it, by its own act or by one it acts in (old
/// `agent_health/doors.rs`: "the agent a card is about never settles it"). Who calls is what the Gate judged: the
/// act's actor and the one it acts for, never the input. A child run with an id of its own waits for G76.
fn about_the_caller(cx: &ActContext, card: &CardRow) -> bool {
    cx.actor.id == card.card.agent || cx.for_whom.id == card.card.agent
}

/// The act's proved writer for Memory's moves; where the door gives none, an act that is not a person's own call
/// writes as an agent (the core's landing 11: never Human for an act no human made).
pub(crate) fn writer_of(cx: &ActContext, core: &dyn CoreCalls) -> WriteContext {
    let fallback = if cx.actor.kind != HolderKind::Person || cx.for_whom != cx.actor { WriterClass::Agent } else { WriterClass::Human };
    WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: fallback }), at: cx.at }
}

/// A row the act may walk: inside the call's place, or any row for the pack's own job, judged at the vault's level.
pub(crate) fn in_reach(cx: &ActContext, row: &Row) -> bool {
    cx.is_own_act_of(&crate::PACK) || row.place.is_inside(&cx.place)
}

/// The card of that reference AT the call's own place; with none there, the one at a place inside it (the guide,
/// part 3). A card at a place inside the call's place is another card: it is never taken while one stands at the
/// call's own place. One about the caller, or out of the call's reach, answers as one that is not there. With none
/// at the call's place, cards of one reference at SEVERAL places inside it are not picked between: the caller calls
/// at the card's own place (`CardSeen::place`).
fn card_at(cx: &ActContext, view: &dyn View, card: &CardRef) -> Result<(Row, CardRow), Refusal> {
    let mut found: Vec<(Row, CardRow)> = card_rows(cx, view, &cards_of(card)).into_iter().filter(|(_, stored)| stored.card == *card).collect();
    if let Some(own) = found.iter().position(|(row, _)| row.place == cx.place) {
        return Ok(found.swap_remove(own));
    }
    match found.len() {
        0 => Err(no_such_card()),
        1 => Ok(found.remove(0)),
        _ => Err(Refusal::new(words::CARD_AT_SEVERAL_PLACES, "this card stands at several places inside the call's place: call at its own place")),
    }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data encodes")
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(value), batch, ..Answer::default() })
}

fn no_such_card() -> Refusal {
    Refusal::new(words::NO_SUCH_CARD, "no card with that reference is shown at this place")
}

fn unencodable() -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, "the row does not encode in its stored form")
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the health pack has no entry {name}"))
}

/// An id handed in, as the stored bytes a key is made of.
pub(crate) fn id_part(id: Id) -> Vec<u8> {
    id.to_stored().to_vec()
}
