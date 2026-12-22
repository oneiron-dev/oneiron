//! The read adapter of a forked child: the instructions its run was started with, in place of those its definition was
//! saved with.
//!
//! Only the instructions come from the recorded context (`agentdef.resolve`, asked for the run). The seat, the slug of
//! the approved endpoint and the persona hole stay those of the definition this seat checked, and the request says the
//! child's prompt by reference as it did. A run that is no child's is not asked for at all.

use super::{decode, done_bytes, frame};
use crate::forms::{Definition, RunRef, SeatRun, VersionRef};
use crate::outside;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::{CoreCalls, InnerCall};
use serde::{Deserialize, Serialize};

/// The input of `agentdef.resolve` (NAMES[agentdef]) as far as a seat asks it: a variant is its place on the wire, and
/// the recorded context of a run is the second.
#[derive(Serialize)]
enum ResolveAsked {
    /// `Select`, the choice of a NEW launch: never a seat's to ask, so what it carries is not spelt.
    #[expect(dead_code, reason = "it holds the first place on the wire")]
    Select,
    Run {
        child: Id,
    },
}

/// The fields of the answer up to the effective definition's; what follows them is left unread.
#[derive(Serialize, Deserialize)]
struct RecordedHead {
    kind: String,
    chain: Vec<VersionRef>,
    fields: Definition,
}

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
    let asked = frame(&ResolveAsked::Run { child });
    let answer = core.call_verb(&outside::AGENTDEF_RESOLVE, &asked);
    if matches!(&answer, InnerCall::Refused(refusal) if refusal.word == outside::NO_SUCH_VERB) {
        return Ok(Ok(None));
    }
    let bytes = match done_bytes(answer)? {
        Ok(bytes) => bytes,
        Err(word) => return Ok(Err(word)),
    };
    let recorded: Option<RecordedHead> = decode(&bytes, "the answer of agentdef.resolve")?;
    Ok(Ok(recorded.map(|recorded| recorded.fields.instructions)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::*;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
    use core_pack_api::{ActInput, BoundEnvelope, PortAnswer, PortCall};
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

    /// The recorded context as it is published, whole: the head this seat reads, then the entries (none), the leaf's
    /// change (none) and the child it was made from (none). It names another endpoint, which is not this seat's to take.
    fn recorded() -> InnerCall {
        let made = VersionRef {
            definition: id("base"),
            version: 3,
        };
        let head = RecordedHead {
            kind: "function".into(),
            chain: vec![made],
            fields: definition(RENDERED, "another-offer"),
        };
        done(&(1_u8, head, (0_u8, 0_u8, 0_u8)))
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
            number: 0,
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

    #[test]
    fn a_forked_child_is_sent_its_recorded_instructions_at_its_approved_endpoint() {
        let (_, calls) = try_on(&child_run(), recorded);
        let verbs: Vec<&Name> = calls.iter().map(|(verb, _)| verb).collect();
        let attempt = &outside::MODEL_ATTEMPT_FREE_UNKEPT;
        let expected = [
            &outside::AGENTDEF_GET,
            &outside::MODEL_OFFERS,
            &outside::AGENTDEF_RESOLVE,
            attempt,
        ];
        assert_eq!(verbs, expected);
        let mut asked = vec![1];
        asked.extend(postcard::to_allocvec(&id("child")).expect("plain data"));
        assert_eq!(
            calls[2].1, asked,
            "the run's own recorded context, by the wire's second case"
        );
        let (offer, texts) = attempted(&calls);
        assert_eq!(
            offer, "offer-a",
            "never the endpoint a recorded context names"
        );
        assert_eq!(texts.len(), 2);
        assert_eq!(texts[0], RENDERED);
        assert!(
            texts[1].starts_with("[{\"prompt\":\"chat.message/01\""),
            "by reference: {texts:?}"
        );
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
