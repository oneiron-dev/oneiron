// PORTED FROM crates/oneiron/src/reaction/mirror.rs @ fc850abbb26
//! Where a reaction mirrored from a platform may land. Values in, a verdict out.

use core_pack_api::base::register::Name;

/// Why a mirrored fact is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorFault {
    /// The turn's thread is bound to no platform, or to another than the one that reported the fact.
    OutsideItsPlatformsThread,
    /// The reactor may no longer write in the turn's room.
    Denied,
}

/// A mirrored fact lands only on a turn whose thread is bound to the platform that reported it, for a reactor who
/// may still write there. Judged in this order.
/// Old `reaction/mirror.rs`, `require_mirror_target`.
pub fn check_mirror_target(thread_bound_to: Option<&Name>, reported_by: &Name, reactor_may_write: bool) -> Result<(), MirrorFault> {
    if thread_bound_to != Some(reported_by) {
        return Err(MirrorFault::OutsideItsPlatformsThread);
    }
    if !reactor_may_write {
        return Err(MirrorFault::Denied);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Old `require_mirror_target`: a fact lands only on a turn of a thread bound to the platform that reported it,
    /// and only for a reactor who may still write there; the platform is judged first.
    #[test]
    fn a_mirrored_fact_lands_only_in_a_thread_of_the_platform_that_reported_it() {
        let (here, other) = (Name::new("channels.test_platform"), Name::new("channels.other_platform"));
        assert_eq!(check_mirror_target(Some(&here), &here, true), Ok(()));
        assert_eq!(check_mirror_target(Some(&other), &here, true), Err(MirrorFault::OutsideItsPlatformsThread));
        assert_eq!(check_mirror_target(None, &here, false), Err(MirrorFault::OutsideItsPlatformsThread));
        assert_eq!(check_mirror_target(Some(&here), &here, false), Err(MirrorFault::Denied));
    }
}
