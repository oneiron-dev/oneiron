//! Owner-picked references, using the real Gate with stand-ins for the bridge and voice.

use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_phone_line as phone;
use phone::reach::{self, CallReach, WHOLE_VAULT};

#[test]
fn picks_are_only_the_nonempty_text_entries_of_a_list() {
    let mixed = Value::List(vec![Value::Text("alpha".into()), Value::Bool(true)]);
    assert_eq!(reach::picked_documents_of(Some(&mixed)), ["alpha"]);
    let malformed = Value::List(vec![Value::Text(String::new()), Value::Bool(true)]);
    assert!(reach::picked_documents_of(Some(&malformed)).is_empty());
    assert!(reach::picked_documents_of(Some(&Value::Text("alpha".into()))).is_empty());
}

#[test]
fn only_the_confined_side_contributes_picks_against_a_wider_scope() {
    let picks = vec!["beta".into(), "alpha".into(), "alpha".into(), String::new()];
    let history = CallReach::of_with_picked(None, picks.clone());
    assert_eq!(history.picked_documents, ["alpha", "beta"]);
    for name in [WHOLE_VAULT, Name::new("work_docs")] {
        let wider = CallReach::of_with_picked(Some(&Value::Name(name)), picks.clone());
        assert!(wider.picked_documents.is_empty());
        assert!(wider.meet(&wider).picked_documents.is_empty());
        let force = reach::in_force(&history, &wider);
        assert_eq!(force.picked_documents, history.picked_documents);
        assert_eq!(force, wider.meet(&history));
        assert!(force.within(&history) && force.within(&wider));
    }
}

#[test]
fn a_running_call_keeps_only_the_picks_of_its_answer_and_of_now() {
    let picks = |names: &[&str]| CallReach::of_with_picked(None, names.iter().map(|n| n.to_string()).collect());
    let (at_answer, now) = (picks(&["c", "a", "b"]), picks(&["b", "d", "c"]));
    let force = reach::in_force(&at_answer, &now);
    assert_eq!(force.picked_documents, ["b", "c"]);
    assert!(force.within(&at_answer) && force.within(&now));
}
