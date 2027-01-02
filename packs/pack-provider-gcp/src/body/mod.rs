//! The body of the pack: the entries of the port, the outcome of what it sends, its accounts, and the job that takes the
//! cost messages. A read asks Google while it runs; whatever changes something there is journalled with the act and
//! leaves after it.

mod account;
mod collect;
mod down;
mod look_up;
mod meter;
mod outcome;
mod quote;
mod standing;
mod up;

pub use account::account_id;

use crate::forms::{About, RequestRow};
use crate::wire::{Listing, Read};
use crate::{PACK, guard, kinds, ports, purposes, verbs, wire, words};
use account::Kept;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint,
    LookUpVerdict, Pin, PortCall, RequestFrame, RequestKey, read_input,
};
use forms_compute::rent::{BoxPhase, RentState, ResourceKind, ResourceRef};
use forms_compute::{Versioned, encode, read_whole};
use serde::Serialize;

pub struct ProviderBody {
    pub(crate) declaration: Declaration,
}

/// What every entry works with.
struct Entry<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
}

impl CompiledBody for ProviderBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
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
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name);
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
            n if n == &verbs::OUTCOME => entry.outcome(&args),
            n if n == &verbs::COLLECT => entry.collect(),
            n if n == &verbs::ACCOUNT_CONNECT => entry.connect(&args),
            n if n == &verbs::ACCOUNT_LIST => entry.accounts(),
            _ => Err(no_verb()),
        }
    }

    /// The question after a create names its key and the vault's tag: a whole listing of exactly one proves it, and nothing
    /// else does. The question after an end shows the thing itself, which is going or gone.
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        let taken = || LookUpVerdict::Taken(answer.clone());
        if operation != &ports::END {
            let one = wire::the_one(answer).filter(|_| operation == &ports::CREATE);
            return one.map_or(LookUpVerdict::CannotTell, |_| taken());
        }
        let machine = wire::seen(answer, wire::machine).map(|one| one.seen.phase);
        match machine {
            _ if answer.status == 404 => taken(),
            Some(BoxPhase::Deleting) => taken(),
            // The same `requestId` a second time is the same request.
            Some(_) => LookUpVerdict::NotThere,
            None if wire::seen(answer, wire::disk).is_some() => LookUpVerdict::NotThere,
            None => LookUpVerdict::CannotTell,
        }
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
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

/// An answer that changes no row.
fn say<T: Serialize>(value: &T) -> Result<Answer, Refusal> {
    answer(value, Batch::new())
}

fn cannot(word: Name) -> RentState {
    RentState::CannotTell { word }
}

fn refused(word: Name) -> Result<Answer, Refusal> {
    say(&RentState::Refused { word })
}

/// The digest an answer of Google is kept by.
fn evidence(bytes: &[u8]) -> Id {
    Id::of(purposes::EVIDENCE, &[bytes])
}

/// The id of a request that left: its act and its number in it.
fn request_id(act: &Id, number: u32) -> Id {
    Id::of(purposes::REQUEST, &[act.as_bytes(), &number.to_be_bytes()])
}

impl Entry<'_> {
    /// One read outside.
    fn get(&self, request: RequestFrame) -> Result<FarAnswer, Refusal> {
        let call = PortCall::new(ports::API, ports::GET);
        let request = request.encode();
        let bytes = self.core.call_port(&call, &request, None).answered()?;
        let far = FarAnswer::read(&bytes).ok_or_else(|| unreadable("Google's answer"))?;
        if matches!(far.status, 401 | 403) {
            let why = "Google refused the login: connect the account again";
            return Err(Refusal::new(words::LOGIN_REFUSED, why));
        }
        Ok(far)
    }

    /// One page of what stands in the account's project, and the digest of Google's answer.
    fn listing<T>(
        &self,
        bound: &Kept,
        (what, read): (&str, Read<T>),
        filter: &str,
        page: &str,
    ) -> Result<(Listing<T>, Id), Refusal> {
        let ask = wire::all(&bound.row.project, what, filter, page);
        let far = self.get(bound.with_login(ask))?;
        let listed = wire::listing(&far, what, read).ok_or_else(|| unreadable(what))?;
        Ok((listed, evidence(&far.body)))
    }

    /// The row of a request about `subject` (a create's key, the id of an end, or what a pull is kept under).
    fn request(&self, subject: &Id) -> Option<(Row, RequestRow)> {
        let row = self.view.get(&RowKey::by_id(kinds::REQUEST, *subject))?;
        let ours = row.kind == kinds::REQUEST && row.place.is_inside(&self.cx.place);
        let form = row.read_in_form::<RequestRow>().ok()?;
        ours.then_some((row, form))
    }

    /// Whether the create of this key was paid under the effect the thing is said to come from.
    fn made_here(&self, held: &ResourceRef) -> bool {
        let row = self.request(&held.create_key);
        row.is_some_and(|(_, row)| look_up::effect_of(&row) == Some(&held.original_effect))
    }

    /// Journals one request and writes, in the same commit, the row that holds its last moment and by which it is told.
    fn send(
        &self,
        operation: Name,
        request: RequestFrame,
        subject: Id,
        (about, not_after): (About, Moment),
    ) -> Result<Batch, Refusal> {
        let call = PortCall::new(ports::API, operation);
        let request = request.encode();
        let sent: RequestKey = self.core.call_port(&call, &request, None).journalled()?;
        let row = RequestRow {
            request: request_id(&sent.act, sent.number),
            about,
            not_after,
            told: None,
        };
        let before = self.request(&subject).map(|(row, _)| row);
        let key = RowKey::by_id(kinds::REQUEST, subject);
        self.write(key, before.as_ref(), &row)
    }

    /// The row at this key, in the place of the act, over the one that stood before.
    fn write<T: Serialize>(
        &self,
        key: RowKey,
        before: Option<&Row>,
        form: &T,
    ) -> Result<Batch, Refusal> {
        let before = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let draft = Draft::in_form(key.clone(), key.table.clone(), self.cx.place, form);
        let draft = draft.map_err(|_| unreadable("a row"))?;
        Ok(Batch::new().expect(key, before).put(draft))
    }
}

/// One machine, as the scheduler knows it: its place at Google, its number, and the create that made it.
fn machine_ref(id: &str, number: &str, tag: &str, create_key: &Id, effect: &Id) -> ResourceRef {
    ResourceRef {
        kind: ResourceKind::Box,
        id: id.to_owned(),
        incarnation: number.to_owned(),
        owner_tag: tag.to_owned(),
        create_key: *create_key,
        original_effect: *effect,
    }
}
