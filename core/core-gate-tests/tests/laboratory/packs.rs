//! Packs of a test: a declaration from names, and a body that is one closure.

use super::{Lab, Pack, decode, encode};
use core_base::register::{Name, Refusal};
use core_checkin::classes::REVERSIBLE_WORK;
use core_decls::grant::powers;
use core_decls::schedule::JobDecl;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookAt, HookDecl, HookOutcome, HookPoint, InnerCall, OutcomeKind, Pin, Undo, VerbDecl,
    VerbPattern, VerbSelector, Version,
};
use core_rows::memory::{
    NewEntity, NewRecord, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_rows::scope::level;
use core_rows::store::{Batch, DocumentForm, Draft, KindDecl, RowKey, Shape, View};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::Arc;

pub(crate) fn task_pack() -> Pack {
    Pack(pack_tasks::declaration(), Arc::new(pack_tasks::body()))
}

/// One run of a verb or a job of a test's pack, as its body is handed it.
pub struct Run<'a> {
    pub verb: &'a Name,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub input: &'a [u8],
    pub core: &'a dyn CoreCalls,
}

pub(crate) fn human_writer(cx: &ActContext) -> WriteContext {
    WriteContext {
        writer: Writer {
            id: cx.actor.id,
            class: WriterClass::Human,
        },
        at: cx.at,
    }
}

pub(crate) fn text_kind(name: Name) -> KindDecl {
    let shape = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    let mut kind = KindDecl::new(name, TABLE_ENTITY, shape);
    kind.indexed.words = true;
    kind
}

impl Run<'_> {
    /// A synchronous nested call. Tests of held or replayed calls match the full InnerCall.
    #[track_caller]
    pub fn nested(&self, verb: &Name, frame: &[u8]) -> Result<Vec<u8>, Refusal> {
        match self.core.call_verb(verb, frame) {
            InnerCall::Done(output) => Ok(output),
            InnerCall::Refused(refusal) => Err(refusal),
            other => panic!("{verb} did not return its result: {other:?}"),
        }
    }

    pub fn relay(&self, verb: &Name, frame: &[u8]) -> Result<Answer, Refusal> {
        let output = self.nested(verb, frame)?;
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    pub fn entity(&self, origin: Vec<u8>, label: &str, document: Option<String>) -> NewEntity {
        NewEntity {
            place: self.cx.place,
            origin,
            label: label.into(),
            document,
            source: Source::UserStated,
            level: level::PRIVATE,
            fields: Default::default(),
            written_from: Vec::new(),
        }
    }

    pub fn record(&self, origin: Vec<u8>, text: String) -> NewRecord {
        NewRecord {
            place: self.cx.place,
            origin,
            text,
            source: Source::UserStated,
            level: level::PRIVATE,
            fields: Default::default(),
            written_from: Vec::new(),
            occurred: None,
        }
    }

    pub fn args<T: DeserializeOwned>(&self) -> T {
        decode(&decode::<ActInput>(self.input).args)
    }

    /// The answer that writes `body` as the one row [`item`] of `kind` at the act's place.
    pub fn put(&self, kind: &Name, body: &impl Serialize) -> Answer {
        let row = Draft::of(item(kind), kind.clone(), self.cx.place, body);
        Answer {
            batch: Batch::new().put(row),
            ..Answer::default()
        }
    }
}

/// The one row a test's pack keeps of a kind that is a table of its own.
pub fn item(kind: &Name) -> RowKey {
    RowKey::new(kind.clone(), b"item".to_vec())
}

/// An answer that changes nothing and says `output`.
pub fn says(output: &impl Serialize) -> Answer {
    Answer {
        output: encode(output),
        ..Answer::default()
    }
}

/// The effect of the writes of the pack `pack` ([`writes`]).
fn effect_of(pack: &Name) -> Name {
    Name::parse(&format!("{pack}.effect")).unwrap()
}

/// The declaration of a compiled pack with these reads.
pub fn declared(pack: Name, reads: &[Name]) -> Declaration {
    let mut d = Declaration::new(pack.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: effect_of(&pack),
        guarded: false,
    }];
    let read = |v: &Name| VerbDecl::read(v.clone(), pack.clone(), pack.clone());
    d.verbs = reads.iter().map(read).collect();
    d
}

/// A verb of `pack` that writes: reversible work, undone by itself.
pub fn writes(pack: &Name, verb: &Name) -> VerbDecl {
    let undo = Undo::ByVerb { verb: verb.clone() };
    let form = pack.clone();
    let effect = effect_of(pack);
    VerbDecl::write(
        verb.clone(),
        form.clone(),
        form,
        REVERSIBLE_WORK,
        undo,
        &[effect],
    )
}

/// The declaration of a pack that hears of every row of these kinds, and does nothing about it unless its body does.
pub fn hears(pack: Name, kinds: &[Name]) -> Declaration {
    let mut d = declared(pack.clone(), &[]);
    let heard = Name::parse(&format!("{pack}.heard")).unwrap();
    let mut entry = writes(&pack, &heard);
    entry.callers = core_pack_api::Callers::CoreOnly;
    entry.access = core_pack_api::Access::Write {
        class: core_checkin::classes::STANDING_GRANT_WORK,
        undo: Undo::Unstated,
    };
    d.hears = kinds.to_vec();
    d.verbs = vec![entry];
    d.jobs = vec![JobDecl::hearing(heard).under_power(powers::WORK)];
    d.grant_asked.powers.extend([powers::WORK, powers::READ]);
    d
}

/// A kind that is a table of its own, by the one name.
pub fn table(kind: &Name) -> KindDecl {
    KindDecl::new(kind.clone(), kind.clone(), Shape::Table)
}

