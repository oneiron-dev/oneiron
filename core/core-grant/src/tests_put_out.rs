//! The lead's ruling on a let-back-in: every Grant whose holder was put out ends with the put-out, whatever comes
//! later; a person let back in holds only what is given after it. People's put-out and let-back-in are folded by
//! People's own fold; the Gate's call of Grant at the put-out's fold is made here by hand, as hunk 7 of the Gate's
//! lines (GATE-LINES.patch of builder c-grant-1) will make it: the Gate does not make it yet.

use super::*;
use crate::ends::EndCause;
use crate::fold::holder_went_out;
use core_people::acts::{KIND_PERSON_LET_BACK_IN, KIND_PERSON_PUT_OUT, LetBackIn, PutOut, PutOutHow};

impl HostedVault {
    /// Signs one of People's acts with our host's key (it signs for the first Owner) and folds it into People's part
    /// as the Gate hands it: the signer is an Owner and holds the power, the person it is about is no Owner.
    fn people_act(&mut self, d: ActDraft) -> SignedAct {
        let host = self.host;
        let act = self.sign_draft(&host, d);
        let handed = core_people::Handed { power: core_people::Power::Holds, signer_is_owner: Some(true), ..core_people::Handed::new(self.rooting, Moment(0)) };
        core_people::fold_act(&mut self.people, &act, &handed).expect("People's act folds");
        act
    }
    fn put_out(&mut self, person: PersonId) {
        let out = self.people_act(ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person, how: PutOutHow::Remove }));
        holder_went_out(&mut self.part, person, Some(out.id()));
    }
    fn state_of(&self, act: &SignedAct) -> GrantState {
        self.part.grant(&GrantId::of(&[&act.id().0.to_stored()])).expect("given").1
    }
}

/// The door of the let-back-in: a Grant given before a put-out is ended by it and stays ended after the person is
/// let back in; a Grant given after the let-back-in stands; a second put-out ends that one too; and a give that had
/// not seen the put-out, folded after it, is ended as well.
#[test]
fn a_put_out_ends_the_holders_grants_and_a_let_back_in_brings_none_back() {
    let mut v = HostedVault::new();
    let host = v.host;
    let dana = PersonId::of(&[b"dana"]);
    v.people.admit(dana, PersonKind::Human);
    let before = v.give_act(&host, Holder::person(dana), &[powers::READ]);
    v.fold_handed(&before).expect("the give folds");
    let own_data = OwnDataGive { holder: Holder::person(dana), powers: set(&[powers::READ]), reach: Reach::Vault };
    let yes = v.sign_draft(&host, ActDraft::of(act_kinds::OWN_DATA_GIVE, &own_data));
    v.fold_handed(&yes).expect("the yes over the first person's own data folds");
    let yes = GrantId::of(&[&yes.id().0.to_stored()]);
    // A give on a branch that has not seen the put-out below.
    let branch = v.tip.clone();
    v.put_out(dana);
    let after_put_out = v.tip.clone();
    v.tip = branch;
    let unseen = v.give_act(&host, Holder::person(dana), &[powers::WORK]);
    v.tip = after_put_out.into_iter().chain([unseen.id()]).collect();
    v.fold_handed(&unseen).expect("the give folds");
    assert_eq!(v.state_of(&before), GrantState::Ended, "the put-out ends the Grant given before it");
    assert_eq!(v.state_of(&unseen), GrantState::Ended, "and a give that had not seen it");
    assert_eq!(v.part.grant(&GrantId::of(&[&unseen.id().0.to_stored()])).unwrap().0.holder, Holder::person(dana));
    v.people_act(ActDraft::of(KIND_PERSON_LET_BACK_IN, &LetBackIn { person: dana }));
    assert!(v.people.is_in(&dana), "she is let back in");
    assert_eq!(v.state_of(&before), GrantState::Ended, "the let-back-in brings no Grant back");
    assert_eq!(v.state_of(&unseen), GrantState::Ended);
    assert_eq!(v.part.own_data_grant(&yes).map(|(_, s)| s), Some(GrantState::Ended), "and her yes over another's data");
    let judged = |v: &HostedVault, power: &Name| judge(&Holder::person(dana), power, &Reach::Vault, &v.part, &v.table, &v.people, &no_chain(), Moment(50));
    assert!(!judged(&v, &powers::READ).is_yes(), "she holds nothing she held before");
    let given_after = v.give_act(&host, Holder::person(dana), &[powers::READ]);
    v.fold_handed(&given_after).expect("the give folds");
    assert_eq!(v.state_of(&given_after), GrantState::Standing, "a Grant given after the let-back-in stands");
    assert!(judged(&v, &powers::READ).is_yes());
    v.put_out(dana);
    assert_eq!(v.state_of(&given_after), GrantState::Ended, "a second put-out ends it too");
    for act in [&before, &unseen, &given_after] {
        assert_eq!(v.part.end_of(&GrantId::of(&[&act.id().0.to_stored()])).map(|e| e.cause), Some(EndCause::HolderWentOut));
    }
}
