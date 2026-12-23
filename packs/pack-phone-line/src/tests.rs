//! The pure parts: the forms of the two ports and of `identity.read` byte for byte against the landed packs, the
//! forms of `voice.session` against its names page, and the ported rules of a call and of the reach as properties.

use crate::call::{self, TEXT_AT_MOST};
use crate::forms::{CallRow, CallState, Report, Reported, identity, platform, provider};
use crate::reach::{self, CallReach};
use crate::{body::PLATFORM, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("phone.test"), &[text.as_bytes()])
}

/// The line's bridge: the provider of its number.
const BRIDGE: Name = Name::new("numbers");

fn enc<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The guide's mistake 15: one request and one answer of each form, byte for byte against the landed packs.
#[test]
fn the_forms_of_the_two_ports_and_of_identity_read_are_byte_for_byte_those_of_the_landed_packs() {
    use pack_channel_identity::forms as theirs;
    use pack_channels::forms as chan;
    let word = platform::WordCarried { word: "call".into(), platform_call: "dial".into(), interrupts: true, after: platform::AfterSend::Ephemeral, repeat: platform::Repeat::NonIdempotentInterrupt, carries_text: false, about_a_message: false, creates_a_message: true, terms: Some("t".into()), metered: true };
    let their_word = chan::WordCarried { word: "call".into(), platform_call: "dial".into(), interrupts: true, after: chan::AfterSend::Ephemeral, repeat: chan::Repeat::NonIdempotentInterrupt, carries_text: false, about_a_message: false, creates_a_message: true, terms: Some("t".into()), metered: true };
    assert_eq!(enc(&platform::Described { platform: PLATFORM, pushes: true, words: vec![word] }), enc(&chan::Described { platform: PLATFORM, pushes: true, words: vec![their_word] }));
    let described = provider::Described { platform: PLATFORM, shapes: vec![provider::AddressShape::OwnAddress], rotates: false, price_minor: Some(5), currency: Some("EUR".into()) };
    assert_eq!(enc(&described), enc(&theirs::Described { platform: PLATFORM, shapes: vec![theirs::AddressShape::OwnAddress], rotates: false, price_minor: Some(5), currency: Some("EUR".into()) }));
    let asked = provider::ProvisionRequest { key: id("k"), identity: id("i"), platform: PLATFORM, address: "+15550100".into(), shape: provider::AddressShape::SharedPresence, speaks_for: id("s") };
    assert_eq!(enc(&asked), enc(&theirs::ProvisionRequest { key: id("k"), identity: id("i"), platform: PLATFORM, address: "+15550100".into(), shape: theirs::AddressShape::SharedPresence, speaks_for: id("s") }));
    let prove = provider::ProveRequest { key: id("k"), identity: id("i"), platform: PLATFORM, address: "+15550100".into(), reference: vec![7] };
    assert_eq!(enc(&prove), enc(&theirs::ProveRequest { key: id("k"), identity: id("i"), platform: PLATFORM, address: "+15550100".into(), reference: vec![7] }));
    assert_eq!(enc(&provider::Proved::NotHeld), enc(&theirs::Proved::NotHeld));
    assert_eq!(enc(&provider::Proved::Held { login: None, reference: vec![1] }), enc(&theirs::Proved::Held { login: None, reference: vec![1] }));
    assert_eq!(enc(&identity::ReadArgs::Address { identity: id("i") }), enc(&theirs::ReadArgs::Address { identity: id("i") }));
    let seen = theirs::AddressSeen { identity: id("i"), platform: PLATFORM, address: "+15550100".into(), shape: theirs::AddressShape::OwnAddress, face: theirs::Face::AgentNamedAddress, speaks_for: id("s"), facet: None, provider: Some(Name::new("numbers")), state: theirs::StateSeen::Provisioned, held_back_until: Some(Moment(3)), standing: theirs::Standing::Good, start_mode: None };
    let read: identity::ReadAnswer = postcard::from_bytes(&enc(&theirs::ReadAnswer::Addresses(vec![seen]))).expect("our spelling reads theirs");
    let identity::ReadAnswer::Addresses(rows) = read else { panic!("addresses") };
    assert_eq!((rows[0].state, rows[0].speaks_for, rows[0].shape), (identity::StateSeen::Provisioned, id("s"), provider::AddressShape::OwnAddress));
}

fn report(caller: Option<&str>, what: Reported) -> Report {
    Report { line: id("line"), call: "call-1".into(), caller: caller.map(str::to_owned), what }
}

