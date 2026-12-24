//! A small pack whose one verb calls a verb it is given by name through `CoreCalls::call_verb`, so that a call
//! "as another pack" exists in a test.
//!
//! The verb is also the pack's job, due every [`EVERY_MS`]: fired at a tick it runs as the pack under its own
//! Grant, and the verb it calls sees THIS pack as its actor (a nested call carries the first holder of its
//! chain). Called by a person it carries that person. The pack asks at install for its own job's power and for
//! the power of the verb it calls. Each call keeps what the called verb answered in one row of the pack's own
//! ([`Called`], table [`TABLE_CALLED`]) and answers the same value.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::armed_about;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("caller");
/// The pack's one verb, and its job of the same name.
pub const CALL: Name = Name::new("caller.call");
pub const KIND_CALLED: Name = Name::new("caller.called");
pub const TABLE_CALLED: Name = Name::new("caller.called");
const EFFECT_CALLED_ROWS: Name = Name::new("caller.called_rows");
/// The job of a pack that calls as itself, and the table of the calls it is asked for ([`calling_as_itself`]).
const OWN_CALL: Name = Name::new("caller.own_call");
const ASKED: Name = Name::new("caller.asked");
/// The job's interval.
pub const EVERY_MS: u64 = 60_000;

/// What the called verb answered one call: its output when it was done, or the word it was refused with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Called {
    pub verb: Name,
    pub done: Option<Vec<u8>>,
    pub refused: Option<String>,
}

/// The pack's body: it keeps the name of the verb it calls, or is told it in the call ([`calling_any`]).
pub struct CallingPack {
    declaration: Declaration,
    calls: Option<Name>,
}

/// The declaration and the body of a pack that calls `verb`: hand both to `Build::with_pack`, and the
/// declaration to `Vault::install`.
pub fn calling(verb: Name) -> (Declaration, CallingPack) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(KIND_CALLED, TABLE_CALLED, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_CALLED_ROWS, guarded: false }];
    d.verbs = vec![VerbDecl::write(CALL, Name::new("caller.args"), Name::new("caller.called"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[EFFECT_CALLED_ROWS])];
    d.jobs = vec![JobDecl::new(CALL, When::Every { period_ms: EVERY_MS }).on_the_home_machine().may_be_taken_again()];
    d.grant_asked = GrantAsked { powers: [CALL, verb.clone()].into_iter().collect() };
    (d.clone(), CallingPack { declaration: d, calls: Some(verb) })
}

/// The same pack for any verb of `verbs`, named with its frame in each call ([`args_for`]). It has no job.
pub fn calling_any(verbs: impl IntoIterator<Item = Name>) -> (Declaration, CallingPack) {
    let (mut d, _) = calling(CALL);
    d.jobs.clear();
    d.grant_asked.powers.extend(verbs);
    (d.clone(), CallingPack { declaration: d, calls: None })
}

/// The pack of [`calling_any`] that calls as ITSELF, whoever asks: [`CALL`] keeps what it is asked to call and answers
/// nothing, and the pack's job, due at once at the call's place, makes the call under the pack's own Grant.
pub fn calling_as_itself(verbs: impl IntoIterator<Item = Name>) -> (Declaration, CallingPack) {
    let (mut d, _) = calling_any(verbs);
    d.kinds.push(KindDecl::new(ASKED, ASKED, Shape::Table));
    let mut job = d.verbs[0].clone();
    (job.name, job.power) = (OWN_CALL, OWN_CALL);
    d.verbs.push(job);
    d.jobs = vec![
        JobDecl::new(OWN_CALL, When::PerArming)
            .at_its_subject()
            .under_power(OWN_CALL),
    ];
    d.grant_asked.powers.insert(OWN_CALL);
    (d.clone(), CallingPack { declaration: d, calls: None })
}

/// The arguments of [`CALL`] that make a pack of [`calling_any`] call `verb` with `frame`.
pub fn args_for(verb: &Name, frame: &ActInput) -> Vec<u8> {
    postcard::to_allocvec(&(verb, frame.encode())).expect("plain data")
}

impl CompiledBody for CallingPack {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    /// Calls the verb with this call's own arguments and no place of its own, and keeps what it answered. An
    /// inner act that waits makes this act wait on it.
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input).map(|frame| frame.args).unwrap_or_default();
        let args = if name == &OWN_CALL {
            let asked = view.get(&armed_about(input)?);
            asked.and_then(|row| row.read()).expect("the call the verb kept")
        } else if self.declaration.jobs.iter().any(|job| job.name == OWN_CALL) {
            let key = RowKey::new(ASKED, cx.act.to_stored());
            let batch = Batch::new().put(Draft::of(key.clone(), ASKED, cx.place, &args));
            let kept = Answer { batch, ..Answer::default() };
            return Ok(kept.arming(OWN_CALL, key, cx.at));
        } else {
            args
        };
        let (verb, frame) = match &self.calls {
            Some(verb) => (verb.clone(), ActInput { args, ..ActInput::default() }.encode()),
            None => postcard::from_bytes(&args).expect("the arguments of args_for"),
        };
        let called = match core.call_verb(&verb, &frame) {
            InnerCall::Done(output) => Called { verb, done: Some(output), refused: None },
            InnerCall::Refused(refusal) => Called { verb, done: None, refused: Some(refusal.word.as_str().to_string()) },
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            // Done, and its answer is not at hand: this stand-in records no bytes, as it did before the contract told the two apart.
            InnerCall::DoneNotAtHand(_) => Called { verb, done: Some(Vec::new()), refused: None },
        };
        let key = RowKey::new(TABLE_CALLED, cx.at.0.to_be_bytes().to_vec());
        let batch = Batch::new().put(Draft::of(key, KIND_CALLED, cx.place, &called));
        Ok(Answer { output: postcard::to_allocvec(&called).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
