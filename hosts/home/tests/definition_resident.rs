//! `oneiron resident admit REF` and `oneiron resident show PERSON PLACE`: a resident is made of the very version
//! saved at the very place, and nothing is guessed: another world, place, version or form of the words is refused.
use core_grant::GrantState;
use core_pack_api::{base::hex, decls::grant::Reach};
use pack_agent_definitions::forms::{MadeAs, MadeSeen};
use proofs_host::program::{Home, definition, said, text, with, world};
use proofs_host::seats::{at_a_door, id, raw};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Output;

fn save(home: &Home, place: &Value, bound: Value) -> Value {
    let mut fields = definition(&["memory.read"], json!([]));
    fields["seat"] = Value::Null;
    fields["instructions"] = json!("THE INSTRUCTIONS");
    fields["models"] = json!(["m1"]);
    fields["bound"] = with(&fields["bound"], bound);
    let args = json!({"definition": null, "after": null, "fields": fields});
    let made = home.owner_at(place, "agentdef.save", args)["made"].take();
    json!({"place":place,"definition":made["definition"],"version":made["version"]})
}

fn rewrite<T: serde::Serialize + serde::de::DeserializeOwned>(
    home: &Home,
    request: &Value,
    verb: &str,
    change: impl FnOnce(&mut T),
) -> Option<Value> {
    let mut reply = home.passes_on(request);
    if request["params"]["verb"] == verb {
        let result = &mut reply["result"];
        let bytes = hex::decode_vec(text(&result["output_raw"])).unwrap();
        let mut output: T = proofs_host::decode(&bytes);
        change(&mut output);
        result["output"] = json!(output);
        result["output_raw"] = json!(raw(&output));
    }
    Some(reply)
}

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
    let saved = |place: &Value, bound: Value| save(&home, place, bound);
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
        rewrite(
            &home,
            request,
            "agentdef.made_from",
            |made: &mut Vec<MadeSeen>| {
                assert!(!made.is_empty());
                for entry in made {
                    entry.made_as = MadeAs::Run;
                }
            },
        )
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
    let reference = save(&home, &home.place, json!({}));
    let widened = |request: &Value| {
        rewrite(&home, request, "grant.show", |shown: &mut Shown| {
            for (grant, state) in &mut shown.grants {
                if *state == GrantState::Standing {
                    grant.reach = Reach::Vault;
                }
            }
        })
    };
    let folder = home.machine.folder();
    let out = at_a_door(folder, widened, |door| {
        resident(&home, Some(door), &["admit", &reference.to_string()])
    });
    fails(out, 1, "reissued grant did not match");
}
