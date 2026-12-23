//! The body: the arrival, the answer, the review and the read of a call, and the entries that fill two ports. It
//! keeps one row per call and nothing else; the reach is read in one place (`crate::reach`).

use crate::call;
use crate::forms;
use crate::forms::identity::{AddressSeen, ReadAnswer, ReadArgs, StateSeen};
use crate::forms::platform::Described as PlatformDescribed;
use crate::forms::provider::{self, AddressShape, Described as ProviderDescribed, ProveRequest, Proved, ProvisionRequest};
use crate::forms::voice::{CallStart, PartIn, SessionPart, SessionStarted};
use crate::forms::{Answered, CallChanged, CallRef, CallRow, CallSeen, Calls, ReadArgs as CallsAsked, Report, ReviewArgs};
use crate::reach;
use crate::{call_id, call_key, declaration, entries, keys, kinds, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{Value, ValueInForce};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, Audience, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InnerCall, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The platform of a number's address and of the medium "call".
pub const PLATFORM: Name = Name::new("phone");

pub struct PhoneLine {
    declaration: Declaration,
}

pub fn body() -> PhoneLine {
    PhoneLine { declaration: declaration() }
}

fn answer<T: Serialize>(output: &T) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("a form of the pack is plain data"), ..Answer::default() }
}

fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

/// The frame read by the contract's reader for the verb's own declaration; then the form of its args, whole.
fn args_of<T: DeserializeOwned>(declared: &Declaration, verb: &Name, cx: &ActContext, input: &[u8], unreadable: Name) -> Result<T, Refusal> {
    let decl = declared.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| refuse(words::NO_SUCH_ENTRY, format!("{verb} is no entry of phone")))?;
    let args = read_input(decl, &cx.place, input)?.args;
    match postcard::take_from_bytes::<T>(&args) {
        Ok((value, rest)) if rest.is_empty() => Ok(value),
        _ => Err(refuse(unreadable, "the arguments do not read as the form, or bytes follow it")),
    }
}

fn setting_is_on(cx: &ActContext, key: &Name) -> bool {
    matches!(cx.settings.get(key), Some(Value::Bool(true)))
}

fn read_line_setting(core: &dyn CoreCalls, line: Id, key: Name) -> Option<ValueInForce> {
    let item = forms::setting::ItemKey { key, item: line };
    let frame = ActInput {
        args: postcard::to_allocvec(&item).expect("a setting item key is plain data"),
        ..ActInput::default()
    };
    let InnerCall::Done(bytes) = core.call_verb(&forms::setting::READ_ITEM, &frame.encode()) else {
        return None;
    };
    match postcard::take_from_bytes::<ValueInForce>(&bytes) {
        Ok((found, [])) if found.key == item.key => Some(found),
        _ => None,
    }
}

fn line_reach(core: &dyn CoreCalls, line: Id) -> Name {
    let found = read_line_setting(core, line, keys::REACH);
    reach::for_line(found.as_ref(), line)
}

/// The row of a call this act may see: of this pack's table, given by the view, inside the act's place. A row out of
/// reach is one that is not there.
fn call_row(view: &dyn View, cx: &ActContext, key: &RowKey) -> Result<Option<CallRow>, Refusal> {
    if key.table != kinds::CALL {
        return Ok(None);
    }
    match view.get(key) {
        Some(row) if row.kind == kinds::CALL && row.place.is_inside(&cx.place) => row.read_in_form::<CallRow>().map(Some).map_err(|_| refuse(words::UNREADABLE, "the call's row does not read as its stored form")),
        _ => Ok(None),
    }
}

/// The line: a live address of the vault's own on the platform `phone`, held by an agent (old `line_in_txn`: absent,
/// delegated, of another channel or not live is refused; which provider made the number is not asked, as the old
/// line did not ask which carrier gave it). Read through `identity.read`
/// (the chief's ruling JUDGE-N1: another pack's rows only through its read verb): `identity.read` for the bridge,
/// `identity.read.own` for the agent, who reads only the lines that speak for it.
fn line_of(core: &dyn CoreCalls, read: &Name, line: Id) -> Result<AddressSeen, Refusal> {
    let no_line = |why: &str| refuse(words::NO_SUCH_LINE, format!("the number is no live line of this pack's: {why}"));
    let address = address_of(core, read, line).map_err(|why| no_line(&why))?.ok_or_else(|| no_line("no address under this id at this place"))?;
    let live = matches!(address.state, StateSeen::Provisioned | StateSeen::Bound);
    if address.platform != PLATFORM || address.shape == AddressShape::Delegated || !live {
        return Err(no_line("not a live number of the vault's own"));
    }
    Ok(address)
}

