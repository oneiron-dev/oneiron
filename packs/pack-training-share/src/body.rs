//! The compiled body of the share pack. Every entry is called by the Gate with one context, a view of one moment
//! and the input's arguments, and answers with output bytes and a `Batch`. The power was judged before it runs; the
//! body cuts every row it reads by id to the call's place, and answers a row out of reach as one that is not there.

use crate::batch;
use crate::declaration::{declaration, defaults};
use crate::forms::{Assembled, BatchRef, BatchRow, BatchState, BatchStateSeen, CodeRow, DropArgs, Preview, RedactArgs, Status, WithdrawArgs};
use crate::{PACK, STATUS_LINE, keys, kinds, model, ports, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, OutcomeTold, OutsideOutcome, Pin, PortAnswer, PortCall, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds its own declaration, so the defaults of its keys are read from the one source the
/// core carries the pack by.
#[derive(Clone, Debug)]
pub struct ShareBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for ShareBody {
    fn default() -> ShareBody {
        ShareBody::new()
    }
}

impl ShareBody {
    pub fn new() -> ShareBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ShareBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    /// The verb's own form: the arguments of the core's frame, read as the verb's declaration says.
    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        let frame = read_input(decl, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its form")))
    }

    /// A Setting from the values in force the Gate handed in; a key not handed in reads as its default, a value of
    /// another type as the key's strictest.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key).expect("the body reads only keys it declares");
        match cx.settings.get(key) {
            Some(v) if std::mem::discriminant(v) == std::mem::discriminant(&decl.default) => v.clone(),
            Some(_) => decl.strictest.clone(),
            None => decl.default.clone(),
        }
    }

    fn on(&self, cx: &ActContext) -> bool {
        self.setting(cx, &keys::ON) == Value::Bool(true)
    }

    /// The moment the window of a batch ends and it sends itself.
    fn sends_at(&self, cx: &ActContext, row: &BatchRow) -> Moment {
        // A day count below zero is no window: it reads as the key's default, never as no window at all.
        let days = self.setting(cx, &keys::PREVIEW_DAYS).as_int().and_then(|d| u64::try_from(d).ok()).unwrap_or(defaults::PREVIEW_DAYS.unsigned_abs());
        Moment(row.assembled_at.0.saturating_add(days.saturating_mul(defaults::DAY_MS)))
    }

    /// `share.assemble`, the job's act. Off: nothing is assembled and a batch in preview is retired, its pieces
    /// purged. A batch in preview: not taken again. No filter there: nothing is assembled.
    fn assemble(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let waiting = batches_in_preview(view, cx);
        if !self.on(cx) {
            let mut out = Batch::new();
            for (key, mut row) in waiting {
                for piece in batch::end(&mut row, BatchState::Retired).map_err(|w| Refusal::new(w, "only a batch in preview is retired"))? {
                    out = out.delete(piece_key(piece));
                }
                out = out.put(put_batch(key, &row)?);
            }
            return Ok(Answer { batch: out, ..assembled(None, words::OFF) });
        }
        if let Some((key, _)) = waiting.first() {
            let id = Id::from_stored(&key.0.key).ok_or_else(|| Refusal::new(words::NO_SUCH_BATCH, "a batch row's key is not an id"))?;
            return Ok(assembled(Some(id), words::IN_PREVIEW));
        }
        // One batch a month: a batch of this month that stands in any state is not assembled again (the daily look
        // says no receipt word: nothing was assembled).
        let month = batch::month_of(cx.at);
        let this_month = batch::batch_id(&month);
        if read_batch(view, cx, &this_month).is_ok() {
            return Ok(answer(&Assembled { batch: Some(this_month), sources: 0, removals: 0, pieces: 0, word: words::ASSEMBLED }));
        }
        match filter_is_there(core) {
            Ok(true) => {}
            Ok(false) => return Ok(assembled(None, words::WITHHELD_NO_FILTER)),
            Err(held) => return Ok(held),
        }
        // NAMES[talk]: the rows of the pack `talk` (its conversations, turns and messages) are read here, judged by
        // `select::select` and filtered by `model.tag`. The pack is not built: its rows' stored forms are not
        // published, so nothing is read in their place.
        Err(Refusal::new(words::TALK_NOT_READ, "the conversations of the pack talk are not read yet: nothing is assembled"))
    }

    /// `share.preview`: the batch with every removal and its reason, cut to the call's place.
    fn preview(&self, cx: &ActContext, view: &dyn View, args: BatchRef) -> Result<Answer, Refusal> {
        let (_, row) = read_batch(view, cx, &args.batch)?;
        let sends_at = (row.state == BatchState::InPreview).then(|| self.sends_at(cx, &row));
        Ok(answer(&Preview { batch: args.batch, month: row.month, state: row.state, sources: row.sources, removals: row.removals, sends_at }))
    }

    /// `share.drop`, `share.redact`, `share.skip`: a change of a batch in preview. The held send and its window are
    /// unchanged; the send, when it goes, sends the batch as it then stands.
    fn change(&self, cx: &ActContext, view: &dyn View, id: &Id, apply: impl FnOnce(&mut BatchRow) -> Result<Vec<Vec<u8>>, Name>) -> Result<Answer, Refusal> {
        let (key, mut row) = read_batch(view, cx, id)?;
        let purged = apply(&mut row).map_err(|w| Refusal::new(w.clone(), format!("{w}: the batch is {:?}", row.state)))?;
        let mut out = Batch::new().put(put_batch(key, &row)?);
        for piece in purged {
            out = out.delete(piece_key(piece));
        }
        Ok(Answer { batch: out, ..answer(&BatchStateSeen { batch: *id, state: row.state, removals: row.removals.len() as u32 }) })
    }

    /// `share.send`: the batch as it then stands. Off: refused, naming `share.on`. Only from preview: a replay of a
    /// send that went makes no second send. The seal to the intake's published key is the core's and is not offered
    /// yet (need SHARE-SEAL): nothing leaves unsealed, and nothing is journalled.
    fn send(&self, cx: &ActContext, view: &dyn View, args: BatchRef) -> Result<Answer, Refusal> {
        if !self.on(cx) {
            return Err(Refusal::new(words::OFF, "the Setting share.on is off; turning it on lets the send through"));
        }
        let (_, row) = read_batch(view, cx, &args.batch)?;
        batch::may_go(&row).map_err(|w| Refusal::new(w, format!("a batch that is {:?} is not sent", row.state)))?;
        Err(Refusal::new(words::SEAL_NOT_OFFERED, "the core offers no seal to a key the intake published (SHARE-SEAL): nothing is sent"))
    }

    /// `share.send.settle`: the outcome of a send, told once by the core. "Sent" needs the intake's signed receipts,
    /// whose check is the core's (SHARE-SEAL): until then a success settles nothing and the batch stays going.
    fn settle(&self, cx: &ActContext, view: &dyn View, told: OutcomeTold) -> Result<Answer, Refusal> {
        let all = batches(view, cx);
        let failed = matches!(told.outcome, OutsideOutcome::Failed { .. });
        // A withdrawal's outcome: a failure leaves it pending; a success moves nothing, as only the intake's answer
        // with a CHECKED signature proves "removed" (SHARE-SEAL).
        if let Some((key, mut row)) = all.iter().find(|(_, r)| r.withdrawal.as_ref().is_some_and(|p| p.act == told.act)).cloned() {
            let changed = batch::withdrawal_told(&mut row, told.act, failed);
            return Ok(Answer { batch: if changed { Batch::new().put(put_batch(key, &row)?) } else { Batch::new() }, ..Answer::default() });
        }
        let Some((key, mut row)) = all.into_iter().find(|(_, r)| r.held_send == Some(told.act)) else {
            return Err(Refusal::new(words::NO_SUCH_BATCH, "no batch was sent under that act"));
        };
        // A success whose receipts nobody checked (SHARE-SEAL) is not "sent": the batch is uncertain, never sent again
        // blindly; a failure that did not happen goes back to preview.
        batch::settle(&mut row, None, failed).map_err(|w| Refusal::new(w, "only a going batch is settled"))?;
        let settled = Answer { batch: Batch::new().put(put_batch(key, &row)?), ..Answer::default() };
        Ok(if row.state == BatchState::Uncertain { settled.ending_in(words::UNCERTAIN) } else { settled })
    }

    /// `share.withdraw`: before the send it only purges (the batch is skipped). After it, it names the batch's pieces
    /// to the intake by their codes alone, through the declared request: ONE pending withdrawal keyed to those codes,
    /// which a second call joins and a failure leaves pending; "withdrawn" only on the intake's checked "removed"
    /// (SHARE-SEAL). A code is a keyed digest of the vault (G5): until the core makes one, no batch has a code.
    fn withdraw(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: WithdrawArgs) -> Result<Answer, Refusal> {
        let (key, mut row) = read_batch(view, cx, &args.batch)?;
        if row.state == BatchState::InPreview {
            return self.change(cx, view, &args.batch, |row| batch::end(row, BatchState::Skipped));
        }
        let seen = |row: &BatchRow| answer(&BatchStateSeen { batch: args.batch, state: row.state, removals: row.removals.len() as u32 });
        if !args.sources.is_empty() {
            return Err(Refusal::new(words::NOT_IN_BATCH, "a withdrawal by source after the send needs the pieces' sources, which wait for the pack talk"));
        }
        let mut codes: Vec<String> = view
            .scan(&kinds::CODE, &[])
            .into_iter()
            .filter(|(_, r)| r.kind == kinds::CODE && r.place.is_inside(&cx.place))
            .filter_map(|(_, r)| r.read_in_form::<CodeRow>().ok())
            .filter(|c| c.batch == args.batch)
            .map(|c| c.code)
            .collect();
        codes.sort();
        codes.dedup();
        let state = row.state;
        let Some(codes) = batch::withdrawal_to_ask(&row, &codes).map_err(|w| Refusal::new(w, format!("a batch that is {state:?} is not withdrawn")))? else {
            return Ok(seen(&row));
        };
        if codes.is_empty() {
            return Err(Refusal::new(words::NOT_IN_BATCH, "no code names a piece of this batch (the codes wait for the core's keyed digest, G5)"));
        }
        if !crate::wire::codes_are_valid(&codes) {
            return Err(Refusal::new(words::CODE_INVALID, "a code of this batch is not 64 lower-case hex characters: the intake would refuse the request"));
        }
        let frame = crate::wire::withdrawals_request(&cx.act, &codes);
        match core.call_port(&PortCall::new(ports::INTAKE, ports::SEND), &frame.encode(), None) {
            PortAnswer::Journalled(_) | PortAnswer::DoneNotAtHand(_) => {}
            PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
            PortAnswer::Refused(refusal) => return Err(refusal),
            PortAnswer::Answered(_) => return Err(Refusal::new(words::ANSWER_UNREADABLE, "an effect outside was answered inside the act")),
        }
        batch::withdrawal_asked(&mut row, codes, cx.act);
        Ok(Answer { batch: Batch::new().put(put_batch(key, &row)?), ..seen(&row) })
    }

    /// `share.status`: any person in the vault sees that training is on and what it means; no batch, no removal.
    fn status(&self, cx: &ActContext) -> Result<Answer, Refusal> {
        let on = self.on(cx);
        let member_may_leave = self.setting(cx, &keys::MEMBER_MAY_LEAVE) == Value::Bool(true);
        Ok(answer(&Status { on, line: on.then(|| STATUS_LINE.to_string()), member_may_leave }))
    }
}

