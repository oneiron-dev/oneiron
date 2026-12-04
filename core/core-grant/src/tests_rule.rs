//! SEAM-1 and card T1: Grant's rule in the seam's one form says, per kind, which standing it ends,
//! and agrees with the act-by-act answer of `ends_of`; folded through the seam, an act moves the part
//! exactly as Grant's own entry does.

use super::*;
use crate::ends::ends_of;
use crate::pass::PassEndReason;
use crate::role_table::powers;
use crate::rule::{GrantRule, RuleHanded, standing};
use core_rows::act::FoldRule;

#[test]
fn t2_each_kind_of_grant_says_which_standing_it_ends_and_agrees_with_the_act() {
    let g = GrantId::of(&[b"a grant"]);
    let pass = crate::pass::PassId::of(&[b"a pass"]);
    let pact = PactId::of(&[b"a pact"]);
    let ends: Vec<(Name, Vec<u8>)> = vec![
        (act_kinds::TAKE_BACK, payload(&TakeBack { grant: g })),
        (act_kinds::LAPSE, payload(&Lapse { grant: g })),
        (act_kinds::NARROW, payload(&Narrow { grant: g, at: Reach::Vault, removes: set(&[powers::READ]), lower_maxima: BTreeMap::new() })),
        (act_kinds::PASS_TAKE_BACK, payload(&PassTakeBack { pass })),
        (act_kinds::PASS_END, payload(&PassEnd { pass, reason: PassEndReason::RanOut })),
        (act_kinds::GUEST_TAKE_BACK, payload(&GuestTakeBack { pact, grant: g })),
        (act_kinds::PACT_END, payload(&PactEnd { pact })),
        (act_kinds::PACT_END_V2, payload(&crate::pact::PactEndV2 { peer_vault: pact.0, ending: core_decls::grant::PactEnding { pact, kind: core_decls::grant::PactEndKind::Dissolve }, proof: None })),
    ];
    for (kind, bytes) in &ends {
        let said = GrantRule.ends(kind);
        assert!(said.is_some(), "{kind} ends a standing");
        assert_eq!(ends_of(kind, bytes).map(|e| e.standing()), said, "{kind}: the seam and the act agree");
    }
    for kind in GrantRule.kinds() {
        if !ends.iter().any(|(k, _)| k == kind) {
            assert_eq!(GrantRule.ends(kind), None, "{kind} takes no standing away");
        }
    }
    assert_eq!(GrantRule.ends(&act_kinds::TAKE_BACK), Some(standing::GRANT));
    // The one exception: an end with the other Owner's proof ends the pact only once the pact is read under terms
    // that name its key, so its payload alone ends nothing.
    let proof = crate::pact::PactEndProof { proof: core_decls::grant::PactProof { vault: pact.0, signature: vec![0; 4] }, key: vec![0; 4] };
    let ending = core_decls::grant::PactEnding { pact, kind: core_decls::grant::PactEndKind::Dissolve };
    let theirs = payload(&crate::pact::PactEndV2 { peer_vault: pact.0, ending, proof: Some(proof) });
    assert_eq!(ends_of(&act_kinds::PACT_END_V2, &theirs), None, "the other Owner's end is read with the pact");
}

#[test]
fn t1_an_act_folded_through_the_seam_moves_the_part_as_grants_own_entry_does() {
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let g = Give { holder: bob, role: None, powers: set(&[powers::INVITE]), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
    let act = v.sign("alice", act_kinds::GIVE, payload(&g), vec![v.root]);
    v.ancestry.add(&act);
    let history = v.ancestry.ancestors(&act.id());
    let proves = SignerProves::Person { actor: v.person("alice"), by: ProvedBy::OwnKey, owner_grade: true };
    let chain = no_chain();
    let handed = Handed { people: &v.people, role_table: &v.table, chain: &chain, history: &history, rooting: Rooting::None };
    let mut through_seam = v.part.clone();
    let parts = act.parts().expect("a signed act verifies");
    GrantRule.fold_act(&mut through_seam, &parts, &RuleHanded { proves: &proves, handed }).expect("the give folds through the seam");
    let mut own = v.part.clone();
    fold_act_proved(&mut own, &act, &proves, &handed).expect("the give folds");
    assert_eq!(through_seam, own);
    assert_eq!(through_seam.standing_of(&bob).len(), 1);
}
