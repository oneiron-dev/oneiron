use super::{check_install, put_together};
use crate::declaration::{Declaration, EffectDecl, Undo, VerbDecl};
use crate::tests::{core, n, notes, refused_with};
use crate::words::UNKNOWN_REFERENCE;

fn notes_writing(class: &'static str) -> Declaration {
    let mut d = notes();
    d.body = crate::declaration::BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: n("notes.add"), guarded: false }];
    d.verbs.push(VerbDecl::write(
        n("notes.note.add"),
        n("notes.in"),
        n("notes.out"),
        n(class),
        Undo::Unstated,
        &[n("notes.add")],
    ));
    d
}

#[test]
fn t15_a_class_resolves_in_check_ins_one_list_and_a_prefix_alone_is_not_a_declaration() {
    let tables = put_together(&core(), &[]).unwrap();
    let valid = notes_writing("checkin.class.reversible_work");
    check_install(&tables, &valid).unwrap();
    put_together(&core(), &[valid]).unwrap();
    for name in ["checkin.class.reversible_wrk", "notes.class.own_kind_of_work"] {
        let bad = notes_writing(name);
        refused_with(check_install(&tables, &bad), UNKNOWN_REFERENCE);
        let err = refused_with(put_together(&core(), &[bad]), UNKNOWN_REFERENCE);
        assert!(err.why.contains(name), "{err}");
        assert!(err.why.contains("nearest declared name is checkin.class."), "{err}");
    }
}

/// PK6, PK11: an upgrade reports "no change" (an empty widening) only when no part it asks for remains: a farther
/// reach or a newly safe repeat is a part; a narrower reach is not.
#[test]
fn pk6_an_upgrade_that_moves_an_operation_of_its_own_port_outside_the_vault_widens() {
    use crate::declaration::{PortDecl, PortOperation, Reach};
    let op = |reach, safe_to_repeat| {
        let mut op = PortOperation::new(n("notes.sync.push"), reach, n("notes.in"), n("notes.out"));
        op.safe_to_repeat = safe_to_repeat;
        op
    };
    let with = |reach, safe| {
        let mut d = notes();
        let mut port = PortDecl::new(n("notes.sync"), n("notes.in"), n("notes.out"));
        port.operations = vec![op(reach, safe)];
        d.ports_offered = vec![port];
        d
    };
    let wider = crate::catalogue::widening(&with(Reach::Inside, false), &with(Reach::EffectOutside, false));
    assert_eq!(wider.reach.len(), 1, "inside to an effect outside is a widening");
    assert!(!wider.is_empty());
    assert!(crate::catalogue::widening(&with(Reach::EffectOutside, false), &with(Reach::ReadOutside, false)).is_empty(), "a narrower reach is not");
    assert!(!crate::catalogue::widening(&with(Reach::EffectOutside, false), &with(Reach::EffectOutside, true)).is_empty(), "newly safe to repeat is");
}
