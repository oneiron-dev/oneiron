//! The tier policy runs as a program at a home (objective 52): the real program with its Code Mode runner, and the
//! packs `codemode` and `storage` installed by their names. The dry verb runs the shipped policy,
//! `src/policies/by_last_use.js`, over a page of stand-in things through `codemode.view`, and says the tier it names.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use core_pack_api::tier_of::{Asked, Space, Spot, Thing};
use pack_storage_tiers::forms::{Move, Preview, PreviewAsked};
use pack_storage_tiers::tiers::{COOL, HOT, Tiers, WARM};
use proofs_host::program::{Home, read};
use proofs_host::tier_of::stand_in;

#[test]
fn the_shipped_policy_runs_through_code_mode_and_names_the_tier_at_a_home() {
    let home = Home::with(&["codemode", "storage"]);
    let place = Place::whole_world(Id::of(Purpose::new("storage.home_test"), &[b"home"]));
    let at = |tier| Tiers::shipped().pairs(tier, false);
    let film = Thing {
        file: true,
        ..stand_in("notes.file", "film", 8 << 20, 200, at(WARM), place)
    };
    let today = stand_in("notes.record", "today", 64 << 10, 0, at(HOT), place);
    let page = Asked {
        things: vec![film.clone(), today],
        spaces: vec![
            Space {
                spot: Spot::Memory,
                size: 1 << 30,
                fill: 1 << 20,
            },
            Space {
                spot: Spot::Folder,
                size: 1 << 40,
                fill: 1 << 20,
            },
        ],
    };
    let asked = PreviewAsked {
        page,
        policy: None,
        pins: None,
    };
    let args = serde_json::to_value(&asked).expect("the page as JSON");
    let preview: Preview = read(&home.owner("storage.preview", args));
    assert_eq!(preview.failed, None, "{preview:?}");
    let cool = Move {
        key: film.key,
        from: Some(WARM.into()),
        to: COOL.into(),
        pairs: at(COOL),
    };
    assert_eq!(preview.moves, [cool]);
}
