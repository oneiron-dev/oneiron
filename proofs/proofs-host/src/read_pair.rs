//! A caller with one append and a pair of reads: the outer and inner observations
//! must agree on the store commit and on the number of rows written so far.

use crate::calling_pack::{CALL, KIND_CALLED, TABLE_CALLED, calling_any};
use crate::{Build, Vault, frame_of, log_place};
use core_gate::{CallId, CallReq, Times};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookAt, HookDecl, HookOutcome,
    HookPoint, InnerCall, OutcomeKind, Pin, VerbDecl, VerbPattern, VerbSelector,
};

pub const ONE: Name = Name::new("caller.one");
pub const PAIR: Name = Name::new("caller.pair");
pub const LOGGED: Name = Name::new("caller.logged");
pub const HOOKED: Name = Name::new("caller.hooked");
const FORM: Name = Name::new("caller.observation");

pub fn open() -> Vault {
    let (mut d, _) = calling_any([ONE, PAIR, LOGGED, HOOKED]);
    d.verbs.extend([
        VerbDecl::read(ONE, FORM, FORM),
        VerbDecl::read(PAIR, FORM, FORM),
        VerbDecl::read(LOGGED, FORM, FORM).logged_in(KIND_CALLED),
        VerbDecl::read(HOOKED, FORM, FORM),
    ]);
    d.hooks.push(HookDecl {
        name: Name::new("caller.noted"),
        at: HookAt::Before(VerbSelector {
            verbs: vec![VerbPattern::Exact(HOOKED)],
            keys: Vec::new(),
        }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::AddNote],
    });
    let mut vault = Vault::open(Build::default().with_pack(d.clone(), Pair(d.pin())));
    vault.install(&d);
    vault
}

pub fn request(vault: &mut Vault, verb: Name, target: Name) -> (CallReq, Times) {
    let at = Moment(vault.now());
    let times = Times {
        recording: at,
        authority: at,
    };
    let call = CallId::of(&[verb.as_str().as_bytes(), target.as_str().as_bytes()]);
    let presented = vault
        .host()
        .gate()
        .present_signing_key(call, times)
        .expect("owner key");
    (
        CallReq {
            call,
            verb,
            input: frame_of(&target).encode(),
            presented,
            for_whom: None,
            place: log_place(),
        },
        times,
    )
}

struct Pair(Pin);

impl CompiledBody for Pair {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *verb == CALL {
            let row = Draft::of(
                RowKey::by_id(TABLE_CALLED, cx.act),
                KIND_CALLED,
                cx.place,
                &cx.at,
            );
            return Ok(Answer {
                batch: Batch::new().put(row),
                ..Answer::default()
            });
        }
        let observation = (view.seq(), view.scan(&TABLE_CALLED, b"").len());
        let output = if *verb == PAIR {
            let frame: ActInput = crate::decode(input);
            let target = crate::decode(&frame.args);
            match core.call_verb(&target, &frame_of(&()).encode()) {
                InnerCall::Done(bytes) => {
                    let inner: (u64, usize) = crate::decode(&bytes);
                    postcard::to_allocvec(&(observation, inner))
                }
                InnerCall::Refused(err) => return Err(err),
                other => panic!("unexpected inner answer {other:?}"),
            }
        } else {
            postcard::to_allocvec(&observation)
        };
        Ok(Answer {
            output: output.unwrap(),
            ..Answer::default()
        })
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::AddNote("observed".into())])
    }
}
