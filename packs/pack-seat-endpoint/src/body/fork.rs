//! The read adapter of a forked child: the instructions its run was started with, in place of those its definition was
//! saved with.
//!
//! Only the instructions come from the recorded context (`agentdef.resolve`, asked for the run). The seat, the slug of
//! the approved endpoint and the persona hole stay those of the definition this seat checked, and the request says the
//! child's prompt by reference as it did. A run that is no child's is not asked for at all.

use super::{decode, done_bytes, frame};
use crate::forms::{IN_CONTEXT, ResolveInput, Resolved, ResolvedInContext, RunRef, SeatRun};
use crate::outside;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::{CoreCalls, InnerCall};

/// The instructions `run` was started with. `None`: the run is no child's or recorded no context (a start from before
/// contexts were recorded, an installation without the read), and its definition's own go as they always did. A word:
/// a context is recorded and this act is not shown it, so the try ends with that word and nothing is sent. The child
/// is the one the run's own reference names, as the dispatcher proved it.
pub(super) fn instructions(
    core: &dyn CoreCalls,
    run: &SeatRun,
) -> Result<Result<Option<String>, Name>, Refusal> {
    let child = match run.run {
        RunRef::Child { child, .. } if run.child.is_some() => child,
        _ => return Ok(Ok(None)),
    };
    let asked = frame(&ResolveInput::Run { child });
    let answer = core.call_verb(&outside::AGENTDEF_RESOLVE, &asked);
    if matches!(&answer, InnerCall::Refused(refusal) if refusal.word == outside::NO_SUCH_VERB) {
        return Ok(Ok(None));
    }
    let bytes = match done_bytes(answer)? {
        Ok(bytes) => bytes,
        Err(word) => return Ok(Err(word)),
    };
    let what = "the answer of agentdef.resolve";
    // What a start changed of the view its child is given is the board's to lay, in every frame the child asks it for.
    let recorded: Option<Resolved> = match bytes.as_slice() {
        [IN_CONTEXT, answer @ ..] => Some(decode::<ResolvedInContext>(answer, what)?.resolved),
        _ => decode(&bytes, what)?,
    };
    Ok(Ok(recorded.map(|recorded| recorded.fields.instructions)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::*;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
    use core_pack_api::{ActInput, BoundEnvelope, PortAnswer, PortCall};
    use serde::Serialize;
    use std::cell::RefCell;

    const SAVED: &str = "the instructions as saved";
    const RENDERED: &str = "the instructions the run was started with";

    fn id(text: &str) -> Id {
        Id::of(Purpose::new("seatendpoint.tests"), &[text.as_bytes()])
    }

    fn done<T: Serialize>(value: &T) -> InnerCall {
        InnerCall::Done(postcard::to_allocvec(value).expect("plain data"))
    }

    fn refused(word: Name) -> InnerCall {
        InnerCall::Refused(Refusal::new(word, "the stand-in's text"))
    }

    fn definition(instructions: &str, model: &str) -> Definition {
        Definition {
            name: "helper".into(),
            description: String::new(),
            instructions: instructions.into(),
            skills: Vec::new(),
            connectors: Vec::new(),
            models: vec![model.into()],
            voice: None,
            persona_hole: None,
            seat: Some(crate::PACK),
            bound: Bound {
                verbs: Vec::new(),
                places: Vec::new(),
                propose_only: false,
            },
            dials: Vec::new(),
        }
    }

    /// The recorded context as it is published. It names another endpoint, which is not this seat's to take.
    fn recorded() -> InnerCall {
        let made = VersionRef {
            definition: id("base"),
            version: 3,
        };
        done(&Some(Resolved {
            kind: "function".into(),
            chain: vec![made],
            fields: definition(RENDERED, "another-offer"),
            entries: Vec::new(),
            delta: None,
            from_child: None,
        }))
    }

    /// A core written by hand: the saved definition, the bound offer, and `agentdef.resolve` answering as `resolve`
    /// gives. It keeps each verb asked with its arguments; the attempt ends with a word before any send.
    struct Scripted {
        calls: RefCell<Vec<(Name, Vec<u8>)>>,
        resolve: fn() -> InnerCall,
    }

    impl CoreCalls for Scripted {
        fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
            let args = postcard::from_bytes::<ActInput>(input).expect("a frame");
            self.calls.borrow_mut().push((verb.clone(), args.args));
            if verb == &outside::AGENTDEF_SEAT_OF {
                return done(&SeatOf {
                    definition: id("helper"),
                    version: 1,
                    on: true,
                    retired: false,
                    seat: crate::PACK,
                });
            }
            if verb == &outside::AGENTDEF_GET {
                return done(&DefinitionSeen {
                    made: VersionRef {
                        definition: id("helper"),
                        version: 1,
                    },
                    version_id: id("version"),
                    newest: 1,
                    on: true,
                    retired: false,
                    forked_from: None,
                    place: Place::whole_world(id("world")),
                    saved_at: Moment(0),
                    saved_by: id("person"),
                    fields: definition(SAVED, "offer-a"),
                });
            }
            if verb == &outside::AGENTDEF_RESOLVE {
                return (self.resolve)();
            }
            if verb == &outside::MODEL_OFFERS {
                let able = OfferAble {
                    offer: "offer-a".into(),
                    model: "m".into(),
                    provider: "p".into(),
                    locality: Locality::ThirdParty,
                    paid: PaidBy::Free,
                };
                return done(&OffersShown {
                    role: crate::ROLE.into(),
                    able: vec![able],
                    unable: Vec::new(),
                });
            }
            refused(Name::new("model.offer_cooling"))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            panic!("a try stages no bytes")
        }
        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            panic!("a try reads no bytes")
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            panic!("a try calls no port")
        }
        fn memory(&self) -> &dyn MemoryCalls {
            panic!("a try reads nothing of Memory")
        }
    }

    fn child_run() -> SeatRun {
        let start = ChildStart {
            definition: id("helper"),
            version: 1,
            need: Name::new("review.code"),
            prompt: RowKey::new(Name::new("chat.message"), vec![1]),
            narrowing: None,
            parent: None,
        };
        SeatRun {
            run: RunRef::Child {
                asker: id("asker"),
                child: id("child"),
            },
            id: id("child"),
            agent: id("agent"),
            landed: 0,
            wakes: Vec::new(),
            line: None,
            recipe: None,
            wrap_at: None,
            child: Some(start),
            left: None,
        }
    }

    /// One try: the end, and every verb called with its arguments.
    fn try_on(run: &SeatRun, resolve: fn() -> InnerCall) -> (SeatEnd, Vec<(Name, Vec<u8>)>) {
        let core = Scripted {
            calls: RefCell::default(),
            resolve,
        };
        let place = Place::whole_world(id("world"));
        let args = postcard::to_allocvec(run).expect("plain data");
        let answer = crate::body().run(&core, place, &args).expect("an answer");
        let ended: SeatEnded = postcard::from_bytes(&answer.output).expect("the port's form");
        (ended.end, core.calls.into_inner())
    }

    /// The offer the one attempt named, and the texts of its request.
    fn attempted(calls: &[(Name, Vec<u8>)]) -> (String, Vec<String>) {
        let (verb, args) = calls.last().expect("a call");
        assert_eq!(verb, &outside::MODEL_ATTEMPT_FREE_UNKEPT);
        let asked: AttemptAsked = postcard::from_bytes(args).expect("the attempt");
        let texts = asked
            .call
            .messages
            .into_iter()
            .flat_map(|message| message.parts);
        let texts = texts.map(|part| match part {
            Part::Text { text, .. } => text,
            other => panic!("a request of this seat is text: {other:?}"),
        });
        (asked.offer, texts.collect())
    }

    /// Of the whole answer only the instructions are taken: the endpoint stays the one this seat checked.
    #[test]
    fn a_forked_child_is_sent_the_instructions_its_run_was_started_with() {
        let (_, calls) = try_on(&child_run(), recorded);
        let (offer, texts) = attempted(&calls);
        assert_eq!((offer.as_str(), texts[0].as_str()), ("offer-a", RENDERED));
    }

    #[test]
    fn a_child_with_no_recorded_context_is_sent_its_definition_as_before() {
        let none: fn() -> InnerCall = || done(&0_u8);
        let older: fn() -> InnerCall = || refused(outside::NO_SUCH_VERB);
        for resolve in [none, older] {
            let (_, calls) = try_on(&child_run(), resolve);
            assert_eq!(attempted(&calls).1[0], SAVED);
        }
        // An agent's own run was started from no context, and none is asked for.
        let run = RunRef::OfAgent {
            agent: id("agent"),
            n: 1,
        };
        let own = SeatRun {
            run,
            child: None,
            ..child_run()
        };
        let (_, calls) = try_on(&own, || panic!("no context is asked for"));
        assert_eq!(attempted(&calls).1[0], SAVED);
    }

    /// Behind a tag of its own stands the same answer, and behind that what the start changed of the child's view.
    #[test]
    fn a_child_whose_start_changed_its_view_is_sent_the_instructions_it_was_started_with() {
        let in_context = || {
            let InnerCall::Done(answer) = recorded() else {
                panic!("it is recorded")
            };
            let view = (Name::new("board.turn"), 0_u8, 0_u8);
            let view = postcard::to_allocvec(&view).expect("plain data");
            InnerCall::Done([&[IN_CONTEXT], &answer[1..], &view].concat())
        };
        let (_, calls) = try_on(&child_run(), in_context);
        assert_eq!(attempted(&calls).1[0], RENDERED);
    }

    #[test]
    fn a_recorded_context_that_is_not_shown_sends_nothing_and_no_other_definition_takes_its_place()
    {
        const WORD: Name = Name::new("agentdef.no_such_definition");
        let (end, calls) = try_on(&child_run(), || refused(WORD));
        assert_eq!(end, SeatEnd::Failed { word: WORD });
        assert_eq!(
            calls.last().map(|(verb, _)| verb),
            Some(&outside::AGENTDEF_RESOLVE)
        );
    }
}
