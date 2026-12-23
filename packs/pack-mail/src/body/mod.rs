//! The compiled body of the mail pack: every entry is called by the Gate with one context, a view of one moment
//! and the input's frame, and answers with output bytes and a `Batch`. A body does not write, judges no permission
//! and starts nothing.
//!
//! One module per group of verbs: [`account`] (connect, list, disconnect), [`fetch`] (the job, the landing of a
//! message, a search of the service), [`read`] (find, the reads of threads, the search across every mailbox, an
//! attachment on open), [`send`] (draft, send and the outcome of a send), [`import`] (a mail archive).

mod account;
mod fetch;
mod import;
mod read;
mod send;

use crate::declaration::declaration;
use crate::forms::AccountRow;
use crate::parse::{MboxBounds, ParseBounds, SendBounds};
use crate::{JOB_FETCH, keys, kinds, ports, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::secret::Destination;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{Writer, WriterClass, WriteContext};
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, FarAnswer, HookOutcome, HookPoint, InputRead, LoginUse, LookUpVerdict, Pin, PortCall, RequestFrame, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds its own declaration: its kinds and the defaults of its keys are read from the one
/// source the core carries the pack by.
#[derive(Clone, Debug)]
pub struct MailBody {
    declaration: Declaration,
    pin: Pin,
}

impl MailBody {
    pub fn new() -> MailBody {
        let declaration = declaration();
        let pin = declaration.pin();
        MailBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    /// The frame of an input, read as the verb's declaration says.
    fn frame(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<InputRead, Refusal> {
        let decl = self.declaration.verbs.iter().find(|v| &v.name == verb).ok_or_else(|| no_such_entry(verb))?;
        read_input(decl, &cx.place, input)
    }

    /// The verb's own form: the arguments of the frame.
    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        decode(verb, &self.frame(verb, cx, input)?.args)
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("the declaration this body is made from holds every kind of the pack")
    }

    /// A Setting in force: the value the Gate handed in, else the key's default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || self.declaration.keys.iter().find(|k| &k.name == key).map(|k| k.default.clone());
        cx.settings.get(key).cloned().or_else(declared).expect("a key the body reads is a key the pack declares")
    }

    /// A whole-number Setting; a value that is no number reads as the key's default.
    fn number(&self, cx: &ActContext, key: &Name) -> u64 {
        let declared = || self.declaration.keys.iter().find(|k| &k.name == key).and_then(|k| k.default.as_int());
        self.setting(cx, key).as_int().or_else(declared).and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
    }
}

/// The maps of the pack's keys, read entry by entry.
impl MailBody {
    /// An entry that holds a number of its own (a cost, the nesting depth): one that is missing or no number reads as
    /// `default`.
    pub(super) fn bound(&self, cx: &ActContext, key: &Name, entry: &str, default: usize) -> usize {
        self.setting(cx, key).as_map().and_then(|map| map.get(entry)).and_then(Value::as_int).and_then(|n| usize::try_from(n).ok()).unwrap_or(default)
    }

    /// An entry that caps a size or a count: one that is not named caps nothing, and one that is no count lets
    /// nothing through.
    fn cap(&self, cx: &ActContext, key: &Name, entry: &str) -> usize {
        self.setting(cx, key).as_map().map_or(0, |map| {
            map.get(entry).map_or(usize::MAX, |value| {
                value
                    .as_int()
                    .and_then(|n| usize::try_from(n).ok())
                    .unwrap_or(0)
            })
        })
    }

    fn parse_bounds(&self, cx: &ActContext) -> ParseBounds {
        let key = &keys::PARSE_BOUNDS;
        ParseBounds {
            depth: self.bound(cx, key, "depth", ParseBounds::DEFAULT.depth),
            parts: self.cap(cx, key, "parts"),
            fields: self.cap(cx, key, "fields"),
        }
    }

    fn send_bounds(&self, cx: &ActContext) -> SendBounds {
        let key = &keys::SEND_BOUNDS;
        SendBounds {
            subject: self.cap(cx, key, "subject"),
            body: self.cap(cx, key, "body"),
            references: self.cap(cx, key, "references"),
        }
    }

    fn import_bounds(&self, cx: &ActContext) -> MboxBounds {
        let key = &keys::IMPORT_BOUNDS;
        MboxBounds {
            message: self.cap(cx, key, "message"),
            line: self.cap(cx, key, "line"),
        }
    }
}

impl Default for MailBody {
    fn default() -> MailBody {
        MailBody::new()
    }
}

impl CompiledBody for MailBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &verbs::ACCOUNT_CONNECT {
            account::connect(self, cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::ACCOUNT_DISCONNECT {
            account::disconnect(self, cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::ACCOUNT_LIST {
            account::list(self, cx, view)
        } else if name == &JOB_FETCH {
            fetch::run(self, cx, view, core)
        } else if name == &verbs::MESSAGE_SEARCH {
            fetch::search(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::ATTACHMENT_READ {
            read::attachment(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::SEARCH_ORGANISATION {
            read::organisation(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::MESSAGE_FIND {
            read::find(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::THREAD_LIST {
            read::thread_list(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::THREAD_READ {
            read::thread_read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::DRAFT_PUT {
            send::draft_put(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::DRAFT_READ {
            send::draft_read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::DRAFT_PUT_PARTS {
            send::draft_put_parts(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::DRAFT_READ_PARTS {
            send::draft_read_parts(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::DRAFT_DISCARD {
            send::draft_discard(cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::MESSAGE_SEND {
            send::send(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::MESSAGE_OUTCOME {
            send::outcome(cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::ARCHIVE_IMPORT {
            import::run(self, cx, view, core, self.args(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }

    /// What the mail service's answer to the look-up of a send says. A match that names the message with a valid
    /// id is the send, taken, and the answer that names it stands as the send's. Everything else is "cannot tell":
    /// the Gate sends an unknown send again on "not there", and a search that finds no message is no proof that
    /// the service did not take it, so mail never answers "not there" and the Owner is asked instead. The send is
    /// the pack's one effect outside, so an answer for any other operation says nothing.
    fn read_look_up(&self, operation: &Name, answer: &FarAnswer) -> LookUpVerdict {
        match crate::wire::gmail::read_found_sent(answer).filter(|_| operation == &ports::SEND) {
            Some(_) => LookUpVerdict::Taken(answer.clone()),
            None => LookUpVerdict::CannotTell,
        }
    }
}

/// The id of an account: its service and its address in the pack's one form. The Owner binds the account's kept
/// login to this id before the account is connected, so a host can make it.
pub fn account_id(service: &Name, address: &str) -> Id {
    Id::of(purposes::ACCOUNT, &[service.as_str().as_bytes(), address.as_bytes()])
}

fn account_key(account: Id) -> RowKey {
    RowKey::by_id(kinds::TABLE_ACCOUNT, account)
}

fn outgoing_key(outgoing: Id) -> RowKey {
    RowKey::by_id(kinds::TABLE_OUTGOING, outgoing)
}

/// The account's row inside the call's place; an account out of reach is answered exactly as one that is not there.
fn account_row(cx: &ActContext, view: &dyn View, account: Id) -> Result<(Row, AccountRow), Refusal> {
    let row = view.get(&account_key(account)).filter(|row| row.kind == kinds::ACCOUNT && row.place.is_inside(&cx.place));
    row.and_then(|row| row.read::<AccountRow>().map(|read| (row, read))).ok_or_else(|| Refusal::new(words::NO_SUCH_ACCOUNT, "no mail account with that id is shown here"))
}

/// The request with the handle of the account's kept login named: the broker places the value, at this request's
/// own host and nowhere else.
fn with_login(mut request: RequestFrame, account: Id, row: &AccountRow) -> RequestFrame {
    request.login = Some(LoginUse { login: row.login, account, destination: Destination { host: request.host.clone(), subdomains: false } });
    request
}

/// One read outside through the pack's port: the far side's answer, whatever its status.
fn read_outside(core: &dyn CoreCalls, operation: Name, request: RequestFrame, account: Id, row: &AccountRow) -> Result<FarAnswer, Refusal> {
    let answer = core.call_port(&PortCall::new(ports::SERVICE, operation), &with_login(request, account, row).encode(), None).answered()?;
    FarAnswer::read(&answer).ok_or_else(|| Refusal::new(words::ANSWER_UNREADABLE, "the port's answer is not the contract's form of a far side's answer"))
}

/// What Memory's write is told of the writer: the proved actor, with the class of the words written.
fn write_context(cx: &ActContext, class: WriterClass) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class }, at: cx.at }
}

fn decode<T: DeserializeOwned>(verb: &Name, args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

fn done<T: Serialize>(output: &T, batch: core_pack_api::rows::store::Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(output), batch, ..Answer::default() })
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the mail pack has no verb, job or hook {name}"))
}
