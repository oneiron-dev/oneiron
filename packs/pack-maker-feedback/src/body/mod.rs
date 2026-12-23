//! The compiled body of the maker-feedback pack: one module per group of verbs. A body does not write (it answers
//! a batch), judges no permission and starts nothing; every row it reads is cut to the call's place.

mod bundle;
mod filter;
mod intake;
mod interview;
mod maker;
mod neighbours;
mod send;

use crate::declaration::declaration;
use crate::{kinds, purposes, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, InputRead,
    OutcomeTold, Pin, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The compiled body. It holds its own declaration: its kinds and the defaults of its keys are read from the one
/// source the core carries the pack by.
#[derive(Clone, Debug)]
pub struct FeedbackBody {
    declaration: Declaration,
    pin: Pin,
}

impl FeedbackBody {
    pub fn new() -> FeedbackBody {
        let declaration = declaration();
        let pin = declaration.pin();
        FeedbackBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    /// The frame of an input, read as the verb's declaration says.
    fn frame(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<InputRead, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|v| &v.name == verb)
            .ok_or_else(|| no_such_entry(verb))?;
        read_input(decl, &cx.place, input)
    }

    /// The verb's own form: the arguments of the frame, read in exactly their bytes.
    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        decode(verb, &self.frame(verb, cx, input)?.args)
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|k| &k.name == name)
            .expect("the declaration this body is made from holds every kind of the pack")
    }

    /// A Setting in force: the value the Gate handed in, else the key's default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let declared = || {
            self.declaration
                .keys
                .iter()
                .find(|k| &k.name == key)
                .map(|k| k.default.clone())
        };
        cx.settings
            .get(key)
            .cloned()
            .or_else(declared)
            .expect("a key the body reads is a key the pack declares")
    }

    /// A switch: a value that is no Bool reads as off, the stricter side of every switch of the pack.
    fn switch(&self, cx: &ActContext, key: &Name) -> bool {
        matches!(self.setting(cx, key), Value::Bool(true))
    }

    /// A count that limits: none (`u32::MAX`) while nobody has set it; a value that is no count lets nothing through.
    fn cap(&self, cx: &ActContext, key: &Name) -> u32 {
        match self.setting(cx, key) {
            Value::Absent => u32::MAX,
            set => set
                .as_int()
                .map_or(0, |n| u32::try_from(n.max(0)).unwrap_or(u32::MAX)),
        }
    }
}

impl Default for FeedbackBody {
    fn default() -> FeedbackBody {
        FeedbackBody::new()
    }
}