impl CompiledBody for ShareBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let n = name;
        if *n == verbs::ASSEMBLE {
            self.assemble(cx, view, core)
        } else if *n == verbs::PREVIEW {
            self.preview(cx, view, self.args(n, cx, input)?)
        } else if *n == verbs::DROP {
            let a: DropArgs = self.args(n, cx, input)?;
            self.change(cx, view, &a.batch, |row| batch::take_out(row, &a.source, a.message.as_deref()))
        } else if *n == verbs::REDACT {
            let a: RedactArgs = self.args(n, cx, input)?;
            self.change(cx, view, &a.batch, |row| batch::redact(row, &a.source, &a.message, a.span))
        } else if *n == verbs::SKIP {
            let a: BatchRef = self.args(n, cx, input)?;
            Ok(self.change(cx, view, &a.batch, |row| batch::end(row, BatchState::Skipped))?.ending_in(words::SKIPPED))
        } else if *n == verbs::SEND {
            self.send(cx, view, self.args(n, cx, input)?)
        } else if *n == verbs::SEND_SETTLE {
            self.settle(cx, view, self.args(n, cx, input)?)
        } else if *n == verbs::WITHDRAW {
            self.withdraw(cx, view, core, self.args(n, cx, input)?)
        } else if *n == verbs::STATUS {
            self.status(cx)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the pack declares no hook; asked {hook}")))
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is no entry of the pack {PACK}"))
}

