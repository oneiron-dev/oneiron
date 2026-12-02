//! The body: one entry per operation of `identity.provider`. It keeps no row: every answer is read from the
//! server in the act, and the make and the close are effects the core journals and sends after the commit.

use crate::declaration::declaration;
use crate::forms::{Described, PLATFORM_EMAIL, ProveRequest, Proved, ProvisionRequest, Provisioned, ReleaseRequest, Released, AddressShape, port};
use crate::wire::{self, Fault};
use crate::{entries, keys, server_port};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint, LookUpVerdict, Pin, PortAnswer, PortCall, RequestFrame};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct NativeMail {
    declaration: Declaration,
}

pub fn body() -> NativeMail {
    NativeMail { declaration: declaration() }
}

/// Why an entry stopped before it had an answer of the port's form: the Gate refused a request (G19 today), or
/// the server's answer said no.
enum Stop {
    Gate(Refusal),
    Wire(Fault),
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Stop {
        Stop::Wire(fault)
    }
}

/// The server named by the one key at the act's place; empty: no server, the pack offers no address.
fn server_of(cx: &ActContext) -> Option<String> {
    match cx.settings.get(&keys::SERVER) {
        Some(Value::Text(host)) if !host.trim().is_empty() => Some(host.trim().to_ascii_lowercase()),
        _ => None,
    }
}

fn not_offered(what: &str) -> Refusal {
    Refusal::new(port::NOT_OFFERED, format!("{what}: no mail server is named (the Owner sets `nativemail.server`)"))
}

fn request_of<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let unreadable = || Refusal::new(Name::new("identity.unreadable"), "the request does not read as the port's form");
    let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
    postcard::from_bytes(&args).map_err(|_| unreadable())
}

fn answer<T: Serialize>(output: &T) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("a port form is plain data"), ..Answer::default() }
}

/// The server, the session read and its interface's path, then reads by method: one act of one entry.
struct Session<'a> {
    core: &'a dyn CoreCalls,
    server: String,
    api: String,
}

