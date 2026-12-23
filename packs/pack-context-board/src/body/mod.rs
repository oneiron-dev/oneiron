//! The body of the context board: one entry per verb. It reads through the view the Gate narrowed and answers
//! with a batch; it judges no permission and starts nothing.

mod assembly;
mod explain;
mod kept;
mod layout_rows;
pub(crate) mod legacy_shape;
mod pin_lines;
mod pins;
mod start;
mod view;

use crate::forms::{
    BuildCall, ExpandArgs, FoldArgs, FrameReadCall, FrameRef, LayoutCall, PinArgs, PinRef,
    RoomPinDropArgs, RoomPinPolicyReadArgs, RoomPinPolicySetArgs, RoomPinPutArgs, RoomPinReadArgs,
};
use crate::{declaration, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::ChildLayout;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub use assembly::count_tokens;

pub struct BoardBody(Declaration);

impl BoardBody {
    pub fn new() -> BoardBody {
        BoardBody(declaration())
    }
}

impl Default for BoardBody {
    fn default() -> BoardBody {
        BoardBody::new()
    }
}

/// What every entry is handed.
pub(crate) struct Call<'a> {
    pub decl: &'a Declaration,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
    /// The dispatch child the act is made in, as the Gate proved it, with the layout bound to it when it was opened.
    pub child: Option<ChildLayout>,
}

impl Call<'_> {
    /// The run of the dispatch child the act is made in; `None`: an act of a session that is no child.
    pub fn child_run(&self) -> Option<Id> {
        self.child.as_ref().map(|own| own.child)
    }
    pub fn kind(&self, name: &Name) -> &KindDecl {
        self.decl.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }
    /// A row of this pack's own tables, cut to the call's place: a row out of reach reads as one that is not there.
    pub fn own_row(&self, key: &RowKey) -> Option<Row> {
        self.view.get(key).filter(|row| row.place.is_inside(&self.cx.place))
    }
    /// The rows of one of this pack's own tables under a key prefix, cut to the call's place.
    pub fn own_rows(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.view.scan(table, prefix).into_iter().filter(|(_, row)| row.place.is_inside(&self.cx.place)).collect()
    }
    /// Who writes, as Memory's moves ask it. The class is told to no reader and decides nothing here.
    pub fn writer(&self) -> WriteContext {
        WriteContext { writer: Writer { id: self.cx.actor.id, class: WriterClass::Agent }, at: self.cx.at }
    }
}

pub(crate) fn unreadable(what: &str) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, format!("{what} does not read as its form"))
}

fn args<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| unreadable(what))
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() })
}

impl CompiledBody for BoardBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(words::NO_SUCH_ENTRY, format!("the context board has no verb {name}")))?;
        let bytes = read_input(verb, &cx.place, input)?.args;
        let child = core.child_layout()?;
        let call = Call { decl: &self.0, cx, view, core, child };
        if name == &verbs::FRAME_BUILD {
            assembly::build(&call, args::<BuildCall>(&bytes, "the build's arguments")?, true)
        } else if name == &verbs::FRAME_PEEK {
            assembly::build(&call, args::<BuildCall>(&bytes, "the peek's arguments")?, false)
        } else if name == &verbs::FRAME_READ {
            done(&kept::read(&call, args::<FrameReadCall>(&bytes, "the frame asked for")?)?, Batch::new())
        } else if name == &verbs::FRAME_FOLD {
            let (folded, batch) = kept::fold(&call, args::<FoldArgs>(&bytes, "the turns to fold")?)?;
            done(&folded, batch)
        } else if name == &verbs::FRAME_DROP {
            let (dropped, batch) = kept::drop(&call, args::<FrameRef>(&bytes, "the frame to drop")?)?;
            done(&dropped, batch)
        } else if name == &verbs::EXPAND {
            done(&kept::expand(&call, args::<ExpandArgs>(&bytes, "the line asked for")?)?, Batch::new())
        } else if name == &verbs::LAYOUT_SET {
            let (staged, batch) =
                layout_rows::stage(&call, args::<LayoutCall>(&bytes, "the layout's edits")?)?;
            done(&staged, batch)
        } else {
            pin_call(&call, name, &bytes)
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn pin_call(call: &Call<'_>, name: &Name, bytes: &[u8]) -> Result<Answer, Refusal> {
    if name == &verbs::PIN_PUT {
        let (pinned, batch) = pins::put(call, args::<PinArgs>(bytes, "the pin")?)?;
        done(&pinned, batch)
    } else if name == &verbs::PIN_DROP {
        let (pinned, batch) = pins::drop(call, args::<PinRef>(bytes, "the pin to drop")?);
        done(&pinned, batch)
    } else if name == &verbs::ROOM_PIN_PUT {
        let pin = args::<RoomPinPutArgs>(bytes, "the room pin")?;
        let (pinned, batch) = pins::put_room_pin(call, pin)?;
        done(&pinned, batch)
    } else if name == &verbs::ROOM_PIN_DROP {
        let args = args::<RoomPinDropArgs>(bytes, "the room pin to drop")?;
        let (dropped, batch) = pins::drop_room_pin(call, args)?;
        done(&dropped, batch)
    } else if name == &verbs::ROOM_PIN_READ {
        let asked = args::<RoomPinReadArgs>(bytes, "the room asked for")?;
        done(&pins::read_room(call, asked)?, Batch::new())
    } else if name == &verbs::ROOM_PIN_POLICY_SET {
        let args = args::<RoomPinPolicySetArgs>(bytes, "the room pin policy")?;
        let (policy, batch) = pins::set_policy(call, args)?;
        done(&policy, batch)
    } else if name == &verbs::ROOM_PIN_POLICY_READ {
        let asked = args::<RoomPinPolicyReadArgs>(bytes, "the room asked for")?;
        done(&pins::read_policy(call, asked)?, Batch::new())
    } else {
        Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            format!("unknown pin verb {name}"),
        ))
    }
}
