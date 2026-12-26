//! A member holds several avatars in a theme and picks one, asked at the door an app stands at:
//! the program `oneiron` with the packs `themes` and `artifacts` installed. Every name, label and
//! picture byte here is made up.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::store::{Change, Op, Row, RowKey, View};
use proofs_host::kit::artifact;
use proofs_host::program::{Home, Seat, output, read, shown, text, word, world};
use serde_json::{Value, json};

const PACKS: [&str; 2] = ["themes", "artifacts"];

fn register(home: &Home, place: &Value, name: &str, look: Value) -> Value {
    let theme = json!({"name": name, "look": look, "style": "in chalk"});
    home.owner_at(place, "themes.register", theme)["theme"].take()
}

fn of(theme: &Value) -> Value {
    json!({ "theme": theme })
}

fn members<const N: usize>(home: &Home, names: [&str; N]) -> [Seat; N] {
    names.map(|name| {
        let person = home.person(name);
        home.member(&person);
        person
    })
}

fn upload(home: &Home, who: &Seat, place: &Value, name: &str, bytes: &[u8]) -> (Value, u64) {
    let uploaded = output(home.call_as(
        who,
        place,
        "artifacts.upload",
        json!({
            "file": null,
            "name": name,
            "media_type": "image/png",
            "bytes": bytes,
            "fork_from": null,
            "made_from": null,
        }),
    ));
    let file = uploaded["file"].clone();
    let version = uploaded["version"].as_u64().expect("version number");
    (file, version)
}

fn add_avatar(
    home: &Home,
    caller: &Seat,
    theme: &Value,
    who: Value,
    face: Value,
    label: &str,
) -> Value {
    home.by(
        caller,
        "themes.avatar.add",
        json!({
            "theme": theme,
            "who": who,
            "face": face,
            "label": label,
        }),
    )["avatar"]
        .take()
}

fn face_for<'a>(worn: &'a Value, who: &Value) -> Option<&'a Value> {
    worn["faces"]
        .as_array()
        .expect("faces list")
        .iter()
        .find(|entry| &entry["who"] == who)
}

fn people_face_of<'a>(who_is_in: &'a Value, person: &Value) -> Option<&'a Value> {
    who_is_in["faces"]
        .as_array()
        .expect("people.read faces")
        .iter()
        .find(|pair| &pair[0] == person)
        .map(|pair| &pair[1])
}

#[test]
fn a_persons_shown_avatar_is_the_last_added_until_one_is_picked() {
    let home = Home::with(&PACKS);
    home.never_ask();
    let [wren] = members(&home, ["wren"]);
    let lantern = register(&home, &home.place, "lantern", json!({"ink": "plum"}));
    home.owner("themes.place.wear", of(&lantern));

    // Add two avatars for wren in lantern: last-added shows until one is picked.
    let first = add_avatar(&home, &wren, &lantern, wren.id.clone(), json!(3), "cap");
    let second = add_avatar(&home, &wren, &lantern, wren.id.clone(), json!(9), "hat");

    // themes.read hands the theme's avatars in addition order with bare number faces.
    let read_theme = home.by(&wren, "themes.read", of(&lantern));
    let avatars = read_theme["avatars"].as_array().expect("avatars list");
    assert_eq!(avatars.len(), 2);
    assert_eq!(avatars[0]["avatar"], first);
    assert_eq!(avatars[0]["face"], json!(3));
    assert_eq!(avatars[0]["label"], "cap");
    assert_eq!(avatars[1]["avatar"], second);
    assert_eq!(avatars[1]["face"], json!(9));
    assert_eq!(avatars[1]["label"], "hat");

    let worn = home.by(&wren, "themes.worn", json!({}));
    let shown_face = face_for(&worn, &wren.id).expect("wren has a shown avatar");
    assert_eq!(shown_face["avatar"], second);
    assert_eq!(shown_face["theme"], lantern);
    assert_eq!(shown_face["face"], json!(9));
    assert_eq!(shown_face["label"], "hat");

    // Picking the first makes it show, and stays picked even after a third avatar is added.
    home.by(
        &wren,
        "themes.avatar.pick",
        json!({"theme": lantern, "who": wren.id, "avatar": first}),
    );
    let third = add_avatar(&home, &wren, &lantern, wren.id.clone(), json!(12), "scarf");
    let after_pick = home.by(&wren, "themes.worn", json!({}));
    let shown_face = face_for(&after_pick, &wren.id).expect("picked avatar shows");
    assert_eq!(shown_face["avatar"], first);
    assert_eq!(shown_face["face"], json!(3));

    // Clearing the pick falls back to the last-added avatar (third).
    home.by(
        &wren,
        "themes.avatar.pick",
        json!({"theme": lantern, "who": wren.id, "avatar": null}),
    );
    let after_clear = home.by(&wren, "themes.worn", json!({}));
    assert_eq!(
        face_for(&after_clear, &wren.id).expect("last added")["avatar"],
        third
    );

    // Malformed face payloads are refused at the door form check: a bare number is only a number.
    for bad in [json!("9"), json!(-1), json!({"Number": 9})] {
        let refused = home.call_as(
            &wren,
            &home.place,
            "themes.avatar.add",
            json!({"theme": lantern, "who": wren.id, "face": bad, "label": "bad"}),
        );
        assert_eq!(word(&refused), "host.door_frame", "{}", shown(&refused));
    }

    // A stock theme takes vault-local avatars too.
    let listed = home.by(&wren, "themes.list", json!({}));
    let winter = listed["themes"]
        .as_array()
        .expect("themes")
        .iter()
        .find(|t| t["name"] == "Winter")
        .expect("stock Winter")["theme"]
        .clone();
    let winter_av = add_avatar(&home, &wren, &winter, wren.id.clone(), json!(17), "knitted");
    let winter_read = home.by(&wren, "themes.read", of(&winter));
    assert_eq!(winter_read["avatars"][0]["avatar"], winter_av);
    assert_eq!(winter_read["avatars"][0]["face"], json!(17));
    home.by(&wren, "themes.wear", of(&winter));
    let with_winter = home.by(&wren, "themes.worn", json!({}));
    let shown_face = face_for(&with_winter, &wren.id).expect("winter avatar shows");
    assert_eq!(shown_face["avatar"], winter_av);
    assert_eq!(shown_face["theme"], winter);
    assert_eq!(shown_face["face"], json!(17));
}

