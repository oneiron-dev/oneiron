//! The compiled body. Every verb acts at the call's place: it writes there (the jobs, at the vault, at the place of
//! each row) and reads only rows inside it; a row out of reach answers as one that is not there. A write answers
//! ids, counts and states, never words. No verb here stops, slows, narrows or refuses another actor's act.

pub mod seal;

use crate::cards::{self, CardRow};
use crate::declaration::declaration;
use crate::forms::*;
use crate::{keys, kinds, others, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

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

    /// `health.review`: every sign is a join over the Gate's receipts and a run's record, which no pack can read yet
    /// (need G15). Off by its key, it answers nothing found. The job's own firing reads nothing and writes nothing
    /// until G15 lands (a refusal at every firing would be noise, not a finding); a call by hand is refused, naming
    /// the gap.
    fn review(&self, cx: &ActContext, _args: ReviewArgs) -> Result<Answer, Refusal> {
        let off = matches!(cx.settings.get(&keys::REVIEW_ON), Some(Value::Bool(false)));
        if off || cx.is_own_act_of(&crate::PACK) {
            return answer(&Reviewed::default(), Batch::new());
        }
        Err(Refusal::new(words::EVIDENCE_NOT_READABLE, "the review reads the Gate's receipts and a run's record, which the core does not give a pack yet (G15)"))
    }

    fn cards(&self, cx: &ActContext, view: &dyn View, args: CardsArgs) -> Result<Answer, Refusal> {
        let ceiling = self.int(cx, &keys::CARDS_READ_LIMIT).clamp(1, i64::from(u32::MAX)) as usize;
        let limit = if args.limit == 0 { ceiling } else { (args.limit as usize).min(ceiling) };
        let mut found: Vec<CardSeen> = card_rows(cx, view)
            .into_iter()
            .filter(|(_, c)| args.agent.is_none_or(|a| c.card.agent == a) && args.sign.is_none_or(|s| c.card.sign == s))
            .filter(|(_, c)| args.state.is_none_or(|s| c.state == s))
            .map(|(_, c)| cards::seen(&c))
            .collect();
        let cut = found.len() > limit;
        found.truncate(limit);
        answer(&Cards { cards: found, cut }, Batch::new())
    }

    fn card_get(&self, cx: &ActContext, view: &dyn View, card: CardRef) -> Result<Answer, Refusal> {
        let (_, row) = card_at(cx, view, &card)?;
        answer(&cards::seen(&row), Batch::new())
    }

    fn card_settle(&self, cx: &ActContext, view: &dyn View, args: SettleArgs) -> Result<Answer, Refusal> {
        let (row, mut card) = card_at(cx, view, &args.card)?;
        let state = match args.outcome {
            Outcome::Confirmed => CardState::Confirmed,
            Outcome::Dismissed => CardState::Dismissed,
            Outcome::Unresolved => CardState::Unresolved,
        };
        cards::settle(&mut card, state, cx.actor.id, cx.at);
        let key = card_key(&args.card);
        let draft = Draft::in_form(key.clone(), kinds::CARD, row.place, &card).map_err(|_| unencodable())?;
        let batch = Batch::new().expect(key, Expected::Version(row.version())).put(draft);
        answer(&Settled { card: args.card, state, evidence: card.evidence.len() as u32 }, batch)
    }

    /// Wakes the drafter the key names with the card as the cause; the card is unchanged.
    fn card_ask(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, card: CardRef) -> Result<Answer, Refusal> {
        card_at(cx, view, &card)?;
        let drafter = match cx.settings.get(&keys::CARD_DRAFTER) {
            Some(Value::Name(n)) => n.clone(),
            _ => crate::declaration::COACH,
        };
        // NAMES[agent-dispatch]: the wake's input as the brief of agent-dispatch gives it (the agent, the cause by kind
        // and key, no text); its published form replaces this when it lands.
        let wake = WakeArgs { agent: drafter, cause_kind: kinds::CARD, cause_key: card_key(&card).key };
        let input = ActInput { place: Some(cx.place.clone()), args: encode(&wake), ..ActInput::default() }.encode();
        match core.call_verb(&others::DISPATCH_WAKE, &input) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => answer(&CardAsked { card, woken: true }, Batch::new()),
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::Refused(inner) => Err(Refusal::new(words::NESTED_CALL_REFUSED, format!("dispatch.wake refused: {}", inner.word))),
        }
    }
}

/// NAMES[agent-dispatch]: the input of `dispatch.wake` as this pack spells it until the pack publishes its names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeArgs {
    pub agent: Name,
    pub cause_kind: Name,
    pub cause_key: Vec<u8>,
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
            n if n == &verbs::REVIEW => self.review(cx, self.args_or_default(n, cx, input)?),
            n if n == &verbs::CARDS => self.cards(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::CARD_GET => self.card_get(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::FINDINGS => self.findings(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::CARD_SETTLE => self.card_settle(cx, view, self.args(n, cx, input)?),
            n if n == &verbs::CARD_ASK => self.card_ask(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::SEAL_CONFESS => self.confess(cx, view, core, self.args(n, cx, input)?),
            n if n == &verbs::SEAL_DRAW => self.draw(cx, view, self.args_or_default(n, cx, input)?),
            n if n == &verbs::CHECK_COMPLETE => self.complete(cx, view, self.args(n, cx, input)?),
            _ => Err(no_such_entry(name)),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// The key of a card: `<agent>/card/<sign>/<task>`, under the agent so that it goes with the agent's erase.
pub fn card_key(card: &CardRef) -> RowKey {
    let mut key = card.agent.to_stored().to_vec();
    key.extend_from_slice(b"/card/");
    key.push(card.sign as u8);
    key.push(b'/');
    if let Some(task) = card.task {
        key.extend_from_slice(&task.to_stored());
    }
    RowKey::new(kinds::TABLE_CARD, key)
}

/// Every card inside the call's place, as the view gives them.
fn card_rows(cx: &ActContext, view: &dyn View) -> Vec<(Row, CardRow)> {
    view.scan(&kinds::TABLE_CARD, b"")
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::CARD && in_reach(cx, row))
        .filter_map(|(_, row)| Some((row.clone(), row.read_in_form::<CardRow>().ok()?)))
        .collect()
}

/// A row the act may walk: inside the call's place, or any row for the pack's own job, judged at the vault's level.
pub(crate) fn in_reach(cx: &ActContext, row: &Row) -> bool {
    cx.is_own_act_of(&crate::PACK) || row.place.is_inside(&cx.place)
}

fn card_at(cx: &ActContext, view: &dyn View, card: &CardRef) -> Result<(Row, CardRow), Refusal> {
    let row = view.get(&card_key(card)).filter(|row| row.kind == kinds::CARD && row.place.is_inside(&cx.place)).ok_or_else(no_such_card)?;
    let stored = row.read_in_form::<CardRow>().map_err(|_| no_such_card())?;
    Ok((row, stored))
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
