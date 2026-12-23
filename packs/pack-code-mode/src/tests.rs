//! The declaration and the bridge's pure parts.

use crate::body::{frame_of, journalled_refusal, source_of};
use crate::call_journal::CallAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{Source, Writer, WriterClass};
use crate::{call_key, declaration, end_key, keys};
use core_pack_api::base::Id;
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::decls::setting::SetBy;
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("codemode.unit_tests");

/// Ruling (a): the review of outside code is the one RISKY key; the other three are NORMAL.
#[test]
fn the_outside_code_review_key_is_the_one_risky_key() {
    let d = declaration();
    let verb_openings: std::collections::BTreeSet<_> = d
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    // Ruling (a) checks the pack's own keys, excluding per-verb opening keys.
    let own_keys: Vec<_> = d
        .keys
        .iter()
        .filter(|key| !verb_openings.contains(&key.name))
        .collect();
    let risky: Vec<_> = own_keys
        .iter()
        .filter(|key| key.set_by == SetBy::Risky)
        .map(|key| key.name.clone())
        .collect();
    assert_eq!(risky, vec![keys::OUTSIDE_CODE_REVIEW]);
    assert_eq!(own_keys.len(), 6);
}

proptest! {
    /// The journal is read by a scan of the run's call rows: their keys sort in the order of the call's number, and
    /// no call row of one run starts with another run's prefix or its end row.
    #[test]
    fn call_keys_sort_by_number_and_stay_inside_their_run(a in any::<u64>(), b in any::<u64>(), seed in any::<[u8; 8]>()) {
        let run = Id::of(TEST, &[&seed]);
        let other = Id::of(TEST, &[&seed, b"other"]);
        prop_assert_eq!(call_key(run, a).key.cmp(&call_key(run, b).key), a.cmp(&b));
        prop_assert!(!call_key(run, a).key.starts_with(&call_key(other, 0).key[..34]));
        prop_assert_ne!(call_key(run, a).key, end_key(run).key);
    }
}

/// MED 5: a refusal in the called verb's own pack's words is the verb's; a word of the Gate's (a Grant, an ask) is
/// journalled as the Gate's, and a replay stops on it.
#[test]
fn a_refusal_in_the_verbs_own_words_is_the_verbs_and_any_other_word_is_the_gates() {
    let list = Name::new("notes.note.list");
    assert_eq!(journalled_refusal(&list, &Name::new("notes.not_found")), CallAnswer::VerbRefused { word: "notes.not_found".into() });
    assert_eq!(journalled_refusal(&list, &Name::new("grant.missing_power")), CallAnswer::GateRefused { word: "grant.missing_power".into() });
    assert_eq!(journalled_refusal(&list, &Name::new("notesx.trick")), CallAnswer::GateRefused { word: "notesx.trick".into() });
}

/// Ruling 4 of the second mend: a word under any notion of the core (`CORE_PREFIXES`) is the Gate's even when the
/// called verb sits under the same notion: `grant.missing_power` on `grant.give`, `pack.input_frame` on
/// `pack.switch_off`, and so for every notion.
#[test]
fn a_core_word_is_the_gates_whatever_verb_was_called() {
    let gate = |word: &str| CallAnswer::GateRefused { word: word.into() };
    assert_eq!(
        journalled_refusal(&Name::new("grant.give"), &Name::new("grant.missing_power")),
        gate("grant.missing_power")
    );
    assert_eq!(
        journalled_refusal(
            &Name::new("pack.switch_off"),
            &Name::new("pack.input_frame")
        ),
        gate("pack.input_frame")
    );
    for prefix in core_pack_api::rows::store::CORE_PREFIXES {
        let verb = Name::parse(&format!("{prefix}.some_verb")).expect("a name");
        let word = format!("{prefix}.some_word");
        assert_eq!(
            journalled_refusal(&verb, &Name::parse(&word).expect("a name")),
            gate(&word),
            "{prefix}"
        );
    }
}

/// HIGH 1: the run's record takes its source from the proved writer, in the classes Memory names.
#[test]
fn the_runs_source_follows_the_proved_writer() {
    let writer = |class| Writer { id: Id::of(TEST, &[b"writer"]), class };
    assert_eq!(source_of(&writer(WriterClass::Human)), Source::UserStated);
    assert_eq!(source_of(&writer(WriterClass::Agent)), Source::Generated);
    assert_eq!(source_of(&writer(WriterClass::Outside)), Source::ToolOutput);
}

