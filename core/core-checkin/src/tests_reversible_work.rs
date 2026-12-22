//! Row checkin-reversible-work-never-asks: a person the role table has no cell for (an agent let in and given its
//! powers by name, with no role) is asked nothing for ordinary reversible work inside the vault. It is a default: one
//! row makes it ask, and nothing else that person does is loosened by it.

use super::*;

/// An agent let in and given its powers by name: no role.
fn newcomer() -> Actor {
    Actor {
        person: person("newcomer"),
        kind: PersonKind::Agent,
        role: None,
        is_owner: false,
    }
}

fn row(about: Subject, at: Reach, whom: Whom, mode: Mode, author: Author) -> ModeRow {
    ModeRow {
        id: mode_row_id(&about, &at, &whom, &author),
        about,
        at,
        whom,
        mode,
        author,
    }
}

/// The mode in force for `who` under these rows, and the decision: the power held, no model's answer, one Owner.
fn under(rows: &[ModeRow], a: &Act, who: &Actor) -> (ModeInForce, Decision) {
    let rows = ModeRows {
        rows: rows.to_vec(),
        unreadable: 0,
    };
    let mode = mode_in_force(
        &rows,
        &shipped_role_defaults(),
        a,
        who,
        &chain_of("p1", None),
    );
    let decision = decide_for(a, who, &yes(), &mode, None, 1);
    (mode, decision)
}