impl CompiledBody for FeedbackBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        if name == &verbs::BUNDLE_DROP {
            let args: crate::forms::BundleRef = self.args(name, cx, input)?;
            let (row_key, row) = bundle::delivery_of_with_key(cx, view, args.bundle)?;
            let bound = vec![row_key];
            if row.kept_by == cx.actor.id {
                return Ok(PowerRequirement::ordinary_bound(bound));
            }
            return Ok(PowerRequirement::act_power_bound(bound));
        }
        if name == &verbs::RETRY {
            let args: crate::forms::RetryArgs = self.args(name, cx, input)?;
            if !args.outcome_unknown {
                return Ok(PowerRequirement::ordinary());
            }
            if pick.called_by_a_body() {
                return Err(Refusal::new(
                    words::RETRY_NOT_PROVED,
                    "a send whose outcome stayed unknown is sent again only by a direct call with retry authority",
                ));
            }
            return Ok(PowerRequirement::act_power());
        }
        Ok(PowerRequirement::ordinary())
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &verbs::ROUTE {
            bundle::route(view, core, self.args(name, cx, input)?)
        } else if name == &verbs::PREVIEW {
            bundle::preview(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::BUNDLE_READ {
            bundle::read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::BUNDLE_DROP {
            bundle::drop_bundle(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::SEND {
            let frame = self.frame(name, cx, input)?;
            send::send(
                self,
                cx,
                view,
                core,
                &frame.recipients,
                decode(name, &frame.args)?,
            )
        } else if name == &verbs::RETRY {
            let frame = self.frame(name, cx, input)?;
            send::retry(
                self,
                cx,
                view,
                core,
                &frame.recipients,
                decode(name, &frame.args)?,
            )
        } else if name == &verbs::SEND_SETTLE {
            send::settle(cx, view, self.args::<OutcomeTold>(name, cx, input)?)
        } else if name == &verbs::INTERVIEW_OPEN {
            interview::open(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::INTERVIEW_SUBMIT {
            interview::submit(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::INTERVIEW_READ {
            interview::read(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::INTERVIEW_CLOSE {
            interview::close(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::INTERVIEW_SETTLE {
            let frame = self.frame(name, cx, input)?;
            interview::settle(
                self,
                cx,
                view,
                core,
                &frame.recipients,
                decode(name, &frame.args)?,
            )
        } else if name == &verbs::MAKER_BIND {
            maker::bind(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::MAKER_UNBIND {
            maker::unbind(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::TAKE {
            intake::take(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::ARRIVED_LIST {
            intake::arrived_list(cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::SENT_LIST {
            intake::sent_list(cx, view, self.args(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(
        &self,
        hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// A maker's id: the hub its things come from (`hubs.origin` names the hub of a package). An Owner binds an
/// address to this id with `feedback.maker.bind`.
pub fn maker_of_hub(hub: Id) -> Id {
    Id::of(purposes::MAKER, &[&hub.to_stored()])
}

/// The key of a bundle's (a batch's) record: the row a caller that may be held names in `ActInput::binds`.
pub fn bundle_record_key(bundle: Id) -> RowKey {
    record_key(RecordId(bundle))
}

/// The rows a send of a bundle is made from, as its caller names them in `ActInput::binds`: the bundle's record
/// (the kept bytes) and the issue whose words they were made from (`feedback.bundle.read` answers the issue).
/// One yes covers the send only while both stand as the ask froze them.
pub fn rows_of_a_send(bundle: Id, issue: Id) -> Vec<RowKey> {
    vec![
        bundle_record_key(bundle),
        RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, issue),
    ]
}

/// The key of the state of a record's send: the record's own key, then `/delivery`, so the record's erase and
/// delete take it (the kind's `erased_with`).
pub fn delivery_key(record: &RowKey) -> RowKey {
    RowKey::new(
        kinds::TABLE_DELIVERY,
        [record.key.as_slice(), b"/delivery"].concat(),
    )
}

/// An id as a record's field holds it: the hex of its stored form.
fn id_text(id: Id) -> String {
    hex::encode(&id.to_stored())
}

fn id_of_text(text: &str) -> Option<Id> {
    hex::decode::<33>(text).and_then(|stored| Id::from_stored(&stored))
}

/// What Memory's write is told of the writer: the proved actor, with the class of the words written. A body may
/// say that what it writes is an agent's or the outside's (it claims no person); it never says "a human" for an
/// act the core does not prove a human's, so that class is read from the core.
fn write_context(cx: &ActContext, core: &dyn CoreCalls, class: WriterClass) -> WriteContext {
    let class = if class == WriterClass::Human {
        core.memory().writer().map_or(class, |proved| proved.class)
    } else {
        class
    };
    WriteContext {
        writer: Writer {
            id: cx.actor.id,
            class,
        },
        at: cx.at,
    }
}

fn decode<T: DeserializeOwned>(verb: &Name, args: &[u8]) -> Result<T, Refusal> {
    let unreadable = || {
        Refusal::new(
            words::INPUT_UNREADABLE,
            format!("the arguments of {verb} do not read as its input form"),
        )
    };
    let (read, rest) = postcard::take_from_bytes::<T>(args).map_err(|_| unreadable())?;
    if rest.is_empty() {
        Ok(read)
    } else {
        Err(unreadable())
    }
}

fn encode<T: Serialize>(output: &T) -> Vec<u8> {
    postcard::to_allocvec(output).expect("an output form encodes: every field is plain data")
}

fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: encode(output),
        batch,
        ..Answer::default()
    })
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(
        words::NO_SUCH_ENTRY,
        format!("the feedback pack has no verb, job or hook {name}"),
    )
}
