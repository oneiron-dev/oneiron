//! A form diagnostic can identify the expected type without copying a custody field into its message.
use core_base::register::Name;
use host_node::forms::Forms;

#[test]
fn a_custody_field_is_not_quoted_in_a_type_diagnostic() {
    let forms = Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[]);
    let marker = "ordinary test sentence";
    let input = serde_json::json!({"bindings":[], "placement":"BearerHeader", "paid":false, "value":marker});
    if let Err(diagnostic) = forms.args(&Name::new("secret.put"), &input.to_string(), None).unwrap() {
        assert!(!diagnostic.to_string().contains(marker), "diagnostic includes the contents of a custody field");
    }
}
