//! Card T15 and PK10 at the build and at install: each sort of reference, with the right prefix, that its table lacks.
use super::{check_install, put_together};
use crate::declaration::{Access, Declaration, EffectDecl, Undo, VerbDecl, Version};
use crate::tests::{core, mail, notes, refused_with};
use crate::words::UNKNOWN_REFERENCE;
use core_base::register::Name;

fn n(s: &'static str) -> Name {
    Name::new(s)
}

fn with_class(class: &'static str) -> Declaration {
    let mut d = mail(Version::new(1, 0, 0));
    if let Access::Write { class: c, .. } = &mut d.verbs[1].access {
        *c = n(class);
    }
    d
}

/// A pack installed while the vault runs (it brings no new Setting key), with one write of this class and effect.
fn notes_writing(class: &'static str, effect: &'static str) -> Declaration {
    let mut d = notes();
    d.body = crate::declaration::BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: n("notes.add"), guarded: false }];
    d.verbs = vec![VerbDecl::write(n("notes.note.add"), n("notes.in"), n("notes.out"), n(class), Undo::Unstated, &[n(effect)])];
    d
}

#[test]
fn t15_a_class_resolves_in_check_ins_one_list_and_a_prefix_alone_is_not_a_declaration() {
    put_together(&core(), &[with_class("checkin.class.reversible_work")]).expect("a class of Check-in's list");
    let core_tables = put_together(&core(), &[]).expect("the core alone is a build");
    check_install(&core_tables, &notes_writing("checkin.class.reversible_work", "notes.add")).expect("installs");
    for invented in ["checkin.class.reversible_wrk", "mail.class.own_kind_of_work"] {
        let r = refused_with(put_together(&core(), &[with_class(invented)]), UNKNOWN_REFERENCE);
        assert!(r.why.contains(invented), "{r}");
        assert!(r.why.contains("nearest declared name is checkin.class."), "the nearest of Check-in's classes is named: {r}");
    }
    for invented in ["checkin.class.reversible_wrk", "notes.class.own_kind_of_work"] {
        refused_with(check_install(&core_tables, &notes_writing(invented, "notes.add")), UNKNOWN_REFERENCE);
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
