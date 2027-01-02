//! Talk's lead-kit catalogue as seen from the Owner's door and an enrolled lead's seat.
use core_pack_api::Declaration;
use core_pack_api::base::hex;
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Value as Setting};
use proofs_host::program::{Home, Seat, plain, world};
use serde_json::{Value, json};

const DEFAULTS: &str = "talk.lead.defaults";
const PLACES: &str = "talk.lead.places";
const CLOCK: &str = "talk.wake.clock";

fn read(home: &Home, at: &Value, key: &str) -> Value {
    let mut seen = home.owner_at(at, "setting.read", json!(key));
    assert_eq!(seen["mark"], "Risky", "{key}");
    seen["value"].take()
}

/// The linked pack declares the three keys as the Owner's own, empty but for the defaults.
fn declared(home: &Home) {
    let linked = home.ask("linked", json!({}));
    let packs = linked["result"]["packs"].as_array().unwrap();
    let talk = packs.iter().find(|pack| pack["name"] == "talk").unwrap();
    let raw = hex::decode_vec(talk["declaration_raw"].as_str().unwrap()).unwrap();
    let declaration = Declaration::decode(&raw).unwrap();
    let empty = Setting::Map(Default::default());
    for name in [DEFAULTS, PLACES, CLOCK] {
        let key = declaration
            .keys
            .iter()
            .find(|k| k.name.as_str() == name)
            .unwrap();
        assert_eq!(
            (key.set_by, key.rule),
            (SetBy::Risky, CompareRule::NotComparable)
        );
        assert_eq!(
            (&key.places[..], &key.strictest),
            (&[PlaceKind::Vault][..], &empty)
        );
        assert!(name == DEFAULTS || key.default == empty);
        assert_eq!(read(home, &home.place, name), json!(key.default));
    }
}

#[test]
fn kit_piece() {
    let home = Home::with(&["talk"]);
    let (w, q) = (home.place.clone(), world());
    declared(&home);
    let defaults = read(&home, &w, DEFAULTS);
    let seen = plain(&defaults);
    // The map names no budget (no limit until the Owner sets one), and what is none it keeps.
    for budget in [
        &seen["memory"],
        &seen["desk"]["report_lines_per_day"],
        &seen["bus"],
        &seen["helpers"]["pool_slots"],
    ] {
        assert!(budget.is_null(), "{seen}");
    }
    assert_eq!(seen["phone"]["panel_px"], 1800);
    let lead: Seat = home.seat("lead");
    home.member(&lead);

    // Q has a clock but no lead kit. W has the lead kit but no clock.
    let own =
        |world: &Value, value: Value| json!({"Map": {(world["world"].as_str().unwrap()): value}});
    let clock = own(
        &q,
        json!({"Map": {"gap_s": {"Int": 73}, "per_hour": {"Int": 9}, "deadline_s": {"Int": 4181}}}),
    );
    let places = own(&w, json!({"Bool": true}));
    let mut changed = defaults.clone();
    changed["Map"]["memory"]["Map"]["page_bytes"] = json!({"Int": 3200});
    home.set(CLOCK, clock.clone());
    assert_eq!(read(&home, &w, PLACES), json!({"Map": {}}));
    home.set(PLACES, places.clone());
    home.set(DEFAULTS, changed.clone());
    for (at, key, value) in [
        (&w, DEFAULTS, &changed),
        (&w, PLACES, &places),
        (&q, PLACES, &places),
        (&q, CLOCK, &clock),
    ] {
        assert_eq!(&read(&home, at, key), value);
    }

    // Cleared, a key is its default again, and a lead reads it and only asks the Owner to set it.
    for (key, original, attempted) in [
        (PLACES, json!({"Map": {}}), places),
        (DEFAULTS, defaults, changed),
    ] {
        home.owner("setting.clear", json!({"key": key, "place": "Vault"}));
        let seen = home.by(&lead, "setting.read", json!(key));
        assert_eq!(
            (&seen["source"], &seen["value"]),
            (&json!("Default"), &original)
        );
        let asked = home.call_as(
            &lead,
            &w,
            "setting.set",
            json!({"key": key, "place": "Vault", "value": attempted}),
        );
        assert_eq!(
            asked["result"]["answer"], "held",
            "the Owner is asked: {asked}"
        );
        assert_eq!(read(&home, &w, key), original);
    }
    assert_eq!(read(&home, &q, CLOCK), clock);
}