fn row(state: CallState) -> CallRow {
    let rang = report(Some("+15550199"), Reported::Rang);
    CallRow {
        line: rang.line,
        agent: id("agent"),
        bridge: Some(BRIDGE),
        rang_digest: call::digest(&rang),
        caller: rang.caller,
        state,
        why: None,
        reviewed: false,
        rang_at: Moment(1),
        changed_at: Moment(1),
        reach_at_answer: None,
        picked_documents_at_answer: Vec::new(),
    }
}

fn any_state() -> impl Strategy<Value = CallState> {
    prop_oneof![Just(CallState::Rang), Just(CallState::Answered), Just(CallState::Missed), Just(CallState::Ended)]
}

proptest! {
    /// Old `replay_in_txn`: the same report again answers the first result and writes nothing; other content under the
    /// same key is refused, whatever the state.
    #[test]
    fn a_replay_answers_the_first_result_and_other_content_is_refused(state in any_state(), other in "[0-9+]{1,16}", line_on: bool) {
        let kept = row(state);
        let same = call::on_report(Some(&kept), &report(Some("+15550199"), Reported::Rang), id("agent"), BRIDGE, line_on, Moment(9)).expect("a replay");
        prop_assert!(!same.write);
        prop_assert_eq!(same.row, kept.clone());
        prop_assume!(other != "+15550199");
        let refused = call::on_report(Some(&kept), &report(Some(&other), Reported::Rang), id("agent"), BRIDGE, line_on, Moment(9)).expect_err("other content");
        prop_assert_eq!(refused.word, words::ARRIVAL_DIFFERS);
        let withheld = call::on_report(Some(&kept), &report(None, Reported::Ended), id("agent"), BRIDGE, line_on, Moment(9)).expect_err("a withheld caller is other content");
        prop_assert_eq!(withheld.word, words::ARRIVAL_DIFFERS);
    }

    /// PHONE-I1, PHONE-I3: a new call rings with the line on; with it off it is missed with `phone.line_off`.
    #[test]
    fn a_new_call_rings_with_the_line_on_and_is_missed_with_line_off_with_it_off(line_on: bool, at in 0u64..1_000_000) {
        let step = call::on_report(None, &report(Some("+15550199"), Reported::Rang), id("agent"), BRIDGE, line_on, Moment(at)).expect("a new call");
        prop_assert!(step.write);
        let expected = if line_on { (CallState::Rang, None, words::RANG) } else { (CallState::Missed, Some(words::LINE_OFF), words::MISSED) };
        prop_assert_eq!((step.row.state, step.row.why, step.receipt), expected);
        prop_assert_eq!((step.row.rang_at, step.row.changed_at, step.row.reviewed), (Moment(at), Moment(at), false));
    }

    /// An end: a call that rang is missed, an answered call ends, a missed or ended call is as it was (the same end
    /// twice is one end); the line's switch plays no part (a call goes on to its end when the line is switched off).
    #[test]
    fn an_end_moves_a_call_once_whatever_the_switch(state in any_state(), line_on: bool) {
        let step = call::on_report(Some(&row(state)), &report(Some("+15550199"), Reported::Ended), id("agent"), BRIDGE, line_on, Moment(9)).expect("an end of a kept call");
        let to = match state { CallState::Rang => CallState::Missed, CallState::Answered => CallState::Ended, kept => kept };
        prop_assert_eq!((step.row.state, step.write), (to, to != state));
        let again = call::on_report(Some(&step.row), &report(Some("+15550199"), Reported::Ended), id("agent"), BRIDGE, line_on, Moment(10)).expect("the same end");
        prop_assert!(!again.write);
    }

    /// The digest is the line, the call and the caller, and not what was reported (old `input_digest`).
    #[test]
    fn the_digest_names_the_line_the_call_and_the_caller(a in "[a-z0-9]{1,12}", b in "[a-z0-9]{1,12}") {
        let with = |call: &str, caller: Option<&str>, what| call::digest(&Report { line: id("line"), call: call.into(), caller: caller.map(str::to_owned), what });
        prop_assert_eq!(with(&a, Some(&b), Reported::Rang), with(&a, Some(&b), Reported::Ended));
        prop_assert_ne!(with(&a, Some(&b), Reported::Rang), with(&a, None, Reported::Rang));
        prop_assume!(a != b);
        prop_assert_ne!(with(&a, Some(&b), Reported::Rang), with(&b, Some(&a), Reported::Rang));
    }

    /// Old `CallReach::meet`: the meet is no wider than either side, in either order; the reach in force during a call
    /// is no wider than the reach at the answer nor than the reach of now (PHONE-I6), however the value is widened.
    #[test]
    fn the_reach_in_force_is_never_wider_than_the_answers_nor_than_nows(a in 0usize..5, b in 0usize..5) {
        let values = [None, Some(Value::Name(reach::CALLER_HISTORY)), Some(Value::Name(reach::WHOLE_VAULT)), Some(Value::Name(Name::new("support_docs"))), Some(Value::Name(Name::new("family_docs")))];
        let (at, now) = (CallReach::of(values[a].as_ref()), CallReach::of(values[b].as_ref()));
        let force = reach::in_force(&at, &now);
        prop_assert_eq!(force.clone(), now.meet(&at));
        prop_assert!(force.within(&at) && force.within(&now));
        prop_assert_eq!(force.meet(&force), force.clone());
    }
}

