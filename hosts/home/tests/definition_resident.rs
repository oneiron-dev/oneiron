//! `oneiron resident admit REF` and `oneiron resident show PERSON PLACE`: a resident is made of the very version
//! saved at the very place, and nothing is guessed: another world, place, version or form of the words is refused.
use core_pack_api::base::hex;
use pack_agent_definitions::forms::{MadeAs, MadeSeen};
use proofs_host::program::{Home, said, text, with, world};
use proofs_host::seats::{at_a_door, id, raw};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Output;

/// `oneiron resident <words>` at this door, or at none.
fn resident(home: &Home, door: Option<&Path>, words: &[&str]) -> Output {
    let mut command = home.program();
    command.arg("resident").args(words);
    command.env_remove("ONEIRON_DOOR");
    command.envs(door.map(|door| ("ONEIRON_DOOR", door)));
    command.output().unwrap()
}

/// The command ends with this code and this word, and prints no profile.
fn fails(out: Output, code: i32, word: &str) {
    let why = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        (out.status.code(), out.stdout.len()),
        (Some(code), 0),
        "{why}"
    );
    assert!(why.contains(word), "{word}: {why}");
}

#[test]
fn place_version_bound_and_cli_boundaries_never_guess() {
    let home = Home::with(&["agentdef", "notes"]);
    let admit =
        |reference: &Value| resident(&home, Some(&home.door), &["admit", &reference.to_string()]);
    let show = |door: Option<&Path>, who: &Value, place: &Value| {
        resident(&home, door, &["show", text(who), &place.to_string()])
    };
    let saved = |place: &Value, bound: Value| {
        let verbs = json!({"verbs": ["memory.read"], "places": [], "propose_only": false});
        let fields = json!({"name": "a resident", "description": "of a test", "instructions": "THE INSTRUCTIONS", "skills": [], "connectors": [], "models": ["m1"], "voice": null, "persona_hole": null, "seat": null, "bound": with(&verbs, bound), "dials": []});
        let args = json!({"definition": null, "after": null, "fields": fields});
        let made = home.owner_at(place, "agentdef.save", args)["made"].take();
        json!({"place": place, "definition": made["definition"], "version": made["version"]})
    };
    let wide = saved(&home.place, json!({}));
    let inside = with(&home.place, json!({"facet": {"One": id("a facet")}}));
    let narrow = saved(&inside, json!({}));
    let retired = saved(&home.place, json!({}));
    home.owner(
        "agentdef.retire",
        json!({"definition": retired["definition"]}),
    );
    let no = |reference: Value, code, word: &str| fails(admit(&reference), code, word);
    let but = |other: Value| with(&wide, other);
    no(but(json!({"place": world()})), 1, "no_such_definition");
    no(but(json!({"version": 99})), 1, "no_such_definition");
    no(but(json!({"version": 0})), 2, "version");
    no(but(json!({"version": "0.5.0"})), 2, "not a pack stamp");
    no(but(json!({"extra": true})), 2, "unexpected field");
    let elsewhere = with(&narrow, json!({"place": home.place}));
    no(elsewhere, 1, "not_at_its_place");
    let bound = |bound: Value| saved(&home.place, bound);
    no(bound(json!({"places": [home.place]})), 1, "not_built");
    no(bound(json!({"propose_only": true})), 1, "not_built");
    no(bound(json!({"verbs": []})), 1, "empty_give");
    no(retired, 1, "retired");

    let admitted = said(admit(&narrow));
    assert!(!admitted.contains("THE INSTRUCTIONS"), "{admitted}");
    let who = serde_json::from_str::<Value>(&admitted).unwrap()["agent"].take();
    let shown = said(show(Some(&home.door), &who, &inside));
    assert_eq!(
        serde_json::from_str::<Value>(&shown).unwrap()["place"],
        inside
    );
    for (door, place, code, word) in [
        (Some(&*home.door), home.place.clone(), 1, ""),
        (Some(&*home.door), world(), 1, ""),
        (None, inside.clone(), 2, "host.no_door"),
        (
            Some(&*home.seats),
            inside.clone(),
            1,
            "door_not_the_owners_side",
        ),
    ] {
        fails(show(door, &who, &place), code, word);
    }
    // An agent made as a run is no resident.
    let as_run = |request: &Value| {
        let mut reply = home.passes_on(request);
        if request["params"]["verb"] == "agentdef.made_from" {
            let bytes = hex::decode_vec(text(&reply["result"]["output_raw"])).unwrap();
            let mut made: Vec<MadeSeen> = proofs_host::decode(&bytes);
            made.iter_mut().for_each(|made| made.made_as = MadeAs::Run);
            reply["result"] = with(
                &reply["result"],
                json!({"output": made, "output_raw": raw(&made)}),
            );
        }
        Some(reply)
    };
    let folder = home.machine.folder();
    let out = at_a_door(folder, as_run, |door| show(Some(door), &who, &inside));
    fails(out, 1, "");
}

// A reissue left vault-wide must not be printed as narrowed at its saved place.
#[test]
fn a_vault_wide_reissue_is_never_printed_as_narrowed_at_its_place() {
    use core_gate::core_body::part_b::grant::Shown;

    let home = Home::with(&["agentdef", "notes"]);
    let fields = json!({"name": "a resident", "description": "of a test", "instructions": "THE INSTRUCTIONS", "skills": [], "connectors": [], "models": ["m1"], "voice": null, "persona_hole": null, "seat": null, "bound": {"verbs": ["memory.read"], "places": [], "propose_only": false}, "dials": []});
    let made = home.owner_at(
        &home.place,
        "agentdef.save",
        json!({"definition": null, "after": null, "fields": fields}),
    )["made"]
        .take();
    let reference =
        json!({"place": home.place, "definition": made["definition"], "version": made["version"]});
    let widened = |request: &Value| {
        let mut reply = home.passes_on(request);
        if request.pointer("/params/verb").and_then(Value::as_str) == Some("grant.show") {
            let bytes = hex::decode_vec(text(&reply["result"]["output_raw"])).unwrap();
            let mut shown: Shown = proofs_host::decode(&bytes);
            let mut widened_any = false;
            for (grant, state) in &mut shown.grants {
                if format!("{state:?}") == "Standing"
                    && grant.reach != serde_json::from_value(json!("Vault")).unwrap()
                {
                    grant.reach = serde_json::from_value(json!("Vault")).unwrap();
                    widened_any = true;
                }
            }
            if widened_any {
                reply["result"]["output"] = serde_json::to_value(&shown).unwrap();
                reply["result"]["output_raw"] = json!(raw(&shown));
            }
        }
        Some(reply)
    };
    let folder = home.machine.folder();
    let out = at_a_door(folder, widened, |door| {
        resident(&home, Some(door), &["admit", &reference.to_string()])
    });
    fails(out, 1, "reissued grant did not match");
}
