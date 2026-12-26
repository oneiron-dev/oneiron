//! `pack.list_catalogue` carries each pack's Grant holder id, also after the pack is removed, so an app can join a
//! receipt's `Pack` actor to the pack's name.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_decls::grant::{HolderKind, powers};
use core_decls::schedule::{JobDecl, When};
use core_gate::core_body::part_a::pack::{CatalogueListing, LIST_CATALOGUE, Nothing};
use core_pack::PackState;
use laboratory::*;

const PACK: Name = Name::new("probe");
const MARK: Name = Name::new("probe.mark");
const SWEEP: Name = Name::new("probe.sweep");

#[test]
fn removed_pack_still_carries_holder_id() {
    let mut d = declared(PACK, &[]);
    d.kinds = vec![table(&MARK)];
    d.verbs = vec![writes(&PACK, &SWEEP)];
    let job = JobDecl::new(SWEEP, When::Every { period_ms: 60_000 });
    d.jobs = vec![job.under_power(powers::WORK)];
    d.grant_asked.powers.insert(powers::WORK);
    let mut lab = Lab::with_packs(vec![pack_of(d, |run| Ok(run.put(&MARK, &())))]);
    // The job fires as the pack, under the pack's own Grant.
    lab.later(60_000);
    let fired = lab.tick().receipts;
    let mut actors = fired.iter().map(|r| r.actor);
    let actor = actors.find(|a| a.kind == HolderKind::Pack).unwrap();
    lab.owner(core_pack::verbs::REMOVE, &PACK);
    let listing: CatalogueListing = lab.read(OWNER, LIST_CATALOGUE, &Nothing);
    let entry = listing.packs.iter().find(|p| p.name == PACK).unwrap();
    assert_eq!(
        (entry.state, entry.holder_id),
        (PackState::Removed, actor.id)
    );
}
