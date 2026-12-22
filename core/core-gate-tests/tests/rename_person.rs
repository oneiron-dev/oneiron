//! A person's name may change, by the Owner or by themself: who they are stays, and their former names still lead to
//! them. No name, former or present, is an authority.

mod laboratory;
use core_decls::grant::{GrantKind, Reach, powers, roles};
use core_gate::CallAnswer;
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{READ, RENAME, RenameArgs, WhoIsIn};
use core_gate::open::vault_place;
use core_grant::fold::Give;
use core_grant::words::MISSING_POWER;
use core_people::PersonId;
use core_people::person::NameMatch;
use laboratory::*;

fn rename<'a>(
    lab: &mut Lab,
    who: impl Into<Option<&'a Device>>,
    person: PersonId,
    label: &str,
) -> CallAnswer {
    let label = label.into();
    lab.call(who, RENAME, &RenameArgs { person, label })
}

fn who_is_in(lab: &mut Lab) -> WhoIsIn {
    lab.read(OWNER, READ, &())
}

#[test]
fn owner_then_agent_rename_keeps_id_and_maps_former_names() {
    let mut lab = Lab::rooted();
    let pip = lab.let_in_agent("Pip", &[]);
    let vera = lab.let_in("Vera", &[powers::READ]);
    let mut peer = lab.pair();
    let before = who_is_in(&mut lab);
    let by_owner = done(rename(&mut lab, OWNER, pip.person, "Scout")).1;
    assert_eq!(by_owner.under, [lab.owner_grant().0]);
    let by_self = done(rename(&mut lab, &pip, pip.person, "Vanguard")).1;
    assert!(by_self.under.is_empty(), "it stands on the person alone");

    let after = who_is_in(&mut lab);
    assert_eq!(after.people, before.people);
    let aliases = ["Pip", "Scout"].map(|name| (pip.person, name.to_string()));
    assert_eq!(after.aliases, aliases);
    let label = (pip.person, "Vanguard".to_string());
    assert!(after.labels.contains(&label));
    for name in ["Pip", "Scout", "Vanguard"] {
        assert_eq!(after.find_name(name), NameMatch::One(pip.person));
    }
    lab.exchange(&mut peer);
    let there = call_on(&mut peer, &vera, READ, &(), lab.clock + 1);
    assert_eq!(decode::<WhoIsIn>(&done(there).0), after);
    // An answer kept from before the field reads without it.
    let mut old = serde_json::to_value(&after).unwrap();
    old.as_object_mut().unwrap().remove("aliases");
    let old: WhoIsIn = serde_json::from_value(old).unwrap();
    assert_eq!((old.aliases.len(), old.labels), (0, after.labels));
}

#[test]
fn rename_authority_boundaries_and_no_alias_authorization() {
    let mut lab = Lab::rooted();
    let [pip, echo] = ["Pip", "Echo"].map(|name| lab.let_in_agent(name, &[RENAME]));
    let kind = GrantKind::Ordinary;
    let admin = Give::new(
        pip.holder(),
        Some(roles::ADMIN),
        [].into(),
        Reach::Vault,
        kind,
    );
    lab.owner(GIVE, &admin);
    #[track_caller]
    fn not_echo(answer: CallAnswer) {
        assert_eq!(refused(answer).word, MISSING_POWER);
    }
    not_echo(rename(&mut lab, &pip, echo.person, "Hijacked"));
    let args = RenameArgs {
        person: echo.person,
        label: "Hijacked".into(),
    };
    not_echo(lab.call_for(&pip, echo.holder(), RENAME, &args));
    not_echo(lab.call_for(OWNER, echo.holder(), RENAME, &args));
    let frame = lab.frame(&RENAME, encode(&args), vault_place());
    let mut by_machine = lab.request(RENAME, frame, vault_place());
    let t = lab.next();
    by_machine.presented = lab.gate.present_machine_key(by_machine.call, t).unwrap();
    not_echo(lab.gate.call(by_machine, t));

    // The Owner's name, former or present, taken by another: two people answer to it, and it gives nothing.
    let owner = lab.owner;
    done(rename(&mut lab, OWNER, owner, "Ann Prime"));
    let mut both = vec![owner, pip.person];
    both.sort();
    for name in ["Ann", "Ann Prime"] {
        done(rename(&mut lab, &pip, pip.person, name));
        not_echo(rename(&mut lab, &pip, echo.person, "Hijacked"));
        let found = who_is_in(&mut lab).find_name(name);
        assert_eq!(found, NameMatch::Many(both.clone()));
    }
}
