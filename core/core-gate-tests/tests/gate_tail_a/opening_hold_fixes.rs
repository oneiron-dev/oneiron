//! Regression proofs for the three verified HOLD defects in `one-answer-runs-the-held-call`:
//! 1. Owners remain reachable alongside non-Owner holders on untimed non-risky missing-power asks.
//! 2. Direct `hold_for_power` `ApproveOnce` resumes re-check frozen `ActInput::binds` rows and refuse
//!    mutated or deleted bound rows with `ENVELOPE_CHANGED`.
//! 3. Proposal-only Grants (`GrantKind::Proposal`) cannot view or settle non-risky missing-power asks
//!    and do not grant `ApproveAlways` visibility or authority via `grant.give`.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_checkin::{AskState, RungKind, read_ask};
use core_decls::grant::powers;
use core_gate::call::read_held;
use core_gate::core_body::part_b::checkin::ANSWER;
use core_gate::effect::words::ENVELOPE_CHANGED;
use core_gate::open::vault_place;
use core_gate_read::opening::OpeningChoice::{ApproveAlways, ApproveOnce, Deny};
use core_gate_read::opening::OpeningPreview;
use core_grant::words::MISSING_POWER;
use laboratory::*;

fn can_approve_always(preview: &OpeningPreview) -> bool {
    preview.choices.iter().any(|c| c.choice == ApproveAlways)
}

#[test]
fn owner_reaches_non_risky_missing_power_ask_beside_holder() {
    let mut lab = Lab::with_shelf(Rooting::Rooted);
    let holder = lab.let_in("Hal", &[SHELF_WRITE, powers::READ, ANSWER]);
    let req_always = lab.let_in("Rex", &[powers::READ]);
    let req_once = lab.let_in("Rea", &[powers::READ]);
    let req_deny = lab.let_in("Rio", &[powers::READ]);

    // 1. Non-risky missing-power ask with a non-Owner holder (no `grant.give`) and an Owner:
    //    both see the ask immediately; Owner immediately settles `ApproveAlways` without NOT_ON_RUNG.
    let call_always =
        lab.shelf_write_request("always-tag", "always-val", Vec::new(), vault_place());
    let (held_always, _) = held(lab.hold_for_power(&req_always, &call_always));

    let (held_row, _) = read_held(&lab.rows(), &held_always).expect("held act stored");
    let (ask_row, _) = read_ask(&lab.rows(), held_row.ask).expect("ask stored");
    assert!(ask_row.is_power_ask() && !ask_row.is_risky());
    assert_eq!(
        ask_row.rungs.iter().map(|r| r.kind).collect::<Vec<_>>(),
        vec![RungKind::Holders, RungKind::Owners]
    );
    assert!(ask_row.reached().contains(&holder.person));
    assert!(ask_row.reached().contains(&lab.owner));

    let [holder_preview] = lab
        .openings_asked(&holder)
        .try_into()
        .expect("non-Owner holder sees non-risky ask");
    let [owner_preview] = lab
        .openings_asked(OWNER)
        .try_into()
        .expect("Owner sees non-risky ask beside holder");
    assert_eq!(holder_preview.ask, owner_preview.ask);
    assert!(
        !can_approve_always(&holder_preview),
        "non-Owner holder without grant.give must not see ApproveAlways"
    );
    assert!(
        can_approve_always(&owner_preview),
        "Owner must see ApproveAlways"
    );

    done(lab.choose(OWNER, &owner_preview, ApproveAlways));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(lab.shelf_note("always-tag").as_deref(), Some("always-val"));
    assert!(read_held(&lab.rows(), &held_always).is_none());
    // Durable grant now lets `req_always` run directly without holding.
    done(lab.call(
        &req_always,
        SHELF_WRITE,
        &("direct-after-always".to_string(), "ok".to_string()),
    ));
    assert_eq!(lab.shelf_note("direct-after-always").as_deref(), Some("ok"));

    // 2. Sibling case: Owner immediately answers `ApproveOnce` beside non-Owner holder.
    let call_once = lab.shelf_write_request("once-tag", "once-val", Vec::new(), vault_place());
    let (held_once, _) = held(lab.hold_for_power(&req_once, &call_once));
    assert_eq!(lab.openings_asked(&holder).len(), 1);
    let [owner_once] = lab
        .openings_asked(OWNER)
        .try_into()
        .expect("Owner sees sibling ApproveOnce ask");
    done(lab.choose(OWNER, &owner_once, ApproveOnce));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(lab.shelf_note("once-tag").as_deref(), Some("once-val"));
    assert!(read_held(&lab.rows(), &held_once).is_none());
    assert_eq!(
        refused(lab.call(
            &req_once,
            SHELF_WRITE,
            &("after-once".to_string(), "denied".to_string()),
        ))
        .word,
        MISSING_POWER
    );

    // 3. Sibling case: Owner immediately answers `Deny` beside non-Owner holder.
    let call_deny = lab.shelf_write_request("deny-tag", "deny-val", Vec::new(), vault_place());
    let (held_deny, _) = held(lab.hold_for_power(&req_deny, &call_deny));
    assert_eq!(lab.openings_asked(&holder).len(), 1);
    let [owner_deny] = lab
        .openings_asked(OWNER)
        .try_into()
        .expect("Owner sees sibling Deny ask");
    done(lab.choose(OWNER, &owner_deny, Deny));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(lab.shelf_note("deny-tag"), None);
    assert!(read_held(&lab.rows(), &held_deny).is_none());
}

