//! The compiled body: one entry per verb. Every row it reads is read through the view the Gate narrowed and cut to
//! the call's place; every row it writes is in the answer's batch.

mod idle;
pub(crate) mod ledger_rows;
mod owed_fold;
mod packet;
mod section;
pub(crate) mod window;

use crate::{declaration, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{KindDecl, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The pack's body.
pub struct FoldBody(Declaration);

impl FoldBody {
    pub fn new() -> FoldBody {
        FoldBody(declaration())
    }
}

impl Default for FoldBody {
    fn default() -> FoldBody {
        FoldBody::new()
    }
}

/// One call: the declaration, the context, the view and the core's calls.
pub(crate) struct Call<'a> {
    pub decl: &'a Declaration,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

impl Call<'_> {
    pub fn kind(&self, name: &Name) -> &KindDecl {
        self.decl.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    /// The writer the Gate proved for this act; an agent's when the core names none.
    pub fn writer(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Agent });
        WriteContext { writer, at: self.cx.at }
    }
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, format!("{what} does not read as its form"))
}

fn args<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

pub(crate) fn output<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data encodes")
}

impl CompiledBody for FoldBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("context folding has no verb {name}")))?;
        let call = Call { decl: &self.0, cx, view, core };
        if name == &verbs::IDLE_REBUILD {
            return idle::rebuild(&call);
        }
        if name == &verbs::IDLE_CHECK {
            return idle::check(&call, input);
        }
        if name == &verbs::WRITE {
            return owed_fold::write(&call, input);
        }
        let bytes = read_input(verb, &cx.place, input)?.args;
        match name.as_str() {
            "fold.window" => window::window(&call, args(&bytes, "the window's arguments")?),
            "fold.mark" => ledger_rows::mark(&call, args(&bytes, "the mark's arguments")?),
            "fold.unmark" => ledger_rows::unmark(&call, args(&bytes, "the unmark's arguments")?),
            "fold.stub.put" => ledger_rows::stub_put(&call, args(&bytes, "the stub's arguments")?),
            "fold.unfold" => ledger_rows::unfold(&call, args(&bytes, "the unfold's arguments")?),
            "fold.list" => ledger_rows::list(&call, args(&bytes, "the list's arguments")?),
            "fold.packet.put" => packet::packet_put(&call, args(&bytes, "the packet's arguments")?),
            "fold.idle.note" => idle::note(&call, args(&bytes, "the idle note's arguments")?),
            "fold.compact" => owed_fold::compact(&call, args(&bytes, "the ask's arguments")?),
            "fold.land" => owed_fold::land_fold(&call, args(&bytes, "the landing's order")?),
            "fold.describe" => ledger_rows::describe(&call, args(&bytes, "the description's arguments")?),
            "fold.section.fill" => section::fill(&call, args(&bytes, "the section's request")?),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is declared and not built in this version"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
