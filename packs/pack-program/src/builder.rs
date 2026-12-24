//! The acts of a native builder, as calls of its own program: each is one act through the Gate as the builder, with its
//! own receipt, and is refused by itself. The program gives an act its words and nothing else. What the act comes to is
//! the host's to say: behind [`PORT`] stand the builder's assignment and the rules of its work, and [`NEXT`] answers,
//! from what the act's calls came to so far, the next call to make or the act's end. Each such call is made here as the
//! caller, at the place the host names and under the Grants the caller holds there: this pack holds none for it.

use crate::body::{ProgramBody, out};
use crate::forms::{RunArgs, names};
use crate::{EFFECT_ROWS, HOST, METHOD, PACK, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CoreCalls, Declaration, FarAnswer, FormWalker, InnerCall,
    PlaceFrom, PortCall, PortDecl, PortOperation, Reach, RequestFrame, Undo, VerbDecl,
};
use serde::{Deserialize, Serialize};

pub const CLAIM: Name = Name::new("program.builder.claim");
pub const PLAN: Name = Name::new("program.builder.plan");
pub const EDIT: Name = Name::new("program.builder.edit");
pub const CHECK: Name = Name::new("program.builder.check");
pub const HAND_IN: Name = Name::new("program.builder.hand_in");
pub const END: Name = Name::new("program.builder.end");
/// Read: where the caller's last act left its work, for the harness that ran the program.
pub const STOOD: Name = Name::new("program.builder.stood");
/// The inner half of an act: a call at the place the host named, and what outlives an act that is refused. An act alone
/// makes it.
pub const WITHIN: Name = Name::new("program.builder.within");

/// Where the work of a builder stands, by the builder and the place it acts at.
pub const STOOD_ROW: Name = Name::new("program.builder_stood");

/// The host's side of the acts: what an act does next (it is told, and changes nothing), and the run of an edit, which
/// is over before its act is.
pub const PORT: Name = Name::new("program.builder");
pub const NEXT: Name = Name::new("program.builder.next");
pub const RUN: Name = Name::new("program.builder.run");
pub const PATH: &str = "/program/builder";

const NOTHING: Name = names::NOTHING;
const WORDS: Name = Name::new("program.form.builder_words");
const CHANGE: Name = Name::new("program.form.builder_change");
const DONE: Name = Name::new("program.form.builder_done");
const HALF: Name = Name::new("program.form.builder_half");
const TOLD: Name = Name::new("program.form.builder_told");
const LEFT: Name = Name::new("program.form.builder_stood");

pub(crate) fn declare(d: &mut Declaration) {
    let write = |name, input, output| {
        VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_ROWS],
        )
    };
    for (name, input) in [
        (CLAIM, NOTHING),
        (PLAN, WORDS),
        (EDIT, CHANGE),
        (CHECK, NOTHING),
        (HAND_IN, WORDS),
        (END, WORDS),
    ] {
        let mut act = write(name.clone(), input, DONE).calling(PORT, NEXT);
        if name == EDIT {
            act = act.calling(PORT, RUN);
        }
        d.verbs.push(act);
        d.runs_caller_program.push(name);
    }
    d.verbs.push(VerbDecl::read(STOOD, NOTHING, LEFT));
    d.verbs.push(VerbDecl {
        place: PlaceFrom::Input,
        ..write(WITHIN, HALF, TOLD)
    });
    d.runs_caller_program.push(WITHIN);
    d.kinds
        .push(KindDecl::new(STOOD_ROW, STOOD_ROW, Shape::Table));
    let operation = |name, reach| PortOperation::new(name, reach, names::REQUEST, names::ANSWER);
    d.ports_offered.push(
        PortDecl::new(PORT, names::REQUEST, names::ANSWER)
            .with(operation(NEXT, Reach::ReadOutside))
            .with(operation(RUN, Reach::Inside).host_filled()),
    );
    d.requests.shapes.push(RequestShape {
        host: HOST.into(),
        method: METHOD.into(),
        path: PATH.into(),
        class: RequestClass::Read,
    });
}

pub(crate) fn walk<W: FormWalker>(w: &mut W) {
    w.form::<Words>(WORDS);
    w.form::<Change>(CHANGE);
    w.form::<Done>(DONE);
    w.form::<Half>(HALF);
    w.form::<Told>(TOLD);
    w.form::<Option<Stood>>(LEFT);
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    pub text: String,
}

/// `before` stands once in the one writable file, and `after` is what stands there instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub before: String,
    pub after: String,
}

/// One act, as its program asked it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Act {
    Claim,
    Plan(Words),
    Edit(Change),
    Check,
    HandIn(Words),
    End(Words),
}

/// What an act tells its program once it is done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Done {
    pub said: String,
    /// The commit the act made, checks or handed in.
    pub commit: Option<String>,
}

/// Where the acts of one program left the work: of which turn and which ask of it, and the rest in the host's own bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stood {
    pub turn: Id,
    pub ask: u32,
    pub work: Vec<u8>,
}

/// What one call of an act came to: its answer, or the word and the reason it was refused with.
pub type Told = Result<Vec<u8>, Refusal>;

