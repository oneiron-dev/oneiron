//! `gpu.report.page` for a member: `oneiron hook start` asks for the page every turn, so the MEMBER preset holds the
//! power. The body answers only the caller's own reports: a member who leads nothing reads an empty page, and is
//! never refused.

#[path = "../laboratory/mod.rs"]
mod laboratory;
#[path = "../laboratory/seats.rs"]
mod seats;

use pack_gpu_jobs::forms::{ReportPageAsk, ReportPageSeen};
use pack_gpu_jobs::verbs;
use proofs_host::refused;
use seats::*;

#[test]
fn a_member_at_a_place_reads_an_empty_report_page_with_no_refusal() {
    let mut s = Seats::open();
    let member = s.v.let_in_agent("Member", Some(place()));
    let ask = ReportPageAsk {
        after: None,
        limit: 16,
    };
    let seen: ReportPageSeen = s.call(member, verbs::REPORT_PAGE, &ask);
    assert_eq!(
        seen,
        ReportPageSeen {
            items: Vec::new(),
            next: None,
            unread_total: 0
        },
        "it leads nothing"
    );
    // Where the member holds no role, the preset gives nothing.
    let away = refused(s.v.call_as(&member.key, verbs::REPORT_PAGE, &ask, elsewhere()));
    assert_eq!(away.word, core_grant::words::MISSING_POWER);
}