#[test]
fn the_report_is_read_before_anything_else_blank_and_over_the_ceiling_are_refused() {
    let blank = Report { call: "  ".into(), ..report(None, Reported::Rang) };
    assert_eq!(call::check(&blank).expect_err("blank").word, words::UNREADABLE);
    let long = Report { call: "c".repeat(TEXT_AT_MOST + 1), ..report(None, Reported::Rang) };
    assert_eq!(call::check(&long).expect_err("over the ceiling").word, words::UNREADABLE);
    let caller = report(Some(&"9".repeat(TEXT_AT_MOST + 1)), Reported::Rang);
    assert_eq!(call::check(&caller).expect_err("over the ceiling").word, words::UNREADABLE);
    assert!(call::check(&report(None, Reported::Rang)).is_ok());
    let end = call::on_report(None, &report(None, Reported::Ended), id("agent"), BRIDGE, true, Moment(1)).expect_err("an end of no call");
    assert_eq!(end.word, words::NO_SUCH_CALL);
}

/// Old `answer.rs`: only a call that rings is answered, on a line that is on; the reach at the answer is kept.
#[test]
fn only_a_ringing_call_on_a_line_that_is_on_is_answered() {
    for state in [CallState::Answered, CallState::Missed, CallState::Ended] {
        assert_eq!(call::on_answer(&row(state), true, reach::CALLER_HISTORY, Moment(5)).expect_err("not ringing").word, words::NOT_RINGING);
    }
    assert_eq!(call::on_answer(&row(CallState::Rang), false, reach::CALLER_HISTORY, Moment(5)).expect_err("line off").word, words::LINE_OFF);
    let answered = call::on_answer(&row(CallState::Rang), true, reach::WHOLE_VAULT, Moment(5)).expect("answered");
    assert_eq!((answered.state, answered.changed_at, answered.reach_at_answer), (CallState::Answered, Moment(5), Some(reach::WHOLE_VAULT)));
}

/// The three reaches (old `CallReach::of`): the whole vault and a custom scope are not within the caller's history; a
/// value that is no name reads as the default, never wider, and the name kept at the answer reads the same way. The
/// plain warning such a value shows is PHONE-N2 (not built).
#[test]
fn a_value_that_is_no_name_reads_as_the_callers_history_and_the_other_reaches_are_wider() {
    let history = CallReach::of(None);
    assert_eq!(CallReach::of(Some(&Value::Name(reach::CALLER_HISTORY))), history);
    assert_eq!(CallReach::of(Some(&Value::Int(3))), history, "an unreadable value is the default");
    assert_eq!((reach::name_of(None), reach::name_of(Some(&Value::Int(3)))), (reach::CALLER_HISTORY, reach::CALLER_HISTORY));
    for wider in [reach::WHOLE_VAULT, Name::new("support_docs")] {
        assert!(!CallReach::of(Some(&Value::Name(wider.clone()))).within(&history), "{wider} is wider than the caller's history");
        assert_eq!(reach::name_of(Some(&Value::Name(wider.clone()))), wider);
    }
    // The Owner's narrowing during a call holds: whole vault at the answer, the caller's history now.
    let force = reach::in_force(&CallReach::of(Some(&Value::Name(reach::WHOLE_VAULT))), &CallReach::of(None));
    assert_eq!(force, CallReach::of(None));
}

