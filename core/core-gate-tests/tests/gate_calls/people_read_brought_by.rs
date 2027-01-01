//! Who brought whom follows the signed acts of admission, not the present Grants or standing of the inviter.

use crate::laboratory::*;
use core_base::register::Name;
use core_checkin::classes::MEMBER_ADD;
use core_checkin::{Mode, Subject, Whom};
use core_decls::grant::{powers, roles};
use core_gate::core_body::part_b::people::{
    ACCEPT, LET_BACK_IN, LetBackInArgs, PUT_OUT, PutOutArgs,
};
use core_pack_api::{ADMIT_AGENT, AdmitAgentArgs, AgentBrought, GrantAsked};
use core_people::acts::PutOutHow;
use core_people::{PersonId, PersonKind};

const SCOUTS: Name = Name::new("scouts");
const ADMIT: Name = Name::new("scouts.admit");

/// The install names one agent; the pack's verb hands the admission on to the Gate.
fn scouts() -> Pack {
    let mut d = declared(SCOUTS, &[]);
    d.verbs = vec![writes(&SCOUTS, &ADMIT)];
    d.grant_asked.powers.extend([ADMIT, powers::INVITE]);
    d.agents = vec![AgentBrought {
        name: Name::new("scouts.reader"),
        label: "Reader".into(),
        definition: "Reads the notes.".into(),
        grant: GrantAsked {
            powers: [powers::READ].into(),
        },
    }];
    pack_of(d, |run| run.relay(&ADMIT_AGENT, run.input))
}

/// The pairs in the order the roster has them.
fn brought(lab: &mut Lab) -> Vec<(PersonId, PersonId)> {
    let who = lab.people();
    let place = |p: &PersonId| who.people.iter().position(|(id, _)| id == p).unwrap();
    assert!(who.brought_by.is_sorted_by_key(|(p, _)| place(p)));
    let mut brought = who.brought_by;
    brought.sort();
    brought
}

#[test]
fn people_read_brought_by() {
    let pack = scouts();
    let agent = pack.0.agents[0].clone();
    let mut lab = Lab::with_packs(vec![pack]);
    let first = lab.owner;
    let admit = AdmitAgentArgs {
        agent: agent.name.clone(),
        digest: agent.digest(),
    };
    let agent: PersonId = lab.read(OWNER, ADMIT, &admit);
    lab.mode(Whom::Everyone, Subject::Class(MEMBER_ADD), Mode::NeverAsk);
    let remy = lab.let_in("Remy", &[powers::INVITE, ACCEPT]);
    let sora = lab.bring(&remy, PersonKind::Human, "Sora");
    let mut all = vec![(agent, first), (remy.person, first), (sora, remy.person)];
    all.sort();
    assert_eq!(brought(&mut lab), all);
    let put_out = |lab: &mut Lab, person| {
        let how = PutOutHow::Remove;
        lab.owner(PUT_OUT, &PutOutArgs { person, how });
    };
    put_out(&mut lab, sora);
    assert!(!brought(&mut lab).iter().any(|(p, _)| *p == sora));
    let back = LetBackInArgs {
        person: sora,
        role: roles::MEMBER,
    };
    lab.owner(LET_BACK_IN, &back);
    assert_eq!(brought(&mut lab), all);
    // The inviter is put out: who they brought was still brought by them.
    put_out(&mut lab, remy.person);
    all.retain(|(p, _)| *p != remy.person);
    assert_eq!(brought(&mut lab), all);
}

#[test]
fn a_vault_without_a_root_says_nothing_of_who_brought_whom() {
    let mut lab = Lab::unrooted();
    lab.let_in("Robin", &[]);
    assert!(brought(&mut lab).is_empty());
}
