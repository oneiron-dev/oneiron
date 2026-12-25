//! A vault registers themes and wears them in layers, asked at the door an app stands at: the program `oneiron` with the
//! pack `themes` installed, its Owner, and the people he let in. Every name, key and value of a theme here is made up.

use host_node::door::ws_client::sub::Event;
use proofs_host::program::{Home, PATIENCE, Seat, output, text};
use serde_json::{Value, json};

const PACKS: [&str; 1] = ["themes"];

/// The Owner registers a theme of this look at `place`: its id.
fn register(home: &Home, place: &Value, name: &str, look: Value) -> Value {
    let theme = json!({"name": name, "look": look, "style": "in chalk"});
    home.owner_at(place, "themes.register", theme)["theme"].take()
}

fn of(theme: &Value) -> Value {
    json!({ "theme": theme })
}

/// The names of the layers of an answer of `themes.worn`, the lowest first.
fn names(worn: &Value) -> Vec<&str> {
    let layers = worn["layers"].as_array().expect("a list of layers");
    let names = layers.iter().map(|layer| &layer["theme"]["name"]);
    names.map(text).collect()
}

/// People of these names, members of the home's world.
fn members<const N: usize>(home: &Home, names: [&str; N]) -> [Seat; N] {
    names.map(|name| {
        let person = home.person(name);
        home.member(&person);
        person
    })
}

#[test]
fn a_place_wearing_two_themes_folds_their_look_and_the_top_most_wins() {
    let home = Home::with(&PACKS);
    let here = &home.place;
    let look = json!({"paper": "slate", "ink": "foam"});
    let harbour = register(&home, here, "harbour", look);
    let orchard = register(&home, here, "orchard", json!({"ink": "plum"}));
    for theme in [&harbour, &orchard] {
        home.owner("themes.place.wear", of(theme));
    }

    let worn = home.owner("themes.worn", json!({}));
    assert_eq!(names(&worn), ["default", "harbour", "orchard"]);
    assert_eq!(worn["look"], json!({"paper": "slate", "ink": "plum"}));

    // Each layer is the theme whole, as a read of it answers, and where it came from.
    let default = &worn["layers"][0]["theme"]["theme"];
    let from = [(default, &Value::Null), (&harbour, here), (&orchard, here)];
    for (n, (theme, place)) in from.into_iter().enumerate() {
        let whole = home.owner("themes.read", of(theme));
        let layer = json!({"theme": whole, "place": place, "person": null});
        assert_eq!(worn["layers"][n], layer);
    }
    assert_eq!(worn["layers"][0]["theme"]["stock"], true);
    assert_eq!(worn["layers"][1]["theme"]["style"], "in chalk");
    assert_eq!(&worn["layers"][1]["theme"]["maker"], home.first_person());
}

/// An app holds `themes.worn` open (`sub.open`) as it holds any read. Each write waits for the answer that the write
/// before it pushed, so the order of the answers is the order of the writes.
#[test]
fn a_theme_taken_off_shows_what_lay_under_it_and_worn_again_is_on_top() {
    let home = Home::with(&PACKS);
    let here = &home.place;
    let harbour = register(&home, here, "harbour", json!({"ink": "foam"}));
    let orchard = register(&home, here, "orchard", json!({"ink": "plum"}));
    for theme in [&harbour, &orchard] {
        home.owner("themes.place.wear", of(theme));
    }
    let [wren] = members(&home, ["wren"]);
    let mut app = home.connect_ws(&wren, &home.ws_door(), Some("https://app.example"));
    let held = json!({"verb": "themes.worn", "args": {}, "place": here});
    app.open_sub(&wren.key(), 1, held.to_string().as_bytes())
        .expect("the read is asked to be held");
    let mut shown = || match app.next_timeout(PATIENCE).expect("the socket stands") {
        Some(Event::Sub(update)) => {
            let mut said = update.json().expect("an answer in JSON");
            said["result"]["output"].take()
        }
        other => panic!("an answer of the held read: {other:?}"),
    };

    let worn = shown();
    assert_eq!(names(&worn), ["default", "harbour", "orchard"]);
    assert_eq!(worn["look"], json!({"ink": "plum"}));
    let steps: [(&str, &Value, &[&str], &str); 3] = [
        (
            "themes.place.take_off",
            &orchard,
            &["default", "harbour"],
            "foam",
        ),
        (
            "themes.place.wear",
            &orchard,
            &["default", "harbour", "orchard"],
            "plum",
        ),
        // One that is worn already moves to the top.
        (
            "themes.place.wear",
            &harbour,
            &["default", "orchard", "harbour"],
            "foam",
        ),
    ];
    for (verb, theme, layers, ink) in steps {
        home.owner(verb, of(theme));
        let worn = shown();
        assert_eq!(names(&worn), layers);
        assert_eq!(worn["look"], json!({ "ink": ink }));
    }
}

