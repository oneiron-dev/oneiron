//! The pack's own tests of its declaration, run alone (`cargo test -p pack-maker-feedback --lib`). The pure rules
//! are tested in their own modules; the pack in a real vault, through the Gate, under `tests/`.

use crate::*;
use core_pack::validate;
use core_pack_api::{Access, CompiledBody, Declaration, Undo};

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let decl = declaration();
    validate(&decl).expect("the pack's declaration validates");
    assert_eq!(body().pin(), decl.pin());
    assert_eq!(Declaration::decode(&decl.encode()), Ok(decl.canonical()));
    for word in words::ERROR_WORDS.iter().chain(words::RECEIPT_WORDS) {
        assert!(word.as_str().starts_with("feedback."), "{word} sits under the pack's name");
    }
}

/// Every verb that sends is an outbound send that says it cannot be undone, so it asks unless the Owner said
/// otherwise; the two entries only the core calls are never a caller's.
#[test]
fn every_sending_verb_is_a_one_way_outbound_send() {
    let decl = declaration();
    for name in [verbs::SEND, verbs::RETRY, verbs::INTERVIEW_SETTLE] {
        let verb = decl.verbs.iter().find(|v| v.name == name).expect("declared");
        assert!(matches!(&verb.access, Access::Write { class, undo: Undo::OneWay } if class.as_str() == "checkin.class.outbound_send"), "{name}");
        assert_eq!(verb.on_outcome, Some(verbs::SEND_SETTLE), "{name}");
    }
    // The gate's sentence 9, money leaving: no verb of the pack pays.
    assert!(decl.verbs.iter().all(|verb| verb.money.is_none()), "no verb pays");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.5.0 3cbe9200704e21408a182805a964bad77ca7fe41e135b3c9878c7f5920c7a1f0",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

mod retry_of_an_unknown_outcome {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::grant::{GrantBasis, GrantId, Holder};
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
    use core_pack_api::{ActContext, ActInput, BoundEnvelope, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall};
    use crate::forms::RetryArgs;
    use crate::{body, verbs, words};

    const TEST: Purpose = Purpose::new("feedback.test.retry");

    fn test_id(text: &str) -> Id {
        Id::of(TEST, &[text.as_bytes()])
    }

    struct EmptyView;

    impl View for EmptyView {
        fn get(&self, _: &RowKey) -> Option<Row> {
            None
        }
        fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
            Vec::new()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    /// A core whose call came from the Gate's door or from another body, with the Owner access named.
    struct TestCore {
        nested: bool,
        access: GrantBasis,
    }

    impl CoreCalls for TestCore {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            InnerCall::Refused(Refusal::new(Name::new("test.no_call"), format!("no verb {verb} in this test")))
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(Refusal::new(Name::new("test.no_call"), format!("no port {} in this test", call.port)))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(Name::new("test.no_call"), "no bytes in this test"))
        }
        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Name::new("test.no_call"), "no bytes in this test"))
        }
        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!("this check reaches no Memory move")
        }
        fn owners(&self) -> Result<Vec<Id>, Refusal> {
            Ok(Vec::new())
        }
        fn called_by_a_body(&self) -> bool {
            self.nested
        }
        fn grant_basis(&self) -> GrantBasis {
            self.access.clone()
        }
    }

    fn context(actor: Id, place: Place) -> ActContext {
        let holder = Holder::person(actor);
        ActContext { actor: holder, for_whom: holder, place, settings: Default::default(), at: Moment(1), act: test_id("act"), scope: ScopeValue::nothing(actor, Moment(1)) }
    }

    // A nested body must not retry a send whose outcome stayed unknown.
    #[test]
    fn a_body_nested_in_the_owners_act_cannot_retry_a_send_of_unknown_outcome() {
        let place = Place::whole_world(test_id("world"));
        let cx = context(test_id("owner"), place);
        let asked = RetryArgs { bundle: test_id("bundle"), digest: "d".into(), outcome_unknown: true };
        let frame = ActInput { args: postcard::to_allocvec(&asked).expect("plain data"), ..ActInput::default() }.encode();
        let nested = TestCore { nested: true, access: GrantBasis::Owner { grant: GrantId(test_id("grant")) } };
        let refused = body().call(&verbs::RETRY, &cx, &EmptyView, &frame, &nested).unwrap_err();
        assert_eq!(refused.word, words::RETRY_NOT_PROVED, "{}", refused.why);
        let direct = TestCore { nested: false, access: GrantBasis::Owner { grant: GrantId(test_id("grant")) } };
        let through = body().call(&verbs::RETRY, &cx, &EmptyView, &frame, &direct).unwrap_err();
        assert_eq!(through.word, words::NO_SUCH_BUNDLE, "the owner's own direct retry goes past this check to the bundle: {}", through.why);
    }
}