fn answer<T: Serialize>(output: &T) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("a form of the pack encodes"), ..Answer::default() }
}

fn batch_key(id: &Id) -> RowKey {
    RowKey::by_id(kinds::BATCH, *id)
}

/// The stored key of a staged piece: a record of Memory's (`share.piece` is a kind of Memory's record table).
fn piece_key(key: Vec<u8>) -> RowKey {
    RowKey::new(TABLE_RECORD, key)
}

/// What one tick of the job did. A word of the pack's receipt words is the word the job's receipt ends in.
fn assembled(batch: Option<Id>, word: Name) -> Answer {
    let out = answer(&Assembled { batch, sources: 0, removals: 0, pieces: 0, word: word.clone() });
    if words::RECEIPT_WORDS.contains(&word) { out.ending_in(word) } else { out }
}

/// A batch row put again where it stands: at the place its first write gave it, never moved to the call's place.
fn put_batch(key: Placed, row: &BatchRow) -> Result<Draft, Refusal> {
    Draft::in_form(key.0, kinds::BATCH, key.1, row).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "a batch row encodes"))
}

/// A batch row's key and the place it stands at.
type Placed = (RowKey, Place);

/// Every batch the view gives inside the call's place, in key order.
fn batches(view: &dyn View, cx: &ActContext) -> Vec<(Placed, BatchRow)> {
    view.scan(&kinds::BATCH, &[])
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::BATCH && row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| row.read_in_form::<BatchRow>().ok().map(|b| ((RowKey::new(kinds::BATCH, key), row.place), b)))
        .collect()
}

