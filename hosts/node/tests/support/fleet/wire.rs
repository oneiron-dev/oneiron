use core_pack_api::{ActInput, base::register::Name};
use host_node::forms::Forms;
use pack_gpu_jobs::declaration;

pub fn forms() -> Forms {
    Forms::of(
        &core_gate::tables::core_decl().unwrap(),
        &[declaration()],
        &[pack_gpu_jobs::forms],
    )
}

pub fn frame(forms: &Forms, verb: Name, value: &impl serde::Serialize) -> ActInput {
    let text = serde_json::to_string(value).unwrap();
    let args = forms.args(&verb, &text, None).unwrap().unwrap();
    assert_eq!(args, postcard::to_allocvec(value).unwrap());
    ActInput {
        args,
        ..ActInput::default()
    }
}