/// The address under the line's id as `identity` answers it: `None` when identity holds none (erased); the reason
/// when it gives no answer (refused, held, not at hand).
fn address_of(core: &dyn CoreCalls, read: &Name, line: Id) -> Result<Option<AddressSeen>, String> {
    let args = postcard::to_allocvec(&ReadArgs::Address { identity: line }).expect("a form of identity is plain data");
    match core.call_verb(read, &ActInput { args, ..ActInput::default() }.encode()) {
        InnerCall::Done(bytes) => match postcard::from_bytes::<ReadAnswer>(&bytes) {
            Ok(ReadAnswer::Addresses(rows)) => Ok(rows.into_iter().find(|row| row.identity == line)),
            Ok(ReadAnswer::Signals(_) | ReadAnswer::Passport(_) | ReadAnswer::Route(_)) | Err(_) => {
                Err("identity's answer does not read".into())
            }
        },
        InnerCall::Refused(refusal) => Err(format!("{read} refused ({})", refusal.word)),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => Err(format!("{read} gave no answer at hand")),
    }
}

/// Whether the call's line still stands: `Some(false)` when `identity` answers that it holds no address under the
/// line's id (the Owner erased the number), `None` when it gives no answer. Old `drop_identity_in_txn` erased a
/// line's calls with its identity; the core does not carry that erase to this pack's rows (PHONE-N6), so what can be
/// kept is kept here: a call of a line that no longer stands reads as no call, and a review that meets it deletes it.
fn line_stands(core: &dyn CoreCalls, line: Id) -> Option<bool> {
    address_of(core, &crate::forms::identity::READ, line).ok().map(|seen| seen.is_some())
}

/// `phone.arrive`: one row per call of a line (the rules: `crate::call`). FAIL CLOSED (old `admitted_line_in_txn`):
/// a report is taken only from the line's OWN bridge, the provider that holds the line's number, acting as itself (its
/// own act: the Gate proved the actor); a holder of the verb, the Owner included, is no bridge. Every other report is
/// refused with one word and one text, the same as for a number that is no line: the refusal tells nothing of the
/// line. The door in for a bridge outside the vault is G24.
fn arrive(declared: &Declaration, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let report: Report = args_of(declared, &verbs::ARRIVE, cx, input, words::UNREADABLE)?;
    call::check(&report)?;
    let not_taken = || refuse(words::NO_SUCH_LINE, "no line of this pack's takes this report from this reporter");
    let line = line_of(core, &crate::forms::identity::READ, report.line).map_err(|_| not_taken())?;
    let bridge = line.provider.clone().filter(|bridge| cx.is_own_act_of(bridge)).ok_or_else(not_taken)?;
    let key = call_key(line.speaks_for, call_id(report.line, &report.call));
    let kept = call_row(view, cx, &key)?;
    let step = call::on_report(kept.as_ref(), &report, line.speaks_for, bridge, setting_is_on(cx, &keys::LINE_ON), cx.at)?;
    let mut out = answer(&CallChanged { call: key.clone(), state: step.row.state });
    if step.write {
        let draft = Draft::in_form(key.clone(), kinds::CALL, cx.place.clone(), &step.row).map_err(|_| refuse(words::UNREADABLE, "the call's row does not encode"))?;
        // A new call expects no row under its key (a row out of this act's reach is not written over).
        let expected = if kept.is_none() { Expected::Absent } else { Expected::Present };
        out.batch = Batch::new().expect(key, expected).put(draft);
    }
    Ok(out.ending_in(step.receipt))
}

/// The caller as the run's audience: a contact named by the line and the caller's number (or, withheld, by the call).
// NEED G87: the core does not make the caller a contact at the first call; this id is a contact Memory does not hold,
// to whom the Owner gave no scope, so a view narrowed to it gives nothing (the Gate's rule for a contact with no scope).
fn caller_audience(row: &CallRow, call: &RowKey) -> Audience {
    let by = row.caller.as_deref().map_or(call.key.as_slice(), str::as_bytes);
    Audience::Contact(Id::of(purposes::CALLER, &[row.line.as_bytes(), by]))
}

