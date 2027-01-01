//! The body of the pack: the entries of the port, the outcome of what it sends, and its accounts. A read asks AWS while
//! it runs; whatever changes something there is journalled with the act and leaves after it.

mod account;
mod down;
mod look_up;
mod meter;
mod outcome;
mod quote;
mod standing;
mod up;

pub use account::account_id;

use crate::forms::{About, Made, RequestRow};
use crate::{PACK, guard, kinds, ports, purposes, verbs, wire, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint,
    LookUpVerdict, Pin, PortCall, RequestFrame, RequestKey, read_input,
};
use forms_compute::kit::moment;
use forms_compute::names::words as said;
use forms_compute::rent::{BoxPhase, RentState, ResourceKind, ResourceRef};
use forms_compute::{Versioned, encode, read_whole};
use serde::Serialize;

/// For so long EC2 shows an instance that ended.
const SHOWN_MS: u64 = 3_600_000;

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
            n if n == &verbs::ACCOUNT_CONNECT => entry.connect(&args),
            n if n == &verbs::ACCOUNT_LIST => entry.accounts(),
            _ => Err(no_verb()),
        }
    }

    /// The question after a change is a listing at the change's own host. After a create it names the key, the vault's tag and
    /// the account: a whole listing of exactly one proves it, and nothing else does. After an end it shows that the one thing
    /// is going or gone.
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        let taken = || LookUpVerdict::Taken(answer.clone());
        if operation != &ports::END {
            let one = wire::the_one(answer).filter(|_| operation == &ports::CREATE);
            return one.map_or(LookUpVerdict::CannotTell, |_| taken());
        }
        let instances = wire::instances_seen(answer).map(|listed| listed.items);
        let volumes = wire::volumes_seen(answer).map(|listed| listed.items);
        match (instances.as_deref(), volumes.as_deref()) {
            _ if wire::is_gone(answer) => taken(),
            (Some([one]), _) if one.seen.phase == BoxPhase::Deleting => taken(),
            (Some([_]), _) | (_, Some([_])) => LookUpVerdict::NotThere,
            _ => LookUpVerdict::CannotTell,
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

/// The digest an answer of AWS is kept by.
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
        let far = FarAnswer::read(&bytes).ok_or_else(|| unreadable("AWS's answer"))?;
        if matches!(far.status, 401 | 403) {
            let why = "AWS refused the login: connect the account again";
            return Err(Refusal::new(words::LOGIN_REFUSED, why));
        }
        Ok(far)
    }

    /// The row of a request about `subject` (a create's key, or the id of an end).
    fn request(&self, subject: &Id) -> Option<(Row, RequestRow)> {
        let row = self.view.get(&RowKey::by_id(kinds::REQUEST, *subject))?;
        let ours = row.kind == kinds::REQUEST && row.place.is_inside(&self.cx.place);
        let form = row.read_in_form::<RequestRow>().ok()?;
        ours.then_some((row, form))
    }

    /// The row of the create a thing is said to come from, when it is that create's: its account, its effect, and an
    /// instance's id where AWS named it.
    fn create_of(&self, held: &ResourceRef, tag: &str) -> Option<RequestRow> {
        let (_, row) = self.request(&held.create_key)?;
        let made = row.made.as_ref().filter(|_| held.kind == ResourceKind::Box);
        let known = made.is_none_or(|made| made.id == held.id);
        let same = held.owner_tag == tag && held.incarnation == held.id;
        (known && same && effect_of(&row) == Some(&held.original_effect)).then_some(row)
    }

    /// What it says of an instance that AWS says it has not. It may not show a new one yet, but one that ended it shows for
    /// about an hour: so within the first hour that is no end.
    fn not_found(&self, create: &RequestRow) -> RentState {
        let shown_until = |made: &Made| moment::after(made.at, SHOWN_MS);
        let young = create.made.as_ref().and_then(shown_until);
        let (at, billed_ms) = (self.cx.at, None);
        match young.is_some_and(|until| at < until) {
            true => cannot(said::IN_DOUBT),
            false => RentState::Gone { at, billed_ms },
        }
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
            made: None,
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

/// The effect a create was paid under.
fn effect_of(row: &RequestRow) -> Option<&Id> {
    match &row.about {
        About::Create(create) => Some(&create.effect),
        About::End(_) => None,
    }
}

/// An instance or a volume, as the scheduler knows it: its id at AWS, which no other one gets, and the create that made it.
fn box_ref(id: &str, tag: &str, create_key: &Id, effect: &Id) -> ResourceRef {
    ResourceRef {
        kind: ResourceKind::Box,
        id: id.to_owned(),
        incarnation: id.to_owned(),
        owner_tag: tag.to_owned(),
        create_key: *create_key,
        original_effect: *effect,
    }
}
