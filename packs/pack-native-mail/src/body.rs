//! The body: one entry per operation of `identity.provider`. It keeps no row: every answer is read from the
//! server in the act, and the make is an effect the core journals and sends after the commit. No close is sent.

use crate::forms::{AddressShape, Described, MailboxReference, MakeRead, PLATFORM_EMAIL, ProveRequest, Proved, ProvisionRequest, Provisioned, port};
use crate::wire::{self, Fault};
use crate::{entries, keys, server_port};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint, OutcomeTold, OutsideOutcome, Pin, PortCall, RequestFrame, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct NativeMail {
    declaration: Declaration,
}

pub fn body() -> NativeMail {
    NativeMail { declaration: crate::declaration() }
}

/// Why an entry stopped before it had an answer of the port's form: a refusal (the Gate's, G19 today, or this pack's
/// `nativemail.other_mailbox`), or the server's answer said no.
enum Stop {
    Refused(Refusal),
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

/// The frame read by the contract's reader for the entry's own declaration; then the port's form of its args.
fn request_of<T: DeserializeOwned>(declared: &Declaration, entry: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
    let verb = declared.verbs.iter().find(|v| &v.name == entry).ok_or_else(|| Refusal::new(Name::new("identity.no_such_entry"), format!("{entry} is no entry of nativemail")))?;
    let args = read_input(verb, &cx.place, input)?.args;
    postcard::from_bytes(&args).map_err(|_| Refusal::new(Name::new("identity.unreadable"), "the request does not read as the port's form"))
}

/// The reference handed back at `prove` names the server of NOW, is this pack's form and within the old bound; an
/// empty one names nothing. Another server: refused before anything is sent (old `stalwart.rs`: a mailbox outside
/// the configured instance is refused).
fn reference_of(server: &str, bytes: &[u8]) -> Result<Option<MailboxReference>, Refusal> {
    if bytes.is_empty() {
        return Ok(None);
    }
    match postcard::from_bytes::<MailboxReference>(bytes) {
        Ok(kept) if kept.server == server && bytes.len() <= wire::REFERENCE_AT_MOST => Ok(Some(kept)),
        _ => Err(other_mailbox("the mailbox was provisioned on another server than `nativemail.server` names now, or its reference is not this pack's")),
    }
}

fn other_mailbox(why: &str) -> Refusal {
    Refusal::new(OTHER_MAILBOX, why)
}

/// The pack's word for a request that names a mailbox this server did not provision for it.
pub const OTHER_MAILBOX: Name = Name::new("nativemail.other_mailbox");
/// The pack's word for a `provision` of a local part that is not the one derived for the identity (`mail-<32 hex>`):
/// until the make's own answer can be read back (NMAIL-EFFECT-ANSWER, NMAIL-LOOKUP-BODY) such a mailbox could be made
/// and never proved, so none is made.
pub const NAME_NOT_DERIVED: Name = Name::new("nativemail.name_not_derived");

fn answer<T: Serialize>(output: &T) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("a port form is plain data"), ..Answer::default() }
}

/// The domain the Owner bound at the act's place (`nativemail.domain`); empty: none bound.
fn domain_of(cx: &ActContext) -> Option<String> {
    match cx.settings.get(&keys::DOMAIN) {
        Some(Value::Text(domain)) if !domain.trim().is_empty() => Some(domain.trim().trim_end_matches('.').to_ascii_lowercase()),
        _ => None,
    }
}

/// The server, the session read (its interface's path and the login's management account), then reads by method.
struct Session<'a> {
    core: &'a dyn CoreCalls,
    server: String,
    api: wire::Interface,
}

