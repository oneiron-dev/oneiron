//! The requested view travels beside a call, not in its proof or receipt.

use super::{CallAnswer, Host, Name, Params, Value};

impl Params {
    pub(super) fn model_view(&self) -> bool {
        self.id_view.as_ref().and_then(Value::as_str) == Some("model")
    }
}

impl Host {
    pub(super) fn answer_in_view(
        &self,
        verb: Name,
        answer: CallAnswer,
        model: bool,
        omit_raw: bool,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let projected = match &answer {
            CallAnswer::Done { output, .. } if model => {
                let raw = if verb == core_gate::core_body::part_b::people::INVITE {
                    super::decode_invite_link_output(output).map(|(bytes, _, _)| bytes)
                } else {
                    None
                };
                self.forms
                    .typed_model_output(&verb, raw.as_deref().unwrap_or(output))
            }
            _ => None,
        };
        let mut result = self.call_answer_with_raw(verb, answer, super::Forms::output, omit_raw)?;
        if let Some(value) = projected {
            result["model_output"] = value;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Side;
    use super::*;
    use crate::{Opening, forms::Forms};
    use core_pack_api::forms::FormWalker;
    use core_pack_api::{ActInput, BodyForm, Declaration, VerbDecl, Version};
    use serde_json::json;

    // Only the optional field matters to the door. The Code Mode pack itself
    // belongs to the linking host, not to host-node.
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Execute {
        code: String,
        #[serde(default)]
        model_ids: bool,
    }

    #[test]
    fn only_a_marked_typed_execute_sets_model_ids() {
        let dir = tempfile::tempdir().unwrap();
        let mut opening =
            Opening::on_this_machine(dir.path().join("data"), dir.path().join("keys"));
        opening.first_person = "Ann".into();
        let mut decl = Declaration::new(Name::new("codemode"), Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        const EXECUTE: Name = Name::new("codemode.execute");
        const FORM: Name = Name::new("codemode.input");
        decl.verbs.push(VerbDecl::read(EXECUTE, FORM, FORM));
        opening.compiled.push(decl);
        opening
            .forms
            .push(|forms: &mut Forms| forms.form::<Execute>(FORM));
        let host = Host::open(opening).unwrap();
        let frame = |params: Value| {
            let params = serde_json::from_value(params).unwrap();
            host.call_parts(params, Side::Owners).unwrap().2
        };
        let expected = |model_ids| {
            let args = postcard::to_allocvec(&Execute {
                code: "en1".into(),
                model_ids,
            })
            .unwrap();
            ActInput {
                args,
                ..ActInput::default()
            }
            .encode()
        };
        let mut params = json!({"verb":EXECUTE, "args":{"code":"en1"}});
        assert_eq!(frame(params.clone()), expected(false));
        params["id_view"] = json!("model");
        assert_eq!(frame(params.clone()), expected(true));
        params["args"]["model_ids"] = json!(false);
        assert_eq!(frame(params.clone()), expected(false));
        params["args_raw"] = json!("ab12");
        let raw = ActInput {
            args: vec![0xab, 0x12],
            ..ActInput::default()
        };
        assert_eq!(frame(params), raw.encode());
    }
}