/// What [`NEXT`] is asked. The builder is the act's proved actor, and stands first: it is what the host looks up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub builder: Id,
    pub act: Act,
    pub stood: Option<Stood>,
    /// What the act's calls came to so far, the first first.
    pub told: Vec<Told>,
}

/// What an act does next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Next {
    /// It calls this verb at this place, as the builder.
    Call {
        place: Place,
        verb: Name,
        args: Vec<u8>,
    },
    /// It runs this in the builder's worktree, as `program.run` would, and waits for the end of it.
    Run(RunArgs),
    /// It is over: where it left the work, and what its program is told or refused with.
    Over {
        stood: Stood,
        end: Result<Done, Refusal>,
    },
}

/// The inner half of an act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Half {
    Call { verb: Name, args: Vec<u8> },
    Keep(Stood),
}

/// One act of the caller's: what the host says to do, call by call, until it says that the act is over.
pub(crate) fn act(
    cx: &ActContext,
    view: &dyn View,
    act: Act,
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let mut asked = Asked {
        builder: cx.actor.person_id().ok_or_else(not_now)?,
        act,
        stood: stood(cx, view),
        told: Vec::new(),
    };
    loop {
        let told = match next(core, &asked)? {
            Next::Call { place, verb, args } => within(core, place, &Half::Call { verb, args }),
            Next::Run(run) => ran(cx, core, &run),
            Next::Over { stood, end } => {
                within(core, cx.place, &Half::Keep(stood))?;
                return Ok(Answer {
                    output: out(&end?),
                    ..Answer::default()
                });
            }
        };
        asked.told.push(told);
    }
}

/// [`STOOD`]: the row of the caller's own acts at this place.
pub(crate) fn left(cx: &ActContext, view: &dyn View) -> Answer {
    Answer {
        output: out(&stood(cx, view)),
        ..Answer::default()
    }
}

/// [`WITHIN`], which an act of this pack alone may call.
pub(crate) fn half(cx: &ActContext, half: Half, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
    if core.calling_pack() != Some(PACK) {
        return Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            "it is the inner half of a builder's act, and nobody else calls it",
        ));
    }
    let mut batch = Batch::new();
    let told: Told = match half {
        Half::Call { verb, args } => {
            let frame = ActInput {
                args,
                ..ActInput::default()
            };
            answered(core.call_as_caller(&verb, &frame.encode()))
        }
        Half::Keep(stood) => {
            batch = batch.put(Draft::of(row_of(cx), STOOD_ROW, cx.place, &stood));
            Ok(Vec::new())
        }
    };
    Ok(Answer {
        batch,
        output: out(&told),
        ..Answer::default()
    })
}

fn not_now() -> Refusal {
    Refusal::new(
        words::NO_BUILDER_TURN,
        "no program of an open turn of the caller's own as a builder runs here now",
    )
}

fn row_of(cx: &ActContext) -> RowKey {
    RowKey::new(STOOD_ROW, out(&(cx.actor.id, cx.place)))
}

fn stood(cx: &ActContext, view: &dyn View) -> Option<Stood> {
    view.get(&row_of(cx))?.read()
}

fn next(core: &dyn CoreCalls, asked: &Asked) -> Result<Next, Refusal> {
    let frame = RequestFrame {
        host: HOST.into(),
        method: METHOD.into(),
        path: PATH.into(),
        body: out(asked),
        ..RequestFrame::default()
    };
    core.call_port(&PortCall::new(PORT, NEXT), &frame.encode(), None)
        .answered()
        .ok()
        .and_then(|answer| FarAnswer::read(&answer))
        .filter(|far| far.status == 200)
        .and_then(|far| postcard::from_bytes(&far.body).ok())
        .ok_or_else(not_now)
}

/// The run of an edit, asked under the act's own id: the host's answer, as it answers `program.run`.
fn ran(cx: &ActContext, core: &dyn CoreCalls, run: &RunArgs) -> Told {
    let request = ProgramBody::request(cx, core, run)?;
    let request = serde_json::to_vec(&request).expect("plain data");
    core.call_port(&PortCall::new(PORT, RUN), &out(&(cx.act, request)), None)
        .answered()
}

/// The inner half of the act, at `place`: what the call it makes came to, or why it was not made.
fn within(core: &dyn CoreCalls, place: Place, half: &Half) -> Told {
    let frame = ActInput {
        place: Some(place),
        args: out(half),
        ..ActInput::default()
    };
    let told = answered(core.call_as_caller(&WITHIN, &frame.encode()))?;
    postcard::from_bytes::<Told>(&told)
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the inner act's answer"))?
}

pub(crate) fn answered(call: InnerCall) -> Told {
    match call {
        InnerCall::Done(answer) => Ok(answer),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::Held(_) => Err(Refusal::new(
            words::NOT_ANSWERED,
            "the call waits for the Owner's yes",
        )),
        InnerCall::DoneNotAtHand(_) => Err(Refusal::new(
            words::NOT_ANSWERED,
            "the call is done, and its answer is not at hand",
        )),
    }
}