/// `phone.answer`: the line's agent answers a call that rings; `voice.session` starts with the caller as the audience
/// of the run (old `voice_host/boot/phone_call.rs` booted the call itself; here `voice` keeps the check before sound).
fn answer_call(declared: &Declaration, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let asked: CallRef = args_of(declared, &verbs::ANSWER, cx, input, words::UNREADABLE)?;
    let row = call_row(view, cx, &asked.call)?.ok_or_else(|| refuse(words::NO_SUCH_CALL, "no call under this key for this reader at this place"))?;
    // Old `answer.rs`: a call is answered only for the line's own agent.
    if cx.for_whom.id != row.agent {
        return Err(refuse(words::NO_SUCH_LINE, "the call is answered only for the line's own agent"));
    }
    // Old `answer_line_in_txn`: the line is read again before the answer. It is still a live number of the vault's
    // own (not released, not held back), still bound to the call's agent and still of the bridge the call rang from;
    // that agent is the act's proved `for_whom`, so it is in. Else refused, and no session starts.
    let line = line_of(core, &crate::forms::identity::READ_OWN, row.line)?;
    if line.speaks_for != row.agent || line.provider != row.bridge {
        return Err(refuse(words::NO_SUCH_LINE, "the line is no longer bound to this call's agent and bridge"));
    }
    // The reach in force at the answer is kept; the narrowing during the call is Scope's (G31).
    let line_reach = line_reach(core, row.line);
    let line_on = setting_is_on(cx, &keys::LINE_ON);
    let mut next = call::on_answer(&row, line_on, line_reach.clone(), cx.at)?;
    if line_reach == reach::CALLER_HISTORY {
        let picked = read_line_setting(core, row.line, keys::REACH_DOCUMENTS);
        next.picked_documents_at_answer = reach::picked_for_line(picked.as_ref(), row.line);
    }
    let start = CallStart { sample_rate: asked.sample_rate, channels: asked.channels, language: asked.language.clone(), thread: None, voice: None };
    let part = SessionPart { state: None, at_ms: 0, part: PartIn::Start(start) };
    // The chief's rule of landing 61: a call that may be held names in `binds` the row its request is made from (the
    // caller's audience comes from the call row); landing 70 reads it through this act's view (PHONE-N4, closed). The
    // request carries the caller's contact id and the bridge's sound form, nothing else of the row.
    let frame = ActInput { audience: vec![caller_audience(&row, &asked.call)], args: postcard::to_allocvec(&part).expect("a form of voice is plain data"), binds: vec![asked.call.clone()], ..ActInput::default() };
    let session = match core.call_verb(&crate::forms::voice::SESSION, &frame.encode()) {
        InnerCall::Done(bytes) => postcard::from_bytes::<SessionStarted>(&bytes).map_err(|_| refuse(words::SESSION_REFUSED, "voice.session's answer does not read as its form"))?.state,
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => return Err(refuse(words::SESSION_REFUSED, "the session started before and its state is not at hand: the call is answered again")),
        InnerCall::Refused(refusal) => return Err(refuse(words::SESSION_REFUSED, format!("voice.session refused ({}): {}", refusal.word, refusal.why))),
    };
    let draft = Draft::in_form(asked.call.clone(), kinds::CALL, cx.place.clone(), &next).map_err(|_| refuse(words::UNREADABLE, "the call's row does not encode"))?;
    let mut out = answer(&Answered { call: asked.call.clone(), state: next.state, session, announce_recording: setting_is_on(cx, &keys::RECORDING) });
    out.batch = Batch::new().expect(asked.call, Expected::Present).put(draft);
    Ok(out.ending_in(words::ANSWERED))
}

/// `phone.review`: mark a call reviewed, or not reviewed again. The same mark again writes nothing.
/// A call whose line no longer stands is deleted, not marked (`phone.dropped`; PHONE-N6).
fn review(declared: &Declaration, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let asked: ReviewArgs = args_of(declared, &verbs::REVIEW, cx, input, words::UNREADABLE)?;
    let row = call_row(view, cx, &asked.call)?.ok_or_else(|| refuse(words::NO_SUCH_CALL, "no call under this key for this reader at this place"))?;
    let mut out = answer(&asked);
    if line_stands(core, row.line) == Some(false) {
        out.batch = Batch::new().expect(asked.call.clone(), Expected::Present).delete(asked.call);
        return Ok(out.ending_in(words::DROPPED));
    }
    if row.reviewed != asked.reviewed {
        let draft = Draft::in_form(asked.call.clone(), kinds::CALL, cx.place.clone(), &CallRow { reviewed: asked.reviewed, ..row }).map_err(|_| refuse(words::UNREADABLE, "the call's row does not encode"))?;
        out.batch = Batch::new().expect(asked.call.clone(), Expected::Present).put(draft);
    }
    Ok(out.ending_in(words::REVIEWED))
}