impl<'a> Session<'a> {
    fn open(core: &'a dyn CoreCalls, server: String) -> Result<Session<'a>, Stop> {
        let session = read(core, &wire::session(&server))?;
        let api = wire::api_path(&server, &session)?;
        Ok(Session { core, server, api })
    }

    fn ask(&self, (method, arguments): (&str, serde_json::Value)) -> Result<serde_json::Value, Stop> {
        let far = read(self.core, &wire::call(&self.server, &self.api, method, arguments))?;
        Ok(wire::method_result(&far, method)?)
    }

    /// The domain is found and checked; its id.
    fn domain(&self, domain: &str) -> Result<String, Stop> {
        let id = wire::one_id(&self.ask(wire::domain_query(domain))?).map_err(|_| Fault::DomainUnfit)?.ok_or(Fault::DomainUnfit)?;
        wire::domain_fits(&self.ask(wire::domain_get(&id))?, domain)?;
        Ok(id)
    }

    /// The account of this name on the domain, read back and checked; none when the server holds none.
    fn account(&self, name: &str, domain_id: &str) -> Result<Option<String>, Stop> {
        let Some(id) = wire::one_id(&self.ask(wire::account_query(name, domain_id))?)? else { return Ok(None) };
        wire::account_fits(&self.ask(wire::account_get(&id))?, name, domain_id)?;
        Ok(Some(id))
    }

    /// An effect: journalled with the act, sent after its commit.
    fn effect(&self, operation: Name, (method, arguments): (&str, serde_json::Value)) -> Result<(), Stop> {
        let frame = wire::call(&self.server, &self.api, method, arguments);
        match self.core.call_port(&PortCall::new(server_port::PORT, operation), &frame.encode(), None) {
            PortAnswer::Journalled(_) => Ok(()),
            other => Err(Stop::Gate(other.journalled().err().unwrap_or_else(|| Refusal::new(port::NOT_OFFERED, "the server port did not journal the request")))),
        }
    }
}

fn read(core: &dyn CoreCalls, frame: &RequestFrame) -> Result<FarAnswer, Stop> {
    let bytes = core.call_port(&PortCall::new(server_port::PORT, server_port::READ), &frame.encode(), None).answered().map_err(Stop::Gate)?;
    FarAnswer::read(&bytes).ok_or(Stop::Wire(Fault::Unreadable))
}

/// The local part and the domain of a request's address on the platform this pack serves.
fn mailbox(platform: &Name, address: &str, identity: core_pack_api::base::fingerprint::Id) -> Result<(String, String), Fault> {
    if platform != &PLATFORM_EMAIL {
        return Err(Fault::AddressUnfit);
    }
    wire::mailbox_parts(address, identity)
}

/// FIX 4747 (the heart of the pack): the account is looked for first and made only when the server holds none,
/// and the make's answer is not waited on: its outcome is asked through `prove`, which reads the account back. A
/// lost answer therefore never makes a second mailbox.
fn provision(cx: &ActContext, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let server = server_of(cx).ok_or_else(|| not_offered("provision"))?;
    let asked: ProvisionRequest = request_of(input)?;
    if asked.shape != AddressShape::OwnAddress {
        return Err(Refusal::new(port::NOT_OFFERED, "the vault's own mail server gives a mailbox of the vault's own (`own_address`) only"));
    }
    let run = || -> Result<Provisioned, Stop> {
        let (name, domain) = mailbox(&asked.platform, &asked.address, asked.identity)?;
        let session = Session::open(core, server.clone())?;
        let domain_id = session.domain(&domain)?;
        if session.account(&name, &domain_id)?.is_some() {
            return Ok(Provisioned::Held { login: None });
        }
        session.effect(server_port::MAKE, wire::account_make(&name, &domain_id))?;
        Ok(Provisioned::Unknown)
    };
    finish(run(), |fault| Provisioned::Failed { reason: fault.word().into() })
}

fn prove(cx: &ActContext, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let server = server_of(cx).ok_or_else(|| not_offered("prove"))?;
    let asked: ProveRequest = request_of(input)?;
    let run = || -> Result<Proved, Stop> {
        let (name, domain) = mailbox(&asked.platform, &asked.address, asked.identity)?;
        let session = Session::open(core, server.clone())?;
        let domain_id = session.domain(&domain)?;
        // A query that finds no account is not documented by the server as proof that a make never landed: it
        // is answered as "cannot tell", never as "not held" (the guide, "AN UNKNOWN OUTCOME").
        Ok(match session.account(&name, &domain_id)? {
            Some(_) => Proved::Held { login: None },
            None => Proved::CannotTell,
        })
    };
    finish(run(), |_| Proved::CannotTell)
}

/// The account is closed (disabled, its mail kept); no request that deletes is built anywhere.
fn release(cx: &ActContext, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let server = server_of(cx).ok_or_else(|| not_offered("release"))?;
    let asked: ReleaseRequest = request_of(input)?;
    let run = || -> Result<Released, Stop> {
        let (name, domain) = mailbox(&asked.platform, &asked.address, asked.identity)?;
        let session = Session::open(core, server.clone())?;
        let domain_id = session.domain(&domain)?;
        let Some(account) = session.account(&name, &domain_id)? else { return Ok(Released::Failed { reason: Fault::AccountUnfit.word().into() }) };
        session.effect(server_port::CLOSE, wire::account_close(&account))?;
        Ok(Released::Leaving)
    };
    finish(run(), |fault| Released::Failed { reason: fault.word().into() })
}

/// A refusal of the Gate is the entry's refusal (its word stands); a fault of the server is the port's answer.
fn finish<T: Serialize>(run: Result<T, Stop>, failed: impl FnOnce(Fault) -> T) -> Result<Answer, Refusal> {
    match run {
        Ok(out) => Ok(answer(&out)),
        Err(Stop::Wire(fault)) => Ok(answer(&failed(fault))),
        Err(Stop::Gate(refusal)) => Err(refusal),
    }
}

impl CompiledBody for NativeMail {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if n == &entries::DESCRIBE => {
                let shapes = server_of(cx).map_or_else(Vec::new, |_| vec![AddressShape::OwnAddress]);
                Ok(answer(&Described { platform: PLATFORM_EMAIL, shapes, rotates: false, price_minor: None, currency: None }))
            }
            n if n == &entries::PROVISION => provision(cx, core, input),
            n if n == &entries::PROVE => prove(cx, core, input),
            n if n == &entries::RELEASE => release(cx, core, input),
            // What the server knows of an address is not read yet (NOTES.md, "not done").
            n if n == &entries::SIGNALS => Err(server_of(cx).map_or_else(|| not_offered("signals"), |_| Refusal::new(port::NOT_OFFERED, "signals: this provider does not read the server's delivery reports yet"))),
            other => Err(Refusal::new(Name::new("identity.no_such_entry"), format!("{other} is no entry of nativemail"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }

    /// The look-up of a make whose send ended unknown: the account read back by its name. One account: the make
    /// landed. Anything else cannot tell (an empty query is no proof the make did not land); never "not there".
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        let found = operation == &server_port::MAKE && wire::method_result(answer, "x:Account/query").ok().and_then(|r| wire::one_id(&r).ok().flatten()).is_some();
        if found { LookUpVerdict::Taken(answer.clone()) } else { LookUpVerdict::CannotTell }
    }
}
