//! The forms of the port `agentvoice.cloner` are one type for the offering pack and this crate (`forms-agent-voices`,
//! whose kept bytes hold them); what each names them by in its declaration is compared here.

use pack_agent_voices::port as cloner;
use pack_model_wire::forms::names;

#[test]
fn the_cloners_forms_are_named_as_the_offering_pack_names_them() {
    let here = [
        names::CLONE_MAKE,
        names::CLONE_MADE,
        names::CLONE_LOOK,
        names::CLONE_SEEN,
        names::CLONE_DELETE,
        names::CLONE_DELETED,
    ];
    let offered = [
        cloner::FORM_MAKE_REQUEST,
        cloner::FORM_MADE,
        cloner::FORM_LOOK_REQUEST,
        cloner::FORM_SEEN,
        cloner::FORM_DELETE_REQUEST,
        cloner::FORM_DELETED,
    ];
    assert_eq!(here, offered);
}
