//! `pack.list_verbs` says of every verb in force its act class and whether it spends, from the declaration alone, and
//! of the caller whether a Grant (ordinary or act power) gives it here and whether its body is here (live `owner_open`
//! keys are retired from `opening`).

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::classes::REVERSIBLE_WORK;
use core_decls::grant::powers;
use core_decls::setting::Loss;
use core_gate::core_body::part_a::pack::*;
use core_gate::core_body::part_b::machine::SET_NAME;
use core_gate::open::vault_place;
use core_pack_api::{
    Access, Callers, MoneyOut, PayerLine, PortDecl, PortOperation, Quote, Reach, VerbDecl,
};
use core_rows::scope::Place;
use laboratory::*;
use std::collections::BTreeMap;

const PROBE: Name = Name::new("probe");
const VERBS: [Name; 4] = [
    Name::new("probe.read"),
    Name::new("probe.read_spends"),
    Name::new("probe.write"),
    Name::new("probe.write_spends"),
];

fn spending(mut verb: VerbDecl) -> VerbDecl {
    verb.losses = vec![Loss::MoneyLeaving];
    let unit = Name::new("probe.credit");
    verb.money = Some(MoneyOut {
        quote: Quote::Input { unit },
        payer: PayerLine::Input,
    });
    verb
}

fn probe_pack() -> Pack {
    let mut d = declared(PROBE, &VERBS[..2]);
    d.verbs[1] = spending(d.verbs[1].clone());
    d.verbs.push(writes(&PROBE, &VERBS[2]));
    d.verbs.push(spending(writes(&PROBE, &VERBS[3])));
    pack_of(d, |_| Ok(Default::default()))
}

type Listed = BTreeMap<Name, VerbListed>;

fn listed(lab: &mut Lab, who: Option<&Device>, place: Place) -> Listed {
    let rows: Vec<VerbListed> = decode(&done(lab.call_at(who, LIST_VERBS, &Nothing, place)).0);
    assert!(rows.is_sorted_by_key(|v| &v.name));
    rows.into_iter().map(|v| (v.name.clone(), v)).collect()
}

/// Whether the probe's four verbs are granted, and whether an Owner act-power verb is granted here
/// (with retired `opening` staying `None`).
fn stands(listed: &Listed) -> ([bool; 4], bool) {
    assert_eq!(listed[&SET_NAME].opening, None);
    (VERBS.map(|v| listed[&v].granted), listed[&SET_NAME].granted)
}

#[test]
fn list_verbs_class_and_spends() {
    let mut lab = Lab::with_packs(vec![probe_pack()]);
    let owners = listed(&mut lab, OWNER, vault_place());
    let mut in_force = 0;
    for row in lab.gate.verbs.iter() {
        let (decl, seen) = (&row.entry.decl, &owners[&row.entry.decl.name]);
        let class = match &decl.access {
            Access::Write { class, .. } => Some(class.clone()),
            Access::Read => None,
        };
        assert_eq!((seen.writes, &seen.class), (class.is_some(), &class));
        assert_eq!(seen.spends, decl.money.is_some(), "{}", decl.name);
        in_force += 1;
    }
    assert_eq!(owners.len(), in_force);
    let two = VERBS.map(|v| (owners[&v].class.clone(), owners[&v].spends));
    let work = Some(REVERSIBLE_WORK);
    let expected = [
        (None, false),
        (None, true),
        (work.clone(), false),
        (work, true),
    ];
    assert_eq!(two, expected);
    assert_eq!(stands(&owners), ([true; 4], true));

    let reader = lab.let_in("Reader", &[powers::READ]);
    let seen = listed(&mut lab, Some(&reader), vault_place());
    assert_eq!(stands(&seen), ([false; 4], false));
    lab.give_at(reader.holder(), &VERBS, vault_place());
    let seen = listed(&mut lab, Some(&reader), vault_place());
    assert_eq!(stands(&seen), ([true; 4], false));
    let seen = listed(&mut lab, Some(&reader), world("elsewhere"));
    assert_eq!(stands(&seen), ([false; 4], false));
    // Granting the act power (`machine.power.set_name`) opens `SET_NAME` only where the Grant reaches.
    lab.give_at(reader.holder(), &[opening_of(&SET_NAME).1], world("here"));
    let seen = listed(&mut lab, Some(&reader), world("here"));
    assert_eq!(stands(&seen), ([false; 4], true));
    let seen = listed(&mut lab, Some(&reader), world("elsewhere"));
    assert_eq!(stands(&seen), ([false; 4], false));

    // A build without the pack's body still lists its verbs, and says that they cannot run here.
    lab = lab.reopen_with(vec![]);
    let seen = listed(&mut lab, OWNER, vault_place());
    for verb in VERBS {
        assert_eq!(seen[&verb].not_here, Some(NotHereListed::no_body()));
    }
}

#[test]
fn cm8_core_only_not_granted_port_filler_and_core_only_verb_report_false_for_owner_while_callable_verb_reports_true()
 {
    const INTERNAL: Name = Name::new("probe.internal");
    const FILLER: Name = Name::new("probe.filler");
    const CALLABLE: Name = Name::new("probe.callable");
    const PORT: Name = Name::new("probe.port");
    const OP: Name = Name::new("probe.port.read");

    let mut d = declared(PROBE, &[INTERNAL, CALLABLE]);
    d.verbs[0].callers = Callers::CoreOnly;
    let op = PortOperation::new(OP, Reach::Inside, PROBE, PROBE);
    d.ports_offered
        .push(PortDecl::new(PORT, PROBE, PROBE).with(op));
    d.ports_filled.push(PORT);
    d.verbs
        .push(VerbDecl::read(FILLER, PROBE, PROBE).filling(PORT, OP));

    let mut lab = Lab::with_packs(vec![pack_of(d, |_| Ok(Default::default()))]);
    let reader = lab.let_in("Reader", &[powers::READ, INTERNAL, FILLER, CALLABLE]);
    for who in [OWNER, Some(&reader)] {
        let verbs = listed(&mut lab, who, vault_place());
        assert!(!verbs[&INTERNAL].granted);
        assert!(!verbs[&FILLER].granted);
        assert!(verbs[&CALLABLE].granted);
    }
}
