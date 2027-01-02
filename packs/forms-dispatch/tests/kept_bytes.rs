//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-agent-dispatch` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

use forms_dispatch as forms;
use pack_agent_dispatch::forms as published;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<forms::Cause, pack_agent_dispatch::forms::Cause>("Cause");
    kept.holds::<forms::ChildStart, pack_agent_dispatch::forms::ChildStart>("ChildStart");
    kept.holds::<Vec<forms::MessageClass>, Vec<pack_agent_dispatch::forms::MessageClass>>(
        "MessageClass, every case",
    );
    kept.holds::<forms::Narrowing, pack_agent_dispatch::forms::Narrowing>("Narrowing");
    kept.holds::<Vec<forms::RunRef>, Vec<pack_agent_dispatch::forms::RunRef>>("RunRef, every case");
    kept.holds::<forms::SeatDescribed, pack_agent_dispatch::forms::SeatDescribed>("SeatDescribed");
    kept.holds::<Vec<forms::SeatEnd>, Vec<pack_agent_dispatch::forms::SeatEnd>>(
        "SeatEnd, every case",
    );
    matching_forms! { kept, forms, pack_agent_dispatch::forms;
        SeatEnded, SeatNote, SeatNoted, SeatRun, SpawnArgs, Spawned, StreamLeft, WakeArgs,
        WakeCarried,
    }
    for mark in [
        "SeatRun, with a facet",
        "SeatRun, with a facet and its model",
    ] {
        kept.holds::<forms::SeatRun, published::SeatRun>(mark);
    }
    kept.holds::<forms::WakeArgs, published::WakeArgs>("WakeArgs, with a facet");
    kept.holds::<Vec<forms::TeamDecisionMode>, Vec<published::TeamDecisionMode>>(
        "TeamDecisionMode, every case",
    );
    kept.holds::<Vec<forms::TeamConvergence>, Vec<published::TeamConvergence>>(
        "TeamConvergence, every case",
    );
    matching_forms! { kept, forms, published;
        TeamRoleSlip, TeamRoleSpec, TeamPromise, TeamRecipe, TeamCallerBounds, TeamValidateArgs,
        TeamRoleCard, TeamApprovalCard, TeamValidationReport, TeamLaunchArgs, TeamRoleSpawned,
        TeamLaunched,
    }
    kept.holds::<Vec<forms::TeamOutcomeAnchor>, Vec<published::TeamOutcomeAnchor>>(
        "TeamOutcomeAnchor, every case",
    );
    kept.holds::<forms::TeamOutcomeArgs, published::TeamOutcomeArgs>("TeamOutcomeArgs");
    kept.holds::<forms::TeamOutcomeRecorded, published::TeamOutcomeRecorded>("TeamOutcomeRecorded");
    kept.holds::<forms::TeamOutcomeInput, published::TeamOutcomeInput>("TeamOutcomeInput");
    kept.all_were_read();
}

/// A page and a lone wake keep the bytes they had where no wake has a facet, and read back what they said where one has.
#[test]
fn a_wake_shown_keeps_its_facet_alone_and_on_a_page() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::RowKey;
    let id = Id::of(Purpose::new("dispatch.kept.test"), &[b"one"]);
    let table = Name::new("kept.row");
    let shown = |job, facet: Option<&str>| forms::WakeShown {
        wake: id,
        cause: forms::Cause {
            kind: table.clone(),
            row: RowKey::new(table.clone(), *b"row"),
        },
        class: forms::MessageClass::FollowUp,
        from: None,
        at: Moment(7),
        place: Place::whole_world(id),
        job,
        facet_id: facet.map(Into::into),
    };
    let bytes = |value: &forms::InboxShown| postcard::to_allocvec(value).unwrap();
    let page = |wakes: &[forms::WakeShown]| forms::InboxShown {
        wakes: wakes.to_vec(),
        cursor: Vec::new(),
    };

    let all = [
        shown(None, None),
        shown(Some(3), None),
        shown(None, Some("lab")),
        shown(Some(3), Some("lab")),
    ];
    for wake in &all {
        let alone = postcard::to_allocvec(wake).unwrap();
        assert_eq!(
            &postcard::from_bytes::<forms::WakeShown>(&alone).unwrap(),
            wake
        );
        let json = serde_json::to_value(wake).unwrap();
        assert_eq!(
            (json.get("job").is_some(), json.get("facet_id").is_some()),
            (wake.job.is_some(), wake.facet_id.is_some())
        );
        assert_eq!(
            &serde_json::from_value::<forms::WakeShown>(json).unwrap(),
            wake
        );
    }
    for wakes in [&all[..1], &all[..2], &all[2..3], &all[..], &[]] {
        let page = page(wakes);
        assert_eq!(
            postcard::from_bytes::<forms::InboxShown>(&bytes(&page)).unwrap(),
            page
        );
        let json = serde_json::to_value(&page).unwrap();
        assert_eq!(
            serde_json::from_value::<forms::InboxShown>(json).unwrap(),
            page
        );
    }
    // The jobs stand after the page as it was, and the facets after the jobs.
    let plain = bytes(&page(&all[..1]));
    let job = bytes(&page(&[shown(Some(3), None)]));
    assert_eq!(job, [&plain[..], &[1, 1, 3]].concat());
    assert_eq!(
        bytes(&page(&[shown(Some(3), Some("lab"))])),
        [&job[..], &[1, 1, 3], b"lab"].concat()
    );
}
