//! The same card arrives at the Gate and replays from stored change rows.
use crate::wire::atom::LENS_ATOM_KIT_VERSION;
use crate::wire::generated_ui::{
    GENERATED_UI_WIRE_VERSION, GeneratedUiCard, LENS_APPS_CONTRACT_VERSION,
};
use serde_json::json;

pub const CARD: &str = "card-1";

pub fn planner() -> GeneratedUiCard {
    let action = json!({"command":"pace.set"});
    let pace = json!({
        "id":"pace","fallbackText":"Pace",
        "$bind":[{"stateKey":"pace","property":"selected"}],
        "atom":{"kind":"self_ui","props":{"control":"segmented","props":{
            "id":"pace","label":"Pace","action":action,
            "options":[{"value":"easy","label":"Easy"},{"value":"brisk","label":"Brisk"}]
        }}}
    });
    serde_json::from_value(json!({
        "protocolVersion":GENERATED_UI_WIRE_VERSION,"catalog":"lens_atom_kit","cardId":CARD,
        "tree":{
            "kit_version":LENS_ATOM_KIT_VERSION, "apps_contract_version":LENS_APPS_CONTRACT_VERSION,
            "root":{
                "id":"root","fallbackText":"Walk","children":[pace],
                "atom":{"kind":"dossier_section","props":{"title":"Walk","lines":[]}}
            }
        },
        "actions":[{"elementId":"pace","actionId":"pace.set","tier":"local","action":action}],
        "$state":{
            "pace":{"type":"token","value":"easy"},
            "note":{"type":"text","value":"draft"}
        }
    }))
    .unwrap()
}
