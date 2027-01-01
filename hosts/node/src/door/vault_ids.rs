//! Lines and WebSockets share the same receipts, refusal filtering and compact replies.
//! Only a live writer can issue an invitation or pairing line.

use super::{
    CallAnswer, Forms, Host, INVITE_ADDRESS_MISSING, InviteLine, MACHINE_ADDRESS_MISSING,
    MachineLine, Name, Params, Value, decode_invite_link_output, refused_call_for_declared,
    ws_rpc::NotDone,
};
use core_base::register::Refusal;
use core_gate::core_body::part_b::{machine::SHOW_LINK, people::INVITE};
use core_gate::types::Receipt;
use core_pack_api::Declaration;
use serde_json::{Map, json};

impl Params {
    pub(super) fn model_view(&self) -> bool {
        self.id_view.as_ref().and_then(Value::as_str) == Some("model")
    }
}

pub(super) enum Answers<'a> {
    Live(&'a Host),
    Read(&'a Forms, &'a [Declaration]),
}

impl Answers<'_> {
    pub(super) fn line(
        self,
        called: &Name,
        answer: CallAnswer,
        model: bool,
        omit_raw: bool,
    ) -> Result<Value, NotDone> {
        self.format(called, answer, Forms::output, model, omit_raw)
    }

    pub(super) fn rpc(
        self,
        called: &Name,
        answer: CallAnswer,
        omit_raw: bool,
    ) -> Result<Value, NotDone> {
        self.format(called, answer, Forms::rpc_result_value, false, omit_raw)
    }

    fn format(
        self,
        called: &Name,
        answer: CallAnswer,
        render: fn(&Forms, &Name, &[u8]) -> Option<Value>,
        model: bool,
        omit_raw: bool,
    ) -> Result<Value, NotDone> {
        let (forms, linked, host): (&Forms, &[Declaration], _) = match self {
            Self::Live(host) => (&host.forms, &host.linked, Some(host)),
            Self::Read(forms, linked) => (forms, linked, None),
        };
        let (output, receipt) = match answer {
            CallAnswer::Done { output, receipt } => (output, receipt),
            CallAnswer::Held { held, receipt } => {
                return Ok(json!({
                    "answer": "held",
                    "held": serde_json::to_value(held).unwrap_or(Value::Null),
                    "receipt": serde_json::to_value(receipt).unwrap_or(Value::Null),
                }));
            }
            CallAnswer::Refused { refusal, receipt } => {
                return Err(declared_refusal(linked, called, refusal, receipt));
            }
        };

        // Both projections see only the invited party's answer. The original bytes still
        // belong to the raw reply, including the one-time envelope.
        let invite = host
            .filter(|_| *called == INVITE)
            .and_then(|_| decode_invite_link_output(&output));
        let visible = invite
            .as_ref()
            .map_or(output.as_slice(), |(bytes, _, _)| bytes);
        let projected = if model {
            forms.typed_model_output(called, visible)
        } else {
            None
        };
        let mut map = Map::new();
        map.insert("answer".into(), "done".into());
        map.insert(
            "output".into(),
            render(forms, called, visible).unwrap_or(Value::Null),
        );
        if let Some(host) = host {
            if let Some((_, invited, secret)) = invite {
                let address = host.ws_address_setting();
                let line = InviteLine::new(
                    address.clone(),
                    host.gate.standing().vault,
                    host.gate.machine(),
                    invited.invitation,
                    *secret,
                );
                map.insert("invite_line".into(), line.encode().into());
                if address.is_none() {
                    map.insert(
                        "invite_address_missing".into(),
                        INVITE_ADDRESS_MISSING.into(),
                    );
                }
            } else if *called == SHOW_LINK
                && let Ok(offer) = postcard::from_bytes(&output)
            {
                host.add_machine_lines(&mut map, offer);
            }
        }
        if !omit_raw {
            map.insert("output_raw".into(), core_base::hex::encode(&output).into());
        }
        if receipt.partial {
            map.insert("partial".into(), true.into());
        }
        map.insert(
            "receipt".into(),
            serde_json::to_value(receipt).unwrap_or(Value::Null),
        );
        if let Some(value) = projected {
            map.insert("model_output".into(), value);
        }
        Ok(Value::Object(map))
    }
}

impl Host {
    fn add_machine_lines(
        &self,
        map: &mut Map<String, Value>,
        offer: core_machine::pairing::ChallengeBoundPin,
    ) {
        let address = self.ws_address_setting();
        // The direct ticket never uses the WebSocket address.
        #[cfg(feature = "iroh")]
        if let Some(ticket) = self
            .iroh_join
            .as_ref()
            .and_then(|desk| desk.ticket(offer.shown_on))
        {
            let direct = MachineLine::new(Some(ticket), offer.clone()).encode();
            map.insert("iroh_machine_line".into(), direct.into());
        }
        let line = MachineLine::new(address.clone(), offer).encode();
        map.insert("machine_line".into(), line.into());
        if address.is_none() {
            map.insert(
                "machine_address_missing".into(),
                MACHINE_ADDRESS_MISSING.into(),
            );
        }
    }
}

pub(super) fn declared_refusal(
    linked: &[Declaration],
    called: &Name,
    refusal: Refusal,
    receipt: Option<Receipt>,
) -> NotDone {
    refused_call_for_declared(called, refusal, receipt, |key| {
        let owns = |decl: &Declaration| decl.verbs.iter().any(|v| v.name == *called);
        let admits = |decl: &Declaration| decl.keys.iter().any(|k| k.name == *key);
        if let Some(decl) = linked.iter().find(|d| owns(d)) {
            return admits(decl);
        }
        core_gate::tables::core_decl()
            .ok()
            .as_ref()
            .filter(|d| owns(d))
            .is_none_or(admits)
    })
}

#[cfg(test)]
mod tests {
    use super::super::Side;
    use super::*;
    use crate::Opening;
    use core_pack_api::forms::FormWalker;
    use core_pack_api::{BodyForm, FormDecl, FormShape, VerbDecl, Version};
    use proofs_host::{frame, models::encode};
    use serde_json::json;

    // The Code Mode pack itself belongs to the linking host.
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Execute {
        #[serde(default)]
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
        // The walked Rust form takes precedence over a declared shape.
        decl.forms.push(FormDecl {
            name: FORM,
            shape: FormShape::Text,
        });
        opening.compiled.push(decl);
        opening.forms.push(|forms| forms.form::<Execute>(FORM));
        let host = Host::open(opening).unwrap();
        let forms = host.forms();
        let flag = |text| {
            let bytes = forms.model_args(&EXECUTE, text, None).unwrap().unwrap();
            proofs_host::decode::<Execute>(&bytes).model_ids
        };
        assert!(!flag(r#"{"model_ids":false}"#));
        assert!(flag("{}"));

        let input = |params: Value| {
            let params = serde_json::from_value(params).unwrap();
            host.call_parts(params, Side::Owners).unwrap().2
        };
        let expected = |model_ids| {
            frame(encode(&Execute {
                code: "en1".into(),
                model_ids,
            }))
        };
        let mut params = json!({"verb":EXECUTE, "args":{"code":"en1"}});
        assert_eq!(input(params.clone()), expected(false));
        params["id_view"] = json!("model");
        assert_eq!(input(params.clone()), expected(true));
        params["args"]["model_ids"] = json!(false);
        assert_eq!(input(params.clone()), expected(false));
        params["args_raw"] = json!("ab12");
        assert_eq!(input(params), frame(vec![0xab, 0x12]));
    }
}