#[test]
fn a_higher_themes_avatar_shows_and_taken_off_the_lower_pick_shows_again() {
    let home = Home::with(&PACKS);
    home.never_ask();
    let [wren, finch, robin] = members(&home, ["wren", "finch", "robin"]);

    // robin has an own face in people.read and no avatar in any layer.
    home.by(&robin, "people.set_own_face", json!({"face": 5}));

    let harbour = register(&home, &home.place, "harbour", json!({"ink": "foam"}));
    let orchard = register(&home, &home.place, "orchard", json!({"ink": "plum"}));

    // Lower theme (harbour): wren has two avatars and picks the first; plus a spare figure.
    let h1 = add_avatar(&home, &wren, &harbour, wren.id.clone(), json!(1), "oilskin");
    let _h2 = add_avatar(&home, &wren, &harbour, wren.id.clone(), json!(2), "beanie");
    home.by(
        &wren,
        "themes.avatar.pick",
        json!({"theme": harbour, "who": wren.id, "avatar": h1}),
    );
    let spare_low = home.owner(
        "themes.avatar.add",
        json!({"theme": harbour, "who": null, "face": 40, "label": "sailor"}),
    )["avatar"]
        .take();

    // Higher theme (orchard): wren and finch have avatars; orchard has no spares yet.
    let o_wren = add_avatar(&home, &wren, &orchard, wren.id.clone(), json!(10), "apron");
    let o_finch = add_avatar(
        &home,
        &finch,
        &orchard,
        finch.id.clone(),
        json!(20),
        "straw",
    );

    home.owner("themes.place.wear", of(&harbour));
    home.owner("themes.place.wear", of(&orchard));

    let worn = home.by(&wren, "themes.worn", json!({}));
    assert_eq!(face_for(&worn, &wren.id).expect("wren")["avatar"], o_wren);
    assert_eq!(face_for(&worn, &wren.id).expect("wren")["theme"], orchard);
    assert_eq!(
        face_for(&worn, &finch.id).expect("finch")["avatar"],
        o_finch
    );
    assert_eq!(face_for(&worn, &finch.id).expect("finch")["theme"], orchard);
    // A person with no avatar in any layer has no entry and keeps people.read's face.
    assert!(face_for(&worn, &robin.id).is_none());
    let roster = home.by(&wren, "people.read", Value::Null);
    assert_eq!(people_face_of(&roster, &robin.id), Some(&json!(5)));
    // Spares come from the top-most layer that has any (harbour, since orchard has none).
    let spares = worn["spares"].as_array().expect("spares");
    assert_eq!(spares.len(), 1);
    assert_eq!(spares[0]["avatar"], spare_low);
    assert_eq!(spares[0]["theme"], harbour);
    assert_eq!(spares[0]["who"], Value::Null);

    // Adding a spare to orchard switches spares to orchard's spare.
    let spare_high = home.owner(
        "themes.avatar.add",
        json!({"theme": orchard, "who": null, "face": 41, "label": "picker"}),
    )["avatar"]
        .take();
    let with_high_spare = home.by(&wren, "themes.worn", json!({}));
    assert_eq!(with_high_spare["spares"].as_array().unwrap().len(), 1);
    assert_eq!(with_high_spare["spares"][0]["avatar"], spare_high);

    // Taking orchard off brings wren's lower pick (h1) and harbour's spare back, nothing rewritten.
    home.owner("themes.place.take_off", of(&orchard));
    let back = home.by(&wren, "themes.worn", json!({}));
    let wren_back = face_for(&back, &wren.id).expect("wren back to harbour pick");
    assert_eq!(wren_back["avatar"], h1);
    assert_eq!(wren_back["theme"], harbour);
    assert_eq!(wren_back["face"], json!(1));
    assert!(face_for(&back, &finch.id).is_none());
    assert!(face_for(&back, &robin.id).is_none());
    assert_eq!(back["spares"].as_array().unwrap().len(), 1);
    assert_eq!(back["spares"][0]["avatar"], spare_low);
}

#[test]
fn a_person_removes_an_avatar_another_gave_it_and_a_stranger_may_not_add_one() {
    let home = Home::with(&PACKS);
    home.never_ask();
    let [maker, wren, finch] = members(&home, ["maker", "wren", "finch"]);
    let admin = home.person("admin");
    home.owner(
        "grant.give_role",
        json!({"holder": admin.holder(), "role": "admin", "reach": {"At": home.place}}),
    );
    let pip = home.seat("pip");
    home.owner(
        "people.bind_companion",
        json!({"agent": pip.id, "behind": wren.id}),
    );
    // stranger has no role and no Grant at home.place.
    let stranger = home.person("stranger");
    // grantee has no role at home.place, only an explicit Grant carrying the pack's verbs.
    let grantee = home.person("grantee");
    home.give(
        grantee.holder(),
        &[
            "memory.read",
            "themes.read",
            "themes.worn",
            "themes.avatar.add",
            "themes.avatar.remove",
            "themes.avatar.pick",
        ],
    );

    let harbour = home.by(
        &maker,
        "themes.register",
        json!({"name": "harbour", "look": {"ink": "foam"}, "style": "in ink"}),
    )["theme"]
        .take();
    home.owner("themes.place.wear", of(&harbour));

    // Maker, Admin and Owner may add an avatar for another person or a spare.
    let by_maker = add_avatar(
        &home,
        &maker,
        &harbour,
        wren.id.clone(),
        json!(11),
        "maker-gift",
    );
    let by_owner = home.owner(
        "themes.avatar.add",
        json!({"theme": harbour, "who": wren.id, "face": 12, "label": "owner-gift"}),
    )["avatar"]
        .take();
    let spare_by_maker = add_avatar(&home, &maker, &harbour, Value::Null, json!(30), "spare-m");
    let _spare_by_admin = add_avatar(&home, &admin, &harbour, Value::Null, json!(31), "spare-a");
    let _for_finch = add_avatar(
        &home,
        &admin,
        &harbour,
        finch.id.clone(),
        json!(13),
        "admin-gift",
    );

    // Wren (behind bound companion pip) adds, picks and removes pip's avatar.
    let pip_av1 = add_avatar(&home, &wren, &harbour, pip.id.clone(), json!(21), "pip-1");
    let pip_av2 = add_avatar(&home, &wren, &harbour, pip.id.clone(), json!(22), "pip-2");
    home.by(
        &wren,
        "themes.avatar.pick",
        json!({"theme": harbour, "who": pip.id, "avatar": pip_av1}),
    );
    assert_eq!(
        face_for(&home.by(&wren, "themes.worn", json!({})), &pip.id).unwrap()["avatar"],
        pip_av1
    );
    home.by(&wren, "themes.avatar.remove", json!({"avatar": pip_av1}));
    assert_eq!(
        face_for(&home.by(&wren, "themes.worn", json!({})), &pip.id).unwrap()["avatar"],
        pip_av2
    );

    // Loss A3: finch (regular member, not maker/Admin/Owner/behind) may not add/remove/pick for wren, pip or spare.
    let add_for_other = home.call_as(
        &finch,
        &home.place,
        "themes.avatar.add",
        json!({"theme": harbour, "who": wren.id, "face": 99, "label": "intrude"}),
    );
    assert_eq!(word(&add_for_other), "themes.not_yours");
    let add_for_pip = home.call_as(
        &finch,
        &home.place,
        "themes.avatar.add",
        json!({"theme": harbour, "who": pip.id, "face": 99, "label": "intrude-pip"}),
    );
    assert_eq!(word(&add_for_pip), "themes.not_yours");
    let add_spare = home.call_as(
        &finch,
        &home.place,
        "themes.avatar.add",
        json!({"theme": harbour, "who": null, "face": 99, "label": "intrude-spare"}),
    );
    assert_eq!(word(&add_spare), "themes.not_yours");
    let rm_other = home.call_as(
        &finch,
        &home.place,
        "themes.avatar.remove",
        json!({"avatar": by_maker}),
    );
    assert_eq!(word(&rm_other), "themes.not_yours");
    let rm_spare = home.call_as(
        &finch,
        &home.place,
        "themes.avatar.remove",
        json!({"avatar": spare_by_maker}),
    );
    assert_eq!(word(&rm_spare), "themes.not_yours");
    let pick_other = home.call_as(
        &finch,
        &home.place,
        "themes.avatar.pick",
        json!({"theme": harbour, "who": wren.id, "avatar": by_maker}),
    );
    assert_eq!(word(&pick_other), "themes.not_yours");
    // Even the theme's maker and the Owner may not pick another person's avatar.
    let maker_pick = home.call_as(
        &maker,
        &home.place,
        "themes.avatar.pick",
        json!({"theme": harbour, "who": wren.id, "avatar": by_maker}),
    );
    assert_eq!(word(&maker_pick), "themes.not_yours");
    let owner_pick = home.ask(
        "call",
        json!({
            "verb": "themes.avatar.pick",
            "place": home.place,
            "args": {"theme": harbour, "who": wren.id, "avatar": by_maker},
        }),
    );
    assert_eq!(word(&owner_pick), "themes.not_yours");

    // A stranger (no role, no Grant) is refused by the Gate before the body runs.
    let stranger_add = home.call_as(
        &stranger,
        &home.place,
        "themes.avatar.add",
        json!({"theme": harbour, "who": stranger.id, "face": 1, "label": "nope"}),
    );
    assert_eq!(word(&stranger_add), "grant.missing_power");

    // A Grant alone carries themes.avatar.* for oneself, never for another or a spare.
    let grantee_av = add_avatar(
        &home,
        &grantee,
        &harbour,
        grantee.id.clone(),
        json!(77),
        "grant-own",
    );
    home.by(
        &grantee,
        "themes.avatar.pick",
        json!({"theme": harbour, "who": grantee.id, "avatar": grantee_av}),
    );
    let grantee_other = home.call_as(
        &grantee,
        &home.place,
        "themes.avatar.add",
        json!({"theme": harbour, "who": wren.id, "face": 78, "label": "no"}),
    );
    assert_eq!(word(&grantee_other), "themes.not_yours");
    home.by(
        &grantee,
        "themes.avatar.remove",
        json!({"avatar": grantee_av}),
    );

    // Wren can always remove the avatars maker and Owner added for her, and pick her own.
    let own = add_avatar(
        &home,
        &wren,
        &harbour,
        wren.id.clone(),
        json!(14),
        "wren-own",
    );
    home.by(&wren, "themes.avatar.remove", json!({"avatar": by_maker}));
    home.by(&wren, "themes.avatar.remove", json!({"avatar": by_owner}));
    home.by(
        &wren,
        "themes.avatar.pick",
        json!({"theme": harbour, "who": wren.id, "avatar": own}),
    );
    let worn = home.by(&wren, "themes.worn", json!({}));
    assert_eq!(face_for(&worn, &wren.id).unwrap()["avatar"], own);
    assert_eq!(face_for(&worn, &wren.id).unwrap()["face"], json!(14));

    // Rule 8: an avatar gives no standing or power; people.set_own_face rules are unchanged.
    let set_other_face = home.call_as(
        &finch,
        &home.place,
        "people.set_own_face",
        json!({"person": wren.id, "face": 5}),
    );
    assert_eq!(word(&set_other_face), "grant.missing_power");
}