impl<'a> Session<'a> {
    fn open(core: &'a dyn CoreCalls, server: String) -> Result<Session<'a>, Stop> {
        let session = read(core, &wire::session(&server))?;
        let api = wire::interface(&server, &session)?;
        Ok(Session { core, server, api })
    }

    fn ask(&self, (method, arguments): (&str, serde_json::Value)) -> Result<serde_json::Value, Stop> {
        let far = read(self.core, &wire::call(&self.server, &self.api.path, method, arguments))?;
        Ok(wire::method_result(&far, method)?)
    }

    /// The asked domain's id, read from the server's whole list: the Owner's bound domain, or else its one eligible.
    fn domain(&self, domain: &str, configured: Option<&str>) -> Result<String, Stop> {
        let ids = wire::domain_ids(&self.ask(wire::domain_query(&self.api.account))?)?;
        Ok(wire::domain_fits(&self.ask(wire::domain_get(&self.api.account, &ids))?, &ids, domain, configured)?)
    }

    /// The account of this name on the domain, read back and checked; none when the server's whole page holds none.
    fn account(&self, name: &str, domain_id: &str) -> Result<Option<String>, Stop> {
        let Some(id) = wire::one_id(&self.ask(wire::account_query(&self.api.account, name, domain_id))?)? else { return Ok(None) };
        wire::account_fits(&self.ask(wire::account_get(&self.api.account, &id))?, &id, name, domain_id)?;
        Ok(Some(id))
    }

    /// An effect: journalled with the act, sent after its commit.
    fn effect(&self, operation: Name, (method, arguments): (&str, serde_json::Value)) -> Result<(), Stop> {
        let frame = wire::call(&self.server, &self.api.path, method, arguments);
        self.core.call_port(&PortCall::new(server_port::PORT, operation), &frame.encode(), None).journalled().map(|_| ()).map_err(Stop::Refused)
    }
}

fn read(core: &dyn CoreCalls, frame: &RequestFrame) -> Result<FarAnswer, Stop> {
    let bytes = core.call_port(&PortCall::new(server_port::PORT, server_port::READ), &frame.encode(), None).answered().map_err(Stop::Refused)?;
    FarAnswer::read(&bytes).ok_or(Stop::Wire(Fault::Unreadable))
}

/// The local part and the domain of a request's address on the platform this pack serves.
fn mailbox(platform: &Name, address: &str, identity: core_pack_api::base::fingerprint::Id) -> Result<(String, String), Fault> {
    if platform != &PLATFORM_EMAIL {
        return Err(Fault::AddressUnfit);
    }
    wire::mailbox_parts(address, identity)
}

/// The inherited no-blind-retry rule (FIX 4747 of the old send, here for the make): the account is looked for first
/// and made only when the server holds none; the make's answer is not waited on, its outcome is asked through
/// `prove` with the reference handed back with `Unknown` (the server, the account not yet read). Only the local part
/// this pack derives for the identity (`mail-<32 hex>`) is provisioned: another is refused before anything is read
/// or journalled (`nativemail.name_not_derived`); the old driver also made a named one (old `stalwart.rs` 272-299).
fn provision(declared: &Declaration, cx: &ActContext, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let server = server_of(cx).ok_or_else(|| not_offered("provision"))?;
    let asked: ProvisionRequest = request_of(declared, &entries::PROVISION, cx, input)?;
    let derived = wire::derived_local_part(asked.identity);
    if matches!(wire::mailbox_parts(&asked.address, asked.identity), Ok((name, _)) if name != derived) {
        return Err(Refusal::new(NAME_NOT_DERIVED, format!("only the mailbox derived for the identity ({derived}) is made: another name could be made and never proved")));
    }
    // NAMES-GAP[channel-identity]: old `shared_validate.rs` 84-118 (an agent-bound identity, the address its own row's)
    // stands at the offerer: `identity` refuses both before it calls `provision`. Here: the platform and the shape.
    if asked.shape != AddressShape::OwnAddress {
        return Err(Refusal::new(port::NOT_OFFERED, "the vault's own mail server gives a mailbox of the vault's own (`own_address`) only"));
    }
    let run = || -> Result<Provisioned, Stop> {
        let (name, domain) = mailbox(&asked.platform, &asked.address, asked.identity)?;
        let session = Session::open(core, server.clone())?;
        let domain_id = session.domain(&domain, domain_of(cx).as_deref())?;
        match session.account(&name, &domain_id)? {
            Some(account) => Ok(Provisioned::Held { login: None, reference: reference(&server, &account)? }),
            None => {
                // The binding is known before the make leaves: the server of now; the account is read by `prove`.
                let kept = reference(&server, "")?;
                session.effect(server_port::MAKE, wire::account_make(&session.api.account, asked.key, &name, &domain_id))?;
                Ok(Provisioned::Unknown { reference: kept })
            }
        }
    };
    finish(run(), |fault| Provisioned::Failed { reason: fault.word().into() })
}

/// The server and the server's id of the account, as bytes: at most 512 and no control character (old
/// `native_mail.rs` 305-309, the receipt; old `stalwart.rs` 87-90, a configured binding). An empty account: a make
/// whose outcome is not read yet.
pub(crate) fn reference(server: &str, account: &str) -> Result<Vec<u8>, Fault> {
    let bytes = postcard::to_allocvec(&MailboxReference { server: server.into(), account: account.into() }).expect("a reference is plain data");
    let plain = !server.chars().chain(account.chars()).any(char::is_control);
    if plain && bytes.len() <= wire::REFERENCE_AT_MOST { Ok(bytes) } else { Err(Fault::Unreadable) }
}

/// The account read back on the server of now. The reference must name that server (else refused before any read).
/// With an account in it: it must be that account. With the account empty (a make whose outcome was unknown): only
/// the derived mailbox of the identity is proved. With NO reference nothing binds the mailbox to a server: never
/// `Held`, and nothing is read.
fn prove(declared: &Declaration, cx: &ActContext, core: &dyn CoreCalls, input: &[u8]) -> Result<Answer, Refusal> {
    let server = server_of(cx).ok_or_else(|| not_offered("prove"))?;
    let asked: ProveRequest = request_of(declared, &entries::PROVE, cx, input)?;
    let Some(kept) = reference_of(&server, &asked.reference)? else { return Ok(answer(&Proved::CannotTell)) };
    let run = || -> Result<Proved, Stop> {
        let (name, domain) = mailbox(&asked.platform, &asked.address, asked.identity)?;
        let session = Session::open(core, server.clone())?;
        let domain_id = session.domain(&domain, domain_of(cx).as_deref())?;
        // A query that finds no account is not documented by the server as proof that a make never landed: it
        // is answered as "cannot tell", never as "not held" (the guide, "AN UNKNOWN OUTCOME").
        // A reference that names an account binds it: another account at the same address is refused, held nothing.
        // `Held` hands back the reference of the account checked, which the offerer keeps for every later `prove`.
        Ok(match session.account(&name, &domain_id)? {
            Some(account) if account == kept.account || (kept.account.is_empty() && name == wire::derived_local_part(asked.identity)) => {
                Proved::Held { login: None, reference: reference(&server, &account)? }
            }
            Some(_) => return Err(Stop::Refused(other_mailbox("the mailbox at this address is not the one that was made"))),
            None => Proved::CannotTell,
        })
    };
    finish(run(), |_| Proved::CannotTell)
}

/// The make's outcome, told by the core once: the far side's answer read (`created` or not). Nothing is kept and
/// nothing is called: `identity.signal.note` carries a delivery, a bounce, a complaint or a reply of a row, not "this
/// make made nothing" (NAMES-GAP[channel-identity] in the notes); the address stays unknown until `prove`.
// NAMES[channel-identity]: the offerer's published writes (`identity.signal.note`, `SignalArgs`) cannot carry it.
fn make_outcome(declared: &Declaration, cx: &ActContext, input: &[u8]) -> Result<Answer, Refusal> {
    let told: OutcomeTold = request_of(declared, &entries::MAKE_OUTCOME, cx, input)?;
    let read = match told.outcome {
        OutsideOutcome::Sent { answer: far } => FarAnswer::read(&far).map_or(MakeRead::NotCreated { reason: Fault::Unreadable.word().into() }, |far| wire::make_read(&far)),
        OutsideOutcome::Failed { .. } | OutsideOutcome::NotConfirmed => MakeRead::NoAnswer,
    };
    Ok(answer(&read))
}

/// No close that keeps the mailbox is known: the old driver sent none, and no property of the server's account is
/// shown to close it. `release` sends nothing and answers the port's word (sentence 4 is NOT PASSED).
fn release(cx: &ActContext) -> Result<Answer, Refusal> {
    server_of(cx).ok_or_else(|| not_offered("release"))?;
    Err(Refusal::new(port::NOT_OFFERED, "release: no close of a mailbox that keeps its mail is known for this server; the mailbox stays as it is"))
}

/// A refusal of the Gate is the entry's refusal (its word stands); a fault of the server is the port's answer.
fn finish<T: Serialize>(run: Result<T, Stop>, failed: impl FnOnce(Fault) -> T) -> Result<Answer, Refusal> {
    match run {
        Ok(out) => Ok(answer(&out)),
        Err(Stop::Wire(fault)) => Ok(answer(&failed(fault))),
        Err(Stop::Refused(refusal)) => Err(refusal),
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
            n if n == &entries::PROVISION => provision(&self.declaration, cx, core, input),
            n if n == &entries::PROVE => prove(&self.declaration, cx, core, input),
            n if n == &entries::RELEASE => release(cx),
            n if n == &entries::MAKE_OUTCOME => make_outcome(&self.declaration, cx, input),
            // What the server knows of an address is not read yet (NOTES.md, "not done").
            n if n == &entries::SIGNALS => Err(server_of(cx).map_or_else(|| not_offered("signals"), |_| Refusal::new(port::NOT_OFFERED, "signals: this provider does not read the server's delivery reports yet"))),
            other => Err(Refusal::new(Name::new("identity.no_such_entry"), format!("{other} is no entry of nativemail"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