/// Ruling 3 of the third mend, the bridge's half: when a body asked for the act, a framed import's bytes reach the
/// Gate as the args of a frame at the call's place, never as a frame the guest wrote (payer, amount, place); only a
/// call through the door hands a framed import its bytes whole. (The half in `execute` that stores no framed list for
/// a body's call is reached by no harness before G34: the test core has no body caller.)
#[test]
fn the_bridge_hands_a_framed_import_as_args_when_a_body_asked_for_the_act() {
    let list = Name::new("notes.note.list");
    let bytes = core_pack_api::ActInput { args: vec![1, 2, 3], ..Default::default() }.encode();
    let wrapped = core_pack_api::ActInput { args: bytes.clone(), ..Default::default() }.encode();
    assert_eq!(frame_of(&list, &bytes, std::slice::from_ref(&list), true), wrapped, "a body's call: framed is ignored");
    assert_eq!(frame_of(&list, &bytes, &[], true), wrapped);
    assert_eq!(frame_of(&list, &bytes, &[], false), wrapped, "not framed: args");
    assert_eq!(frame_of(&list, &bytes, std::slice::from_ref(&list), false), bytes, "the door's own call: the frame whole");
}

// A body-called run could keep the guest's framed list and craft whole frames on a later resume.
#[test]
fn a_body_asked_run_never_writes_a_framed_import_list() {
    use crate::forms::{CodeSource, ExecuteInput};
    use crate::typed_prepare::ProgramLanguage;
    use crate::verbs;
    use core_pack_api::base::register::Refusal;
    use core_pack_api::decls::grant::Holder;
    use core_pack_api::rows::memory::{Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, WriteContext};
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, View};
    use core_pack_api::{ActContext, ActInput, CompiledBody, CoreCalls, InnerCall, PortAnswer, PortCall, SettingsInForce};
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    struct Captured(RefCell<Option<BTreeMap<String, String>>>);
    struct CapturingMemory(Captured);
    impl MemoryCalls for CapturingMemory {
        fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
            unreachable!("this test archives nothing")
        }
        fn read_row(&self, _: &dyn View, _: &RowKey) -> Option<Row> {
            None
        }
        fn read_rows(&self, _: &dyn View, _: &Name, _: &Filter, _: usize) -> Vec<Seen> {
            Vec::new()
        }
        fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
            Vec::new()
        }
        fn put_record(&self, _: &dyn View, _: &KindDecl, _: &WriteContext, new: NewRecord) -> Result<(RecordId, Batch), Refusal> {
            *self.0 .0.borrow_mut() = Some(new.fields.clone());
            Err(Refusal::new(Name::new("codemode.test.captured"), "the run record was captured"))
        }
    }
    struct ByBody(CapturingMemory);
    impl CoreCalls for ByBody {
        fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
            InnerCall::Refused(Refusal::new(Name::new("codemode.test.no_call"), format!("no verb {verb} in this test")))
        }
        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }
        fn call_port(&self, call: &PortCall, _: &[u8], _: Option<&core_pack_api::BoundEnvelope>) -> PortAnswer {
            PortAnswer::Refused(Refusal::new(Name::new("codemode.test.no_call"), format!("no port {} in this test", call.port)))
        }
        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            Err(Refusal::new(Name::new("codemode.test.no_call"), "no bytes in this test"))
        }
        fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
            Err(Refusal::new(Name::new("codemode.test.no_call"), "no bytes in this test"))
        }
        fn memory(&self) -> &dyn MemoryCalls {
            &self.0
        }
        fn called_by_a_body(&self) -> bool {
            true
        }
    }
    struct NoRows;
    impl View for NoRows {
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
    let list = Name::new("notes.note.list");
    let actor = Holder::person(Id::of(TEST, &[b"starter"]));
    let cx = ActContext { actor, for_whom: actor, place: Place::whole_world(Id::of(TEST, &[b"home"])), settings: SettingsInForce::new(), at: Moment(1), act: Id::of(TEST, &[b"act"]), scope: ScopeValue::nothing(actor.id, Moment(1)) };
    let args = ExecuteInput { code: "# framed\n".into(), input: Vec::new(), imports: vec![list.clone()], source: CodeSource::Outside { origin: "a body".into() }, framed: vec![list.clone()], language: ProgramLanguage::Python, model_ids: false };
    let input = ActInput { args: postcard::to_allocvec(&args).expect("the arguments encode"), ..Default::default() }.encode();
    let core = ByBody(CapturingMemory(Captured(RefCell::new(None))));
    let _ = crate::body().call(&verbs::EXECUTE, &cx, &NoRows, &input, &core);
    let fields = core.0 .0 .0.borrow().clone().expect("the run record was put");
    assert!(!fields.contains_key("framed"), "a body-asked run writes no framed list: {fields:?}");
    assert_eq!(fields.get("imports").map(String::as_str), Some("notes.note.list"), "the import itself is kept, as args: {fields:?}");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.12.0 df3c0b8422a2d9825de43646ad3d82be3c28f6e35a50ab23d61ed4f79ae83921",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
