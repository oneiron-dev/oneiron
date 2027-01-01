use super::*;
use crate::ends::ends_of;
use crate::pass::PassEndReason;
use crate::role_table::powers;
use crate::rule::{GrantRule, standing};
use core_rows::act::FoldRule;

#[test]
fn t2_each_kind_of_grant_says_which_standing_it_ends_and_agrees_with_the_act() {
    let g = GrantId::of(&[b"a grant"]);
    let pass = crate::pass::PassId::of(&[b"a pass"]);
    let pact = PactId::of(&[b"a pact"]);
    let ending = core_decls::grant::PactEnding { pact, kind: core_decls::grant::PactEndKind::Dissolve };
    let end = |proof| payload(&crate::pact::PactEndV2 { peer_vault: pact.0, ending: ending.clone(), proof });
    let ends = [
        (act_kinds::TAKE_BACK, payload(&TakeBack { grant: g })),
        (act_kinds::LAPSE, payload(&Lapse { grant: g })),
        (act_kinds::NARROW, payload(&Narrow { grant: g, at: Reach::Vault, removes: set(&[powers::READ]), lower_maxima: BTreeMap::new() })),
        (act_kinds::PASS_TAKE_BACK, payload(&PassTakeBack { pass })),
        (act_kinds::PASS_END, payload(&PassEnd { pass, reason: PassEndReason::RanOut })),
        (act_kinds::GUEST_TAKE_BACK, payload(&GuestTakeBack { pact, grant: g })),
        (act_kinds::PACT_END, payload(&PactEnd { pact })),
        (act_kinds::PACT_END_V2, end(None)),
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
    let theirs = end(Some(proof));
    assert_eq!(ends_of(&act_kinds::PACT_END_V2, &theirs), None, "the other Owner's end is read with the pact");
}
