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

#[test]
fn the_outside_code_review_key_is_the_one_risky_key() {
    let d = declaration();
    let verb_openings: std::collections::BTreeSet<_> = d
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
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
    #[test]
    fn call_keys_sort_by_number_and_stay_inside_their_run(a in any::<u64>(), b in any::<u64>(), seed in any::<[u8; 8]>()) {
        let run = Id::of(TEST, &[&seed]);
        let other = Id::of(TEST, &[&seed, b"other"]);
        prop_assert_eq!(call_key(run, a).key.cmp(&call_key(run, b).key), a.cmp(&b));
        prop_assert!(!call_key(run, a).key.starts_with(&call_key(other, 0).key[..34]));
        prop_assert_ne!(call_key(run, a).key, end_key(run).key);
    }
}

#[test]
fn a_verb_can_only_own_its_own_non_core_words() {
    let notes = Name::new("notes.note.list");
    let word = "notes.not_found";
    assert_eq!(journalled_refusal(&notes, &Name::new(word)), CallAnswer::VerbRefused { word: word.into() });

    let gate = |verb: &str, word: &str| {
        let entry = journalled_refusal(&Name::parse(verb).unwrap(), &Name::parse(word).unwrap());
        assert_eq!(entry, CallAnswer::GateRefused { word: word.into() }, "{verb}");
    };
    gate(notes.as_str(), "grant.missing_power");
    gate(notes.as_str(), "notesx.trick");
    gate("grant.give", "grant.missing_power");
    gate("pack.switch_off", "pack.input_frame");
    for prefix in core_pack_api::rows::store::CORE_PREFIXES {
        gate(&format!("{prefix}.some_verb"), &format!("{prefix}.some_word"));
    }
}

#[test]
fn the_runs_source_follows_the_proved_writer() {
    let writer = |class| Writer { id: Id::of(TEST, &[b"writer"]), class };
    assert_eq!(source_of(&writer(WriterClass::Human)), Source::UserStated);
    assert_eq!(source_of(&writer(WriterClass::Agent)), Source::Generated);
    assert_eq!(source_of(&writer(WriterClass::Outside)), Source::ToolOutput);
}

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

#[test]
fn a_body_asked_run_never_writes_a_framed_import_list() {
    use crate::forms::{CodeSource, ExecuteInput, RunAnswer, RunState};
    use crate::typed_prepare::ProgramLanguage;
    use crate::verbs;
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
    use core_pack_api::rows::scope::Place;
    use proofs_host::{Build, Vault, calling_pack as caller, decode, done};

    let (relay, body) = caller::calling(verbs::EXECUTE);
    let mut vault = Vault::open(Build::default()
        .with_pack(declaration(), crate::body())
        .with_pack(relay.clone(), body));
    vault.install(&declaration());
    vault.install(&relay);
    vault.never_ask_for_reversible_work();
    let set = vault.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(true));
    done(set, &core_gate::core_body::part_a::setting::SET);

    let place = Place::whole_world(Id::of(TEST, &[b"home"]));
    let list = Name::new("notes.note.list");
    let args = ExecuteInput {
        code: "# framed\n".into(), input: vec![], imports: vec![list.clone()], framed: vec![list],
        source: CodeSource::Outside { origin: "a body".into() },
        language: ProgramLanguage::Python, model_ids: false,
    };
    let relay: caller::Called = vault.owner(caller::CALL, &args, place);
    assert_eq!(relay.refused, None);
    let parked: RunAnswer = decode(&relay.done.unwrap());
    assert_eq!(parked.state, RunState::AwaitingReview);
    let key = record_key(RecordId(parked.run));
    let (_, row) = vault.stored_rows().into_iter().find(|(k, _)| k == &key).unwrap();
    let body: RecordBody = row.read().unwrap();
    assert_eq!(body.fields["imports"], "notes.note.list");
    assert!(!body.fields.contains_key("framed"));
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.16.0 e514f6c8e41721abb0135d5efd19baa4b31deaeb65ee054f572a86f814374a63",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
