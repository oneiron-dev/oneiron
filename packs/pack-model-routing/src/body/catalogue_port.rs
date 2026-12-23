//! Filler for the `model.catalogue` port (`model.catalogue.for_lead`): returns the role list,
//! its revision, the lead's own model list, and the catalogue rows cut by place, when the lead's
//! named Grant stands here with the caller's power; `None` when that Grant does not stand.

use super::{Act, encode, read, unreadable};
use crate::forms::{
    CatalogueForLead, CatalogueForLeadAnswer, CatalogueForLeadAsk, CatalogueOfferRow,
    CataloguePlacedRow,
};
use crate::{keys, kinds};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::gate_facts::{
    self, PersonSettingAnswer, PersonSettingRequest, PersonSettingSeen,
};
use core_pack_api::{Answer, PortCall};

fn person_setting(
    act: &Act<'_>,
    key: Name,
    ask: &CatalogueForLeadAsk,
) -> Result<Option<PersonSettingSeen>, Refusal> {
    let req = PersonSettingRequest {
        key,
        person: ask.lead,
        grant: ask.grant,
        power: ask.power.clone(),
    };
    let call = PortCall::new(gate_facts::PORT, gate_facts::PERSON_SETTING);
    let bytes = act.core.call_port(&call, &req.encode(), None).answered()?;
    let answer = PersonSettingAnswer::read(&bytes)
        .ok_or_else(|| unreadable("gate.facts.person_setting answer"))?;
    Ok(answer.setting)
}

pub(super) fn for_lead(act: &Act<'_>) -> Result<Answer, Refusal> {
    let ask: CatalogueForLeadAsk = read(&act.input.args, "model.catalogue.for_lead ask")?;
    let Some(roles_seen) = person_setting(act, keys::ROLES, &ask)? else {
        return Ok(Answer {
            output: encode(&CatalogueForLeadAnswer { facts: None }),
            ..Answer::default()
        });
    };
    let Some(models_seen) = person_setting(act, keys::AGENT_MODELS, &ask)? else {
        return Ok(Answer {
            output: encode(&CatalogueForLeadAnswer { facts: None }),
            ..Answer::default()
        });
    };
    let agent_models = models_seen
        .value
        .and_then(|v| {
            v.as_list().map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_text().map(str::to_string))
                    .collect::<Vec<_>>()
            })
        })
        .unwrap_or_default();

    let place = act.cx.place;
    let offers = act
        .view
        .scan(&kinds::OFFER, &[])
        .into_iter()
        .filter(|(_, row)| place.is_inside(&row.place))
        .map(|(_, row)| CatalogueOfferRow {
            place: row.place,
            version: row.version(),
            body: row.body,
        })
        .collect();
    let providers = act
        .view
        .scan(&kinds::PROVIDER, &[])
        .into_iter()
        .filter(|(_, row)| place.is_inside(&row.place))
        .map(|(_, row)| CataloguePlacedRow {
            place: row.place,
            body: row.body,
        })
        .collect();
    let models = act
        .view
        .scan(&kinds::MODEL, &[])
        .into_iter()
        .filter(|(_, row)| place.is_inside(&row.place))
        .map(|(_, row)| CataloguePlacedRow {
            place: row.place,
            body: row.body,
        })
        .collect();
    let cooldowns = act
        .view
        .scan(&kinds::COOLDOWN, &[])
        .into_iter()
        .filter(|(_, row)| row.place.is_inside(&place) || place.is_inside(&row.place))
        .map(|(_, row)| CataloguePlacedRow {
            place: row.place,
            body: row.body,
        })
        .collect();
    let here = act
        .view
        .scan(&kinds::HERE, &[])
        .into_iter()
        .map(|(_, row)| row.body)
        .collect();

    Ok(Answer {
        output: encode(&CatalogueForLeadAnswer {
            facts: Some(CatalogueForLead {
                roles: roles_seen.value,
                rule_revision: roles_seen.revision,
                agent_models,
                offers,
                providers,
                models,
                cooldowns,
                here,
            }),
        }),
        ..Answer::default()
    })
}
