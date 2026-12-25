//! The forms of `room`, whose crate walks none of its own. The walk binds every form the pack's declaration names,
//! once, to the pack's own public type: the door reads a call's arguments from JSON into that type's postcard bytes,
//! and shows its answer as JSON.

use core_pack_api::rows::store::RowKey;
use core_pack_api::{FormWalker, HeardChanges};

pub(super) fn forms<W: FormWalker>(w: &mut W) {
    use pack_room_participation::forms::*;

    w.form::<ClaimArgs>(names::CLAIM_ARGS);
    w.form::<Claimed>(names::CLAIMED);
    w.form::<ReleaseArgs>(names::RELEASE_ARGS);
    w.form::<Released>(names::RELEASED);
    w.form::<OfferPostArgs>(names::OFFER_POST_ARGS);
    w.form::<Offered>(names::OFFERED);
    w.form::<OfferAnswerArgs>(names::OFFER_ANSWER_ARGS);
    w.form::<OfferVoteArgs>(names::OFFER_VOTE_ARGS);
    w.form::<OfferReopenArgs>(names::OFFER_REOPEN_ARGS);
    w.form::<CardRef>(names::CARD_REF);
    w.form::<CardMoved>(names::CARD_MOVED);
    w.form::<WhoArgs>(names::WHO_ARGS);
    w.form::<Who>(names::WHO);
    w.form::<ThreadsArgs>(names::THREADS_ARGS);
    w.form::<Threads>(names::THREADS);
    w.form::<HeardChanges>(names::HEARD);
    w.form::<Wakes>(names::WAKES);
    // The card whose age is due.
    w.form::<RowKey>(names::ARMED);
}