#[test]
fn a_reader_who_may_not_read_the_themes_place_gets_no_avatar_and_no_picture_byte() {
    let home = Home::with(&PACKS);
    home.never_ask();
    let [wren, finch] = members(&home, ["wren", "finch"]);
    let outsider = home.person("outsider");
    let other_world = world();
    home.member_at(&outsider, &other_world);

    // themes_only may read home.place and call themes.read/themes.worn, but holds NO artifacts.read.
    let themes_only = home.person("themes-only");
    home.give(
        themes_only.holder(),
        &["memory.read", "themes.read", "themes.worn"],
    );

    // A disjoint world finch cannot read, holding an unrelated file (Loss A2).
    let private_world = world();
    home.member_at(&wren, &private_world);
    let other_bytes = b"\x89PNG\r\n\x1a\nunrelated private note bytes";
    let (other_file, other_ver) = upload(&home, &wren, &private_world, "private.png", other_bytes);

    let picture = b"\x89PNG\r\n\x1a\nwren holiday hat portrait bytes";
    let (file, version) = upload(&home, &wren, &home.place, "hat.png", picture);
    let harbour = register(&home, &home.place, "harbour", json!({"ink": "foam"}));
    let pic_av = add_avatar(
        &home,
        &wren,
        &harbour,
        wren.id.clone(),
        json!({"file": file, "version": version}),
        "hat",
    );
    home.owner("themes.place.wear", of(&harbour));

    // finch (who may read harbour's place) gets the avatar with FaceSeen {file, version, place}
    // and passes that place to artifacts.read to read the picture's exact bytes.
    let finch_read = home.by(&finch, "themes.read", of(&harbour));
    assert_eq!(finch_read["avatars"].as_array().unwrap().len(), 1);
    assert_eq!(finch_read["avatars"][0]["avatar"], pic_av);
    let face = &finch_read["avatars"][0]["face"];
    assert_eq!(face["file"], file);
    assert_eq!(face["version"], version);
    assert_eq!(face["place"], home.place);

    let finch_worn = home.by(&finch, "themes.worn", json!({}));
    assert_eq!(face_for(&finch_worn, &wren.id).unwrap()["face"], *face);

    let got = output(home.call_as(
        &finch,
        &face["place"],
        "artifacts.read",
        json!({
            "artifact": artifact(&face["file"]),
            "version": face["version"],
            "from": 0,
            "len": null,
        }),
    ));
    let bytes: Vec<u8> = read(&got["bytes"]);
    assert_eq!(bytes, picture);

    // Loss A2: having an avatar in harbour gives finch no read of any other file.
    let other_read = home.call_as(
        &finch,
        &private_world,
        "artifacts.read",
        json!({
            "artifact": artifact(&other_file),
            "version": other_ver,
            "from": 0,
            "len": null,
        }),
    );
    assert_eq!(word(&other_read), "grant.missing_power");

    // Loss A1: outsider (who may not read harbour's place) gets no avatar, no file/version/place, and no byte.
    let out_read = home.call_as(&outsider, &other_world, "themes.read", of(&harbour));
    assert_eq!(word(&out_read), "themes.no_such_theme");
    let out_worn = output(home.call_as(&outsider, &other_world, "themes.worn", json!({})));
    assert!(face_for(&out_worn, &wren.id).is_none());
    assert!(!out_worn.to_string().contains(text(&file)));
    let out_bytes_other = home.call_as(
        &outsider,
        &other_world,
        "artifacts.read",
        json!({"artifact": artifact(&file), "version": version, "from": 0, "len": null}),
    );
    assert_eq!(word(&out_bytes_other), "artifacts.no_such_artifact");
    let out_bytes_home = home.call_as(
        &outsider,
        &home.place,
        "artifacts.read",
        json!({"artifact": artifact(&file), "version": version, "from": 0, "len": null}),
    );
    assert_eq!(word(&out_bytes_home), "grant.missing_power");

    // Loss A1: a reader who may read the theme's place but lacks artifacts.read at the picture's place
    // is handed no file, version, place, or bytes (the judge's own rule for artifacts.read).
    let no_art_read = home.by(&themes_only, "themes.read", of(&harbour));
    assert!(no_art_read["avatars"].as_array().unwrap().is_empty());
    assert!(!no_art_read.to_string().contains(text(&file)));
    let no_art_worn = home.by(&themes_only, "themes.worn", json!({}));
    assert!(face_for(&no_art_worn, &wren.id).is_none());
    assert!(!no_art_worn.to_string().contains(text(&file)));
    let no_art_bytes = home.call_as(
        &themes_only,
        &home.place,
        "artifacts.read",
        json!({"artifact": artifact(&file), "version": version, "from": 0, "len": null}),
    );
    assert_eq!(word(&no_art_bytes), "grant.missing_power");
}

