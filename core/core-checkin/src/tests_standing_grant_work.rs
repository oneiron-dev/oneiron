//! The class of an entry only the core calls (`checkin.class.standing_grant_work`, need G2) under a pack's standing
//! Grant: what the rule for a pack's own work that goes with no ask covers of it.

use super::*;

/// The standing Grant covers an act of the class when its verb names no way back or one that holds, and reaches no
/// guarded effect. It does not cover one that declares itself one-way, nor one that reaches a guarded effect: those
/// start at "always ask", as a pack's other work does. Without a standing Grant the class has no default.
#[test]
fn the_standing_grant_covers_the_core_only_class_unless_it_is_one_way_or_guarded() {
    let pack = Actor { person: person("pack1"), kind: PersonKind::Agent, role: None, is_owner: false };
    let (chain, d, none) = (chain_of("p1", None), shipped_role_defaults(), ModeRows::default());
    for covered in [Undo::Unstated, Undo::Undoable] {
        let entry = act(classes::STANDING_GRANT_WORK, &[], covered);
        assert!(standing_grant_covers(&entry, &pack), "{covered:?}");
        let m = mode_in_force_under_standing_grant(&none, &d, &entry, &pack, &chain);
        assert_eq!((m.mode, m.start.clone()), (Mode::NeverAsk, Start::StandingGrant), "{covered:?}");
        assert_eq!(mode_in_force(&none, &d, &entry, &pack, &chain).start, Start::NoDefault, "no standing Grant handed in: no default");
    }
    let not_covered = [
        act(classes::STANDING_GRANT_WORK, &[], Undo::OneWay),
        act(classes::STANDING_GRANT_WORK, &[], Undo::OneWayOnceSent),
        act(classes::STANDING_GRANT_WORK, &[effects::ERASE], Undo::Unstated),
    ];
    for entry in not_covered {
        assert!(!standing_grant_covers(&entry, &pack), "{entry:?}");
        assert_eq!(mode_in_force_under_standing_grant(&none, &d, &entry, &pack, &chain).mode, Mode::AlwaysAsk, "{entry:?}");
    }
}
