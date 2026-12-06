//! The declaration's own tests.

use crate::declaration;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

/// The forms of `model.slot` copied in `forms::slot` read and write the same bytes as model-routing's own (the
/// guide's mistake 15: a form spelled from memory). One request each way, one answer each way, one describe.
#[test]
fn the_slot_forms_are_model_routings_byte_for_byte() {
    use crate::forms::slot as mine;
    use pack_model_routing::forms as theirs;
    let route = theirs::Route { provider: "this-machine".into(), codec: "local".into(), host: None, base_path: String::new(), login: None };
    let request = theirs::SlotRequest {
        kind: theirs::CallKind::Embed,
        model: "example-embed".into(),
        route,
        messages: vec![theirs::Message { role: theirs::Role::User, parts: vec![theirs::Part::Text { text: "a line".into(), signature: None }] }],
        tools: Vec::new(),
        params: [("temperature".to_string(), "0".to_string())].into(),
        provider_options: Default::default(),
        schema: None,
        deadline: None,
        limits: theirs::ModelLimits { context_tokens: 512, ..Default::default() },
        voice: None,
        raw_controls: Vec::new(),
    };
    let on_route = theirs::SlotRequestOnRoute { request, route_name: "model.route.example-embed-here".into() };
    let bytes = postcard::to_allocvec(&on_route).unwrap();
    let read: mine::SlotRequestOnRoute = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(read.request.kind, mine::CallKind::Embed);
    assert_eq!(read.route_name, "model.route.example-embed-here");
    assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes);

    let failed = crate::slot_failure::unserved_answer(crate::slot_failure::Unserved::NotReady);
    let answer_bytes = postcard::to_allocvec(&failed).unwrap();
    let theirs_failed: theirs::SlotAnswer = postcard::from_bytes(&answer_bytes).unwrap();
    assert!(matches!(&theirs_failed, theirs::SlotAnswer::Failed(f) if f.class == theirs::FailureClass::NotSent && f.detail == "local.not_ready"));
    assert_eq!(postcard::to_allocvec(&theirs_failed).unwrap(), answer_bytes);

    let usage = mine::Usage { input: mine::InputUsage { total: 3, ..Default::default() }, output: mine::OutputUsage::default() };
    let served = crate::served_at_home::served(vec![mine::Part::Vector { values: vec![0.25, -1.0] }], mine::Finish::Stop, Some(usage), None);
    let served_bytes = postcard::to_allocvec(&served).unwrap();
    let theirs_served: theirs::SlotAnswer = postcard::from_bytes(&served_bytes).unwrap();
    assert_eq!(postcard::to_allocvec(&theirs_served).unwrap(), served_bytes);

    let here = crate::this_machine::described(vec![mine::ModelHere { model: "example-embed".into(), ready: true, kinds: vec![mine::CallKind::Embed, mine::CallKind::Image] }]);
    let here_bytes = postcard::to_allocvec(&here).unwrap();
    let theirs_here: theirs::SlotDescribed = postcard::from_bytes(&here_bytes).unwrap();
    assert!(theirs_here.serve_keeps_no_answer && theirs_here.models[0].kinds == vec![theirs::CallKind::Embed, theirs::CallKind::Image]);
}

/// The names the pack declares are under its own name, every key is NORMAL (ruling (a)), every word is declared.
#[test]
fn every_name_is_the_packs_own_and_every_key_is_normal() {
    let d = declaration();
    for verb in &d.verbs {
        assert!(verb.name.as_str().starts_with("local."), "{}", verb.name);
    }
    for key in &d.keys {
        assert!(key.name.as_str().starts_with("local."), "{}", key.name);
        assert!(!matches!(key.set_by, core_pack_api::decls::setting::SetBy::Risky), "{} is risky", key.name);
    }
    assert!(d.kinds.iter().all(|kind| kind.name.as_str().starts_with("local.")));
    assert_eq!(d.words.error_words.len(), crate::words::ALL.len());
}