/// `phone.read`: the calls inside the act's place, of one line or of all, every one or those not reviewed. A call of
/// a line that does not stand, or of which `identity` gives this reader no answer, is not listed (PHONE-N6).
fn read(declared: &Declaration, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    let asked: CallsAsked = args_of(declared, &verbs::READ, cx, input, words::UNREADABLE)?;
    let mut standing: Vec<(Id, bool)> = Vec::new();
    let mut stands = |line: Id| match standing.iter().find(|(seen, _)| *seen == line) {
        Some((_, stands)) => *stands,
        None => {
            let stands = line_stands(core, line) == Some(true);
            standing.push((line, stands));
            stands
        }
    };
    let calls = view
        .scan(&kinds::CALL, &[])
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::CALL && row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| Some((RowKey::new(kinds::CALL, key), row.read_in_form::<CallRow>().ok()?)))
        .filter(|(_, row)| asked.line.is_none_or(|line| row.line == line) && !(asked.not_reviewed_only && row.reviewed))
        .filter(|(_, row)| stands(row.line))
        .map(|(call, row)| CallSeen { call, line: row.line, caller: row.caller, state: row.state, why: row.why, reviewed: row.reviewed, rang_at: row.rang_at, changed_at: row.changed_at })
        .collect();
    Ok(answer(&Calls { calls }))
}

/// `channels.platform.describe`: the medium "call". It carries no word: a call out has no request this pack can shape
/// (the bridge's request for it is not documented) and costs money the core cannot hold yet (NOTES.md, "not done").
fn platform_describe() -> Answer {
    answer(&PlatformDescribed { platform: PLATFORM, pushes: true, words: Vec::new() })
}

/// `identity.provider.describe`: a number of the vault's own. NEED PHONE-N1: the form cannot say "priced, the amount
/// is the far side's", so it names no price; the make itself refuses (`provision`), so nothing leaves unheld.
fn provider_describe() -> Answer {
    answer(&ProviderDescribed { platform: PLATFORM, shapes: vec![AddressShape::OwnAddress], rotates: false, price_minor: None, currency: None })
}

/// `identity.provider.provision`: a number is rented, and the core cannot make the hold for the rent (G105, G73): the
/// make is refused before any request is shaped. Nothing is journalled, nothing leaves.
fn provision(declared: &Declaration, cx: &ActContext, input: &[u8]) -> Result<Answer, Refusal> {
    let _asked: ProvisionRequest = args_of(declared, &entries::PROVIDER_PROVISION, cx, input, provider::UNREADABLE)?;
    Err(refuse(words::RENT_HAS_NO_HOLD, "a number is rented each month and the core cannot hold the rent yet (G105, G73): no number is asked of the bridge"))
}

/// `identity.provider.prove`: this pack asked the bridge for no number under any key (its `provision` sends nothing),
/// so nothing is held under this one: `NotHeld` is proof here, and lets a reservation be given up.
fn prove(declared: &Declaration, cx: &ActContext, input: &[u8]) -> Result<Answer, Refusal> {
    let _asked: ProveRequest = args_of(declared, &entries::PROVIDER_PROVE, cx, input, provider::UNREADABLE)?;
    Ok(answer(&Proved::NotHeld))
}

impl CompiledBody for PhoneLine {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let d = &self.declaration;
        match name {
            n if n == &verbs::ARRIVE => arrive(d, cx, view, input, core),
            n if n == &verbs::ANSWER => answer_call(d, cx, view, input, core),
            n if n == &verbs::REVIEW => review(d, cx, view, input, core),
            n if n == &verbs::READ => read(d, cx, view, input, core),
            n if n == &entries::PLATFORM_DESCRIBE => Ok(platform_describe()),
            n if n == &entries::PROVIDER_DESCRIBE => Ok(provider_describe()),
            n if n == &entries::PROVIDER_PROVISION => provision(d, cx, input),
            n if n == &entries::PROVIDER_PROVE => prove(d, cx, input),
            n if n == &entries::PROVIDER_RELEASE || n == &entries::PROVIDER_SIGNALS => Err(refuse(provider::NOT_OFFERED, "this provider makes no number, so it releases none and reads no signal of one")),
            other => Err(refuse(words::NO_SUCH_ENTRY, format!("{other} is no entry of phone"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