#[test]
fn a_persons_own_theme_lies_over_the_places_for_that_person_alone() {
    let home = Home::with(&PACKS);
    let here = &home.place;
    let look = json!({"paper": "slate", "ink": "foam"});
    let harbour = register(&home, here, "harbour", look.clone());
    let orchard = register(&home, here, "orchard", json!({"ink": "plum"}));
    let [wren, finch] = members(&home, ["wren", "finch"]);
    home.owner("themes.place.wear", of(&harbour));
    home.by(&wren, "themes.wear", of(&orchard));

    let hers = home.by(&wren, "themes.worn", json!({}));
    assert_eq!(names(&hers), ["default", "harbour", "orchard"]);
    assert_eq!(hers["layers"][2]["person"], wren.id);
    assert_eq!(hers["look"], json!({"paper": "slate", "ink": "plum"}));
    let the_places = home.owner("themes.worn", json!({}));
    assert_eq!(names(&the_places), ["default", "harbour"]);
    assert_eq!(the_places["look"], look);
    assert_eq!(home.by(&finch, "themes.worn", json!({})), the_places);

    home.by(&wren, "themes.take_off", of(&orchard));
    assert_eq!(home.by(&wren, "themes.worn", json!({})), the_places);
}

#[test]
fn a_narrower_places_list_lies_over_the_vaults_and_an_unreadable_place_gives_nothing() {
    let home = Home::with(&PACKS);
    let (vault, mill) = (Value::Null, home.start_project("mill"));
    let look = json!({"paper": "slate", "ink": "foam"});
    let harbour = register(&home, &vault, "harbour", look);
    let orchard = register(&home, &mill, "orchard", json!({"ink": "plum"}));
    // The project wears the vault's theme as well as its own.
    home.owner_at(&mill, "themes.place.wear", of(&harbour));
    home.owner_at(&mill, "themes.place.wear", of(&orchard));
    home.owner_at(&vault, "themes.place.wear", of(&harbour));

    // One of them reads the whole vault. The other reads the project and nothing wider.
    let [wren, finch] = ["wren", "finch"].map(|name| home.person(name));
    home.owner(
        "grant.give_role",
        json!({"holder": wren.holder(), "role": "member", "reach": "Vault"}),
    );
    home.member_at(&finch, &mill);
    let own = |place: &Value, theme: &Value| {
        output(home.call_as(&wren, place, "themes.wear", of(theme)));
    };
    own(&mill, &orchard);
    own(&vault, &harbour);

    let worn = |who: &Seat| output(home.call_as(who, &mill, "themes.worn", json!({})));
    // By the place of its list and not by when it was put on: the widest place first, and everybody's lists before hers.
    let hers = worn(&wren);
    let whole_vault = home.owner_at(&vault, "themes.read", of(&harbour))["place"].take();
    let lists = [
        ("default", &Value::Null, &Value::Null),
        ("harbour", &whole_vault, &Value::Null),
        ("harbour", &mill, &Value::Null),
        ("orchard", &mill, &Value::Null),
        ("harbour", &whole_vault, &wren.id),
        ("orchard", &mill, &wren.id),
    ];
    let layers = hers["layers"].as_array().expect("a list of layers").iter();
    let layers = layers.map(|of| (text(&of["theme"]["name"]), &of["place"], &of["person"]));
    assert_eq!(layers.collect::<Vec<_>>(), lists);
    assert_eq!(hers["look"], json!({"paper": "slate", "ink": "plum"}));

    // Neither the vault's list nor its theme on the project's reaches one who may not read the vault's place.
    let his = worn(&finch);
    assert_eq!(names(&his), ["default", "orchard"]);
    assert_eq!(his["look"], json!({"ink": "plum"}));
}

#[test]
fn a_withdrawn_theme_is_passed_over_and_comes_back_in_its_place() {
    let home = Home::with(&PACKS);
    let [_, orchard, _] = [
        ("harbour", json!({"ink": "foam"})),
        ("orchard", json!({"ink": "plum"})),
        ("cellar", json!({"paper": "soot"})),
    ]
    .map(|(name, look)| {
        let theme = register(&home, &home.place, name, look);
        home.owner("themes.place.wear", of(&theme));
        theme
    });
    let before = home.owner("themes.worn", json!({}));
    assert_eq!(names(&before), ["default", "harbour", "orchard", "cellar"]);

    home.owner("themes.withdraw", of(&orchard));
    let without = home.owner("themes.worn", json!({}));
    assert_eq!(names(&without), ["default", "harbour", "cellar"]);
    assert_eq!(without["look"], json!({"ink": "foam", "paper": "soot"}));

    home.owner("themes.restore", of(&orchard));
    assert_eq!(home.owner("themes.worn", json!({})), before);
}

/// The vault is made and the pack installed by the program's own commands: nobody gives a Grant or lifts a hold.
#[test]
fn the_themes_pack_is_installed_with_no_hand_step_and_reopens_with_the_same_answer() {
    let mut home = Home::with(&PACKS);
    let packs = home.owner("pack.list_catalogue", Value::Null)["packs"].take();
    let packs = packs.as_array().expect("a list of packs");
    let active = |pack: &Value| pack["name"] == PACKS[0] && pack["state"] == "Active";
    assert!(packs.iter().any(active), "{packs:?}");

    let look = json!({"ink": "foam"});
    let harbour = register(&home, &home.place, "harbour", look);
    for verb in ["themes.place.wear", "themes.wear"] {
        home.owner(verb, of(&harbour));
    }
    let before = home.owner("themes.worn", json!({}));
    assert_eq!(names(&before), ["default", "harbour", "harbour"]);
    home.restart();
    assert_eq!(home.owner("themes.worn", json!({})), before);
}
