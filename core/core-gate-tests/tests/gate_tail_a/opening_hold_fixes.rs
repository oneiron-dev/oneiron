//! A one-time answer binds the proposed write and the rows the requester saw.

use crate::laboratory::*;
use core_checkin::{
    AskState,
    Reply::{ApproveAlways, ApproveOnce, Deny},
    RungKind,
};
use core_decls::grant::powers;
use core_gate::call::read_held;
use core_gate::core_body::part_b::checkin::ANSWER;
use core_gate::effect::words::ENVELOPE_CHANGED;
use core_gate::open::vault_place;
use core_gate_read::opening::OpeningPreview;
use core_grant::words::MISSING_POWER;

fn only_opening<'a>(lab: &mut Lab, who: impl Into<Option<&'a Device>>) -> OpeningPreview {
    let [preview] = lab.openings_asked(who).try_into().expect("one open ask");
    preview
}

fn can_approve_always(preview: &OpeningPreview) -> bool {
    preview.choices.iter().any(|c| c.choice == ApproveAlways)
}

#[test]
fn owner_reaches_non_risky_missing_power_ask_beside_holder() {
    let mut lab = Lab::with_shelf(Rooting::Rooted);
    let holder = lab.let_in("Hal", &[SHELF_WRITE, powers::READ, ANSWER]);
    for (name, tag, choice) in [
        ("Rex", "always", ApproveAlways),
        ("Rea", "once", ApproveOnce),
        ("Rio", "deny", Deny),
    ] {
        let requester = lab.let_in(name, &[powers::READ]);
        let call = lab.shelf_write_request(tag, name, Vec::new(), vault_place());
        let (id, _) = held(lab.hold_for_power(&requester, &call));
        let ask = lab.ask_of(id);
        assert!(ask.is_power_ask() && !ask.is_risky());
        let rungs: Vec<_> = ask.rungs.iter().map(|r| r.kind).collect();
        assert_eq!(rungs, [RungKind::Holders, RungKind::Owners]);
        assert!(ask.reached().contains(&holder.person));
        assert!(ask.reached().contains(&lab.owner));
        let offered = only_opening(&mut lab, &holder);
        let owner = only_opening(&mut lab, OWNER);
        assert_eq!(offered.ask, owner.ask);
        assert!(!can_approve_always(&offered));
        assert!(can_approve_always(&owner));

        done(lab.choose(OWNER, &owner, choice));
        lab.tick_ok();
        assert_eq!(
            lab.shelf_note(tag).as_deref(),
            (choice != Deny).then_some(name)
        );
        assert!(read_held(&lab.rows(), &id).is_none());
        let next = lab.call(&requester, SHELF_WRITE, &(name, "again"));
        if choice == ApproveAlways {
            done(next);
            assert_eq!(lab.shelf_note(name).as_deref(), Some("again"));
        } else {
            assert_eq!(refused(next).word, MISSING_POWER);
            assert_eq!(lab.shelf_note(name), None);
        }
    }
}

#[test]
fn direct_once_power_resume_refuses_mutated_bound_rows() {
    let mut lab = Lab::with_shelf(Rooting::Rooted);
    let requester = lab.let_in("Rex", &[powers::READ]);
    let probe = lab.call(&requester, SHELF_WRITE, &("probe", "no"));
    assert_eq!(refused(probe).word, MISSING_POWER);

    #[derive(Debug, PartialEq)]
    enum Change {
        Edit,
        Delete,
        Keep,
    }
    for change in [Change::Edit, Change::Delete, Change::Keep] {
        for tick in [false, true] {
            let seed = format!("seed-{change:?}-{tick}");
            let output = format!("out-{change:?}-{tick}");
            done(lab.call(OWNER, SHELF_WRITE, &(&seed, "v1")));
            let call = lab.shelf_write_request(
                &output,
                "written",
                vec![shelf_row_key(&seed)],
                vault_place(),
            );
            let (id, _) = held(lab.hold_for_power(&requester, &call));
            let preview = only_opening(&mut lab, OWNER);
            done(lab.choose(OWNER, &preview, ApproveOnce));
            match change {
                Change::Delete => {
                    done(lab.call(OWNER, SHELF_DELETE, &seed));
                }
                Change::Edit => {
                    done(lab.call(OWNER, SHELF_WRITE, &(&seed, "v2")));
                }
                Change::Keep => {}
            }
            let unchanged = change == Change::Keep;
            if tick {
                let report = lab.tick_ok();
                let result = report
                    .receipts
                    .into_iter()
                    .find(|r| r.call == call.call)
                    .unwrap();
                assert_eq!(result.word, (!unchanged).then_some(ENVELOPE_CHANGED));
            } else if unchanged {
                done(lab.resume(id));
            } else {
                assert_eq!(refused(lab.resume(id)).word, ENVELOPE_CHANGED);
            }
            let expected = unchanged.then_some("written");
            assert_eq!(lab.shelf_note(&output).as_deref(), expected);
            assert!(read_held(&lab.rows(), &id).is_none());
            lab.rest();
            assert_eq!(lab.shelf_note(&output).as_deref(), expected);
        }
    }
    let still = lab.call(&requester, SHELF_WRITE, &("still-no-power", "no"));
    assert_eq!(refused(still).word, MISSING_POWER);
}

#[test]
fn proposal_grant_holder_cannot_see_or_settle_power_ask() {
    let mut lab = Lab::with_shelf(Rooting::Rooted);
    let holder = lab.let_in_agent("Hal", &[powers::READ, ANSWER]);
    let write = lab.give(holder.holder(), &[SHELF_WRITE]);
    let give = lab.give(holder.holder(), &[powers::GIVE]);
    let requester = lab.let_in("Rex", &[powers::READ]);
    let call = lab.shelf_write_request("prop-tag", "prop-val", Vec::new(), vault_place());
    let (id, _) = held(lab.hold_for_power(&requester, &call));
    let original = only_opening(&mut lab, &holder);
    assert!(can_approve_always(&original));
    let cannot_choose = |lab: &mut Lab, choice| {
        assert_eq!(
            refused(lab.choose(&holder, &original, choice)).word,
            MISSING_POWER
        );
        let ask = lab.ask_of(id);
        assert_eq!(lab.pending(id).ask, original.ask);
        assert_eq!(ask.state, AskState::Open);
        assert!(ask.settlement.is_none());
    };

    lab.take_back(give);
    lab.give_proposal(holder.holder(), &[powers::GIVE]);
    assert!(!can_approve_always(&only_opening(&mut lab, &holder)));
    cannot_choose(&mut lab, ApproveAlways);

    lab.take_back(write);
    lab.give_proposal(holder.holder(), &[SHELF_WRITE]);
    assert!(lab.asks(&holder).is_empty());
    cannot_choose(&mut lab, Deny);
    cannot_choose(&mut lab, ApproveOnce);

    let owner = only_opening(&mut lab, OWNER);
    done(lab.choose(OWNER, &owner, ApproveOnce));
    done(lab.resume(id));
    assert_eq!(lab.shelf_note("prop-tag").as_deref(), Some("prop-val"));
    assert!(read_held(&lab.rows(), &id).is_none());
}