fn batches_in_preview(view: &dyn View, cx: &ActContext) -> Vec<(Placed, BatchRow)> {
    batches(view, cx).into_iter().filter(|(_, row)| row.state == BatchState::InPreview).collect()
}

/// One batch by its id; a row outside the call's place reads as one that is not there.
fn read_batch(view: &dyn View, cx: &ActContext, id: &Id) -> Result<(Placed, BatchRow), Refusal> {
    let key = batch_key(id);
    let no_such = || Refusal::new(words::NO_SUCH_BATCH, "no batch with that id is shown at this place");
    let row = view.get(&key).filter(|row| row.kind == kinds::BATCH && row.place.is_inside(&cx.place)).ok_or_else(no_such)?;
    let batch = row.read_in_form::<BatchRow>().map_err(|_| no_such())?;
    Ok(((key, row.place), batch))
}

/// Whether a model that can serve the tag slot is there: `model.offers` for the purpose `tag` and the kind `Tag`,
/// with at least one offer able to serve that runs on the owner's own machines (`OnDevice` or `OwnServer`) and is
/// not paid per use. The pack `model` not installed, a refusal, an answer that does not read as far as the list of
/// able offers, or no such offer: no filter. A held call makes the act wait on it.
// NAMES[model-routing]: `OffersAsked { bind: Bind, kind: CallKind }`, `Bind::Purpose` = 1, `CallKind::Tag` = 3; the answer
// `OffersShown { role: String, able: Vec<OfferAble>, unable: Vec<PassedOver> }` is read up to its list `able` (the
// list `unable` is not decoded, so an offer this build cannot read hides no other).
pub(crate) fn filter_is_there(core: &dyn CoreCalls) -> Result<bool, Answer> {
    #[derive(Serialize)]
    enum Bind {
        #[allow(dead_code)]
        Role(String),
        Purpose(String),
    }
    #[derive(Serialize)]
    struct OffersAsked {
        bind: Bind,
        kind: u8,
    }
    #[derive(serde::Deserialize, PartialEq)]
    enum Locality {
        OnDevice,
        OwnServer,
        ThirdParty,
    }
    #[derive(serde::Deserialize, PartialEq)]
    enum PaidBy {
        Use,
        Plan,
        Free,
    }
    #[derive(serde::Deserialize)]
    #[allow(dead_code)]
    struct OfferAble {
        offer: String,
        model: String,
        provider: String,
        locality: Locality,
        paid: PaidBy,
    }
    const TAG: u8 = 3;
    let asked = OffersAsked { bind: Bind::Purpose(defaults::FILTER_PURPOSE.into()), kind: TAG };
    let args = postcard::to_allocvec(&asked).expect("plain data");
    match core.call_verb(&model::OFFERS, &ActInput { args, ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => {
            let able = postcard::take_from_bytes::<String>(&bytes).and_then(|(_, rest)| postcard::take_from_bytes::<Vec<OfferAble>>(rest)).map(|(able, _)| able);
            Ok(able.is_ok_and(|able| able.iter().any(|o| o.locality != Locality::ThirdParty && o.paid != PaidBy::Use)))
        }
        InnerCall::Held(held) => Err(Answer::waiting_on(held)),
        InnerCall::Refused(_) | InnerCall::DoneNotAtHand(_) => Ok(false),
    }
}