// An erased number's callers could be read back after the erase meant to take them.
#[test]
fn a_call_of_a_line_that_no_longer_stands_reads_as_no_call() {
    use crate::forms::identity::{self, AddressSeen};
    use crate::{body, call_id, call_key, kinds, verbs};
    use core_pack_api::base::register::Refusal;
    use core_pack_api::decls::grant::{Holder, HolderKind};
    use core_pack_api::rows::scope::{Place, ScopeValue};
    use core_pack_api::rows::store::{Draft, Row, RowKey, Stamp, View};
    use core_pack_api::{ActContext, ActInput, CompiledBody, CoreCalls, InnerCall, SettingsInForce};

    struct OneCall(Option<Row>);
    impl View for OneCall {
        fn get(&self, _: &RowKey) -> Option<Row> {
            self.0.clone()
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            match &self.0 {
                Some(row) if *table == kinds::CALL && row_key_bytes().starts_with(prefix) => vec![(row_key_bytes(), row.clone())],
                _ => Vec::new(),
            }
        }
        fn seq(&self) -> u64 {
            0
        }
    }
    fn row_key_bytes() -> Vec<u8> {
        call_key(id("agent"), call_id(id("line"), "call-1")).key.clone()
    }
    struct Identity(bool);
    impl CoreCalls for Identity {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            assert_eq!(verb, &identity::READ, "only the line's standing is asked");
            let rows = self.0.then(|| AddressSeen { identity: id("line"), platform: crate::body::PLATFORM, address: "+15550100".into(), shape: provider::AddressShape::OwnAddress, face: identity::Face::AgentNamedAddress, speaks_for: id("agent"), facet: None, provider: Some(BRIDGE), state: identity::StateSeen::Provisioned, held_back_until: None, standing: identity::Standing::Good, start_mode: None });
            InnerCall::Done(postcard::to_allocvec(&identity::ReadAnswer::Addresses(rows.into_iter().collect())).expect("the answer encodes"))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<core_pack_api::rows::store::BlobHash, Refusal> {
            Err(Refusal::new(Name::new("phone.test.no_blob"), "no bytes in this test"))
        }
        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &core_pack_api::rows::store::BlobHash, _: core_pack_api::rows::store::ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Name::new("phone.test.no_blob"), "no bytes in this test"))
        }
        fn fill_outcome(&self, _: &core_pack_api::PortCall) -> Option<core_pack_api::PortAnswer> {
            None
        }
        fn call_port(&self, call: &core_pack_api::PortCall, _: &[u8], _: Option<&core_pack_api::BoundEnvelope>) -> core_pack_api::PortAnswer {
            panic!("no port in this test: {}", call.port)
        }
        fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
            panic!("no memory in this test")
        }
    }
    let place = Place::whole_world(id("home"));
    let stamp = Stamp { who: id("agent"), when: Moment(1), basis: id("act"), machine: id("machine") };
    let draft = Draft::in_form(call_key(id("agent"), call_id(id("line"), "call-1")), kinds::CALL, place, &row(CallState::Rang)).expect("the call row encodes");
    let stored = Row::new(draft.kind, draft.place, stamp, draft.body);
    let actor = Holder { kind: HolderKind::Person, id: id("owner") };
    let cx = ActContext { actor, for_whom: actor, place, settings: SettingsInForce::new(), at: Moment(1), act: id("act"), scope: ScopeValue::nothing(actor.id, Moment(1)) };
    let args = postcard::to_allocvec(&crate::forms::ReadArgs { line: None, not_reviewed_only: false }).expect("the arguments encode");
    let input = ActInput { args, ..Default::default() }.encode();
    let read = |stands: bool| {
        let answer = body().call(&verbs::READ, &cx, &OneCall(Some(stored.clone())), &input, &Identity(stands)).expect("the read is answered");
        postcard::from_bytes::<crate::forms::Calls>(&answer.output).expect("the calls read")
    };
    assert_eq!(read(false).calls, Vec::new(), "a call of a line that no longer stands reads as no call");
    assert_eq!(read(true).calls.len(), 1, "a call of a standing line is listed");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with this VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.4.0 fdb1ac2e1dc6dd7012e674ad4d158aa845bcf40ebbcb1ba237c132ab93e72701",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

// Loss guarded: a fallback place's reach widens an outside caller's reach.
#[test]
fn only_the_exact_item_source_can_widen_reach() {
    use core_pack_api::decls::setting::{SettingPlace, SlotStanding, Source, ValueInForce};
    let (line, other) = (id("line"), id("other"));
    let mut found = ValueInForce {
        key: crate::keys::REACH,
        value: Value::Name(reach::WHOLE_VAULT),
        source: Source::Row(SettingPlace::Item(line)),
        standing: SlotStanding::Settled,
        mark: None,
    };
    assert_eq!(reach::for_line(Some(&found), line), reach::WHOLE_VAULT);
    assert_eq!(reach::for_line(Some(&found), other), reach::CALLER_HISTORY);
    assert_eq!(reach::for_line(None, line), reach::CALLER_HISTORY);
    for source in [
        Source::Default,
        Source::Row(SettingPlace::Vault),
        Source::Row(SettingPlace::Item(other)),
        Source::Row(SettingPlace::Person(line)),
    ] {
        found.source = source;
        assert_eq!(reach::for_line(Some(&found), line), reach::CALLER_HISTORY, "{source:?}");
    }
}