#[test]
fn direct_once_power_resume_refuses_mutated_bound_rows() {
    let mut lab = Lab::with_shelf(Rooting::Rooted);
    let requester = lab.let_in("Rex", &[powers::READ]);
    assert_eq!(
        refused(lab.call(
            &requester,
            SHELF_WRITE,
            &("probe".to_string(), "no".to_string()),
        ))
        .word,
        MISSING_POWER
    );

    // 1. Mutated bound row before direct `ApproveOnce` resume -> refused with ENVELOPE_CHANGED.
    done(lab.call(
        OWNER,
        SHELF_WRITE,
        &("seed-mut".to_string(), "v1".to_string()),
    ));
    let call_mut = lab.shelf_write_request(
        "out-mut",
        "written-mut",
        vec![shelf_row_key("seed-mut")],
        vault_place(),
    );
    let (held_mut, _) = held(lab.hold_for_power(&requester, &call_mut));
    let [preview_mut] = lab.openings_asked(OWNER).try_into().unwrap();
    done(lab.choose(OWNER, &preview_mut, ApproveOnce));
    // Mutate the bound row before resuming while requester still lacks `shelf.write`.
    done(lab.call(
        OWNER,
        SHELF_WRITE,
        &("seed-mut".to_string(), "v2".to_string()),
    ));
    assert_eq!(refused(lab.resume(held_mut)).word, ENVELOPE_CHANGED);
    assert_eq!(lab.shelf_note("out-mut"), None);
    assert!(read_held(&lab.rows(), &held_mut).is_none());
    lab.rest();
    assert_eq!(lab.shelf_note("out-mut"), None);

    // 2. Deleted bound row before direct `ApproveOnce` resume -> refused with ENVELOPE_CHANGED.
    done(lab.call(
        OWNER,
        SHELF_WRITE,
        &("seed-del".to_string(), "v1".to_string()),
    ));
    let call_del = lab.shelf_write_request(
        "out-del",
        "written-del",
        vec![shelf_row_key("seed-del")],
        vault_place(),
    );
    let (held_del, _) = held(lab.hold_for_power(&requester, &call_del));
    let [preview_del] = lab.openings_asked(OWNER).try_into().unwrap();
    done(lab.choose(OWNER, &preview_del, ApproveOnce));
    done(lab.call(OWNER, SHELF_DELETE, &"seed-del".to_string()));
    assert_eq!(refused(lab.resume(held_del)).word, ENVELOPE_CHANGED);
    assert_eq!(lab.shelf_note("out-del"), None);
    assert!(read_held(&lab.rows(), &held_del).is_none());
    lab.rest();
    assert_eq!(lab.shelf_note("out-del"), None);

    // 3. Mutated bound row resumed via `tick` -> dropped with ENVELOPE_CHANGED and executes nothing.
    done(lab.call(
        OWNER,
        SHELF_WRITE,
        &("seed-tick".to_string(), "v1".to_string()),
    ));
    let call_tick = lab.shelf_write_request(
        "out-tick",
        "written-tick",
        vec![shelf_row_key("seed-tick")],
        vault_place(),
    );
    let (held_tick, _) = held(lab.hold_for_power(&requester, &call_tick));
    let [preview_tick] = lab.openings_asked(OWNER).try_into().unwrap();
    done(lab.choose(OWNER, &preview_tick, ApproveOnce));
    done(lab.call(
        OWNER,
        SHELF_WRITE,
        &("seed-tick".to_string(), "v2".to_string()),
    ));
    let report = lab.tick();
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(
        report
            .receipts
            .iter()
            .any(|r| r.word.as_ref() == Some(&ENVELOPE_CHANGED)),
        "tick must drop the mutated direct ApproveOnce act with ENVELOPE_CHANGED"
    );
    assert_eq!(lab.shelf_note("out-tick"), None);
    assert!(read_held(&lab.rows(), &held_tick).is_none());

    // 4. Unmutated bound row still resumes and executes cleanly under `ApproveOnce`.
    done(lab.call(
        OWNER,
        SHELF_WRITE,
        &("seed-ok".to_string(), "v1".to_string()),
    ));
    let call_ok = lab.shelf_write_request(
        "out-ok",
        "written-ok",
        vec![shelf_row_key("seed-ok")],
        vault_place(),
    );
    let (held_ok, _) = held(lab.hold_for_power(&requester, &call_ok));
    let [preview_ok] = lab.openings_asked(OWNER).try_into().unwrap();
    done(lab.choose(OWNER, &preview_ok, ApproveOnce));
    done(lab.resume(held_ok));
    assert_eq!(lab.shelf_note("out-ok").as_deref(), Some("written-ok"));
    assert!(read_held(&lab.rows(), &held_ok).is_none());
    assert_eq!(
        refused(lab.call(
            &requester,
            SHELF_WRITE,
            &("still-no-power".to_string(), "no".to_string()),
        ))
        .word,
        MISSING_POWER
    );
}