#[test]
fn an_erased_picture_hands_no_face_and_the_fallback_shows() {
    let home = Home::with(&PACKS);
    home.never_ask();
    let [wren, finch] = members(&home, ["wren", "finch"]);

    // Own face in people.read (final fallback).
    home.by(&wren, "people.set_own_face", json!({"face": 55}));

    // Lower layer (harbour) has a number avatar for wren.
    let harbour = register(&home, &home.place, "harbour", json!({"ink": "foam"}));
    let low_av = add_avatar(&home, &wren, &harbour, wren.id.clone(), json!(4), "low-cap");

    // Higher layer (orchard) has a backup number avatar AND a picked picture avatar.
    let orchard = register(&home, &home.place, "orchard", json!({"ink": "plum"}));
    let backup_av = add_avatar(&home, &wren, &orchard, wren.id.clone(), json!(8), "backup");
    let (pic1, ver1) = upload(
        &home,
        &wren,
        &home.place,
        "pic1.png",
        b"\x89PNG\r\n\x1a\nfirst portrait to erase",
    );
    let pic_av1 = add_avatar(
        &home,
        &wren,
        &orchard,
        wren.id.clone(),
        json!({"file": pic1, "version": ver1}),
        "portrait-1",
    );
    home.by(
        &wren,
        "themes.avatar.pick",
        json!({"theme": orchard, "who": wren.id, "avatar": pic_av1}),
    );

    home.owner("themes.place.wear", of(&harbour));
    home.owner("themes.place.wear", of(&orchard));

    let before = home.by(&finch, "themes.worn", json!({}));
    assert_eq!(face_for(&before, &wren.id).unwrap()["avatar"], pic_av1);
    assert_eq!(face_for(&before, &wren.id).unwrap()["face"]["file"], pic1);

    // Loss A5: erasing pic1 is never held back by pic_av1 naming it.
    home.owner_at(&home.place, "memory.erase", artifact(&pic1));

    // Fallback 1: wren's other avatar in orchard shows, and pic_av1 hands no face in themes.read.
    let after1 = home.by(&finch, "themes.worn", json!({}));
    let shown1 = face_for(&after1, &wren.id).expect("other avatar in orchard");
    assert_eq!(shown1["avatar"], backup_av);
    assert_eq!(shown1["theme"], orchard);
    assert_eq!(shown1["face"], json!(8));
    let orchard_read = home.by(&finch, "themes.read", of(&orchard));
    assert_eq!(orchard_read["avatars"].as_array().unwrap().len(), 1);
    assert_eq!(orchard_read["avatars"][0]["avatar"], backup_av);

    // Remove backup_av and add a second picture avatar in orchard, then erase pic2 -> falls back to lower layer.
    home.by(&wren, "themes.avatar.remove", json!({"avatar": backup_av}));
    let (pic2, ver2) = upload(
        &home,
        &wren,
        &home.place,
        "pic2.png",
        b"\x89PNG\r\n\x1a\nsecond portrait to erase",
    );
    let _pic_av2 = add_avatar(
        &home,
        &wren,
        &orchard,
        wren.id.clone(),
        json!({"file": pic2, "version": ver2}),
        "portrait-2",
    );
    home.owner_at(&home.place, "memory.erase", artifact(&pic2));
    let after2 = home.by(&finch, "themes.worn", json!({}));
    let shown2 = face_for(&after2, &wren.id).expect("falls back to harbour");
    assert_eq!(shown2["avatar"], low_av);
    assert_eq!(shown2["theme"], harbour);
    assert_eq!(shown2["face"], json!(4));

    // Remove low_av -> falls back to no entry in themes.worn, so wren keeps people.read's face (55).
    home.by(&wren, "themes.avatar.remove", json!({"avatar": low_av}));
    let after3 = home.by(&finch, "themes.worn", json!({}));
    assert!(face_for(&after3, &wren.id).is_none());
    let roster = home.by(&finch, "people.read", Value::Null);
    assert_eq!(people_face_of(&roster, &wren.id), Some(&json!(55)));
}

#[test]
fn the_three_stock_themes_are_listed_beside_default_with_their_look_and_style() {
    let home = Home::with(&PACKS);
    let listed = home.owner("themes.list", json!({}));
    let themes = listed["themes"].as_array().expect("themes list");
    assert_eq!(themes.len(), 4, "four stock themes: {themes:?}");

    let expected = [
        ("default", json!({}), ""),
        (
            "Tea paper",
            json!({
                "ground.day": "#FFFEF9",
                "raised.day": "#FFFFFF",
                "ink.day": "#1E2433",
                "line.day": "#E6E0D2",
                "accent.day": "#1E2433",
                "on-accent.day": "#FFFEF9"
            }),
            "a picture book painted in gouache on warm cream paper, soft edges, quiet colours, a little grain",
        ),
        (
            "Harbour night",
            json!({
                "ground.night": "#14202B",
                "raised.night": "#1B2B38",
                "ink.night": "#E6EDF2",
                "quiet.night": "#A9B8C4",
                "line.night": "#2C3E4D",
                "accent.night": "#E2A23B",
                "on-accent.night": "#14202B",
                "accent.day": "#1F4E79",
                "on-accent.day": "#FFFFFF"
            }),
            "a harbour at night in ink and watercolour, deep blue, one warm lamp, calm water",
        ),
        (
            "Winter",
            json!({
                "accent.day": "#1D3557",
                "on-accent.day": "#FFF8E7",
                "accent.night": "#E8C468",
                "on-accent.night": "#1B1815",
                "corner": "10"
            }),
            "the same figure in a red knitted winter hat with a white bobble, light snow falling, picture-book gouache",
        ),
    ];

    for (index, (name, look, style)) in expected.into_iter().enumerate() {
        let theme = &themes[index];
        assert_eq!(theme["name"], name);
        assert_eq!(theme["stock"], true);
        assert_eq!(theme["maker"], Value::Null);
        assert_eq!(theme["place"], Value::Null);
        assert_eq!(theme["withdrawn"], false);
        assert_eq!(theme["look"], look);
        assert_eq!(theme["style"], style);
        assert_eq!(theme["avatars"], json!([]));
    }
}

