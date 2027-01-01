//! The body of the pack: the entries of the port, the outcome of what it sends, and its accounts. A read asks the
//! control app while it runs; a create, a command and an end are journalled with the act and leave after it.

mod account;
mod down;
mod exec;
mod look_up;
mod meter;
mod outcome;
mod quote;
mod up;

pub use account::account_id;

use self::account::Bound;
use crate::forms::{
    About, AccountBindingRow, AccountSeen, BindArgs, CreateRow, ExecRow, RequestRow, Reserved,
    Terms, UnbindArgs,
};
use crate::price::{self, GPUS, Size, Tariff};
use crate::wire::{self, BoxSeen, Made, Meter};
use crate::{PACK, declaration, guard, kinds, ports, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::secret::Destination;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint,
    LoginUse, LookUpVerdict, OutcomeTold, OutsideOutcome, Pin, PortCall, RequestFrame, RequestKey,
    read_input,
};
use forms_compute::kit::{idem, label, moment, money, whole};
use forms_compute::names::{PACK_COMPUTE, RENT, op, words as said};
use forms_compute::rent::*;
use forms_compute::seen::Blocked;
use forms_compute::*;
use serde::Serialize;

pub struct ProviderBody(Declaration);

/// The compiled body a host adds beside the declaration.
pub fn body() -> ProviderBody {
    ProviderBody(declaration())
}

/// What every entry works with.
struct Entry<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
}

impl CompiledBody for ProviderBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let no_verb = || Refusal::new(words::NO_SUCH_ENTRY, format!("{PACK} has no verb {name}"));
        let verb = self.0.verbs.iter().find(|v| &v.name == name);
        let verb = verb.ok_or_else(no_verb)?;
        if verb.fills.is_some() {
            guard::from_the_scheduler(core)?;
        }
        let args = read_input(verb, &cx.place, input)?.args;
        let entry = Entry { cx, view, core };
        match name {
            n if n == &verbs::QUOTE => entry.quote(ask(&args)?),
            n if n == &verbs::UP => entry.up(ask(&args)?),
            n if n == &verbs::DOWN => entry.down(ask(&args)?),
            n if n == &verbs::LOOK_UP => entry.look_up(ask(&args)?),
            n if n == &verbs::METER => entry.meter(ask(&args)?),
            n if n == &verbs::EXEC => entry.exec(ask(&args)?),
            n if n == &verbs::EXEC_READ => entry.exec_read(ask(&args)?),
            n if n == &verbs::OUTCOME => entry.outcome(&args),
            n if n == &verbs::ACCOUNT_BIND => entry.bind(&args),
            n if n == &verbs::ACCOUNT_UNBIND => entry.unbind(&args),
            n if n == &verbs::ACCOUNT_LIST => entry.accounts(),
            _ => Err(no_verb()),
        }
    }

    /// The control app is asked what it wrote down. A create it took made a box or was refused for good, and both are
    /// its answer to the create. What it does not know of proves nothing: the request may still be on its way.
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        let ended = |one: &BoxSeen| one.seen.phase == BoxPhase::Deleting;
        let none = Id::of(purposes::REQUEST, &[]);
        let taken = match (operation, wire::made(answer)) {
            (create, made) if create == &ports::CREATE => {
                matches!(made, Some(Made::Box(_) | Made::Refused(_)))
            }
            (end, made) if end == &ports::END => {
                matches!(made, Some(Made::Box(one)) if ended(&one))
            }
            _ => wire::exec_seen(answer, none, 0)
                .is_some_and(|seen| seen.state != ExecState::CannotTell),
        };
        match taken {
            true => LookUpVerdict::Taken(answer.clone()),
            false => LookUpVerdict::CannotTell,
        }
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn unreadable(what: &str) -> Refusal {
    let why = format!("{what} does not read as its form");
    Refusal::new(words::UNREADABLE, why)
}