#[test]
fn proposal_grant_holder_cannot_see_or_settle_power_ask() {
    let mut lab = Lab::with_shelf(Rooting::Rooted);
    let holder = lab.let_in_agent("Hal", &[powers::READ, ANSWER]);
    let standing_write = lab.give(holder.holder(), &[SHELF_WRITE]);
    let standing_give = lab.give(holder.holder(), &[powers::GIVE]);
    let requester = lab.let_in("Rex", &[powers::READ]);

    let call = lab.shelf_write_request("prop-tag", "prop-val", Vec::new(), vault_place());
    let (held_id, _) = held(lab.hold_for_power(&requester, &call));

    // Capture the holder's offered choices while holding real standing grants (including `grant.give`).
    let [initial_preview] = lab
        .openings_asked(&holder)
        .try_into()
        .expect("standing holder sees ask");
    assert!(
        can_approve_always(&initial_preview),
        "standing grant.give enables ApproveAlways"
    );

    // 1. Replace standing `grant.give` with a proposal-only `grant.give` grant while keeping
    //    standing `shelf.write`: holder still sees the ask, but `can_approve_always` is false
    //    and attempting `ApproveAlways` is refused without settling the ask.
    lab.take_back(standing_give);
    let _proposal_give = lab.give_proposal(holder.holder(), &[powers::GIVE]);
    let [with_prop_give] = lab
        .openings_asked(&holder)
        .try_into()
        .expect("standing target-power holder still sees ask");
    assert!(
        !can_approve_always(&with_prop_give),
        "proposal-only grant.give must not enable ApproveAlways in open_asks"
    );
    assert_eq!(
        refused(lab.choose(&holder, &initial_preview, ApproveAlways)).word,
        MISSING_POWER
    );
    let (still_open, _) = read_ask(&lab.rows(), initial_preview.ask).expect("ask stands");
    assert_eq!(still_open.state, AskState::Open);
    assert!(still_open.settlement.is_none());

    // 2. Replace standing `shelf.write` with a proposal-only `shelf.write` grant: holder NO LONGER
    //    sees the ask in `checkin.open_asks`, and answering both `Deny` and `ApproveOnce` is refused
    //    while leaving the ask open and unsettled.
    lab.take_back(standing_write);
    let _proposal_write = lab.give_proposal(holder.holder(), &[SHELF_WRITE]);
    assert!(
        lab.asks(&holder).is_empty(),
        "proposal-only holder must not see the ask in checkin.open_asks"
    );
    assert_eq!(
        refused(lab.choose(&holder, &initial_preview, Deny)).word,
        MISSING_POWER
    );
    assert_eq!(
        refused(lab.choose(&holder, &initial_preview, ApproveOnce)).word,
        MISSING_POWER
    );

    let (unsettled, _) = read_ask(&lab.rows(), initial_preview.ask).expect("ask still open");
    assert_eq!(unsettled.state, AskState::Open);
    assert!(unsettled.settlement.is_none());

    // 3. Legitimate Owner still sees and settles the ask cleanly, running the held call.
    let [owner_preview] = lab
        .openings_asked(OWNER)
        .try_into()
        .expect("Owner still sees unsettled ask");
    done(lab.choose(OWNER, &owner_preview, ApproveOnce));
    done(lab.resume(held_id));
    assert_eq!(lab.shelf_note("prop-tag").as_deref(), Some("prop-val"));
    assert!(read_held(&lab.rows(), &held_id).is_none());
}