pub fn hook_decl(name: &str, at: HookAt, outcomes: &[OutcomeKind]) -> HookDecl {
    HookDecl {
        name: Name::parse(name).expect("valid hook name"),
        at,
        actors: Vec::new(),
        priority: 0,
        outcomes: outcomes.to_vec(),
    }
}

pub fn on_verb(verb: Name) -> VerbSelector {
    VerbSelector {
        verbs: vec![VerbPattern::Exact(verb)],
        keys: Vec::new(),
    }
}

type Body = dyn Fn(Run) -> Result<Answer, Refusal> + Send + Sync;
type SelectPower = dyn Fn(
        &Name,
        &ActContext,
        &dyn View,
        &[u8],
        &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal>
    + Send
    + Sync;
type Hook = dyn Fn(&Name, &ActContext, &dyn View, &HookPoint) -> Result<Vec<HookOutcome>, Refusal>
    + Send
    + Sync;
struct ClosureBody {
    pin: Pin,
    run: Box<Body>,
    select: Box<SelectPower>,
    hook: Box<Hook>,
}

/// The pack of this declaration whose body is `run`, for each of its verbs and jobs.
pub fn pack_of(
    d: Declaration,
    run: impl Fn(Run) -> Result<Answer, Refusal> + Send + Sync + 'static,
) -> Pack {
    pack_with_hooks(d, run, |_, _, _, _| Ok(Vec::new()))
}

pub fn pack_with_hooks(
    d: Declaration,
    run: impl Fn(Run) -> Result<Answer, Refusal> + Send + Sync + 'static,
    hook: impl Fn(&Name, &ActContext, &dyn View, &HookPoint) -> Result<Vec<HookOutcome>, Refusal>
    + Send
    + Sync
    + 'static,
) -> Pack {
    let act_verbs: std::collections::BTreeSet<Name> =
        d.act_powers.iter().map(|ap| ap.verb.clone()).collect();
    let select: Box<SelectPower> = Box::new(move |verb, _, _, _, _| {
        if act_verbs.contains(verb) {
            Ok(core_pack_api::PowerRequirement::act_power())
        } else {
            Ok(core_pack_api::PowerRequirement::ordinary())
        }
    });
    let body = ClosureBody {
        pin: d.pin(),
        run: Box::new(run),
        select,
        hook: Box::new(hook),
    };
    Pack(d, Arc::new(body))
}

/// The same, with an explicit pure pre-effect power selector.
pub fn pack_with_select_power(
    d: Declaration,
    run: impl Fn(Run) -> Result<Answer, Refusal> + Send + Sync + 'static,
    select: impl Fn(
        &Name,
        &ActContext,
        &dyn View,
        &[u8],
        &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal>
    + Send
    + Sync
    + 'static,
) -> Pack {
    let body = ClosureBody {
        pin: d.pin(),
        run: Box::new(run),
        select: Box::new(select),
        hook: Box::new(|_, _, _, _| Ok(Vec::new())),
    };
    Pack(d, Arc::new(body))
}

impl CompiledBody for ClosureBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        (self.run)(Run {
            verb,
            cx,
            view,
            input,
            core,
        })
    }

    fn select_power(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        select: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        (self.select)(verb, cx, view, input, select)
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        (self.hook)(name, cx, view, point)
    }
}

const SCRIPT: Name = Name::new("script");
/// Runs a caller program ([`script`]): each step is called as the caller of this verb.
pub const RUN: Name = Name::new("script.run");
/// The same steps, called as the pack itself.
pub const ORDINARY: Name = Name::new("script.ordinary");

/// The answers to the steps of a program, in order; `None`: done, and its output is not at hand here.
pub type Replies = Vec<Result<Option<Vec<u8>>, Name>>;

/// The pack that runs a caller program ([`Lab::program`]). A step that waits makes the whole program wait.
pub fn script() -> Pack {
    let mut d = declared(SCRIPT, &[ORDINARY]);
    let mut run = writes(&SCRIPT, &RUN);
    run.access = core_pack_api::Access::Write {
        class: REVERSIBLE_WORK,
        undo: Undo::OneWay,
    };
    d.verbs.push(run);
    d.runs_caller_program.extend([RUN, ORDINARY]);
    pack_of(d, |run| {
        let mut replies = Replies::new();
        for (verb, frame) in run.args::<Vec<(Name, Vec<u8>)>>() {
            let reply = match *run.verb == ORDINARY {
                true => run.core.call_verb(&verb, &frame),
                false => run.core.call_as_caller(&verb, &frame),
            };
            replies.push(match reply {
                InnerCall::Done(output) => Ok(Some(output)),
                InnerCall::DoneNotAtHand(_) => Ok(None),
                InnerCall::Refused(refusal) => Err(refusal.word),
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            });
        }
        Ok(says(&replies))
    })
}

impl Lab {
    /// One step of a program: this verb with these arguments at the vault.
    pub fn step(&self, verb: &Name, args: &impl Serialize) -> (Name, Vec<u8>) {
        let place = core_gate::open::vault_place();
        (verb.clone(), self.frame(verb, encode(args), place))
    }

    /// The program of these steps, not told yet.
    pub fn program(&mut self, steps: &[(Name, Vec<u8>)]) -> core_gate::CallReq {
        let place = core_gate::open::vault_place();
        self.request_at(RUN, &steps, place)
    }

    /// A rooted vault with these packs installed.
    pub fn with_packs(packs: Vec<Pack>) -> Lab {
        Lab::open(super::Rooting::Rooted, packs)
    }
}