/// The ask of an entry of the port: whole, and of this version.
fn ask<T: Versioned>(args: &[u8]) -> Result<T, Refusal> {
    read_whole(args).ok_or_else(|| unreadable("the ask"))
}

fn answer<T: Serialize>(value: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: encode(value),
        batch,
        ..Answer::default()
    })
}

/// An answer that changes nothing.
fn say<T: Serialize>(value: &T) -> Result<Answer, Refusal> {
    answer(value, Batch::new())
}

fn cannot_tell(word: Name) -> RentState {
    RentState::CannotTell { word }
}

fn refused(word: Name) -> RentState {
    RentState::Refused { word }
}

fn gone_at(at: Moment) -> RentState {
    let billed_ms = None;
    RentState::Gone { at, billed_ms }
}

/// The id of a request that left: its act and its number in it.
fn request_id(act: &Id, number: u32) -> Id {
    Id::of(purposes::REQUEST, &[act.as_bytes(), &number.to_be_bytes()])
}

impl Entry<'_> {
    /// One read under the account's token, at its own control app.
    fn read(&self, bound: &Bound, request: RequestFrame) -> Result<FarAnswer, Refusal> {
        let call = PortCall::new(ports::API, ports::GET);
        let request = bound.with_login(request).encode();
        let bytes = self.core.call_port(&call, &request, None).answered()?;
        let far = FarAnswer::read(&bytes).ok_or_else(|| unreadable("the control app's answer"))?;
        if matches!(far.status, 401 | 403) {
            let why = "the control app refused the token: bind the account again";
            return Err(Refusal::new(words::LOGIN_REFUSED, why));
        }
        Ok(far)
    }

    /// The row of a request about `subject` (a create's key, or the id of an end or a command), when it stands here.
    fn request(&self, subject: &Id) -> Option<(Row, RequestRow)> {
        let row = self.view.get(&RowKey::by_id(kinds::REQUEST, *subject))?;
        let ours = row.kind == kinds::REQUEST && row.place.is_inside(&self.cx.place);
        let form = row.read_in_form::<RequestRow>().ok()?;
        ours.then_some((row, form))
    }

    /// Every request row inside the call's place.
    fn requests(&self) -> impl Iterator<Item = (RowKey, Id, RequestRow)> + '_ {
        let rows = self.view.scan(&kinds::REQUEST, b"").into_iter();
        let here = rows.filter(|(_, row)| row.place.is_inside(&self.cx.place));
        here.filter_map(|(key, row)| {
            let form = row.read_in_form::<RequestRow>().ok()?;
            let table = kinds::REQUEST;
            Some((RowKey { table, key }, row.version(), form))
        })
    }

    /// Writes the row of a request over what was read of it.
    fn keep(&self, key: RowKey, was: Expected, row: &RequestRow) -> Result<Batch, Refusal> {
        let draft = Draft::in_form(key.clone(), kinds::REQUEST, self.cx.place, row);
        let draft = draft.map_err(|_| unreadable("the request's row"))?;
        Ok(Batch::new().expect(key, was).put(draft))
    }

    /// Journals one request and writes the row by which its outcome is told, in the same commit.
    fn send(
        &self,
        bound: &Bound,
        operation: Name,
        request: RequestFrame,
        subject: Id,
        about: About,
    ) -> Result<Batch, Refusal> {
        let call = PortCall::new(ports::API, operation);
        let request = bound.with_login(request).encode();
        let sent: RequestKey = self.core.call_port(&call, &request, None).journalled()?;
        let row = RequestRow {
            request: request_id(&sent.act, sent.number),
            about,
            asked_at: self.cx.at,
            told: None,
            stood: false,
            ended: false,
        };
        let was = self.request(&subject).map(|(row, _)| row.version());
        let was = was.map_or(Expected::Absent, Expected::Version);
        self.keep(RowKey::by_id(kinds::REQUEST, subject), was, &row)
    }
}
