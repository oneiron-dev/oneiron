// PORTED FROM crates/oneiron/src/feedback/report/routing.rs @ fc850abbb26 (lines 229-237)
//! Where a report goes and how much of it, before any choice of the Owner's is read: a report about a thing the
//! owner made stays local; one for a maker leaves as a signature with no content, or waits for a yes when it
//! carries words. The maker itself is found from where the thing came from (`hubs.origin`, the spine's call),
//! never from the report's words or the caller's say.

/// Where a report goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportRoute {
    /// The owner made the thing: the report stays in the vault.
    OwnerInbox,
    /// The thing came from a maker: the reference of the maker's contact.
    Maker { maker_ref: String },
}

/// How much of a new report may leave before the Owner's choices are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportDisclosure {
    Local,
    ContentFree,
    NeedsApproval,
}

/// A new report's disclosure: local, a signature with no content, or words that wait for a yes.
#[must_use]
pub fn report_disclosure(route: &ReportRoute, carries_text: bool) -> ReportDisclosure {
    match route {
        ReportRoute::OwnerInbox => ReportDisclosure::Local,
        ReportRoute::Maker { .. } if !carries_text => ReportDisclosure::ContentFree,
        ReportRoute::Maker { .. } => ReportDisclosure::NeedsApproval,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_for_a_maker_wait_for_a_yes_and_the_owners_own_stay_local() {
        let maker = ReportRoute::Maker { maker_ref: "contact-1".to_owned() };
        assert_eq!(report_disclosure(&maker, true), ReportDisclosure::NeedsApproval);
        assert_eq!(report_disclosure(&maker, false), ReportDisclosure::ContentFree);
        assert_eq!(report_disclosure(&ReportRoute::OwnerInbox, true), ReportDisclosure::Local);
    }
}
