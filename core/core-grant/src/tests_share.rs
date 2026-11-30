//! Brief shares: a share is a Grant of `read` at the brief's place; it shows its recipient only what
//! its reach covers, a request only narrows it, and once taken back it shows nothing (GR6, GR22).

use super::*;
use crate::share::{Candidate, resolve_share, share_give};

#[test]
fn gr6_a_share_shows_only_its_recipient_only_what_its_reach_covers_and_nothing_once_taken_back() {
    let mut v = Log::new(&["alice", "carol", "dave"]);
    let (carol, dave) = (v.holder("carol"), v.holder("dave"));
    let brief = Place::whole_world(id("a brief"));
    let elsewhere = Place::whole_world(id("another world"));
    let give = v.sign("alice", act_kinds::GIVE, payload(&share_give(carol, brief)), vec![v.root]);
    v.fold(&give).expect("an Owner shares a brief");
    let share = grant_of(&give);
    let chain = no_chain();
    let named = [Candidate { id: id("in the brief"), place: brief, chain: &chain }, Candidate { id: id("outside it"), place: elsewhere, chain: &chain }];
    let t = v.table();
    let resolve = |v: &Log, who: &Holder, requested: Option<&Reach>| resolve_share(share, who, requested, &named, &v.part, t.as_ref(), &v.people, Moment(50));
    assert_eq!(resolve(&v, &carol, None), Some(vec![id("in the brief")]), "the recipient sees what the reach covers, and no more");
    assert_eq!(resolve(&v, &dave, None), None, "anyone else is shown nothing");
    assert_eq!(resolve(&v, &carol, Some(&Reach::At(elsewhere))), Some(vec![]), "a request only narrows: it never reaches past the share");
    assert_eq!(resolve(&v, &carol, Some(&Reach::Vault)), Some(vec![id("in the brief")]), "a wide request is held to the share's reach");
    // A standing Grant of the recipient's at the brief that gives no `read` is no share.
    let no_read = Give::new(carol, None, set(&[powers::INVITE]), Reach::At(brief), GrantKind::Ordinary);
    let other = v.sign("alice", act_kinds::GIVE, payload(&no_read), vec![give.id()]);
    v.fold(&other).expect("a Grant without read");
    assert_eq!(resolve_share(grant_of(&other), &carol, None, &named, &v.part, t.as_ref(), &v.people, Moment(50)), None, "no read: nothing, not an empty list");
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: share }), vec![give.id()]);
    v.fold(&take).expect("the giver takes the share back");
    assert_eq!(resolve(&v, &carol, None), None, "a share taken back shows nothing");
}
