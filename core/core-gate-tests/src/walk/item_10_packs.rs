use super::bench::*;
use super::test_pack::{self, PACK, WRITE};
use crate::core_body::part_a::pack::{CatalogueAnswer, CatalogueListing, Nothing, VerbListed, VerdictArgs, RECORD_VERDICT};
use crate::open::Start;
use core_decls::setting::{SlotValue, Value};
use core_pack::PackState;

#[test]
fn item_10_a_candidate_is_made_active_by_the_verdict_of_its_test_run() {
    let hold = SlotValue {
        key: core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS,
        place: core_setting::SettingPlace::Vault,
        value: Value::Bool(true),
    };
    for passed in [true, false] {
        let folders = Folders::new();
        let notes = test_pack::notes();
        let declaration = notes.0.clone();
        let mut gate = with_pack(&folders, Start::OwnersKey, notes, at(1_000));
        let me = owner(&gate);
        done(call(&mut gate, me, "hold code", "setting.set", &hold, vault_place(), at(7_050)));
        let installed: CatalogueAnswer = done_as(call_raw(
            &mut gate, me, "install", "pack.install", declaration.encode(), vault_place(), at(7_100),
        ));
        assert_eq!(installed.row.unwrap().state, PackState::Candidate);
        let wrong = VerdictArgs { pack: PACK, hash: test_pack::paid().0.content_hash(), passed };
        let refused_wrong = call(&mut gate, me, "wrong hash", RECORD_VERDICT.as_str(), &wrong, vault_place(), at(7_110));
        assert_eq!(word(refused_wrong), core_pack::words::VERDICT_FOR_OTHER_HASH);

        let verdict = VerdictArgs { hash: declaration.content_hash(), ..wrong };
        let tested: CatalogueAnswer = done_as(call(
            &mut gate, me, "verdict", RECORD_VERDICT.as_str(), &verdict, vault_place(), at(7_120),
        ));
        let row = tested.row.unwrap();
        let answer = call(&mut gate, me, "write", WRITE.as_str(), &"a tested note", home(), at(7_200));
        if passed {
            assert_eq!(row.state, PackState::Active);
            assert!(row.verdict.unwrap().passed);
            assert_eq!(done(answer).0, b"written");
        } else {
            assert_eq!(row.state, PackState::RefusedCandidate);
            refused(answer);
        }
    }
}

/// TRIAL[gate-g6-6] needs a catalogue of bodies on other machines before a call can be passed on.
#[test]
#[ignore = "GAP: no module keeps which bodies another machine has, and passing an act on is not built (gate-g6-6); the listings say only what runs here"]
fn item_10_the_vault_tells_an_agent_what_it_can_call_on_another_machine() {
    let f = Folders::new();
    let mut gate = with_pack(&f, Start::OwnersKey, test_pack::notes(), at(1_000));
    let me = owner(&gate);
    let listing: CatalogueListing = done_as(call(&mut gate, me, "catalogue", "pack.list_catalogue", &Nothing, vault_place(), at(7_000)));
    let core = listing.packs.iter().find(|p| p.name == core_pack::CORE).expect("the core");
    assert!(matches!(core.here, Some(_)), "the listing says where each pack runs");
    let elsewhere: Vec<VerbListed> = done_as(call(&mut gate, me, "elsewhere", "pack.list_verbs_elsewhere", &Nothing, vault_place(), at(7_000)));
    assert!(elsewhere.is_empty());
}
