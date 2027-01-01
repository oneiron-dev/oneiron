//! The Gate calls `holder_went_out` alongside People's put-out.

use super::*;
use crate::ends::EndCause;
use crate::fold::holder_went_out;
use core_people::acts::{KIND_PERSON_LET_BACK_IN, KIND_PERSON_PUT_OUT, LetBackIn, PutOut, PutOutHow};

impl HostedVault {
    fn owner_action(&mut self, draft: ActDraft) -> SignedAct {
        let owner = core_people::Handed {
            power: core_people::Power::Holds, signer_is_owner: Some(true),
            ..core_people::Handed::new(self.rooting, Moment(0))
        };
        self.people_act(self.host, draft, &owner)
    }

    fn put_out(&mut self, person: PersonId) {
        let out = self.owner_action(ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person, how: PutOutHow::Remove }));
        holder_went_out(&mut self.part, person, Some(out.id()));
    }
    fn state_of(&self, act: &SignedAct) -> GrantState {
        self.part.grant(&grant_of(act)).expect("given").1
    }
}

#[test]
fn a_put_out_ends_the_holders_grants_and_a_let_back_in_brings_none_back() {
    let mut v = HostedVault::new();
    let host = v.host;
    let dana = PersonId::of(&[b"dana"]);
    v.people.admit(dana, PersonKind::Human);
    let holder = Holder::person(dana);
    let before = v.give_act(&host, holder, &[powers::READ]);
    v.fold_handed(&before).expect("the give folds");
    let own_data = OwnDataGive { holder, powers: set(&[powers::READ]), reach: Reach::Vault };
    let yes = v.sign_draft(&host, ActDraft::of(act_kinds::OWN_DATA_GIVE, &own_data));
    v.fold_handed(&yes).expect("the yes over the first person's own data folds");
    let yes = grant_of(&yes);
    // A give on a branch that has not seen the put-out below.
    let branch = v.tip.clone();
    v.put_out(dana);
    let after_put_out = v.tip.clone();
    v.tip = branch;
    let unseen = v.give_act(&host, holder, &[powers::WORK]);
    v.tip = after_put_out.into_iter().chain([unseen.id()]).collect();
    v.fold_handed(&unseen).expect("the give folds");
    let ended = |v: &HostedVault| [v.state_of(&before), v.state_of(&unseen)];
    assert_eq!(ended(&v), [GrantState::Ended; 2]);
    assert_eq!(v.part.grant(&grant_of(&unseen)).unwrap().0.holder, holder);
    v.owner_action(ActDraft::of(KIND_PERSON_LET_BACK_IN, &LetBackIn { person: dana }));
    assert!(v.people.is_in(&dana), "she is let back in");
    assert_eq!(ended(&v), [GrantState::Ended; 2]);
    assert_eq!(v.part.own_data_grant(&yes).map(|(_, s)| s), Some(GrantState::Ended), "and her yes over another's data");
    let judged = |v: &HostedVault, power: &Name| judge(&Holder::person(dana), power, &Reach::Vault, &v.part, &v.table, &v.people, &no_chain(), Moment(50));
    assert!(!judged(&v, &powers::READ).is_yes(), "she holds nothing she held before");
    let given_after = v.give_act(&host, holder, &[powers::READ]);
    v.fold_handed(&given_after).expect("the give folds");
    assert_eq!(v.state_of(&given_after), GrantState::Standing, "a Grant given after the let-back-in stands");
    assert!(judged(&v, &powers::READ).is_yes());
    v.put_out(dana);
    assert_eq!(v.state_of(&given_after), GrantState::Ended, "a second put-out ends it too");
    for act in [&before, &unseen, &given_after] {
        assert_eq!(v.part.end_of(&grant_of(act)).map(|e| e.cause), Some(EndCause::HolderWentOut));
    }
}
