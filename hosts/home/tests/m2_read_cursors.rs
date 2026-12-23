//! Both the form encoder and the listed schema come from the real linked types. No host or store.
use host_home as _;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use host_node::forms::Forms;
use serde_json::{Value,json};

// For a JSON boolean, the types and choices used by these two schemas are sufficient.
fn permits_true(s:&Value)->bool {
    if let Some(alts)=s.get("anyOf").or_else(||s.get("oneOf")).and_then(Value::as_array) {
        return alts.iter().any(permits_true);
    }
    s.get("type").is_none_or(|t| t=="boolean") && s.get("const").is_none_or(|c|c==true) && s.get("enum").is_none_or(|vs| vs.as_array().is_some_and(|a|a.contains(&json!(true))))
}
fn check(verb: Name, field: &str, mut args: Value, examples: Vec<Value>) {
    let (core,talk)=(core_gate::tables::core_decl().unwrap(),pack_talk::declaration());
    let forms=Forms::of(&core,std::slice::from_ref(&talk),&[pack_talk::forms]);
    for ex in examples { args[field]=ex; assert!(forms.args(&verb,&args.to_string(),None).unwrap().is_ok(), "the form accepts the documented cursor"); }
    args[field]=json!(true);
    assert!(forms.args(&verb,&args.to_string(),None).unwrap().is_err(), "the real form does not accept boolean true");
    let input=&core.verbs.iter().chain(&talk.verbs).find(|v| v.name==verb).unwrap().input;
    let listed=host_mcp::tools_of(&[json!({"name":verb.as_str(),"input":input.as_str()})],&forms);
    let tool=listed.values().next().unwrap();
    let s=&tool["inputSchema"]["properties"]["args"]["properties"][field];
    assert!(!s.is_null(),"the field is listed");
    assert!(!permits_true(s), "the schema admits a boolean that the {} form refuses: {field}: {s}", verb.as_str());
}
#[test]
fn talk_room_after_schema_matches_the_accepted_types() {
    let id=Id::of(Purpose::new("review.room"),&[b"turn"]);
    check(Name::new("talk.read.room"),"after",json!({"room":id,"rows":1}), vec![json!(id),json!({"turn":id,"at":1234})]);
}
#[test]
fn document_at_schema_matches_the_accepted_types() {
    let id=Id::of(Purpose::new("review.doc"),&[b"plan"]);
    check(Name::new("memory.read_document_at"),"at",json!({"document":{"entity":id,"fork":null}}),vec![json!(id),json!({"heads":[id]})]);
}