/// Loss A4: adding an avatar backed by a held picture file never stamps that file's readers onto
/// the theme, avatar, pick, or person row; non-holders still read the theme and fall back, while
/// receiving no file/version/place/bytes of the held picture (Loss A1).
#[test]
fn a_held_picture_taints_no_theme_or_avatar_row_and_is_withheld_from_others() {
    let mut home = Home::with(&PACKS);
    home.never_ask();
    let [wren, finch] = members(&home, ["wren", "finch"]);
    let harbour = register(&home, &home.place, "harbour", json!({"ink": "foam"}));
    home.owner("themes.place.wear", of(&harbour));

    let num_av = add_avatar(&home, &wren, &harbour, wren.id.clone(), json!(7), "plain");
    let held_bytes = b"\x89PNG\r\n\x1a\nwren held portrait bytes";
    let (held_file, held_ver) = upload(&home, &wren, &home.place, "held.png", held_bytes);

    // Narrow the uploaded picture's file and version rows to wren alone (a held picture).
    let wren_id: Id = read(&wren.id);
    let file_id: Id = read(&held_file);
    let file_key = RowKey::by_id(TABLE_ENTITY, file_id);
    let version_key = RowKey::new(
        Name::new("artifacts.version"),
        [
            file_id.to_stored().as_slice(),
            b"/v/",
            &held_ver.to_be_bytes(),
        ]
        .concat(),
    );
    home.stop();
    {
        let (store, mut writer) = home.machine.closed_store_with_writer();
        let snap = store.snapshot();
        let held = Some(Readers::named([wren_id]));
        let ops: Vec<Op> = [file_key.clone(), version_key.clone()]
            .into_iter()
            .map(|key| {
                let row = snap.get(&key).expect("uploaded artifact row stands");
                Op::Put {
                    key,
                    row: Row {
                        readers: held.clone(),
                        ..row
                    },
                }
            })
            .collect();
        writer
            .apply(Change {
                expects: Vec::new(),
                ops,
            })
            .expect("held readers stamped on artifact rows");
    }
    home.open();

    // Wren adds an avatar naming the held picture and picks it.
    let held_av = add_avatar(
        &home,
        &wren,
        &harbour,
        wren.id.clone(),
        json!({"file": held_file, "version": held_ver}),
        "secret-hat",
    );
    home.by(
        &wren,
        "themes.avatar.pick",
        json!({"theme": harbour, "who": wren.id, "avatar": held_av}),
    );

    // Wren (holder) sees the held picture avatar and reads its bytes.
    let wren_worn = home.by(&wren, "themes.worn", json!({}));
    let wren_face = face_for(&wren_worn, &wren.id).expect("wren sees held avatar");
    assert_eq!(wren_face["avatar"], held_av);
    assert_eq!(wren_face["face"]["file"], held_file);
    let wren_bytes: Vec<u8> = read(
        &output(home.call_as(
            &wren,
            &wren_face["face"]["place"],
            "artifacts.read",
            json!({
                "artifact": artifact(&wren_face["face"]["file"]),
                "version": wren_face["face"]["version"],
                "from": 0,
                "len": null,
            }),
        ))["bytes"],
    );
    assert_eq!(wren_bytes, held_bytes);
    let finch_held_read = home.call_as(
        &finch,
        &home.place,
        "artifacts.read",
        json!({
            "artifact": artifact(&held_file),
            "version": held_ver,
            "from": 0,
            "len": null,
        }),
    );
    assert_eq!(word(&finch_held_read), "artifacts.no_such_artifact");

    // Finch (non-holder) still reads harbour and gets wren's fallback number avatar, with zero leak of held_file.
    let finch_read = home.by(&finch, "themes.read", of(&harbour));
    assert_eq!(finch_read["avatars"].as_array().unwrap().len(), 1);
    assert_eq!(finch_read["avatars"][0]["avatar"], num_av);
    assert!(!finch_read.to_string().contains(text(&held_file)));
    let finch_worn = home.by(&finch, "themes.worn", json!({}));
    let finch_face = face_for(&finch_worn, &wren.id).expect("finch sees fallback");
    assert_eq!(finch_face["avatar"], num_av);
    assert_eq!(finch_face["face"], json!(7));
    assert!(!finch_worn.to_string().contains(text(&held_file)));

    // Verify directly in the store that no theme, sheet, avatar, pick, or person row was tainted.
    home.stop();
    {
        let store = home.machine.closed_store();
        let snap = store.snapshot();
        let harbour_id: Id = read(&harbour);
        let theme_row = snap
            .get(&RowKey::by_id(TABLE_ENTITY, harbour_id))
            .expect("theme entity");
        assert_eq!(theme_row.readers, None, "theme entity must not be tainted");
        let person_row = snap
            .get(&RowKey::by_id(TABLE_ENTITY, wren_id))
            .expect("person entity");
        assert_eq!(
            person_row.readers, None,
            "person entity must not be tainted"
        );
        for table in ["themes.sheet", "themes.avatar", "themes.pick"] {
            for (_, row) in snap.scan(&Name::new(table), b"") {
                assert_eq!(
                    row.readers, None,
                    "row of {table} must not inherit held picture's readers"
                );
            }
        }
    }
    home.open();
}

mod fix_hold {
    use core_gate::commit::words::{HELD_FLOOR_NARROWS_SHARED_ROW, HELD_FLOOR_NOT_CARRIED};
    use core_gate::effect::{IntentRow, LookUp, OutsidePort, SendOutcome};
    use core_pack::{PackState, grant_counts, read_row};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::decls::grant::{GrantKind, Reach, pack_holder, powers, roles};
    use core_pack_api::rows::readers::Readers;
    use core_pack_api::rows::scope::Place;
    use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
    use core_pack_api::{
        ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, InnerCall, Pin, PortCall, PortDecl, PortOperation,
        Reach as PortReach, RolePreset, Undo, VerbDecl, Version,
    };
    use core_people::acts::{BIND_COMPANION, BindCompanionArgs};
    use pack_artifacts::forms::{Upload, Uploaded};
    use pack_artifacts::{file_key, verbs as artifacts, version_key};
    use proofs_host::{Build, LetIn, Vault, decode, frame, refused};
    use serde::Serialize;
    use std::sync::Arc;

    const PEOPLE_READ: Name = Name::new("people.read");
    const TABLE_INTENT: Name = Name::new("gate.intent");
    const ROSTER: Name = Name::new("placeprobe.roster");
    const PROBE: Name = Name::new("placeprobe");
    const PROBE_EFFECT: Name = Name::new("placeprobe.rows");
    const PROBE_KIND: Name = Name::new("placeprobe.copied");
    const PROBE_COPY: Name = Name::new("placeprobe.copy_place");
    const PROBE_WRITE_PLAIN: Name = Name::new("placeprobe.write_plain");
    const PROBE_SEND: Name = Name::new("placeprobe.send_place");
    const PROBE_READ_PLACE: Name = Name::new("placeprobe.read_place");
    const PROBE_NEST_SEND: Name = Name::new("placeprobe.nest_and_send");
    const PROBE_SEND_ONLY: Name = Name::new("placeprobe.send_only");
    const PROBE_READ_THEN_SEND: Name = Name::new("placeprobe.call_read_then_send");
    const PROBE_READ_THEN_NEST_SEND: Name = Name::new("placeprobe.call_read_then_nest_send");
    const PROBE_PORT: Name = Name::new("placeprobe.exit");
    const PROBE_OP: Name = Name::new("placeprobe.exit.send");
    const PROBE_FORM: Name = Name::new("placeprobe.form");

    struct SinkPort;

    impl OutsidePort for SinkPort {
        fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
            SendOutcome::Sent { answer: Vec::new() }
        }

        fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
            LookUp::NotThere
        }
    }

    struct Probe(Declaration);

    fn declaration(version: Version) -> Declaration {
        let mut d = Declaration::new(PROBE, version);
        d.body = BodyForm::Compiled;
        d.kinds = vec![
            KindDecl::new(PROBE_KIND, PROBE_KIND, Shape::Table)
                .both_stand()
                .read_by(ReaderRule::AnyoneInThePlace),
        ];
        d.effects = vec![EffectDecl {
            name: PROBE_EFFECT,
            guarded: false,
        }];
        let mut op = PortOperation::new(PROBE_OP, PortReach::EffectOutside, PROBE_FORM, PROBE_FORM);
        op.look_up = true;
        op.safe_to_repeat = true;
        d.ports_offered = vec![PortDecl::new(PROBE_PORT, PROBE_FORM, PROBE_FORM).with(op)];
        let write = |name| {
            VerbDecl::write(
                name,
                PROBE_FORM,
                PROBE_FORM,
                REVERSIBLE_WORK,
                Undo::OneWay,
                &[PROBE_EFFECT],
            )
        };
        d.verbs = vec![
            write(PROBE_COPY),
            write(PROBE_WRITE_PLAIN),
            write(PROBE_SEND).calling(PROBE_PORT, PROBE_OP),
            VerbDecl::read(PROBE_READ_PLACE, PROBE_FORM, PROBE_FORM),
            write(PROBE_NEST_SEND),
            write(PROBE_SEND_ONLY).calling(PROBE_PORT, PROBE_OP),
            write(PROBE_READ_THEN_SEND).calling(PROBE_PORT, PROBE_OP),
            write(PROBE_READ_THEN_NEST_SEND),
            VerbDecl::read(ROSTER, PROBE_FORM, PROBE_FORM),
        ];
        // Neither artifacts.read nor people.read is implicit in the caller's membership.
        d.grant_asked.powers = [powers::READ, PROBE_READ_PLACE, PROBE_SEND_ONLY]
            .into_iter()
            .collect();
        d.words.role_presets = vec![RolePreset {
            role: roles::MEMBER,
            powers: d.verbs.iter().map(|v| v.name.clone()).collect(),
        }];
        d
    }

    fn encode(value: &impl Serialize) -> Vec<u8> {
        postcard::to_allocvec(value).unwrap()
    }

    // The file and version supplied by the caller. The place must come from CoreCalls.
    type Picture = (Id, u64);

    impl CompiledBody for Probe {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(
            &self,
            verb: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let args = decode::<core_pack_api::ActInput>(input).args;
            let read = |(file, version): Picture| core.artifact_file_place(file, version);
            let require = |place: Option<Place>| {
                place.ok_or_else(|| Refusal::new(Name::new("placeprobe.missing"), "no place"))
            };
            let send = |bytes: &[u8]| {
                core.call_port(&PortCall::new(PROBE_PORT, PROBE_OP), bytes, None)
                    .journalled()
            };
            let mut answer = Answer::default();
            if *verb == ROSTER {
                let (person, agent): (Id, Id) = decode(&args);
                answer.output = encode(&(core.person_is_in(person), core.companion_of(agent)));
            } else if *verb == PROBE_READ_PLACE {
                answer.output = encode(&read(decode(&args)));
            } else if *verb == PROBE_COPY || *verb == PROBE_WRITE_PLAIN {
                let (tag, picture): (String, Picture) = decode(&args);
                let key = RowKey::new(PROBE_KIND, tag.into_bytes());
                let _ = view.get(&key);
                answer.output = if *verb == PROBE_COPY {
                    encode(&require(read(picture))?)
                } else {
                    encode(&true)
                };
                answer.batch =
                    Batch::new().put(Draft::new(key, PROBE_KIND, cx.place, answer.output.clone()));
            } else if *verb == PROBE_SEND_ONLY {
                send(&args)?;
            } else if *verb == PROBE_SEND {
                answer.output = encode(&require(read(decode(&args)))?);
                send(&answer.output)?;
            } else {
                let (inner, input) = if *verb == PROBE_NEST_SEND {
                    answer.output = encode(&require(read(decode(&args)))?);
                    (PROBE_SEND_ONLY, frame(answer.output.clone()))
                } else {
                    assert!(*verb == PROBE_READ_THEN_SEND || *verb == PROBE_READ_THEN_NEST_SEND);
                    (PROBE_READ_PLACE, frame(args))
                };
                match core.call_verb(&inner, &input) {
                    InnerCall::Done(bytes) if inner == PROBE_READ_PLACE => {
                        answer.output = encode(&require(decode(&bytes))?);
                        if *verb == PROBE_READ_THEN_NEST_SEND {
                            match core.call_verb(&PROBE_SEND_ONLY, &frame(answer.output.clone())) {
                                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                                InnerCall::Refused(r) => return Err(r),
                                InnerCall::Held(h) => answer.waits_on = Some(h),
                            }
                        } else {
                            send(&answer.output)?;
                        }
                    }
                    InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                    InnerCall::Refused(r) => return Err(r),
                    InnerCall::Held(h) => answer.waits_on = Some(h),
                }
            }
            Ok(answer)
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn build(d: &Declaration) -> Build {
        Build::default()
            .with_pack(pack_artifacts::declaration(), pack_artifacts::body())
            .with_pack(d.clone(), Probe(d.clone()))
            .with_outside(PROBE_PORT, Arc::new(SinkPort))
    }

    fn setup() -> (Vault, Place, LetIn) {
        let d = declaration(Version::new(0, 1, 0));
        let mut vault = Vault::open(build(&d));
        vault.never_ask_for_reversible_work();
        vault.install(&pack_artifacts::declaration());
        vault.install(&d);
        let place = Place::whole_world(Id::of(Purpose::new("avatars.fix_hold"), &[b"lagoon"]));
        let wren = vault.let_in("wren", Some(place));
        (vault, place, wren)
    }

    fn picture(vault: &mut Vault, wren: &LetIn, place: Place, name: &str, held: bool) -> Picture {
        let upload = Upload {
            file: None,
            name: name.to_owned(),
            media_type: "image/png".into(),
            bytes: [b"\x89PNG\r\n\x1a\n".as_slice(), name.as_bytes()].concat(),
            fork_from: None,
            made_from: None,
        };
        let Uploaded { file, version, .. } =
            vault.done_by(Some(wren.key), artifacts::UPLOAD, &upload, place);
        if held {
            vault.hold_rows(
                &[file_key(file), version_key(file, version)],
                Readers::named([wren.person.0]),
            );
        }
        (file, version)
    }

    fn upgrade_and_give(vault: &mut Vault, power: Name) -> proofs_host::GrantId {
        let v2 = declaration(Version::new(0, 2, 0));
        vault.build = build(&v2);
        vault.reopen();
        vault.accept_upgrade(&v2);
        vault.tick_after(100);
        vault.give_of_kind(
            pack_holder(&PROBE),
            None,
            &[power],
            Reach::Vault,
            GrantKind::Ordinary,
        )
    }

    fn make_inert(vault: &mut Vault, grant: proofs_host::GrantId) {
        let v1 = declaration(Version::new(0, 1, 0));
        vault.bind_grant_to_hash(&PROBE, v1.content_hash(), grant);
        let (_, row) = read_row(&vault.host().gate().store_snapshot(), &PROBE)
            .unwrap()
            .unwrap();
        assert_eq!(row.state, PackState::Active);
        assert!(!grant_counts(&row, grant.0));
    }

    #[test]
    fn a_write_verb_that_reads_a_held_files_place_writes_it_only_under_its_floor() {
        let (mut vault, place, wren) = setup();
        vault.give(pack_holder(&PROBE), None, &[artifacts::READ], Reach::Vault);
        let held = picture(&mut vault, &wren, place, "portrait.png", true);
        let got: Place = vault.done_by(Some(wren.key), PROBE_COPY, &("copied", held), place);
        assert_eq!(got, place);
        let row = vault
            .host()
            .gate()
            .store_snapshot()
            .get(&RowKey::new(PROBE_KIND, b"copied".to_vec()))
            .unwrap();
        assert_eq!(decode::<Place>(&row.body), place);
        assert_eq!(row.readers, Some(Readers::named([wren.person.0])));

        // A shared row cannot be narrowed by a rewrite.
        let shared = ("shared", held);
        let _: bool = vault.done_by(Some(wren.key), PROBE_WRITE_PLAIN, &shared, place);
        let rewrite = vault.call_as(&wren.key, PROBE_COPY, &shared, place);
        assert_eq!(refused(rewrite).word, HELD_FLOOR_NARROWS_SHARED_ROW);
    }

    #[test]
    fn a_place_read_through_the_helper_is_not_carried_out_of_the_vault() {
        let (mut vault, place, wren) = setup();
        vault.give(pack_holder(&PROBE), None, &[artifacts::READ], Reach::Vault);
        let held = picture(&mut vault, &wren, place, "held.png", true);
        let standing = picture(&mut vault, &wren, place, "standing.png", false);
        // Direct send, read inside a write, handing to a nested sender, and relayed read -> nested send.
        for verb in [
            PROBE_SEND,
            PROBE_READ_THEN_SEND,
            PROBE_NEST_SEND,
            PROBE_READ_THEN_NEST_SEND,
        ] {
            let sent = vault.call_as(&wren.key, verb, &held, place);
            assert_eq!(refused(sent).word, HELD_FLOOR_NOT_CARRIED);
        }

        // Both revisions reach a permitted send, even through Origin::Nested::read.
        for (start, sender) in [(PROBE_SEND, PROBE_SEND), (PROBE_NEST_SEND, PROBE_SEND_ONLY)] {
            let sent: Place = vault.done_by(Some(wren.key), start, &standing, place);
            assert_eq!(sent, place);
            let snap = vault.host().gate().store_snapshot();
            let intent = snap
                .scan(&TABLE_INTENT, b"")
                .into_iter()
                .filter_map(|(_, row)| row.read_in_form::<IntentRow>().ok())
                .find(|i| i.verb == sender)
                .expect("standing picture send");
            for key in [file_key(standing.0), version_key(standing.0, standing.1)] {
                let version = snap.get(&key).unwrap().version();
                assert!(intent.read.contains(&(key, version)));
            }
        }
    }

    #[test]
    fn a_pack_with_no_artifacts_grant_learns_no_place_and_cannot_tell_held_from_absent() {
        let (mut vault, place, wren) = setup();
        let held = picture(&mut vault, &wren, place, "held.png", true);
        let standing = picture(&mut vault, &wren, place, "standing.png", false);
        let missing = (Id::of(Purpose::new("avatars.fix_hold"), &[b"absent"]), 1u64);
        let ask = |vault: &mut Vault| -> [Option<Place>; 3] {
            [held, standing, missing]
                .map(|file| vault.done_by(Some(wren.key), PROBE_READ_PLACE, &file, place))
        };
        assert_eq!(ask(&mut vault), [None; 3]);
        let grant = upgrade_and_give(&mut vault, artifacts::READ);
        assert_eq!(ask(&mut vault), [Some(place), Some(place), None]);
        make_inert(&mut vault, grant);
        assert_eq!(ask(&mut vault), [None; 3]);
    }

    fn companion(vault: &mut Vault, name: &str, behind: &LetIn, place: Place) -> Id {
        let agent = vault.let_in_agent(name, Some(place)).person;
        vault.name_agent(agent);
        let _: () = vault.owner(
            BIND_COMPANION,
            &BindCompanionArgs {
                agent,
                behind: behind.person,
            },
            place,
        );
        agent.0
    }

    #[test]
    fn a_pack_without_the_mark_or_people_read_learns_no_member_and_no_companion() {
        let (mut vault, place, wren) = setup();
        let pip = companion(&mut vault, "pip", &wren, place);
        let stranger = Id::of(Purpose::new("avatars.fix_hold"), &[b"stranger"]);
        let ask = |vault: &mut Vault| -> [(bool, Option<Id>); 2] {
            [(wren.person.0, pip), (stranger, stranger)]
                .map(|pair| vault.done_by(Some(wren.key), ROSTER, &pair, place))
        };
        let hidden = (false, None);
        assert_eq!(ask(&mut vault), [hidden; 2]);
        let grant = upgrade_and_give(&mut vault, PEOPLE_READ);
        assert_eq!(ask(&mut vault), [(true, Some(wren.person.0)), hidden]);
        make_inert(&mut vault, grant);
        assert_eq!(ask(&mut vault), [hidden; 2]);
    }

    #[test]
    fn is_companion_of_for_whom_is_gated_by_people_read_and_narrowed_to_for_whom() {
        use pack_themes::forms::{AvatarAddArgs, AvatarRef, Face, RegisterArgs, ThemeRef};
        use pack_themes::{PACK, verbs, words};

        // Removal asks about the binding without a preceding membership check. Wren is neither
        // maker nor Admin, so this exercises the narrower question itself on both bindings.
        let themes = pack_themes::declaration();
        let mut vault =
            Vault::open(Build::default().with_pack(themes.clone(), pack_themes::body()));
        vault.never_ask_for_reversible_work();
        vault.install(&themes);
        let place = Place::whole_world(Id::of(Purpose::new("avatars.fix_hold"), &[b"marsh"]));
        let wren = vault.let_in("wren", Some(place));
        let finch = vault.let_in("finch", Some(place));
        let pip = companion(&mut vault, "pip", &wren, place);
        let twig = companion(&mut vault, "twig", &finch, place);
        let ThemeRef { theme } = vault.owner(
            verbs::REGISTER,
            &RegisterArgs {
                name: "marsh".into(),
                look: Default::default(),
                style: "chalk".into(),
            },
            place,
        );
        let [own, other] = [pip, twig].map(|who| -> AvatarRef {
            vault.owner(
                verbs::AVATAR_ADD,
                &AvatarAddArgs {
                    theme,
                    who: Some(who),
                    face: Face::Number(7),
                    label: "cap".into(),
                },
                place,
            )
        });
        let grant = vault
            .standing_grants()
            .into_iter()
            .find(|g| g.holder == pack_holder(&PACK) && g.powers.contains(&PEOPLE_READ))
            .unwrap();
        let stale = declaration(Version::new(0, 1, 0)).content_hash();
        vault.bind_grant_to_hash(&PACK, stale, grant.id);
        let remove = |vault: &mut Vault, avatar: &AvatarRef| {
            vault.call_as(&wren.key, verbs::AVATAR_REMOVE, avatar, place)
        };
        for avatar in [&own, &other] {
            assert_eq!(refused(remove(&mut vault, avatar)).word, words::NOT_YOURS);
        }
        vault.give(pack_holder(&PACK), None, &[PEOPLE_READ], Reach::Vault);
        assert_eq!(refused(remove(&mut vault, &other)).word, words::NOT_YOURS);
        let removed: AvatarRef = vault.done_by(Some(wren.key), verbs::AVATAR_REMOVE, &own, place);
        assert_eq!(removed, own);
    }
}

#[test]
fn avatar_writes_store_picture_references_without_probing_and_reads_filter_unreadable() {
    let mut home = Home::with(&PACKS);
    home.never_ask();
    let [wren, finch] = members(&home, ["wren", "finch"]);
    let theme = register(&home, &home.place, "harbour", json!({"ink": "foam"}));
    home.owner("themes.place.wear", of(&theme));

    // (a) An erased picture.
    let (erased_file, erased_ver) = upload(
        &home,
        &finch,
        &home.place,
        "erased.png",
        b"\x89PNG\r\n\x1a\nerased cap",
    );
    home.owner_at(&home.place, "memory.erase", artifact(&erased_file));

    // (b) A nonexistent/fabricated (file, version).
    let missing_file = json!(Id::of(
        Purpose::new("avatars.option_a1"),
        &[b"nonexistent-picture"]
    ));
    let missing_ver = 1u64;

    // (c) A held picture narrowed to wren alone (unreadable to finch).
    let (held_file, held_ver) = upload(
        &home,
        &wren,
        &home.place,
        "held.png",
        b"\x89PNG\r\n\x1a\nwren held portrait",
    );
    let wren_id: Id = read(&wren.id);
    let held_file_id: Id = read(&held_file);
    let held_file_key = RowKey::by_id(TABLE_ENTITY, held_file_id);
    let held_ver_key = RowKey::new(
        Name::new("artifacts.version"),
        [
            held_file_id.to_stored().as_slice(),
            b"/v/",
            &held_ver.to_be_bytes(),
        ]
        .concat(),
    );
    home.stop();
    {
        let (store, mut writer) = home.machine.closed_store_with_writer();
        let snap = store.snapshot();
        let held = Some(Readers::named([wren_id]));
        let ops: Vec<Op> = [held_file_key, held_ver_key]
            .into_iter()
            .map(|key| {
                let row = snap.get(&key).expect("uploaded artifact row stands");
                Op::Put {
                    key,
                    row: Row {
                        readers: held.clone(),
                        ..row
                    },
                }
            })
            .collect();
        writer
            .apply(Change {
                expects: Vec::new(),
                ops,
            })
            .expect("held readers stamped on artifact rows");
    }
    home.open();

    // Finch cannot read wren's held picture via artifacts.read.
    let finch_held_read = home.call_as(
        &finch,
        &home.place,
        "artifacts.read",
        json!({
            "artifact": artifact(&held_file),
            "version": held_ver,
            "from": 0,
            "len": null,
        }),
    );
    assert_eq!(word(&finch_held_read), "artifacts.no_such_artifact");

    // Adding and picking avatars for (a) erased, (b) nonexistent, and (c) held-unreadable pictures
    // all succeed with identical normal {avatar} and {theme, who, avatar} responses (no oracle).
    let cases = [
        ("erased", &erased_file, erased_ver),
        ("missing", &missing_file, missing_ver),
        ("held", &held_file, held_ver),
    ];
    let mut added = Vec::new();
    for (label, file, version) in cases {
        let add_out = output(home.call_as(
            &finch,
            &home.place,
            "themes.avatar.add",
            json!({
                "theme": theme,
                "who": finch.id,
                "face": {"file": file, "version": version},
                "label": label,
            }),
        ));
        assert_eq!(
            add_out.as_object().expect("{avatar} object").len(),
            1,
            "{label}: unexpected fields in add output: {add_out}"
        );
        let avatar = add_out["avatar"].clone();
        assert!(avatar.is_string(), "{label}: avatar id string: {add_out}");

        let pick_out = output(home.call_as(
            &finch,
            &home.place,
            "themes.avatar.pick",
            json!({"theme": theme, "who": finch.id, "avatar": avatar}),
        ));
        assert_eq!(
            pick_out,
            json!({"theme": theme, "who": finch.id, "avatar": avatar}),
            "{label}: pick output must be normal {{theme, who, avatar}}"
        );
        added.push((label, avatar));
    }

    // With no readable avatar yet, finch's themes.read and themes.worn filter all three out
    // (falling back to none) and leak neither file ids nor status.
    let finch_read_none = home.by(&finch, "themes.read", of(&theme));
    assert_eq!(finch_read_none["avatars"].as_array().unwrap().len(), 0);
    let finch_worn_none = home.by(&finch, "themes.worn", json!({}));
    assert!(face_for(&finch_worn_none, &finch.id).is_none());
    for payload in [finch_read_none.to_string(), finch_worn_none.to_string()] {
        for hidden in [&erased_file, &missing_file, &held_file] {
            assert!(
                !payload.contains(text(hidden)),
                "leaked file id in {payload}"
            );
        }
        for (_, av) in &added {
            assert!(!payload.contains(text(av)), "leaked avatar id in {payload}");
        }
    }

    // Wren (who holds the held picture) sees only the held avatar; erased and missing are filtered.
    let wren_read = home.by(&wren, "themes.read", of(&theme));
    let wren_avatars = wren_read["avatars"].as_array().unwrap();
    assert_eq!(wren_avatars.len(), 1);
    assert_eq!(wren_avatars[0]["avatar"], added[2].1);
    assert_eq!(wren_avatars[0]["face"]["file"], held_file);
    for hidden in [&erased_file, &missing_file] {
        assert!(!wren_read.to_string().contains(text(hidden)));
    }

    // Add a readable fallback avatar and pick each unreadable avatar again: finch's themes.read
    // and themes.worn always fall back to the readable avatar and leak no hidden file ids.
    let fallback = add_avatar(
        &home,
        &finch,
        &theme,
        finch.id.clone(),
        json!(11),
        "plain-fallback",
    );
    for (label, unreadable_avatar) in &added {
        let pick_out = output(home.call_as(
            &finch,
            &home.place,
            "themes.avatar.pick",
            json!({"theme": theme, "who": finch.id, "avatar": unreadable_avatar}),
        ));
        assert_eq!(
            pick_out,
            json!({"theme": theme, "who": finch.id, "avatar": unreadable_avatar}),
            "{label}: re-pick must succeed normally"
        );
        let finch_read = home.by(&finch, "themes.read", of(&theme));
        assert_eq!(finch_read["avatars"].as_array().unwrap().len(), 1);
        assert_eq!(finch_read["avatars"][0]["avatar"], fallback);
        let finch_worn = home.by(&finch, "themes.worn", json!({}));
        let shown_face = face_for(&finch_worn, &finch.id).expect("fallback avatar shows");
        assert_eq!(shown_face["avatar"], fallback);
        assert_eq!(shown_face["face"], json!(11));
        for payload in [finch_read.to_string(), finch_worn.to_string()] {
            for hidden in [&erased_file, &missing_file, &held_file] {
                assert!(
                    !payload.contains(text(hidden)),
                    "{label}: leaked file id in {payload}"
                );
            }
        }
    }

    // Every themes.avatar and themes.pick row in the store remains untainted (readers == None).
    home.stop();
    {
        let store = home.machine.closed_store();
        let snap = store.snapshot();
        let mut avatar_count = 0usize;
        for (_, row) in snap.scan(&Name::new("themes.avatar"), b"") {
            avatar_count += 1;
            assert_eq!(row.readers, None, "themes.avatar row must stay untainted");
        }
        assert_eq!(avatar_count, 4, "all four avatar rows stored");
        let mut pick_count = 0usize;
        for (_, row) in snap.scan(&Name::new("themes.pick"), b"") {
            pick_count += 1;
            assert_eq!(row.readers, None, "themes.pick row must stay untainted");
        }
        assert_eq!(pick_count, 1, "pick row stored");
    }
    home.open();
}
